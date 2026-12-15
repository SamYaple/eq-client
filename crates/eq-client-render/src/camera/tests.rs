use super::*;
use crate::keys::Act;
use crate::keys::Holder;

#[test]
fn the_mouse_turns_races_216_472_and_141_no_faster_than_the_program() {
    let unit = std::f32::consts::TAU / 512.0;
    // A 50 ms frame: 8 heading units for a horse's races, 3 for 141.
    for race in [216, 472] {
        assert!((mouse_turn_capped(1.0, Some(race), 0.05) - 8.0 * unit).abs() < 1e-6);
        assert!((mouse_turn_capped(-1.0, Some(race), 0.05) + 8.0 * unit).abs() < 1e-6);
    }
    assert!((mouse_turn_capped(1.0, Some(141), 0.05) - 3.0 * unit).abs() < 1e-6);
    // Half the frame, half the turn; a small drag isn't held.
    assert!((mouse_turn_capped(1.0, Some(141), 0.025) - 1.5 * unit).abs() < 1e-6);
    assert!((mouse_turn_capped(unit, Some(141), 0.05) - unit).abs() < 1e-7);
    // Every other race, or none yet, turns as dragged.
    assert!((mouse_turn_capped(1.0, Some(1), 0.05) - 1.0).abs() < f32::EPSILON);
    assert!((mouse_turn_capped(1.0, None, 0.05) - 1.0).abs() < f32::EPSILON);
}

#[test]
fn the_scene_camera_draws_colours_without_a_tone_curve() {
    let mut world = World::new();
    let mut queue = bevy::ecs::world::CommandQueue::default();
    let mut commands = Commands::new(&mut queue, &world);
    spawn_camera(
        &mut commands,
        Transform::IDENTITY,
        100.0,
        crate::ProjectionStyle::Perspective,
    );
    queue.apply(&mut world);
    let tone = world
        .query_filtered::<&bevy::core_pipeline::tonemapping::Tonemapping, With<OrbitCamera>>()
        .single(&world)
        .copied()
        .unwrap();
    assert_eq!(tone, bevy::core_pipeline::tonemapping::Tonemapping::None);
}

fn free_app() -> (App, Entity, Entity) {
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    // Detached-camera controls are explicit test assignments. Native
    // F9 and Page Up/Down belong to different camera commands.
    for (act, key) in [
        (Act::FreeCamera, KeyCode::F9),
        (Act::CameraUp, KeyCode::PageUp),
        (Act::CameraDown, KeyCode::PageDown),
        (Act::CameraForward, KeyCode::KeyW),
    ] {
        crate::keys::testing::bind(&mut app, act, crate::keys::Chord::key(key));
    }
    let mut time = Time::<()>::default();
    time.advance_by(std::time::Duration::from_secs(1));
    app.insert_resource(time)
        .init_resource::<crate::navigation::NavigationKeys>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<MouseLook>()
        .init_resource::<chat::ChatState>()
        .init_resource::<items::ItemState>()
        .init_resource::<inventory::InventoryState>()
        .init_resource::<options::OptionsState>()
        .init_resource::<windows::pointer::Wheel>()
        .add_message::<MouseMotion>()
        .insert_resource(online::OnlineState::new(false))
        .insert_resource(Collision(Some(
            eq_client_core::movement::CollisionWorld::new([
                [
                    [-1000.0, 0.0, -1000.0],
                    [1000.0, 0.0, 1000.0],
                    [1000.0, 0.0, -1000.0],
                ],
                [
                    [-1000.0, 0.0, -1000.0],
                    [-1000.0, 0.0, 1000.0],
                    [1000.0, 0.0, 1000.0],
                ],
                [
                    [-100.0, -100.0, -2.0],
                    [100.0, -100.0, -2.0],
                    [100.0, 100.0, -2.0],
                ],
                [
                    [-100.0, -100.0, -2.0],
                    [100.0, 100.0, -2.0],
                    [-100.0, 100.0, -2.0],
                ],
            ])
            .unwrap(),
        )))
        .add_systems(
            Update,
            (toggle_free, crate::move_player, fly_camera, orbit_camera).chain(),
        );
    app.world_mut().spawn((
        Window {
            focused: true,
            ..default()
        },
        bevy::window::PrimaryWindow,
    ));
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
    let orbit = OrbitCamera {
        focus: Vec3::new(0.0, 3.0, 0.0),
        radius: 30.0,
        yaw: 0.0,
        pitch: -0.35,
        pulled: None,
        view: default(),
        look: 0.0,
    };
    let camera = app.world_mut().spawn((orbit_transform(&orbit), orbit)).id();
    (app, camera, player)
}

fn press(app: &mut App, key: KeyCode) {
    let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    input.reset_all();
    input.press(key);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
}

#[test]
fn the_free_camera_setting_off_leaves_the_key_dead_and_returns_a_detached_camera() {
    let (mut app, camera, _) = free_app();
    press(&mut app, KeyCode::F9);
    assert!(app.world().get::<FreeCamera>(camera).is_some());
    app.world_mut()
        .resource_mut::<options::OptionsState>()
        .options
        .qol
        .set(eq_client_core::qol::Fix::FreeCamera, false);
    app.update();
    assert!(app.world().get::<FreeCamera>(camera).is_none());
    press(&mut app, KeyCode::F9);
    assert!(app.world().get::<FreeCamera>(camera).is_none());
    // A fly key leaves the camera on its orbit around the player.
    press(&mut app, KeyCode::KeyW);
    assert!(app.world().get::<FreeCamera>(camera).is_none());
    let orbit = app.world().get::<OrbitCamera>(camera).unwrap();
    assert!(
        app.world()
            .get::<Transform>(camera)
            .unwrap()
            .translation
            .abs_diff_eq(orbit_transform(orbit).translation + Vec3::Y * 2.4, 1e-5)
    );
}

#[test]
fn free_camera_crosses_walls_and_floor_and_returns_to_the_current_player() {
    let (mut app, camera, player) = free_app();
    let before = *app.world().get::<Transform>(camera).unwrap();
    press(&mut app, KeyCode::F9);
    assert!(app.world().get::<FreeCamera>(camera).is_some());
    assert!(
        app.world()
            .get::<Transform>(camera)
            .unwrap()
            .translation
            .abs_diff_eq(before.translation, 1e-5)
    );
    // Holding the toggle does not switch again.
    app.update();
    assert!(app.world().get::<FreeCamera>(camera).is_some());
    press(&mut app, KeyCode::KeyW);
    let flying = *app.world().get::<Transform>(camera).unwrap();
    assert!(flying.translation.z < -2.0 && flying.translation.y < 0.0);
    assert!(
        app.world()
            .get::<Transform>(player)
            .unwrap()
            .translation
            .abs_diff_eq(Vec3::new(0.0, 3.0, 0.0), 1e-5)
    );
    // A server placement while detached never drags the camera along.
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.world_mut()
        .get_mut::<Transform>(player)
        .unwrap()
        .translation
        .x = 80.0;
    app.update();
    assert!(
        app.world()
            .get::<Transform>(camera)
            .unwrap()
            .translation
            .abs_diff_eq(flying.translation, 1e-5)
    );
    press(&mut app, KeyCode::F9);
    assert!(app.world().get::<FreeCamera>(camera).is_none());
    let orbit = app.world().get::<OrbitCamera>(camera).unwrap();
    assert!(orbit.focus.abs_diff_eq(Vec3::new(80.0, 3.0, 0.0), 1e-5));
    assert!(
        app.world()
            .get::<Transform>(camera)
            .unwrap()
            .translation
            .abs_diff_eq(orbit_transform(orbit).translation + Vec3::Y * 2.4, 1e-5)
    );
    assert!((orbit.radius - 30.0).abs() < 1e-5 && (orbit.pitch + 0.35).abs() < 1e-5);
}

#[test]
fn free_camera_respects_typing_focus_and_vertical_keys() {
    let (mut app, camera, _) = free_app();
    // A text field other than the chat line keeps even the F-keys.
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .set(Holder::Quantity, true);
    press(&mut app, KeyCode::F9);
    assert!(app.world().get::<FreeCamera>(camera).is_none());
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .set(Holder::Quantity, false);
    press(&mut app, KeyCode::F9);
    let before = app.world().get::<Transform>(camera).unwrap().translation;
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .set(Holder::Quantity, true);
    press(&mut app, KeyCode::KeyW);
    assert!(
        app.world()
            .get::<Transform>(camera)
            .unwrap()
            .translation
            .abs_diff_eq(before, 1e-5)
    );
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .set(Holder::Quantity, false);
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    app.world_mut().get_mut::<Window>(window).unwrap().focused = false;
    press(&mut app, KeyCode::F9);
    assert!(app.world().get::<FreeCamera>(camera).is_some());
    press(&mut app, KeyCode::KeyW);
    assert!(
        app.world()
            .get::<Transform>(camera)
            .unwrap()
            .translation
            .abs_diff_eq(before, 1e-5)
    );
    app.world_mut().get_mut::<Window>(window).unwrap().focused = true;
    press(&mut app, KeyCode::PageUp);
    let up = app.world().get::<Transform>(camera).unwrap().translation;
    assert!(up.y > before.y && (up.z - before.z).abs() < 1e-5);
    press(&mut app, KeyCode::PageDown);
    assert!(
        app.world()
            .get::<Transform>(camera)
            .unwrap()
            .translation
            .abs_diff_eq(before, 1e-5)
    );
    // Leaving a session also returns the view, without another key press.
    app.world_mut()
        .resource_mut::<online::OnlineState>()
        .enabled = true;
    app.update();
    assert!(app.world().get::<FreeCamera>(camera).is_none());
}

#[test]
fn detaching_a_zoomed_out_camera_keeps_the_extended_view_distance() {
    let (mut app, camera, _) = free_app();
    let mut settings = crate::ViewerSettings::default();
    settings.0.installed_client = eq_client_assets::ui::InstalledClient::Titanium;
    app.insert_resource(settings);
    app.world_mut()
        .get_mut::<OrbitCamera>(camera)
        .unwrap()
        .radius = 1000.0;
    app.world_mut()
        .entity_mut(camera)
        .insert(Projection::Perspective(PerspectiveProjection::default()));
    app.update();
    let Projection::Perspective(before) = app.world().get::<Projection>(camera).unwrap() else {
        panic!("expected perspective view")
    };
    let distance = before.far;
    assert!(distance > eq_client_assets::camera::FarPlane::UNCLIPPED);
    press(&mut app, KeyCode::F9);
    let Projection::Perspective(after) = app.world().get::<Projection>(camera).unwrap() else {
        panic!("expected perspective view")
    };
    assert_eq!(after.far.to_bits(), distance.to_bits());
}

#[test]
fn a_look_begun_over_the_world_lasts_over_windows_until_let_go() {
    let mut app = crate::testing::app();
    testing::install_look(&mut app);
    testing::button(&mut app, MouseButton::Right, true);
    app.update();
    assert!(app.world().resource::<MouseLook>().held);
    // The pointer passes over a window while the button stays down.
    app.world_mut().resource_mut::<chat::ChatState>().hovered = true;
    app.update();
    assert!(app.world().resource::<MouseLook>().held);
    testing::button(&mut app, MouseButton::Right, false);
    app.update();
    assert!(!app.world().resource::<MouseLook>().held);
}

#[test]
fn a_press_begun_over_a_window_stays_the_windows() {
    let mut app = crate::testing::app();
    testing::install_look(&mut app);
    app.world_mut().resource_mut::<chat::ChatState>().hovered = true;
    testing::button(&mut app, MouseButton::Right, true);
    testing::button(&mut app, MouseButton::Left, true);
    app.update();
    assert!(!app.world().resource::<MouseLook>().held);
    assert!(
        app.world()
            .resource::<ButtonInput<MouseButton>>()
            .just_pressed(MouseButton::Left)
    );
    // Dragged off the window onto the world, it still turns nothing.
    app.world_mut().resource_mut::<chat::ChatState>().hovered = false;
    app.update();
    assert!(!app.world().resource::<MouseLook>().held);
}

#[test]
fn the_far_plane_sits_at_the_clip_from_the_camera() {
    // The program gives the camera itself the far clip (N7), so zooming
    // out never carries it farther.
    for radius in [2.0, 200.0] {
        let mut projection = Projection::Perspective(PerspectiveProjection::default());
        fit_projection(&mut projection, radius, Some(2400.0));
        let Projection::Perspective(perspective) = &projection else {
            unreachable!("fitting keeps the projection's kind");
        };
        assert_eq!(perspective.far.to_bits(), 2400.0_f32.to_bits());
        assert!(fitted(&projection, radius, Some(2400.0)));
    }
    // A clip of nothing still leaves a depth; no clip follows the orbit.
    assert_eq!(far_plane(50.0, Some(0.0)).to_bits(), NEAREST_FAR.to_bits());
    assert_eq!(far_plane(50.0, None).to_bits(), 500.0_f32.to_bits());
}

#[test]
fn a_point_deeper_than_the_far_plane_is_past_it_wherever_it_lies() {
    let projection = Projection::Perspective(PerspectiveProjection {
        far: 2400.0,
        ..default()
    });
    let view = Transform::default().looking_to(Vec3::NEG_Z, Vec3::Y);
    assert!(!past_far(&projection, &view, Vec3::new(0.0, 0.0, -2399.0)));
    assert!(past_far(&projection, &view, Vec3::new(0.0, 0.0, -2401.0)));
    // Off to the side: farther than the far distance, but not as deep.
    assert!(!past_far(
        &projection,
        &view,
        Vec3::new(1500.0, 0.0, -2300.0)
    ));
    // Behind the camera is never past it, and a top-down view has none.
    assert!(!past_far(&projection, &view, Vec3::new(0.0, 0.0, 3000.0)));
    let top_down = Projection::Orthographic(OrthographicProjection::default_3d());
    assert!(!past_far(&top_down, &view, Vec3::new(0.0, 0.0, -9000.0)));
}

#[test]
fn a_views_corners_see_farther_than_its_depth() {
    // A quarter-turn view as wide as it is tall: a corner's line of sight
    // runs one across and one up for each one deep.
    let projection = Projection::Perspective(PerspectiveProjection {
        fov: std::f32::consts::FRAC_PI_2,
        aspect_ratio: 1.0,
        ..default()
    });
    let corner = corner_reach(&projection).unwrap();
    assert!((corner - 3.0_f32.sqrt()).abs() < 1e-5, "{corner}");
    let top_down = Projection::Orthographic(OrthographicProjection::default_3d());
    assert_eq!(corner_reach(&top_down), None);
}

/// The camera's height above the pivot and its distance behind it.
fn height_and_distance(camera: &OrbitCamera) -> (f32, f32) {
    let offset = orbit_transform(camera).translation - camera.focus;
    (offset.y, offset.with_y(0.0).length())
}

#[test]
fn the_chase_camera_sits_within_the_programs_height_and_distance() {
    let limits = eq_client_assets::camera::TITANIUM;
    let mut camera = OrbitCamera {
        focus: Vec3::ZERO,
        radius: 100.0,
        yaw: 0.0,
        pitch: -0.2,
        pulled: None,
        view: default(),
        look: 0.0,
    };
    // Within the limits, nothing moves.
    let (height, distance) = height_and_distance(&camera);
    chase(&mut camera, limits, 0.0, 1.0);
    let (same_height, same_distance) = height_and_distance(&camera);
    assert!((same_height - height).abs() < 1e-3 && (same_distance - distance).abs() < 1e-3);
    // Tilted down hard, the camera rises only to 30 above the eyes, at
    // the same distance behind.
    chase(&mut camera, limits, 1_000.0, 1.0);
    let (height, behind) = height_and_distance(&camera);
    assert!((height - 30.0).abs() < 1e-3, "{height}");
    assert!((behind - distance).abs() < 1e-3, "{behind}");
    // Tilted up, it comes down to eye level and no lower: it never looks up.
    chase(&mut camera, limits, -1_000.0, 1.0);
    let (height, _) = height_and_distance(&camera);
    assert!(height.abs() < 1e-3, "{height}");
    assert!(camera.pitch.abs() < 1e-6);
    // The wheel moves along the sightline, the distance within 2 to 200.
    chase(&mut camera, limits, 0.1, 1.0);
    let (raised, behind) = height_and_distance(&camera);
    let slope = raised / behind;
    for (zoom, distance) in [(100.0, 200.0), (0.0, 2.0)] {
        chase(&mut camera, limits, 0.0, zoom);
        let (height, behind) = height_and_distance(&camera);
        assert!((behind - distance).abs() < 1e-3, "{behind}");
        assert!((height / behind - slope).abs() < 1e-4, "{height}");
    }
    // Close in, the same 30 is a steep view down.
    chase(&mut camera, limits, 1_000.0, 1.0);
    assert!((height_and_distance(&camera).0 - 30.0).abs() < 1e-3);
    assert!(camera.pitch < -1.5);
}

#[test]
fn the_free_tilt_turns_the_chase_camera_as_far_as_straight_up_or_down_at_any_zoom() {
    use eq_client_assets::camera::{ChaseLeash, ChaseTilt, TITANIUM};
    assert_eq!(tilt(), ChaseTilt::Free);
    for leash in [ChaseLeash::Program, ChaseLeash::Long] {
        let limits = TITANIUM.on_leash(leash).with_tilt(ChaseTilt::Free);
        let mut camera = OrbitCamera {
            focus: Vec3::ZERO,
            radius: 120.0,
            yaw: 0.0,
            pitch: CHASE_PITCH,
            pulled: None,
            view: default(),
            look: 0.0,
        };
        // Down and up as far as 89 degrees, the distance along the
        // sightline unchanged, however high or low that puts it.
        for (tilt, pitch) in [(1_000.0, -89.0_f32), (-1_000.0, 89.0)] {
            chase(&mut camera, limits, tilt, 1.0);
            assert!((camera.pitch - pitch.to_radians()).abs() < 1e-6);
            assert!((camera.radius - 120.0).abs() < 1e-4);
            let (height, _) = height_and_distance(&camera);
            assert!((height.abs() - 120.0 * 89.0_f32.to_radians().sin()).abs() < 1e-2);
            assert!((camera.chase_reach(limits) - 120.0).abs() < 1e-4);
        }
        // The wheel moves along the sightline within the leash.
        chase(&mut camera, limits, 0.0, 0.5);
        assert!((camera.radius - 60.0).abs() < 1e-4);
        assert!((camera.pitch - 89.0_f32.to_radians()).abs() < 1e-6);
        chase(&mut camera, limits, 0.0, 1e6);
        assert!((camera.radius - limits.chase_distance.1).abs() < 1e-2);
        chase(&mut camera, limits, 0.0, 0.0);
        assert!((camera.radius - limits.chase_distance.0).abs() < 1e-6);
        // Turned off from a view below the eyes, the next frame holds
        // the program's: back up to eye level, never looking up.
        chase(&mut camera, limits, -1_000.0, 1.0);
        chase(&mut camera, TITANIUM.on_leash(leash), 0.0, 1.0);
        assert!(camera.pitch <= 0.0);
        let (height, _) = height_and_distance(&camera);
        assert!(height.abs() < 1e-3, "{height}");
    }
}

#[test]
fn the_far_plane_follows_a_steep_free_chase_view_out() {
    use eq_client_assets::camera::{ChaseLeash, ChaseTilt, TITANIUM};
    // Almost overhead at 20,000, the camera is only about 350 behind the
    // player along the ground but 20,000 from the scene it looks at.
    let camera = OrbitCamera {
        focus: Vec3::ZERO,
        radius: 20_000.0,
        yaw: 0.0,
        pitch: -89.0_f32.to_radians(),
        pulled: None,
        view: default(),
        look: 0.0,
    };
    let long = TITANIUM.on_leash(ChaseLeash::Long);
    let free = long.with_tilt(ChaseTilt::Free);
    assert!((past_program(camera.chase_reach(free), TITANIUM) - 19_800.0).abs() < 0.1);
    assert!((camera.chase_reach(long) - camera.behind_distance()).abs() < f32::EPSILON);
}

#[test]
fn the_long_leash_extends_scene_reach_at_steep_pitch() {
    use eq_client_assets::camera::{ChaseLeash, TITANIUM};
    let mut options = eq_client_core::options::Options::default();
    // The long leash by default.
    assert_eq!(leash(&options), ChaseLeash::Long);
    let limits = TITANIUM.on_leash(leash(&options));
    let mut camera = OrbitCamera {
        focus: Vec3::ZERO,
        radius: 100.0,
        yaw: 0.0,
        pitch: -0.2,
        pulled: None,
        view: default(),
        look: 0.0,
    };
    chase(&mut camera, limits, 0.0, 1_000.0);
    for (tilt, height) in [(-1000.0, 0.0), (1000.0, 3_000.0)] {
        chase(&mut camera, limits, tilt, 1.0);
        // Past 200 the height keeps the program's steepest slope there.
        let (high, behind) = height_and_distance(&camera);
        assert!((behind - 20_000.0).abs() < 0.1, "{behind}");
        assert!((high - height).abs() < 0.1, "{high}");
        assert!((past_program(camera.behind_distance(), TITANIUM) - 19_800.0).abs() < 0.1);
    }
    assert!(past_program(150.0, TITANIUM).abs() < f32::EPSILON);
    // Turned off, the program's limit.
    options
        .qol
        .set(eq_client_core::qol::Fix::LongChaseCamera, false);
    assert_eq!(leash(&options), ChaseLeash::Program);
    chase(&mut camera, TITANIUM.on_leash(leash(&options)), 0.0, 1.0);
    let (height, behind) = height_and_distance(&camera);
    assert!((behind - 200.0).abs() < 1e-3, "{behind}");
    assert!((height - 30.0).abs() < 1e-3, "{height}");
}

#[test]
fn captured_left_press_and_release_never_reach_click_consumers() {
    let mut app = crate::testing::app();
    testing::install_look(&mut app);
    testing::button(&mut app, MouseButton::Right, true);
    app.update();
    testing::button(&mut app, MouseButton::Left, true);
    for _ in 0..3 {
        app.update();
        assert!(app.world().resource::<MouseLook>().left);
        let buttons = app.world().resource::<ButtonInput<MouseButton>>();
        assert!(!buttons.pressed(MouseButton::Left));
        assert!(!buttons.just_pressed(MouseButton::Left));
    }
    // Release the right button first, then release left over a UI control.
    testing::button(&mut app, MouseButton::Right, false);
    app.update();
    assert!(!app.world().resource::<MouseLook>().left);
    testing::button(&mut app, MouseButton::Left, false);
    app.update();
    assert!(
        !app.world()
            .resource::<ButtonInput<MouseButton>>()
            .just_released(MouseButton::Left)
    );
    // Two ordinary clicks remain available to UI and the door tracker.
    for _ in 0..2 {
        testing::button(&mut app, MouseButton::Left, true);
        app.update();
        assert!(
            app.world()
                .resource::<ButtonInput<MouseButton>>()
                .just_pressed(MouseButton::Left)
        );
        testing::button(&mut app, MouseButton::Left, false);
        app.update();
        assert!(
            app.world()
                .resource::<ButtonInput<MouseButton>>()
                .just_released(MouseButton::Left)
        );
    }
}

#[test]
fn losing_the_focus_ends_the_look() {
    let mut app = crate::testing::app();
    testing::install_look(&mut app);
    testing::button(&mut app, MouseButton::Right, true);
    testing::button(&mut app, MouseButton::Left, true);
    app.update();
    assert!(app.world().resource::<MouseLook>().left);
    let world = app.world_mut();
    let window = world
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(world)
        .unwrap();
    // Even a focus round trip in one frame ends the native hold.
    for focused in [false, true] {
        world.write_message(WindowFocused { window, focused });
    }
    for _ in 0..2 {
        app.update();
        assert_eq!(*app.world().resource::<MouseLook>(), MouseLook::default());
    }
}

#[test]
fn a_look_during_a_camp_s_countdown_turns_the_view_and_aims_nothing() {
    use eq_client_core::{CampStatus, PostureState, WorldEvent};
    let mut app = App::new();
    testing::install_look(&mut app);
    let mut state = online::OnlineState::new(true);
    online::testing::admit(&mut state, 7, online::testing::player(1));
    online::testing::news(
        &mut state,
        [WorldEvent::Posture {
            spawn_id: 1,
            posture: PostureState::Sitting,
        }],
    );
    app.init_resource::<chat::ChatState>()
        .init_resource::<items::ItemState>()
        .init_resource::<inventory::InventoryState>()
        .init_resource::<options::OptionsState>()
        .init_resource::<Time>()
        .insert_resource(state)
        .add_systems(Update, turn);
    app.world_mut().spawn((
        Window {
            focused: true,
            ..default()
        },
        bevy::window::PrimaryWindow,
    ));
    let camera = app
        .world_mut()
        .spawn((
            OrbitCamera {
                focus: Vec3::ZERO,
                yaw: 0.0,
                pitch: -0.35,
                radius: 20.0,
                pulled: None,
                view: default(),
                look: 0.0,
            },
            Transform::default(),
        ))
        .id();
    testing::button(&mut app, MouseButton::Right, true);
    let drag = |app: &mut App| {
        app.world_mut().write_message(MouseMotion {
            delta: Vec2::new(40.0, 0.0),
        });
        app.update();
        (
            app.world().get::<OrbitCamera>(camera).unwrap().yaw,
            app.world().resource::<MouseAim>().heading,
        )
    };
    // Sitting with no camp, the look aims the body and leaves the view to
    // follow it.
    let (yaw, aimed) = drag(&mut app);
    assert!(
        yaw.abs() < f32::EPSILON && aimed.is_some(),
        "{yaw} {aimed:?}"
    );
    // The countdown holds the facing: the same drag turns the view alone.
    online::testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [WorldEvent::Camp(CampStatus::Preparing)],
    );
    let (yaw, aimed) = drag(&mut app);
    assert!(yaw.abs() > 1e-3 && aimed.is_none(), "{yaw} {aimed:?}");
}
