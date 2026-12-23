//! Auto-duck under a low ceiling, run through the whole step: a walk the
//! ceiling refuses stays where it is, and the next frame ducks, once,
//! where the player's options have Titanium do so.
use super::{Bench, PLAYER, ScriptWalk, moved};
use crate::PlayerBody;
use eq_client_core::movement::{AirborneController, BodySphere, HeadroomProbe};
use eq_client_core::{
    ClientCommand, Posture, PostureCommand, PostureState, WorldEvent,
    movement::{CollisionWorld, keys::Act},
    stamp::Stamped,
};
use glam::Vec3;
use std::time::Duration;

/// A level surface 40 units on a side at this height, facing up or down.
fn plane(height: f32, up: bool) -> Vec<[[f32; 3]; 3]> {
    let mut faces = vec![
        [
            [-20.0, height, -20.0],
            [-20.0, height, 20.0],
            [20.0, height, 20.0],
        ],
        [
            [-20.0, height, -20.0],
            [20.0, height, 20.0],
            [20.0, height, -20.0],
        ],
    ];
    if !up {
        for face in &mut faces {
            face.swap(1, 2);
        }
    }
    faces
}

/// The postures these commands ask for.
fn postures(commands: &[ClientCommand]) -> Vec<Posture> {
    commands
        .iter()
        .filter_map(|command| match command {
            ClientCommand::Posture(Stamped {
                command: PostureCommand::Set { posture, .. },
                ..
            }) => Some(*posture),
            _ => None,
        })
        .collect()
}

#[test]
fn a_walk_the_ceiling_refuses_ducks_once_on_the_next_frame_where_allowed() {
    let frame = Duration::from_micros(16_667);
    for (auto_duck, auto_stand) in [(false, false), (true, false), (false, true), (true, true)] {
        // A human standing in a room 7.9 high: room to stand, none to walk.
        let room =
            CollisionWorld::new(plane(0.0, true).into_iter().chain(plane(7.9, false))).unwrap();
        let mut bench = Bench::new(room, Vec3::new(0.0, 3.75, 0.0), 0.0);
        bench.body = PlayerBody {
            feet_offset: 3.75,
            height: 6.677_319_5,
            size: 6.0,
        };
        bench.auto.duck = auto_duck;
        bench.auto.stand = auto_stand;
        bench.news([WorldEvent::Posture {
            spawn_id: PLAYER,
            posture: PostureState::Standing,
        }]);
        let stays = bench.online.world.player().unwrap().position;
        bench.hold(&[Act::Forward]);

        let first = bench.frame(frame);
        assert!(bench.controls.vertical.headroom_refused, "{first:?}");
        assert!(postures(&first).is_empty(), "{first:?}");
        assert!(
            first
                .iter()
                .cloned()
                .filter_map(moved)
                .any(|request| request.command.position == stays),
            "the refused walk's sample stays: {first:?}"
        );

        let second = bench.frame(frame);
        let expected = if auto_duck {
            vec![Posture::Ducking]
        } else {
            Vec::new()
        };
        assert_eq!(
            postures(&second),
            expected,
            "duck={auto_duck}, stand={auto_stand}"
        );

        // No second ask before the session shows the posture.
        let third = bench.frame(frame);
        assert!(postures(&third).is_empty(), "{third:?}");
        assert_eq!(
            bench.online.world.posture(PLAYER),
            Some(PostureState::Standing),
            "the posture changes when the session says so"
        );
    }
}

#[test]
fn a_seat_holds_the_facing_against_the_turn_keys_and_its_still_frames_name_no_point() {
    // The program's keys neither move nor turn a seated player (eqgame.exe
    // 0x4a1e42, 0x4a1e50): a held turn key turns nothing, and the still
    // updates meanwhile are turns that name no point. Each owner in turn:
    // the ground frames a held key gets, and the sample path a script's
    // keys get.
    for (suppress_ground, sphere) in [(false, false), (true, false), (false, true), (true, true)] {
        let collision = CollisionWorld::new(super::floor(0.0)).unwrap();
        let collision = if sphere {
            let radius = 2.0;
            collision
                .with_body_sphere(BodySphere::new(radius, 3.0, 2.0))
                .with_body_room(
                    HeadroomProbe {
                        floor_radius: 0.3,
                        ceiling_radius: radius,
                        floor_bias: 0.001,
                        floor_offset: 0.0,
                        retreat: 0.001,
                        permits_missing_floor: false,
                        permits_missing_ceiling: true,
                    },
                    6.0,
                    0.5,
                )
        } else {
            collision
        };
        // A hair over where a still body rests, as a body sphere stands it.
        let mut bench = Bench::new(collision, Vec3::new(0.0, 3.001, 0.0), 384.0);
        bench.controls.test.suppress_ground = suppress_ground;
        // A body that falls keeps its controller while it stands.
        bench.controls.vertical.airborne = Some(AirborneController::default());
        let spawn_id = bench.online.world.player().unwrap().spawn_id;
        bench.news([WorldEvent::Posture {
            spawn_id,
            posture: eq_client_core::PostureState::Sitting,
        }]);
        let seat = bench.online.world.player().unwrap().position;
        bench.hold(&[Act::TurnLeft]);
        let frame = Duration::from_micros(16_667);
        for _ in 0..180 {
            for step in bench.frame(frame).into_iter().filter_map(super::stepped) {
                let eq_client_core::StepCommand::Turn { heading, .. } = step.command else {
                    panic!(
                        "suppress_ground {suppress_ground} sphere {sphere}: {:?}",
                        step.command
                    );
                };
                assert_eq!(
                    heading.to_bits(),
                    seat.heading.to_bits(),
                    "suppress_ground {suppress_ground} sphere {sphere}: the facing is held"
                );
                bench.accept_turn(step.stamp, heading);
            }
        }
        let held = bench.online.world.player().unwrap().position;
        assert_eq!(
            [held.x, held.y, held.z, held.heading].map(f32::to_bits),
            [seat.x, seat.y, seat.z, seat.heading].map(f32::to_bits),
            "suppress_ground {suppress_ground} sphere {sphere}: the seat is kept"
        );
        assert_eq!(
            bench.online.world.posture(PLAYER),
            Some(PostureState::Sitting),
            "suppress_ground {suppress_ground} sphere {sphere}: a turn key stands nobody"
        );
    }
}

#[test]
fn a_turn_key_held_through_a_camp_s_countdown_ends_no_camp() {
    // The seat holds the facing, camping or not, and the held key ends no
    // camp.
    for suppress_ground in [false, true] {
        let collision = CollisionWorld::new(super::floor(0.0)).unwrap();
        let mut bench = Bench::new(collision, Vec3::new(0.0, 3.001, 0.0), 384.0);
        bench.controls.test.suppress_ground = suppress_ground;
        bench.controls.vertical.airborne = Some(AirborneController::default());
        let spawn_id = bench.online.world.player().unwrap().spawn_id;
        bench.news([
            WorldEvent::Posture {
                spawn_id,
                posture: eq_client_core::PostureState::Sitting,
            },
            WorldEvent::Camp(eq_client_core::CampStatus::Preparing),
        ]);
        let seat = bench.online.world.player().unwrap().position;
        bench.hold(&[Act::TurnLeft]);
        let frame = Duration::from_micros(16_667);
        for _ in 0..90 {
            for step in bench.frame(frame).into_iter().filter_map(super::stepped) {
                if let eq_client_core::StepCommand::Turn { heading, .. } = step.command {
                    assert_eq!(
                        heading.to_bits(),
                        seat.heading.to_bits(),
                        "suppress_ground {suppress_ground}: a still update keeps the facing"
                    );
                    bench.accept_turn(step.stamp, heading);
                } else {
                    panic!("suppress_ground {suppress_ground}: {:?}", step.command);
                }
            }
        }
        assert!(bench.online.world.camp().is_some(), "the camp goes on");
        let held = bench.online.world.player().unwrap().position;
        assert_eq!(held.heading.to_bits(), seat.heading.to_bits());
        assert_eq!(
            bench.online.world.posture(PLAYER),
            Some(PostureState::Sitting),
            "a held turn key stands nobody"
        );
    }
}

#[test]
fn a_standing_player_who_only_turns_still_sends_frames() {
    // Only a seated player's turn goes with no point: a standing body is
    // rested each frame, and a lying one turns by its own rule.
    let collision = CollisionWorld::new(super::floor(0.0)).unwrap();
    let mut bench = Bench::new(collision, Vec3::new(0.0, 3.0, 0.0), 384.0);
    bench.hold(&[Act::TurnLeft]);
    let frame = Duration::from_micros(16_667);
    let mut steps = 0;
    for _ in 0..90 {
        for step in bench.frame(frame).into_iter().filter_map(super::stepped) {
            assert!(
                !matches!(step.command, eq_client_core::StepCommand::Turn { .. }),
                "{:?}",
                step.command
            );
            steps += 1;
        }
    }
    assert!(steps > 0, "the turn is sent");
}

/// Tells the player's posture, as the session does.
fn told(posture: PostureState) -> WorldEvent {
    WorldEvent::Posture {
        spawn_id: PLAYER,
        posture,
    }
}

/// Grants the postures these commands ask for at once, and says which.
pub(super) fn grant(bench: &mut Bench, commands: &[ClientCommand]) -> Vec<Posture> {
    let asked = postures(commands);
    bench.news(asked.iter().map(|posture| {
        told(match posture {
            Posture::Ducking => PostureState::Ducking,
            _ => PostureState::Standing,
        })
    }));
    asked
}

/// A human walks ahead for a while: the postures they asked for, each granted
/// at once, and where they got to.
fn walk_ahead(world: &CollisionWorld, walk: ScriptWalk) -> (Vec<Posture>, Vec3) {
    let mut bench = Bench::new(world.clone(), Vec3::new(0.0, 3.75, 0.0), 384.0);
    bench.body = PlayerBody {
        feet_offset: 3.75,
        height: 6.677_319_5,
        size: 6.0,
    };
    bench.script.walk = walk;
    bench.news([told(PostureState::Standing)]);
    // A body that falls keeps its controller while it stands.
    bench.controls.vertical.airborne = Some(AirborneController::default());
    bench.hold(&[Act::Forward]);
    let mut asked = Vec::new();
    for _ in 0..360 {
        let commands = bench.frame(Duration::from_micros(16_667));
        asked.extend(grant(&mut bench, &commands));
        for request in commands.into_iter().filter_map(moved) {
            bench.accept(&request);
        }
    }
    (asked, bench.origin())
}

/// A rock stands behind the player and leans over them: standing they lack the
/// room even to step away from it, ducked they have it.
#[test]
fn a_walk_along_a_route_ducks_out_from_under_a_leaning_rock_and_stands_up_again() {
    let radius = 1.78;
    let mut slab = plane(6.8, false);
    for corner in slab.iter_mut().flatten() {
        corner[2] = (corner[2] - 19.0).max(-39.0);
    }
    let rock = CollisionWorld::new(plane(0.0, true).into_iter().chain(slab))
        .unwrap()
        .with_titanium_walking(3.75)
        .with_body_sphere(BodySphere::new(radius, 3.75, 1.9))
        .with_body_room(
            HeadroomProbe {
                floor_radius: 0.375,
                ceiling_radius: radius,
                floor_bias: 0.001,
                floor_offset: 0.0,
                retreat: 0.001,
                permits_missing_floor: false,
                permits_missing_ceiling: true,
            },
            7.5,
            0.5,
        );
    for walk in [ScriptWalk::Own, ScriptWalk::Routed] {
        let (asked, end) = walk_ahead(&rock, walk);
        // The player's own keys duck by themselves only where that is chosen.
        if walk == ScriptWalk::Routed {
            assert_eq!(asked, [Posture::Ducking, Posture::Standing]);
            assert!(end.z > 10.0, "{end}");
        } else {
            assert!(asked.is_empty(), "{asked:?}");
            assert!(end.z < 0.1, "{end}");
        }
    }
}

/// Put a little under the ground beside a rock that leans over them, a ducked
/// player rises onto it, and the rock turns the rise aside by more than a
/// ducked walk goes in the time. Each sample goes only as far as the session
/// lets it, so all are taken and the player gets out.
#[test]
fn a_rise_a_leaning_rock_turns_aside_goes_no_faster_than_the_walk() {
    const CRAWL: f32 = 4.0;
    const LEAN: f32 = 0.15;
    let radius = 1.78;
    let lean = |x: f32, up: f32| [x, up, LEAN * up - 2.12];
    let ground = plane(0.0, true).into_iter().chain([
        [lean(-20.0, -4.0), lean(20.0, -4.0), lean(20.0, 9.0)],
        [lean(-20.0, -4.0), lean(20.0, 9.0), lean(-20.0, 9.0)],
    ]);
    let rock = CollisionWorld::new(ground)
        .unwrap()
        .with_titanium_walking(3.75)
        .with_body_sphere(BodySphere::new(radius, 3.75, 1.9))
        .with_body_room(
            HeadroomProbe {
                floor_radius: 0.375,
                ceiling_radius: radius,
                floor_bias: 0.001,
                floor_offset: 0.0,
                retreat: 0.001,
                permits_missing_floor: false,
                permits_missing_ceiling: true,
            },
            7.5,
            0.5,
        );
    let mut bench = Bench::new(rock, Vec3::new(0.0, 2.25, 0.0), 384.0);
    bench.body = PlayerBody {
        feet_offset: 3.75,
        height: 6.677_319_5,
        size: 6.0,
    };
    bench.script.walk = ScriptWalk::Routed;
    bench.news([WorldEvent::Posture {
        spawn_id: PLAYER,
        posture: PostureState::Ducking,
    }]);
    bench.controls.granted.speed = Some(CRAWL);
    // A body that falls keeps its controller while it stands.
    bench.controls.vertical.airborne = Some(AirborneController::default());
    bench.hold(&[Act::Forward]);
    let mut last = bench.controls.sample.last_accepted;
    let start = bench.origin();
    for _ in 0..120 {
        for request in bench
            .frame(Duration::from_micros(16_667))
            .into_iter()
            .filter_map(moved)
        {
            let before = bench.origin();
            bench.accept(&request);
            let across = (bench.origin() - before).with_y(0.0).length();
            // A sample answers for a quarter of a second at most.
            let span = (request.stamp.created - last).as_secs_f32().min(0.25);
            assert!(across <= CRAWL * span + 0.01, "{across} in {span}");
            last = request.stamp.created;
        }
    }
    let feet = bench.origin().y - 3.75;
    assert!(feet.abs() < 0.1, "onto the ground from {start}: {feet}");
}

/// A passage ahead lower than the player asks upright, whether by a hair or
/// by more than their own height: a walk along a route goes through it ducked
/// and stands up beyond it, and the player's own keys stop at it.
#[test]
fn a_walk_along_a_route_goes_through_a_low_passage_ducked() {
    let radius = 1.78;
    for ceiling in [7.9, 5.5] {
        // Twelve long, from 14 ahead of the player on.
        let ahead = |[x, _, z]: [f32; 3], y: f32| [x, y, z * 0.3 + 20.0];
        let mut faces: Vec<_> = super::floor(0.0).to_vec();
        faces.extend(
            plane(ceiling, false)
                .into_iter()
                .map(|face| face.map(|at| ahead(at, ceiling))),
        );
        let front = |x: f32, y: f32| [x, y, 14.0];
        faces.extend([
            [
                front(-20.0, ceiling),
                front(20.0, 30.0),
                front(20.0, ceiling),
            ],
            [front(-20.0, ceiling), front(-20.0, 30.0), front(20.0, 30.0)],
        ]);
        let passage = CollisionWorld::new(faces)
            .unwrap()
            .with_titanium_walking(3.75)
            .with_body_sphere(BodySphere::new(radius, 3.75, 1.9))
            .with_body_room(
                HeadroomProbe {
                    floor_radius: 0.375,
                    ceiling_radius: radius,
                    floor_bias: 0.001,
                    floor_offset: 0.0,
                    retreat: 0.001,
                    permits_missing_floor: false,
                    permits_missing_ceiling: true,
                },
                7.5,
                0.5,
            );
        for walk in [ScriptWalk::Own, ScriptWalk::Routed] {
            let (asked, end) = walk_ahead(&passage, walk);
            if walk == ScriptWalk::Routed {
                assert_eq!(asked, [Posture::Ducking, Posture::Standing], "{ceiling}");
                assert!(end.z > 30.0, "{ceiling}: {end}");
            } else {
                assert!(asked.is_empty(), "{ceiling}: {asked:?}");
                assert!(end.z < 15.0, "{ceiling}: {end}");
            }
        }
    }
}
