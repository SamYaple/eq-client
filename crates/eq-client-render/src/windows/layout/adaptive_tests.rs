//! Measured position intent and full-window launcher controls; no game or GPU.
use super::super::{WindowId, menu, pointer::PointerUi};
use super::*;
use bevy::{
    app::{HierarchyPropagatePlugin, PropagateSet, TaskPoolPlugin},
    camera::{ComputedCameraValues, RenderTargetInfo},
    ecs::system::RunSystemOnce,
    ui::{
        ComputedStackIndex, ui_layout_system, ui_surface::UiSurface,
        update::propagate_ui_target_cameras,
    },
    window::PrimaryWindow,
};

struct Scene {
    app: App,
    window: Entity,
    camera: Entity,
    launcher: Entity,
}

impl Scene {
    fn new() -> Self {
        let mut app = crate::testing::app();
        let world = app.world_mut();
        let window = world
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(world)
            .unwrap();
        world.get_mut::<Window>(window).unwrap().resolution =
            bevy::window::WindowResolution::new(1000, 900).with_scale_factor_override(1.0);
        world.run_system_once(menu::spawn).unwrap();
        let launcher = world
            .query_filtered::<Entity, With<menu::Launcher>>()
            .single(world)
            .unwrap();
        world.entity_mut(launcher).insert(ComputedStackIndex(99));
        app.add_plugins(TaskPoolPlugin::default())
            .add_plugins(HierarchyPropagatePlugin::<ComputedUiTargetCamera>::new(
                PostUpdate,
            ))
            .add_plugins(HierarchyPropagatePlugin::<ComputedUiRenderTargetInfo>::new(
                PostUpdate,
            ))
            .init_resource::<UiSurface>()
            .init_resource::<bevy::text::RemSize>()
            .init_resource::<bevy::text::TextPipeline>()
            .init_resource::<bevy::text::FontCx>()
            .init_resource::<bevy::text::ScaleCx>()
            .insert_resource(UiScale(1.0))
            .add_systems(
                PostUpdate,
                (
                    propagate_ui_target_cameras,
                    ui_layout_system.in_set(bevy::ui::UiSystems::Layout),
                )
                    .chain(),
            )
            .configure_sets(
                PostUpdate,
                PropagateSet::<ComputedUiTargetCamera>::default()
                    .after(propagate_ui_target_cameras)
                    .before(ui_layout_system),
            )
            .configure_sets(
                PostUpdate,
                PropagateSet::<ComputedUiRenderTargetInfo>::default()
                    .after(propagate_ui_target_cameras)
                    .before(ui_layout_system),
            )
            .add_systems(PostUpdate, remember.before(ui_layout_system));
        super::visibility_tests::install(&mut app);
        super::install_constraint(&mut app);
        let camera = app
            .world_mut()
            .spawn((
                Camera2d,
                Camera {
                    computed: ComputedCameraValues {
                        target_info: Some(RenderTargetInfo {
                            physical_size: UVec2::new(1000, 900),
                            scale_factor: 1.0,
                        }),
                        ..default()
                    },
                    ..default()
                },
            ))
            .id();
        Self {
            app,
            window,
            camera,
            launcher,
        }
    }

    fn panel(&mut self, id: WindowId, position: Vec2, size: Vec2, placed: bool) -> Entity {
        let entity = self
            .app
            .world_mut()
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: px(position.x),
                    top: px(position.y),
                    width: px(size.x),
                    height: px(size.y),
                    ..default()
                },
                Frame {
                    placed,
                    ..default()
                },
                id,
                BackgroundColor::default(),
                BorderColor::default(),
                ComputedStackIndex(100),
            ))
            .id();
        self.app
            .world_mut()
            .entity_mut(entity)
            .insert((LayoutKey(id), DragHandle(entity)));
        entity
    }

    fn settle(&mut self) {
        for _ in 0..5 {
            self.app.update();
        }
    }

    fn resize(&mut self, size: UVec2) {
        self.canvas(size);
        self.settle();
    }

    fn canvas(&mut self, size: UVec2) {
        self.app
            .world_mut()
            .get_mut::<Window>(self.window)
            .unwrap()
            .resolution
            .set_physical_resolution(size.x, size.y);
        // Feed the full physical target to Bevy's real CPU UI layout. This
        // fixture does not claim to exercise OS window events or GPU surfaces.
        self.app
            .world_mut()
            .get_mut::<Camera>(self.camera)
            .unwrap()
            .computed
            .target_info
            .as_mut()
            .unwrap()
            .physical_size = size;
    }

    fn rect(&self, entity: Entity) -> Rect {
        let world = self.app.world();
        Rect::from_center_size(
            world.get::<UiGlobalTransform>(entity).unwrap().translation,
            world.get::<ComputedNode>(entity).unwrap().size(),
        )
    }

    fn hit(&mut self, point: Vec2) -> Option<Entity> {
        self.app
            .world_mut()
            .run_system_once(move |ui: PointerUi| ui.top_at(point))
            .unwrap()
    }
}

/// The inventory is there all the time and only shows as it opens. Where it
/// has to make room, its first picture is already in its new place, with all
/// that lies in it.
#[test]
fn a_window_that_makes_room_shows_in_its_new_place_at_once() {
    for scale in [1.0, 1.5] {
        let mut scene = Scene::new();
        scene.app.world_mut().resource_mut::<UiScale>().0 = scale;
        let merchant = scene.panel(
            WindowId::Merchant,
            Vec2::new(150.0, 60.0),
            Vec2::new(200.0, 300.0),
            true,
        );
        let inventory = scene.panel(
            WindowId::Inventory,
            Vec2::new(101.0, 51.0),
            Vec2::new(250.0, 250.0),
            false,
        );
        let world = scene.app.world_mut();
        for window in [merchant, inventory] {
            world
                .entity_mut(window)
                .insert(crate::skinned::Drawn::default());
        }
        let slot = world
            .spawn((
                Node {
                    width: px(40),
                    height: px(40),
                    ..default()
                },
                ChildOf(inventory),
            ))
            .id();
        let show = |scene: &mut Scene, display| {
            let world = scene.app.world_mut();
            world.get_mut::<Node>(inventory).unwrap().display = display;
        };
        show(&mut scene, Display::None);
        scene.settle();
        let opening = Vec2::new(101.0, 51.0) * scale;
        show(&mut scene, Display::Flex);
        scene.app.update();
        let first = [inventory, slot].map(|node| scene.rect(node));
        assert!(first[0].min.distance(opening) > 1.0, "it makes room");
        assert!(!apart::overlaps(first[0], scene.rect(merchant)));
        scene.settle();
        assert_eq!([inventory, slot].map(|node| scene.rect(node)), first);
    }
}

#[test]
fn ui_scale_round_trip_restores_canonical_positions_without_rebuilding_frames() {
    let mut scene = Scene::new();
    let chat = scene.panel(
        WindowId::Chat,
        Vec2::new(500.0, 650.0),
        Vec2::new(421.0, 200.0),
        false,
    );
    scene.settle();
    let original = scene.rect(chat);
    for scale in [1.5, 0.75, 1.0] {
        scene.app.world_mut().resource_mut::<UiScale>().0 = scale;
        scene.settle();
    }
    assert_eq!(scene.rect(chat), original);
    assert!(!scene.app.world().get::<Frame>(chat).unwrap().placed());
}

#[test]
fn temporary_fit_never_replaces_a_saved_explicit_position() {
    let mut scene = Scene::new();
    let chat = scene.panel(
        WindowId::Chat,
        Vec2::new(500.0, 650.0),
        Vec2::new(421.0, 200.0),
        true,
    );
    scene.settle();
    scene.app.world_mut().resource_mut::<UiScale>().0 = 1.5;
    scene.settle();
    let saved = scene.app.world().resource::<Layouts>().0[&WindowId::Chat];
    assert_eq!(saved.edges, [px(500), px(650), Val::Auto, Val::Auto]);
    scene.app.world_mut().resource_mut::<UiScale>().0 = 1.0;
    scene.settle();
    assert_eq!(scene.rect(chat).min, Vec2::new(500.0, 650.0));
}

#[test]
fn full_window_launcher_resize_distinguishes_actual_bounds_from_occlusion() {
    let mut scene = Scene::new();
    let cover = scene.panel(
        WindowId::Target,
        Vec2::new(850.0, 760.0),
        Vec2::new(150.0, 140.0),
        true,
    );
    scene.settle();
    scene.resize(UVec2::new(800, 600));
    let eq = scene.rect(scene.launcher);
    assert_eq!(
        eq,
        Rect::from_corners(Vec2::new(746.0, 546.0), Vec2::new(788.0, 588.0))
    );
    // A reachable clamped frame can cover EQ: absence alone is not evidence
    // that the launcher failed to follow the resized full-window target.
    assert_eq!(scene.hit(eq.center()), Some(cover));
    scene
        .app
        .world_mut()
        .get_mut::<Node>(cover)
        .unwrap()
        .display = Display::None;
    scene.settle();
    assert_eq!(scene.hit(eq.center()), Some(scene.launcher));
}

#[test]
fn individual_reachability_does_not_prove_group_chat_or_hotbar_gem_separation() {
    let mut scene = Scene::new();
    let chat = scene.panel(
        WindowId::Chat,
        Vec2::new(500.0, 400.0),
        Vec2::new(300.0, 200.0),
        false,
    );
    let group = scene.panel(
        WindowId::Group,
        Vec2::new(850.0, 620.0),
        Vec2::new(147.0, 204.0),
        false,
    );
    let gems = scene.panel(
        WindowId::Spells,
        Vec2::new(0.0, 100.0),
        Vec2::new(130.0, 400.0),
        false,
    );
    let hotbar = scene.panel(
        WindowId::Actions,
        Vec2::new(0.0, 700.0),
        Vec2::new(215.0, 215.0),
        false,
    );
    scene.settle();
    scene.resize(UVec2::new(800, 600));
    assert!(super::apart::overlaps(scene.rect(group), scene.rect(chat)));
    assert!(super::apart::overlaps(scene.rect(hotbar), scene.rect(gems)));
    for entity in [chat, group, gems, hotbar] {
        let rect = scene.rect(entity);
        assert!(rect.min.cmpge(Vec2::ZERO).all());
        assert!(rect.max.cmple(Vec2::new(800.0, 600.0)).all());
    }
    // These are explicit fixture source rectangles, not recovered live flags.
    // A packing policy cannot be inferred merely from an in-bounds result.
}

#[test]
fn a_deliberate_placement_at_the_fitted_position_replaces_only_that_intent() {
    let mut scene = Scene::new();
    let chat = scene.panel(
        WindowId::Chat,
        Vec2::new(500.0, 650.0),
        Vec2::new(421.0, 200.0),
        true,
    );
    scene.settle();
    scene.app.world_mut().resource_mut::<UiScale>().0 = 1.5;
    scene.settle();
    let fitted = scene.rect(chat).min / 1.5;
    let world = scene.app.world_mut();
    world
        .run_system_once(move |mut frames: Query<(&mut Node, &mut Frame)>| {
            let (mut node, mut state) = frames.get_mut(chat).unwrap();
            super::super::put(&mut node, &mut state, fitted, Vec2::new(1000.0, 900.0));
        })
        .unwrap();
    scene.settle();
    scene.app.world_mut().resource_mut::<UiScale>().0 = 1.0;
    scene.settle();
    assert!((scene.rect(chat).min - fitted).abs().max_element() <= 1.0);
    let saved = scene.app.world().resource::<Layouts>().0[&WindowId::Chat];
    assert_eq!(
        (saved.edges[0], saved.edges[1]),
        (px(fitted.x), px(fitted.y))
    );
    assert!(saved.placed);
}

#[test]
fn replacement_frames_restore_canonical_explicit_positions_after_a_temporary_fit() {
    let mut scene = Scene::new();
    let chat = scene.panel(
        WindowId::Chat,
        Vec2::new(500.0, 650.0),
        Vec2::new(421.0, 200.0),
        true,
    );
    scene.settle();
    scene.app.world_mut().resource_mut::<UiScale>().0 = 1.5;
    scene.settle();
    scene.app.world_mut().despawn(chat);
    let replacement = scene.panel(WindowId::Chat, Vec2::ZERO, Vec2::new(421.0, 200.0), false);
    scene.settle();
    scene.app.world_mut().resource_mut::<UiScale>().0 = 1.0;
    scene.settle();
    assert_eq!(scene.rect(replacement).min, Vec2::new(500.0, 650.0));
    assert!(
        scene
            .app
            .world()
            .get::<Frame>(replacement)
            .unwrap()
            .placed()
    );
}

pub(in crate::windows) fn installed_position_round_trips_preserve_children_choices_and_the_full_window_launcher()
 {
    let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    for skin in ["default", "velious"] {
        let mut scene = Scene::new();
        scene
            .app
            .world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .eq_directory = Some(directory.clone());
        scene
            .app
            .world_mut()
            .resource_mut::<crate::skin::UiSkin>()
            .0 = skin.into();
        scene.app.add_systems(Update, crate::skinned::apply);
        let panels = [
            WindowId::Group,
            WindowId::Chat,
            WindowId::Spells,
            WindowId::Actions,
            WindowId::Effects,
        ]
        .map(|id| scene.panel(id, Vec2::ZERO, Vec2::splat(100.0), false));
        scene.settle();
        let original = panels.map(|entity| scene.rect(entity));
        let children = panels.map(|entity| {
            scene
                .app
                .world()
                .get::<Children>(entity)
                .unwrap()
                .iter()
                .collect::<Vec<_>>()
        });
        for scale in [1.5, 0.75, 1.0] {
            scene.app.world_mut().resource_mut::<UiScale>().0 = scale;
            scene.settle();
        }
        for (index, entity) in panels.iter().copied().enumerate() {
            assert_eq!(scene.rect(entity), original[index]);
        }
        scene.resize(UVec2::new(800, 600));
        assert_eq!(
            scene.rect(scene.launcher),
            Rect::from_corners(Vec2::new(746.0, 546.0), Vec2::new(788.0, 588.0))
        );
        scene.resize(UVec2::new(1000, 900));
        for (index, entity) in panels.iter().copied().enumerate() {
            assert_eq!(scene.rect(entity), original[index]);
            assert_eq!(
                scene
                    .app
                    .world()
                    .get::<Children>(entity)
                    .unwrap()
                    .iter()
                    .collect::<Vec<_>>(),
                children[index]
            );
            assert!(!scene.app.world().get::<Frame>(entity).unwrap().placed());
            scene
                .app
                .world_mut()
                .get_mut::<Node>(entity)
                .unwrap()
                .display = Display::None;
        }
        scene.settle();
        // Do not mistake an authored Effects collision for a resize failure.
        // With HUD occlusion removed, the ordinary pointer path reaches EQ.
        assert_eq!(
            scene.hit(scene.rect(scene.launcher).center()),
            Some(scene.launcher)
        );
    }
}

#[test]
fn no_room_and_hidden_frames_keep_the_original_intent_and_size() {
    let mut scene = Scene::new();
    let panel = scene.panel(
        WindowId::Map,
        Vec2::new(40.0, 80.0),
        Vec2::new(900.0, 700.0),
        true,
    );
    scene.settle();
    let original = scene.rect(panel);
    scene.app.world_mut().resource_mut::<UiScale>().0 = 1.5;
    scene.settle();
    assert_eq!(scene.rect(panel).min, Vec2::ZERO);
    scene
        .app
        .world_mut()
        .get_mut::<Node>(panel)
        .unwrap()
        .display = Display::None;
    scene.app.world_mut().resource_mut::<UiScale>().0 = 1.0;
    scene.settle();
    assert_eq!(
        scene.app.world().resource::<Layouts>().0[&WindowId::Map].edges,
        [px(40), px(80), Val::Auto, Val::Auto]
    );
    scene
        .app
        .world_mut()
        .get_mut::<Node>(panel)
        .unwrap()
        .display = Display::Flex;
    scene.settle();
    assert_eq!(scene.rect(panel), original);
    let settled = scene.rect(panel);
    scene.settle();
    assert_eq!(scene.rect(panel), settled);
}

#[test]
fn scale_round_trips_use_the_measured_desktop_factor_without_rewriting_intent() {
    for desktop in [1.0, 1.5, 2.0] {
        let mut scene = Scene::new();
        scene
            .app
            .world_mut()
            .get_mut::<Window>(scene.window)
            .unwrap()
            .resolution
            .set_scale_factor_override(Some(desktop));
        scene
            .app
            .world_mut()
            .get_mut::<Camera>(scene.camera)
            .unwrap()
            .computed
            .target_info
            .as_mut()
            .unwrap()
            .scale_factor = desktop;
        let panel = scene.panel(
            WindowId::Chat,
            Vec2::new(300.0, 200.0),
            Vec2::new(200.0, 100.0),
            true,
        );
        scene.settle();
        let original = scene.rect(panel);
        for scale in [1.5, 0.75, 1.0] {
            scene.app.world_mut().resource_mut::<UiScale>().0 = scale;
            scene.settle();
        }
        assert_eq!(scene.rect(panel), original);
        assert_eq!(
            scene.app.world().resource::<Layouts>().0[&WindowId::Chat].edges,
            [px(300), px(200), Val::Auto, Val::Auto]
        );
    }
}

#[test]
fn first_visible_frame_fits_after_current_visibility_propagation() {
    let mut scene = Scene::new();
    let panel = scene.panel(
        WindowId::Chat,
        Vec2::new(950.0, 850.0),
        Vec2::new(200.0, 100.0),
        true,
    );
    assert!(
        !scene
            .app
            .world()
            .get::<InheritedVisibility>(panel)
            .unwrap()
            .get()
    );
    scene.app.update();
    assert!(
        scene
            .app
            .world()
            .get::<InheritedVisibility>(panel)
            .unwrap()
            .get()
    );
    let node = scene.app.world().get::<Node>(panel).unwrap();
    assert_eq!((node.left, node.top), (px(800), px(800)));
    assert_eq!(
        scene.app.world().resource::<Layouts>().0[&WindowId::Chat].edges,
        [px(950), px(850), Val::Auto, Val::Auto]
    );
}

#[test]
fn inherited_hidden_parent_preserves_intent_and_reveal_fits_without_extra_updates() {
    let mut scene = Scene::new();
    let parent = scene
        .app
        .world_mut()
        .spawn((
            Node {
                width: percent(100),
                height: percent(100),
                ..default()
            },
            Visibility::Hidden,
        ))
        .id();
    let panel = scene.panel(
        WindowId::Chat,
        Vec2::new(950.0, 850.0),
        Vec2::new(200.0, 100.0),
        true,
    );
    scene
        .app
        .world_mut()
        .entity_mut(panel)
        .insert(ChildOf(parent));
    scene.app.update();
    assert!(
        !scene
            .app
            .world()
            .get::<InheritedVisibility>(panel)
            .unwrap()
            .get()
    );
    let node = scene.app.world().get::<Node>(panel).unwrap();
    assert_eq!((node.left, node.top), (px(950), px(850)));
    assert!(
        scene
            .app
            .world()
            .get::<Frame>(panel)
            .unwrap()
            .position_fit
            .is_none()
    );
    *scene.app.world_mut().get_mut::<Visibility>(parent).unwrap() = Visibility::Visible;
    scene.app.update();
    assert!(
        scene
            .app
            .world()
            .get::<InheritedVisibility>(panel)
            .unwrap()
            .get()
    );
    let node = scene.app.world().get::<Node>(panel).unwrap();
    assert_eq!((node.left, node.top), (px(800), px(800)));
}

#[test]
fn explicitly_hidden_or_unlaid_out_frames_keep_canonical_intent_on_reveal() {
    let mut scene = Scene::new();
    let panel = scene.panel(
        WindowId::Chat,
        Vec2::new(950.0, 850.0),
        Vec2::new(200.0, 100.0),
        true,
    );
    scene.app.update();
    *scene.app.world_mut().get_mut::<Visibility>(panel).unwrap() = Visibility::Hidden;
    scene.canvas(UVec2::new(600, 400));
    scene.app.update();
    let node = scene.app.world().get::<Node>(panel).unwrap();
    assert_eq!((node.left, node.top), (px(800), px(800)));
    *scene.app.world_mut().get_mut::<Visibility>(panel).unwrap() = Visibility::Visible;
    scene.app.update();
    let node = scene.app.world().get::<Node>(panel).unwrap();
    assert_eq!((node.left, node.top), (px(400), px(300)));
    scene
        .app
        .world_mut()
        .get_mut::<Node>(panel)
        .unwrap()
        .display = Display::None;
    scene.app.world_mut().resource_mut::<UiScale>().0 = 1.5;
    scene.app.update();
    assert_eq!(
        scene.app.world().resource::<Layouts>().0[&WindowId::Chat].edges,
        [px(950), px(850), Val::Auto, Val::Auto]
    );
    scene
        .app
        .world_mut()
        .get_mut::<Node>(panel)
        .unwrap()
        .display = Display::Flex;
    scene.app.world_mut().resource_mut::<UiScale>().0 = 1.0;
    scene.canvas(UVec2::new(1400, 1100));
    scene.app.update();
    let node = scene.app.world().get::<Node>(panel).unwrap();
    assert_eq!((node.left, node.top), (px(950), px(850)));
}
