//! A lift ride, run through the whole step: the still rider's samples go up
//! with the lift and name it, a rider going down keeps to its floor, and
//! nobody beside it is raised.
use super::{Bench, floor, moved, rest::with_body};
use eq_client_core::{
    ClientCommand, MovementMode, MovementRequest, Support, WorldEvent, WorldPosition,
    doors::{Door, DoorUpdate, Solidity},
    movement::{AirborneController, CollisionMesh, CollisionWorld},
    stamp::Stamped,
};
use glam::Vec3;
use std::{collections::BTreeMap, sync::Arc, time::Duration};

/// The lift's door id.
const LIFT: u8 = 4;

/// A bench with a lift at the zone's origin that began to rise this
/// instant, 90 up at 9 a second, and the player standing at `origin`.
fn beside_a_rising_lift(origin: Vec3) -> Bench {
    let mut bench = Bench::new(CollisionWorld::new(floor(0.0)).unwrap(), origin, 384.0);
    bench.lifts = Some(BTreeMap::from([(LIFT, (Vec3::ZERO, 310.0))]));
    bench.news([
        WorldEvent::Doors(DoorUpdate::Spawn(vec![Door {
            id: LIFT,
            model: "LIFT".into(),
            position: WorldPosition::default(),
            incline: 0,
            size: 100,
            open_type: 59,
            state_at_spawn: 0,
            invert_state: 0,
            parameter: 90,
            action: None,
        }])),
        WorldEvent::Doors(DoorUpdate::Move {
            id: LIFT,
            action: 2,
        }),
    ]);
    bench
}

/// Runs one frame `span` long with the lift's floor where the lift is at
/// the end of it. Hands back how far the lift has risen since `start` and
/// the movement requests the frame sent.
fn frame(
    bench: &mut Bench,
    start: std::time::Instant,
    span: Duration,
) -> (f32, Vec<Stamped<MovementRequest>>) {
    let risen = bench
        .online
        .world
        .doors()
        .lifts()
        .rise(LIFT, start, bench.now + span);
    deck_at(bench, risen);
    let sent = bench.frame(span).into_iter().filter_map(moved).collect();
    (risen, sent)
}

/// Puts the lift's floor, 10 units square, at this height, as the renderer
/// places a door's collision where it draws the door.
fn deck_at(bench: &mut Bench, height: f32) {
    let deck = CollisionMesh::new([
        [
            [-5.0, height, -5.0],
            [5.0, height, 5.0],
            [5.0, height, -5.0],
        ],
        [
            [-5.0, height, -5.0],
            [-5.0, height, 5.0],
            [5.0, height, 5.0],
        ],
    ])
    .unwrap();
    bench
        .collision
        .set_door_obstacles_with(vec![(LIFT, Arc::new(deck), Solidity::BOTH)]);
}

#[test]
fn a_still_rider_goes_up_with_the_lift_across_any_frame_gap() {
    // Off the deck's diagonal seam, feet on the floor the lift starts at.
    let mut bench = beside_a_rising_lift(Vec3::new(2.0, 3.0, -1.0));
    let start = bench.now;
    let mut samples = 0;
    for _ in 0..60 {
        let (risen, sent) = frame(&mut bench, start, Duration::from_micros(16_667));
        for request in sent {
            assert_eq!(request.command.support, Some(Support::Door(LIFT)));
            bench.accept(&request);
            samples += 1;
            let feet = bench.origin().y - 3.0;
            assert!(
                (feet - risen).abs() < 0.01,
                "the sample stands on the lift's floor: {feet} on {risen}"
            );
        }
    }
    assert!(samples >= 10, "the rider keeps up with the lift: {samples}");
    let after_a_second = bench.origin().y - 3.0;
    assert!(after_a_second > 8.0, "{after_a_second}");

    // A frame 600 ms long: the lift is 5.4 higher, well past any step the
    // floor sweep would take, and the rider is carried by all of it.
    let (risen, sent) = frame(&mut bench, start, Duration::from_millis(600));
    let [request] = sent.as_slice() else {
        panic!("one sample for the long frame: {sent:?}");
    };
    assert_eq!(request.command.support, Some(Support::Door(LIFT)));
    bench.accept(request);
    let feet = bench.origin().y - 3.0;
    assert!((feet - risen).abs() < 0.01, "{feet} on {risen}");
    assert!(feet - after_a_second > 5.0, "{after_a_second} to {feet}");
    // Standing still on a lift says nothing and never leaves the spot.
    assert!((bench.origin().x - 2.0).abs() < 0.001);
    assert!((bench.origin().z + 1.0).abs() < 0.001);
    assert!(bench.said.is_empty(), "{:?}", bench.said);
}

#[test]
fn a_player_standing_beside_a_rising_lift_is_not_raised() {
    // On the zone's floor, 30 from the lift's 10 unit deck and inside the
    // door's reach of 310.
    let mut bench = beside_a_rising_lift(Vec3::new(30.0, 3.0, -1.0));
    let start = bench.now;
    for _ in 0..60 {
        let (_, sent) = frame(&mut bench, start, Duration::from_micros(16_667));
        assert!(sent.is_empty(), "nothing to send: {sent:?}");
    }
    assert!((bench.origin().y - 3.0).abs() < 0.001);
}

#[test]
fn a_rider_who_can_fall_is_carried_up_and_drops_with_the_lift_going_down() {
    let span = Duration::from_micros(16_667);
    let mut bench = beside_a_rising_lift(Vec3::new(2.0, 3.0, -1.0));
    bench.collision = with_body(CollisionWorld::new(floor(0.0)).unwrap());
    bench.controls.vertical.airborne = Some(AirborneController::default());
    for (action, frames, sinking) in [(2, 90, false), (3, 60, true)] {
        if sinking {
            bench.news([WorldEvent::Doors(DoorUpdate::Move { id: LIFT, action })]);
        }
        let from = bench.origin().y;
        let mut samples = 0;
        for _ in 0..frames {
            let deck = bench
                .online
                .world
                .doors()
                .lift_offset(LIFT, bench.now + span)
                .unwrap();
            deck_at(&mut bench, deck);
            for command in bench.frame(span) {
                assert!(
                    !matches!(command, ClientCommand::Hazard(_)),
                    "a ride hurts nobody: {command:?}"
                );
                let Some(request) = moved(command) else {
                    continue;
                };
                bench.accept(&request);
                samples += 1;
                // Never lowered with the lift, a rider falls after it, and
                // each sample ends on its floor again (0x4368b3, read R1).
                let feet = bench.origin().y - 3.0;
                assert!((feet - deck).abs() < 0.01, "{feet} on {deck}");
                let request = request.command;
                assert_eq!(request.mode, MovementMode::Forward);
                assert_eq!(request.support, Some(Support::Door(LIFT)));
                assert!(!request.asked, "the lift moved them: {request:?}");
            }
        }
        let gone = bench.origin().y - from;
        assert!(samples >= 9, "{samples}");
        assert!(if sinking { gone < -7.0 } else { gone > 12.0 }, "{gone}");
    }
}
