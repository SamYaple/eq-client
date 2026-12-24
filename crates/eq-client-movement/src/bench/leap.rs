//! Running jumps over gaps on a script's route.

use super::{
    Bench, ScriptWalk,
    edge::{FRAME, followed, mapped},
    rest::with_body,
};
use crate::{Act, ActSet, Vec3};
use eq_client_assets::ui::InstalledClient;
use eq_client_core::movement::{BodySphere, CollisionWorld, Leap, RunSpeedMultiplier};
use std::sync::Arc;
use std::time::Duration;

/// How fast an unhurried player runs, in units a second.
const RUN: f32 = 29.6;

type Triangles = Vec<[[f32; 3]; 3]>;

/// Two floors 40 wide this far apart along x, the second one `high`, and a
/// deep one between them that nothing leads out of.
fn gap(wide: f32, high: f32) -> Triangles {
    let floor = |y: f32, a: f32, b: f32| {
        [
            [[a, y, -20.0], [a, y, 20.0], [b, y, 20.0]],
            [[a, y, -20.0], [b, y, 20.0], [b, y, -20.0]],
        ]
    };
    let wall = |x: f32, top: f32, out: f32| {
        [
            [
                [x, -5.0, -20.0 * out],
                [x, -5.0, 20.0 * out],
                [x, top, 20.0 * out],
            ],
            [
                [x, -5.0, -20.0 * out],
                [x, top, 20.0 * out],
                [x, top, -20.0 * out],
            ],
        ]
    };
    let floors = [floor(0.0, -40.0, 0.0), floor(high, wide, wide + 40.0)];
    let mut ground = floors.concat();
    ground.extend(floor(-5.0, 0.0, wide));
    ground.extend(wall(0.0, 0.0, -1.0));
    ground.extend(wall(wide, high, 1.0));
    ground
}

/// [`gap`] with a wall along its near floor at z `beside`, over which the far
/// floor is only 3.5 wide, so that a jump has to set out close to the wall.
fn beside_a_wall(wide: f32, beside: f32) -> Triangles {
    let near = |corner: [f32; 3]| [corner[0], corner[1], corner[2].max(beside)];
    let far = |corner: [f32; 3]| [corner[0], corner[1], corner[2].clamp(beside, beside + 3.5)];
    let across = |face: &[[f32; 3]; 3]| face.iter().all(|corner| corner[0] >= wide);
    let mut ground: Triangles = gap(wide, 0.0)
        .iter()
        .map(|face| face.map(|at| if across(face) { far(at) } else { near(at) }))
        .collect();
    let (back, brink) = (-40.0, 0.0);
    ground.push([
        [back, -5.0, beside],
        [brink, -5.0, beside],
        [brink, 12.0, beside],
    ]);
    ground.push([
        [back, -5.0, beside],
        [brink, 12.0, beside],
        [back, 12.0, beside],
    ]);
    ground
}

/// Where a walk at `speed` over this gap ends, and the lowest the feet got;
/// from `slowed` along x on they go at a quarter of it.
fn over(
    (wide, high): (f32, f32),
    (start, end): (f32, f32),
    speed: f32,
    slowed: Option<f32>,
) -> (Result<Vec3, String>, f32) {
    let ground = gap(wide, high);
    let world = with_body(CollisionWorld::new(ground.clone()).unwrap());
    let places = (start, end);
    walk(
        (&ground, world),
        (wide, high),
        places,
        (speed, slowed),
        Leap::over_any_gap,
    )
}

/// The scene as the route has it: with the body told apart.
fn scene(world: &CollisionWorld) -> CollisionWorld {
    world.clone().with_body_sphere(None)
}

/// The same over this `ground`, in this `world` of it, by a player whose jumps
/// are what `leap` makes of theirs.
fn walk(
    (ground, world): (&Triangles, CollisionWorld),
    (wide, high): (f32, f32),
    (start, end): (f32, f32),
    (speed, slowed): (f32, Option<f32>),
    leap: fn(Leap) -> Leap,
) -> (Result<Vec3, String>, f32) {
    let map = (mapped(ground, &world), &scene(&world));
    let mut bench = Bench::new(world, Vec3::new(-25.0, 3.0, start), 0.0);
    bench.controls.granted.speed = Some(speed);
    let mut lowest = 0.0_f32;
    let goal = Vec3::new(wide + 25.0, high, end);
    let ends = followed(bench, map, goal, FRAME, leap, |bench, feet| {
        lowest = lowest.min(feet.y);
        if slowed.is_some_and(|at| feet.x > at) {
            bench.controls.granted.speed = Some(speed / 4.0);
        }
    });
    (ends, lowest)
}

#[test]
fn a_routed_walk_jumps_a_gap_and_goes_on() {
    for gap in [
        (6.0, 0.0),
        (10.0, 0.0),
        (13.0, 0.0),
        (13.8, -1.7),
        (10.0, 2.0),
    ] {
        for places in [(0.0, 0.0), (12.0, -12.0), (-9.0, 4.0)] {
            let (end, lowest) = over(gap, places, RUN, None);
            let end = end.unwrap_or_else(|why| panic!("{gap:?} {places:?}: {why}"));
            assert!((end.y - gap.1).abs() < 0.1, "{gap:?} {places:?}: {end}");
            // One who just makes it is lifted over the edge, as up a step.
            assert!(
                lowest > gap.1.min(0.0) - 2.0,
                "{gap:?} {places:?}: {lowest}"
            );
        }
    }
}

#[test]
fn a_jump_beside_a_wall_sets_out_where_the_body_fits() {
    // A Barbarian's, a good deal wider than the walker the map is made for.
    let sphere = BodySphere::new(2.08, 3.0, 1.9);
    let mirrored = |[a, b, c]: [[f32; 3]; 3]| [a, c, b].map(|[x, y, z]| [x, y, -z]);
    for beside in (0..12_u8).map(|n| -8.0 + f32::from(n) * 0.25) {
        let left = beside_a_wall(12.0, beside);
        let right: Triangles = left.iter().copied().map(mirrored).collect();
        for (ground, side) in [(left, 1.0), (right, -1.0)] {
            let world = with_body(CollisionWorld::new(ground.clone()).unwrap());
            let world = world.with_body_sphere(sphere);
            let places = (4.0 * side, (beside + 1.5) * side);
            let (end, lowest) = walk(
                (&ground, world),
                (12.0, 0.0),
                places,
                (RUN, None),
                Leap::over_any_gap,
            );
            let end = end.unwrap_or_else(|why| panic!("{beside} to {side}: {why}"));
            assert!(end.y.abs() < 0.1 && lowest > -2.0, "{end}, {lowest}");
        }
    }
}

/// The lowest the feet of a walk over a gap `wide` get, by frames `length` ms
/// long: from the brink on, `late` frames after it comes near, the player goes
/// at `slowed` of their speed.
fn lowest(wide: f32, start: f32, length: u64, (late, slowed): (u32, f32)) -> f32 {
    let ground = gap(wide, 0.0);
    let world = with_body(CollisionWorld::new(ground.clone()).unwrap());
    let map = (mapped(&ground, &world), &scene(&world));
    let mut bench = Bench::new(world, Vec3::new(-14.0, 3.0, start), 0.0);
    bench.controls.granted.speed = Some(RUN);
    let (mut lowest, mut near) = (0.0_f32, 0);
    let goal = Vec3::new(wide + 12.0, 0.0, -start);
    let _ = followed(
        bench,
        map,
        goal,
        Duration::from_millis(length),
        Leap::over_any_gap,
        |bench, feet| {
            lowest = lowest.min(feet.y);
            near += u32::from(feet.x > -2.0);
            if near > late && feet.y > -0.1 && feet.x < 0.0 {
                bench.controls.granted.speed = Some(RUN * slowed);
            }
        },
    );
    lowest
}

#[test]
fn a_jump_the_step_would_miss_is_not_taken() {
    // The script looks a frame before the step here, by when the sample has
    // grown longer.
    for length in [4, 7, 16, 25, 33, 55, 70, 90] {
        for start in [-6.0, -2.6, 0.8, 4.2] {
            for wide in [8.0, 12.0] {
                let low = lowest(wide, start, length, (u32::MAX, 1.0));
                assert!(low > -2.0, "{length} ms, {wide} from {start}: {low}");
            }
        }
    }
    // Slowed after the look, in the very frame of the step or near it.
    for late in 0..15 {
        let low = lowest(12.0, 3.0, 16, (late, 0.75));
        assert!(low > -2.0, "after {late} frames: {low}");
    }
}

#[test]
fn nobody_jumps_a_gap_they_would_take_harm_in() {
    let deep = |[x, y, z]: [f32; 3]| [x, if y < -4.0 { -30.0 } else { y }, z];
    let ground: Triangles = gap(8.0, 0.0).iter().map(|face| face.map(deep)).collect();
    let world = with_body(CollisionWorld::new(ground.clone()).unwrap());
    let over = |leap: fn(Leap) -> Leap| {
        let ground = (&ground, world.clone());
        walk(ground, (8.0, 0.0), (0.0, 0.0), (RUN, None), leap)
    };
    let (end, lowest) = over(std::convert::identity);
    assert!(end.is_err() && lowest > -0.1, "{end:?} {lowest}");
    let (end, _) = over(Leap::over_any_gap);
    end.unwrap();
}

#[test]
fn run_a_little_faster_carries_a_walker_no_further() {
    let mut bench = Bench::new(
        with_body(CollisionWorld::new(gap(12.0, 0.0)).unwrap()),
        Vec3::new(-14.0, 3.0, 0.0),
        0.0,
    );
    bench.controls.granted.speed = Some(RUN);
    bench.controls.granted.walk_speed = Some(RUN / 1.4);
    let mut run = |walking, faster| {
        bench.controls.choices.walking = walking;
        bench.controls.choices.movement_options.run_speed_multiplier = faster;
        let (seen, body) = (&bench.online.world, &bench.body);
        let leap = bench
            .controls
            .leap(InstalledClient::Titanium, seen, body, None);
        leap.unwrap().run()
    };
    let (plain, most) = (RunSpeedMultiplier::default(), RunSpeedMultiplier::MAX);
    assert!(run(false, most) > run(false, plain) * 1.1);
    assert!((run(true, most) - run(true, plain)).abs() < 1e-4);
}

#[test]
fn nobody_jumps_a_gap_their_own_speed_does_not_carry_them_over() {
    // Too wide, too slow, and slowed down on the way there.
    for (wide, speed, slowed) in [
        (17.0, RUN, None),
        (10.0, 14.0, None),
        (10.0, RUN, Some(-8.0)),
    ] {
        let (end, lowest) = over((wide, 0.0), (0.0, 0.0), speed, slowed);
        // As near as they get, without a step that the drop check had to stop.
        let why = end.unwrap_err();
        assert!(!why.starts_with("drop"), "{wide} {speed} {slowed:?}: {why}");
        assert!(lowest > -0.1, "{wide} {speed} {slowed:?}: {lowest}");
    }
}

/// [`gap`] 8 wide and `deep` to a floor this `high`, whose own floor goes on to the side and leads up
/// there, to floor that joins the near one and not the far one.
fn way_out(deep: f32, high: f32) -> Triangles {
    let quad = |[a, b, c, d]: [[f32; 3]; 4]| [[a, b, c], [a, c, d]];
    let lower = |[x, y, z]: [f32; 3]| [x, if (y + 5.0).abs() < 0.1 { -deep } else { y }, z];
    let mut ground: Triangles = gap(8.0, high).iter().map(|face| face.map(lower)).collect();
    let (begins, ends) = (20.0, 20.0 + 2.0 * deep);
    ground.extend(quad([
        [0.0, -deep, begins],
        [0.0, 0.0, ends],
        [8.0, 0.0, ends],
        [8.0, -deep, begins],
    ]));
    for ([low, high], [near, far]) in [
        ([-40.0, 8.0], [ends, ends + 12.0]),
        ([-40.0, -20.0], [begins, ends]),
    ] {
        ground.extend(quad([
            [low, 0.0, near],
            [low, 0.0, far],
            [high, 0.0, far],
            [high, 0.0, near],
        ]));
    }
    ground
}

#[test]
fn who_misses_falls_from_the_height_of_the_jump() {
    let client = InstalledClient::Titanium;
    let bench = Bench::new(
        with_body(CollisionWorld::new(gap(8.0, 0.0)).unwrap()),
        Vec3::new(-25.0, 3.0, 0.0),
        0.0,
    );
    let mut controls = bench.controls;
    controls.granted.speed = Some(RUN);
    let seen = &bench.online.world;
    let rise = controls
        .leap(client, seen, &bench.body, None)
        .unwrap()
        .rise();
    let bearable = crate::bearable_fall(client, seen);
    assert!(rise > 2.0 && bearable > rise + 5.0, "{rise} {bearable}");
    for (deep, jumped) in [
        (bearable - rise - 0.5, true),
        (bearable - rise + 0.5, false),
    ] {
        let ground = way_out(deep, 0.0);
        let world = with_body(CollisionWorld::new(ground.clone()).unwrap());
        let (end, _) = walk(
            (&ground, world),
            (8.0, 0.0),
            (0.0, 0.0),
            (RUN, None),
            std::convert::identity,
        );
        assert_eq!(end.is_ok(), jumped, "{deep}: {end:?}");
    }
}

#[test]
fn a_jump_waits_until_the_session_takes_it() {
    let world = with_body(CollisionWorld::new(gap(8.0, 0.0)).unwrap());
    let mut bench = Bench::new(world, Vec3::new(-1.5, 3.0, 0.0), 0.0);
    bench.controls.granted.speed = Some(RUN);
    let looks = |bench: &Bench, later: u64| {
        bench.controls.leaps_to(
            InstalledClient::Titanium,
            &bench.online.world,
            bench.body,
            &scene(&bench.collision),
            (Vec3::new(-1.5, 0.0, 0.0), Vec3::new(11.0, 0.0, 0.0), false),
            bench.now + Duration::from_millis(later),
        )
    };
    // Too soon after the last sample, then while the next one is unanswered.
    bench.controls.sample.last_accepted = bench.now;
    assert!(!looks(&bench, 20) && looks(&bench, 200));
    bench.script.walk = ScriptWalk::Routed;
    bench.script.acts = ActSet::of(&[Act::Forward]);
    while bench.controls.sample.pending.is_none() {
        bench.frame(FRAME);
    }
    assert!(!looks(&bench, 200));
}

#[test]
fn a_jump_down_is_taken_as_deep_as_it_is_planned() {
    let client = InstalledClient::Titanium;
    let world = with_body(CollisionWorld::new(gap(8.0, 0.0)).unwrap());
    let bench = Bench::new(world, Vec3::new(-25.0, 3.0, 0.0), 0.0);
    let (mut controls, seen) = (bench.controls, &bench.online.world);
    controls.granted.speed = Some(RUN);
    let leap = controls.leap(client, seen, &bench.body, None).unwrap();
    let limit = crate::harmless_drop(client, seen) - leap.rise();
    // Unhurt, and with leave to be hurt.
    for (low, harm) in [(limit - 1.1, false), (limit + 2.0, true)] {
        let ground = way_out(low + 5.0, -low);
        let world = with_body(CollisionWorld::new(ground.clone()).unwrap());
        for frame in [7, 17, 33] {
            let world = world.clone();
            let map = (mapped(&ground, &world), &scene(&world));
            let mut bench = Bench::new(world, Vec3::new(-25.0, 3.0, 0.0), 0.0);
            bench.controls.granted.speed = Some(RUN);
            bench.script.drops = Some((Arc::default(), harm));
            let leap: fn(Leap) -> Leap = if harm {
                Leap::over_any_gap
            } else {
                |leap| leap.over_gaps(100.0)
            };
            let goal = Vec3::new(35.0, -low, 0.0);
            let mut stood = 0;
            let length = Duration::from_millis(frame);
            let end = followed(bench, map, goal, length, leap, |bench, feet| {
                stood += u64::from(bench.script.acts == ActSet::NONE && feet.x > -3.0) * frame;
            });
            assert!(end.is_ok(), "{low} {frame}: {end:?}");
            assert!(stood < 1_000, "{low} {frame}: {stood} ms at the brink");
        }
    }
}
