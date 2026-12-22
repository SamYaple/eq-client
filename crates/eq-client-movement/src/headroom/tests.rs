use super::*;
use crate::bench::Bench;
use crate::tests::walker;
use eq_client_assets::ui::InstalledClient;
use eq_client_core::StepCommand;
use eq_client_core::movement::keys::{Act, ActSet};
use eq_client_core::{
    ClientCommand, GameDialect, MovementMode, Posture, PostureState, WorldEvent,
    movement::{AirborneController, CollisionWorld},
    world_position,
};
use eq_client_core::{PostureCommand, stamp::Stamped};
use eq_client_core::{movement::MotionAnswer, stamp::Admitted};
use glam::Vec3;
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

const HUMAN: PlayerBody = PlayerBody {
    feet_offset: 3.75,
    height: 6.677_319_5,
    size: 6.0,
};

const OGRE: PlayerBody = PlayerBody {
    feet_offset: 5.625,
    height: 10.015_979,
    size: 9.0,
};

fn thin_lintel() -> CollisionWorld {
    let mut faces = plane(0.0, true);
    // The 10-unit Door62 opening, with a synthetic .1-unit underside.
    // Both endpoints of a 50/150 ms stride are outside its ray shadow.
    faces.extend([
        [
            [-20.0, 10.0, -0.05],
            [20.0, 10.0, 0.05],
            [-20.0, 10.0, 0.05],
        ],
        [
            [-20.0, 10.0, -0.05],
            [20.0, 10.0, -0.05],
            [20.0, 10.0, 0.05],
        ],
    ]);
    CollisionWorld::new(faces).unwrap()
}

fn thin_lintel_case(direction: f32, span: f32) {
    let from = Vec3::Z * -direction * 60.0 * span * 0.5;
    let to = -from;
    assert!(
        super::refused_probe(
            InstalledClient::Titanium,
            &thin_lintel(),
            (&OGRE, 5.625),
            (from, to),
            (false, false),
            (
                crate::stance::headroom_dimensions(InstalledClient::Titanium, 5.625),
                0.0,
                span
            ),
        )
        .is_some(),
        "standing direction={direction} span={span}"
    );
    assert!(
        super::refused_probe(
            InstalledClient::Titanium,
            &thin_lintel(),
            (&OGRE, 5.625),
            (from, to),
            (true, false),
            (
                crate::stance::headroom_dimensions(InstalledClient::Titanium, 5.625),
                0.0,
                span
            ),
        )
        .is_none(),
        "ducked direction={direction} span={span}"
    );
}

#[test]
fn headroom_thin_lintel_north_50ms() {
    thin_lintel_case(1.0, 0.05);
}

#[test]
fn headroom_thin_lintel_south_50ms() {
    thin_lintel_case(-1.0, 0.05);
}

#[test]
fn headroom_thin_lintel_north_150ms() {
    thin_lintel_case(1.0, 0.15);
}

#[test]
fn headroom_thin_lintel_south_150ms() {
    thin_lintel_case(-1.0, 0.15);
}

#[test]
fn headroom_held_input_retries_lintel_and_crosses_only_after_observed_duck() {
    for direction in [-1.0, 1.0] {
        for span in [0.05, 0.15] {
            for enabled in [false, true] {
                let (mut bench, receiver) = room_bench(InstalledClient::Titanium, 30.0);
                bench.collision = thin_lintel();
                let start = Vec3::new(0.0, 5.625, -direction * 60.0 * span * 0.5);
                {
                    let online = &mut bench.online;
                    let mut player = online.world().player().unwrap().clone();
                    player.race = 10;
                    player.size = 9.0;
                    player.posture = Some(PostureState::Standing);
                    player.position = world_position(
                        start.to_array(),
                        eq_client_core::world_heading(if direction > 0.0 {
                            0.0
                        } else {
                            std::f32::consts::PI
                        }),
                    );
                    online.admit(11, player);
                }
                {
                    let (body, transform) = (&mut bench.body, &mut bench.drawn);
                    *body = OGRE;
                    transform.translation = start;
                    bench.viewing.yaw = if direction > 0.0 {
                        std::f32::consts::PI
                    } else {
                        0.0
                    };
                    let controls = &mut bench.controls;
                    controls.test.sampling.span = Some(span);
                    controls.granted.speed = Some(60.0);
                    controls.vertical.airborne = Some(AirborneController::default());
                    controls.vertical.climb_sent = None;
                }
                bench.auto.duck = enabled;
                let mut crossed = false;
                for frame in 0..16 {
                    bench.update();
                    let at = bench.online.world().player().unwrap().position;
                    let z = eq_client_core::render_position(at)[2];
                    let ducked = bench.online.world().posture(7) == Some(PostureState::Ducking);
                    if z * direction > 0.05 {
                        assert!(
                            ducked && enabled,
                            "standing crossed: {direction} {span} {enabled} frame={frame}"
                        );
                        crossed = true;
                    }
                    let requests = accepted_commands(&mut bench, &receiver);
                    if requests.contains(&Posture::Ducking) {
                        assert!(enabled);
                        posture(&mut bench, PostureState::Ducking);
                    }
                }
                assert_eq!(crossed, enabled, "direction={direction} span={span}");
                if !enabled {
                    assert!(bench.controls.vertical.headroom_refused);
                }
            }
        }
    }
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

/// A standing human on the floor of a room with this ceiling. The sink takes
/// every posture asked for: the renderer's own check of one stays with it.
fn room_bench(client: InstalledClient, ceiling: f32) -> (Bench, mpsc::Receiver<ClientCommand>) {
    let (mut bench, _) = walker();
    let receiver = bench.queue(16);
    bench.collision = room(ceiling);
    bench.client = client;
    bench.body = HUMAN;
    bench.drawn.translation = Vec3::Y * HUMAN.feet_offset;
    bench.online.place(world_position([0.0, 3.75, 0.0], 0.0));
    bench
        .online
        .generation(if client == InstalledClient::EqMac {
            GameDialect::EqMac
        } else {
            GameDialect::Titanium
        });
    posture(&mut bench, PostureState::Standing);
    (bench, receiver)
}

fn posture(bench: &mut Bench, posture: PostureState) {
    bench.online.news([WorldEvent::Posture {
        spawn_id: 7,
        posture,
    }]);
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
fn accepted_commands(bench: &mut Bench, receiver: &mpsc::Receiver<ClientCommand>) -> Vec<Posture> {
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
                bench.online.news([WorldEvent::MotionAnswer(Admitted {
                    session_id: request.stamp.session_id,
                    event: MotionAnswer::Sent {
                        created: request.stamp.created,
                        position: request.command.position,
                        refused: None,
                    },
                })]);
                let controls = &mut bench.controls;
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
fn headroom_vertical_wall_with_open_sky_never_arms_a_pointless_duck() {
    for slant in [0.0, 0.01] {
        let (mut bench, receiver) = room_bench(InstalledClient::Titanium, 100.0);
        let mut faces = plane(0.0, true);
        // A wall, including a slight inward lean. It is not a low opening.
        // The larger ceiling sphere can contact its side at a body-resolved
        // endpoint; ducking cannot create a passable route through it.
        faces.extend([
            [
                [-20.0, 0.0, 0.0],
                [-20.0, 100.0, -100.0 * slant],
                [20.0, 0.0, 0.0],
            ],
            [
                [20.0, 0.0, 0.0],
                [-20.0, 100.0, -100.0 * slant],
                [20.0, 100.0, -100.0 * slant],
            ],
        ]);
        bench.collision = CollisionWorld::new(faces).unwrap();
        bench.online.place(world_position(
            [0.0, HUMAN.feet_offset, -1.0],
            eq_client_core::world_heading(0.0),
        ));
        let begin = Instant::now();
        let mut flips = Vec::new();
        for frame in 0..100 {
            {
                let controls = &mut bench.controls;
                controls.test.now = Some(begin + Duration::from_millis(frame * 100));
                controls.test.sampling.span = Some(0.1);
                controls.granted.speed = Some(14.0);
            }
            bench.update();
            for requested in accepted_commands(&mut bench, &receiver) {
                flips.push(requested);
                posture(
                    &mut bench,
                    match requested {
                        Posture::Standing => PostureState::Standing,
                        Posture::Ducking => PostureState::Ducking,
                        Posture::Sitting => panic!("unexpected sit"),
                    },
                );
            }
        }
        assert!(flips.is_empty(), "wall slant={slant}: {flips:?}");
    }
}

fn slower_duck_return(suppress_rate: bool) -> (Bench, mpsc::Receiver<ClientCommand>, Instant) {
    let (mut bench, receiver) = room_bench(InstalledClient::Titanium, 7.9);
    let begin = Instant::now();
    {
        let controls = &mut bench.controls;
        controls.test.now = Some(begin);
        controls.test.sampling.span = Some(0.1);
        controls.granted.speed = Some(14.0);
        controls.granted.walk_speed = Some(8.0);
        controls.granted.backward_speed = Some(8.0);
        controls.granted.strafe_speed = Some(7.0);
        controls.granted.strafe_walk_speed = Some(4.0);
        controls.vertical.headroom.suppress_standing_rate = suppress_rate;
    }
    bench.update();
    assert_eq!(
        accepted_commands(&mut bench, &receiver),
        Vec::<Posture>::new()
    );
    assert!(
        bench
            .controls
            .vertical
            .headroom
            .automatic
            .as_ref()
            .unwrap()
            .standing_rate
            >= 14.0
    );
    bench.update();
    assert_eq!(
        accepted_commands(&mut bench, &receiver),
        vec![Posture::Ducking]
    );
    posture(&mut bench, PostureState::Ducking);
    let mut faces = plane(0.0, true);
    faces.extend([
        [[-20.0, 7.9, 0.0], [20.0, 7.9, 0.0], [20.0, 7.9, 3.0]],
        [[-20.0, 7.9, 0.0], [20.0, 7.9, 3.0], [-20.0, 7.9, 3.0]],
    ]);
    bench.collision = CollisionWorld::new(faces).unwrap();
    bench.online.place(world_position(
        [0.0, HUMAN.feet_offset, -1.2],
        eq_client_core::world_heading(0.0),
    ));
    {
        let controls = &mut bench.controls;
        controls.test.now = Some(begin + Duration::from_millis(2_001));
        controls.granted.speed = Some(3.0);
        controls.granted.backward_speed = Some(3.0);
    }
    (bench, receiver, begin)
}

#[test]
fn automatic_return_uses_observed_standing_rates_not_the_slower_ducked_grant() {
    for suppress in [true, false] {
        let (mut bench, receiver, begin) = slower_duck_return(suppress);
        bench.update();
        let postures = accepted_commands(&mut bench, &receiver);
        assert_eq!(
            postures,
            if suppress {
                vec![Posture::Standing]
            } else {
                vec![]
            }
        );
        assert!(!bench.controls.vertical.headroom_refused);
        if suppress {
            // Same warmed fixture, only the test-only rate horizon suppressed:
            // returning on the ducked distance immediately refuses the next
            // real standing step when its normal faster rate is restored.
            posture(&mut bench, PostureState::Standing);
            let before = bench.online.world().player().unwrap().position;
            {
                let controls = &mut bench.controls;
                controls.test.now = Some(begin + Duration::from_millis(2_101));
                controls.granted.speed = Some(14.0);
            }
            bench.update();
            assert!(bench.controls.vertical.headroom_refused);
            let _ = accepted_commands(&mut bench, &receiver);
            let after = bench.online.world().player().unwrap().position;
            assert_eq!([before.x, before.y, before.z], [after.x, after.y, after.z]);
        }
    }
}

#[test]
fn automatic_return_rate_horizon_uses_current_direction_and_release_stays_still() {
    for release in [false, true] {
        let (mut bench, receiver, _) = slower_duck_return(false);
        let before = bench.online.world().player().unwrap().position;
        {
            let keys = &mut bench.keys;
            keys.reset_all();
            if !release {
                keys.press(ActSet::of(&[Act::CameraBack]));
            }
        }
        bench.update();
        let sent: Vec<_> = receiver.try_iter().collect();
        assert!(
            sent.iter().any(|command| matches!(
                command,
                ClientCommand::Posture(Stamped {
                    command: PostureCommand::Set {
                        posture: Posture::Standing,
                        ..
                    },
                    ..
                })
            )),
            "release={release}: {sent:?}"
        );
        for command in sent {
            if let ClientCommand::Step(Stamped {
                command: StepCommand::Move(request),
                ..
            }) = command
            {
                if release {
                    assert_eq!(
                        [request.position.x, request.position.y, request.position.z],
                        [before.x, before.y, before.z]
                    );
                } else {
                    assert!(
                        eq_client_core::render_position(request.position)[2] < -1.2,
                        "current backward input must probe/move away from the opening"
                    );
                }
            }
        }
    }
}

#[test]
fn automatic_return_does_not_authorize_a_step_through_a_later_obstruction() {
    let (mut bench, receiver, begin) = slower_duck_return(false);
    bench.collision = room(100.0);
    bench.update();
    assert_eq!(
        accepted_commands(&mut bench, &receiver),
        vec![Posture::Standing]
    );
    posture(&mut bench, PostureState::Standing);
    let before = bench.online.world().player().unwrap().position;
    // A new underside appears after Stand was queued/observed. Its actual
    // movement still uses ordinary collision; the earlier query grants none.
    bench.collision = room(7.9);
    {
        let controls = &mut bench.controls;
        controls.test.now = Some(begin + Duration::from_millis(2_101));
        controls.granted.speed = Some(14.0);
    }
    bench.update();
    assert!(bench.controls.vertical.headroom_refused);
    let _ = accepted_commands(&mut bench, &receiver);
    let after = bench.online.world().player().unwrap().position;
    assert_eq!([before.x, before.y, before.z], [after.x, after.y, after.z]);
}

#[test]
fn headroom_single_marginal_opening_ducks_and_stands_at_most_once() {
    for millis in [50_u16, 100, 150] {
        let (mut bench, receiver) = room_bench(InstalledClient::Titanium, 100.0);
        let mut faces = plane(0.0, true);
        faces.extend([
            [[-20.0, 7.9, 0.0], [20.0, 7.9, 0.0], [20.0, 7.9, 3.0]],
            [[-20.0, 7.9, 0.0], [20.0, 7.9, 3.0], [-20.0, 7.9, 3.0]],
        ]);
        bench.collision = CollisionWorld::new(faces).unwrap();
        bench.online.place(world_position(
            [0.0, HUMAN.feet_offset, -2.0],
            eq_client_core::world_heading(0.0),
        ));
        let begin = Instant::now();
        let mut duck = 0;
        let mut stand = 0;
        for frame in 0..(10_000 / millis) {
            {
                let controls = &mut bench.controls;
                controls.test.now = Some(begin + Duration::from_millis(u64::from(frame * millis)));
                controls.test.sampling.span = Some(f32::from(millis) / 1_000.0);
                controls.granted.speed = Some(6.0);
            }
            bench.update();
            for requested in accepted_commands(&mut bench, &receiver) {
                posture(
                    &mut bench,
                    match requested {
                        Posture::Standing => {
                            stand += 1;
                            PostureState::Standing
                        }
                        Posture::Ducking => {
                            duck += 1;
                            PostureState::Ducking
                        }
                        Posture::Sitting => panic!("unexpected sit"),
                    },
                );
            }
        }
        assert_eq!(duck, 1, "{millis}ms");
        assert_eq!(stand, 1, "{millis}ms");
        let player = bench.online.world().player().unwrap();
        assert!(
            eq_client_core::render_position(player.position)[2] > 6.0,
            "{millis}ms: {:?}",
            player.position
        );
    }
}

#[test]
fn automatic_return_waits_past_two_seconds_and_uses_the_native_return_predicate() {
    for client in [InstalledClient::Titanium, InstalledClient::EqMac] {
        let (mut bench, receiver) = room_bench(client, 7.9);
        let now = Instant::now();
        bench.controls.test.now = Some(now);
        bench.update();
        let _ = accepted_commands(&mut bench, &receiver);
        bench.update();
        assert_eq!(
            accepted_commands(&mut bench, &receiver),
            vec![Posture::Ducking]
        );
        posture(&mut bench, PostureState::Ducking);
        bench.collision = room(8.1);
        for millis in [1_999, 2_000] {
            bench.controls.test.now = Some(now + Duration::from_millis(millis));
            bench.update();
            assert_eq!(
                accepted_commands(&mut bench, &receiver),
                Vec::<Posture>::new()
            );
        }
        bench.controls.test.now = Some(now + Duration::from_millis(2_001));
        bench.update();
        if client == InstalledClient::EqMac {
            assert_eq!(
                accepted_commands(&mut bench, &receiver),
                vec![Posture::Standing]
            );
        } else {
            // Manual standing fits at >8.0, but Titanium return needs >2S+r=8.15.
            assert_eq!(
                accepted_commands(&mut bench, &receiver),
                Vec::<Posture>::new()
            );
            bench.collision = room(8.2);
            bench.update();
            assert_eq!(
                accepted_commands(&mut bench, &receiver),
                vec![Posture::Standing]
            );
        }
        bench.update();
        assert_eq!(commands(&receiver), Vec::<Posture>::new());
        posture(&mut bench, PostureState::Standing);
        bench.update();
        assert!(bench.controls.vertical.headroom.automatic.is_none());
    }
}

#[test]
fn an_impossible_titanium_duck_clears_the_flag_and_sends_nothing() {
    let (mut bench, receiver) = room_bench(InstalledClient::Titanium, 7.9);
    bench.update();
    let _ = commands(&receiver);
    // Geometry changes before the next pass; Duck's own room test fails.
    bench.collision = room(5.25);
    bench.update();
    assert_eq!(commands(&receiver), Vec::<Posture>::new());
    assert!(bench.controls.vertical.headroom.automatic.is_none());
}

#[test]
fn a_jump_without_starting_floor_is_silent_without_a_headroom_refusal() {
    let (mut bench, receiver) = room_bench(InstalledClient::Titanium, 12.0);
    bench.online.place(world_position([0.0, 6.25, 0.0], 0.0));
    {
        let now = Instant::now();
        let controls = &mut bench.controls;
        controls.test.now = Some(now);
        controls.vertical.crouch = Some(crate::Crouch::Until(now));
        controls.vertical.airborne = Some(AirborneController::default());
        controls.vertical.climb_sent = None;
    }
    {
        let keys = &mut bench.keys;
        keys.reset_all();
        keys.press(ActSet::of(&[Act::Jump]));
    }
    bench.update();
    let sent: Vec<_> = receiver.try_iter().collect();
    assert!(
        !sent.iter().any(|command| matches!(
            command,
            ClientCommand::Posture(Stamped {
                command: PostureCommand::Jump { .. },
                ..
            })
        )),
        "{sent:?}"
    );
    assert!(!bench.controls.vertical.headroom_refused);
}

#[test]
fn a_refused_jump_endpoint_keeps_the_eligible_launch_command() {
    let (mut bench, receiver) = room_bench(InstalledClient::Titanium, 7.9);
    bench.controls.vertical.airborne = Some(AirborneController::default());
    bench.controls.vertical.climb_sent = None;
    bench.keys.press(ActSet::of(&[Act::Jump]));
    bench.update();
    let sent: Vec<_> = receiver.try_iter().collect();
    assert!(
        sent.iter().any(|command| matches!(
            command,
            ClientCommand::Posture(Stamped {
                command: PostureCommand::Jump { .. },
                ..
            })
        )),
        "{sent:?}"
    );
    assert!(bench.controls.vertical.headroom_refused);
    assert!(
        sent.iter().any(|command| matches!(command, ClientCommand::Step(Stamped { command: StepCommand::Move(request), .. })
        if request.position.x == 0.0 && request.position.y == 0.0 && request.position.z == 3.75)),
        "{sent:?}"
    );
}

#[test]
fn an_intervening_posture_does_not_leave_a_stale_wait_or_queue_another_action() {
    let (mut bench, receiver) = room_bench(InstalledClient::Titanium, 7.9);
    bench.update();
    let _ = commands(&receiver);
    bench.update();
    assert_eq!(commands(&receiver), vec![Posture::Ducking]);
    bench.keys.reset_all();
    posture(&mut bench, PostureState::Sitting);
    bench.update();
    assert_eq!(commands(&receiver), Vec::<Posture>::new());
    assert!(bench.controls.vertical.headroom.automatic.is_none());
}

#[test]
fn the_bank_sill_is_tested_after_stepping_and_restores_the_airborne_snapshot() {
    // Synthetic boundary from the measured floor4 / underside12 counter.
    // 12.1 is an invented just-over control, not another measured doorway
    // or an official-client traversal. The fast grant isolates gate order.
    for span in [0.01, 1.0 / 60.0, 0.05] {
        for ceiling in [12.0, 12.1] {
            let (mut bench, receiver) = room_bench(InstalledClient::Titanium, ceiling);
            let mut triangles = plane(0.0, true);
            triangles.extend(plane(ceiling, false));
            // A four-unit sill and its leading face. Standing's unchanged
            // raised sweep clears it; the candidate floor is then four up.
            triangles.extend([
                [[-20.0, 4.0, 0.0], [-20.0, 4.0, 20.0], [20.0, 4.0, 20.0]],
                [[-20.0, 4.0, 0.0], [20.0, 4.0, 20.0], [20.0, 4.0, 0.0]],
                [[-20.0, 0.0, 0.0], [-20.0, 4.0, 0.0], [20.0, 4.0, 0.0]],
                [[-20.0, 0.0, 0.0], [20.0, 4.0, 0.0], [20.0, 0.0, 0.0]],
            ]);
            bench.collision = CollisionWorld::new(triangles).unwrap();
            // A synthetic fast grant crosses the whole face within even
            // the .01-second sample, starting outside capsule contact.
            // This isolates post-step gating from initial wall overlap;
            // it does not calibrate a human's ordinary walking speed.
            let speed = 120.0;
            let start = Vec3::new(0.0, 3.75, -speed * span * 0.5);
            bench.online.place(world_position(start.to_array(), 0.0));
            {
                bench.drawn.translation = start;
                let controls = &mut bench.controls;
                controls.test.sampling.span = Some(span);
                controls.granted.speed = Some(speed);
                controls.vertical.airborne = Some(AirborneController::default());
                controls.vertical.climb_sent = None;
            }
            bench.update();
            let moved: Vec<_> = receiver
                .try_iter()
                .filter_map(|command| match command {
                    ClientCommand::Step(Stamped {
                        command: StepCommand::Move(request),
                        ..
                    }) => Some(Vec3::from_array(eq_client_core::render_position(
                        request.position,
                    ))),
                    _ => None,
                })
                .collect();
            assert_eq!(moved.len(), 1, "{span} {ceiling}: {moved:?}");
            let controls = &bench.controls;
            if ceiling == 12.0 {
                assert!(controls.vertical.headroom_refused, "{span}: {moved:?}");
                assert!(moved[0].abs_diff_eq(start, 1e-5), "{moved:?}");
                assert_eq!(controls.vertical.airborne.as_ref().unwrap().velocity(), 0.0);
                assert!(
                    controls
                        .vertical
                        .airborne
                        .as_ref()
                        .unwrap()
                        .peak()
                        .is_none()
                );
            } else {
                assert!(!controls.vertical.headroom_refused);
                assert!(
                    moved[0].z > start.z && (moved[0].y - 7.75).abs() < 0.01,
                    "{span}: {moved:?}"
                );
            }
        }
    }
}

#[test]
fn ducked_room_and_mount_precedence_remain_per_generation() {
    let from = Vec3::ZERO;
    let to = Vec3::X;
    for (client, threshold) in [
        (InstalledClient::Titanium, 5.25),
        (InstalledClient::EqMac, 4.25),
    ] {
        assert!(
            refused(
                client,
                &room(threshold),
                (&HUMAN, 3.75),
                (from, to),
                (true, true)
            )
            .is_some()
        );
        assert!(
            refused(
                client,
                // Titanium's actual floor-probe return includes +.001.
                // Keep the positive control beyond that read bias too.
                &room(threshold + 0.01),
                (&HUMAN, 3.75),
                (from, to),
                (true, true)
            )
            .is_none()
        );
    }
    assert!(
        refused(
            InstalledClient::Titanium,
            &room(11.75),
            (&HUMAN, 3.75),
            (from, to),
            (false, true)
        )
        .is_some()
    );
    assert!(
        refused(
            InstalledClient::Titanium,
            &room(5.0),
            (&HUMAN, 3.75),
            (from, from),
            (false, false)
        )
        .is_some()
    );
}

#[derive(Clone)]
struct Submerged;

impl eq_client_core::movement::Liquids for Submerged {
    fn liquid_at(&self, _: Vec3) -> Option<eq_client_core::movement::Liquid> {
        Some(eq_client_core::movement::Liquid::Water)
    }
    fn passes_through(&self, _: Vec3, _: Vec3, liquid: eq_client_core::movement::Liquid) -> bool {
        liquid == eq_client_core::movement::Liquid::Water
    }
    fn first_outside(
        &self,
        _: Vec3,
        _: Vec3,
        _: eq_client_core::movement::Liquid,
    ) -> Option<std::ops::Range<f64>> {
        None
    }
    fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn eq_client_core::movement::Liquids>> {
        Some(Box::new(self.clone()))
    }
}

#[test]
fn underwater_forward_and_retreat_keep_the_existing_kedge_exemption() {
    // A synthetic control for the retained exemption, not a Kedge asset or
    // full-passage result. The room clears the capsule but fails standing.
    for key in [Act::CameraForward, Act::CameraBack] {
        let (mut bench, receiver) = room_bench(InstalledClient::Titanium, 7.9);
        bench.collision = room(7.9).with_liquids(Submerged);
        let keys = &mut bench.keys;
        keys.reset_all();
        keys.press(ActSet::of(&[key]));
        bench.update();
        let sent: Vec<_> = receiver.try_iter().collect();
        assert!(
            sent.iter().any(|command| matches!(command, ClientCommand::Step(Stamped { command: StepCommand::Move(request), .. })
            if request.mode == MovementMode::Swim && request.position.x.abs() > 0.01)),
            "{key:?}: {sent:?}"
        );
        assert!(!bench.controls.vertical.headroom_refused);
        assert!(bench.controls.vertical.headroom.automatic.is_none());
    }
}

#[test]
fn headroom_pending_duck_is_withdrawn_before_water_input() {
    let (mut bench, receiver) = room_bench(InstalledClient::Titanium, 7.9);
    bench.update();
    assert!(bench.controls.vertical.headroom.automatic.is_some());
    accepted_commands(&mut bench, &receiver);
    bench.collision = room(7.9).with_liquids(Submerged);
    bench.update();
    assert_eq!(
        accepted_commands(&mut bench, &receiver),
        Vec::<Posture>::new()
    );
    let controls = &bench.controls;
    assert!(controls.vertical.headroom.automatic.is_none());
    assert!(!controls.vertical.headroom_retry);
    assert!(!controls.vertical.headroom_refused);
}

#[test]
fn headroom_server_placement_withdraws_unobserved_pending_cycles_even_at_same_xyz() {
    {
        let (mut bench, receiver) = room_bench(InstalledClient::Titanium, 7.9);
        bench.update();
        assert!(bench.controls.vertical.headroom.automatic.is_some());
        accepted_commands(&mut bench, &receiver);
        let position = bench.online.world().player().unwrap().position;
        bench.online.place(position);
        bench.collision = room(30.0);
        bench.update();
        assert_eq!(
            accepted_commands(&mut bench, &receiver),
            Vec::<Posture>::new()
        );
        let controls = &bench.controls;
        assert!(controls.vertical.headroom.automatic.is_none());
        assert!(!controls.vertical.headroom_retry);
    }
}

fn observed_automatic_duck(
    bench: &mut Bench,
    receiver: &mpsc::Receiver<ClientCommand>,
    now: Instant,
) {
    bench.controls.test.now = Some(now);
    bench.update();
    assert!(bench.controls.vertical.headroom.automatic.is_some());
    accepted_commands(bench, receiver);
    bench.update();
    assert_eq!(accepted_commands(bench, receiver), vec![Posture::Ducking]);
    posture(bench, PostureState::Ducking);
}

#[test]
fn headroom_observed_automatic_duck_survives_placement_and_motion_rebase() {
    for settle_before_placement in [false, true] {
        let (mut bench, receiver) = room_bench(InstalledClient::Titanium, 7.9);
        let now = Instant::now();
        observed_automatic_duck(&mut bench, &receiver, now);
        if settle_before_placement {
            bench.update();
            assert_eq!(
                accepted_commands(&mut bench, &receiver),
                Vec::<Posture>::new()
            );
        }
        bench.keys.reset_all();
        bench.online.place(world_position([2.0, 3.75, 0.0], 0.0));
        bench.collision = room(30.0);
        bench.controls.rebase();
        for millis in [500, 1_999, 2_000] {
            bench.controls.test.now = Some(now + Duration::from_millis(millis));
            bench.update();
            assert_eq!(
                accepted_commands(&mut bench, &receiver),
                Vec::<Posture>::new()
            );
        }
        bench.controls.test.now = Some(now + Duration::from_millis(2_001));
        bench.update();
        assert_eq!(
            accepted_commands(&mut bench, &receiver),
            vec![Posture::Standing],
            "settled={settle_before_placement}"
        );
    }
}

#[test]
fn headroom_automatic_duck_in_water_keeps_the_delay_then_returns_idle_or_held() {
    for (held, placed) in [(false, false), (true, false), (false, true), (true, true)] {
        let (mut bench, receiver) = room_bench(InstalledClient::Titanium, 7.9);
        let now = Instant::now();
        observed_automatic_duck(&mut bench, &receiver, now);
        if !held {
            bench.keys.reset_all();
        }
        if placed {
            bench.online.place(world_position([2.0, 3.75, 0.0], 0.0));
            bench.controls.rebase();
        }
        bench.collision = room(30.0).with_liquids(Submerged);
        for millis in [500, 1_999, 2_000] {
            bench.controls.test.now = Some(now + Duration::from_millis(millis));
            bench.update();
            assert_eq!(
                accepted_commands(&mut bench, &receiver),
                Vec::<Posture>::new()
            );
        }
        bench.controls.test.now = Some(now + Duration::from_millis(2_001));
        bench.update();
        assert_eq!(
            accepted_commands(&mut bench, &receiver),
            vec![Posture::Standing],
            "held={held} placed={placed}"
        );
    }
}

#[test]
fn headroom_manual_duck_survives_land_and_water_placement_without_a_return_cycle() {
    for water in [false, true] {
        let (mut bench, receiver) = room_bench(InstalledClient::Titanium, 30.0);
        posture(&mut bench, PostureState::Ducking);
        bench.keys.reset_all();
        bench.update();
        accepted_commands(&mut bench, &receiver);
        bench.online.place(world_position([2.0, 3.75, 0.0], 0.0));
        if water {
            bench.collision = room(30.0).with_liquids(Submerged);
        }
        bench.controls.rebase();
        bench.controls.test.now = Some(Instant::now() + Duration::from_secs(5));
        bench.update();
        assert_eq!(
            accepted_commands(&mut bench, &receiver),
            Vec::<Posture>::new()
        );
        assert!(bench.controls.vertical.headroom.automatic.is_none());
        assert_eq!(bench.online.world().posture(7), Some(PostureState::Ducking));
    }
}

#[test]
fn headroom_ordinary_ledge_above_a_distant_floor_still_falls() {
    let (mut bench, receiver) = room_bench(InstalledClient::Titanium, 30.0);
    let ledge = [
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 0.0], [20.0, 0.0, 0.0]],
        [[-20.0, 0.0, -20.0], [20.0, 0.0, 0.0], [20.0, 0.0, -20.0]],
    ];
    bench.collision = CollisionWorld::new(ledge.into_iter().chain(plane(-1000.0, true))).unwrap();
    bench.online.place(world_position([0.0, 3.75, -1.0], 0.0));
    bench.viewing.yaw = std::f32::consts::PI;
    {
        let controls = &mut bench.controls;
        controls.test.sampling.span = Some(0.05);
        controls.granted.speed = Some(60.0);
        controls.vertical.airborne = Some(AirborneController::default());
    }
    for _ in 0..8 {
        bench.update();
        assert_eq!(
            accepted_commands(&mut bench, &receiver),
            Vec::<Posture>::new()
        );
        assert!(!bench.controls.vertical.headroom_refused);
    }
    let at = bench.online.world().player().unwrap().position;
    assert!(at.z < 3.75, "{at:?}");
    assert!(eq_client_core::render_position(at)[2] > 0.0, "{at:?}");
}

#[test]
fn headroom_zero_displacement_keeps_the_native_candidate_test() {
    // 0x48af13 normalizes a tiny delta, then still flows through the
    // ordinary local-player headroom guards at 0x48b162..0x48b1b7.
    let feet = Vec3::Y * 4.0;
    for (ceiling, refuses) in [(12.0, true), (20.0, false)] {
        let world =
            CollisionWorld::new(plane(4.0, true).into_iter().chain(plane(ceiling, false))).unwrap();
        assert_eq!(
            refused(
                InstalledClient::Titanium,
                &world,
                (&HUMAN, 3.75),
                (feet, feet),
                (false, false)
            )
            .is_some(),
            refuses
        );
    }
}

#[test]
fn headroom_held_input_at_a_tall_wall_never_arms_duck() {
    let (mut bench, receiver) = room_bench(InstalledClient::Titanium, 30.0);
    let wall = [
        [[-20.0, 0.0, 0.0], [-20.0, 30.0, 0.0], [20.0, 30.0, 0.0]],
        [[-20.0, 0.0, 0.0], [20.0, 30.0, 0.0], [20.0, 0.0, 0.0]],
    ];
    bench.collision = CollisionWorld::new(plane(0.0, true).into_iter().chain(wall)).unwrap();
    // An initially grazed wall must not become a ceiling, even without a
    // speculative controller push-out. Hold the real forward input.
    bench.online.place(world_position([0.0, 3.75, -0.2], 0.0));
    {
        bench.viewing.yaw = std::f32::consts::PI;
        let controls = &mut bench.controls;
        controls.test.sampling.span = Some(0.05);
        controls.vertical.airborne = Some(AirborneController::default());
    }
    for _ in 0..6 {
        bench.update();
        assert_eq!(
            accepted_commands(&mut bench, &receiver),
            Vec::<Posture>::new()
        );
        let controls = &bench.controls;
        assert!(!controls.vertical.headroom_refused);
        assert!(controls.vertical.headroom.automatic.is_none());
    }
}

#[test]
fn headroom_ducked_low_opening_can_leave_a_standing_slide_path() {
    // Synthetic geometry control, not an installed asset or a native replay.
    // A hanging wall blocks the standing capsule, but its lower opening
    // admits the ducked shape. A different path is not itself a refusal.
    let faces = plane(0.0, true)
        .into_iter()
        .chain(plane(8.0, false))
        .chain([
            [[-10.0, 6.0, 0.0], [-10.0, 8.0, 0.0], [10.0, 8.0, 0.0]],
            [[-10.0, 6.0, 0.0], [10.0, 8.0, 0.0], [10.0, 6.0, 0.0]],
        ]);
    let world = CollisionWorld::new(faces).unwrap();
    let from = Vec3::new(0.0, 0.0, -1.0);
    let displacement = Vec3::Z * 2.0;
    let standing = world.step(from, displacement, HUMAN.height);
    let height = eq_client_core::movement::ducked_height(3.75, 4.75, 0.65, HUMAN.height);
    let ducked = world
        .clone()
        .with_collision_height(height)
        .step(from, displacement, HUMAN.height);
    assert!(standing.z < 0.0, "{standing:?}");
    assert!(ducked.z > 0.9, "{ducked:?}");
    assert!(
        refused(
            InstalledClient::Titanium,
            &world,
            (&HUMAN, 3.75),
            (from, ducked),
            (false, false)
        )
        .is_some()
    );
    assert!(
        refused(
            InstalledClient::Titanium,
            &world,
            (&HUMAN, 3.75),
            (from, ducked),
            (true, false)
        )
        .is_none()
    );
}
