//! Auto-duck under a low ceiling, run through the whole step: a walk the
//! ceiling refuses stays where it is, and the next frame ducks, once,
//! where the player's options have Titanium do so.
use super::{Bench, PLAYER, moved};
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
        bench.auto_duck = auto_duck;
        bench.auto_stand = auto_stand;
        bench.news([WorldEvent::Posture {
            spawn_id: PLAYER,
            posture: PostureState::Standing,
        }]);
        let stays = bench.world.player().unwrap().position;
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
            bench.world.posture(PLAYER),
            Some(PostureState::Standing),
            "the posture changes when the session says so"
        );
    }
}

#[test]
fn a_seated_player_who_only_turns_sends_turns_and_names_no_point() {
    // The program's turn keys only rotate a seated player (eqgame.exe
    // 0x4a2019, 0x4a2347). Each owner in turn: the ground frames a held
    // key gets, and the sample path a script's keys get.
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
        let spawn_id = bench.world.player().unwrap().spawn_id;
        bench.news([WorldEvent::Posture {
            spawn_id,
            posture: eq_client_core::PostureState::Sitting,
        }]);
        let seat = bench.world.player().unwrap().position;
        bench.hold(&[Act::TurnLeft]);
        let frame = Duration::from_micros(16_667);
        let mut turned = false;
        for _ in 0..90 {
            for step in bench.frame(frame).into_iter().filter_map(super::stepped) {
                let eq_client_core::StepCommand::Turn { heading, .. } = step.command else {
                    panic!(
                        "suppress_ground {suppress_ground} sphere {sphere}: {:?}",
                        step.command
                    );
                };
                turned |= heading.to_bits() != seat.heading.to_bits();
                bench.accept_turn(step.stamp, heading);
            }
        }
        assert!(
            turned,
            "suppress_ground {suppress_ground} sphere {sphere}: the turn is sent"
        );
        let held = bench.world.player().unwrap().position;
        assert_eq!(
            [held.x, held.y, held.z].map(f32::to_bits),
            [seat.x, seat.y, seat.z].map(f32::to_bits),
            "suppress_ground {suppress_ground} sphere {sphere}: the seat is kept"
        );
        assert_ne!(held.heading.to_bits(), seat.heading.to_bits());
        // Let go: the still updates after the turn name no point either.
        bench.release();
        for _ in 0..90 {
            for step in bench.frame(frame).into_iter().filter_map(super::stepped) {
                let eq_client_core::StepCommand::Turn { heading, .. } = step.command else {
                    panic!(
                        "suppress_ground {suppress_ground} sphere {sphere}: {:?}",
                        step.command
                    );
                };
                bench.accept_turn(step.stamp, heading);
            }
        }
    }
}

#[test]
fn a_camp_s_countdown_holds_a_seated_player_s_facing_against_the_turn_keys() {
    // The program turns a player who sits out a camp by no turn key; the
    // held key ends no camp, and letting the camp go frees the turn again.
    for suppress_ground in [false, true] {
        let collision = CollisionWorld::new(super::floor(0.0)).unwrap();
        let mut bench = Bench::new(collision, Vec3::new(0.0, 3.001, 0.0), 384.0);
        bench.controls.test.suppress_ground = suppress_ground;
        bench.controls.vertical.airborne = Some(AirborneController::default());
        let spawn_id = bench.world.player().unwrap().spawn_id;
        bench.news([
            WorldEvent::Posture {
                spawn_id,
                posture: eq_client_core::PostureState::Sitting,
            },
            WorldEvent::Camp(eq_client_core::CampStatus::Preparing),
        ]);
        let seat = bench.world.player().unwrap().position;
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
        assert!(bench.world.camp().is_some(), "the camp goes on");
        let held = bench.world.player().unwrap().position;
        assert_eq!(held.heading.to_bits(), seat.heading.to_bits());
        assert_eq!(
            bench.world.posture(PLAYER),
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
