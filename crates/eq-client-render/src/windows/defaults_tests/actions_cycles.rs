//! A scale cycle is temporary fitting, not a second initial arrangement.
use super::*;

#[test]
fn measured_actions_return_to_the_initial_gap_with_an_open_options_obstacle() {
    let install = Install::new("cycle-options", DEFAULTS);
    for screen in [UVec2::new(1000, 900), UVec2::new(800, 600)] {
        let mut scene = Scene::new(&install.0, "default", screen, 100, 1.0);
        scene.settle();
        scene.enable();
        scene.clear();
        let initial = scene.rect(scene.actions);
        let canonical = scene.app.world().resource::<Layouts>().0[&WindowId::ActionsWindow];
        // The retained scale script first opens Options. An explicit floating
        // window may cover Actions; opening it must not commit another Actions
        // placement. Use measured UI bounds, without claiming stock Options art.
        let options = scene
            .app
            .world_mut()
            .spawn((
                WindowId::Options,
                Frame::default(),
                InheritedVisibility::VISIBLE,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(initial.min.x),
                    top: px(initial.min.y),
                    width: px(initial.width()),
                    height: px(initial.height()),
                    ..default()
                },
            ))
            .id();
        scene.settle();
        let options_initial = scene.rect(options);
        assert!(overlaps(initial, options_initial));
        round_trip(&mut scene);
        same_rect(scene.rect(options), options_initial);
        assert_eq!(
            scene.app.world().resource::<Layouts>().0[&WindowId::ActionsWindow],
            canonical,
        );
    }
}

#[test]
fn measured_actions_scale_cycles_keep_a_clear_start_and_explicit_edits() {
    let install = Install::new(
        "cycle-clear",
        "[ActionsWindow]\nXPos1000x900=600\nYPos1000x900=600\n",
    );
    for explicit in [false, true] {
        let mut scene = Scene::new(&install.0, "default", UVec2::new(1000, 900), 100, 1.0);
        scene.settle();
        scene.enable();
        if explicit {
            scene.app.insert_resource(Moves(vec![(
                WindowId::ActionsWindow,
                Vec2::new(650.0, 620.0),
            )]));
            scene
                .app
                .world_mut()
                .run_system_once(scripted_moves)
                .unwrap();
            scene.settle();
        }
        round_trip(&mut scene);
        assert_eq!(
            scene
                .app
                .world()
                .get::<Frame>(scene.actions)
                .unwrap()
                .placed(),
            explicit
        );
    }
}

#[test]
fn measured_automatic_actions_reopen_consistently_for_the_same_visible_layout() {
    let install = Install::new("cycle-default-reopen", DEFAULTS);
    automatic_reopen(&install.0, "default");
}

pub(super) fn automatic_reopen(directory: &std::path::Path, skin: &str) {
    for group_visible in [false, true] {
        let mut initial = None;
        for screen in [
            UVec2::new(1000, 900),
            UVec2::new(800, 600),
            UVec2::new(1000, 900),
        ] {
            let mut scene = Scene::new(directory, skin, screen, 100, 1.0);
            scene.settle();
            // The retained relaunch sequence changed the Group placement and
            // visibility. Compare matching cases, without making them equal.
            scene
                .app
                .insert_resource(Moves(vec![(WindowId::Group, Vec2::new(300.0, 200.0))]));
            scene
                .app
                .world_mut()
                .run_system_once(scripted_moves)
                .unwrap();
            scene
                .app
                .world_mut()
                .entity_mut(scene.neighbors[0])
                .insert(if group_visible {
                    Visibility::Visible
                } else {
                    Visibility::Hidden
                });
            scene.settle();
            scene.enable();
            let rect = scene.rect(scene.actions);
            assert!(rect.min.cmpge(Vec2::ZERO).all());
            assert!(rect.max.cmple(screen.as_vec2() + Vec2::ONE).all());
            assert!(!overlaps(rect, scene.rect(scene.launcher)));
            assert!(!scene.app.world().resource::<Layouts>().0[&WindowId::ActionsWindow].placed);
            if screen.x == 1000 {
                if let Some(before) = initial {
                    same_rect(rect, before);
                } else {
                    initial = Some(rect);
                }
            }
        }
    }
}

#[test]
fn measured_actions_keep_the_saved_choice_across_fresh_small_and_large_scenes() {
    let install = Install::new("cycle-reopen", DEFAULTS);
    saved_reopen(&install.0, "default");
}

pub(super) fn saved_reopen(directory: &std::path::Path, skin: &str) {
    let large = UVec2::new(1000, 900);
    let mut scene = Scene::new(directory, skin, large, 100, 1.0);
    scene.settle();
    scene.enable();
    scene.app.insert_resource(Moves(vec![(
        WindowId::ActionsWindow,
        Vec2::new(585.0, 525.0),
    )]));
    scene
        .app
        .world_mut()
        .run_system_once(scripted_moves)
        .unwrap();
    scene.settle();
    let initial = scene.rect(scene.actions);
    let mut saved = scene.app.world().resource::<Layouts>().0[&WindowId::ActionsWindow];
    assert!(saved.placed);
    let canonical = saved.edges;
    // Fresh apps consume the same Saved representation the profile decoder
    // restores. This exercises fitting/restoration, not an OS-process relaunch
    // or a new file format. Untouched first-run defaults are a separate case.
    for size in [UVec2::new(800, 600), large, UVec2::new(800, 600), large] {
        saved.entity = Entity::PLACEHOLDER;
        let mut reopened = Scene::new(directory, skin, size, 100, 1.0);
        reopened
            .app
            .world_mut()
            .resource_mut::<Layouts>()
            .0
            .insert(WindowId::ActionsWindow, saved);
        reopened.settle();
        reopened.enable();
        let rect = reopened.rect(reopened.actions);
        assert!(rect.min.cmpge(Vec2::ZERO).all());
        assert!(rect.max.cmple(size.as_vec2() + Vec2::ONE).all());
        round_trip(&mut reopened);
        if size == large {
            same_rect(reopened.rect(reopened.actions), initial);
        }
        saved = reopened.app.world().resource::<Layouts>().0[&WindowId::ActionsWindow];
        assert!(saved.placed);
        assert_eq!(saved.edges, canonical);
    }
}

pub(super) fn round_trip(scene: &mut Scene) {
    let initial = scene.rect(scene.actions);
    let children = scene
        .app
        .world()
        .get::<Children>(scene.actions)
        .unwrap()
        .iter()
        .collect::<Vec<_>>();
    for _ in 0..2 {
        for percent in [150, 75, 100] {
            scene.scale(percent);
            let rect = scene.rect(scene.actions);
            assert!(rect.min.cmpge(-Vec2::ONE).all());
            assert!(rect.max.cmple(scene.screen.as_vec2() + Vec2::ONE).all());
        }
        same_rect(scene.rect(scene.actions), initial);
        assert_eq!(
            scene
                .app
                .world()
                .get::<Children>(scene.actions)
                .unwrap()
                .iter()
                .collect::<Vec<_>>(),
            children,
        );
    }
}

fn same_rect(actual: Rect, expected: Rect) {
    assert!(
        (actual.min - expected.min).abs().max_element() <= 1.0,
        "{actual:?} != {expected:?}"
    );
    assert!(
        (actual.max - expected.max).abs().max_element() <= 1.0,
        "{actual:?} != {expected:?}"
    );
}

#[test]
fn measured_actions_keep_clear_of_a_saved_player_window_across_scale_cycles() {
    let install = Install::new(
        "player-origin",
        "[ActionsWindow]\nXPos1000x900=600\nYPos1000x900=600\n",
    );
    for moves in [1, 2] {
        saved_player_cycle(&install.0, "default", moves);
    }
}

pub(super) fn saved_player_cycle(directory: &std::path::Path, skin: &str, moves: u8) {
    let mut scene = Scene::new(directory, skin, UVec2::new(1000, 900), 100, 1.0);
    let player = player_frame(&mut scene);
    scene.settle();
    saved_obstacle_place(&mut scene, player, Vec2::new(100.0, 100.0));
    scene.enable();
    let canonical = scene.app.world().resource::<Layouts>().0[&WindowId::ActionsWindow];
    for _ in 0..moves {
        let previous = scene.rect(scene.actions);
        saved_obstacle_place(&mut scene, player, previous.min);
        assert!(
            overlaps(previous, scene.rect(player)),
            "Player did not cover prior Actions: {skin}"
        );
        assert!(!overlaps(scene.rect(scene.actions), scene.rect(player)));
        scene.clear();
    }
    let before = scene.rect(scene.actions);
    let player_before = scene.rect(player);
    let saved_player = scene.app.world().resource::<Layouts>().0[&WindowId::Player];
    let mut samples = Vec::new();
    for percent in [150, 100, 150, 100] {
        scene.scale(percent);
        samples.push((percent, scene.rect(scene.actions), scene.rect(player)));
    }
    assert!(saved_player.placed);
    assert_eq!(
        scene.app.world().resource::<Layouts>().0[&WindowId::Player],
        saved_player
    );
    assert_eq!(
        scene.app.world().resource::<Layouts>().0[&WindowId::ActionsWindow],
        canonical
    );
    assert!(
        !scene
            .app
            .world()
            .get::<Frame>(scene.actions)
            .unwrap()
            .placed()
    );
    same_rect(scene.rect(player), player_before);
    for (percent, actual, _) in &samples {
        if *percent == 100 {
            assert!(
                (actual.min - before.min).abs().max_element() <= 1.0
                    && (actual.max - before.max).abs().max_element() <= 1.0,
                "{skin}, Player moves={moves}, before={before:?}, samples={samples:?}, fit={:?}",
                scene
                    .app
                    .world()
                    .get::<Frame>(scene.actions)
                    .unwrap()
                    .position_fit
            );
        }
    }
}

/// The player's place for a window as a login finds it saved. One dropped
/// there with the layout showing would push nothing away. The EQ button is
/// away between two worlds.
fn saved_obstacle_place(scene: &mut Scene, player: Entity, position: Vec2) {
    let canvas = scene.screen.as_vec2();
    let button = |scene: &mut Scene, display| {
        let mut world = scene.app.world_mut().entity_mut(scene.launcher);
        world.get_mut::<Node>().unwrap().display = display;
        scene.settle();
    };
    button(scene, Display::None);
    scene
        .app
        .world_mut()
        .run_system_once(
            move |mut frames: Query<(&mut Node, &ComputedNode, &mut Frame)>| {
                let (mut node, measured, mut state) = frames.get_mut(player).unwrap();
                let room = (canvas - measured.size()) * measured.inverse_scale_factor();
                put(&mut node, &mut state, position, room);
                state.dropped = false;
            },
        )
        .unwrap();
    button(scene, Display::Flex);
}

fn player_frame(scene: &mut Scene) -> Entity {
    scene
        .app
        .world_mut()
        .run_system_once(|mut commands: Commands| {
            let entity = frame(
                &mut commands,
                WindowId::Player,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(100),
                    top: px(100),
                    width: px(140),
                    height: px(140),
                    ..default()
                },
            );
            drag_anywhere(&mut commands, entity, WindowId::Player);
            commands.entity(entity).insert(InheritedVisibility::VISIBLE);
            entity
        })
        .unwrap()
}

#[test]
fn measured_player_origin_survives_real_options_before_away_and_on_return() {
    let install = Install::new(
        "player-options-origin",
        "[ActionsWindow]\nXPos1000x900=600\nYPos1000x900=600\n",
    );
    std::fs::write(install.0.join("uifiles/default/EQUI_OptionsWindow.xml"),
        r#"<XML><Screen item="OptionsWindow"><Location><X>0</X><Y>0</Y></Location><Size><CX>270</CX><CY>240</CY></Size></Screen></XML>"#).unwrap();
    for when in [None, Some("before"), Some("away"), Some("return")] {
        real_options_cycle(&install.0, when);
    }
}

fn real_options_cycle(directory: &std::path::Path, when: Option<&str>) {
    let mut scene = Scene::new(directory, "default", UVec2::new(1000, 900), 100, 1.0);
    layout::visibility_tests::install(&mut scene.app);
    scene.app.add_systems(
        Update,
        crate::item_slots::frames.before(crate::skinned::apply),
    );
    let player = player_frame(&mut scene);
    scene.settle();
    saved_obstacle_place(&mut scene, player, Vec2::new(100., 100.));
    scene.enable();
    let canonical = scene.app.world().resource::<Layouts>().0[&WindowId::ActionsWindow];
    for _ in 0..2 {
        let previous = scene.rect(scene.actions);
        saved_obstacle_place(&mut scene, player, previous.min);
        assert!(overlaps(previous, scene.rect(player)));
        assert!(!overlaps(scene.rect(scene.actions), scene.rect(player)));
    }
    let stable = scene.rect(scene.actions);
    let saved_player = scene.app.world().resource::<Layouts>().0[&WindowId::Player];
    assert!(scene.app.world().get_entity(scene.neighbors[2]).is_err());
    if when.is_some() {
        // Establish a real saved placement at the original scale. A later
        // reopen at 150% must fit it temporarily, not save the fitted clamp.
        let options = open_options(&mut scene);
        saved_obstacle_place(&mut scene, options, stable.min);
        close_options(&mut scene, options);
        same_rect(scene.rect(scene.actions), stable);
    }
    for phase in ["before", "away", "return"] {
        if phase == "away" {
            scene.scale(150);
        }
        if phase == "return" {
            scene.scale(100);
        }
        if when == Some(phase) {
            open_options(&mut scene);
        }
    }
    if when.is_some() {
        let options = options_frame(&mut scene);
        assert!(
            overlaps(stable, scene.rect(options)),
            "the returned Options must obstruct the origin"
        );
        close_options(&mut scene, options);
    }
    same_rect(scene.rect(scene.actions), stable);
    for percent in [150, 100, 150, 100] {
        scene.scale(percent);
        assert!(!overlaps(scene.rect(scene.actions), scene.rect(player)));
        assert!(!overlaps(
            scene.rect(scene.actions),
            scene.rect(scene.launcher)
        ));
        if percent == 100 {
            same_rect(scene.rect(scene.actions), stable);
        }
    }
    assert!(saved_player.placed);
    assert_eq!(
        scene.app.world().resource::<Layouts>().0[&WindowId::Player],
        saved_player
    );
    assert_eq!(
        scene.app.world().resource::<Layouts>().0[&WindowId::ActionsWindow],
        canonical
    );
    assert!(
        !scene
            .app
            .world()
            .get::<Frame>(scene.actions)
            .unwrap()
            .placed()
    );
}

fn options_frame(scene: &mut Scene) -> Entity {
    let world = scene.app.world_mut();
    let frames: Vec<_> = world
        .query::<(Entity, &WindowId)>()
        .iter(world)
        .filter_map(|(entity, id)| (*id == WindowId::Options).then_some(entity))
        .collect();
    assert_eq!(frames.len(), 1, "one real Options owner frame");
    frames[0]
}

fn open_options(scene: &mut Scene) -> Entity {
    scene
        .app
        .world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Options);
    scene.settle();
    let options = options_frame(scene);
    assert!(
        scene
            .app
            .world()
            .get::<crate::skinned::Drawn>(options)
            .is_some()
    );
    assert!(
        scene
            .app
            .world()
            .get::<InheritedVisibility>(options)
            .unwrap()
            .get()
    );
    assert!(scene.rect(options).size().min_element() > 0.);
    options
}

fn close_options(scene: &mut Scene, options: Entity) {
    scene
        .app
        .world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::Options);
    scene.settle();
    assert!(scene.app.world().get_entity(options).is_err());
}
