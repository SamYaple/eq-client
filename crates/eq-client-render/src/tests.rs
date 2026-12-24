use crate::controls_base::Button;
#[test]
fn the_player_plans_on_a_mesh_no_shorter_than_its_collision() {
    let body = |height, size| super::PlayerBody {
        feet_offset: 0.0,
        height,
        size,
    };
    // A gnome drawn 3 tall with a 6.8 collision plans as 6.8.
    assert!((body(6.8, 3.0).mesh_size() - 6.8).abs() < 1e-6);
    // An ogre drawn 9 tall plans as 9.
    assert!((body(6.4, 9.0).mesh_size() - 9.0).abs() < 1e-6);
}

#[test]
fn a_screenshot_waits_for_the_loading_screen_to_lift() {
    use super::*;
    // A session logging in, as `--online` starts one.
    let (_updates, receive) = std::sync::mpsc::sync_channel(1);
    let (commands, _queue) = std::sync::mpsc::sync_channel(1);
    let (front, ..) = login::FrontEnd::launched(
        Box::new(login::testing::Fake {
            servers: vec![login::testing::server("Example", "someone")],
            heard: std::sync::Arc::default(),
        }),
        Some(login::Session {
            location_scope: None,
            spell_provider: eq_client_core::spell_tables::Binding::new(
                eq_client_core::spell_tables::Policy::Installed,
            ),
            updates: receive,
            commands,
            worker: Box::new(login::testing::Thread::default()),
        }),
    );
    let mut online = online::OnlineState::new(true);
    assert!(!capture_request::screenshot_ready(&front, &online, false));
    online::testing::admit(&mut online, 1, online::testing::player(7));
    // In the zone, but the cover is still up while its scene loads.
    assert!(!capture_request::screenshot_ready(&front, &online, true));
    assert!(capture_request::screenshot_ready(&front, &online, false));
    // Offline there is nothing to wait for.
    let offline = online::OnlineState::new(false);
    assert!(capture_request::screenshot_ready(&front, &offline, true));
}

#[test]
fn the_status_box_shows_only_while_it_has_something_to_say() {
    use super::*;
    let mut app = testing::app();
    app.insert_resource(SceneInfo {
        zone_name: "qeytoqrg".into(),
    })
    .add_systems(Update, status_box::update_hud);
    app.world_mut().spawn((Player, Transform::default()));
    let status = app
        .world_mut()
        .spawn((status_box::HudText, Text::new(""), Visibility::Inherited))
        .id();
    let shown = |app: &mut App| {
        app.update();
        let text = app.world().get::<Text>(status).unwrap().0.clone();
        let visibility = *app.world().get::<Visibility>(status).unwrap();
        (text, visibility)
    };
    // Nothing to say: no zone name, and no box.
    assert_eq!(shown(&mut app), (String::new(), Visibility::Hidden));
    app.world_mut()
        .resource_mut::<notices::Lines>()
        .status
        .set("Camped - choose a character");
    assert_eq!(
        shown(&mut app),
        ("Camped - choose a character".into(), Visibility::Inherited)
    );
    // The developer's readings name the zone.
    app.world_mut()
        .resource_mut::<notices::Lines>()
        .status
        .set("");
    app.world_mut()
        .resource_mut::<ViewerSettings>()
        .0
        .debug_overlay = true;
    let (text, visibility) = shown(&mut app);
    assert!(text.starts_with("qeytoqrg\n"), "{text}");
    assert_eq!(visibility, Visibility::Inherited);
}

#[test]
fn movement_readiness_uses_the_hud_without_replacing_session_status() {
    use super::*;
    let mut app = testing::app();
    app.insert_resource(SceneInfo {
        zone_name: "qeytoqrg".into(),
    })
    .add_systems(Update, status_box::update_hud);
    app.world_mut().spawn((Player, Transform::default()));
    let status = app
        .world_mut()
        .spawn((status_box::HudText, Text::new(""), Visibility::Hidden))
        .id();
    let shown = |app: &mut App| {
        app.update();
        (
            app.world().get::<Text>(status).unwrap().0.clone(),
            *app.world().get::<Visibility>(status).unwrap(),
        )
    };
    let waiting = "Movement paused: waiting for character information.";
    app.world_mut()
        .resource_mut::<notices::Lines>()
        .movement
        .set(waiting);
    // Readiness is visible with the normal HUD, without debug readings.
    assert_eq!(shown(&mut app), (waiting.into(), Visibility::Inherited));
    for session_status in ["Zoning", "Dead - awaiting respawn", "Disconnected"] {
        app.world_mut()
            .resource_mut::<notices::Lines>()
            .status
            .set(session_status);
        assert_eq!(
            shown(&mut app),
            (session_status.into(), Visibility::Inherited)
        );
        // Clearing readiness never clears a notice written by the session.
        app.world_mut()
            .resource_mut::<notices::Lines>()
            .movement
            .set("");
        assert_eq!(
            shown(&mut app),
            (session_status.into(), Visibility::Inherited)
        );
        app.world_mut()
            .resource_mut::<notices::Lines>()
            .movement
            .set(waiting);
    }
    app.world_mut()
        .resource_mut::<notices::Lines>()
        .status
        .set("");
    assert_eq!(shown(&mut app), (waiting.into(), Visibility::Inherited));
    app.world_mut()
        .resource_mut::<notices::Lines>()
        .movement
        .set("");
    assert_eq!(shown(&mut app), (String::new(), Visibility::Hidden));
}

#[test]
fn camera_stays_below_roof_and_restores_requested_zoom_in_open_space() {
    use super::*;
    let roof = eq_client_core::movement::CollisionWorld::new([
        [
            [-100.0, 8.0, -100.0],
            [100.0, 8.0, -100.0],
            [100.0, 8.0, 100.0],
        ],
        [
            [-100.0, 8.0, -100.0],
            [100.0, 8.0, 100.0],
            [-100.0, 8.0, 100.0],
        ],
    ])
    .unwrap();
    let camera = OrbitCamera {
        focus: Vec3::ZERO,
        radius: 40.0,
        yaw: 0.75,
        pitch: -60.0_f32.to_radians(),
        pulled: None,
        view: default(),
        look: 0.0,
    };
    let requested = orbit_transform(&camera);
    let mut under = OrbitCamera { ..camera };
    let inside = unobstructed_orbit(&mut under, Some(&roof), 0.0, None, 1.0 / 60.0);
    assert!(inside.translation.y < 8.0);
    assert!(
        (inside.translation.length() - (8.0 / 60.0_f32.to_radians().sin() - 0.5)).abs() < 0.001
    );
    assert_eq!(inside.rotation, requested.rotation);
    assert_eq!(under.radius, 40.0);
    let mut open = OrbitCamera { ..camera };
    assert_eq!(
        unobstructed_orbit(&mut open, None, 0.0, None, 1.0 / 60.0),
        requested
    );
    let mut outside = OrbitCamera {
        focus: Vec3::new(200.0, 0.0, 200.0),
        ..camera
    };
    let expected = orbit_transform(&outside);
    assert_eq!(
        unobstructed_orbit(&mut outside, Some(&roof), 0.0, None, 1.0 / 60.0),
        expected
    );
}

#[test]
fn camera_pulls_in_at_once_and_eases_back_out_to_the_chosen_zoom() {
    use super::*;
    let roof = eq_client_core::movement::CollisionWorld::new([
        [
            [-100.0, 8.0, -100.0],
            [100.0, 8.0, -100.0],
            [100.0, 8.0, 100.0],
        ],
        [
            [-100.0, 8.0, -100.0],
            [100.0, 8.0, 100.0],
            [-100.0, 8.0, 100.0],
        ],
    ])
    .unwrap();
    let mut camera = OrbitCamera {
        focus: Vec3::new(200.0, 0.0, 0.0),
        radius: 40.0,
        yaw: 0.75,
        pitch: -60.0_f32.to_radians(),
        pulled: None,
        view: default(),
        look: 0.0,
    };
    // Walking under the roof's edge and back out, a frame at a time, with
    // the head's line as well as the middle's.
    let frame = 1.0 / 60.0;
    let rise = 6.0 * HEAD_LINE;
    let mut shown = Vec::new();
    for step in 0..240_u16 {
        let x = if step < 120 {
            140.0 - f32::from(step)
        } else {
            20.0 + f32::from(step - 120) * 2.0
        };
        camera.focus.x = x;
        let unobstructed = unobstructed_orbit(
            &mut OrbitCamera {
                pulled: None,
                ..camera
            },
            Some(&roof),
            rise,
            None,
            frame,
        );
        let pose = unobstructed_orbit(&mut camera, Some(&roof), rise, None, frame);
        let distance = (pose.translation - camera.focus).length();
        let limit = (unobstructed.translation - camera.focus).length();
        assert!(
            distance <= limit + 0.001,
            "step {step}: {distance} past {limit}"
        );
        assert!(distance <= camera.radius + 0.001);
        shown.push(distance);
    }
    // It went in under the roof and was easing out, not jumping, as it cleared.
    assert!(shown.iter().any(|distance| *distance < 20.0));
    assert!(
        shown
            .windows(2)
            .any(|pair| pair[0] < pair[1] && pair[1] < 39.0)
    );
    // Out in the open again, a few frames later it is back at the radius.
    for _ in 0..60 {
        unobstructed_orbit(&mut camera, Some(&roof), rise, None, frame);
    }
    assert_eq!(camera.pulled, None);
    assert_eq!(
        unobstructed_orbit(&mut camera, Some(&roof), rise, None, frame),
        orbit_transform(&camera)
    );
}

#[test]
fn a_wall_top_across_the_head_line_pulls_the_camera_in() {
    use super::*;
    // A lintel hanging from 2 to 4 units up, 10 units behind the player:
    // under the line from the body's middle, across the line from the head.
    let lintel = eq_client_core::movement::CollisionWorld::new([
        [[-10.0, 2.0, 10.0], [10.0, 2.0, 10.0], [10.0, 4.0, 10.0]],
        [[-10.0, 2.0, 10.0], [10.0, 4.0, 10.0], [-10.0, 4.0, 10.0]],
    ])
    .unwrap();
    let camera = OrbitCamera {
        focus: Vec3::ZERO,
        radius: 40.0,
        yaw: 0.0,
        pitch: -0.15,
        pulled: None,
        view: default(),
        look: 0.0,
    };
    let requested = orbit_transform(&camera);
    let rise = 6.0 * HEAD_LINE;
    // The middle's line alone is clear, so it stays out at the radius.
    let mut waist_only = OrbitCamera { ..camera };
    assert_eq!(
        unobstructed_orbit(&mut waist_only, Some(&lintel), 0.0, None, 1.0 / 60.0),
        requested
    );
    // With the head's line, it comes in to this side of the lintel.
    let mut both = OrbitCamera { ..camera };
    let pose = unobstructed_orbit(&mut both, Some(&lintel), rise, None, 1.0 / 60.0);
    assert!(pose.translation.z < 10.0, "{:?}", pose.translation);
    assert_eq!(pose.rotation, requested.rotation);
    let head = Vec3::Y * rise;
    let line = pose.translation - head;
    assert!(
        lintel
            .ray_distance(head, line.normalize(), line.length())
            .is_none()
    );
    assert!(both.pulled.is_some_and(|shown| shown < 40.0));
}

/// The EQ heading W walks along with the camera at `yaw`, as the script's
/// `camera` step test reads it.
fn walked_heading(yaw: f32) -> f32 {
    let walk = super::camera_relative_direction(0.0, 1.0, yaw);
    eq_client_core::world_heading(walk.x.atan2(walk.z))
}

fn assert_walks_along(yaw: f32, heading: f32) {
    let walked = walked_heading(yaw);
    let error = (walked - heading).rem_euclid(512.0);
    assert!(error.min(512.0 - error) < 0.01, "{heading} -> {walked}");
}

/// The player placed at `heading`, as the server's position places them.
fn placed_facing(heading: f32) -> bevy::prelude::Transform {
    use super::*;
    Transform::from_xyz(10.0, 2.0, -5.0).with_rotation(Quat::from_rotation_y(
        eq_client_core::render_heading(heading),
    ))
}

#[test]
fn the_camera_starts_behind_the_player_and_turns_behind_them_on_each_zone_entry() {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_asset::<bevy::mesh::skinning::SkinnedMeshInverseBindposes>();
    let camera = |app: &mut App| {
        let world = app.world_mut();
        let mut cameras = world.query::<&OrbitCamera>();
        let camera = cameras.single(world).unwrap();
        (camera.yaw, camera.pitch, camera.radius)
    };
    // Entering the world: the first zone, then the camera, as `setup_scene`
    // does them.
    app.world_mut()
        .run_system_once(|mut commands: Commands| {
            spawn_camera(
                &mut commands,
                placed_facing(100.0),
                120.0,
                ProjectionStyle::Perspective,
            );
        })
        .unwrap();
    let (yaw, pitch, radius) = camera(&mut app);
    assert_walks_along(yaw, 100.0);
    assert_eq!((pitch, radius), (CHASE_PITCH, 120.0));
    assert!((CHASE_PITCH - (-20.0_f32).to_radians()).abs() < f32::EPSILON);
    // The player has turned the camera and zoomed; a zone entry facing 400
    // turns it behind them again and keeps the rest.
    app.world_mut()
        .run_system_once(|mut cameras: Query<&mut OrbitCamera>| {
            let mut camera = cameras.single_mut().unwrap();
            camera.pitch = -0.9;
            camera.radius = 60.0;
        })
        .unwrap();
    app.world_mut()
        .run_system_once(|mut commands: Commands, mut scene: zone::Scene| {
            let zone = eq_client_assets::ZoneAsset {
                regions: eq_client_assets::regions::ZoneRegions::default(),
                short_name: "test".to_owned(),
                primitives: Vec::new(),
                terrain_materials: Vec::new(),
                point_lights: Vec::new(),
                day_light: None,
                sky_light: None,
                own_ambient: [0.0; 3],
                textures: Vec::new(),
                models: Vec::new(),
                objects: Vec::new(),
                prepared_textures: eq_client_assets::prepared::Textures::default(),
                objects_unplaced: 0,
                object_skins_skipped: 0,
                object_lights_skipped: 0,
                pictureless: Vec::new(),
                layout: eq_client_assets::ZoneLayout::default(),
                surface_light: eq_client_assets::SurfaceLight::default(),
                collision: Vec::new(),
            };
            let staged = scene.stage();
            scene.enter(
                &mut commands,
                zone::Entry {
                    zone,
                    character: None,
                    placed: placed_facing(400.0),
                    body: PlayerBody {
                        feet_offset: 3.0,
                        height: 6.0,
                        size: 6.0,
                    },
                    native_head: None,
                    native_body: None,
                    scale: 1.0,
                    zone_scale: eq_client_assets::scale::ZoneScale::default(),
                }
                .prepare(
                    zone::Preparing {
                        terrain_only: true,
                        ..default()
                    },
                    staged,
                ),
                &mut eq_client_assets::regions::ZoneRegions::default(),
            );
        })
        .unwrap();
    app.update();
    let (yaw, pitch, radius) = camera(&mut app);
    assert_walks_along(yaw, 400.0);
    assert_eq!((pitch, radius), (-0.9, 60.0));
    // Settling the player in place never turns the camera.
    app.world_mut()
        .run_system_once(|mut commands: Commands, mut scene: zone::Scene| {
            scene.place(&mut commands, placed_facing(256.0), None);
        })
        .unwrap();
    app.update();
    assert_eq!(camera(&mut app), (yaw, -0.9, 60.0));
}

#[test]
fn a_long_frame_never_eases_the_camera_past_the_way_clear() {
    use super::*;
    assert!((eased_distance(30.0, 12.0, 1.0 / 60.0) - 12.0).abs() < f32::EPSILON);
    for seconds in [0.0, 1.0 / 60.0, 0.1, 0.3, 5.0, 1.0e6] {
        let next = eased_distance(10.0, 40.0, seconds);
        assert!((10.0..=40.0).contains(&next), "{seconds}: {next}");
    }
    // About 95% of the way out in 0.3 s.
    let three_tenths = eased_distance(10.0, 40.0, 0.3);
    assert!((38.0..40.0).contains(&three_tenths), "{three_tenths}");
}

#[test]
fn the_top_down_view_keeps_its_own_pitch_and_zoom() {
    use super::*;
    use bevy::input::mouse::MouseWheel;
    let mut app = App::new();
    camera::testing::install_look(&mut app);
    app.init_resource::<chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .init_resource::<items::ItemState>()
        .init_resource::<inventory::InventoryState>()
        .add_message::<MouseWheel>()
        .init_resource::<windows::pointer::Wheel>()
        .init_resource::<options::OptionsState>()
        .init_resource::<Time>()
        .insert_resource(online::OnlineState::new(false))
        .add_systems(
            Update,
            (camera::turn, windows::pointer::wheel, orbit_camera).chain(),
        );
    let mut window = Window {
        focused: true,
        ..default()
    };
    window.set_physical_cursor_position(Some(bevy::math::DVec2::new(50.0, 50.0)));
    let window = app
        .world_mut()
        .spawn((window, bevy::window::PrimaryWindow))
        .id();
    let camera = app
        .world_mut()
        .spawn((
            OrbitCamera {
                focus: Vec3::ZERO,
                yaw: 0.0,
                pitch: -1.0,
                radius: 300.0,
                pulled: None,
                view: default(),
                look: 0.0,
            },
            Transform::default(),
            Projection::Orthographic(OrthographicProjection::default_3d()),
        ))
        .id();
    camera::testing::button(&mut app, MouseButton::Right, true);
    // Dragged far and wheeled out: it tilts to its steepest and
    // backs off past the chase camera's 200 units.
    for _ in 0..20 {
        app.world_mut().write_message(MouseMotion {
            delta: Vec2::new(0.0, 200.0),
        });
        app.world_mut().write_message(MouseWheel {
            unit: bevy::input::mouse::MouseScrollUnit::Line,
            phase: bevy::input::touch::TouchPhase::Moved,
            x: 0.0,
            y: -3.0,
            window,
        });
        app.update();
    }
    let state = app.world().get::<OrbitCamera>(camera).unwrap();
    assert!((state.pitch + 1.45).abs() < 1e-6, "{}", state.pitch);
    assert!(state.radius > 1000.0, "{}", state.radius);
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "Keep the ordered integration scenario and its assertions together"
)]
fn camera_input_is_consumed_over_panels() {
    use super::*;
    use bevy::input::mouse::MouseWheel;
    let mut app = App::new();
    camera::testing::install_look(&mut app);
    app.init_resource::<chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .init_resource::<items::ItemState>()
        .init_resource::<inventory::InventoryState>()
        .add_message::<MouseWheel>()
        .init_resource::<windows::pointer::Wheel>()
        .init_resource::<options::OptionsState>()
        .init_resource::<Time>()
        .insert_resource(online::OnlineState::new(false))
        .add_systems(
            Update,
            (camera::turn, windows::pointer::wheel, orbit_camera).chain(),
        );
    let mut window = Window {
        focused: true,
        ..default()
    };
    window.set_physical_cursor_position(Some(bevy::math::DVec2::new(50.0, 50.0)));
    let window = app
        .world_mut()
        .spawn((window, bevy::window::PrimaryWindow))
        .id();
    // Layout-only HUD roots span the viewport but must not capture empty space.
    app.world_mut().spawn((
        hud::HudRoot,
        ComputedNode {
            size: Vec2::splat(2000.0),
            ..default()
        },
        UiGlobalTransform::default(),
    ));
    let panel = app
        .world_mut()
        .spawn((
            windows::Frame::default(),
            ComputedNode {
                size: Vec2::splat(200.0),
                ..default()
            },
            UiGlobalTransform::default(),
        ))
        .id();
    let camera = app
        .world_mut()
        .spawn((
            OrbitCamera {
                focus: Vec3::ZERO,
                yaw: 0.0,
                pitch: -0.5,
                radius: 40.0,
                pulled: None,
                view: default(),
                look: 0.0,
            },
            Transform::default(),
        ))
        .id();
    camera::testing::button(&mut app, MouseButton::Right, true);
    let send_input = |app: &mut App| {
        app.world_mut().write_message(MouseMotion {
            delta: Vec2::new(20.0, 10.0),
        });
        app.world_mut().write_message(MouseWheel {
            unit: bevy::input::mouse::MouseScrollUnit::Line,
            phase: bevy::input::touch::TouchPhase::Moved,
            x: 0.0,
            y: 1.0,
            window,
        });
    };
    send_input(&mut app);
    app.update();
    let state = app.world().get::<OrbitCamera>(camera).unwrap();
    assert_eq!((state.yaw, state.pitch, state.radius), (0.0, -0.5, 40.0));
    // A hidden panel has zero layout size and no longer captures the pointer.
    app.world_mut().get_mut::<ComputedNode>(panel).unwrap().size = Vec2::ZERO;
    app.update();
    assert_eq!(app.world().get::<OrbitCamera>(camera).unwrap().yaw, 0.0);
    camera::testing::button(&mut app, MouseButton::Right, false);
    camera::testing::button(&mut app, MouseButton::Right, true);
    send_input(&mut app);
    app.update();
    let state = app.world().get::<OrbitCamera>(camera).unwrap();
    assert!(state.yaw < 0.0 && state.pitch < -0.5 && state.radius < 40.0);
    let previous = (state.yaw, state.pitch, state.radius);
    // The inventory toggle is a standalone button, not a window frame.
    let button = app
        .world_mut()
        .spawn((
            Button,
            InheritedVisibility::VISIBLE,
            ComputedNode {
                size: Vec2::splat(200.0),
                ..default()
            },
            UiGlobalTransform::default(),
        ))
        .id();
    camera::testing::button(&mut app, MouseButton::Right, false);
    camera::testing::button(&mut app, MouseButton::Right, true);
    send_input(&mut app);
    app.update();
    let state = app.world().get::<OrbitCamera>(camera).unwrap();
    assert_eq!((state.yaw, state.pitch, state.radius), previous);
    app.world_mut().despawn(button);
    app.update();
    let state = app.world().get::<OrbitCamera>(camera).unwrap();
    assert_eq!((state.yaw, state.pitch, state.radius), previous);
    // Losing the window lets go of the look; the wheel still zooms.
    keys::testing::lose_window(&mut app);
    send_input(&mut app);
    app.update();
    let state = app.world().get::<OrbitCamera>(camera).unwrap();
    assert_eq!((state.yaw, state.pitch), (previous.0, previous.1));
    assert!(state.radius < previous.2);
    let previous = (state.yaw, state.pitch, state.radius);
    // The Mouse page's options: moving up looks the other way, and the
    // wheel no longer zooms.
    {
        let mut options = app.world_mut().resource_mut::<options::OptionsState>();
        options.options.invert_y = true;
        options.options.wheel_zoom = false;
    }
    camera::testing::button(&mut app, MouseButton::Right, false);
    camera::testing::button(&mut app, MouseButton::Right, true);
    send_input(&mut app);
    app.update();
    let state = app.world().get::<OrbitCamera>(camera).unwrap();
    assert!(state.pitch > previous.1);
    // With wheel zoom disabled, pitching keeps the camera's distance
    // along its sightline.
    assert!((state.radius - previous.2).abs() < 1e-3);
    let previous = (state.pitch, state.radius);
    // A retired setting in an old file cannot restore the height cap.
    {
        let mut state = app.world_mut().resource_mut::<options::OptionsState>();
        let previous = std::mem::take(&mut state.options);
        state.options = eq_client_core::options::Options::read("free_chase_tilt = false", previous);
    }
    send_input(&mut app);
    app.update();
    let state = app.world().get::<OrbitCamera>(camera).unwrap();
    assert!(state.pitch > previous.0);
    assert!((state.radius - previous.1).abs() < 1e-3);
}

#[test]
fn offline_falling_pauses_for_character_selection_and_online_players() {
    use super::*;
    let geometry = [
        [[-20.0, 0.0, -20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, 20.0]],
    ];
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    let mut time = Time::<()>::default();
    time.advance_by(std::time::Duration::from_millis(50));
    app.insert_resource(time)
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .insert_resource(online::OnlineState::new(false))
        .insert_resource(Collision(Some(
            eq_client_core::movement::CollisionWorld::new(geometry).unwrap(),
        )))
        .add_systems(Update, offline_walk::move_player);
    app.world_mut().spawn((
        Window {
            focused: false,
            ..default()
        },
        bevy::window::PrimaryWindow,
    ));
    app.world_mut().spawn(OrbitCamera {
        focus: Vec3::ZERO,
        radius: 10.0,
        yaw: 0.0,
        pitch: 0.0,
        pulled: None,
        view: default(),
        look: 0.0,
    });
    let player = app
        .world_mut()
        .spawn((
            Player,
            PlayerBody {
                feet_offset: 0.0,
                height: 6.0,
                size: 6.0,
            },
            Transform::from_xyz(0.0, 10.0, 0.0),
        ))
        .id();
    app.update();
    let first = app.world().get::<Transform>(player).unwrap().translation.y;
    app.update();
    let second = app.world().get::<Transform>(player).unwrap().translation.y;
    assert!(first < 10.0 && second < first);
    app.world_mut()
        .resource_mut::<online::OnlineState>()
        .selection = Some(character_select::Selection::new(1, Vec::new()));
    app.update();
    assert_eq!(
        app.world().get::<Transform>(player).unwrap().translation.y,
        second
    );
    app.world_mut()
        .resource_mut::<online::OnlineState>()
        .selection = None;
    app.update();
    let resumed = app.world().get::<Transform>(player).unwrap().translation.y;
    assert!(resumed < second);
    app.world_mut()
        .resource_mut::<online::OnlineState>()
        .enabled = true;
    app.update();
    assert_eq!(
        app.world().get::<Transform>(player).unwrap().translation.y,
        resumed
    );
}

use bevy::math::Vec3;

use super::{
    bevy_texture_coordinates, camera_relative_direction, generate_mip_chain, triangle_height_at,
};

#[test]
fn interpolates_height_inside_a_terrain_triangle() {
    let triangle = [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(10.0, 10.0, 0.0),
        Vec3::new(0.0, 0.0, 10.0),
    ];

    assert_eq!(triangle_height_at(triangle, 5.0, 0.0), Some(5.0));
    assert_eq!(triangle_height_at(triangle, 11.0, 0.0), None);
}

#[test]
fn movement_tracks_camera_yaw() {
    assert!(camera_relative_direction(0.0, 1.0, 0.0).abs_diff_eq(Vec3::NEG_Z, 0.000_001));
    assert!(
        camera_relative_direction(0.0, 1.0, std::f32::consts::FRAC_PI_2)
            .abs_diff_eq(Vec3::NEG_X, 0.000_001)
    );
    assert!(
        camera_relative_direction(1.0, 1.0, 0.0)
            .abs_diff_eq(Vec3::new(1.0, 0.0, -1.0).normalize(), 0.000_001)
    );
}

#[test]
fn generates_complete_non_square_mip_chain() {
    let (pixels, levels) = generate_mip_chain(4, 2, vec![255; 4 * 2 * 4]);
    assert_eq!(levels, 3);
    assert_eq!(pixels.len(), (4 * 2 + 2 + 1) * 4);
}

#[test]
fn converts_classic_wld_v_coordinates_for_bevy() {
    assert_eq!(
        bevy_texture_coordinates(vec![[0.25, 0.75], [-2.0, 3.0]]),
        vec![[0.25, -0.75], [-2.0, -3.0]]
    );
}
