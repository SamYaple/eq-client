//! No real device, native handle or surface. Observe the production main-world
//! registration, real camera system, UI schedule boundary and extraction seam.
use super::super::*;
use bevy::{
    app::{AppLabel, MainScheduleOrder, SubApp},
    asset::AssetEvent,
    camera::{CameraUpdateSystems, RenderTarget},
    ecs::system::RunSystemOnce,
    input::keyboard::KeyboardInput,
    picking::PickingSystems,
    render::{camera::camera_system, texture::ManualTextureViews},
    ui::UiSystems,
    window::{WindowRef, WindowResized, WindowScaleFactorChanged},
};

/// Only tests can supply this in place of creating a real RenderDevice.
#[derive(Resource)]
pub(crate) struct SyntheticLimit(pub(crate) Option<u32>);

#[derive(Resource, Default)]
struct Seen(Vec<(&'static str, Entity, UVec2)>);

#[derive(AppLabel, Debug, Clone, Copy, Hash, PartialEq, Eq)]
struct RenderProbe;

#[derive(Resource, Default)]
struct LateResize(Option<(Entity, UVec2)>);

#[derive(Resource, Default)]
struct Payloads(Vec<WindowResized>);

#[allow(clippy::needless_pass_by_value)]
fn late_resize(
    mut pending: ResMut<LateResize>,
    mut windows: Query<&mut Window>,
    mut resized: MessageWriter<WindowResized>,
) {
    if let Some((entity, extent)) = pending.0.take() {
        let mut window = windows.get_mut(entity).unwrap();
        window
            .resolution
            .set_physical_resolution(extent.x, extent.y);
        resized.write(WindowResized {
            window: entity,
            width: window.width(),
            height: window.height(),
        });
    }
}

#[allow(clippy::needless_pass_by_value)]
fn payloads(mut events: MessageReader<WindowResized>, mut seen: ResMut<Payloads>) {
    seen.0.extend(events.read().cloned());
}

fn record(
    phase: &'static str,
    windows: &Query<(Entity, &Window)>,
    cameras: &Query<&Camera>,
    limit: &SyntheticLimit,
    seen: &mut Seen,
    camera_updated: bool,
) {
    for (entity, window) in windows {
        let size = window.resolution.physical_size();
        if let Some(limit) = limit.0.filter(|value| *value > 0) {
            assert!(
                size.x <= limit && size.y <= limit,
                "{phase} received an unsafe window extent {size:?} above {limit}"
            );
            // The pinned renderer's zero-size extraction behavior remains1.
            let extracted = size.max(UVec2::ONE);
            assert!(extracted.x <= limit && extracted.y <= limit);
        }
        seen.0.push((phase, entity, size));
    }
    // Input runs before Bevy refreshes camera target info for this frame.
    // Check its Window extent now; inspect computed targets after camera_system.
    if !camera_updated {
        return;
    }
    for camera in cameras {
        if let (Some(size), Some(limit)) = (
            camera.physical_target_size(),
            limit.0.filter(|value| *value > 0),
        ) {
            assert!(
                size.x <= limit && size.y <= limit,
                "{phase} received an unsafe camera target {size:?} above {limit}"
            );
        }
    }
}

macro_rules! observer {
    ($name:ident, $phase:literal, $camera_updated:literal) => {
        #[allow(clippy::needless_pass_by_value)]
        fn $name(
            windows: Query<(Entity, &Window)>,
            cameras: Query<&Camera>,
            limit: Res<SyntheticLimit>,
            mut seen: ResMut<Seen>,
        ) {
            record(
                $phase,
                &windows,
                &cameras,
                &limit,
                &mut seen,
                $camera_updated,
            );
        }
    };
}
observer!(startup, "first camera", true);
observer!(early_ui, "input UI", false);
observer!(layout, "camera and UI layout", true);
observer!(extraction, "extraction/configuration seam", true);

fn fixture(size: UVec2, limit: Option<u32>, asked: Option<UVec2>) -> (App, Entity) {
    // This same existing composition hook is used by the ordinary app,
    // including launches that never install a --window-size settle writer.
    let mut app = crate::testing::app();
    crate::systems::configure_stages(&mut app);
    app.insert_resource(SyntheticLimit(limit))
        .init_resource::<Seen>()
        .init_resource::<LateResize>()
        .init_resource::<Payloads>()
        .init_resource::<ManualTextureViews>()
        .add_message::<WindowCreated>()
        .add_message::<WindowResized>()
        .add_message::<WindowScaleFactorChanged>()
        .add_message::<KeyboardInput>()
        .add_message::<AssetEvent<Image>>()
        .add_systems(
            PostStartup,
            (
                camera_system.in_set(CameraUpdateSystems),
                startup.after(CameraUpdateSystems),
            ),
        )
        .add_systems(PreUpdate, early_ui.before(UiSystems::Focus))
        .add_systems(
            PostUpdate,
            (
                camera_system.in_set(CameraUpdateSystems),
                layout.in_set(UiSystems::Layout).after(CameraUpdateSystems),
            ),
        )
        .add_systems(Last, late_resize)
        .add_systems(PostUpdate, payloads.after(CameraUpdateSystems));
    let mut render_probe = SubApp::new();
    render_probe.set_extract(|main, _| {
        main.run_system_once(extraction).unwrap();
    });
    app.insert_sub_app(RenderProbe, render_probe);
    if let Some(asked) = asked {
        install(&mut app, (asked.x, asked.y));
    }
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .resolution
        .set_physical_resolution(size.x, size.y);
    app.world_mut()
        .spawn((Camera2d, RenderTarget::Window(WindowRef::Entity(window))));
    (app, window)
}

fn size(app: &App, window: Entity) -> UVec2 {
    app.world()
        .get::<Window>(window)
        .unwrap()
        .resolution
        .physical_size()
}

fn resize(app: &mut App, window: Entity, extent: UVec2) {
    let payload = {
        let mut window = app.world_mut().get_mut::<Window>(window).unwrap();
        window
            .resolution
            .set_physical_resolution(extent.x, extent.y);
        (window.width(), window.height())
    };
    app.world_mut().write_message(WindowResized {
        window,
        width: payload.0,
        height: payload.1,
    });
}

#[test]
fn default_launch_rejects_the_first_oversized_extent_before_camera_ui_and_extraction() {
    let (mut app, window) = fixture(UVec2::new(800, 65_496), Some(8_192), None);
    app.update();
    assert_eq!(
        size(&app, window),
        WindowResolution::default().physical_size()
    );
    let seen = &app.world().resource::<Seen>().0;
    for phase in [
        "first camera",
        "input UI",
        "camera and UI layout",
        "extraction/configuration seam",
    ] {
        assert!(seen.iter().any(|row| row.0 == phase));
    }
}

#[test]
fn a_later_invalid_pair_recovers_the_last_accepted_pair_and_then_accepts_a_valid_resize() {
    let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), None);
    app.update();
    resize(&mut app, window, UVec2::new(900, 65_496));
    app.update();
    assert_eq!(size(&app, window), UVec2::new(800, 600));
    resize(&mut app, window, UVec2::new(1_024, 768));
    app.update();
    assert_eq!(size(&app, window), UVec2::new(1_024, 768));
    resize(&mut app, window, UVec2::new(65_496, 700));
    app.update();
    assert_eq!(size(&app, window), UVec2::new(1_024, 768));
}

#[test]
fn creation_settle_cannot_restore_an_invalid_asked_size_before_rendering() {
    let asked = UVec2::new(800, 65_496);
    let (mut app, window) = fixture(asked, Some(8_192), Some(asked));
    app.world_mut().write_message(WindowCreated { window });
    app.update();
    assert_eq!(
        size(&app, window),
        WindowResolution::default().physical_size()
    );
}

#[test]
fn a_smaller_device_limit_revalidates_history_and_uses_a_bounded_default() {
    let (mut app, window) = fixture(UVec2::new(1_600, 900), Some(8_192), None);
    app.update();
    app.world_mut().resource_mut::<SyntheticLimit>().0 = Some(1_024);
    app.update();
    assert_eq!(size(&app, window), UVec2::new(1_024, 720));
    app.world_mut().resource_mut::<SyntheticLimit>().0 = Some(512);
    app.update();
    assert_eq!(size(&app, window), UVec2::splat(512));
}

#[test]
fn minimize_keeps_zero_extents_and_the_nonzero_history_for_restore() {
    for minimized in [UVec2::ZERO, UVec2::new(0, 600), UVec2::new(800, 0)] {
        let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), None);
        app.update();
        resize(&mut app, window, minimized);
        app.update();
        assert_eq!(size(&app, window), minimized);
        resize(&mut app, window, UVec2::new(800, 65_496));
        app.update();
        assert_eq!(size(&app, window), UVec2::new(800, 600));
    }
}

#[test]
fn windows_keep_separate_history_and_a_closed_window_cannot_supply_a_replacement() {
    let (mut app, primary) = fixture(UVec2::new(800, 600), Some(8_192), None);
    let secondary = app
        .world_mut()
        .spawn(Window {
            resolution: WindowResolution::new(640, 480),
            ..default()
        })
        .id();
    app.update();
    resize(&mut app, secondary, UVec2::new(700, 65_496));
    app.update();
    assert_eq!(size(&app, secondary), UVec2::new(640, 480));
    assert_eq!(size(&app, primary), UVec2::new(800, 600));
    app.world_mut().despawn(secondary);
    app.update();
    let fresh = app
        .world_mut()
        .spawn(Window {
            resolution: WindowResolution::new(700, 65_496),
            ..default()
        })
        .id();
    app.update();
    assert_eq!(
        size(&app, fresh),
        WindowResolution::default().physical_size()
    );
}

#[test]
#[allow(
    clippy::float_cmp,
    reason = "Exact binary scale factors must survive unchanged"
)]
fn dpi_uses_physical_sizes_and_preserves_backend_and_override_factors() {
    let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), None);
    app.update();
    {
        let mut window = app.world_mut().get_mut::<Window>(window).unwrap();
        window.resolution.set_scale_factor(1.5);
        window.resolution.set_scale_factor_override(Some(2.0));
    }
    app.world_mut().write_message(WindowScaleFactorChanged {
        window,
        scale_factor: 2.0,
    });
    resize(&mut app, window, UVec2::new(1_200, 900));
    app.update();
    resize(&mut app, window, UVec2::new(800, 65_496));
    app.update();
    let window = app.world().get::<Window>(window).unwrap();
    assert_eq!(window.resolution.physical_size(), UVec2::new(1_200, 900));
    assert_eq!(window.resolution.base_scale_factor(), 1.5);
    assert_eq!(window.resolution.scale_factor_override(), Some(2.0));
}

#[test]
fn fullscreen_restore_cannot_reintroduce_a_pair_above_a_new_device_limit() {
    use crate::window_mode::{Asked, Wanted, WindowModePlugin};
    let (mut app, window) = fixture(UVec2::new(1_280, 1_024), Some(8_192), None);
    app.add_plugins(WindowModePlugin);
    app.update();
    app.world_mut().resource_mut::<Asked>().0 = Some(Wanted::On);
    app.update();
    resize(&mut app, window, UVec2::new(1_920, 1_080));
    app.update();
    app.world_mut().resource_mut::<SyntheticLimit>().0 = Some(1_024);
    app.world_mut().resource_mut::<Asked>().0 = Some(Wanted::Off);
    app.update();
    assert_eq!(size(&app, window), UVec2::new(1_024, 720));
    assert_eq!(
        app.world().get::<Window>(window).unwrap().mode,
        bevy::window::WindowMode::Windowed
    );
}

#[test]
fn no_device_limit_does_not_invent_a_size_and_an_ordinary_800_by_600_stays_unchanged() {
    for limit in [None, Some(0), Some(8_192)] {
        let (mut app, window) = fixture(UVec2::new(800, 600), limit, None);
        app.update();
        assert_eq!(size(&app, window), UVec2::new(800, 600));
        if limit.is_none_or(|limit| limit == 0) {
            resize(&mut app, window, UVec2::new(800, 65_496));
            app.update();
            assert_eq!(size(&app, window), UVec2::new(800, 65_496));
        }
    }
}

#[test]
#[allow(
    clippy::float_cmp,
    reason = "Exact integer-valued logical event payloads are the contract"
)]
fn correcting_a_resize_notifies_cameras_without_rewriting_the_received_payload() {
    let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), None);
    app.update();
    resize(&mut app, window, UVec2::new(900, 65_496));
    app.update();
    let payloads = &app.world().resource::<Payloads>().0;
    assert!(
        payloads.iter().any(|event| event.window == window
            && event.width == 900.0
            && event.height == 65_496.0)
    );
    assert!(
        payloads
            .iter()
            .any(|event| event.window == window && event.width == 800.0 && event.height == 600.0)
    );
    assert_eq!(size(&app, window), UVec2::new(800, 600));
}

#[test]
fn a_valid_resize_keeps_its_payload_and_is_not_repeated_by_the_guard() {
    let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), None);
    app.update();
    resize(&mut app, window, UVec2::new(1_024, 768));
    app.update();
    assert_eq!(size(&app, window), UVec2::new(1_024, 768));
    assert_eq!(app.world().resource::<Payloads>().0.len(), 1);
    app.update();
    assert_eq!(app.world().resource::<Payloads>().0.len(), 1);
}

#[test]
fn unavailable_limits_never_admit_a_bad_size_as_safe_history() {
    let (mut app, window) = fixture(UVec2::new(800, 65_496), None, None);
    app.update();
    app.world_mut().resource_mut::<SyntheticLimit>().0 = Some(8_192);
    app.update();
    assert_eq!(
        size(&app, window),
        WindowResolution::default().physical_size()
    );
}

#[test]
fn a_zero_axis_cannot_mask_an_oversized_other_axis() {
    let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), None);
    app.update();
    resize(&mut app, window, UVec2::new(0, 65_496));
    app.update();
    assert_eq!(size(&app, window), UVec2::new(800, 600));
}

mod unsupported {
    use super::*;

    #[test]
    #[ignore = "Diagnostic only: arbitrary Last mutation remains unsupported; the original extraction assertion must fail"]
    fn an_arbitrary_last_field_write_is_outside_the_admission_contract() {
        let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), None);
        app.update();
        app.world_mut().resource_mut::<LateResize>().0 = Some((window, UVec2::new(900, 65_496)));
        app.update();
        assert_eq!(size(&app, window), UVec2::new(800, 600));
    }
}

observer!(project_consumer, "checked project write", false);
observer!(picking_input, "public picking input", false);

#[test]
fn cli_settle_is_admitted_before_the_next_typing_consumer() {
    let asked = UVec2::new(800, 65_496);
    let (mut app, window) = fixture(asked, Some(8_192), Some(asked));
    app.add_systems(
        Update,
        project_consumer
            .after(super::super::settle)
            .before(crate::Stage::Typing),
    );
    app.world_mut().write_message(WindowCreated { window });
    app.update();
    assert_eq!(
        size(&app, window),
        WindowResolution::default().physical_size()
    );
}

#[test]
fn fullscreen_restore_is_admitted_before_the_next_typing_consumer() {
    use crate::window_mode::{Asked, Wanted, WindowModePlugin};
    let (mut app, window) = fixture(UVec2::new(1_280, 1_024), Some(8_192), None);
    app.add_plugins(WindowModePlugin).add_systems(
        Update,
        project_consumer
            .after(crate::window_mode::buttons)
            .in_set(crate::Stage::Typing),
    );
    app.update();
    app.world_mut().resource_mut::<Asked>().0 = Some(Wanted::On);
    app.update();
    resize(&mut app, window, UVec2::new(1_920, 1_080));
    app.update();
    app.world_mut().resource_mut::<SyntheticLimit>().0 = Some(1_024);
    app.world_mut().resource_mut::<Asked>().0 = Some(Wanted::Off);
    app.update();
    assert_eq!(size(&app, window), UVec2::new(1_024, 720));
}

#[test]
fn incoming_sizes_are_admitted_before_public_picking_without_new_schedules() {
    let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), None);
    app.add_systems(First, picking_input.in_set(PickingSystems::Input));
    let order = app.world().resource::<MainScheduleOrder>();
    assert_eq!(order.labels, MainScheduleOrder::default().labels);
    assert_eq!(
        order.startup_labels,
        MainScheduleOrder::default().startup_labels
    );
    app.update();
    resize(&mut app, window, UVec2::new(900, 65_496));
    app.update();
    assert_eq!(size(&app, window), UVec2::new(800, 600));
}

#[test]
fn replaying_the_same_invalid_component_pair_never_caches_it_as_accepted() {
    let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), None);
    app.update();
    for _ in 0..3 {
        resize(&mut app, window, UVec2::new(900, 65_496));
        app.update();
        assert_eq!(size(&app, window), UVec2::new(800, 600));
    }
}

#[test]
fn replaying_only_a_raw_resize_message_does_not_make_it_a_resize_command() {
    let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), None);
    app.update();
    for _ in 0..3 {
        app.world_mut().write_message(WindowResized {
            window,
            width: 900.0,
            height: 65_496.0,
        });
        app.update();
        assert_eq!(size(&app, window), UVec2::new(800, 600));
    }
    assert_eq!(app.world().resource::<Payloads>().0.len(), 3);
}
