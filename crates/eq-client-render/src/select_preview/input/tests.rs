use super::*;
use crate::controls_base::Button;
use crate::{Player, PlayerBody, chat, inventory, items, online};
use bevy::{
    input::mouse::{MouseScrollUnit, MouseWheel},
    math::DVec2,
};

fn app() -> (App, Entity, Entity, Entity) {
    let mut app = App::new();
    app.init_resource::<Time>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<options::OptionsState>()
        .init_resource::<chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .init_resource::<items::ItemState>()
        .init_resource::<inventory::InventoryState>()
        .init_resource::<windows::pointer::Wheel>()
        .add_message::<MouseWheel>()
        .insert_resource(Preview {
            wanted: Some((0, 7, 2)),
            shown: Some((0, 7, 2)),
            turning: true,
            ..default()
        });
    let mut online = online::OnlineState::new(true);
    online.selection = Some(crate::character_select::Selection::new(7, Vec::new()));
    app.insert_resource(online);
    camera::testing::install_look(&mut app);
    app.add_systems(
        Update,
        (
            super::super::turn,
            windows::pointer::wheel,
            orbit_input,
            camera::orbit_camera,
        )
            .chain(),
    );
    let mut window = Window {
        focused: true,
        ..default()
    };
    window.set_physical_cursor_position(Some(DVec2::splat(50.0)));
    let window = app.world_mut().spawn((window, PrimaryWindow)).id();
    let player = app
        .world_mut()
        .spawn((
            Player,
            PlayerBody {
                feet_offset: 3.0,
                height: 6.0,
                size: 6.0,
            },
            Transform::from_xyz(0.0, 3.0, 0.0),
        ))
        .id();
    let camera = app
        .world_mut()
        .spawn((
            OrbitCamera {
                focus: Vec3::new(0.0, 3.0, 0.0),
                radius: 25.0,
                yaw: 1.0,
                pitch: -0.2,
                pulled: None,
                view: default(),
                look: 0.0,
            },
            Transform::default(),
        ))
        .id();
    (app, camera, player, window)
}

fn drag(app: &mut App, delta: Vec2) {
    app.world_mut().write_message(MouseMotion { delta });
    app.update();
}

fn angles(app: &App, camera: Entity) -> (f32, f32) {
    let c = app.world().get::<OrbitCamera>(camera).unwrap();
    (c.yaw, c.pitch)
}

/// Another window comes to the front.
fn leave(app: &mut App, window: Entity) {
    app.world_mut().get_mut::<Window>(window).unwrap().focused = false;
    app.world_mut().write_message(bevy::window::WindowFocused {
        window,
        focused: false,
    });
}

fn press(app: &mut App, down: bool) {
    camera::testing::button(app, MouseButton::Right, down);
    app.update();
}

#[test]
fn preview_drag_orbits_both_axes_and_renders_without_turning_the_character() {
    let (mut app, camera, player, _) = app();
    app.update();
    let body = *app.world().get::<Transform>(player).unwrap();
    press(&mut app, true);
    let turn = app
        .world()
        .resource::<options::OptionsState>()
        .options
        .turn_per_pixel(1280.0);
    // More than one full revolution is allowed; upward and downward pitch
    // remain independent of yaw and never switch into gameplay first person.
    drag(&mut app, Vec2::new(7.0 / turn, -0.8 / turn));
    let (yaw, pitch) = angles(&app, camera);
    assert!((yaw + 6.0).abs() < 1e-4);
    assert!((pitch - 0.6).abs() < 1e-4);
    let orbit = app.world().get::<OrbitCamera>(camera).unwrap();
    assert_eq!(orbit.radius, 25.0);
    assert_eq!(orbit.focus, body.translation);
    assert!(!orbit.is_first_person());
    let pose = app.world().get::<Transform>(camera).unwrap();
    let pivot = body.translation + Vec3::Y * 6.0 * camera::HEAD_LINE;
    assert!((pose.translation.distance(pivot) - 25.0).abs() < 1e-4);
    assert!(
        (pivot - pose.translation)
            .normalize()
            .abs_diff_eq(*pose.forward(), 1e-5)
    );
    assert_eq!(*app.world().get::<Transform>(player).unwrap(), body);
    assert_eq!(
        app.world()
            .resource::<online::OnlineState>()
            .selection
            .as_ref()
            .unwrap()
            .id(),
        7
    );
    assert!(!app.world().resource::<Preview>().turning);
    assert!(!app.world().resource::<camera::MouseLook>().held);
    press(&mut app, false);
    drag(&mut app, Vec2::splat(100.0));
    assert_eq!(angles(&app, camera), (yaw, pitch));
}

#[test]
fn preview_press_over_ui_never_acquires_but_capture_survives_crossing_ui() {
    let (mut app, camera, _, window) = app();
    let panel = app
        .world_mut()
        .spawn((
            Button,
            ComputedNode {
                size: Vec2::splat(100.0),
                ..default()
            },
            UiGlobalTransform::from_translation(Vec2::splat(50.0)),
            InheritedVisibility::VISIBLE,
        ))
        .id();
    press(&mut app, true);
    drag(&mut app, Vec2::splat(100.0));
    assert_eq!(angles(&app, camera), (1.0, -0.2));
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_physical_cursor_position(Some(DVec2::splat(250.0)));
    drag(&mut app, Vec2::splat(100.0));
    assert_eq!(angles(&app, camera), (1.0, -0.2));
    press(&mut app, false);
    press(&mut app, true);
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_physical_cursor_position(Some(DVec2::splat(50.0)));
    drag(&mut app, Vec2::splat(20.0));
    assert_ne!(angles(&app, camera), (1.0, -0.2));
    assert!(app.world().get_entity(panel).is_ok());
}

#[test]
fn preview_focus_cancel_and_selection_changes_require_a_fresh_press() {
    for boundary in 0..4 {
        let (mut app, camera, _, window) = app();
        press(&mut app, true);
        match boundary {
            0 => {
                leave(&mut app, window);
            }
            1 => {
                app.world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .press(KeyCode::Escape);
            }
            2 => {
                let mut p = app.world_mut().resource_mut::<Preview>();
                p.wanted = Some((0, 7, 3));
                p.shown = p.wanted;
            }
            _ => {
                app.world_mut().resource_mut::<Preview>().shown = None;
            }
        }
        drag(&mut app, Vec2::splat(20.0));
        assert_eq!(angles(&app, camera), (1.0, -0.2));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        drag(&mut app, Vec2::splat(20.0));
        assert_eq!(angles(&app, camera), (1.0, -0.2));
    }
}

#[test]
fn preview_pitch_uses_saved_inversion_and_stays_clear_of_the_poles() {
    for invert in [false, true] {
        let (mut app, camera, _, _) = app();
        app.world_mut()
            .resource_mut::<options::OptionsState>()
            .options
            .invert_y = invert;
        press(&mut app, true);
        drag(&mut app, Vec2::new(0.0, 1_000_000.0));
        assert_eq!(angles(&app, camera).1, if invert { 1.45 } else { -1.45 });
    }
}

fn wheel(app: &mut App, window: Entity, unit: MouseScrollUnit, y: f32) {
    app.world_mut().write_message(MouseWheel {
        unit,
        phase: bevy::input::touch::TouchPhase::Moved,
        x: 0.0,
        y,
        window,
    });
    app.update();
}

#[test]
fn preview_wheel_zooms_like_play_and_stops_auto_turn_without_moving_the_character() {
    for (unit, y) in [(MouseScrollUnit::Line, 1.0), (MouseScrollUnit::Pixel, 24.0)] {
        let (mut app, camera, player, window) = app();
        app.update();
        let body = *app.world().get::<Transform>(player).unwrap();
        wheel(&mut app, window, unit, y);
        let orbit = app.world().get::<OrbitCamera>(camera).unwrap();
        assert!((orbit.radius - 25.0 * (-0.12_f32).exp()).abs() < 1e-4);
        assert_eq!(angles(&app, camera), (1.0, -0.2));
        assert!(!orbit.is_first_person());
        assert!(!app.world().resource::<Preview>().turning);
        let radius = orbit.radius;
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs(5));
        app.update();
        assert_eq!(angles(&app, camera), (1.0, -0.2));
        assert_eq!(
            app.world().get::<OrbitCamera>(camera).unwrap().radius,
            radius
        );
        assert_eq!(*app.world().get::<Transform>(player).unwrap(), body);
        assert!(!app.world().resource::<camera::MouseLook>().held);
        assert_eq!(
            app.world()
                .resource::<online::OnlineState>()
                .selection
                .as_ref()
                .unwrap()
                .id(),
            7
        );
    }
}

#[test]
fn preview_wheel_respects_ui_scroll_ownership_option_and_preview_lifetime() {
    for boundary in 0..6 {
        let (mut app, camera, _, window) = app();
        app.update();
        match boundary {
            0 => {
                app.world_mut().spawn((
                    Button,
                    ComputedNode {
                        size: Vec2::splat(100.0),
                        ..default()
                    },
                    UiGlobalTransform::from_translation(Vec2::splat(50.0)),
                    InheritedVisibility::VISIBLE,
                ));
            }
            1 => {
                app.world_mut().spawn((
                    windows::pointer::TakesWheel,
                    ComputedNode {
                        size: Vec2::splat(100.0),
                        ..default()
                    },
                    UiGlobalTransform::from_translation(Vec2::splat(50.0)),
                    bevy::ui::ComputedStackIndex(1),
                    InheritedVisibility::VISIBLE,
                ));
            }
            2 => {
                app.world_mut()
                    .resource_mut::<options::OptionsState>()
                    .options
                    .wheel_zoom = false;
            }
            3 => app.world_mut().resource_mut::<Preview>().shown = None,
            4 => app
                .world_mut()
                .get_mut::<Window>(window)
                .unwrap()
                .set_physical_cursor_position(None),
            _ => app
                .world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::Escape),
        }
        wheel(&mut app, window, MouseScrollUnit::Line, 1.0);
        assert_eq!(
            app.world().get::<OrbitCamera>(camera).unwrap().radius,
            25.0,
            "boundary {boundary}"
        );
        assert!(
            app.world().resource::<Preview>().turning,
            "boundary {boundary}"
        );
        if boundary == 1 {
            assert!(
                app.world()
                    .resource::<windows::pointer::Wheel>()
                    .surface
                    .is_some()
            );
        }
    }
}

#[test]
fn preview_wheel_clamps_near_and_far_and_does_not_expand_its_limit_each_notch() {
    let (mut app, camera, _, window) = app();
    app.update();
    wheel(&mut app, window, MouseScrollUnit::Line, 100_000.0);
    assert_eq!(
        app.world().get::<OrbitCamera>(camera).unwrap().radius,
        eq_client_core::select_spots::MIN_DISTANCE
    );
    app.world_mut().resource_mut::<Preview>().turning = true;
    wheel(&mut app, window, MouseScrollUnit::Line, 1.0);
    assert!(!app.world().resource::<Preview>().turning);
    for _ in 0..3 {
        wheel(&mut app, window, MouseScrollUnit::Line, -100_000.0);
        assert_eq!(app.world().get::<OrbitCamera>(camera).unwrap().radius, 50.0);
    }
}

#[test]
fn preview_new_highlight_reframes_restarts_turning_and_resets_the_wheel_limit() {
    let (mut app, camera, _, window) = app();
    app.update();
    wheel(&mut app, window, MouseScrollUnit::Line, -100_000.0);
    assert_eq!(app.world().get::<OrbitCamera>(camera).unwrap().radius, 50.0);
    // The completed highlight load supplies these same fields in show().
    {
        let mut preview = app.world_mut().resource_mut::<Preview>();
        preview.wanted = Some((0, 7, 3));
        preview.shown = preview.wanted;
        preview.frame = Some((3.0, -0.3, 20.7));
        preview.turning = true;
    }
    app.update();
    assert_eq!(app.world().get::<OrbitCamera>(camera).unwrap().radius, 20.7);
    assert_eq!(angles(&app, camera), (3.0, -0.3));
    assert!(app.world().resource::<Preview>().turning);
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_secs(5));
    app.update();
    assert!((angles(&app, camera).0 - (3.0 + std::f32::consts::FRAC_PI_2)).abs() < 1e-4);
    wheel(&mut app, window, MouseScrollUnit::Line, -100_000.0);
    assert!((app.world().get::<OrbitCamera>(camera).unwrap().radius - 41.4).abs() < 1e-4);
    assert!(!app.world().resource::<Preview>().turning);
}

#[test]
fn preview_zero_or_invalid_wheel_does_not_take_control() {
    for lines in [0.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let (mut app, camera, _, window) = app();
        app.update();
        wheel(&mut app, window, MouseScrollUnit::Line, lines);
        assert_eq!(app.world().get::<OrbitCamera>(camera).unwrap().radius, 25.0);
        assert!(app.world().resource::<Preview>().turning);
    }
}

#[test]
fn stale_preview_script_input_cannot_fall_back_to_native_wheel_routing() {
    let (mut app, camera, _, window) = app();
    app.update();
    app.insert_resource(crate::script::WorldInput {
        active: true,
        preview: Some(((0, 8, 2), Vec2::splat(50.0))),
        ..default()
    });
    wheel(&mut app, window, MouseScrollUnit::Line, 1.0);
    assert_eq!(app.world().get::<OrbitCamera>(camera).unwrap().radius, 25.0);
    assert!(app.world().resource::<Preview>().turning);
}
