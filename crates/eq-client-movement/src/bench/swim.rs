//! A script's route through water, swum by the frames themselves: the route
//! says the way and the look, and the body goes as the program's does.

use super::{Bench, ScriptWalk, moved, rest::with_body};
use crate::tests::{Pool, RimPool, WET_SWIMMER};
use crate::{Act, Vec3};
use eq_client_core::movement::{
    AirborneController, CollisionWorld, Liquid, Liquids, Route, RouteStep,
    navmesh::{MeshNavigator, NavMesh, Settings},
};
use std::sync::{Arc, atomic::AtomicBool};
use std::time::Duration;

type Triangles = Vec<[[f32; 3]; 3]>;

const FRAME: Duration = Duration::from_micros(16_667);
/// The top of the water.
const SURFACE: f32 = -1.0;
/// A walk that swims this long with the head under in one go drowns.
const BREATH: f32 = 150.0;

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
    swim_in(ground, pool, start, goal)
}

/// [`swim`] in this water.
fn swim_in(
    ground: &Triangles,
    water: impl Liquids + 'static,
    start: Vec3,
    goal: Vec3,
) -> Vec<Vec3> {
    let world = with_body(CollisionWorld::new(ground.clone()).unwrap())
        .with_liquids(water)
        .with_swim_origin(3.0);
    let (mesh, _) = NavMesh::build_in(
        ground,
        Some(&world),
        &Settings::walker(6.0),
        2,
        &AtomicBool::new(false),
    )
    .unwrap();
    let mut bench = Bench::new(world, start + Vec3::Y * 3.0, 0.0);
    bench.controls.granted.swim = Some(WET_SWIMMER);
    bench.controls.vertical.airborne = Some(AirborneController::default());
    bench.script.walk = ScriptWalk::Routed;
    let mut route = Route::new(start, goal, 1.0, bench.body.height)
        .with_navigator(Box::new(MeshNavigator::new(Arc::new(mesh))))
        .with_exact_height()
        .with_swimming(BREATH);
    let mut path = Vec::new();
    let mut now = Duration::ZERO;
    for _ in 0..12_000 {
        let feet = bench.origin() - Vec3::Y * 3.0;
        path.push(feet);
        let world = bench.collision.clone();
        match route.next(&world, feet, goal, 4096, now) {
            RouteStep::Arrived => return path,
            RouteStep::Searching => bench.release(),
            RouteStep::Toward(next) => {
                let to = next - feet;
                let yaw = to.x.atan2(to.z);
                bench.script.faces = Some(eq_client_core::world_heading(yaw));
                bench.viewing.look = route.stroke(&world, feet, goal).unwrap_or(0.0);
                if route.can_advance_facing(&world, feet, next, yaw) {
                    bench.hold(&[Act::Forward]);
                } else {
                    bench.release();
                }
            }
            other => panic!("{other:?} at {feet}, {:?}", route.planned()),
        }
        for request in bench.frame(FRAME).into_iter().filter_map(moved) {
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
        let goal = Vec3::new(30.0, dock, 0.0);
        let start = Vec3::new(-130.0, dock, 0.0);
        let path = swim_in(&ground, RimPool(100.0), start, goal);
        let end = *path.last().unwrap();
        assert!(end.distance(goal) < 1.5, "{end} for {goal}");
    }
}
