//! Untouched Actions and the real client launcher, through measured UI layout.
use super::*;
#[path = "actions_cycles.rs"]
mod cycles;
#[path = "actions_guards.rs"]
mod guards;
#[path = "actions_harness.rs"]
mod harness;
#[path = "protected.rs"]
mod protected;
use harness::{Install, Scene, overlaps};

const DEFAULTS: &str = "[ActionsWindow]\nXPos1920x1200=1776\nYPos1920x1200=1012\nXPos2560x1600=2416\nYPos2560x1600=1412\n";

#[test]
fn measured_actions_clear_the_real_launcher_at_small_first_run_sizes() {
    let install = Install::new("small", DEFAULTS);
    for size in [UVec2::new(1000, 900), UVec2::new(800, 600)] {
        let mut scene = Scene::new(&install.0, "default", size, 100, 1.0);
        scene.settle();
        assert!(overlaps(
            scene.rect(scene.actions),
            scene.rect(scene.launcher)
        ));
        assert!(scene.app.world().get::<Frame>(scene.launcher).is_none());
        assert!(scene.app.world().get::<WindowId>(scene.launcher).is_none());
        assert_eq!(scene.rect(scene.launcher).size(), Vec2::splat(42.0));
        let before = scene.rect(scene.actions).size();
        let launcher = scene.rect(scene.launcher);
        scene.enable();
        scene.clear();
        assert_eq!(scene.rect(scene.actions).size(), before);
        assert_eq!(scene.rect(scene.launcher), launcher);
        assert!(
            !scene
                .app
                .world()
                .get::<Frame>(scene.actions)
                .unwrap()
                .placed()
        );
        let settled = scene.edges(scene.actions);
        scene.settle();
        assert_eq!(scene.edges(scene.actions), settled);
    }
}

#[test]
fn measured_actions_keep_saved_and_scripted_placements_across_rebuilds() {
    let install = Install::new("saved", DEFAULTS);
    for scripted in [false, true] {
        let mut scene = Scene::new(&install.0, "default", UVec2::new(1000, 900), 100, 1.0);
        if !scripted {
            scene.app.world_mut().resource_mut::<Layouts>().0.insert(
                WindowId::ActionsWindow,
                layout::Saved {
                    entity: Entity::PLACEHOLDER,
                    edges: [px(876), px(712), Val::Auto, Val::Auto],
                    margin: UiRect::ZERO,
                    position_type: PositionType::Absolute,
                    minimized: false,
                    placed: true,
                    size: None,
                },
            );
        }
        scene.settle();
        if scripted {
            scene.app.insert_resource(Moves(vec![(
                WindowId::ActionsWindow,
                Vec2::new(876.0, 712.0),
            )]));
            scene
                .app
                .world_mut()
                .run_system_once(scripted_moves)
                .unwrap();
            scene.settle();
        }
        let before = scene.edges(scene.actions);
        assert!(overlaps(
            scene.rect(scene.actions),
            scene.rect(scene.launcher)
        ));
        scene.enable();
        assert_eq!(scene.edges(scene.actions), before);
        assert!(
            scene
                .app
                .world()
                .get::<Frame>(scene.actions)
                .unwrap()
                .placed()
        );
        scene.app.world_mut().despawn(scene.actions);
        scene.actions = scene
            .app
            .world_mut()
            .run_system_once(|mut commands: Commands| {
                let entity = frame(&mut commands, WindowId::ActionsWindow, Node::default());
                commands.entity(entity).insert(InheritedVisibility::VISIBLE);
                entity
            })
            .unwrap();
        scene.settle();
        assert_eq!(scene.edges(scene.actions), before);
        assert!(
            scene
                .app
                .world()
                .get::<Frame>(scene.actions)
                .unwrap()
                .placed()
        );
    }
}

#[test]
fn measured_actions_preserve_a_clear_default_and_other_hud_windows() {
    let install = Install::new(
        "clear",
        "[ActionsWindow]\nXPos1000x900=400\nYPos1000x900=400\nXPos1920x1200=400\nYPos1920x1200=400\n",
    );
    for size in [UVec2::new(1000, 900), UVec2::new(1920, 1200)] {
        let mut scene = Scene::new(&install.0, "default", size, 100, 1.0);
        scene.settle();
        let before = scene.edges(scene.actions);
        let neighbors = scene.neighbors.map(|entity| scene.rect(entity));
        scene.enable();
        scene.clear();
        assert_eq!(scene.edges(scene.actions), before);
        // The independent Songs policy may rearrange Songs, but never Group/Effects.
        for (entity, before) in scene.neighbors[..2].iter().zip(neighbors) {
            assert_eq!(scene.rect(*entity), before);
        }
    }
}

#[test]
fn measured_actions_use_actual_scaled_bounds_at_small_and_large_sizes() {
    let install = Install::new("scale", DEFAULTS);
    for (size, scale, desktop) in [
        (UVec2::new(1000, 900), 75, 1.0),
        (UVec2::new(1000, 900), 150, 1.5),
        (UVec2::new(800, 600), 100, 1.5),
        (UVec2::new(1920, 1200), 100, 1.0),
        (UVec2::new(2560, 1600), 100, 1.0),
    ] {
        let mut scene = Scene::new(&install.0, "default", size, scale, desktop);
        scene.settle();
        let before = scene.rect(scene.actions).size();
        let launcher = scene.rect(scene.launcher);
        scene.enable();
        scene.clear();
        assert_eq!(scene.rect(scene.actions).size(), before);
        assert_eq!(scene.rect(scene.launcher), launcher);
        let settled = scene.edges(scene.actions);
        scene.settle();
        assert_eq!(scene.edges(scene.actions), settled);
    }
}

#[test]
fn measured_actions_reflow_after_resizing_without_persisting_the_default() {
    let install = Install::new("resize", DEFAULTS);
    let mut scene = Scene::new(&install.0, "default", UVec2::new(1000, 900), 100, 1.0);
    scene.settle();
    scene.enable();
    for size in [UVec2::new(800, 600), UVec2::new(1000, 900)] {
        scene.screen = size;
        let world = scene.app.world_mut();
        world
            .query_filtered::<&mut Window, With<PrimaryWindow>>()
            .single_mut(world)
            .unwrap()
            .resolution
            .set_physical_resolution(size.x, size.y);
        // The headless harness owns the target information normally refreshed
        // by the window/camera plugins; ordinary measurements are still real UI.
        world
            .query::<&mut Camera>()
            .single_mut(world)
            .unwrap()
            .computed
            .target_info
            .as_mut()
            .unwrap()
            .physical_size = size;
        scene.settle();
        scene.clear();
        let settled = scene.edges(scene.actions);
        scene.settle();
        assert_eq!(scene.edges(scene.actions), settled);
        assert!(!scene.app.world().resource::<Layouts>().0[&WindowId::ActionsWindow].placed);
    }
}

fn effects_clear(scene: &Scene, size: Vec2) {
    let [group, effects, ..] = scene.neighbors;
    let rect = scene.rect(effects);
    assert_eq!(rect.size(), size);
    assert!(rect.min.cmpge(Vec2::ZERO).all() && rect.max.cmple(scene.screen.as_vec2()).all());
    for other in [group, scene.launcher] {
        let obstacle = scene.rect(other);
        assert!(
            !overlaps(rect, obstacle),
            "Effects {rect:?}, obstacle {obstacle:?}"
        );
    }
    assert!(!scene.app.world().get::<Frame>(effects).unwrap().placed());
}

#[test]
fn automatic_effects_clear_the_launcher_or_group_on_small_canvases() {
    for screen in [UVec2::new(1000, 900), UVec2::new(800, 600)] {
        for launcher in [false, true] {
            let resolution = format!("{}x{}", screen.x, screen.y);
            let (left, top) = if launcher {
                (screen.x - 104, screen.y - 395)
            } else {
                (50, 40)
            };
            let defaults = format!(
                "[BuffWindow]\nXPos{resolution}={left}\nYPos{resolution}={top}\n[GroupWindow]\nXPos{resolution}=50\nYPos{resolution}=40\n"
            );
            let install = Install::new("effects-gap", &defaults);
            let mut scene = Scene::new(&install.0, "default", screen, 100, 1.0);
            scene.settle();
            let [group, effects, ..] = scene.neighbors;
            let before = scene.rect(effects);
            let fixed = [group, scene.launcher].map(|entity| scene.rect(entity));
            assert_eq!(overlaps(before, fixed[0]), !launcher);
            assert_eq!(overlaps(before, fixed[1]), launcher);
            scene.enable();
            effects_clear(&scene, before.size());
            assert_eq!(
                [group, scene.launcher].map(|entity| scene.rect(entity)),
                fixed
            );
            let settled = scene.rect(effects);
            scene.settle();
            assert_eq!(scene.rect(effects), settled);
        }
    }
}

#[test]
fn explicit_effects_placement_may_overlap_the_launcher() {
    let install = Install::new("effects-explicit", DEFAULTS);
    let mut scene = Scene::new(&install.0, "default", UVec2::new(800, 600), 100, 1.0);
    scene.settle();
    let effects = scene.neighbors[1];
    scene
        .app
        .insert_resource(Moves(vec![(WindowId::Effects, Vec2::new(696.0, 205.0))]));
    scene
        .app
        .world_mut()
        .run_system_once(scripted_moves)
        .unwrap();
    scene.settle();
    let explicit = scene.rect(effects);
    assert!(overlaps(explicit, scene.rect(scene.launcher)));
    scene.enable();
    assert_eq!(scene.rect(effects), explicit);
    assert!(scene.app.world().resource::<Layouts>().0[&WindowId::Effects].placed);
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with the default and Velious Titanium skins"]
fn installed_actions_clear_launcher_and_keep_saved_layouts() {
    let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    installed_launcher_readiness(&directory, "velious", UVec2::new(800, 600));
    for skin in ["default", "velious"] {
        for size in [UVec2::new(800, 600), UVec2::new(1000, 900)] {
            installed_effects_neighbours(&directory, skin, size);
            installed_compass(&directory, skin, size);
        }
        cycles::automatic_reopen(&directory, skin);
        cycles::saved_reopen(&directory, skin);
        for moves in [1, 2] {
            cycles::player_displacement_cycle(&directory, skin, moves);
        }
        for size in [
            UVec2::new(1000, 900),
            UVec2::new(800, 600),
            UVec2::new(1920, 1200),
            UVec2::new(2560, 1600),
        ] {
            for show_hidden in [false, true] {
                installed_case(&directory, skin, size, show_hidden);
            }
        }
    }
    protected::check(&directory);
}

// The viewport fit runs before overlap handling and can move any frame.
// These installed scenes use one physical pixel per logical pixel.
fn fitted_pair(scene: &mut Scene, skin: &str, pair: [Entity; 2]) -> [Rect; 2] {
    let screen = scene.screen;
    let initial = pair.map(|entity| scene.rect(entity));
    scene
        .app
        .world_mut()
        .resource_scope(|world, _: Mut<crate::options::OptionsState>| {
            world.run_system_once(layout::constrain).unwrap();
        });
    scene.settle();
    let fitted = pair.map(|entity| scene.rect(entity));
    for (before, after) in initial.into_iter().zip(fitted) {
        let limit = (screen.as_vec2() - before.size()).max(Vec2::ZERO);
        assert_eq!(after.size(), before.size(), "{skin} {screen:?} {before:?}");
        assert_eq!(
            after.min,
            before.min.clamp(Vec2::ZERO, limit),
            "{skin} {screen:?} viewport fit for {before:?}"
        );
    }
    fitted
}

fn installed_compass(directory: &std::path::Path, skin: &str, screen: UVec2) {
    let mut scene = Scene::new(directory, skin, screen, 100, 1.0);
    layout::visibility_tests::install(&mut scene.app);
    let [compass, spells] = scene
        .app
        .world_mut()
        .run_system_once(|mut commands: Commands| {
            [WindowId::Compass, WindowId::Spells]
                .map(|id| frame(&mut commands, id, Node::default()))
        })
        .unwrap();
    scene.settle();
    for entity in [compass, spells] {
        assert!(
            scene
                .app
                .world()
                .get::<crate::skinned::Drawn>(entity)
                .is_some()
        );
        assert!(
            scene
                .app
                .world()
                .get::<InheritedVisibility>(entity)
                .unwrap()
                .get()
        );
        assert!(scene.rect(entity).size().min_element() > 0.);
    }
    let [initial, bar] = fitted_pair(&mut scene, skin, [compass, spells]);
    scene.enable();
    let result = scene.rect(compass);
    assert!(
        !overlaps(result, bar),
        "{skin} {screen:?} compass {result:?}, gems {bar:?}"
    );
    assert!(result.min.cmpge(Vec2::ZERO).all() && result.max.cmple(screen.as_vec2()).all());
    assert_eq!(scene.rect(spells), bar, "{skin} {screen:?} spell bar moved");
    assert_eq!(initial.size(), result.size());
    if !overlaps(initial, bar) {
        assert_eq!(result, initial, "{skin} {screen:?} clear compass moved");
    }
    assert!(!scene.app.world().get::<Frame>(compass).unwrap().placed());
    scene.settle();
    assert_eq!(scene.rect(compass), result);
}

fn installed_effects_neighbours(directory: &std::path::Path, skin: &str, screen: UVec2) {
    // A focused layout with space for the whole column, including its transparent area.
    let mut scene = Scene::new(directory, skin, screen, 100, 1.0);
    layout::visibility_tests::install(&mut scene.app);
    scene
        .app
        .add_systems(Update, crate::skinned::frames.before(crate::skinned::apply));
    let [chat, target] = scene
        .app
        .world_mut()
        .run_system_once(|mut commands: Commands| {
            [WindowId::Chat, WindowId::Target].map(|id| frame(&mut commands, id, Node::default()))
        })
        .unwrap();
    scene.settle();
    let effects = scene.neighbors[1];
    let compass = effects_neighbour_frames(&mut scene);
    for entity in [chat, target, effects, compass] {
        let world = scene.app.world();
        assert_ne!(world.get::<Node>(entity).unwrap().display, Display::None);
        assert_ne!(world.get::<Visibility>(entity), Some(&Visibility::Hidden));
        assert!(
            scene
                .app
                .world()
                .get::<crate::skinned::Drawn>(entity)
                .is_some()
        );
        assert!(
            scene
                .app
                .world()
                .get::<InheritedVisibility>(entity)
                .unwrap()
                .get()
        );
        assert!(scene.rect(entity).size().min_element() > 0.);
    }
    let size = scene.rect(effects).size();
    let fixed = fitted_pair(&mut scene, skin, [chat, target]);
    let compass_fixed = scene.rect(compass);
    scene.enable();
    effects_clear(&scene, size);
    let settled = scene.rect(effects);
    assert_eq!(
        [chat, target].map(|entity| scene.rect(entity)),
        fixed,
        "{skin} {screen:?} neighbours changed during arrangement"
    );
    for other in fixed {
        assert!(
            !overlaps(settled, other),
            "{skin} {screen:?} Effects {settled:?}, neighbour {other:?}"
        );
    }
    scene.settle();
    assert_eq!(scene.rect(effects), settled);
    assert_eq!(effects_neighbour_frames(&mut scene), compass);
    assert_eq!(
        scene.rect(compass),
        compass_fixed,
        "{skin} {screen:?} compass changed"
    );
}

// Check lifecycle ownership, not logical Shown flags for permanent HUD roots.
fn effects_neighbour_frames(scene: &mut Scene) -> Entity {
    assert!(
        !scene
            .app
            .world()
            .resource::<Shown>()
            .is_open(WindowId::ShortEffects)
    );
    assert!(
        scene.app.world().get_entity(scene.neighbors[2]).is_err(),
        "the real frame owner must remove the closed Songs instance"
    );
    let world = scene.app.world_mut();
    let frames: Vec<_> = world
        .query_filtered::<(Entity, &WindowId), With<Frame>>()
        .iter(world)
        .map(|(entity, id)| (entity, *id))
        .collect();
    let mut actual: Vec<_> = frames.iter().map(|(_, id)| *id).collect();
    actual.sort_unstable();
    let mut expected = [
        WindowId::ActionsWindow,
        WindowId::Group,
        WindowId::Effects,
        WindowId::Status,
        WindowId::Chat,
        WindowId::Target,
        WindowId::Compass,
    ];
    expected.sort_unstable();
    assert_eq!(
        actual, expected,
        "unexpected focused frame-owner roots: {frames:?}"
    );
    for (entity, id) in &frames {
        if matches!(id, WindowId::Chat | WindowId::Target) {
            assert_ne!(world.get::<Node>(*entity).unwrap().display, Display::None);
            assert_ne!(world.get::<Visibility>(*entity), Some(&Visibility::Hidden));
            assert!(world.get::<InheritedVisibility>(*entity).unwrap().get());
            assert!(
                world
                    .get::<ComputedNode>(*entity)
                    .unwrap()
                    .size()
                    .min_element()
                    > 0.
            );
        }
    }
    frames
        .into_iter()
        .find_map(|(entity, id)| (id == WindowId::Compass).then_some(entity))
        .expect("the default-open Compass is built by the real frame owner")
}

fn installed_case(directory: &std::path::Path, skin: &str, size: UVec2, show_hidden: bool) {
    let mut scene = Scene::new(directory, skin, size, 100, 1.0);
    scene
        .app
        .world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .qol
        .set(eq_client_core::qol::Fix::HiddenWindows, show_hidden);
    scene.settle();
    let effects_size = scene.rect(scene.neighbors[1]).size();
    let before = scene.rect(scene.actions).size();
    scene.enable();
    scene.clear();
    assert_eq!(scene.rect(scene.actions).size(), before);
    if size.x <= 1000 {
        effects_clear(&scene, effects_size);
    }
    assert!(
        !scene
            .app
            .world()
            .get::<Frame>(scene.actions)
            .unwrap()
            .placed()
    );
    assert!(!scene.app.world().resource::<Layouts>().0[&WindowId::ActionsWindow].placed);
    cycles::round_trip(&mut scene);
    scene.clear();
    // A later explicit choice is authoritative even if it overlaps again.
    let position = scene.rect(scene.launcher).min / scene.app.world().resource::<UiScale>().0;
    scene
        .app
        .insert_resource(Moves(vec![(WindowId::ActionsWindow, position)]));
    scene
        .app
        .world_mut()
        .run_system_once(scripted_moves)
        .unwrap();
    scene.settle();
    cycles::round_trip(&mut scene);
    let saved = scene.edges(scene.actions);
    assert!(
        scene
            .app
            .world()
            .get::<Frame>(scene.actions)
            .unwrap()
            .placed()
    );
    scene.settle();
    assert_eq!(scene.edges(scene.actions), saved);
}

// Exercise a cold launcher measurement against real installed frame sizes.
fn installed_launcher_readiness(directory: &std::path::Path, skin: &str, screen: UVec2) {
    let mut scene = Scene::new(directory, skin, screen, 100, 1.0);
    layout::visibility_tests::install(&mut scene.app);
    scene
        .app
        .add_systems(Update, crate::skinned::frames.before(crate::skinned::apply));
    scene.settle();
    let initial = scene.rect(scene.actions);
    let group = scene.rect(scene.neighbors[0]);
    let launcher = scene.rect(scene.launcher);
    let measured_launcher = *scene
        .app
        .world()
        .get::<ComputedNode>(scene.launcher)
        .unwrap();
    assert!(initial.size().min_element() > 0. && launcher.size().min_element() > 0.);
    assert!(
        overlaps(initial, group),
        "readiness precondition: {skin} {screen:?}, Actions {initial:?}, Group {group:?}, launcher {launcher:?}"
    );
    let fitted = initial.min.clamp(
        Vec2::ZERO,
        (screen.as_vec2() - initial.size()).max(Vec2::ZERO),
    );
    // Each pass first obtains fresh UI layout. Only the launcher size is then
    // made unavailable, modelling a query with no usable launcher measurement.
    for _ in 0..5 {
        scene.app.update();
        scene
            .app
            .world_mut()
            .get_mut::<ComputedNode>(scene.launcher)
            .unwrap()
            .size = Vec2::ZERO;
        scene
            .app
            .world_mut()
            .run_system_once(layout::constrain)
            .unwrap();
        assert_eq!(
            &scene.edges(scene.actions)[..2],
            &[px(fitted.x), px(fitted.y)],
            "unready launcher: {skin} {screen:?}, initial {initial:?}, Group {group:?}, launcher {launcher:?}"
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
    // Restore the actual previously obtained measurement. Normal layout then
    // continues; no timing assumption about a cached layout is needed here.
    scene
        .app
        .world_mut()
        .entity_mut(scene.launcher)
        .insert(measured_launcher);
    scene.enable();
    assert_eq!(scene.rect(scene.launcher), launcher);
    assert_eq!(scene.rect(scene.actions).size(), initial.size());
    assert!(
        !scene
            .app
            .world()
            .resource::<Shown>()
            .is_open(WindowId::ShortEffects)
    );
    assert!(scene.app.world().get_entity(scene.neighbors[2]).is_err());
    assert_actions_avoid_measured_obstacles(&mut scene);
    let settled = scene.rect(scene.actions);
    scene.settle();
    assert_eq!(scene.rect(scene.actions), settled);
    assert_actions_avoid_measured_obstacles(&mut scene);
}

fn assert_actions_avoid_measured_obstacles(scene: &mut Scene) {
    let actions = scene.rect(scene.actions);
    assert!(actions.min.cmpge(Vec2::ZERO).all() && actions.max.cmple(scene.screen.as_vec2()).all());
    assert!(
        !overlaps(actions, scene.rect(scene.launcher)),
        "Actions {actions:?}, launcher {:?}",
        scene.rect(scene.launcher)
    );
    let world = scene.app.world_mut();
    for (entity, id, node, measured, transform, inherited, visible) in world
        .query_filtered::<(
            Entity,
            &WindowId,
            &Node,
            &ComputedNode,
            &UiGlobalTransform,
            Option<&InheritedVisibility>,
            Option<&Visibility>,
        ), With<Frame>>()
        .iter(world)
    {
        if entity == scene.actions
            || node.display == Display::None
            || visible == Some(&Visibility::Hidden)
            || inherited.is_some_and(|value| !value.get())
            || !measured.size().is_finite()
            || measured.size().min_element() <= 0.
            || !transform.translation.is_finite()
        {
            continue;
        }
        let other = Rect::from_center_size(transform.translation, measured.size());
        assert!(
            !overlaps(actions, other),
            "Actions {actions:?}, measured {id:?} {entity:?}: {other:?}"
        );
    }
    assert!(!world.get::<Frame>(scene.actions).unwrap().placed());
}
