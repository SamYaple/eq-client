//! Edges higher than a step, which the program's own stride takes a body up
//! onto and a script's route leads them to.

use super::{Bench, ScriptWalk, moved, rest::with_body, stepped};
use crate::{Act, ActSet, InstalledClient, RouteStride, Vec3};
use eq_client_assets::regions::ZoneRegions;
use eq_client_core::StepCommand;
use eq_client_core::movement::{
    AirborneController, CollisionWorld, DEEPEST_DROP, Leap, Ledges, Route, RouteStep,
    navmesh::{MeshNavigator, NavMesh, Settings},
};
use std::sync::{Arc, atomic::AtomicBool};
use std::time::Duration;

pub(super) const FRAME: Duration = Duration::from_micros(16_667);

/// A floor 40 wide at `y`, from `a` to `b` along `x`.
fn floor(y: f32, a: f32, b: f32) -> [[[f32; 3]; 3]; 2] {
    [
        [[a, y, -20.0], [a, y, 20.0], [b, y, 20.0]],
        [[a, y, -20.0], [b, y, 20.0], [b, y, -20.0]],
    ]
}

/// Two floors 40 wide that meet at `x` 0 in a face `height` tall.
fn ledge(height: f32) -> Vec<[[f32; 3]; 3]> {
    let mut ground = floor(0.0, -40.0, 0.0).to_vec();
    ground.extend(floor(height, 0.0, 40.0));
    ground.extend([
        [[0.0, 0.0, -20.0], [0.0, height, 20.0], [0.0, height, -20.0]],
        [[0.0, 0.0, -20.0], [0.0, 0.0, 20.0], [0.0, height, 20.0]],
    ]);
    ground
}

/// The map of `ground`.
fn map(ground: &[[[f32; 3]; 3]]) -> NavMesh {
    mapped(
        ground,
        &with_body(CollisionWorld::new(ground.to_vec()).unwrap()),
    )
}

/// The map of `ground`, of which `world` is made.
pub(super) fn mapped(ground: &[[[f32; 3]; 3]], world: &CollisionWorld) -> NavMesh {
    let settings = Settings {
        steps_over: 1.9,
        ..Settings::walker(6.0)
    };
    NavMesh::build_in(ground, Some(world), &settings, 2, &AtomicBool::new(false))
        .unwrap()
        .0
}

/// Whether the map of `ground` itself joins the floors at `a` and `b`.
fn joined(ground: &[[[f32; 3]; 3]], a: Vec3, b: Vec3) -> bool {
    let map = map(ground);
    let on = |at| map.locate(at).unwrap().0;
    map.connected(on(a), on(b))
}

/// Where a route's walk over `ground` from `start` to `goal` ends, by the frames
/// themselves.
fn walk(ground: &[[[f32; 3]; 3]], start: Vec3, goal: Vec3) -> Result<Vec3, String> {
    let world = with_body(CollisionWorld::new(ground.to_vec()).unwrap());
    routed(world, map(ground), start, goal)
}

/// Where a route's walk over `mesh` in `world` ends, by the frames themselves.
pub(super) fn routed(
    world: CollisionWorld,
    mesh: NavMesh,
    start: Vec3,
    goal: Vec3,
) -> Result<Vec3, String> {
    let bench = Bench::new(world, start + Vec3::Y * 3.0, 0.0);
    let scene = bench.collision.clone();
    followed(
        bench,
        (mesh, &scene),
        goal,
        FRAME,
        std::convert::identity,
        |_, _| (),
    )
}

/// The same for the player of `bench`, by frames of `length`: the route is
/// planned and led in `scene`, and jumps by what `leap` makes of the player's.
/// It steps down no ledge, unless the bench's script says what it may do there.
/// Before each step `each` sees it, with where the feet are; the script has
/// looked by then, as before the client takes the session's news.
pub(super) fn followed(
    mut bench: Bench,
    (mesh, scene): (NavMesh, &CollisionWorld),
    goal: Vec3,
    length: Duration,
    leap: impl FnOnce(Leap) -> Leap,
    mut each: impl FnMut(&mut Bench, Vec3),
) -> Result<Vec3, String> {
    let client = InstalledClient::Titanium;
    let start = bench.origin() - Vec3::Y * 3.0;
    bench.controls.vertical.airborne = Some(AirborneController::default());
    bench.script.walk = ScriptWalk::Routed;
    // A script's own walk, which takes no drop that does harm but with leave.
    let policy = bench.script.drops.clone();
    let harm = policy.as_ref().is_some_and(|(_, allowed)| *allowed);
    bench.script.drops = Some((Arc::default(), harm));
    let (seen, body) = (&bench.online.world, &bench.body);
    let down = match policy {
        None => Ledges::default().down,
        Some(_) if harm => DEEPEST_DROP,
        Some(_) => crate::harmless_drop(client, seen),
    };
    let ledges = Ledges {
        leap: bench
            .controls
            .leap(client, seen, body, bench.collision.body_sphere())
            .map(leap),
        ..crate::ledges(client, seen, body, down)
    };
    let mut route = Route::new(start, goal, 2.0, bench.body.height)
        .with_navigator(Box::new(MeshNavigator::new(Arc::new(mesh))))
        .with_exact_height()
        .with_ledges(ledges);
    let mut now = Duration::ZERO;
    for _ in 0..4_000 {
        let feet = bench.origin() - Vec3::Y * 3.0;
        let world = crate::body_model::route_world(client, scene);
        route.walks_as(bench.collision.body_sphere(), Vec::new());
        let airborne = bench.controls.vertical.airborne.as_ref();
        let falling = airborne.is_some_and(|flight| flight.peak().is_some());
        match route.next_with(&world, (feet, falling), goal, 4096, now) {
            RouteStep::Arrived if !route.partial() => return Ok(feet),
            RouteStep::Searching => bench.script.acts = ActSet::NONE,
            RouteStep::Toward(next) => {
                let to = next - feet;
                let yaw = to.x.atan2(to.z);
                bench.script.guides = Some(eq_client_core::world_heading(yaw));
                let end = route.stride_end(&world, feet, next, None);
                bench.script.stride = RouteStride {
                    end: end.filter(|_| !falling),
                    snaps: false,
                    over: route.leaps().filter(|_| !falling),
                };
                let jumps = route.leaps().filter(|_| !falling).map(|over| {
                    let (seen, way) = (&bench.online.world, (feet, over, harm));
                    let controls = &bench.controls;
                    controls.leaps_to(client, seen, bench.body, &world, way, bench.now)
                });
                // The way the next sample goes: as far as the turn has come.
                let sent = bench
                    .online
                    .world
                    .player()
                    .map(|player| player.position.heading);
                let turned = bench.controls.guided_heading().or(sent);
                let faced = turned.map_or(yaw, eq_client_core::render_heading);
                let ahead = || falling || route.can_advance_facing(&world, feet, next, faced);
                if jumps == Some(true) {
                    bench.script.acts = ActSet::of(&[Act::Forward, Act::Jump]);
                } else if jumps.is_none() && ahead() {
                    bench.script.acts = ActSet::of(&[Act::Forward]);
                } else {
                    bench.script.acts = ActSet::NONE;
                }
            }
            other => return Err(format!("{other:?} at {feet}, {:?}", route.planned())),
        }
        each(&mut bench, feet);
        for sent in bench.frame(length) {
            assert!(
                harm || !matches!(sent, eq_client_core::ClientCommand::Hazard(_)),
                "hurt without leave at {feet}: {sent:?}"
            );
            if let Some(request) = moved(sent.clone()) {
                bench.accept(&request);
            } else if let Some(turned) = stepped(sent)
                && let StepCommand::Turn { heading, .. } = turned.command
            {
                bench.accept_turn(turned.stamp, heading);
            }
        }
        // As a script's walk does.
        if let Some((_, _, why)) = bench.controls.sample.script_drop_refused.take()
            && !route.shun_ledge()
        {
            return Err(format!("{why} at {feet}"));
        }
        now += length;
    }
    Err("still on the way".into())
}

#[test]
fn a_routed_walk_strides_up_an_edge_no_higher_than_the_body_takes() {
    // Straight at the edge, and slanted at it from near by and far off.
    let ways = [
        (Vec3::new(-30.0, 0.0, 3.0), Vec3::new(30.0, 0.0, -4.0)),
        (Vec3::new(-3.0, 0.0, -15.0), Vec3::new(25.0, 0.0, 13.0)),
        (Vec3::new(-1.5, 0.0, 10.0), Vec3::new(6.0, 0.0, -16.0)),
        (Vec3::new(-20.0, 0.0, -17.0), Vec3::new(6.0, 0.0, 13.0)),
    ];
    for height in [2.5, 3.5, 4.0] {
        for (start, goal) in ways {
            let end = walk(&ledge(height), start, goal.with_y(height)).unwrap();
            assert!(
                (end.y - height).abs() < 0.1,
                "{height} from {start}: ends at {end}"
            );
        }
    }
    let (start, goal) = ways[0];
    walk(&ledge(5.0), start, goal.with_y(5.0)).unwrap_err();
}

#[test]
fn a_runner_lands_on_an_edge_across_a_gap_with_the_origin_inside_it() {
    // The inside of the far side is in no region, as a zone file has it.
    let top = 12.0;
    for step in 0..40_u8 {
        let brink = -6.0 - f32::from(step) * 0.05;
        let ground = [ledge(top), floor(top + 2.0, -60.0, brink).to_vec()].concat();
        let start = Vec3::new(brink - 12.0, top + 5.0, 1.0);
        let east = eq_client_core::world_heading(std::f32::consts::FRAC_PI_2);
        let mut bench = Bench::new(with_body(CollisionWorld::new(ground).unwrap()), start, east);
        bench.online.regions = ZoneRegions::test_ledge(top);
        bench.controls.vertical.airborne = Some(AirborneController::default());
        bench.controls.granted.speed = Some(29.6);
        bench.hold(&[Act::Forward]);
        for _ in 0..60 {
            for request in bench.frame(FRAME).into_iter().filter_map(moved) {
                bench.accept(&request);
            }
        }
        let feet = bench.origin() - Vec3::Y * 3.0;
        assert!(feet.x > 0.0 && feet.y > top - 0.1, "{brink}: {feet}");
    }
}

/// [`ledge`] with a ladder five wide leaning on it, a rung for each 1.4 up and
/// `run` along, with nothing between them.
fn ladder(height: f32, run: f32) -> Vec<[[f32; 3]; 3]> {
    let mut ground = ledge(height);
    let (mut x, mut y) = (0.0, height);
    while y > 0.5 {
        let (a, b) = (x - 0.7, x);
        ground.extend([
            [[a, y, -2.5], [a, y, 2.5], [b, y, 2.5]],
            [[a, y, -2.5], [b, y, 2.5], [b, y, -2.5]],
            [[a, y - 0.3, -2.5], [a, y, 2.5], [a, y, -2.5]],
            [[a, y - 0.3, -2.5], [a, y - 0.3, 2.5], [a, y, 2.5]],
        ]);
        x -= run;
        y -= 1.4;
    }
    ground
}

#[test]
fn a_routed_walk_goes_up_a_ladder_and_down_again() {
    let (low, high) = (Vec3::new(-30.0, 0.0, 8.0), Vec3::new(20.0, 14.0, -9.0));
    for run in [1.4, 2.0] {
        assert!(joined(&ladder(14.0, run), low, high), "{run}");
        for (start, goal) in [(low, high), (high, low)] {
            let end = walk(&ladder(14.0, run), start, goal).unwrap();
            assert!((end.y - goal.y).abs() < 0.1, "{run} from {start}: {end}");
        }
    }
    walk(&ledge(14.0), low, high).unwrap_err();
}

/// [`ledge`] with rungs like [`ladder`]'s that turn a corner halfway.
fn turning(height: f32) -> Vec<[[f32; 3]; 3]> {
    let mut ground = ledge(height);
    // Where the next rung's upper edge has its middle.
    let mut edge = Vec3::Y * height;
    while edge.y > 0.5 {
        let along = edge.y > height / 2.0;
        let (low, high) = if along {
            (Vec3::new(-0.7, 0.0, -2.5), Vec3::new(0.0, 0.0, 2.5))
        } else {
            (Vec3::new(-2.5, 0.0, -0.7), Vec3::new(2.5, 0.0, 0.0))
        };
        let (low, high) = (edge + low, edge + high);
        let (near, far) = (low.with_z(high.z), high.with_z(low.z));
        ground.extend([[low, near, high], [low, high, far]].map(|t| t.map(|p| p.to_array())));
        edge -= if along { Vec3::X } else { Vec3::Z } * 1.4 + Vec3::Y * 1.4;
    }
    ground
}

#[test]
fn the_map_leads_no_route_straight_over_a_ladder_that_turns() {
    for height in [8.4, 11.2, 14.0, 19.6] {
        let (low, high) = (Vec3::new(-30.0, 0.0, 8.0), Vec3::new(20.0, height, -9.0));
        assert!(!joined(&turning(height), low, high), "{height}");
    }
}

#[test]
fn a_walk_goes_through_a_wall_with_one_side_from_behind_alone() {
    let wall = [
        [[0.0, 0.0, -20.0], [0.0, 20.0, -20.0], [0.0, 20.0, 20.0]],
        [[0.0, 0.0, -20.0], [0.0, 20.0, 20.0], [0.0, 0.0, 20.0]],
    ];
    // Its front is to +x.
    for (from, heading, passes) in [(-10.0, 0.0, true), (10.0, 256.0, false)] {
        let ground = super::floor(0.0).into_iter().chain(wall);
        let world = with_body(CollisionWorld::new(ground).unwrap());
        let mut bench = Bench::new(world, Vec3::new(from, 3.0, 1.0), heading);
        bench.controls.vertical.airborne = Some(AirborneController::default());
        bench.hold(&[Act::Forward]);
        for _ in 0..300 {
            for request in bench.frame(FRAME).into_iter().filter_map(moved) {
                bench.accept(&request);
            }
        }
        let x = bench.origin().x;
        assert_eq!((x - from).abs() > 20.0, passes, "from {from} to {x}");
        assert!(passes || x > 1.0, "from {from} to {x}");
    }
}
