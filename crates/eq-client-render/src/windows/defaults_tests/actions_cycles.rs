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
