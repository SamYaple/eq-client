//! Walks off deep ledges, on level ground and on hillsides.

use super::{
    Bench,
    edge::{followed, mapped},
    rest::with_body,
};
use crate::Vec3;
use eq_client_assets::ui::InstalledClient;
use eq_client_core::movement::CollisionWorld;
use std::sync::Arc;
use std::time::Duration;

type Triangles = Vec<[[f32; 3]; 3]>;

/// How far the ground goes on past the slopes at either end.
const LEVEL: f32 = 20.0;
/// Where the walks go, beyond the slope under a brink at 0.
const GOAL: f32 = 70.0;

/// A strip of ground between these sides, through these places along x, each as
/// high as it says.
fn strip(sides: [f32; 2], places: &[(f32, f32)]) -> Triangles {
    let [left, right] = sides;
    let faces = |pair: &[(f32, f32)]| {
        let ((a, low), (b, high)) = (pair[0], pair[1]);
        [
            [[a, low, left], [a, low, right], [b, high, right]],
            [[a, low, left], [b, high, right], [b, high, left]],
        ]
    };
    places.windows(2).flat_map(faces).collect()
}

/// Ground that comes down to a brink at x 0, and `deep` under it goes on down, by
/// these parts of a unit a unit; with a `ramp` well beside it from one end to the
/// other.
fn hillside(deep: f32, [over, under]: [f32; 2], ramp: bool) -> Triangles {
    let (top, foot) = (40.0 * over, -deep - 60.0 * under);
    let mut ground = strip(
        [-20.0, 20.0],
        &[(-40.0 - LEVEL, top), (-40.0, top), (0.0, 0.0)],
    );
    ground.extend(strip(
        [-20.0, 20.0],
        &[(0.0, -deep), (60.0, foot), (60.0 + LEVEL, foot)],
    ));
    ground.extend([
        [[0.0, -deep, -20.0], [0.0, 0.0, 20.0], [0.0, 0.0, -20.0]],
        [[0.0, -deep, -20.0], [0.0, -deep, 20.0], [0.0, 0.0, 20.0]],
    ]);
    if ramp {
        let (above, below) = (
            [(-40.0 - LEVEL, top), (-40.0, top)],
            [(60.0, foot), (60.0 + LEVEL, foot)],
        );
        ground.extend(strip([20.0, 60.0], &above));
        ground.extend(strip([50.0, 60.0], &[above[1], below[0]]));
        ground.extend(strip([20.0, 60.0], &below));
    }
    ground
}

/// How a walk from over the ledge of this [`hillside`] to under it ends, for one
/// who goes `speed` by frames of `length` milliseconds. A walk without leave that hurts fails.
fn walk(
    deep: f32,
    slopes: [f32; 2],
    ramp: bool,
    (speed, length): (f32, u64),
) -> Result<Vec3, String> {
    let start = Vec3::new(-25.0, 25.0 * slopes[0] + 3.0, 0.0);
    walk_down(&hillside(deep, slopes, ramp), start, (speed, length))
}

/// How a walk from `start` to the foot of this ground ends, as [`walk`] does.
fn walk_down(ground: &Triangles, start: Vec3, (speed, length): (f32, u64)) -> Result<Vec3, String> {
    let world = with_body(CollisionWorld::new(ground.clone()).unwrap());
    let scene = world.clone().with_body_sphere(None);
    let map = (mapped(ground, &world), &scene);
    let foot = ground.as_flattened().iter().map(|corner| corner[1]);
    let goal = Vec3::new(GOAL, foot.fold(0.0, f32::min), 0.0);
    let mut bench = Bench::new(world, start, 0.0);
    bench.controls.granted.speed = Some(speed);
    bench.script.drops = Some((Arc::default(), false));
    let length = Duration::from_millis(length);
    followed(bench, map, goal, length, std::convert::identity, |_, _| ())
}

/// How deep a ledge the bench's player takes unhurt.
fn limit() -> f32 {
    let world = with_body(CollisionWorld::new(hillside(5.0, [0.0; 2], false)).unwrap());
    let bench = Bench::new(world, Vec3::new(-25.0, 3.0, 0.0), 0.0);
    crate::harmless_drop(InstalledClient::Titanium, &bench.online.world)
}

const SPEEDS: [f32; 3] = [6.0, 29.6, 44.0];
/// In milliseconds.
const FRAMES: [u64; 7] = [4, 17, 23, 33, 85, 130, 150];

#[test]
fn no_walk_without_leave_is_hurt_on_a_hillside() {
    // How much less deep than they take the ledge is, and whether all get down
    // it: where the ground goes on down, they land deeper than its foot.
    for (slopes, less, all) in [
        ([0.0, 0.0], 0.1, true),
        ([0.3, 0.3], 27.0, true),
        ([0.3, 0.3], 12.0, true),
        ([0.3, 0.3], 1.5, false),
        ([0.0, 0.3], 0.5, false),
        ([0.0, 0.15], 0.25, false),
        ([0.0, 0.6], 1.5, false),
        ([0.6, 0.0], 5.0, true),
        ([0.6, 0.6], 5.0, false),
        ([0.6, 0.6], 8.0, true),
    ] {
        for speed in SPEEDS {
            for length in FRAMES {
                let end = walk(limit() - less, slopes, false, (speed, length));
                assert!(end.is_ok() || !all, "{slopes:?} {less} {speed}: {end:?}");
            }
        }
    }
}

#[test]
fn brushing_the_brink_above_a_slope_must_not_cost_a_walker_health() {
    // The brink can hold the body up for part of a slice. The landing
    // must be safe on the lower slope and the walker must get there.
    let end = walk(limit() - 1.0, [0.0, 0.3], false, (44.0, 23));
    assert!(end.is_ok(), "{end:?}");
}

#[test]
fn a_ledge_that_turns_out_too_deep_is_left_for_another_way() {
    for (ramp, arrives) in [(false, false), (true, true)] {
        let end = walk(limit() - 0.5, [0.3; 2], ramp, (29.6, 17));
        assert_eq!(end.is_ok(), arrives, "{end:?}");
    }
}

#[test]
fn a_steep_hill_is_run_down_unhurt_at_any_speed() {
    // Who runs over its crest flies on, and lands deeper than any ledge they
    // take: they have to go slower there, not to stop.
    let hill = strip(
        [-20.0, 20.0],
        &[(-60.0, 0.0), (0.0, 0.0), (40.0, -60.0), (90.0, -60.0)],
    );
    for speed in [29.6, 46.3, 64.8] {
        for length in FRAMES {
            let end = walk_down(&hill, Vec3::new(-50.0, 3.0, 0.0), (speed, length));
            assert!(end.is_ok(), "{speed} {length}: {end:?}");
        }
    }
}
