use super::super::{AirborneController, MotionStep, PROVISIONAL_PHYSICS, PathProgress, PathSearch};
use super::*;

fn quad(a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]) -> [[[f32; 3]; 3]; 2] {
    [[a, b, c], [a, c, d]]
}

/// Flat ground at y 0 from x -20 to 10, then a bank sloping down to a
/// lake bed at y -10 from x 30 on, under water up to y -1 from x 10.
fn lake() -> (Vec<[[f32; 3]; 3]>, Boxes) {
    let mut triangles = quad(
        [-20.0, 0.0, -20.0],
        [-20.0, 0.0, 20.0],
        [10.0, 0.0, 20.0],
        [10.0, 0.0, -20.0],
    )
    .to_vec();
    triangles.extend(quad(
        [10.0, 0.0, -20.0],
        [10.0, 0.0, 20.0],
        [30.0, -10.0, 20.0],
        [30.0, -10.0, -20.0],
    ));
    triangles.extend(quad(
        [30.0, -10.0, -20.0],
        [30.0, -10.0, 20.0],
        [60.0, -10.0, 20.0],
        [60.0, -10.0, -20.0],
    ));
    let water = Boxes(vec![(
        Vec3::new(10.0, -20.0, -20.0),
        Vec3::new(60.0, -1.0, 20.0),
        Liquid::Water,
    )]);
    (triangles, water)
}

fn walk_on(world: &CollisionWorld, mut feet: Vec3, step: Vec3, steps: u8) -> Vec3 {
    for _ in 0..steps {
        feet = world.step(feet, step, 6.0);
    }
    feet
}

#[test]
fn wading_stops_where_the_head_would_go_under() {
    let (triangles, water) = lake();
    let open = CollisionWorld::new(triangles.clone()).unwrap();
    assert!(walk_on(&open, Vec3::ZERO, Vec3::X, 40).x > 30.0);
    let world = CollisionWorld::new(triangles)
        .unwrap()
        .with_liquids(lake().1);
    let feet = walk_on(&world, Vec3::ZERO, Vec3::X, 40);
    // The head, six units up, meets the surface at y -1 where the bank
    // is at y -7, x 24: the feet wade in to there and no further.
    assert!((feet.x - 24.0).abs() < 0.1, "{feet:?}");
    assert_eq!(water.liquid_at(feet + Vec3::Y * SOLES), Some(Liquid::Water));
    assert_eq!(water.liquid_at(feet + Vec3::Y * 6.0), None);
    // Pressing on changes nothing; walking back out does.
    assert!(walk_on(&world, feet, Vec3::X, 5).distance(feet) < 0.01);
    assert!(walk_on(&world, feet, -Vec3::X, 5).x < feet.x - 4.0);
}

#[test]
fn feet_in_deep_water_may_walk_out_of_it() {
    let (triangles, _) = lake();
    let world = CollisionWorld::new(triangles)
        .unwrap()
        .with_liquids(lake().1);
    let under = Vec3::new(40.0, -10.0, 0.0);
    assert!(!world.dry(under, 6.0));
    let out = walk_on(&world, under, -Vec3::X, 40);
    assert!(out.x < 10.0, "{out:?}");
}

#[test]
fn no_step_reaches_lava_but_feet_in_it_may_leave() {
    let triangles = quad(
        [-20.0, 0.0, -20.0],
        [-20.0, 0.0, 20.0],
        [20.0, 0.0, 20.0],
        [20.0, 0.0, -20.0],
    );
    let lava = || {
        Boxes(vec![(
            Vec3::new(10.0, -1.0, -20.0),
            Vec3::new(20.0, 0.5, 20.0),
            Liquid::Lava,
        )])
    };
    let world = CollisionWorld::new(triangles).unwrap().with_liquids(lava());
    let feet = walk_on(&world, Vec3::ZERO, Vec3::X, 20);
    assert!(feet.x < 10.0 && feet.x > 9.9, "{feet:?}");
    let burning = Vec3::new(15.0, 0.0, 0.0);
    assert!(walk_on(&world, burning, -Vec3::X, 10).x < 6.0);
}

/// A platform at y 10 for x below 0, over ground at y 0 that is under
/// water up to y 8 from x 0 on, or only past z 10 when `beside`.
fn ledge(beside: bool) -> CollisionWorld {
    let mut triangles = quad(
        [-20.0, 10.0, -20.0],
        [-20.0, 10.0, 20.0],
        [0.0, 10.0, 20.0],
        [0.0, 10.0, -20.0],
    )
    .to_vec();
    triangles.extend(quad(
        [-20.0, 0.0, -20.0],
        [-20.0, 0.0, 20.0],
        [20.0, 0.0, 20.0],
        [20.0, 0.0, -20.0],
    ));
    let low = Vec3::new(0.0, -5.0, if beside { 10.0 } else { -20.0 });
    CollisionWorld::new(triangles)
        .unwrap()
        .with_liquids(Boxes(vec![(
            low,
            Vec3::new(20.0, 8.0, 20.0),
            Liquid::Water,
        )]))
}

fn airborne(world: &CollisionWorld, mut feet: Vec3, jump: bool) -> Vec3 {
    let mut controller = AirborneController::default();
    for tick in 0..60 {
        feet = controller.step(
            world,
            feet,
            PROVISIONAL_PHYSICS,
            MotionStep {
                horizontal: Vec3::X * 0.3,
                jump: jump && tick == 0,
                seconds: 0.05,
                height: 6.0,
            },
        );
    }
    feet
}

#[test]
fn a_fall_that_would_end_under_water_is_not_taken() {
    let start = Vec3::new(-2.0, 10.0, 0.0);
    // Walking off the ledge, and jumping off it, both stop at its edge.
    for jump in [false, true] {
        let feet = airborne(&ledge(false), start, jump);
        assert!(feet.x < 0.5 && (feet.y - 10.0).abs() < 0.01, "{feet:?}");
    }
    // Where the ground below is dry, the fall is taken.
    let feet = airborne(&ledge(true), start, false);
    assert!(feet.x > 5.0 && feet.y.abs() < 0.01, "{feet:?}");
}

#[test]
fn a_jump_at_the_waters_edge_holding_forward_goes_up_and_down() {
    let world = ledge(false);
    let mut controller = AirborneController::default();
    let mut feet = Vec3::new(-0.5, 10.0, 0.0);
    let mut heights = Vec::new();
    for tick in 0..30 {
        feet = controller.step(
            &world,
            feet,
            PROVISIONAL_PHYSICS,
            MotionStep {
                horizontal: Vec3::X * 0.3,
                jump: tick == 0,
                seconds: 0.05,
                height: 6.0,
            },
        );
        heights.push(feet.y);
    }
    // Forward is held throughout. Only the step over the water is
    // refused: gravity still acts, so the jump rises, falls and lands
    // back on the ledge rather than hanging over the water.
    let peak = (0..heights.len())
        .max_by(|a, b| heights[*a].total_cmp(&heights[*b]))
        .unwrap_or_default();
    assert!(heights[peak] > 11.0, "{heights:?}");
    let landed = heights[peak..].iter().position(|y| (y - 10.0).abs() < 0.01);
    assert!(landed.is_some_and(|ticks| peak + ticks < 20), "{heights:?}");
    assert!((feet.y - 10.0).abs() < 0.01 && feet.x < 0.5, "{feet:?}");
    assert!(controller.velocity().abs() < 0.001);
}

/// A shore at y 0 for x below 0 with no floor past it, and these
/// liquids.
fn shore(liquids: Boxes) -> CollisionWorld {
    CollisionWorld::new(
        quad(
            [-20.0, 0.0, -20.0],
            [-20.0, 0.0, 20.0],
            [0.0, 0.0, 20.0],
            [0.0, 0.0, -20.0],
        )
        .to_vec(),
    )
    .unwrap()
    .with_liquids(liquids)
}

#[test]
fn a_walk_stops_at_water_with_no_floor_under_it() {
    // Past the shore, water down to y -100 with nothing under it, as at
    // the edge of a zone's sea.
    let world = shore(Boxes(vec![(
        Vec3::new(0.0, -100.0, -20.0),
        Vec3::new(40.0, -0.5, 20.0),
        Liquid::Water,
    )]));
    // The walk stops at the shore rather than sinking for ever, and so
    // does a jump from it.
    let feet = airborne(&world, Vec3::new(-5.0, 0.0, 0.0), false);
    assert!(feet.x < 0.5 && feet.y.abs() < 0.01, "{feet:?}");
    let jumped = airborne(&world, Vec3::new(-1.0, 0.0, 0.0), true);
    assert!(jumped.x < 0.5 && jumped.y.abs() < 0.01, "{jumped:?}");
}

#[test]
fn a_fall_through_water_onto_a_floor_below_it_is_not_taken() {
    // A dock at y 0 for x below 0, and past it water from y -20 up to
    // y -0.5 over a tunnel whose floor is at y -50, as under a harbor.
    let mut triangles = quad(
        [-20.0, 0.0, -20.0],
        [-20.0, 0.0, 20.0],
        [0.0, 0.0, 20.0],
        [0.0, 0.0, -20.0],
    )
    .to_vec();
    triangles.extend(quad(
        [0.0, -50.0, -20.0],
        [0.0, -50.0, 20.0],
        [40.0, -50.0, 20.0],
        [40.0, -50.0, -20.0],
    ));
    let world = CollisionWorld::new(triangles)
        .unwrap()
        .with_liquids(Boxes(vec![(
            Vec3::new(0.0, -20.0, -20.0),
            Vec3::new(40.0, -0.5, 20.0),
            Liquid::Water,
        )]));
    // The tunnel's floor is dry, but the head would go under water on
    // the way down to it, so the walk stops on the dock.
    let feet = airborne(&world, Vec3::new(-5.0, 0.0, 0.0), false);
    assert!(feet.x < 0.5 && feet.y.abs() < 0.01, "{feet:?}");
}

#[test]
fn feet_over_the_edge_of_a_ledge_above_lava_are_kept_out_of_it() {
    // A ledge at y 10 for x below 0 over lava. Feet just past its edge
    // still stand on it, but a fall from them would end in the lava.
    let mut triangles = quad(
        [-20.0, 10.0, -20.0],
        [-20.0, 10.0, 20.0],
        [0.0, 10.0, 20.0],
        [0.0, 10.0, -20.0],
    )
    .to_vec();
    triangles.extend(quad(
        [-20.0, 0.0, -20.0],
        [-20.0, 0.0, 20.0],
        [40.0, 0.0, 20.0],
        [40.0, 0.0, -20.0],
    ));
    let world = CollisionWorld::new(triangles)
        .unwrap()
        .with_liquids(Boxes(vec![(
            Vec3::new(0.0, -1.0, -20.0),
            Vec3::new(40.0, 0.5, 20.0),
            Liquid::Lava,
        )]));
    let feet = Vec3::new(0.3, 10.0, 0.0);
    assert!(!world.dry(feet, 6.0) && !world.submerged(feet, 6.0));
    // They aren't in the lava, so the guard still keeps them out of it.
    let walked = airborne(&world, feet, false);
    assert!(!world.in_liquid(walked) && walked.y > 9.9, "{walked:?}");
}

#[test]
fn a_walk_off_a_floor_over_nothing_at_all_still_falls() {
    // With no water or lava below, the fall is taken, as into a pit
    // that leads to another zone.
    let feet = airborne(&shore(Boxes(Vec::new())), Vec3::new(-1.0, 0.0, 0.0), false);
    assert!(feet.x > 0.0 && feet.y < -10.0, "{feet:?}");
}

/// A steep slope, rising at 60 degrees along x from x 0, above lava
/// over the floor at its foot.
fn steep_slope_over_lava() -> CollisionWorld {
    let rise = 60.0_f32.to_radians().tan() * 10.0;
    let mut triangles = quad(
        [-20.0, 0.0, -20.0],
        [-20.0, 0.0, 20.0],
        [0.0, 0.0, 20.0],
        [0.0, 0.0, -20.0],
    )
    .to_vec();
    triangles.extend(quad(
        [0.0, 0.0, -20.0],
        [0.0, 0.0, 20.0],
        [10.0, rise, 20.0],
        [10.0, rise, -20.0],
    ));
    CollisionWorld::new(triangles)
        .unwrap()
        .with_liquids(Boxes(vec![(
            Vec3::new(-20.0, -1.0, -20.0),
            Vec3::new(0.0, 0.5, 20.0),
            Liquid::Lava,
        )]))
}

#[test]
fn a_walk_down_a_steep_slope_from_where_a_fall_landed_stops_short_of_lava() {
    // Dropped onto the slope, the character lands on it where it comes
    // down, any face being floor; walked on down it toward the lava at
    // its foot, it stops short of the lava.
    let world = steep_slope_over_lava();
    let mut controller = AirborneController::default();
    let mut feet = Vec3::new(5.0, 20.0, 0.0);
    for tick in 0..400 {
        feet = controller.step(
            &world,
            feet,
            PROVISIONAL_PHYSICS,
            MotionStep {
                horizontal: if tick < 200 {
                    Vec3::ZERO
                } else {
                    Vec3::NEG_X * 0.3
                },
                jump: false,
                seconds: 0.05,
                height: 6.0,
            },
        );
        if tick == 199 {
            assert!((feet.x - 5.0).abs() < 0.001 && feet.y > 8.6, "{feet:?}");
        }
    }
    assert!(!world.in_liquid(feet) && feet.y < 2.0, "{feet:?}");
}

#[test]
fn a_walk_off_a_cliff_does_not_slide_down_its_face_into_lava() {
    // A plateau at y 20 for x below 0, a 75-degree face down to y 0, and
    // lava over the floor at its foot.
    let foot = 20.0 / 75.0_f32.to_radians().tan();
    let mut triangles = quad(
        [-20.0, 20.0, -20.0],
        [-20.0, 20.0, 20.0],
        [0.0, 20.0, 20.0],
        [0.0, 20.0, -20.0],
    )
    .to_vec();
    triangles.extend(quad(
        [0.0, 20.0, -20.0],
        [0.0, 20.0, 20.0],
        [foot, 0.0, 20.0],
        [foot, 0.0, -20.0],
    ));
    triangles.extend(quad(
        [foot, 0.0, -20.0],
        [foot, 0.0, 20.0],
        [40.0, 0.0, 20.0],
        [40.0, 0.0, -20.0],
    ));
    let world = CollisionWorld::new(triangles)
        .unwrap()
        .with_liquids(Boxes(vec![(
            Vec3::new(foot, -1.0, -20.0),
            Vec3::new(40.0, 0.5, 20.0),
            Liquid::Lava,
        )]));
    // The walk goes off the edge and down the face, a run of short
    // falls each landing on it, but stops at its foot rather than in
    // lava, the footprint's edge still on the face.
    let feet = airborne(&world, Vec3::new(-5.0, 20.0, 0.0), false);
    assert!(
        !world.in_liquid(feet) && feet.x < foot + 0.01 && feet.y < 2.0,
        "{feet:?}"
    );
}

/// The lava's surface, and how far along x a steep slope runs from a
/// plateau at y 20 down to the floor at y 0.
const POOL: f32 = 0.5;
const RUN: f32 = 14.0;

/// A plateau at y 20 for x below 0, a steep slope down to the floor at
/// x [`RUN`], and lava over the floor up to [`POOL`]. As
/// in Lavastorm, the lava's region runs on into the rock under the slope.
fn slope_into_lava() -> CollisionWorld {
    let mut triangles = quad(
        [-20.0, 20.0, -20.0],
        [-20.0, 20.0, 20.0],
        [0.0, 20.0, 20.0],
        [0.0, 20.0, -20.0],
    )
    .to_vec();
    triangles.extend(quad(
        [0.0, 20.0, -20.0],
        [0.0, 20.0, 20.0],
        [RUN, 0.0, 20.0],
        [RUN, 0.0, -20.0],
    ));
    triangles.extend(quad(
        [RUN, 0.0, -20.0],
        [RUN, 0.0, 20.0],
        [60.0, 0.0, 20.0],
        [60.0, 0.0, -20.0],
    ));
    CollisionWorld::new(triangles)
        .unwrap()
        .with_liquids(Boxes(vec![(
            Vec3::new(RUN - 5.0, -1.0, -20.0),
            Vec3::new(60.0, POOL, 20.0),
            Liquid::Lava,
        )]))
}

#[test]
fn a_fall_onto_a_steep_slope_just_over_lava_lands_on_it_out_of_the_lava() {
    // Where the slope is a fifth of a unit above the lava running under
    // it, the fall lands on the face, any face being floor, with the
    // feet on it and out of the lava; the capsule never rests on it with
    // the feet sunk into the lava.
    let world = slope_into_lava();
    let x = RUN * (1.0 - (POOL + 0.2) / 20.0);
    let start = Vec3::new(x, 10.0, 0.0);
    assert!(world.dry(start, 6.0));
    let mut controller = AirborneController::default();
    let mut feet = start;
    for _ in 0..100 {
        feet = controller.step(
            &world,
            feet,
            PROVISIONAL_PHYSICS,
            MotionStep {
                horizontal: Vec3::ZERO,
                jump: false,
                seconds: 0.05,
                height: 6.0,
            },
        );
    }
    let face = 20.0 * (1.0 - x / RUN);
    assert!(
        !world.in_liquid(feet) && feet.y >= face - 0.001 && (feet.x - x).abs() < 0.001,
        "{feet:?}"
    );
    assert!(controller.take_landing().is_some());
}

#[test]
fn a_walk_down_a_steep_slope_stops_short_of_lava_under_it() {
    // Walking on down the slope toward the lava, from a few places on
    // the plateau, so that its steps meet the slope at different points.
    let world = slope_into_lava();
    for tenths in 0..10_u8 {
        let mut controller = AirborneController::default();
        let mut feet = Vec3::new(-5.0 - f32::from(tenths) * 0.1, 20.0, 0.0);
        for tick in 0..200 {
            feet = controller.step(
                &world,
                feet,
                PROVISIONAL_PHYSICS,
                MotionStep {
                    horizontal: Vec3::X * 0.5,
                    jump: false,
                    seconds: 0.05,
                    height: 6.0,
                },
            );
            assert!(!world.in_liquid(feet), "{tenths} at {tick}: {feet:?}");
        }
        // It came down the slope to the lava's edge.
        assert!(feet.x > RUN - 1.0 && feet.y < 1.0, "{tenths}: {feet:?}");
    }
}

#[test]
fn routes_go_around_deep_water() {
    let triangles = quad(
        [-30.0, 0.0, -30.0],
        [-30.0, 0.0, 30.0],
        [30.0, 0.0, 30.0],
        [30.0, 0.0, -30.0],
    );
    let pond = || {
        Boxes(vec![(
            Vec3::new(-4.0, -5.0, -8.0),
            Vec3::new(4.0, 10.0, 8.0),
            Liquid::Water,
        )])
    };
    let world = CollisionWorld::new(triangles).unwrap().with_liquids(pond());
    let (start, goal) = (Vec3::new(-10.0, 0.0, 0.0), Vec3::new(10.0, 0.0, 0.0));
    let mut search =
        PathSearch::new(start, goal, 2.0, 6.0).with_drops(crate::movement::HARMLESS_DROP);
    let path = loop {
        match search.advance(&world, 64) {
            PathProgress::Searching => (),
            PathProgress::Found(path) => break path,
            PathProgress::Failed => panic!("expected a route around the pond"),
        }
    };
    assert!(path.iter().any(|feet| feet.z.abs() > 8.0), "{path:?}");
    for feet in &path {
        assert_eq!(pond().liquid_at(*feet + Vec3::Y * 6.0), None, "{path:?}");
    }
}
