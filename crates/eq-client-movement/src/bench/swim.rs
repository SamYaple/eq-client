//! A script's route through water, swum by the frames themselves: the route
//! says the way and the look, and the body goes as the program's does.

use super::{Bench, ScriptWalk, duck::grant, moved, rest::with_body};
use crate::tests::{Pool, RimPool, WET_SWIMMER};
use crate::{Act, Vec3};
use eq_client_core::movement::{
    AirborneController, CollisionWorld, Liquid, Liquids, Route, RouteStep, SwimCalibration,
    navmesh::{MeshNavigator, NavMesh, Settings},
};
use std::sync::{Arc, atomic::AtomicBool};
use std::time::Duration;

type Triangles = Vec<[[f32; 3]; 3]>;

const FRAME: Duration = Duration::from_micros(16_667);
/// The top of the water.
const SURFACE: f32 = -1.0;
/// How tall the bench's body stands.
const HEIGHT: f32 = 6.0;
/// A walk that swims this long with the head under in one go drowns.
const BREATH: f32 = 150.0;
/// A run over ground and what a stroke gives in water, for a slow character
/// and for one as fast as they are online.
const SLOW: (f32, f32) = (6.0, 1.7);
const FAST: (f32, f32) = (29.6, 3.7);

/// Ground 40 wide through these points, each `(x, y)`, with walls all round.
fn basin(points: &[(f32, f32)]) -> Triangles {
    let end = |(x, y): (f32, f32), side: f32| {
        [
            [[x, y, -side], [x, y, side], [x, 40.0, side]],
            [[x, y, -side], [x, 40.0, side], [x, 40.0, -side]],
        ]
    };
    let mut ground = strip(points);
    ground.extend(end(points[0], -20.0));
    ground.extend(end(points[points.len() - 1], 20.0));
    ground
}

/// Ground 40 wide through these points, each `(x, y)`, between two walls.
fn strip(points: &[(f32, f32)]) -> Triangles {
    points
        .windows(2)
        .flat_map(|pair| {
            let ((a, ay), (b, by)) = (pair[0], pair[1]);
            [
                [[a, ay, -20.0], [a, ay, 20.0], [b, by, 20.0]],
                [[a, ay, -20.0], [b, by, 20.0], [b, by, -20.0]],
                [[a, ay, -20.0], [b, by, -20.0], [b, 40.0, -20.0]],
                [[a, ay, -20.0], [b, 40.0, -20.0], [a, 40.0, -20.0]],
                [[a, ay, 20.0], [b, 40.0, 20.0], [b, by, 20.0]],
                [[a, ay, 20.0], [a, 40.0, 20.0], [b, 40.0, 20.0]],
            ]
        })
        .collect()
}

/// A strip seen from below: a roof.
fn roof(points: &[(f32, f32)]) -> Triangles {
    strip(points)
        .into_iter()
        .map(|[a, b, c]| [a, c, b])
        .collect()
}

/// Walks a route of `ground`'s from `start` to `goal`, both feet, and gives
/// where the feet were after each frame.
fn swim(ground: &Triangles, start: Vec3, goal: Vec3) -> Vec<Vec3> {
    let pool = Pool {
        top: SURFACE,
        liquid: Liquid::Water,
    };
    swim_in(ground, pool, SLOW, (start, goal))
}

/// This ground in this water, and the way from `start` to `goal` for one who
/// runs this fast.
fn way(
    ground: &Triangles,
    water: impl Liquids + 'static,
    run: f32,
    (start, goal): (Vec3, Vec3),
) -> (CollisionWorld, Route) {
    let world = with_body(CollisionWorld::new(ground.clone()).unwrap())
        .with_body_regions(1.9, false)
        .with_liquids(water)
        .with_swim_origin(3.0);
    let (mesh, _) = NavMesh::build_in(
        ground,
        Some(&world),
        &Settings::walker(HEIGHT),
        2,
        &AtomicBool::new(false),
    )
    .unwrap();
    // One sample's run is as near as they can stop to a place.
    let reach = (run * 0.12).max(1.0);
    let route = Route::new(start, goal, reach, HEIGHT)
        .with_navigator(Box::new(MeshNavigator::new(Arc::new(mesh))))
        .with_exact_height()
        .with_swimming(BREATH);
    (world, route)
}

/// [`swim`] in this water, at these rates.
fn swim_in(
    ground: &Triangles,
    water: impl Liquids + 'static,
    (run, stroke): (f32, f32),
    (start, goal): (Vec3, Vec3),
) -> Vec<Vec3> {
    let (world, mut route) = way(ground, water, run, (start, goal));
    let mut bench = Bench::new(world, start + Vec3::Y * 3.0, 0.0);
    bench.controls.granted.speed = Some(run);
    bench.controls.granted.swim = Some(SwimCalibration {
        forward: stroke,
        ..WET_SWIMMER
    });
    bench.controls.vertical.airborne = Some(AirborneController::default());
    bench.script.walk = ScriptWalk::Routed;
    let mut path = Vec::new();
    let mut now = Duration::ZERO;
    for _ in 0..12_000 {
        let feet = bench.origin() - Vec3::Y * 3.0;
        path.push(feet);
        let world = bench.collision.clone();
        let airborne = bench.controls.vertical.airborne.as_ref();
        let falling = airborne.is_some_and(|airborne| airborne.peak().is_some());
        match route.next_with(&world, (feet, falling), goal, 4096, now) {
            RouteStep::Arrived => return path,
            RouteStep::Searching => {
                let begun = path.iter().any(|at| at.distance(start) > 1.0);
                assert!(!begun, "plans again at {feet}");
                bench.release();
            }
            RouteStep::Toward(next) => {
                let to = next - feet;
                let went = path.iter().rev().find(|at| **at != feet);
                let on = went.map_or(Vec3::ZERO, |at| feet - *at).with_y(0.0);
                let over = world.ground(feet, 1.0, 8.0);
                let out = falling && over.is_some_and(|floor| floor > SURFACE);
                assert!(!out || to.dot(on) >= 0.0, "turns round in a hop at {feet}");
                let yaw = to.x.atan2(to.z);
                bench.script.faces = Some(eq_client_core::world_heading(yaw));
                bench.viewing.look = route.stroke(&world, feet, goal).unwrap_or(0.0);
                let heading = bench.online.world().player().unwrap().position.heading;
                let facing = eq_client_core::render_heading(heading);
                if route.can_advance_facing(&world, feet, next, facing) {
                    bench.hold(&[Act::Forward]);
                } else {
                    bench.release();
                }
            }
            other => panic!("{other:?} at {feet}, {:?}", route.planned()),
        }
        let commands = bench.frame(FRAME);
        grant(&mut bench, &commands);
        for request in commands.into_iter().filter_map(moved) {
            bench.accept(&request);
        }
        now += FRAME;
    }
    panic!("still at {:?} of {goal}", path.last());
}

/// A lake 100 across and 20 deep between two sloping banks.
fn lake() -> Triangles {
    basin(&[
        (-90.0, 0.0),
        (-50.0, 0.0),
        (-10.0, -20.0),
        (10.0, -20.0),
        (50.0, 0.0),
        (90.0, 0.0),
    ])
}

#[test]
fn a_routed_walk_swims_a_lake_with_the_head_out_and_walks_up_the_far_bank() {
    let goal = Vec3::new(80.0, 0.0, 0.0);
    let path = swim(&lake(), Vec3::new(-80.0, 0.0, 0.0), goal);
    for feet in &path {
        assert!(feet.y + 6.0 > SURFACE, "the head goes under at {feet}");
    }
    assert!(path.last().unwrap().distance(goal) < 1.5);
}

#[test]
fn a_routed_walk_dives_to_a_place_under_water_and_comes_up_again() {
    let bank = Vec3::new(-80.0, 0.0, 0.0);
    let deep = Vec3::new(3.0, -15.0, 5.0);
    for (from, to) in [(bank, deep), (deep, bank)] {
        let path = swim(&lake(), from, to);
        let end = *path.last().unwrap();
        assert!(end.distance(to) < 2.0, "{end} for {to}");
    }
}

#[test]
fn a_routed_walk_swims_through_a_tunnel_under_water() {
    let ground = [
        basin(&[
            (-150.0, 0.0),
            (-110.0, 0.0),
            (-50.0, -30.0),
            (50.0, -30.0),
            (110.0, 0.0),
            (150.0, 0.0),
        ]),
        roof(&[(-30.0, 20.0), (-29.9, -20.0), (29.9, -20.0), (30.0, 20.0)]),
    ]
    .concat();
    let goal = Vec3::new(140.0, 0.0, 0.0);
    let path = swim(&ground, Vec3::new(-140.0, 0.0, 0.0), goal);
    let deepest = path.iter().map(|feet| feet.y).fold(0.0, f32::min);
    assert!(deepest < -26.0, "{deepest}");
    assert!(path.last().unwrap().distance(goal) < 1.5);
}

#[test]
fn a_routed_walk_steps_off_a_dock_and_hops_out_onto_the_one_across() {
    // Heights over the water. No hop is counted on over 4.
    for dock in [1.0, 2.5, 4.0] {
        let ground = basin(&[
            (-140.0, dock),
            (-100.0, dock),
            (-99.9, -20.0),
            (-0.1, -20.0),
            (0.0, dock),
            (40.0, dock),
        ]);
        // From far back, from the brink and at angles: the water carries a
        // swimmer along the far side, and they climb out where it has.
        for (from, z, to) in [
            (-130.0, 0.0, 0.0),
            (-130.0, -10.0, 17.0),
            (-104.0, -16.0, -16.0),
            (-101.5, 0.0, 0.0),
            (-101.5, 14.0, -3.0),
        ] {
            let start = Vec3::new(from, dock, z);
            let goal = Vec3::new(30.0, dock, to);
            // A fast one turns round for what the water and the hop carried
            // them past, which must not take them back off the far side.
            for (pace, near, turns) in [(SLOW, 1.5, 10.0), (FAST, 4.0, 28.0)] {
                // The slow one's stroke doesn't carry a hop that high.
                if pace == SLOW && dock > 3.0 {
                    continue;
                }
                let path = swim_in(&ground, RimPool(100.0), pace, (start, goal));
                let end = *path.last().unwrap();
                assert!(end.distance(goal) < near, "{end} for {goal}");
                let back: f32 = path.windows(2).map(|at| (at[0].x - at[1].x).max(0.0)).sum();
                assert!(back < turns, "{back} back from {start} to {goal}");
                let out = path.iter().position(|feet| feet.x > 1.0).unwrap();
                assert!(path[out..].iter().all(|feet| feet.x > 0.0), "fell back");
            }
        }
    }
}

#[test]
fn a_swimmer_hops_at_a_high_bank_until_a_hop_carries() {
    let dock = 4.0;
    let ground = basin(&[
        (-140.0, dock),
        (-100.0, dock),
        (-99.9, -20.0),
        (-0.1, -20.0),
        (0.0, dock),
        (40.0, dock),
    ]);
    let goal = Vec3::new(30.0, dock, -3.0);
    // By a hair's difference in the start the first hop carries, or the fifth.
    for hair in 0..16_u8 {
        let start = Vec3::new(-101.5 + f32::from(hair) * 1e-5, dock, 14.0);
        let path = swim_in(&ground, RimPool(100.0), FAST, (start, goal));
        assert!(path.last().unwrap().distance(goal) < 4.0, "{hair}");
    }
}

#[test]
fn a_long_swim_keeps_on_past_the_places_it_is_carried_by() {
    let ground = basin(&[
        (-440.0, 2.5),
        (-400.0, 2.5),
        (-399.9, -40.0),
        (-0.1, -40.0),
        (0.0, 2.5),
        (40.0, 2.5),
    ]);
    let goal = Vec3::new(30.0, 2.5, 0.0);
    for from in [-8.0, 0.0, 4.0, 8.0, 12.0] {
        let start = Vec3::new(-396.0, -3.0, from);
        let path = swim_in(&ground, RimPool(400.0), SLOW, (start, goal));
        let long: f32 = path
            .windows(2)
            .map(|at| (at[1] - at[0]).with_y(0.0).length())
            .sum();
        // Turning back for each place it went by made it 592.
        assert!(long < 450.0, "{long} from {start}");
    }
}

/// A pier's slab: its underside, its top and its four sides.
fn pier(low: Vec3, high: Vec3) -> Triangles {
    let at = |x: bool, y: bool, z: bool| {
        [
            if x { high.x } else { low.x },
            if y { high.y } else { low.y },
            if z { high.z } else { low.z },
        ]
    };
    let side = |[a, b, c, d]: [[f32; 3]; 4]| [[a, b, c], [a, c, d]];
    [
        [
            at(false, false, false),
            at(true, false, false),
            at(true, false, true),
            at(false, false, true),
        ],
        [
            at(false, true, false),
            at(false, true, true),
            at(true, true, true),
            at(true, true, false),
        ],
        [
            at(false, false, false),
            at(false, true, false),
            at(true, true, false),
            at(true, false, false),
        ],
        [
            at(false, false, true),
            at(true, false, true),
            at(true, true, true),
            at(false, true, true),
        ],
        [
            at(false, false, false),
            at(false, false, true),
            at(false, true, true),
            at(false, true, false),
        ],
        [
            at(true, false, false),
            at(true, true, false),
            at(true, true, true),
            at(true, false, true),
        ],
    ]
    .into_iter()
    .flat_map(side)
    .collect()
}

#[test]
fn a_swimmer_carried_under_a_pier_comes_out_beside_it_and_up_the_bank() {
    let ground = [
        basin(&[
            (-240.0, 3.0),
            (-200.0, 3.0),
            (-199.9, -20.0),
            (-0.1, -20.0),
            (0.0, 3.0),
            (40.0, 3.0),
        ]),
        pier(Vec3::new(-38.0, 2.0, -40.0), Vec3::new(0.0, 4.0, 0.0)),
    ]
    .concat();
    for step in 0_u8..40 {
        let across = f32::from(step) * 0.5 - 12.0;
        let start = Vec3::new(-110.0 - f32::from(step % 7) * 1.7, -3.25, across);
        let goal = Vec3::new(30.0, 3.0, 0.0);
        let path = swim_in(&ground, RimPool(200.0), FAST, (start, goal));
        // Nobody plans again on the way: that alone says they came out.
        assert!(path.last().unwrap().distance(goal) < 4.0);
    }
}

#[test]
fn a_swimmer_out_before_the_end_of_the_swim_walks_on_from_there() {
    let ground = basin(&[
        (-140.0, 2.5),
        (-100.0, 2.5),
        (-99.9, -20.0),
        (-0.1, -20.0),
        (0.0, 2.5),
        (40.0, 2.5),
    ]);
    let (start, goal) = (Vec3::new(-60.0, -3.25, 0.0), Vec3::new(30.0, 2.5, 0.0));
    let (world, mut route) = way(&ground, RimPool(100.0), FAST.0, (start, goal));
    let mut step = |feet: Vec3| route.next_with(&world, (feet, false), goal, 4096, Duration::ZERO);
    while step(start) == RouteStep::Searching {}
    let RouteStep::Toward(next) = step(Vec3::new(-6.0, -3.25, 2.0)) else {
        panic!("no way");
    };
    assert!(next.x < 0.0 && next.y < 0.0, "{next} is not in the water");
    // The hop came early: the last place in the water is still ahead of them,
    // and now behind their back.
    let RouteStep::Toward(next) = step(Vec3::new(2.5, 2.5, 3.0)) else {
        panic!("no way on");
    };
    assert!(next.x > 2.5 && next.y > 2.0, "goes back to {next}");
}

#[test]
fn a_swimmer_who_lands_on_something_past_the_bank_does_not_run_on_and_on() {
    let ground = basin(&[
        (-140.0, 2.5),
        (-100.0, 2.5),
        (-99.9, -20.0),
        (-0.1, -20.0),
        (0.0, 2.5),
        (80.0, 2.5),
    ]);
    let (start, goal) = (Vec3::new(-60.0, -3.25, 0.0), Vec3::new(30.0, 2.5, 0.0));
    let (world, mut route) = way(&ground, RimPool(100.0), FAST.0, (start, goal));
    let mut step = |feet: Vec3, falling: bool| {
        route.next_with(&world, (feet, falling), goal, 4096, Duration::ZERO)
    };
    while step(start, false) == RouteStep::Searching {}
    // From place to place, until the bank is next.
    let mut feet = start;
    loop {
        match step(feet, false) {
            RouteStep::Toward(next) if next.x > 0.0 => break,
            RouteStep::Toward(next) => feet = next,
            other => panic!("{other:?} at {feet}"),
        }
    }
    // Out over the bank they go on in with the hop.
    let over = Vec3::new(29.0, 5.0, feet.z);
    assert!(matches!(step(over, true), RouteStep::Toward(next) if next.x > goal.x));
    // On top of a crate there, say, the hop is over.
    let RouteStep::Toward(next) = step(over, false) else {
        panic!("no way on");
    };
    assert!(next.x <= goal.x, "runs on to {next}");
}

/// The longest way in one go with the head under, from a place on or over a
/// lake's sloping bed to its bank. The bed is 500 long and 60 deep, and the
/// place this part of the way up it and this far over it.
fn longest_under(pace: (f32, f32), part: f32, lift: f32) -> f32 {
    let (long, deep) = (500.0, 60.0);
    let ground = basin(&[
        (-640.0, 3.0),
        (-600.0, 3.0),
        (-599.9, -deep),
        (-long, -deep),
        (0.0, 3.0),
        (40.0, 3.0),
    ]);
    let start = Vec3::new(-long * (1.0 - part), part * (deep + 3.0) - deep + lift, 2.0);
    let goal = Vec3::new(30.0, 3.0, 0.0);
    let path = swim_in(&ground, RimPool(600.0), pace, (start, goal));
    let mut most = 0.0_f32;
    let mut under = 0.0;
    for step in path.windows(2) {
        under = if step[1].y + HEIGHT < 0.0 {
            under + step[0].distance(step[1])
        } else {
            0.0
        };
        most = most.max(under);
    }
    most
}

#[test]
fn a_swimmer_who_touches_a_lake_bed_comes_up_for_air_and_does_not_walk_it() {
    // 230 when the bed counted as ashore.
    let under = longest_under(FAST, 0.4, 0.1);
    assert!(under < 60.0, "{under} with the head under");
}

#[test]
fn a_slow_swimmer_comes_up_at_the_near_place_and_not_at_a_far_one_in_line() {
    // 185 when any place in line was passed.
    let under = longest_under(SLOW, 0.0, 0.1);
    assert!(under < 100.0, "{under} with the head under");
}
