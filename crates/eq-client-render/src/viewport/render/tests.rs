//! Offline engine/layout controls; no native rendering or gameplay claim.
use super::*;
use crate::controls_base::{Button, Interaction};
use bevy::{
    camera::{CameraProjection, ComputedCameraValues, RenderTargetInfo},
    ecs::system::RunSystemOnce,
};

fn orbit() -> crate::OrbitCamera {
    crate::OrbitCamera {
        focus: Vec3::ZERO,
        radius: 10.0,
        yaw: 0.0,
        pitch: 0.0,
        pulled: None,
        view: default(),
        look: 0.0,
    }
}

fn camera(size: UVec2, dpi: f32) -> Camera {
    Camera {
        computed: ComputedCameraValues {
            target_info: Some(RenderTargetInfo {
                physical_size: size,
                scale_factor: dpi,
            }),
            ..default()
        },
        ..default()
    }
}

#[test]
fn world_projection_and_overlay_coordinates_follow_offset_and_scale() {
    for dpi in [1.0, 2.0] {
        for scale in [0.75, 1.0, 1.5, 2.0] {
            let size = UVec2::new(1600, 1200);
            let mut camera = camera(size, dpi);
            let rect = ViewRect {
                x: 400,
                y: 200,
                width: 800,
                height: 600,
            };
            set_view(&mut camera, rect, size);
            let mut projection = PerspectiveProjection::default();
            projection.update(800.0 / dpi, 600.0 / dpi);
            camera.computed.clip_from_view = projection.get_clip_from_view();
            let transform = GlobalTransform::IDENTITY;
            let point = camera
                .world_to_viewport(&transform, Vec3::new(0.0, 0.0, -10.0))
                .unwrap();
            assert!(point.abs_diff_eq(Vec2::new(800.0, 500.0) / dpi, 0.001));
            assert!(
                local(&camera, point, scale)
                    .unwrap()
                    .abs_diff_eq(Vec2::new(400.0, 300.0) / (dpi * scale), 0.001)
            );
            let ray = camera.viewport_to_world(&transform, point).unwrap();
            assert!(ray.direction.abs_diff_eq(Vec3::NEG_Z, 0.001));
            set_view(&mut camera, ViewRect { width: 0, ..rect }, size);
            assert!(!camera.is_active);
            assert!(camera.viewport.is_none());
            assert!(local(&camera, point, scale).is_none());
            set_view(&mut camera, ViewRect::full((size.x, size.y)), size);
            assert!(camera.is_active && camera.viewport.is_none());
        }
    }
}

#[test]
fn outside_fill_is_disjoint_and_never_covers_the_nonempty_view() {
    let size = UVec2::new(80, 60);
    for rect in [
        ViewRect {
            x: 10,
            y: 20,
            width: 40,
            height: 30,
        },
        ViewRect::full((80, 60)),
        ViewRect {
            x: 10,
            y: 20,
            width: 0,
            height: 30,
        },
    ] {
        let sides = borders(size, rect);
        for y in 0..size.y {
            for x in 0..size.x {
                let point = UVec2::new(x, y);
                let count = sides
                    .iter()
                    .filter(|side| point.cmpge(side.min).all() && point.cmplt(side.max).all())
                    .count();
                let inside = !rect.empty()
                    && x >= rect.x
                    && x < rect.x + rect.width
                    && y >= rect.y
                    && y < rect.y + rect.height;
                assert_eq!(count, usize::from(!inside), "{rect:?} at {point:?}");
            }
        }
    }
}

#[test]
fn engine_dpi_rescale_is_corrected_before_projection_consumers() {
    use bevy::{
        asset::AssetEvent,
        render::{camera::camera_system, texture::ManualTextureViews},
        window::{WindowCreated, WindowResized, WindowScaleFactorChanged},
    };
    let mut app = App::new();
    app.init_resource::<State>()
        .init_resource::<Assets<Image>>()
        .init_resource::<ManualTextureViews>()
        .add_message::<WindowResized>()
        .add_message::<WindowCreated>()
        .add_message::<WindowScaleFactorChanged>()
        .add_message::<AssetEvent<Image>>()
        .add_systems(Update, (prepare, camera_system, finish).chain());
    let window = app
        .world_mut()
        .spawn((
            Window {
                resolution: (1600, 1200).into(),
                ..default()
            },
            PrimaryWindow,
        ))
        .id();
    app.world_mut().resource_mut::<State>().command(
        "1200 900 800 600",
        UVec2::new(1600, 1200),
        std::time::Instant::now(),
    );
    let main = app
        .world_mut()
        .spawn((
            Camera3d::default(),
            camera(UVec2::new(1600, 1200), 1.0),
            orbit(),
        ))
        .id();
    app.update();
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .resolution
        .set_scale_factor_override(Some(2.0));
    app.world_mut().write_message(WindowScaleFactorChanged {
        window,
        scale_factor: 2.0,
    });
    app.update();
    let camera = app.world().get::<Camera>(main).unwrap();
    let viewport = camera.viewport.as_ref().unwrap();
    assert_eq!(viewport.physical_position, UVec2::new(800, 600));
    assert_eq!(viewport.physical_size, UVec2::new(800, 600));
    assert_eq!(
        camera.logical_viewport_rect().unwrap(),
        Rect::from_corners(Vec2::new(400.0, 300.0), Vec2::new(800.0, 600.0))
    );
    let Projection::Perspective(projection) = app.world().get::<Projection>(main).unwrap() else {
        panic!("perspective");
    };
    assert!((projection.aspect_ratio - 4.0 / 3.0).abs() < 0.001);
    assert_eq!(camera.clip_from_view(), projection.get_clip_from_view());
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .resolution
        .set_physical_resolution(800, 600);
    app.world_mut().write_message(WindowResized {
        window,
        width: 400.0,
        height: 300.0,
    });
    app.update();
    assert!(app.world().get::<Camera>(main).unwrap().viewport.is_none());
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .resolution
        .set_physical_resolution(1600, 1200);
    app.world_mut().write_message(WindowResized {
        window,
        width: 800.0,
        height: 600.0,
    });
    app.update();
    assert_eq!(
        app.world()
            .get::<Camera>(main)
            .unwrap()
            .viewport
            .as_ref()
            .unwrap()
            .physical_position,
        UVec2::new(800, 600)
    );
}

#[test]
fn full_window_hud_and_clipped_world_overlay_have_separate_camera_owners() {
    let mut app = App::new();
    app.init_resource::<State>()
        .insert_resource(UiScale(1.5))
        .add_systems(Startup, hud)
        .add_systems(Update, (prepare, layout).chain());
    app.world_mut().spawn((
        Window {
            resolution: (1600, 1200).into(),
            ..default()
        },
        PrimaryWindow,
    ));
    let main = app
        .world_mut()
        .spawn((camera(UVec2::new(1600, 1200), 1.0), orbit()))
        .id();
    let label = app.world_mut().spawn((Node::default(), WorldOverlay)).id();
    app.world_mut().resource_mut::<State>().command(
        "200 100 800 600",
        UVec2::new(1600, 1200),
        std::time::Instant::now(),
    );
    app.update();
    let world = app.world_mut();
    let hud = world
        .query_filtered::<Entity, With<HudCamera>>()
        .single(world)
        .unwrap();
    assert!(world.get::<IsDefaultUiCamera>(hud).is_some());
    assert!(world.get::<Camera>(hud).unwrap().viewport.is_none());
    assert_eq!(
        *world.get::<RenderLayers>(hud).unwrap(),
        RenderLayers::none()
    );
    let root = world.get::<ChildOf>(label).unwrap().parent();
    assert_eq!(world.get::<UiTargetCamera>(root).unwrap().0, main);
    assert_eq!(world.get::<Node>(root).unwrap().overflow, Overflow::clip());
    for (_, focus, pickable) in world
        .query_filtered::<(&Border, &FocusPolicy, &Pickable), With<Border>>()
        .iter(world)
    {
        assert_eq!(*focus, FocusPolicy::Pass);
        assert_eq!(*pickable, Pickable::IGNORE);
    }
    world.resource_mut::<State>().command(
        "0 0 0 600",
        UVec2::new(1600, 1200),
        std::time::Instant::now(),
    );
    app.update();
    assert!(!app.world().get::<Camera>(main).unwrap().is_active);
    assert!(app.world().get::<Camera>(hud).unwrap().is_active);
    assert_eq!(
        *app.world().get::<Visibility>(root).unwrap(),
        Visibility::Hidden
    );
    app.world_mut().entity_mut(main).despawn();
    let replacement = app
        .world_mut()
        .spawn((camera(UVec2::new(1600, 1200), 1.0), orbit()))
        .id();
    app.world_mut().resource_mut::<State>().command(
        "reset",
        UVec2::new(1600, 1200),
        std::time::Instant::now(),
    );
    app.update();
    assert_eq!(
        app.world().get::<UiTargetCamera>(root).unwrap().0,
        replacement
    );
    assert_eq!(
        *app.world().get::<Visibility>(root).unwrap(),
        Visibility::Inherited
    );
}

#[test]
#[allow(clippy::too_many_lines)] // One genuine layout/focus fixture at every scale.
fn hud_layout_and_button_focus_survive_a_smaller_world_at_all_scales() {
    use bevy::{
        app::{HierarchyPropagatePlugin, PropagateSet, TaskPoolPlugin},
        input::touch::Touches,
        ui::{
            ui_layout_system,
            ui_surface::UiSurface,
            update::{propagate_ui_target_cameras, update_clipping_system},
        },
    };
    for dpi in [1.0, 2.0] {
        for scale in [0.75, 1.0, 1.5, 2.0] {
            let mut app = App::new();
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
                .init_resource::<bevy::ui::UiStack>()
                .init_resource::<Touches>()
                .init_resource::<ButtonInput<MouseButton>>()
                .init_resource::<State>()
                .insert_resource(UiScale(scale))
                .add_systems(Update, (prepare, layout).chain())
                .add_systems(
                    PostUpdate,
                    (
                        propagate_ui_target_cameras,
                        ui_layout_system,
                        update_clipping_system,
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
                );
            let mut window = Window {
                resolution: (1600, 1200).into(),
                focused: true,
                ..default()
            };
            window.resolution.set_scale_factor_override(Some(dpi));
            let window = app.world_mut().spawn((window, PrimaryWindow)).id();
            app.world_mut().run_system_once(hud).unwrap();
            let world = app.world_mut();
            let hud = world
                .query_filtered::<Entity, With<HudCamera>>()
                .single(world)
                .unwrap();
            world.get_mut::<Camera>(hud).unwrap().computed.target_info = Some(RenderTargetInfo {
                physical_size: UVec2::new(1600, 1200),
                scale_factor: dpi,
            });
            let main = world
                .spawn((camera(UVec2::new(1600, 1200), dpi), orbit()))
                .id();
            let hud_root = world
                .spawn((
                    Node {
                        width: percent(100),
                        height: percent(100),
                        ..default()
                    },
                    FocusPolicy::Pass,
                    InheritedVisibility::VISIBLE,
                ))
                .id();
            let button = world
                .spawn((
                    Button,
                    ChildOf(hud_root),
                    InheritedVisibility::VISIBLE,
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(10),
                        top: px(20),
                        width: px(40),
                        height: px(30),
                        ..default()
                    },
                ))
                .id();
            world.resource_mut::<State>().command(
                "400 200 800 600",
                UVec2::new(1600, 1200),
                std::time::Instant::now(),
            );
            app.update();
            app.update();
            assert_eq!(
                app.world()
                    .get::<ComputedUiTargetCamera>(hud_root)
                    .unwrap()
                    .get(),
                Some(hud)
            );
            assert_eq!(
                app.world().get::<ComputedNode>(hud_root).unwrap().size(),
                Vec2::new(1600.0, 1200.0)
            );
            assert_eq!(
                app.world().get::<ComputedNode>(button).unwrap().size(),
                (Vec2::new(40.0, 30.0) * (dpi * scale)).round()
            );
            let world_root = app
                .world_mut()
                .query_filtered::<Entity, With<OverlayRoot>>()
                .single(app.world())
                .unwrap();
            assert_eq!(
                app.world()
                    .get::<ComputedUiTargetCamera>(world_root)
                    .unwrap()
                    .get(),
                Some(main)
            );
            assert_eq!(
                app.world().get::<ComputedNode>(world_root).unwrap().size(),
                Vec2::new(800.0, 600.0)
            );
            let at = app
                .world()
                .get::<UiGlobalTransform>(button)
                .unwrap()
                .translation
                / dpi;
            app.world_mut()
                .get_mut::<Window>(window)
                .unwrap()
                .set_cursor_position(Some(at));
            *app.world_mut().resource_mut::<bevy::ui::UiStack>() = bevy::ui::UiStack {
                uinodes: vec![button],
                partition: std::iter::once(0..1).collect(),
            };
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .press(MouseButton::Left);
            app.world_mut()
                .run_system_once(bevy::ui::ui_focus_system)
                .unwrap();
            assert_eq!(
                *app.world().get::<Interaction>(button).unwrap(),
                Interaction::Pressed
            );
            app.world_mut().resource_mut::<State>().command(
                "reset",
                UVec2::new(1600, 1200),
                std::time::Instant::now(),
            );
            app.update();
            assert_eq!(
                app.world().get::<ComputedNode>(hud_root).unwrap().size(),
                Vec2::new(1600.0, 1200.0)
            );
            assert!(app.world().get::<Camera>(main).unwrap().viewport.is_none());
        }
    }
}

#[path = "../tests/render_gpu.rs"]
mod gpu;
