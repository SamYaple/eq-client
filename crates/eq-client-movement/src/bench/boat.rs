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
    let origin = bench.online.world.player().unwrap().position;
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
            turn: 0.0,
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
    let origin = bench.online.world.player().unwrap().position;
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
            turn: 0.0,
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

#[test]
fn carrier_contact_and_carry_have_no_nearby_actor_query_radius() {
    use eq_client_core::movement::{CollisionMesh, carrier_local};
    use std::sync::Arc;

    let now = std::time::Instant::now();
    let mut carriers = Carriers::default();
    carriers.observe(
        &WorldEvent::Spawns(vec![boat()]),
        GameDialect::Titanium,
        now,
    );
    let point = WorldPosition {
        x: 800.0,
        z: 5.0,
        heading: 500.0,
        ..WorldPosition::default()
    };
    let riding = Riding {
        sample: carriers.latest(BOAT).unwrap().sample(),
        pose: WorldPosition::default(),
        position: point,
    };
    let deck = Arc::new(
        CollisionMesh::new([
            [[790.0, 0.0, -10.0], [810.0, 0.0, 10.0], [810.0, 0.0, -10.0]],
            [[790.0, 0.0, -10.0], [790.0, 0.0, 10.0], [810.0, 0.0, 10.0]],
        ])
        .unwrap(),
    );
    let mut world = CollisionWorld::new(floor(-10.0)).unwrap();
    world.set_spawn_obstacles(vec![(BOAT, deck)]);
    for current in [None, Some(BOAT)] {
        assert_eq!(
            crate::boats::under(&world, &carriers, Vec3::new(800.0, 0.1, 0.0), current, now)
                .unwrap()
                .0
                .spawn_id,
            BOAT
        );
    }
    let pose = WorldPosition {
        x: 100.0,
        y: 30.0,
        heading: 128.0,
        ..WorldPosition::default()
    };
    carriers.observe(
        &WorldEvent::Position {
            spawn_id: BOAT,
            position: pose,
            velocity: [0.0; 3],
            forward: 0.0,
            turn: 0.0,
        },
        GameDialect::Titanium,
        now,
    );
    let moved = riding.carried(&carriers, now).unwrap();
    let local = carrier_local(pose, moved.position);
    assert!((local.x - point.x).abs() < 0.001);
    assert!((local.z - point.z).abs() < 0.001);
    assert!((local.heading - point.heading).abs() < 0.001);
    // Distance alone never grants support: only an actual carrier floor does.
    assert!(
        crate::boats::under(
            &world,
            &carriers,
            Vec3::new(830.0, 0.1, 0.0),
            Some(BOAT),
            now
        )
        .is_none()
    );
    world.set_spawn_obstacles(Vec::new());
    assert!(
        crate::boats::under(
            &world,
            &carriers,
            Vec3::new(800.0, 0.1, 0.0),
            Some(BOAT),
            now
        )
        .is_none()
    );
    carriers.observe(&WorldEvent::Despawn(BOAT), GameDialect::Titanium, now);
    assert!(moved.carried(&carriers, now).is_none());
}

#[test]
fn a_still_rider_is_carried_each_step_between_received_reports() {
    use eq_client_core::movement::carrier_local;
    let now = std::time::Instant::now();
    let mut ship = boat();
    ship.velocity = [1.0, 2.0, 0.0];
    let mut carriers = Carriers::default();
    carriers.observe(&WorldEvent::Spawns(vec![ship]), GameDialect::Titanium, now);
    let report = carriers.latest(BOAT).unwrap();
    let local = WorldPosition {
        x: 20.0,
        y: 10.0,
        z: 5.0,
        heading: 500.0,
    };
    let mut rider = Riding {
        sample: report.sample(),
        pose: report.pose(now),
        position: local,
    };
    for ms in [16, 33, 100, 200] {
        let at = now + Duration::from_millis(ms);
        let next = rider.carried(&carriers, at).unwrap();
        assert_eq!(next.sample, report.sample(), "no fresh report was required");
        let point = carrier_local(report.pose(at), next.position);
        assert!((point.x - local.x).abs() < 0.001);
        assert!((point.y - local.y).abs() < 0.001);
        assert_eq!(point.z, local.z);
        assert_eq!(point.heading, local.heading);
        assert_ne!(next.position, rider.position);
        rider = next;
    }
}

/// One flat received carrier, with no water, hull obstacle or installed geometry.
/// Native focus is initially absent: this naturally selects the ordinary host,
/// rather than forcing off either movement producer with a test switch.
fn deck_gap(gap: f32) -> Bench {
    use eq_client_core::movement::{CollisionInstance, CollisionMesh};
    use std::sync::Arc;
    let mut collision = CollisionWorld::new(floor(-10.0)).unwrap();
    // Local deck +4 and carrier origin -4 make world floor 0. The carrier
    // pose is deliberately not itself the deck height.
    let deck = Arc::new(CollisionMesh::new(floor(4.0)).unwrap());
    collision.set_spawn_instances(vec![(
        BOAT,
        CollisionInstance::new(deck, Vec3::Y * -4.0, glam::Quat::IDENTITY)
            .unwrap()
            .with_spawn_kind(SpawnKind::Npc),
    )]);
    let mut bench = Bench::new(collision, Vec3::new(0.0, 3.0 + gap, 0.0), 0.0);
    let mut carriers = Carriers::default();
    let mut ship = boat();
    ship.position.z = -4.0;
    let spawned = WorldEvent::Spawns(vec![ship]);
    let observed = carriers.observe(&spawned, GameDialect::Titanium, bench.now);
    bench.news([spawned, WorldEvent::Carriers(observed)]);
    let mut grant = bench.controls.speeds();
    grant.falls = true;
    bench.controls.grant(grant, GameDialect::Titanium.root());
    bench.focused = false;
    bench
}

#[test]
fn a_near_deck_first_link_settles_after_acceptance_without_walking() {
    let mut bench = deck_gap(0.25);
    let initial = bench.origin();
    let first = bench.frames_to_move(Duration::from_micros(16_667), 30);
    assert!(
        matches!(first.command.support, Some(Support::Spawn(sample)) if sample.spawn_id == BOAT)
    );
    assert!(
        bench.controls.carrier.boat.is_none(),
        "a submitted link is not accepted"
    );
    assert_eq!(bench.origin(), initial);
    bench.accept(&first);
    assert!(bench.controls.carrier.boat.is_some());
    // Returning focus must not make an accepted near-floor link a hover latch.
    bench.focused = true;
    let mut previous = bench.origin().y;
    for _ in 0..12 {
        let next = bench.frames_to_move(Duration::from_micros(16_667), 30);
        assert!(
            matches!(next.command.support, Some(Support::Spawn(sample)) if sample.spawn_id == BOAT)
        );
        let proposed = Vec3::from_array(render_position(next.command.position));
        assert!((proposed.x - initial.x).abs() < 0.001 && (proposed.z - initial.z).abs() < 0.001);
        assert!(proposed.y <= previous + 0.001 && proposed.y >= bench.body.feet_offset - 0.001);
        bench.accept(&next);
        previous = bench.origin().y;
    }
    let feet = bench.origin().y - bench.body.feet_offset;
    assert!(
        feet.abs() < 0.001,
        "accepted rider still {feet} above the synthetic deck"
    );
}

#[test]
fn deep_carrier_contact_does_not_teleport_the_body_to_the_floor() {
    let mut bench = deck_gap(5.0);
    let initial = bench.origin();
    let first = bench.frames_to_move(Duration::from_micros(16_667), 30);
    let proposed = Vec3::from_array(render_position(first.command.position));
    assert!(
        matches!(first.command.support, Some(Support::Spawn(sample)) if sample.spawn_id == BOAT)
    );
    assert!(
        proposed.y < initial.y,
        "ordinary gravity must begin without walking"
    );
    assert!(
        proposed.y > bench.body.feet_offset + 1.0,
        "a deep identity sweep is not a teleport"
    );
    assert_eq!(
        bench.origin(),
        initial,
        "an attempted fall is not accepted movement"
    );
    bench.accept(&first);
    assert_eq!(bench.origin(), proposed);
}

#[test]
fn a_refused_first_carrier_floor_proposal_keeps_height_and_link_uncommitted() {
    let mut bench = deck_gap(0.25);
    let initial = bench.origin();
    let first = bench.frames_to_move(Duration::from_micros(16_667), 30);
    assert!(
        matches!(first.command.support, Some(Support::Spawn(sample)) if sample.spawn_id == BOAT)
    );
    bench.refuse(&first, "synthetic carrier admission refusal");
    assert_eq!(bench.origin(), initial);
    assert!(bench.controls.carrier.boat.is_none());
    assert!(bench.controls.carrier.boat_pending.is_none());
}

/// The program's body aboard a ship under way: the boat link chooses no other
/// mover, so the rider stands and walks on the moving deck as on the ground.
#[test]
fn a_rider_with_the_programs_body_stands_and_walks_on_a_deck_under_way() {
    use eq_client_core::movement::{
        BodySphere, CollisionInstance, CollisionMesh, HeadroomProbe, carrier_local,
    };
    use std::sync::Arc;
    // The deck 0.25 under the feet, and a mast's face across the walk.
    let hull: Vec<[[f32; 3]; 3]> = floor(0.0)
        .into_iter()
        .chain([
            [[-20.0, 0.0, 4.0], [-20.0, 30.0, 4.0], [20.0, 30.0, 4.0]],
            [[-20.0, 0.0, 4.0], [20.0, 30.0, 4.0], [20.0, 0.0, 4.0]],
            [[-20.0, 0.0, -4.0], [-20.0, 30.0, -4.0], [20.0, 30.0, -4.0]],
            [[-20.0, 0.0, -4.0], [20.0, 30.0, -4.0], [20.0, 0.0, -4.0]],
        ])
        .collect();
    let hull = Arc::new(CollisionMesh::new(hull).unwrap());
    let sea = CollisionWorld::new(floor(-30.0))
        .unwrap()
        .with_titanium_walking(3.0)
        .with_body_sphere(BodySphere::new(1.4, 3.0, 1.9))
        .with_body_room(
            HeadroomProbe {
                floor_radius: 0.3,
                ceiling_radius: 1.4,
                floor_bias: 0.001,
                floor_offset: 0.0,
                retreat: 0.001,
                permits_missing_floor: false,
                permits_missing_ceiling: true,
            },
            6.0,
            0.5,
        );
    let mut bench = Bench::new(sea, Vec3::new(0.0, 3.25, 0.0), 0.0);
    bench.controls.vertical.airborne =
        Some(eq_client_core::movement::AirborneController::default());
    let mut ship = boat();
    ship.velocity = [4.0, 0.0, 0.0];
    let mut carriers = Carriers::default();
    let spawned = WorldEvent::Spawns(vec![ship]);
    let observed = carriers.observe(&spawned, GameDialect::Titanium, bench.now);
    bench.news([spawned, WorldEvent::Carriers(observed)]);
    let frame = Duration::from_micros(16_667);
    let run = |bench: &mut Bench, frames: usize| {
        for _ in 0..frames {
            let pose = carriers.latest(BOAT).unwrap().pose(bench.now + frame);
            let at = Vec3::from_array(render_position(pose));
            bench.collision.set_spawn_instances(vec![(
                BOAT,
                CollisionInstance::new(Arc::clone(&hull), at, glam::Quat::IDENTITY)
                    .unwrap()
                    .with_spawn_kind(SpawnKind::Npc),
            )]);
            let sent: Vec<_> = bench
                .frame(frame)
                .into_iter()
                .filter_map(super::moved)
                .collect();
            for request in sent {
                assert!(
                    matches!(request.command.support, Some(Support::Spawn(sample)) if sample.spawn_id == BOAT),
                    "{request:?}"
                );
                bench.accept(&request);
            }
        }
        let pose = carriers.latest(BOAT).unwrap().pose(bench.now);
        carrier_local(pose, bench.online.world.player().unwrap().position)
    };
    let stood = run(&mut bench, 60);
    assert!(bench.controls.carrier.boat.is_some());
    assert!((stood.z - 3.0).abs() < 0.01, "on the deck: {stood:?}");
    let still = run(&mut bench, 120);
    assert!((still.z - 3.0).abs() < 0.01, "stays on it: {still:?}");
    // One report interval of the ship's travel is all a sample may lag by.
    assert!((still.x - stood.x).abs() < 0.5, "{stood:?} -> {still:?}");
    bench.hold(&[Act::Forward]);
    let walked = run(&mut bench, 90);
    bench.release();
    let gone = Vec3::new(walked.x - still.x, walked.y - still.y, 0.0).length();
    assert!(gone > 7.0, "walks through the ship's own faces: {gone}");
    assert!((walked.z - 3.0).abs() < 0.01, "{walked:?}");
}
