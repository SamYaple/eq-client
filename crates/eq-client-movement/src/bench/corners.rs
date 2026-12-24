//! A script's walk round corners: the way it turns at them, and the time it
//! takes over that.

use super::{Bench, ScriptWalk, moved, rest::with_body};
use crate::{Act, ActSet, Look, Pointer, RouteStride, Vec3, snaps_to_route};
use eq_client_core::movement::frame::arc;
use eq_client_core::movement::{
    AirborneController, CollisionWorld, Route, RouteStep,
    navmesh::{MeshNavigator, NavMesh, Settings},
};
use eq_client_core::qol::Fix;
use std::sync::{Arc, OnceLock, atomic::AtomicBool};
use std::time::Duration;

const FRAME: Duration = Duration::from_micros(16_667);
/// Where the walks begin and end.
const START: Vec3 = Vec3::new(-32.0, 0.0, -20.0);
const GOAL: Vec3 = Vec3::new(30.0, 0.0, 5.0);

/// A wall one unit thick at `x`, from `a` to `b` in `z`.
fn wall(x: f32, a: f32, b: f32) -> Vec<[[f32; 3]; 3]> {
    let (near, far) = (x - 0.5, x + 0.5);
    [
        [[near, a], [near, b]],
        [[near, b], [far, b]],
        [[far, b], [far, a]],
        [[far, a], [near, a]],
    ]
    .into_iter()
    .flat_map(|[[x0, z0], [x1, z1]]| {
        [
            [[x0, 0.0, z0], [x1, 0.0, z1], [x1, 12.0, z1]],
            [[x0, 0.0, z0], [x1, 12.0, z1], [x0, 12.0, z0]],
        ]
    })
    .flat_map(|[a, b, c]| [[a, b, c], [a, c, b]])
    .collect()
}

/// A room with four walls to wind round, each open at the other end from the
/// last, and its mesh.
fn winding() -> &'static (CollisionWorld, Arc<NavMesh>) {
    static ROOM: OnceLock<(CollisionWorld, Arc<NavMesh>)> = OnceLock::new();
    ROOM.get_or_init(|| {
        let e = 40.0;
        let mut ground = vec![
            [[-e, 0.0, -e], [e, 0.0, e], [e, 0.0, -e]],
            [[-e, 0.0, -e], [-e, 0.0, e], [e, 0.0, e]],
        ];
        ground.extend(wall(-20.0, -e, 10.0));
        ground.extend(wall(-8.0, -10.0, e));
        ground.extend(wall(4.0, -e, 10.0));
        ground.extend(wall(16.0, -10.0, e));
        let world = with_body(CollisionWorld::new(ground.clone()).unwrap());
        let (mesh, _) = NavMesh::build_in(
            &ground,
            Some(&world),
            &Settings::walker(6.0),
            2,
            &AtomicBool::new(false),
        )
        .unwrap();
        (world, Arc::new(mesh))
    })
}

/// How a walk went.
#[derive(Debug)]
struct Walk {
    seconds: f32,
    /// How far it went.
    length: f32,
    /// The places its samples ended at.
    places: Vec<Vec3>,
    /// The headings it sent, one a sample.
    headings: Vec<f32>,
    /// The samples that stayed in place after the first that moved.
    stops: usize,
}

/// Walks the room at `speed`, each sample answered `answers` frames after it
/// went.
fn walk(speed: f32, answers: usize, efficient: bool) -> Walk {
    let (world, mesh) = winding();
    let mut bench = Bench::new(world.clone(), START + Vec3::Y * 3.0, 0.0);
    bench.controls.granted.speed = Some(speed);
    bench.controls.vertical.airborne = Some(AirborneController::default());
    bench.script.walk = ScriptWalk::Routed;
    bench.qol.set(Fix::EfficientPathing, efficient);
    let snaps = snaps_to_route(&bench.qol, &bench.online.world);
    assert_eq!(snaps, efficient);
    let mut route = Route::new(START, GOAL, 1.5, bench.body.height)
        .with_navigator(Box::new(MeshNavigator::new(Arc::clone(mesh))));
    let mut now = Duration::ZERO;
    let mut unanswered = Vec::new();
    let mut walk = Walk {
        seconds: 0.0,
        length: 0.0,
        places: vec![START],
        headings: Vec::new(),
        stops: 0,
    };
    for frame in 0..4_000 {
        let feet = bench.origin() - Vec3::Y * 3.0;
        // As the script's own walk steers by the route.
        match route.next(world, feet, GOAL, 4096, now) {
            RouteStep::Arrived => {
                walk.seconds = now.as_secs_f32();
                return walk;
            }
            RouteStep::Searching => bench.script.acts = ActSet::NONE,
            RouteStep::Toward(next) => {
                let reach = snaps.then(|| bench.controls.next_stride(bench.now + FRAME));
                let end = route.stride_end(world, feet, next, reach);
                bench.script.stride = RouteStride {
                    end,
                    snaps,
                    ..RouteStride::default()
                };
                let to = end.filter(|_| snaps).unwrap_or(next) - feet;
                let yaw = to.x.atan2(to.z);
                bench.script.guides = Some(eq_client_core::world_heading(yaw));
                let facing = if snaps {
                    yaw
                } else {
                    let sent = bench.online.world.player().unwrap().position.heading;
                    let turned = bench.controls.guided_heading();
                    eq_client_core::render_heading(turned.unwrap_or(sent))
                };
                if snaps && end.is_some() || route.can_advance_facing(world, feet, next, facing) {
                    bench.script.acts = ActSet::of(&[Act::Forward]);
                } else {
                    bench.script.acts = ActSet::NONE;
                }
            }
            other => panic!("{other:?} at {feet}"),
        }
        for request in bench.frame(FRAME).into_iter().filter_map(moved) {
            unanswered.push((frame + answers, request));
        }
        if unanswered.first().is_some_and(|(due, _)| *due <= frame) {
            let (_, request) = unanswered.remove(0);
            bench.accept(&request);
            let at = bench.origin() - Vec3::Y * 3.0;
            let went = at.distance(*walk.places.last().unwrap());
            walk.stops += usize::from(went < 0.01 && walk.length > 0.0);
            walk.length += went;
            walk.places.push(at);
            walk.headings.push(request.command.position.heading);
        }
        now += FRAME;
    }
    panic!("still on the way: {walk:?}");
}

/// The speeds and answer times the room is walked at: a run and a fast one,
/// whose samples are six units long, longer than some ways between two corners.
const PACES: [(f32, usize); 5] = [(18.7, 0), (18.7, 1), (18.7, 6), (32.0, 1), (32.0, 6)];

/// How often a walk that turned one way next turned the other.
fn reversals(headings: &[f32]) -> usize {
    let turns: Vec<f32> = headings
        .windows(2)
        .map(|pair| arc(pair[0], pair[1]))
        .filter(|turn| turn.abs() > 2.0)
        .collect();
    turns
        .windows(2)
        .filter(|pair| pair[0].signum() != pair[1].signum())
        .count()
}

/// The room bends one way and then the other round its four walls, after the
/// turn onto the way at the start. A sample that ran on past a corner had the
/// walk turn too far for its next way, and then back.
#[test]
fn a_walk_turns_as_often_as_its_way_does() {
    for (speed, answers) in PACES {
        let walk = walk(speed, answers, false);
        assert!(
            reversals(&walk.headings) <= 4,
            "{speed} {answers}: {walk:?}"
        );
        assert!(walk.length < 149.5, "{speed} {answers}: {}", walk.length);
    }
}

#[test]
fn an_efficient_walk_turns_at_once_and_never_stops() {
    for (speed, answers) in PACES {
        let walk = walk(speed, answers, true);
        assert_eq!(walk.stops, 0, "{speed} {answers}: {walk:?}");
        assert!(reversals(&walk.headings) <= 4);
        assert!(walk.length < 149.5, "{speed} {answers}: {}", walk.length);
        // A sample waits for the answer to the last: the time that takes is
        // the only time lost, and only with a slow answer.
        if answers <= 1 {
            let least = walk.length / speed;
            assert!(walk.seconds < least + 0.3, "{speed} {answers}: {walk:?}");
        }
    }
}

/// The player's mouse has the heading, whatever the walk asks for.
#[test]
fn a_mouse_that_steers_stops_an_efficient_walk() {
    let world = with_body(CollisionWorld::new(super::floor(0.0)).unwrap());
    for mouse in [false, true] {
        let mut bench = Bench::new(world.clone(), Vec3::Y * 3.0, 0.0);
        bench.script.walk = ScriptWalk::Routed;
        bench.script.stride.snaps = true;
        // North is ahead, and the walk's next way is a quarter turn off.
        bench.script.guides = Some(128.0);
        bench.look = Some(Look {
            held: mouse,
            left: false,
        });
        bench.aim = Some(Pointer {
            heading: mouse.then_some(0.0),
            ..Pointer::default()
        });
        bench.hold(&[Act::Forward]);
        let sent: Vec<_> = (0..30)
            .flat_map(|_| bench.frame(FRAME))
            .filter_map(moved)
            .collect();
        let first = &sent.first().map(|request| request.command.position);
        if mouse {
            assert!(
                first.is_none_or(|at| at.x == 0.0 && at.y == 0.0),
                "{first:?}"
            );
        } else {
            assert!(
                first.is_some_and(|at| arc(at.heading, 128.0).abs() < 0.01),
                "{first:?}"
            );
        }
    }
}
