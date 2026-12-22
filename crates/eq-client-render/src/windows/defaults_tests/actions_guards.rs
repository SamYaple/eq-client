use super::*;

#[test]
fn measured_actions_do_not_invent_space_or_resize_a_crowded_layout() {
    let install = Install::new("crowded", DEFAULTS);
    let mut scene = Scene::new(&install.0, "default", UVec2::new(1000, 900), 100, 1.0);
    scene.settle();
    let group = scene.neighbors[0];
    *scene.app.world_mut().get_mut::<Node>(group).unwrap() = Node {
        position_type: PositionType::Absolute,
        left: px(0),
        top: px(0),
        width: px(1000),
        height: px(900),
        ..default()
    };
    scene
        .app
        .world_mut()
        .get_mut::<Frame>(group)
        .unwrap()
        .placed = true;
    scene.settle();
    let before = scene.rect(scene.actions);
    let group_before = scene.rect(group);
    assert!(overlaps(before, scene.rect(scene.launcher)));
    scene.enable();
    cycles::round_trip(&mut scene);
    assert_eq!(scene.rect(scene.actions), before);
    assert_eq!(scene.rect(group), group_before);
    assert!(
        !scene
            .app
            .world()
            .get::<Frame>(scene.actions)
            .unwrap()
            .placed()
    );
}

#[test]
fn measured_actions_avoid_placed_neighbors_without_moving_them() {
    let install = Install::new("neighbors", DEFAULTS);
    let mut scene = Scene::new(&install.0, "default", UVec2::new(800, 600), 100, 1.0);
    scene.settle();
    for entity in scene.neighbors {
        scene
            .app
            .world_mut()
            .get_mut::<Frame>(entity)
            .unwrap()
            .placed = true;
    }
    let neighbors = scene.neighbors.map(|entity| scene.rect(entity));
    scene.enable();
    scene.clear();
    for (entity, before) in scene.neighbors.into_iter().zip(neighbors) {
        assert_eq!(scene.rect(entity), before);
    }
}

#[test]
fn measured_actions_ignore_hidden_missing_and_fallback_surfaces() {
    let install = Install::new("unavailable", DEFAULTS);
    for case in [
        "actions hidden",
        "launcher hidden",
        "launcher missing",
        "fallback",
    ] {
        let mut scene = Scene::new(&install.0, "default", UVec2::new(1000, 900), 100, 1.0);
        scene.settle();
        let before = scene.edges(scene.actions);
        match case {
            "actions hidden" => {
                scene
                    .app
                    .world_mut()
                    .entity_mut(scene.actions)
                    .insert(Visibility::Hidden);
            }
            "launcher hidden" => {
                scene
                    .app
                    .world_mut()
                    .entity_mut(scene.launcher)
                    .insert(Visibility::Hidden);
            }
            "launcher missing" => {
                scene.app.world_mut().despawn(scene.launcher);
            }
            _ => {
                scene
                    .app
                    .world_mut()
                    .resource_mut::<crate::ViewerSettings>()
                    .0
                    .eq_directory = None;
                scene
                    .app
                    .world_mut()
                    .entity_mut(scene.actions)
                    .remove::<crate::skinned::Drawn>();
            }
        }
        scene.enable();
        assert_eq!(scene.edges(scene.actions), before, "{case}");
    }
}

#[test]
fn unmeasured_or_nonfinite_launcher_bounds_do_not_move_actions() {
    let install = Install::new("invalid", DEFAULTS);
    for size in [
        Vec2::ZERO,
        Vec2::new(0.0, 42.0),
        Vec2::new(42.0, 0.0),
        Vec2::new(-1.0, 42.0),
        Vec2::new(42.0, -1.0),
        Vec2::splat(f32::NAN),
        Vec2::new(f32::NAN, 42.0),
        Vec2::new(42.0, f32::NAN),
        Vec2::splat(f32::INFINITY),
        Vec2::new(f32::INFINITY, 42.0),
        Vec2::new(42.0, f32::INFINITY),
    ] {
        let mut scene = Scene::new(&install.0, "default", UVec2::new(1000, 900), 100, 1.0);
        scene.settle();
        let before = scene.edges(scene.actions);
        // Corrupt only the launcher measurement to exercise rejection; ordinary
        // positioning tests above obtain all sizes from real UI layout.
        scene
            .app
            .world_mut()
            .get_mut::<ComputedNode>(scene.launcher)
            .unwrap()
            .size = size;
        scene
            .app
            .world_mut()
            .run_system_once(layout::constrain)
            .unwrap();
        assert_eq!(scene.edges(scene.actions), before);
    }
    for translation in [
        Vec2::new(f32::NAN, 0.0),
        Vec2::new(0.0, f32::NAN),
        Vec2::new(f32::INFINITY, 0.0),
        Vec2::new(0.0, f32::INFINITY),
    ] {
        let mut scene = Scene::new(&install.0, "default", UVec2::new(1000, 900), 100, 1.0);
        scene.settle();
        let before = scene.edges(scene.actions);
        *scene
            .app
            .world_mut()
            .get_mut::<UiGlobalTransform>(scene.launcher)
            .unwrap() = UiGlobalTransform::from_translation(translation);
        scene
            .app
            .world_mut()
            .run_system_once(layout::constrain)
            .unwrap();
        assert_eq!(scene.edges(scene.actions), before);
    }
}

#[test]
fn measured_actions_wait_for_a_drag_and_preserve_its_completed_placement() {
    let install = Install::new("drag", DEFAULTS);
    let mut scene = Scene::new(&install.0, "default", UVec2::new(1000, 900), 100, 1.0);
    scene.settle();
    let before = scene.edges(scene.actions);
    let size = scene.rect(scene.actions).size();
    scene.app.world_mut().resource_mut::<DragState>().active = Some(ActiveDrag {
        frame: scene.actions,
        cursor: Vec2::ZERO,
        origin: Vec2::ZERO,
        inverse_scale: 1.0,
        inverse: bevy::math::Affine2::IDENTITY,
        cursor_physical: Vec2::ZERO,
        scripted: false,
        basis: Mat2::IDENTITY,
        size,
        edges: None,
        layout_revision: 0,
        resize_scope: None,
        minimized: false,
    });
    scene.enable();
    assert_eq!(scene.edges(scene.actions), before);
    scene.app.world_mut().resource_mut::<DragState>().active = None;
    // The common placement routine used by completed drag/script paths marks it
    // explicit. This is not a synthetic claim that pointer events were replayed.
    let actions = scene.actions;
    scene
        .app
        .world_mut()
        .run_system_once(move |mut frames: Query<(&mut Node, &mut Frame)>| {
            let (mut node, mut state) = frames.get_mut(actions).unwrap();
            put(
                &mut node,
                &mut state,
                Vec2::new(876.0, 712.0),
                Vec2::new(876.0, 713.0),
            );
        })
        .unwrap();
    scene.settle();
    cycles::round_trip(&mut scene);
    assert_eq!(scene.edges(scene.actions), before);
    assert!(
        scene
            .app
            .world()
            .get::<Frame>(scene.actions)
            .unwrap()
            .placed()
    );
    assert!(overlaps(
        scene.rect(scene.actions),
        scene.rect(scene.launcher)
    ));
}
