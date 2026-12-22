//! NPC pursuit through the engine-free input, collision and command path.
use super::{Bench, floor, moved};
use eq_client_assets::ui::InstalledClient;
use eq_client_core::{
    GameDialect, SpawnKind, SpawnState, WorldEvent, WorldPosition,
    movement::{CollisionWorld, keys::Act},
};
use glam::Vec3;
use std::time::Duration;

pub(crate) fn target(distance: f32) -> SpawnState {
    SpawnState {
        spawn_id: 9,
        name: "FollowFixture".into(),
        kind: SpawnKind::Npc,
        race: 1,
        gender: 2,
        position: WorldPosition {
            y: distance,
            z: 3.0,
            ..WorldPosition::default()
        },
        velocity: [0.0; 3],
        forward: 0.0,
        walk_speed: 0.0,
        run_speed: 0.0,
        size: 6.0,
        invisible: false,
        appearance: eq_client_core::outfit::Appearance::default(),
        level: 1,
        listing: eq_client_core::listing::Listing::default(),
        name_parts: eq_client_core::names::NameParts::default(),
        pet_owner: None,
        hp_percent: Some(100),
        posture: None,
        body_type: None,
        class: Some(1),
    }
}

fn bench(distance: f32) -> Bench {
    let mut bench = Bench::new(CollisionWorld::new(floor(0.0)).unwrap(), Vec3::Y * 3.0, 0.0);
    bench.news([WorldEvent::Spawns(vec![target(distance)])]);
    bench.online.world.select_target(Some(9));
    bench.follow_asked = Some(crate::FollowAsked);
    bench
}

fn stop_count(bench: &Bench) -> usize {
    bench
        .said
        .iter()
        .filter(|line| {
            matches!(line,
                eq_client_core::chat::Notice::LineOr { id: 12694, arguments, .. }
                    if arguments.len() == 1 && arguments[0] == "FollowFixture"
            )
        })
        .count()
}

#[test]
fn a_turn_press_ends_follow_even_before_the_pending_move_is_answered() {
    for turn in [Act::TurnLeft, Act::TurnRight] {
        for seated in [false, true] {
            let mut player = bench(87.0);
            let span = Duration::from_millis(50);
            let outstanding = player.frames_to_move(span, 30);
            assert!(player.controls.following.is_some());
            if seated {
                let spawn_id = player.online.world.player().unwrap().spawn_id;
                player.news([
                    WorldEvent::Posture {
                        spawn_id,
                        posture: eq_client_core::PostureState::Sitting,
                    },
                    WorldEvent::Camp(eq_client_core::CampStatus::Preparing),
                ]);
            }
            assert_eq!(stop_count(&player), 0);
            player.hold(&[turn]);
            let sent = player.frame(Duration::from_millis(1));
            assert!(!sent.into_iter().any(|command| moved(command).is_some()));
            assert!(
                player.controls.following.is_none(),
                "{turn:?}, seated={seated}"
            );
            assert_eq!(stop_count(&player), 1);
            assert_eq!(player.online.world.camp().is_some(), seated);
            player.release();
            // A late answer to the old step cannot restart the follow or
            // generate a second cancellation message.
            player.accept(&outstanding);
            let _ = player.frame(span);
            assert!(player.controls.following.is_none());
            assert_eq!(stop_count(&player), 1);
        }
    }
}

#[test]
fn turning_without_a_follow_does_not_report_a_stop() {
    let mut player = bench(87.0);
    player.follow_asked = None;
    for act in [Act::TurnLeft, Act::TurnRight] {
        player.hold(&[act]);
        let _ = player.frame(Duration::from_millis(50));
        player.release();
        assert!(player.controls.following.is_none());
        assert_eq!(stop_count(&player), 0);
    }
}

#[test]
fn a_turn_key_pressed_while_typing_keeps_the_follow() {
    let mut player = bench(87.0);
    let _ = player.frames_to_move(Duration::from_millis(50), 30);
    player.typing = true;
    player.hold(&[Act::TurnLeft]);
    let _ = player.frame(Duration::from_millis(1));
    assert!(player.controls.following.is_some());
    assert_eq!(stop_count(&player), 0);
}

#[test]
fn npc_follow_moves_at_both_live_distances_on_each_client() {
    let span = Duration::from_millis(50);
    for (client, dialect) in [
        (InstalledClient::Titanium, GameDialect::Titanium),
        (InstalledClient::EqMac, GameDialect::EqMac),
        (InstalledClient::Rof2, GameDialect::Rof2),
    ] {
        for distance in [44.0, 87.0] {
            let mut bench = bench(distance);
            bench.client = client;
            bench.online.world.carry_as(dialect);
            let first = bench.frames_to_move(span, 30);
            bench.accept(&first);
            assert!(bench.controls.following.is_some());
            for _ in 0..60 {
                for request in bench.frame(span).into_iter().filter_map(moved) {
                    let before = bench.origin();
                    bench.accept(&request);
                    let stride = bench.origin() - before;
                    // No request can exceed the existing 150 ms host-sample
                    // window at 1.4 times this bench's granted run speed.
                    assert!(stride.length() <= 6.0 * 1.4 * 0.15 + 0.01);
                }
            }
            let own = bench.online.world.player().unwrap().position;
            assert!(own.y > 1.0 && own.y < distance, "{client:?}: {own:?}");
            assert!((bench.origin().y - 3.0).abs() < 0.01);
        }
    }
}

#[test]
fn npc_follow_uses_ordinary_receipts_and_yields_to_manual_input() {
    let span = Duration::from_millis(50);
    let mut bench = bench(87.0);
    let first = bench.frames_to_move(span, 30);
    let before = bench.origin();
    bench.refuse(&first, "test");
    assert_eq!(bench.origin(), before);
    // Check manual takeover on an independently accepted movement history;
    // the arbitrary refusal above must not grant a new movement permission.
    let mut bench = self::bench(87.0);
    bench.controls.granted.backward_speed = Some(3.0);
    let forward = bench.frames_to_move(span, 30);
    bench.accept(&forward);
    let before_back = bench.online.world.player().unwrap().position.y;
    bench.hold(&[Act::Back]);
    let settling = bench.frames_to_move(span, 30);
    assert!(bench.controls.following.is_none());
    bench.accept(&settling);
    // Calibrated Back must produce actual backward input and movement,
    // with follow ended, after any pending sample has settled.
    let mut saw_backward = false;
    for _ in 0..30 {
        for request in bench.frame(span).into_iter().filter_map(moved) {
            saw_backward |= request.command.mode == crate::MovementMode::Backward;
            bench.accept(&request);
        }
    }
    assert!(saw_backward);
    assert!(bench.online.world.player().unwrap().position.y < before_back);
}

#[test]
fn npc_follow_does_not_walk_through_a_solid_wall() {
    let mut bench = bench(87.0);
    let mut triangles = floor(0.0).to_vec();
    // Server +Y is renderer +X, the target's direction from this origin.
    for x in [-2.0, 2.0] {
        let faces = [
            [[x, 0.0, -20.0], [x, 0.0, 20.0], [x, 30.0, 20.0]],
            [[x, 0.0, -20.0], [x, 30.0, 20.0], [x, 30.0, -20.0]],
        ];
        for mut face in faces {
            triangles.push(face);
            face.swap(1, 2);
            triangles.push(face);
        }
    }
    bench.collision = CollisionWorld::new(triangles).unwrap();
    let start = bench.origin();
    for _ in 0..120 {
        for request in bench
            .frame(Duration::from_millis(50))
            .into_iter()
            .filter_map(moved)
        {
            bench.accept(&request);
        }
    }
    assert!(bench.controls.following.is_some());
    assert!((bench.origin() - start).length() < 2.01);
}

#[test]
fn npc_follow_stops_emitting_forward_input_when_the_target_leaves() {
    let mut bench = bench(87.0);
    let span = Duration::from_millis(50);
    let first = bench.frames_to_move(span, 30);
    bench.accept(&first);
    let at = bench.origin();
    bench.news([WorldEvent::Despawn(9)]);
    for _ in 0..30 {
        for request in bench.frame(span).into_iter().filter_map(moved) {
            bench.accept(&request);
        }
    }
    assert!(bench.controls.following.is_none());
    assert!((bench.origin() - at).length() < 0.01);
}

#[test]
fn a_follower_who_sits_while_travelling_sends_the_stop_before_any_turn() {
    use eq_client_core::movement::{BodySphere, HeadroomProbe};
    use eq_client_core::{ClientCommand, StepCommand};
    let span = Duration::from_millis(50);
    // Ground that climbs ahead and across, under the body sphere a zone
    // gives: there a body rested again comes to a hair off where its run
    // left it, which a level floor never shows.
    let reach = 1000.0;
    let corner = |x: f32, z: f32| [x, 0.13 * z + 0.07 * x, z];
    let hill = [
        [
            corner(-reach, -reach),
            corner(reach, reach),
            corner(reach, -reach),
        ],
        [
            corner(-reach, -reach),
            corner(-reach, reach),
            corner(reach, reach),
        ],
    ];
    let radius = 2.0;
    let collision = CollisionWorld::new(hill)
        .unwrap()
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
        );
    let mut player = Bench::new(collision, Vec3::Y * 3.0, 0.0);
    player.news([WorldEvent::Spawns(vec![target(87.0)])]);
    player.online.world.select_target(Some(9));
    player.follow_asked = Some(crate::FollowAsked);
    // A body that falls keeps its controller while it runs and stands, and
    // the controller keeps the speed of the last step along the ground.
    player.controls.vertical.airborne =
        Some(eq_client_core::movement::AirborneController::default());
    let first = player.frames_to_move(span, 30);
    player.accept(&first);
    for _ in 0..10 {
        for request in player.frame(span).into_iter().filter_map(moved) {
            player.accept(&request);
        }
    }
    let held = player.online.world.player().unwrap().position;
    assert!(held.y > 1.0);
    assert!(player.controls.vertical.airborne.as_ref().unwrap().drift() != Vec3::ZERO);
    let spawn_id = player.online.world.player().unwrap().spawn_id;
    // The seat is asked for first, as a /sit or a /camp asks, and then
    // the session says the player sits.
    player.controls.take_seat();
    player.news([WorldEvent::Posture {
        spawn_id,
        posture: eq_client_core::PostureState::Sitting,
    }]);
    // The seat holds the follower, and the travel still owes its stop: a
    // camp asked for now waits on exactly this sample.
    let mut steps = Vec::new();
    for _ in 0..12 {
        for command in player.frame(span) {
            if let Some(request) = moved(command.clone()) {
                player.accept(&request);
            }
            if let ClientCommand::Step(step) = command {
                steps.push(step.command);
            }
        }
    }
    let Some(StepCommand::Move(stop)) = steps.first() else {
        panic!("{steps:?}");
    };
    assert_eq!(
        [stop.position.x, stop.position.y, stop.position.z].map(f32::to_bits),
        [held.x, held.y, held.z].map(f32::to_bits)
    );
    assert!(
        steps[1..]
            .iter()
            .all(|step| matches!(step, StepCommand::Turn { .. })),
        "{steps:?}"
    );
    assert!(player.controls.following.is_some());
    assert_eq!(
        player.online.world.posture(spawn_id),
        Some(eq_client_core::PostureState::Sitting)
    );
}
