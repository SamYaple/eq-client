use super::super::tests::{Triangle, floor, wall, world};
use super::super::{Clear, SPOTS, Spot};
use super::*;

/// A stage about the middle of this ground, seen from over any fence.
fn stage(ground: &CollisionWorld) -> Stage {
    let spot = Spot {
        at: [0.0; 3],
        bearing: 0.0,
        pitch: 0.6,
        ..SPOTS[0]
    };
    Stage::new(ground, &spot, Clear::default()).unwrap()
}

/// A track along x at this `z`, a unit a point.
fn track(ground: &CollisionWorld, from: i8, to: i8, z: f32) -> Track {
    let on_floor = |x: i8| {
        let at = Vec3::new(f32::from(x), 0.0, z);
        at.with_y(ground.ground(at, 60.0, 60.0).unwrap())
    };
    let mut track = Track::from(on_floor(from), 0.0, Dice::new(1));
    track.points = (from..=to).map(on_floor).collect();
    track
}

/// The way round from where `trodden` has led the hunter to `on`.
fn round(ground: &CollisionWorld, trodden: &Track, on: Track) -> Option<(usize, Vec<Vec3>)> {
    let stage = stage(ground);
    let bounds = Bounds {
        ground,
        stage: &stage,
        beyond: 0.0,
        hunter: None,
    };
    let at = trodden.end();
    let hunter = trodden.feet(at);
    let (kept, index, way) = trodden.round(&bounds, at, hunter, &[(Vec::new(), on)])?;
    assert_eq!(kept, 0);
    let mut last = hunter;
    for at in &way {
        assert!(at.with_y(0.0).distance(last.with_y(0.0)) < 1.01, "{way:?}");
        last = *at;
    }
    Some((index, way))
}

/// Fences on a floor that climbs this steeply away from the camera.
fn fenced(steep: f32, fences: &[([f32; 2], [f32; 2])]) -> CollisionWorld {
    let mut all = floor(100.0, |_, _| 0.0);
    all.extend(fences.iter().flat_map(|(from, to)| wall(*from, *to, 3.4)));
    let sheared = |corners: &Triangle| corners.map(|[x, y, z]| [x, y + steep * z, z]);
    world(all.iter().map(sheared).collect())
}

#[test]
fn a_way_round_a_fence_is_short_and_leaves_enough_of_the_track() {
    for steep in [0.0, 0.8] {
        let ground = fenced(steep, &[([-60.0, 0.0], [5.0, 0.0])]);
        let hunter = track(&ground, -16, -11, -7.0);
        let on = track(&ground, -9, 15, 4.0);
        let long = on.points.len();
        let (index, way) = round(&ground, &hunter, on).unwrap();
        // It bends at the fence's end and where that is passed, no more.
        let bends = way.windows(3).filter(|at| {
            let turned = |a: Vec3, b: Vec3| toward(a, b).unwrap();
            between(turned(at[0], at[1]), turned(at[1], at[2])).abs() > 0.05
        });
        let bends = bends.count();
        assert!(bends <= 3, "{bends}: {way:?}");
        assert!(index + 12 <= long, "{index} of {long}");
        // One that only runs on for a little is left alone.
        assert!(round(&ground, &hunter, track(&ground, -5, 5, 4.0)).is_none());
    }
}

#[test]
fn a_winding_way_is_found_on_the_steepest_hill() {
    // Three fences with their gaps at either end by turns.
    for steep in [0.0, 0.9] {
        let ground = fenced(
            steep,
            &[
                ([-60.0, -5.0], [9.0, -5.0]),
                ([-9.0, -1.0], [60.0, -1.0]),
                ([-60.0, 3.0], [9.0, 3.0]),
            ],
        );
        let hunter = track(&ground, -12, -6, -9.0);
        assert!(round(&ground, &hunter, track(&ground, -9, 15, 6.0)).is_some());
    }
}

#[test]
fn a_track_behind_a_fence_is_not_met_through_it_nor_from_off_the_stage() {
    // The fence's ends are just off the stage.
    for steep in [0.0, 0.8] {
        let ground = fenced(steep, &[([-24.0, 0.0], [24.0, 0.0])]);
        assert!(!stage(&ground).holds(Vec3::X * 22.0, 0.0));
        let hunter = track(&ground, -10, 0, -4.0);
        for z in [0.3, 4.0] {
            assert!(round(&ground, &hunter, track(&ground, -15, 15, z)).is_none());
        }
    }
}

#[test]
fn a_hunter_on_a_ledge_goes_back_the_way_they_came() {
    // A ledge too high to step off, which only the track leads up to.
    let mut ground = floor(100.0, |_, _| 0.0);
    let ledge = |x: f32, z: f32| [x, 6.0, z];
    let corners = [
        ledge(-2.0, -4.0),
        ledge(-2.0, 4.0),
        ledge(12.0, 4.0),
        ledge(12.0, -4.0),
    ];
    ground.extend([
        [corners[0], corners[1], corners[2]],
        [corners[0], corners[2], corners[3]],
    ]);
    let ground = world(ground);
    let mut hunter = track(&ground, -60, 10, 0.0);
    let gone = hunter.forget(hunter.end());
    assert!(gone > 0.0);
    let on = track(&ground, -15, 15, -8.0);
    let (_, way) = round(&ground, &hunter, on).unwrap();
    assert!(way[..10].iter().all(|at| at.y > 5.0), "{way:?}");
    assert!(way.last().unwrap().y < 0.1);
}
