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

/// Only tests can supply this in place of creating a real `RenderDevice`.
#[derive(Resource)]
pub(crate) struct SyntheticLimit(pub(crate) Option<u32>);

#[derive(Resource, Default)]
struct Seen(Vec<(&'static str, Entity, UVec2)>);

#[derive(AppLabel, Debug, Clone, Copy, Hash, PartialEq, Eq)]
struct RenderProbe;

#[derive(Resource, Default)]
struct Payloads(Vec<WindowResized>);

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
        .add_systems(PostUpdate, payloads.after(CameraUpdateSystems));
    let mut render_probe = SubApp::default();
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
    assert_eq!(
        window.resolution.base_scale_factor().to_bits(),
        1.5_f32.to_bits()
    );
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
fn correcting_a_resize_notifies_cameras_without_rewriting_the_received_payload() {
    let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), None);
    app.update();
    resize(&mut app, window, UVec2::new(900, 65_496));
    app.update();
    let payloads = &app.world().resource::<Payloads>().0;
    assert!(payloads.iter().any(|event| event.window == window
        && event.width.to_bits() == 900.0_f32.to_bits()
        && event.height.to_bits() == 65_496.0_f32.to_bits()));
    assert!(payloads.iter().any(|event| event.window == window
        && event.width.to_bits() == 800.0_f32.to_bits()
        && event.height.to_bits() == 600.0_f32.to_bits()));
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

// Exercise the actual client-area height from the failure, an outer-size
// sentinel and a width-only transition. No native surface is allocated.
#[test]
fn a_bad_desktop_resize_keeps_the_camera_and_extracted_pair_until_the_next_valid_event() {
    let prior = UVec2::new(1000, 900);
    let (mut app, window) = fixture(prior, Some(32_768), None);
    app.update();
    for requested in [
        UVec2::new(800, 65_496),
        UVec2::new(800, 65_535),
        UVec2::new(65_535, prior.y),
    ] {
        app.world_mut().resource_mut::<Seen>().0.clear();
        resize(&mut app, window, requested);
        app.update();
        assert_eq!(size(&app, window), prior);
        let seen = &app.world().resource::<Seen>().0;
        for phase in [
            "input UI",
            "camera and UI layout",
            "extraction/configuration seam",
        ] {
            assert!(seen.contains(&(phase, window, prior)), "{phase}: {seen:?}");
        }
        assert_eq!(
            app.world_mut()
                .query::<&Camera>()
                .single(app.world())
                .unwrap()
                .physical_target_size(),
            Some(prior)
        );
    }
    let valid = UVec2::new(800, prior.y);
    resize(&mut app, window, valid);
    app.update();
    assert_eq!(size(&app, window), valid);
    assert_eq!(
        app.world_mut()
            .query::<&Camera>()
            .single(app.world())
            .unwrap()
            .physical_target_size(),
        Some(valid)
    );
}

observer!(project_consumer, "checked project write", false);
observer!(picking_input, "public picking input", false);

#[test]
fn cli_settle_is_admitted_before_the_next_typing_consumer() {
    let asked = UVec2::new(800, 65_496);
    let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), Some(asked));
    app.add_systems(
        Update,
        project_consumer
            .after(super::super::settle)
            .before(crate::Stage::Typing),
    );
    app.world_mut().write_message(WindowCreated { window });
    app.update();
    assert_eq!(size(&app, window), UVec2::new(800, 600));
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
    resize(&mut app, window, UVec2::new(800, 600));
    app.update();
    app.world_mut().resource_mut::<SyntheticLimit>().0 = Some(1_024);
    app.world_mut().resource_mut::<Asked>().0 = Some(Wanted::Off);
    app.update();
    assert_eq!(size(&app, window), UVec2::new(800, 600));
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

fn history(app: &App) -> &super::super::guard::History {
    app.world().resource::<super::super::guard::History>()
}

fn stats(app: &App) -> super::super::guard::Stats {
    history(app).stats
}

#[test]
fn without_a_renderer_no_limit_or_safe_history_is_invented() {
    let mut app = crate::testing::app();
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .resolution
        .set_physical_resolution(800, 65_496);
    app.update();
    assert_eq!(size(&app, window), UVec2::new(800, 65_496));
    assert!(history(&app).is_empty());
    assert_eq!(stats(&app).visits, 0);
}

#[test]
fn closing_a_window_removes_its_history_even_when_the_device_is_unavailable() {
    let (mut app, primary) = fixture(UVec2::new(800, 600), Some(8_192), None);
    let secondary = app
        .world_mut()
        .spawn(Window {
            resolution: WindowResolution::new(640, 480),
            ..default()
        })
        .id();
    app.update();
    assert!(history(&app).contains(secondary));
    app.world_mut().resource_mut::<SyntheticLimit>().0 = None;
    app.world_mut().despawn(secondary);
    // Removal is synchronous, not a later sweep or a device-dependent cleanup.
    assert!(!history(&app).contains(secondary));
    assert!(history(&app).contains(primary));
    app.update();
    assert!(!history(&app).contains(secondary));
}

#[test]
fn unchanged_and_metadata_only_updates_do_not_rewrite_safe_history() {
    let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), None);
    app.update();
    let before = stats(&app);
    app.update();
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .title
        .push_str(" changed");
    app.update();
    let after = stats(&app);
    assert_eq!(after.incoming_runs - before.incoming_runs, 2);
    assert_eq!(after.visits - before.visits, 2);
    assert_eq!(after.checks, before.checks);
    assert_eq!(after.entry_writes, before.entry_writes);
    assert_eq!(after.history_writes, before.history_writes);
    assert_eq!(after.repairs, before.repairs);
    assert_eq!(
        app.world().resource::<Payloads>().0,
        [] as [WindowResized; 0]
    );
}

#[test]
fn identical_bad_writes_are_rejected_without_rewriting_the_safe_pair() {
    let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), None);
    app.update();
    let before = stats(&app);
    for _ in 0..3 {
        resize(&mut app, window, UVec2::new(900, 65_496));
        app.update();
        assert_eq!(size(&app, window), UVec2::new(800, 600));
    }
    let after = stats(&app);
    assert_eq!(after.checks - before.checks, 3);
    assert_eq!(after.rejections - before.rejections, 3);
    assert_eq!(after.repairs - before.repairs, 3);
    assert_eq!(after.entry_writes, before.entry_writes);
    assert_eq!(after.history_writes, before.history_writes);
}

#[test]
fn a_limit_change_rechecks_an_otherwise_unchanged_window() {
    let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), None);
    app.update();
    let before = stats(&app);
    app.world_mut().resource_mut::<SyntheticLimit>().0 = Some(512);
    app.update();
    assert_eq!(size(&app, window), UVec2::splat(512));
    assert_eq!(stats(&app).checks - before.checks, 1);
    assert_eq!(stats(&app).repairs - before.repairs, 1);
}

#[test]
fn losing_the_limit_never_admits_a_new_unsafe_pair_into_old_history() {
    let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), None);
    app.update();
    app.world_mut().resource_mut::<SyntheticLimit>().0 = None;
    let before = stats(&app);
    resize(&mut app, window, UVec2::new(900, 65_496));
    app.update();
    assert_eq!(size(&app, window), UVec2::new(900, 65_496));
    assert_eq!(history(&app).accepted(window), Some(UVec2::new(800, 600)));
    assert_eq!(stats(&app).visits, before.visits);
    assert_eq!(stats(&app).history_writes, before.history_writes);
    app.world_mut().resource_mut::<SyntheticLimit>().0 = Some(8_192);
    app.update();
    assert_eq!(size(&app, window), UVec2::new(800, 600));
}

#[test]
fn remove_and_reinsert_on_the_same_entity_cannot_borrow_the_retired_history() {
    let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), None);
    app.update();
    app.world_mut().entity_mut(window).remove::<Window>();
    assert!(!history(&app).contains(window));
    app.world_mut().entity_mut(window).insert(Window {
        resolution: WindowResolution::new(900, 65_496),
        ..default()
    });
    // The insertion observer must repair it before any app schedule runs.
    assert_eq!(
        size(&app, window),
        WindowResolution::default().physical_size()
    );
    assert_eq!(
        history(&app).accepted(window),
        Some(WindowResolution::default().physical_size())
    );
    app.update();
}

#[test]
fn replacement_of_a_present_window_uses_that_entitys_current_safe_pair() {
    let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), None);
    app.update();
    app.world_mut().entity_mut(window).insert(Window {
        resolution: WindowResolution::new(900, 65_496),
        ..default()
    });
    assert_eq!(size(&app, window), UVec2::new(800, 600));
    assert_eq!(history(&app).accepted(window), Some(UVec2::new(800, 600)));
    app.update();
}

#[derive(Resource, Default)]
struct NewWindow(Option<Entity>);

fn add_secondary(mut commands: Commands, mut result: ResMut<NewWindow>) {
    if result.0.is_none() {
        result.0 = Some(
            commands
                .spawn(Window {
                    resolution: WindowResolution::new(900, 65_496),
                    ..default()
                })
                .id(),
        );
    }
}

#[test]
fn a_secondary_inserted_in_update_is_admitted_before_camera_layout_and_extraction() {
    let (mut app, primary) = fixture(UVec2::new(800, 600), Some(8_192), None);
    app.update();
    app.init_resource::<NewWindow>()
        .add_systems(Update, add_secondary.in_set(crate::Stage::Present));
    app.update();
    let secondary = app.world().resource::<NewWindow>().0.unwrap();
    assert_eq!(
        size(&app, secondary),
        WindowResolution::default().physical_size()
    );
    assert_eq!(size(&app, primary), UVec2::new(800, 600));
    assert!(history(&app).contains(secondary));
}

#[test]
fn a_removed_window_reinserted_without_a_device_is_rechecked_when_one_appears() {
    let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), None);
    app.update();
    app.world_mut().resource_mut::<SyntheticLimit>().0 = None;
    app.world_mut().entity_mut(window).remove::<Window>();
    app.world_mut().entity_mut(window).insert(Window {
        resolution: WindowResolution::new(900, 65_496),
        ..default()
    });
    assert!(!history(&app).contains(window));
    app.update();
    assert_eq!(size(&app, window), UVec2::new(900, 65_496));
    app.world_mut().resource_mut::<SyntheticLimit>().0 = Some(8_192);
    app.update();
    assert_eq!(
        size(&app, window),
        WindowResolution::default().physical_size()
    );
}

#[test]
fn a_minimized_window_does_not_recover_an_old_pair_above_the_new_limit() {
    let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), None);
    app.update();
    resize(&mut app, window, UVec2::ZERO);
    app.world_mut().resource_mut::<SyntheticLimit>().0 = Some(512);
    app.update();
    assert_eq!(size(&app, window), UVec2::ZERO);
    resize(&mut app, window, UVec2::new(900, 65_496));
    app.update();
    assert_eq!(size(&app, window), UVec2::splat(512));
}

fn f10(app: &mut App, window: Entity) {
    use bevy::input::{ButtonState, keyboard::Key};
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.reset(KeyCode::F10);
    keys.press(KeyCode::F10);
    app.world_mut().write_message(KeyboardInput {
        key_code: KeyCode::F10,
        logical_key: Key::F10,
        state: ButtonState::Pressed,
        text: None,
        repeat: false,
        window,
    });
    app.update();
}

#[test]
fn native_fullscreen_input_also_checks_restoration_before_other_typing_work() {
    use crate::window_mode::WindowModePlugin;
    let (mut app, window) = fixture(UVec2::new(1_280, 1_024), Some(8_192), None);
    app.add_plugins(WindowModePlugin)
        .add_systems(PreUpdate, crate::keys::presses::capture)
        .add_systems(
            Update,
            project_consumer
                .after(crate::window_mode::input)
                .before(crate::window_mode::buttons)
                .in_set(crate::Stage::Typing),
        );
    app.update();
    f10(&mut app, window);
    assert!(matches!(
        app.world().get::<Window>(window).unwrap().mode,
        bevy::window::WindowMode::BorderlessFullscreen(_)
    ));
    resize(&mut app, window, UVec2::new(800, 600));
    app.update();
    app.world_mut().resource_mut::<SyntheticLimit>().0 = Some(1_024);
    f10(&mut app, window);
    assert_eq!(
        app.world().get::<Window>(window).unwrap().mode,
        bevy::window::WindowMode::Windowed
    );
    assert_eq!(size(&app, window), UVec2::new(800, 600));
}

#[test]
fn native_updates_coalesced_before_the_frame_admit_the_final_component_pair() {
    let (mut app, window) = fixture(UVec2::new(800, 600), Some(8_192), None);
    app.update();
    let before = stats(&app);
    // Source-backed incoming simulation: callbacks update the component and
    // queue both raw messages before the next app update. This is not an
    // invocation of the private native backend or an acknowledgement test.
    resize(&mut app, window, UVec2::new(900, 65_496));
    resize(&mut app, window, UVec2::new(1_024, 768));
    app.update();
    assert_eq!(size(&app, window), UVec2::new(1_024, 768));
    assert_eq!(history(&app).accepted(window), Some(UVec2::new(1_024, 768)));
    assert_eq!(stats(&app).repairs, before.repairs);
    assert_eq!(app.world().resource::<Payloads>().0.len(), 2);
}
