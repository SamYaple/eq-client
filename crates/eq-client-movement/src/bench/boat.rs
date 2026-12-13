//! A walk off a boat that moved since the last sample, run through the
//! whole step: the leaving sample starts where the boat carried the rider
//! and names the boat, a refusal keeps the ride, an acceptance ends it,
//! and the next sample is an ordinary one from the ground.
use super::{Bench, SESSION, floor};
use crate::boats::Riding;
use eq_client_core::{
    GameDialect, MovementRequest, SpawnKind, SpawnState, Support, WorldEvent, WorldPosition,
    movement::{Carriers, CollisionWorld, carrier_world, keys::Act},
    render_position,
    stamp::Stamped,
};
use glam::Vec3;
use std::time::Duration;

/// The boat's spawn.
const BOAT: u16 = 8;

/// A boat at the zone's origin.
pub(crate) fn boat() -> SpawnState {
    SpawnState {
        body_type: None,
        spawn_id: BOAT,
        race: 72,
        kind: SpawnKind::Npc,
        position: WorldPosition::default(),
        class: None,
        name: String::new(),
        gender: 2,
        velocity: [0.0; 3],
        forward: 0.0,
        walk_speed: 0.0,
        run_speed: 0.0,
        size: 1.0,
        invisible: false,
        appearance: eq_client_core::outfit::Appearance::default(),
        level: 1,
        listing: eq_client_core::listing::Listing::default(),
        pet_owner: None,
        hp_percent: None,
        posture: None,
        name_parts: eq_client_core::names::NameParts::default(),
    }
}

/// How far a request lands from `from`, along the floor and up.
fn step(from: WorldPosition, request: &Stamped<MovementRequest>) -> (Vec3, f32) {
    let delta = Vec3::from_array(render_position(request.command.position))
        - Vec3::from_array(render_position(from));
    (Vec3::new(delta.x, 0.0, delta.z), delta.y)
}

#[test]
fn a_walk_off_a_boat_starts_where_it_carried_the_rider_and_ends_the_ride_when_taken() {
    // Plain ground everywhere, so the walk's landing is off the boat.
    let mut bench = Bench::new(
        CollisionWorld::new(floor(0.0)).unwrap(),
        Vec3::new(0.0, 3.0, 0.0),
        384.0,
    );
    let origin = bench.world.player().unwrap().position;
    let start = bench.now.checked_sub(Duration::from_millis(100)).unwrap();
    // The rider's last sample stood on the boat at its first report; the
    // boat has moved 100 since.
    let mut carriers = Carriers::default();
    let spawned = carriers.observe(
        &WorldEvent::Spawns(vec![boat()]),
        GameDialect::Titanium,
        start,
    );
    let riding = Riding {
        sample: carriers.latest(BOAT).unwrap().sample(),
        pose: WorldPosition::default(),
        position: origin,
    };
    let pose = WorldPosition {
        x: 100.0,
        ..WorldPosition::default()
    };
    let sailed = carriers.observe(
        &WorldEvent::Position {
            spawn_id: BOAT,
            position: pose,
            velocity: [0.0; 3],
            forward: 0.0,
        },
        GameDialect::Titanium,
        bench.now,
    );
    bench.news([WorldEvent::Carriers(spawned), WorldEvent::Carriers(sailed)]);
    bench.controls.carrier.boat = Some(riding);
    bench.controls.sample.last_sent = Some(start);
    bench.controls.sample.last_accepted = start;
    let carried = carrier_world(pose, origin);
    assert!(
        (Vec3::from_array(render_position(carried)) - Vec3::from_array(render_position(origin)))
            .length()
            > 99.0,
        "the boat carried the rider with it"
    );

    bench.hold(&[Act::Forward]);
    let frame = Duration::from_micros(16_667);
    let leaving = bench.frames_to_move(frame, 30);
    assert_eq!(leaving.stamp.session_id, SESSION);
    assert!(
        matches!(leaving.command.support, Some(Support::Spawn(sample)) if sample.spawn_id == BOAT),
        "the leaving sample names the boat: {leaving:?}"
    );
    let (along, up) = step(carried, &leaving);
    let span = bench.controls.sample.sent_span;
    assert!(
        (along.length() - 6.0 * span).abs() < 0.001,
        "one step at the run's 6 a second from where the boat carried the rider: {along} in {span}"
    );
    assert!(up.abs() < 0.001, "{up}");
    assert!(
        bench.controls.carrier.boat_pending.unwrap().1.is_none(),
        "the landing is off the boat"
    );

    // Refused, the rider is still on the boat where the last sample was.
    bench.refuse(&leaving, "synthetic refusal");
    assert_eq!(bench.controls.carrier.boat.unwrap().position, origin);
    bench.controls.sample.last_accepted =
        bench.now.checked_sub(Duration::from_millis(100)).unwrap();
    let retry = bench.frames_to_move(frame, 30);
    assert!(
        matches!(retry.command.support, Some(Support::Spawn(sample)) if sample.spawn_id == BOAT)
    );
    let (again, _) = step(carried, &retry);
    assert!(
        again.normalize().dot(along.normalize()) > 0.999,
        "the same way off: {along} then {again}"
    );

    // Taken, the ride is over and the next sample is the ground's own.
    bench.accept(&retry);
    assert!(bench.controls.carrier.boat.is_none());
    let ordinary = bench.frames_to_move(frame, 30);
    assert!(ordinary.command.support.is_none(), "{ordinary:?}");
    let (onward, up) = step(retry.command.position, &ordinary);
    let span = bench.controls.sample.sent_span;
    assert!(
        (onward.length() - 6.0 * span).abs() < 0.001,
        "{onward} in {span}"
    );
    assert!(onward.normalize().dot(along.normalize()) > 0.999);
    assert!(up.abs() < 0.001, "{up}");
}

#[test]
fn k2_idle_carrier_host_proposes_the_carried_world_point_without_walking_input() {
    use eq_client_core::movement::{CollisionInstance, CollisionMesh};
    use std::sync::Arc;
    let mut collision = CollisionWorld::new(floor(-10.0)).unwrap();
    let deck = Arc::new(CollisionMesh::new(floor(0.0)).unwrap());
    collision.set_spawn_instances(vec![(
        BOAT,
        CollisionInstance::new(deck, Vec3::X * 100.0, glam::Quat::IDENTITY)
            .unwrap()
            .with_spawn_kind(SpawnKind::Npc),
    )]);
    let mut bench = Bench::new(collision, Vec3::new(0.0, 3.0, 0.0), 0.0);
    let origin = bench.world.player().unwrap().position;
    let start = bench.now.checked_sub(Duration::from_millis(100)).unwrap();
    let mut carriers = Carriers::default();
    let initial = carriers.observe(
        &WorldEvent::Spawns(vec![boat()]),
        GameDialect::Titanium,
        start,
    );
    let riding = Riding {
        sample: carriers.latest(BOAT).unwrap().sample(),
        pose: WorldPosition::default(),
        position: origin,
    };
    let pose = WorldPosition {
        x: 100.0,
        ..WorldPosition::default()
    };
    let moved = carriers.observe(
        &WorldEvent::Position {
            spawn_id: BOAT,
            position: pose,
            velocity: [0.0; 3],
            forward: 0.0,
        },
        GameDialect::Titanium,
        bench.now,
    );
    bench.news([WorldEvent::Carriers(initial), WorldEvent::Carriers(moved)]);
    bench.controls.carrier.boat = Some(riding);
    bench.controls.sample.last_sent = Some(start);
    bench.controls.sample.last_accepted = start;
    let proposal = bench.frames_to_move(Duration::from_micros(16_667), 30);
    let carried = carrier_world(pose, origin);
    assert_eq!(proposal.command.position, carried);
    assert_eq!(proposal.command.mode, eq_client_core::MovementMode::Forward);
    assert!(proposal.command.vertical_speed.is_none());
    assert!(
        matches!(proposal.command.support, Some(Support::Spawn(sample)) if sample.spawn_id == BOAT)
    );
    assert!(bench.controls.carrier.boat_pending.unwrap().1.is_some());
}
