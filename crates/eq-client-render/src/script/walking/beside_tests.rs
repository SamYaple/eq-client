//! A walk to a spot nobody can stand on, inside a trunk, offline.
use super::tests::{pending_walk, walker_mesh};
use super::*;
use crate::script::{Phase, tests::frame_at};
use std::time::{Duration, Instant};

/// A floor 60 across about the origin, and a trunk ten thick with its middle
/// 15 along x.
fn ground() -> Vec<[[f32; 3]; 3]> {
    let quad = |[a, b, c, d]: [[f32; 3]; 4]| [[a, b, c], [a, c, d]];
    let (low, high) = (-30.0, 30.0);
    let mut ground = quad([
        [low, 0.0, low],
        [low, 0.0, high],
        [high, 0.0, high],
        [high, 0.0, low],
    ])
    .to_vec();
    let corners = [[10.0, -5.0], [10.0, 5.0], [20.0, 5.0], [20.0, -5.0]];
    for side in 0..4 {
        let ([ax, az], [bx, bz]) = (corners[side], corners[(side + 1) % 4]);
        ground.extend(quad([
            [ax, 0.0, az],
            [bx, 0.0, bz],
            [bx, 40.0, bz],
            [ax, 40.0, az],
        ]));
    }
    ground
}

/// Where a walk ends that is to end within `range` of a spot two units into the
/// trunk, or why it doesn't begin; and how near to it.
fn walk(picked: bool, range: f32) -> Result<(Vec3, f32), String> {
    let mut app = pending_walk();
    let spot = eq_client_core::world_position([12.0, 0.0, 1.0], 0.0);
    app.insert_resource(
        Script::new(vec![Step::WalkPlace {
            destination: if picked {
                PlaceDestination::Picked([spot.x, spot.y])
            } else {
                PlaceDestination::SameFloor([spot.x, spot.y])
            },
            range,
            duration: Duration::from_secs(20),
        }])
        .offline_preview(true),
    );
    app.insert_resource(crate::Collision(Some(
        CollisionWorld::new(ground()).unwrap(),
    )));
    let online = app.world().resource::<OnlineState>();
    let zone = online.world().zone().to_owned();
    let mut meshes = app.world_mut().resource_mut::<ZoneNavMesh>();
    meshes.hold_for_test(&zone, ground());
    meshes.complete_for_test(Some(walker_mesh(&ground())));
    let began = Instant::now();
    for tick in 0.. {
        frame_at(&mut app, tick);
        let script = app.world().resource::<Script>();
        if script.following.is_some() {
            let place = script.place.as_ref().unwrap();
            return Ok((place.feet, place.within(range)));
        }
        if script.status().phase() == Phase::Failed {
            let said = script.status().events().iter();
            return Err(said.map(|event| event.message.clone()).collect());
        }
        assert!(began.elapsed() < Duration::from_secs(30));
        std::thread::yield_now();
    }
    unreachable!()
}

#[test]
fn a_walk_to_a_spot_in_a_trunk_ends_at_the_free_place_nearest_to_it() {
    let beside = |place: Vec3| place.x < 10.0 && place.x > 6.0 && place.y.abs() < 0.3;
    // One picked on the map ends as near to that place as any walk to it.
    let (place, near) = walk(true, 4.0).unwrap();
    assert!(
        beside(place) && (near - 4.0).abs() < 0.001,
        "{place} {near}"
    );
    // A script's ends within its range of the spot it named, or is refused.
    let (place, near) = walk(false, 8.0).unwrap();
    let off = Vec3::new(12.0, 0.0, 1.0).distance(place);
    assert!(
        beside(place) && (near + off - 8.0).abs() < 0.2,
        "{place} {near}"
    );
    let refused = walk(false, 2.0).unwrap_err();
    assert!(refused.contains(NO_FLOOR), "{refused}");
    assert!(refused.contains("the nearest place is"), "{refused}");
}
