use super::refused;
use crate::{
    Collision, Player, PlayerBody,
    motion::{Controls, input},
    online::{self, testing},
    outbox::Outbox,
};
use bevy::prelude::*;
use eq_client_assets::ui::InstalledClient;
use eq_client_core::StepCommand;
use eq_client_core::{
    ClientCommand, GameDialect, Posture, PostureState, WorldEvent,
    movement::{AirborneController, CollisionWorld},
    world_position,
};
use eq_client_core::{PostureCommand, stamp::Stamped};
use eq_client_core::{movement::MotionAnswer, stamp::Admitted};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

#[path = "../tests/headroom_aft.rs"]
mod aft;
#[path = "../tests/headroom_forward.rs"]
mod forward;
#[path = "../tests/headroom_ship_fixture.rs"]
mod ship_fixture;
const HUMAN: PlayerBody = PlayerBody {
    feet_offset: 3.75,
    height: 6.677_319_5,
    size: 6.0,
};

#[test]
fn headroom_gallery_held_forward_stays_ducked_after_the_deadline() {
    let (mut app, receiver) = app(InstalledClient::Titanium, 12.0);
    app.insert_resource(Collision(Some(
        CollisionWorld::new(plane(4.0, true).into_iter().chain(plane(12.0, false))).unwrap(),
    )));
    testing::place(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        world_position([0.0, 7.75, -10.0], 0.0),
    );
    let now = Instant::now();
    app.world_mut()
        .resource_scope(|world, mut controls: Mut<Controls>| {
            controls.vertical.headroom.refused(
                InstalledClient::Titanium,
                world.resource::<online::OnlineState>().world(),
                Some(PostureState::Standing),
                true,
                now,
            );
            controls.test.sampling.span = Some(0.05);
            controls.granted.speed = Some(10.0);
        });
    posture(&mut app, PostureState::Ducking);
    for millis in [2_001, 2_100, 2_200, 2_500, 3_000] {
        app.world_mut().resource_mut::<Controls>().test.now =
            Some(now + Duration::from_millis(millis));
        app.update();
        assert_eq!(
            accepted_commands(&mut app, &receiver),
            Vec::<Posture>::new()
        );
    }
    assert_eq!(
        app.world()
            .resource::<online::OnlineState>()
            .world()
            .posture(7),
        Some(PostureState::Ducking)
    );
}

fn plane(y: f32, up: bool) -> Vec<[[f32; 3]; 3]> {
    let mut faces = vec![
        [[-20.0, y, -20.0], [-20.0, y, 20.0], [20.0, y, 20.0]],
        [[-20.0, y, -20.0], [20.0, y, 20.0], [20.0, y, -20.0]],
    ];
    if !up {
        for face in &mut faces {
            face.swap(1, 2);
        }
    }
    faces
}

fn room(ceiling: f32) -> CollisionWorld {
    CollisionWorld::new(plane(0.0, true).into_iter().chain(plane(ceiling, false))).unwrap()
}

fn app(client: InstalledClient, ceiling: f32) -> (App, mpsc::Receiver<ClientCommand>) {
    let (mut app, _) = crate::motion::tests::fixture();
    let (sender, receiver) = mpsc::sync_channel(16);
    app.insert_resource(Outbox::new(Some(sender)))
        .insert_resource(Collision(Some(room(ceiling))))
        .add_systems(Update, (crate::posture::refresh, input).chain());
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = client;
    {
        let world = app.world_mut();
        let mut player = world.query::<(&mut PlayerBody, &mut Transform)>();
        let (mut body, mut transform) = player.single_mut(world).unwrap();
        *body = HUMAN;
        transform.translation = Vec3::Y * HUMAN.feet_offset;
    }
    let mut online = app.world_mut().resource_mut::<online::OnlineState>();
    testing::place(&mut online, world_position([0.0, 3.75, 0.0], 0.0));
    testing::generation(
        &mut online,
        if client == InstalledClient::EqMac {
            GameDialect::EqMac
        } else {
            GameDialect::Titanium
        },
    );
    testing::news(
        &mut online,
        [WorldEvent::Posture {
            spawn_id: 7,
            posture: PostureState::Standing,
        }],
    );
    (app, receiver)
}

fn posture(app: &mut App, posture: PostureState) {
    testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [WorldEvent::Posture {
            spawn_id: 7,
            posture,
        }],
    );
}

fn commands(receiver: &mpsc::Receiver<ClientCommand>) -> Vec<Posture> {
    receiver
        .try_iter()
        .filter_map(|command| match command {
            ClientCommand::Posture(Stamped {
                command: PostureCommand::Set { posture, .. },
                ..
            }) => Some(posture),
            _ => None,
        })
        .collect()
}

// Return is evaluated on a later own move. Feed the actual queued request
// back as a local worker submission so the next input pass can propose it.
fn accepted_commands(app: &mut App, receiver: &mpsc::Receiver<ClientCommand>) -> Vec<Posture> {
    let mut postures = Vec::new();
    for command in receiver.try_iter() {
        match command {
            ClientCommand::Posture(Stamped {
                command: PostureCommand::Set { posture, .. },
                ..
            }) => postures.push(posture),
            ClientCommand::Step(Stamped {
                stamp,
                command: StepCommand::Move(request),
            }) => {
                let request = stamp.on(request);
                testing::news(
                    &mut app.world_mut().resource_mut::<online::OnlineState>(),
                    [WorldEvent::MotionAnswer(Admitted {
                        session_id: request.stamp.session_id,
                        event: MotionAnswer::Sent {
                            created: request.stamp.created,
                            position: request.command.position,
                            refused: None,
                        },
                    })],
                );
                let mut controls = app.world_mut().resource_mut::<Controls>();
                assert!(controls.moved(Some(request.stamp.session_id), request.stamp.created));
                controls.resolve_carrier(request.stamp.created, false);
                controls.sample.last_accepted = controls
                    .now()
                    .checked_sub(Duration::from_millis(100))
                    .unwrap();
            }
            _ => (),
        }
    }
    postures
}

#[test]
fn actual_input_refuses_then_ducks_once_on_the_next_pass_for_keys_and_scripts() {
    for client in [InstalledClient::Titanium, InstalledClient::EqMac] {
        for enabled in [false, true] {
            for scripted in [false, true] {
                let (mut app, receiver) = app(client, 7.9);
                {
                    let mut options = app
                        .world_mut()
                        .resource_mut::<crate::options::OptionsState>();
                    if client == InstalledClient::Titanium {
                        options.options.allow_auto_duck = enabled;
                        options.options.allow_auto_stand = !enabled;
                    } else {
                        options.options.allow_auto_stand = enabled;
                    }
                }
                if scripted {
                    app.world_mut()
                        .resource_mut::<ButtonInput<KeyCode>>()
                        .reset_all();
                    crate::script::Script::press_keys_for_test(&mut app, &[KeyCode::KeyW]);
                }
                app.update();
                assert!(app.world().resource::<Controls>().vertical.headroom_refused);
                let first: Vec<_> = receiver.try_iter().collect();
                assert!(!first.iter().any(|command| matches!(
                    command,
                    ClientCommand::Posture(Stamped {
                        command: PostureCommand::Set { .. },
                        ..
                    })
                )));
                assert!(first.iter().any(|command| matches!(command, ClientCommand::Step(Stamped { command: StepCommand::Move(request), .. })
                    if request.position.x == 0.0 && request.position.y == 0.0 && request.position.z.to_bits() == 3.75_f32.to_bits())), "{first:?}");
                app.update();
                let expected = if enabled || client == InstalledClient::EqMac {
                    vec![Posture::Ducking]
                } else {
                    vec![]
                };
                assert_eq!(
                    commands(&receiver),
                    expected,
                    "{client:?} option={enabled} script={scripted}"
                );
                app.update();
                assert!(
                    commands(&receiver).is_empty(),
                    "no duplicate before an observed posture"
                );
                assert_eq!(
                    app.world()
                        .resource::<online::OnlineState>()
                        .world()
                        .posture(7),
                    Some(PostureState::Standing)
                );
            }
        }
    }
}

#[test]
fn automatic_return_checks_the_next_floor_before_standing_at_the_bank_boundary() {
    let (mut app, receiver) = app(InstalledClient::Titanium, 12.0);
    let mut triangles = plane(3.8, true);
    triangles.extend(plane(12.0, false));
    // The last two tenths of the approach rise onto the floor4 counter.
    // At the retained origin the gap8.2 passes return's 2S+r=8.15;
    // at the next candidate the gap8 does not. No threshold is changed.
    triangles.extend([
        [[-20.0, 4.0, 0.0], [-20.0, 4.0, 20.0], [20.0, 4.0, 20.0]],
        [[-20.0, 4.0, 0.0], [20.0, 4.0, 20.0], [20.0, 4.0, 0.0]],
    ]);
    app.insert_resource(Collision(Some(CollisionWorld::new(triangles).unwrap())));
    let origin = Vec3::new(0.0, 7.55, -0.5);
    testing::place(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        world_position(origin.to_array(), 0.0),
    );
    let now = Instant::now();
    app.world_mut()
        .resource_scope(|world, mut controls: Mut<Controls>| {
            controls.vertical.headroom.refused(
                InstalledClient::Titanium,
                world.resource::<online::OnlineState>().world(),
                Some(PostureState::Standing),
                true,
                now,
            );
            controls.test.now = Some(now + Duration::from_millis(2_001));
            controls.test.sampling.span = Some(0.05);
            controls.vertical.airborne = Some(AirborneController::default());
            controls.vertical.climb_sent = None;
            controls.granted.speed = Some(120.0);
        });
    posture(&mut app, PostureState::Ducking);
    app.update();
    let sent: Vec<_> = receiver.try_iter().collect();
    assert!(
        !sent.iter().any(|command| matches!(
            command,
            ClientCommand::Posture(Stamped {
                command: PostureCommand::Set {
                    posture: Posture::Standing,
                    ..
                },
                ..
            })
        )),
        "a passing old origin must not stand before the low candidate: {sent:?}"
    );
    assert!(
        sent.iter().any(|command| matches!(command,
        ClientCommand::Step(Stamped { command: StepCommand::Move(request), .. }) if request.position.z > 7.7)),
        "{sent:?}"
    );
    assert!(!app.world().resource::<Controls>().vertical.headroom_refused);
}

#[test]
fn automatic_return_tests_the_manual_origin_bound_at_the_candidate_too() {
    let (mut app, receiver) = app(InstalledClient::Titanium, 10.0);
    let now = Instant::now();
    app.world_mut()
        .resource_scope(|world, mut controls: Mut<Controls>| {
            controls.vertical.headroom.refused(
                InstalledClient::Titanium,
                world.resource::<online::OnlineState>().world(),
                Some(PostureState::Standing),
                true,
                now.checked_sub(Duration::from_millis(2_001)).unwrap(),
            );
        });
    posture(&mut app, PostureState::Ducking);
    // DX9 returns .001 before the authored plane (0x1018f674), so the
    // compared ceiling is9.999. The origin-bound equality still permits.
    let bound = 10.0 - 0.001 - HUMAN.feet_offset;
    for (height, expected) in [(bound + 0.001, false), (bound, true)] {
        // Both pass the independent floor-to-ceiling return requirement.
        app.world_mut()
            .resource_scope(|world, mut controls: Mut<Controls>| {
                assert_eq!(
                    controls
                        .vertical
                        .headroom
                        .drive(
                            InstalledClient::Titanium,
                            world.resource::<online::OnlineState>().world(),
                            world.resource::<Collision>().0.as_ref().unwrap(),
                            &HUMAN,
                            false,
                            world.resource::<Outbox>(),
                            now,
                            Some(Vec3::new(0.0, height, 1.0)),
                            None,
                        )
                        .unwrap(),
                    expected
                );
            });
        assert_eq!(
            commands(&receiver),
            if expected {
                vec![Posture::Standing]
            } else {
                vec![]
            }
        );
    }
}

#[test]
fn automatic_return_checks_the_present_lifted_standing_probe() {
    let (mut app, receiver) = app(InstalledClient::Titanium, 12.0);
    // A one-sided higher shelf is below the lifted standing origin, but
    // above the ducked origin. Return must use the ordinary standing probe
    // too, rather than assuming the ducked floor remains its standing floor.
    let faces = plane(0.0, true)
        .into_iter()
        .chain(plane(4.0, true))
        .chain(plane(12.0, false));
    app.insert_resource(Collision(Some(CollisionWorld::new(faces).unwrap())));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    let now = Instant::now();
    app.world_mut()
        .resource_scope(|world, mut controls: Mut<Controls>| {
            controls.vertical.headroom.refused(
                InstalledClient::Titanium,
                world.resource::<online::OnlineState>().world(),
                Some(PostureState::Standing),
                true,
                now.checked_sub(Duration::from_millis(2_001)).unwrap(),
            );
            controls.test.now = Some(now);
        });
    posture(&mut app, PostureState::Ducking);
    app.update();
    assert!(
        commands(&receiver).is_empty(),
        "the next standing probe refuses"
    );
}

#[test]
fn automatic_return_checks_the_next_standing_step_along_held_input() {
    let (mut app, receiver) = app(InstalledClient::Titanium, 100.0);
    let mut faces = plane(0.0, true);
    faces.extend([
        [[-20.0, 7.9, 0.0], [20.0, 7.9, 0.0], [20.0, 7.9, 3.0]],
        [[-20.0, 7.9, 0.0], [20.0, 7.9, 3.0], [-20.0, 7.9, 3.0]],
    ]);
    app.insert_resource(Collision(Some(CollisionWorld::new(faces).unwrap())));
    testing::place(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        world_position(
            [0.0, HUMAN.feet_offset, -0.9],
            eq_client_core::world_heading(0.0),
        ),
    );
    let now = Instant::now();
    app.world_mut()
        .resource_scope(|world, mut controls: Mut<Controls>| {
            controls.vertical.headroom.refused(
                InstalledClient::Titanium,
                world.resource::<online::OnlineState>().world(),
                Some(PostureState::Standing),
                true,
                now.checked_sub(Duration::from_millis(2_001)).unwrap(),
            );
            controls.test.now = Some(now);
            controls.test.sampling.span = Some(0.1);
            controls.granted.speed = Some(3.0);
        });
    posture(&mut app, PostureState::Ducking);
    app.update();
    let sent = accepted_commands(&mut app, &receiver);
    assert!(
        sent.is_empty(),
        "return at the edge must not precede a refused standing step: {sent:?}"
    );
    assert!(!app.world().resource::<Controls>().vertical.headroom_refused);
}

/// Reconstruct the reported approach from installed geometry. The retained
/// report supplies pose/heading, not its exact frame span or granted speed.
#[test]
#[ignore = "reads an EverQuest installation named by EQ_DIR; no window or session"]
fn installed_felwithe_side_wall_does_not_cycle_posture() {
    let directory = std::path::PathBuf::from(std::env::var_os("EQ_DIR").expect("EQ_DIR"));
    let zone = eq_client_assets::load_zone_collision(&directory, "gfaydark").unwrap();
    let collision = crate::scene_collision::collision_world(
        &zone,
        crate::scene_collision::collision_triangles(&zone),
        Some(HUMAN.feet_offset),
    )
    .unwrap();
    for millis in [50_u16, 100, 150] {
        for speed in [14.0, 30.0, 43.0] {
            let (mut app, receiver) = app(InstalledClient::Titanium, 100.0);
            app.insert_resource(Collision(Some(collision.clone())));
            testing::place(
                &mut app.world_mut().resource_mut::<online::OnlineState>(),
                eq_client_core::WorldPosition {
                    x: -2369.4993,
                    y: -2012.1583,
                    z: 28.256_168,
                    heading: 397.0,
                },
            );
            {
                let origin = app
                    .world()
                    .resource::<online::OnlineState>()
                    .world()
                    .player()
                    .unwrap()
                    .position;
                let world = app.world_mut();
                let mut players = world.query_filtered::<&mut Transform, With<Player>>();
                let mut transform = players.single_mut(world).unwrap();
                transform.translation = Vec3::from_array(eq_client_core::render_position(origin));
                transform.rotation =
                    Quat::from_rotation_y(eq_client_core::render_heading(origin.heading));
            }
            let begin = Instant::now();
            let mut flips = Vec::new();
            let mut attempted = false;
            let mut refused = false;
            for frame in 0..(10_000 / millis) {
                {
                    let mut controls = app.world_mut().resource_mut::<Controls>();
                    controls.test.now =
                        Some(begin + Duration::from_millis(u64::from(frame * millis)));
                    controls.test.sampling.span = Some(f32::from(millis) / 1_000.0);
                    controls.granted.speed = Some(speed);
                    controls
                        .vertical
                        .airborne
                        .get_or_insert_with(AirborneController::default);
                }
                app.update();
                {
                    let controls = app.world().resource::<Controls>();
                    attempted |= controls.sample.pending.is_some();
                    refused |= controls.vertical.headroom_refused;
                }
                for requested in accepted_commands(&mut app, &receiver) {
                    flips.push(requested);
                    posture(
                        &mut app,
                        match requested {
                            Posture::Standing => PostureState::Standing,
                            Posture::Ducking => PostureState::Ducking,
                            Posture::Sitting => panic!("unexpected sit"),
                        },
                    );
                }
            }
            assert!(
                attempted && refused,
                "{millis}ms speed={speed}: the logged wall must actually be exercised"
            );
            assert!(flips.is_empty(), "{millis}ms speed={speed}: {flips:?}");
        }
    }
}

#[test]
fn automatic_return_preserves_the_existing_idle_origin_test() {
    let (mut app, receiver) = app(InstalledClient::Titanium, 12.0);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    let now = Instant::now();
    app.world_mut()
        .resource_scope(|world, mut controls: Mut<Controls>| {
            controls.vertical.headroom.refused(
                InstalledClient::Titanium,
                world.resource::<online::OnlineState>().world(),
                Some(PostureState::Standing),
                true,
                now,
            );
            controls.test.now = Some(now + Duration::from_millis(2_001));
        });
    posture(&mut app, PostureState::Ducking);
    app.update();
    assert_eq!(commands(&receiver), vec![Posture::Standing]);
}

#[test]
fn gallery_jumps_launch_after_windup_even_when_the_optional_stand_is_refused() {
    for (floor, expected) in [
        (0.0, eq_client_core::JumpPosture::StandIfDucked),
        (4.0, eq_client_core::JumpPosture::Keep),
    ] {
        let (mut app, receiver) = app(InstalledClient::Titanium, 12.0);
        app.insert_resource(Collision(Some(
            CollisionWorld::new(plane(floor, true).into_iter().chain(plane(12.0, false))).unwrap(),
        )));
        testing::place(
            &mut app.world_mut().resource_mut::<online::OnlineState>(),
            world_position([0.0, floor + 3.75, 0.0], 0.0),
        );
        // An expired automatic cycle must not stand from this origin before
        // the finished windup reaches its independent grounded-launch test.
        let now = Instant::now();
        app.world_mut()
            .resource_scope(|world, mut controls: Mut<Controls>| {
                controls.vertical.headroom.refused(
                    InstalledClient::Titanium,
                    world.resource::<online::OnlineState>().world(),
                    Some(PostureState::Standing),
                    true,
                    now.checked_sub(Duration::from_millis(2_001)).unwrap(),
                );
                controls.test.now = Some(now);
            });
        posture(&mut app, PostureState::Ducking);
        {
            let mut controls = app.world_mut().resource_mut::<Controls>();
            controls.vertical.crouch = Some(crate::motion::Crouch::Until(now));
            controls.vertical.airborne = Some(AirborneController::default());
            controls.vertical.climb_sent = None;
        }
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(KeyCode::Space);
        }
        app.update();
        let sent: Vec<_> = receiver.try_iter().collect();
        assert!(
            sent.iter().any(|command| matches!(command,
            ClientCommand::Posture(Stamped { command: PostureCommand::Jump { posture, .. }, .. }) if *posture == expected)),
            "floor={floor}, {sent:?}"
        );
        assert!(!app.world().resource::<Controls>().vertical.headroom_refused);
    }
}

#[test]
fn a_new_admission_or_lost_geometry_cannot_drive_an_old_automatic_cycle() {
    for lost_geometry in [false, true] {
        let (mut app, receiver) = app(InstalledClient::Titanium, 7.9);
        app.update();
        let _ = commands(&receiver);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        if lost_geometry {
            app.insert_resource(Collision(None));
        } else {
            let mut online = app.world_mut().resource_mut::<online::OnlineState>();
            let player = online.world().player().unwrap().clone();
            testing::admit(&mut online, 12, player);
        }
        app.update();
        assert_eq!(commands(&receiver), Vec::<Posture>::new());
        let automatic = &app
            .world()
            .resource::<Controls>()
            .vertical
            .headroom
            .automatic;
        if lost_geometry {
            assert!(automatic.is_none());
        } else {
            // An unchanged stop proposal may itself refuse and arm a NEW
            // admission's cycle. It must not retain or drive session11's.
            assert!(
                automatic
                    .as_ref()
                    .is_none_or(|automatic| automatic.session == 12)
            );
        }
    }
}

#[test]
fn a_ducked_refusal_with_the_option_off_arms_only_macs_return() {
    // Exercise the refusal-to-posture contract separately from the capsule:
    // a failed ducked strict-room query arms Mac even though already ducked.
    for client in [InstalledClient::Titanium, InstalledClient::EqMac] {
        let (mut app, receiver) = app(client, 8.1);
        posture(&mut app, PostureState::Ducking);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        app.world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .allow_auto_stand = false;
        let now = Instant::now();
        assert!(
            refused(
                client,
                &room(4.25),
                (&HUMAN, 3.75),
                (Vec3::ZERO, Vec3::X),
                (true, false)
            )
            .is_some()
        );
        app.world_mut()
            .resource_scope(|world, mut controls: Mut<Controls>| {
                controls.vertical.headroom.refused(
                    client,
                    world.resource::<online::OnlineState>().world(),
                    Some(PostureState::Ducking),
                    false,
                    now,
                );
                controls.test.now = Some(now + Duration::from_millis(2_001));
            });
        app.update();
        assert_eq!(
            commands(&receiver),
            if client == InstalledClient::EqMac {
                vec![Posture::Standing]
            } else {
                vec![]
            }
        );
    }
}

#[test]
fn a_launch_stand_report_precedes_automatic_duck() {
    let (mut app, receiver) = app(InstalledClient::Titanium, 7.9);
    posture(&mut app, PostureState::Ducking);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    let now = Instant::now();
    app.world_mut()
        .resource_scope(|world, mut controls: Mut<Controls>| {
            controls.vertical.headroom.refused(
                InstalledClient::Titanium,
                world.resource::<online::OnlineState>().world(),
                Some(PostureState::Standing),
                true,
                now,
            );
        });
    app.update();
    assert_eq!(commands(&receiver), Vec::<Posture>::new());
    posture(&mut app, PostureState::Standing);
    app.update();
    assert_eq!(commands(&receiver), vec![Posture::Ducking]);
}
