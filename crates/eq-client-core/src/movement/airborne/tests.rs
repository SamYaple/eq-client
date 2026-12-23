use super::*;
use crate::movement::{BodySphere, HeadroomProbe};
fn floor(y: f32) -> [[[f32; 3]; 3]; 2] {
    [
        [[-20.0, y, -20.0], [20.0, y, 20.0], [20.0, y, -20.0]],
        [[-20.0, y, -20.0], [-20.0, y, 20.0], [20.0, y, 20.0]],
    ]
}
/// The provisional physics' numbers, which [`tick`] steps by.
const TICK: VerticalPhysics = VerticalPhysics {
    gravity: 32.0,
    terminal_speed: 40.0,
    jump_speed: 10.0,
    air_factor: 1.0,
    frames_per_step: 1,
    ground_tolerance: crate::movement::MAX_GROUNDED_STEP,
    climb: crate::movement::MAX_GROUNDED_STEP,
    edge_climb: None,
    most_rise: None,
    airborne_clear: 0.0,
    steers_in_air: true,
};
fn tick(state: &mut AirborneController, world: &CollisionWorld, feet: Vec3, jump: bool) -> Vec3 {
    state.step(
        world,
        feet,
        TICK,
        MotionStep {
            horizontal: Vec3::ZERO,
            jump,
            seconds: 0.05,
            height: 6.0,
        },
    )
}

#[test]
fn a_ducked_capsule_jump_clipped_by_the_ceiling_still_reports_launch() {
    let world = CollisionWorld::new(floor(0.0).into_iter().chain(floor(4.86))).unwrap();
    let mut state = AirborneController::default();
    assert!(state.can_launch(&world, Vec3::ZERO, TICK, 4.0));
    state.step(
        &world,
        Vec3::ZERO,
        TICK,
        MotionStep {
            horizontal: Vec3::ZERO,
            jump: true,
            seconds: 0.05,
            height: 4.0,
        },
    );
    assert!(
        state.velocity() <= 0.0,
        "the ceiling removes the rising speed"
    );
    assert!(state.take_jump(), "the grounded launch still happened");
    assert!(!state.take_jump(), "a launch is consumed only once");
}

#[test]
fn ducked_launch_eligibility_uses_the_same_raised_floor_as_the_step() {
    let world = CollisionWorld::new(floor(2.0)).unwrap();
    let physics = VerticalPhysics { climb: 3.0, ..TICK };
    let state = AirborneController::default();
    assert!(world.support(Vec3::ZERO).is_none());
    assert!(state.can_launch(&world, Vec3::ZERO, physics, 4.0));
    let rising = AirborneController {
        velocity: 1.0,
        ..AirborneController::default()
    };
    assert!(!rising.can_launch(&world, Vec3::ZERO, physics, 4.0));
    assert!(!state.can_launch(&world, Vec3::ZERO, physics, f32::NAN));
}
#[test]
fn a_fall_onto_a_steep_slope_lands_on_it_without_sliding() {
    // Floor at y 0 for x < 0, then a 60-degree slope rising along +x.
    // Both programs take any face under the feet as floor, at any angle,
    // and nothing turns its normal into a slide (Decompile R-s, 11-01).
    let rise = 60.0_f32.to_radians().tan() * 10.0;
    let world = CollisionWorld::new([
        [[-20.0, 0.0, -20.0], [0.0, 0.0, 20.0], [0.0, 0.0, -20.0]],
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [0.0, 0.0, 20.0]],
        [[0.0, 0.0, -20.0], [10.0, rise, 20.0], [10.0, rise, -20.0]],
        [[0.0, 0.0, -20.0], [0.0, 0.0, 20.0], [10.0, rise, 20.0]],
    ])
    .unwrap();
    let mut state = AirborneController::default();
    let mut position = Vec3::new(5.0, 20.0, 0.0);
    for _ in 0..400 {
        position = tick(&mut state, &world, position, false);
    }
    // On the face where it came down: no lower than the face under the
    // feet, and no higher than the face under the footprint's edge.
    let face = rise * 0.5;
    let edge = 0.4 * 60.0_f32.to_radians().tan();
    assert!(
        (position.x - 5.0).abs() < 0.001
            && position.y >= face - 0.001
            && position.y <= face + edge + 0.001,
        "{position:?}"
    );
    assert!(state.velocity().abs() < 0.001);
    assert!(state.take_landing().is_some());
}

#[test]
fn walking_down_a_steep_face_stands_on_it_each_step_and_never_falls_far() {
    // A plateau at y 40 for x < 0, a 55-degree face down to the floor,
    // and the floor beyond: walking off the plateau with falls allowed
    // goes down the face, standing on it each step (the programs make
    // that a run of short falls, each landing on the face), and stands
    // on the floor at its foot. No fall on the way hurts, let alone
    // kills, and the walk is never refused.
    let foot = 40.0 / 55.0_f32.to_radians().tan();
    let world = CollisionWorld::new([
        [[-20.0, 40.0, -20.0], [0.0, 40.0, 20.0], [0.0, 40.0, -20.0]],
        [[-20.0, 40.0, -20.0], [-20.0, 40.0, 20.0], [0.0, 40.0, 20.0]],
        [[0.0, 40.0, -20.0], [foot, 0.0, 20.0], [foot, 0.0, -20.0]],
        [[0.0, 40.0, -20.0], [0.0, 40.0, 20.0], [foot, 0.0, 20.0]],
        [[foot, 0.0, -20.0], [80.0, 0.0, 20.0], [80.0, 0.0, -20.0]],
        [[foot, 0.0, -20.0], [foot, 0.0, 20.0], [80.0, 0.0, 20.0]],
    ])
    .unwrap();
    let physics = VerticalPhysics {
        gravity: 32.0,
        terminal_speed: 40.0,
        jump_speed: 10.0,
        air_factor: 1.0,
        frames_per_step: 1,
        ground_tolerance: crate::movement::MAX_GROUNDED_STEP,
        climb: crate::movement::MAX_GROUNDED_STEP,
        edge_climb: None,
        most_rise: None,
        airborne_clear: 0.0,
        steers_in_air: true,
    };
    let mut state = AirborneController::default();
    let mut feet = Vec3::new(-1.0, 40.0, 0.0);
    for _ in 0..200 {
        let before = feet;
        feet = state.step(
            &world,
            feet,
            physics,
            MotionStep {
                horizontal: Vec3::X * 0.5,
                jump: false,
                seconds: 0.05,
                height: 6.0,
            },
        );
        assert!(feet.x > before.x, "refused at {before:?}");
        if let Some(landing) = state.take_landing() {
            assert!(landing.fall_distance < 2.0, "{landing:?} at {feet:?}");
            assert_eq!(super::super::fall_damage(landing.fall_distance, 0), 0);
        }
        // On the face each step: never under it, and never higher over
        // it than the footprint's edge reaches up it.
        let face = (40.0 - feet.x.clamp(0.0, foot) * 55.0_f32.to_radians().tan()).max(0.0);
        assert!(
            feet.y >= face - 0.001 && feet.y <= face + 0.6,
            "{feet:?} over the face at {face}"
        );
        if feet.x > foot + 5.0 {
            break;
        }
    }
    assert!(feet.x > foot + 5.0 && feet.y.abs() < 0.001, "{feet:?}");
}

/// The Titanium program's falls (sittings 8g-8i; R-s): gravity 0.4 a
/// 50 ms step, the air's 0.99, and the on-ground tolerance 0.5 + 0.001.
/// The collision fixtures exercise a fixed 3.15-unit climb budget.
const PROGRAM: VerticalPhysics = VerticalPhysics {
    gravity: 160.0,
    terminal_speed: 792.0,
    jump_speed: 44.55,
    air_factor: 0.99,
    frames_per_step: 1,
    ground_tolerance: 0.501,
    climb: 3.15,
    edge_climb: None,
    most_rise: None,
    airborne_clear: 0.0,
    steers_in_air: false,
};

/// A plateau at y `height` for x < 0, a face at `degrees` down to the
/// floor at y 0, and the floor beyond; the face's foot's x.
fn face(height: f32, degrees: f32) -> (CollisionWorld, f32) {
    let foot = height / degrees.to_radians().tan();
    let world = CollisionWorld::new([
        [
            [-20.0, height, -20.0],
            [0.0, height, 20.0],
            [0.0, height, -20.0],
        ],
        [
            [-20.0, height, -20.0],
            [-20.0, height, 20.0],
            [0.0, height, 20.0],
        ],
        [[0.0, height, -20.0], [foot, 0.0, 20.0], [foot, 0.0, -20.0]],
        [[0.0, height, -20.0], [0.0, height, 20.0], [foot, 0.0, 20.0]],
        [
            [foot, 0.0, -20.0],
            [foot + 80.0, 0.0, 20.0],
            [foot + 80.0, 0.0, -20.0],
        ],
        [
            [foot, 0.0, -20.0],
            [foot, 0.0, 20.0],
            [foot + 80.0, 0.0, 20.0],
        ],
    ])
    .unwrap();
    (world, foot)
}

/// Runs at 43 units a second off the plateau for `slices` 50 ms
/// slices: where the feet end, each landing, and whether every slice
/// kept close to the run's pace.
fn run(world: &CollisionWorld, slices: usize) -> (Vec3, Vec<Landing>, bool) {
    let mut state = AirborneController::default();
    let top = world
        .ground(Vec3::new(-1.0, 100.0, 0.0), 0.0, 200.0)
        .unwrap();
    let mut feet = Vec3::new(-1.0, top, 0.0);
    let (mut landings, mut full) = (Vec::new(), true);
    for _ in 0..slices {
        let before = feet;
        feet = state.step(
            world,
            feet,
            PROGRAM,
            MotionStep {
                horizontal: Vec3::X * 43.0 * 0.05,
                jump: false,
                seconds: 0.05,
                height: 6.0,
            },
        );
        // In the air the take-off speed carries on, less the air's 1% a
        // step, so a hop slows a little; it never stalls.
        full &= feet.x - before.x > 2.15 * 0.85 && feet.x - before.x < 2.15 + 0.01;
        landings.extend(state.take_landing());
    }
    (feet, landings, full)
}

#[test]
fn a_run_down_a_steep_face_keeps_its_pace_and_lands_on_the_face() {
    // A walking step keeps the feet on the floor only within the
    // programs' on-ground tolerance; past it they fall under gravity and
    // land on the face, as in both programs (R-s). A gentle face keeps
    // them on the ground; a steep one goes by falls that each land on
    // it; either way at the run's pace.
    let (gentle, gentle_foot) = face(40.0, 10.0);
    let (feet, landings, full) = run(&gentle, 40);
    assert!(full && feet.x < gentle_foot, "{feet:?}");
    assert!(landings.is_empty(), "{landings:?}");
    let (steep, foot) = face(60.0, 55.0);
    let (feet, landings, full) = run(&steep, 30);
    assert!(full, "slowed: {feet:?}");
    assert!(feet.x > foot && feet.y.abs() < 0.001, "{feet:?}");
    // Falls that land on the face, then at its foot, none of them
    // lethal by the programs' rule: under 9 + 1.5 + 2.5 units a step at
    // touchdown (sitting 6, T2).
    assert!(landings.len() >= 2, "{landings:?}");
    assert!(
        landings
            .iter()
            .all(|landing| landing.impact_speed * 0.05 < 13.0),
        "{landings:?}"
    );
}

#[test]
fn a_walk_off_a_cliff_still_falls_to_the_floor_below() {
    // A face at 89.9 degrees is a cliff: the feet leave it at once and
    // land at its foot.
    let (cliff, foot) = face(30.0, 89.9);
    let (feet, landings, full) = run(&cliff, 30);
    assert!(full && feet.x > foot && feet.y.abs() < 0.001, "{feet:?}");
    assert_eq!(landings.len(), 1, "{landings:?}");
    assert!(
        (landings[0].fall_distance - 30.0).abs() < 0.5,
        "{landings:?}"
    );
}

#[test]
fn feet_beside_a_step_within_the_reach_of_its_top_stand_on_it_and_past_it_fall() {
    // Floor at y 0, and a step 1.5 high for x >= 0. Feet beside it, below
    // its top by less than the body's reach (2 for these physics), whose
    // footprint takes in its top, stand on it at once, as the programs'
    // floor sweep from the origin meets it, rather than hang on its edge.
    let world = CollisionWorld::new([
        [[-20.0, 0.0, -20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, 20.0]],
        [[0.0, 1.5, -20.0], [20.0, 1.5, 20.0], [20.0, 1.5, -20.0]],
        [[0.0, 1.5, -20.0], [0.0, 1.5, 20.0], [20.0, 1.5, 20.0]],
        [[0.0, 0.0, -20.0], [0.0, 1.5, -20.0], [0.0, 1.5, 20.0]],
        [[0.0, 0.0, -20.0], [0.0, 1.5, 20.0], [0.0, 0.0, 20.0]],
    ])
    .unwrap();
    for (x, floor) in [(-0.1, 1.5), (-0.24, 1.5), (-0.35, 1.5), (-0.45, 0.0)] {
        let mut state = AirborneController::default();
        let mut position = Vec3::new(x, 1.0, 0.0);
        for _ in 0..100 {
            position = tick(&mut state, &world, position, false);
        }
        assert!(
            (position.y - floor).abs() < 0.001 && (position.x - x).abs() < 0.001,
            "{x}: {position:?}"
        );
        assert!(state.velocity().abs() < 0.001, "{x}: {}", state.velocity());
    }
}

#[test]
fn released_input_continues_falling_and_lands_without_crossing_floor() {
    let world = CollisionWorld::new(floor(0.0)).unwrap();
    let mut state = AirborneController::default();
    let mut position = Vec3::Y * 10.0;
    for _ in 0..80 {
        let next = tick(&mut state, &world, position, false);
        assert!(next.y <= position.y && next.y >= -0.001);
        position = next;
    }
    assert!(position.y.abs() < 0.001);
    assert_eq!(state.velocity(), 0.0);
    let landing = state.take_landing().unwrap();
    assert!((landing.fall_distance - 10.0).abs() < 0.001);
    // At the read step's speed, which the continuous fall's
    // sqrt(2gh) is above.
    let read = -read_fall(10.0, TICK) / STEP;
    assert!(
        (landing.impact_speed - read).abs() < 0.001,
        "{landing:?} against {read}"
    );
    assert!(landing.impact_speed < (2.0_f32 * 32.0 * 10.0).sqrt());
    assert!(state.take_landing().is_none());
    tick(&mut state, &world, position, false);
    assert!(state.take_landing().is_none());
}
#[test]
fn jump_has_an_apex_and_cannot_restart_in_midair() {
    let world = CollisionWorld::new(floor(0.0)).unwrap();
    let mut state = AirborneController::default();
    let mut position = tick(&mut state, &world, Vec3::ZERO, true);
    assert!(position.y > 0.0);
    let mut max_height = position.y;
    for _ in 0..40 {
        // Pressed all the way up. These physics count two units over a floor
        // as on it, so a press on the way down is a new jump.
        let rising = state.velocity() > 0.0;
        position = tick(&mut state, &world, position, rising);
        max_height = max_height.max(position.y);
    }
    // Stepped, 10 a second less 1.6 each 50 ms step: 0.42 + 0.34 + 0.26
    // + 0.18 + 0.10 + 0.02 units, under the continuous v²/2g of 1.5625.
    assert!((max_height - 1.32).abs() < 0.01, "{max_height}");
    assert!(position.y.abs() < 0.001);
    state.reset();
    assert!(state.take_landing().is_none());
}
#[test]
fn feet_just_under_the_ground_stand_on_it_instead_of_sinking() {
    let world = CollisionWorld::new(floor(0.0)).unwrap();
    let mut state = AirborneController::default();
    // As after a teleport whose height assumed a different feet offset.
    let stood = tick(&mut state, &world, Vec3::new(0.0, -0.3, 0.0), false);
    assert!(stood.y.abs() < 0.001, "{stood:?}");
    assert!(state.velocity().abs() < 0.001);
    assert!(state.take_landing().is_none());
    // Within the body's reach (2 for these physics) the floor is stood
    // on too, as the programs' floor sweep from the origin finds it.
    let mut state = AirborneController::default();
    let stood = tick(&mut state, &world, Vec3::new(0.0, -1.9, 0.0), false);
    assert!(stood.y.abs() < 0.001, "{stood:?}");
    // Deeper than it is inside the ground, not standing on it.
    let mut state = AirborneController::default();
    let deep = Vec3::new(0.0, -2.1, 0.0);
    assert!(tick(&mut state, &world, deep, false).y <= deep.y);
    // Under the reach's floor, a ceiling above the capsule does not keep
    // it down: the sweep starts under the ceiling. Past the reach, the
    // capsule's lift still asks for head room.
    let covered = CollisionWorld::new(floor(0.0).into_iter().chain(floor(6.7))).unwrap();
    let mut state = AirborneController::default();
    let stood = tick(&mut state, &covered, Vec3::new(0.0, -0.3, 0.0), false);
    assert!(stood.y.abs() < 0.001, "{stood:?}");
}

#[test]
fn low_ceiling_stops_ascent_then_gravity_returns_to_floor() {
    let world = CollisionWorld::new(floor(0.0).into_iter().chain(floor(7.5))).unwrap();
    let mut state = AirborneController::default();
    let mut position = Vec3::ZERO;
    for i in 0..50 {
        position = tick(&mut state, &world, position, i == 0);
        assert!(position.y < 0.7);
    }
    assert!(position.y.abs() < 0.001);
}

#[test]
fn the_air_slows_each_step_by_its_factor() {
    let world = CollisionWorld::new(floor(-1000.0)).unwrap();
    let step = |air_factor| {
        let mut state = AirborneController::default();
        let physics = VerticalPhysics {
            air_factor,
            frames_per_step: 1,
            ..PROVISIONAL_PHYSICS
        };
        let input = MotionStep {
            horizontal: Vec3::ZERO,
            jump: false,
            seconds: 0.05,
            height: 6.0,
        };
        let feet = state.step(&world, Vec3::ZERO, physics, input);
        state.step(&world, feet, physics, input);
        state.velocity()
    };
    // Two steps of 1.6 units a second each, all of it kept or 0.99 of
    // it after each step.
    assert!((step(1.0) + 3.2).abs() < 1e-4, "{}", step(1.0));
    let slowed = (-1.6 * 0.99 - 1.6) * 0.99;
    assert!((step(0.99) - slowed).abs() < 1e-4, "{}", step(0.99));
    // A factor that would add speed or stop it dead is refused.
    assert!(step(1.5).abs() < f32::EPSILON);
}

#[test]
fn walking_off_a_ledge_starts_falling_and_stalls_do_not_add_catch_up_time() {
    let world = CollisionWorld::new(floor(0.0)).unwrap();
    let physics = VerticalPhysics {
        gravity: 32.0,
        terminal_speed: 40.0,
        jump_speed: 10.0,
        air_factor: 1.0,
        frames_per_step: 1,
        ground_tolerance: crate::movement::MAX_GROUNDED_STEP,
        climb: crate::movement::MAX_GROUNDED_STEP,
        edge_climb: None,
        most_rise: None,
        airborne_clear: 0.0,
        steers_in_air: true,
    };
    let input = MotionStep {
        horizontal: Vec3::X * 0.6,
        jump: false,
        seconds: 0.05,
        height: 6.0,
    };
    let mut normal = AirborneController::default();
    let mut stalled = AirborneController::default();
    let start = Vec3::new(19.9, 0.0, 0.0);
    let stall = MotionStep {
        seconds: 5.0,
        ..input
    };
    // The step that walks off was on the ground where it started, so
    // it takes no gravity (the programs' on-ground test); the next falls.
    let off = normal.step(&world, start, physics, input);
    assert!(off.x > 20.4 && off.y.abs() < f32::EPSILON, "{off:?}");
    let next = normal.step(&world, off, physics, input);
    let late = stalled.step(&world, start, physics, stall);
    let late = stalled.step(&world, late, physics, stall);
    assert!(next.x > 20.4 && next.y < 0.0, "{next:?}");
    assert!(next.distance(late) < 0.0001);
    assert!(normal.velocity() < 0.0);
    let momentum = normal.velocity();
    assert_eq!(
        normal.step(
            &world,
            next,
            physics,
            MotionStep {
                seconds: f32::NAN,
                ..input
            }
        ),
        next
    );
    assert_eq!(normal.velocity(), momentum);
    for _ in 0..100 {
        normal.step(
            &world,
            Vec3::new(100.0, 100.0, 100.0),
            physics,
            MotionStep {
                horizontal: Vec3::ZERO,
                ..input
            },
        );
    }
    assert_eq!(normal.velocity(), -40.0);
    normal.reset();
    assert_eq!(normal.velocity(), 0.0);
}

/// The read step by hand (R-s): from standing at the top of a drop of
/// `height` onto a flat floor, a step whose feet, moved by its speed,
/// end within 0.5 + 0.001 of the floor is on the ground and takes no
/// gravity; any other takes 0.4 off the vertical speed a step and keeps
/// 0.99 of it; then the feet move by it, and the step that ends below
/// the floor lands, at that speed.
fn read_drop(height: f32) -> f32 {
    read_fall(height, PROGRAM)
}

/// The same by `physics`, in units a step.
fn read_fall(height: f32, physics: VerticalPhysics) -> f32 {
    let gravity = physics.gravity * STEP * STEP;
    let (mut z, mut vz) = (0.0_f32, 0.0_f32);
    loop {
        if z + vz <= -height + physics.ground_tolerance {
            return vz;
        }
        vz = (vz - gravity) * physics.air_factor;
        z += vz;
        if z < -height {
            return vz;
        }
    }
}

#[test]
fn a_drop_lands_at_the_read_steps_speed_and_costs_what_it_does() {
    for height in [50.0_f32, 100.0] {
        let world = CollisionWorld::new([
            [[-20.0, 0.0, -20.0], [0.0, 0.0, 20.0], [0.0, 0.0, -20.0]],
            [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [0.0, 0.0, 20.0]],
            [
                [0.0, -height, -20.0],
                [80.0, -height, 20.0],
                [80.0, -height, -20.0],
            ],
            [
                [0.0, -height, -20.0],
                [0.0, -height, 20.0],
                [80.0, -height, 20.0],
            ],
        ])
        .unwrap();
        let mut state = AirborneController::default();
        let mut feet = Vec3::new(-1.0, 0.0, 0.0);
        let mut landing = None;
        for _ in 0..200 {
            feet = state.step(
                &world,
                feet,
                PROGRAM,
                MotionStep {
                    horizontal: Vec3::X * 43.0 * 0.05,
                    jump: false,
                    seconds: 0.05,
                    height: 6.0,
                },
            );
            if let Some(found) = state.take_landing() {
                landing = Some(found);
                break;
            }
        }
        let landing = landing.expect("landed");
        let ours = landing.impact_speed * STEP;
        let read = -read_drop(height);
        assert!(
            (ours - read).abs() < 0.001,
            "{height}: {ours} against {read}"
        );
        assert!((feet.y + height).abs() < 0.001, "{feet:?}");
    }
}

#[test]
fn three_frames_a_step_fall_as_the_program_at_60_whatever_the_render_rate() {
    // The program's frame: a third of a step's gravity, then 0.99
    // (R49-24 b). Its speed after three frames is the step's.
    let physics = VerticalPhysics {
        frames_per_step: 3,
        ..PROGRAM
    };
    let (speed, moved) = frames(0.0, physics, false, super::STEP);
    let third = 160.0 * STEP / 3.0;
    let program = [1, 2, 3].map(|n| (1..=n).fold(0.0_f32, |speed, _| (speed - third) * 0.99));
    assert!((speed - program[2]).abs() < 1e-4, "{speed}");
    assert!(
        (moved - program.iter().sum::<f32>() / 3.0).abs() < 1e-4,
        "{moved}"
    );
    // The same drop lands at the same speed rendered at 30 or 144
    // frames a second: the steps come every 50 ms either way.
    let world = CollisionWorld::new(floor(-60.0)).unwrap();
    let land = |seconds: f32| {
        let mut state = AirborneController::default();
        let mut feet = Vec3::ZERO;
        for _ in 0..4000 {
            feet = state.step(
                &world,
                feet,
                physics,
                MotionStep {
                    horizontal: Vec3::ZERO,
                    jump: false,
                    seconds,
                    height: 6.0,
                },
            );
            if let Some(landing) = state.take_landing() {
                return landing.impact_speed;
            }
        }
        panic!("no landing at {seconds}");
    };
    let (slow, fast) = (land(1.0 / 30.0), land(1.0 / 144.0));
    assert!((slow - fast).abs() < 1e-3, "{slow} against {fast}");
    // Slower than at one frame a step, and under the frame's terminal.
    assert!(slow < 13.2 / STEP + 0.01, "{slow}");
}

#[test]
fn a_call_shorter_than_a_step_moves_only_across_and_the_step_comes_once_due() {
    let world = CollisionWorld::new(floor(-100.0)).unwrap();
    let mut state = AirborneController::default();
    let input = |seconds| MotionStep {
        horizontal: Vec3::ZERO,
        jump: false,
        seconds,
        height: 6.0,
    };
    // In the air at rest: 30 ms is under a step, so nothing falls yet.
    let feet = state.step(&world, Vec3::ZERO, PROGRAM, input(0.03));
    assert!(
        feet.y.abs() < f32::EPSILON && state.velocity() == 0.0,
        "{feet:?}"
    );
    // 30 ms more completes the step: one step's fall, 0.396 units.
    let feet = state.step(&world, feet, PROGRAM, input(0.03));
    assert!((feet.y + 0.396).abs() < 0.001, "{feet:?}");
    assert!((state.velocity() * STEP + 0.396).abs() < 0.001);
}

#[test]
fn in_the_air_the_take_off_speed_carries_on_and_input_no_longer_steers() {
    let world = CollisionWorld::new(floor(0.0)).unwrap();
    let mut state = AirborneController::default();
    let mut feet = Vec3::new(-15.0, 0.0, 0.0);
    let mut steps = 0_u8;
    let mut air = Vec::new();
    loop {
        steps += 1;
        // The run is along +x; after the take-off the keys turn to +z.
        let direction = if steps == 1 { Vec3::X } else { Vec3::Z };
        let before = feet;
        feet = state.step(
            &world,
            feet,
            PROGRAM,
            MotionStep {
                horizontal: direction * 43.0 * 0.05,
                jump: steps == 1,
                seconds: 0.05,
                height: 6.0,
            },
        );
        if state.velocity() == 0.0 {
            break;
        }
        if steps > 1 {
            air.push(feet - before);
        }
        assert!(steps < 100);
    }
    // Each step in the air keeps 0.99 of the last one's speed across,
    // all of it along +x, and nothing moves it along +z.
    assert!(air.len() > 5, "{air:?}");
    let mut last = 2.15;
    for moved in &air {
        assert!(moved.z.abs() < f32::EPSILON, "{air:?}");
        assert!((moved.x - last * 0.99).abs() < 0.001, "{air:?}");
        last = moved.x;
    }
}

#[test]
fn feet_put_under_a_face_within_the_bodys_reach_stand_on_it_and_climb_it() {
    // Live's look (11-01): a goto left the feet 2.9 under a 30° hillside,
    // and the run held there moved nothing. The program's floor sweep
    // starts at the origin, the stand height above the feet, so a floor
    // up to the body's reach above them is stood on at once (6.344).
    let height = 100.0_f32;
    let run = MotionStep {
        horizontal: -Vec3::X * 2.15,
        jump: false,
        seconds: 0.05,
        height: 6.0,
    };
    for (degrees, under) in [
        (30.0_f32, 2.9_f32),
        (40.0, 2.9),
        (50.0, 2.9),
        (50.0, 3.1),
        // A goto a unit above the face falls onto it and climbs on.
        (30.0, -1.0),
        (50.0, -1.0),
    ] {
        let (world, foot) = face(height, degrees);
        let slope = degrees.to_radians().tan();
        let surface = |x: f32| height - x.clamp(0.0, foot) * slope;
        let start = foot * 0.7;
        let mut state = AirborneController::default();
        let mut feet = Vec3::new(start, surface(start) - under, 0.0);
        let mut landings = Vec::new();
        for _ in 0..30 {
            feet = state.step(&world, feet, PROGRAM, run);
            landings.extend(state.take_landing());
        }
        let case = format!("{degrees}° from {under} under: {feet}");
        assert!(start - feet.x > 60.0, "{case}");
        assert!(feet.y >= surface(feet.x) - 0.01, "{case}");
        assert!(
            feet.y <= surface(feet.x - crate::movement::SUPPORT_SPREAD) + 0.6,
            "{case}"
        );
        assert!(
            landings
                .iter()
                .all(|landing| landing.impact_speed * STEP <= 2.5),
            "{case}: {landings:?}"
        );
    }
    // Deeper than the reach, the sweep starts under the face and meets
    // nothing: the feet are not put on it.
    let (world, foot) = face(height, 30.0);
    let start = foot * 0.7;
    let surface = height - start * 30.0_f32.to_radians().tan();
    let mut state = AirborneController::default();
    let mut feet = Vec3::new(start, surface - 3.5, 0.0);
    for _ in 0..10 {
        feet = state.step(&world, feet, PROGRAM, run);
    }
    assert!(feet.y <= surface - 3.5 + 0.001, "{feet}");
}

/// A ledge whose top is at y `top` for x >= 0, and a deep floor at y -50
/// under everything, so feet beside the ledge with its top in their
/// footprint have nothing under them but the deep floor.
fn ledge(top: f32) -> CollisionWorld {
    CollisionWorld::new([
        [[0.0, top, -20.0], [20.0, top, 20.0], [20.0, top, -20.0]],
        [[0.0, top, -20.0], [0.0, top, 20.0], [20.0, top, 20.0]],
        [
            [0.0, top - 10.0, -20.0],
            [0.0, top, -20.0],
            [0.0, top, 20.0],
        ],
        [
            [0.0, top - 10.0, -20.0],
            [0.0, top, 20.0],
            [0.0, top - 10.0, 20.0],
        ],
        [
            [-20.0, -50.0, -20.0],
            [20.0, -50.0, 20.0],
            [20.0, -50.0, -20.0],
        ],
        [
            [-20.0, -50.0, -20.0],
            [-20.0, -50.0, 20.0],
            [20.0, -50.0, 20.0],
        ],
    ])
    .unwrap()
}

#[test]
fn the_walks_edge_climb_leaves_the_floor_sweep_under_placed_and_falling_feet() {
    // The Titanium walk's climb onto an edge (6.482) reaches 5 over the
    // feet for a human, past the floor sweep's 3.375 (6.344). It is the
    // grounded walk's alone: feet a server put, or a fall carried, under
    // a floor stand on it only within the floor sweep's reach, exactly as
    // with no edge climb.
    let sweep = VerticalPhysics {
        climb: 3.375,
        ..PROGRAM
    };
    let raised = VerticalPhysics {
        edge_climb: Some(5.0),
        ..sweep
    };
    assert!((raised.reach() - 5.0).abs() < 0.001);
    let still = MotionStep {
        horizontal: Vec3::ZERO,
        jump: false,
        seconds: 0.05,
        height: 6.0,
    };
    for (under, stands) in [(3.0_f32, true), (4.5, false)] {
        for falling in [false, true] {
            let world = ledge(under);
            let run = |physics: VerticalPhysics| {
                let mut state = AirborneController::default();
                if falling {
                    state.velocity = -20.0;
                }
                let mut feet = Vec3::new(-0.2, 0.0, 0.0);
                let mut path = Vec::new();
                for _ in 0..10 {
                    feet = state.step(&world, feet, physics, still);
                    path.push(feet);
                }
                path
            };
            let case = format!("{under} under, falling {falling}");
            let path = run(raised);
            assert_eq!(path, run(sweep), "{case}");
            let feet = path[path.len() - 1];
            if stands {
                assert!((feet.y - under).abs() < 0.001, "{case}: {feet}");
            } else {
                assert!(feet.y < -0.5, "{case}: {feet}");
            }
        }
    }
}

#[test]
fn a_step_that_stands_up_under_a_steep_face_climbs_only_by_the_reach_left() {
    // Live's look (11-01, 85b9d33d): a goto 1 u over a 50° face left a
    // human's feet 2.75 under it, and every run and walk moved nothing.
    // The stand-up and the walk each took the whole 3.15, so the step
    // rose past the reach and the player's step threw it all away, the
    // stand-up too, every time. One step's rise from where it started
    // stays within the climb (6.344): the walk after a stand-up gets
    // what the lift left (6.366), and the next steps climb at pace.
    let height = 200.0_f32;
    for degrees in [40.0_f32, 50.0, 55.0, 60.0] {
        for pace in [1.6_f32, 0.64] {
            let (world, foot) = face(height, degrees);
            let slope = degrees.to_radians().tan();
            let surface = |x: f32| height - x.clamp(0.0, foot) * slope;
            let start = foot * 0.7;
            let mut feet = Vec3::new(start, surface(start) + 1.0 - 3.75, 0.0);
            let mut state = AirborneController::default();
            let step = MotionStep {
                horizontal: -Vec3::X * pace,
                jump: false,
                seconds: 0.05,
                height: 6.0,
            };
            let mut moved = Vec::new();
            for _ in 0..20 {
                let next = state.step(&world, feet, PROGRAM, step);
                let case = format!("{degrees}° at {pace}: {feet} to {next}");
                assert!(next.y - feet.y <= PROGRAM.climb + 0.001, "{case}");
                // On the face under the footprint, never under it.
                let under = surface(next.x + crate::movement::SUPPORT_SPREAD);
                assert!(next.y >= under - 0.01, "{case}");
                moved.push(feet.x - next.x);
                feet = next;
            }
            let case = format!("{degrees}° at {pace}: {moved:?}");
            // Every step moves, the first by what the stand-up left,
            // and from the third at pace where the reach allows it.
            assert!(moved.iter().all(|x| *x > 0.1), "{case}");
            if pace * slope <= PROGRAM.climb {
                assert!(
                    moved[2..].iter().all(|x| (x - pace).abs() < 0.001),
                    "{case}"
                );
            }
            assert!(
                state
                    .take_landing()
                    .is_none_or(|landing| landing.impact_speed * STEP <= 2.5),
                "{case}"
            );
        }
    }
}

#[test]
fn a_run_down_a_55_degree_face_lands_each_hop_at_the_read_steps_speed() {
    // The read step by hand on the floor this client stands on: the face
    // under the footprint's uphill edge (SUPPORT_SPREAD across). A step on
    // the ground (its feet, moved by its speed, within 0.501 of the floor
    // where they stand) takes no gravity and moves across at the run's
    // 2.15 a step; one in the air takes 0.4 off the vertical speed and
    // keeps 0.99 of it and of the speed across; the step that ends below
    // the floor lands at its speed.
    let (height, degrees) = (200.0_f32, 55.0_f32);
    let (world, foot) = face(height, degrees);
    let slope = degrees.to_radians().tan();
    let floor = |x: f32| {
        let under = |x: f32| (height - x.clamp(0.0, foot) * slope).max(0.0);
        under(x - crate::movement::SUPPORT_SPREAD)
    };
    let (mut x, mut z, mut vx, mut vz) = (-1.0_f32, height, 2.15_f32, 0.0_f32);
    let mut read = Vec::new();
    while x < foot - 5.0 {
        if z + vz <= floor(x) + 0.501 {
            vx = 2.15;
        } else {
            vz = (vz - 0.4) * 0.99;
            vx *= 0.99;
        }
        x += vx;
        z += vz;
        if z < floor(x) {
            read.push(-vz);
            (z, vz) = (floor(x), 0.0);
        }
    }
    let mut state = AirborneController::default();
    let mut feet = Vec3::new(-1.0, height, 0.0);
    let mut ours = Vec::new();
    let mut steps = 0;
    while feet.x < foot - 5.0 {
        steps += 1;
        assert!(
            steps <= 200,
            "the fixture's supported run stopped at {feet}"
        );
        feet = state.step(
            &world,
            feet,
            PROGRAM,
            MotionStep {
                horizontal: Vec3::X * 2.15,
                jump: false,
                seconds: 0.05,
                height: 6.0,
            },
        );
        ours.extend(
            state
                .take_landing()
                .map(|landing| landing.impact_speed * STEP),
        );
    }
    // Each hop that passes the 2.5 a step gate, hop for hop.
    let hurt = |speeds: &[f32]| {
        speeds
            .iter()
            .copied()
            .filter(|v| *v > 2.5)
            .collect::<Vec<_>>()
    };
    let (read, ours) = (hurt(&read), hurt(&ours));
    assert!(read.len() >= 3, "{read:?}");
    assert_eq!(read.len(), ours.len(), "{read:?} against {ours:?}");
    for (read, ours) in read.iter().zip(&ours) {
        assert!((read - ours).abs() < 0.01, "{read} against {ours}");
    }
}

#[test]
fn a_call_reports_the_height_of_the_step_it_completed() {
    let world = CollisionWorld::new(floor(0.0)).unwrap();
    let mut state = AirborneController::default();
    let (mut feet, mut reported, mut across_only) = (Vec3::ZERO, 0.0, 0);
    // Calls shorter than a step, as a running sample's pieces are.
    for call in 0..30 {
        let before = feet;
        feet = state.step(
            &world,
            feet,
            TICK,
            MotionStep {
                horizontal: Vec3::ZERO,
                jump: call == 0,
                seconds: 0.039,
                height: 6.0,
            },
        );
        if let Some(rise) = state.step_rise() {
            assert!((feet.y - before.y - rise).abs() < 1e-6);
            assert!(state.since_step() < 0.039, "the step fell inside this call");
            reported += rise;
        } else {
            assert_eq!(
                feet.y.to_bits(),
                before.y.to_bits(),
                "a call that completes no step moves only across"
            );
            across_only += 1;
        }
    }
    assert!(across_only > 3, "{across_only}");
    assert!(state.velocity().abs() < f32::EPSILON, "the jump has landed");
    assert!((feet.y - reported).abs() < 1e-4);
}

#[test]
fn a_jump_goes_from_a_little_over_the_floor() {
    let world = CollisionWorld::new(floor(0.0)).unwrap();
    let press = |state: &mut AirborneController, feet, jump| {
        let input = MotionStep {
            horizontal: Vec3::ZERO,
            jump,
            seconds: STEP,
            height: 6.0,
        };
        let can = state.can_launch(&world, feet, PROGRAM, 6.0);
        let next = state.step(&world, feet, PROGRAM, input);
        let launched = state.take_jump();
        assert_eq!(launched, jump && can, "{feet:?}");
        (next, launched)
    };
    // Off the floor by what a run downhill leaves under the feet.
    for (over, goes) in [(0.4, true), (0.9, true), (1.5, false)] {
        let mut state = AirborneController::default();
        let (_, launched) = press(&mut state, Vec3::Y * over, true);
        assert_eq!(launched, goes, "{over} over the floor");
    }
}

/// Falls `from` over the floor in calls of `seconds`, jump pressed on every
/// one of them if `pressed`: the landing, and whether the jump went from off
/// the floor.
fn harm(world: &CollisionWorld, from: f32, seconds: f32, pressed: bool) -> (Landing, bool) {
    let mut state = AirborneController::default();
    let mut feet = Vec3::Y * from;
    let mut off_the_floor = false;
    loop {
        let input = MotionStep {
            horizontal: Vec3::ZERO,
            jump: pressed && feet.y < from,
            seconds,
            height: 6.0,
        };
        let next = state.step(world, feet, PROGRAM, input);
        if state.take_jump() {
            assert!(feet.y <= crate::movement::MAX_GROUNDED_STEP, "{feet:?}");
            off_the_floor = feet.y > 0.1;
        }
        feet = next;
        if let Some(landing) = state.take_landing() {
            return (landing, off_the_floor);
        }
    }
}

/// Frames shorter than a program step carry no rise yet, and uphill the
/// ground is over the feet by then: neither ends the jump.
#[test]
fn a_jump_uphill_rises_whatever_part_of_a_step_it_starts_on() {
    for rise in [0.05_f32, 0.2, 0.5] {
        let at = |x: f32, z: f32| [x, rise * x, z];
        let slope = [
            [at(-50.0, -50.0), at(-50.0, 50.0), at(50.0, 50.0)],
            [at(-50.0, -50.0), at(50.0, 50.0), at(50.0, -50.0)],
        ];
        let world = CollisionWorld::new(slope)
            .unwrap()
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
        for (walked, seconds) in (5..20)
            .flat_map(|walked| [0.004, 0.007, 0.0167, 0.033, STEP].map(|seconds| (walked, seconds)))
        {
            let mut state = AirborneController::default();
            let mut feet = Vec3::ZERO;
            let mut most = 0.0_f32;
            for frame in 0..walked + 200 {
                let input = MotionStep {
                    horizontal: Vec3::X * 12.0 * seconds,
                    jump: frame == walked,
                    seconds,
                    height: 6.0,
                };
                feet = state.step(&world, feet, PROGRAM, input);
                assert_eq!(state.take_jump(), frame == walked);
                most = most.max(feet.y - rise * feet.x);
                if frame > walked && most > 2.0 {
                    break;
                }
            }
            assert!(most > 2.0, "{rise} {walked} {seconds}: {most}");
        }
    }
}

#[test]
fn a_jump_at_the_end_of_a_fall_leaves_its_harm_as_it_was() {
    let plain = CollisionWorld::new(floor(0.0)).unwrap();
    let sphere = plain
        .clone()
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
    assert!(sphere.body.coupled().is_some() && plain.body.coupled().is_none());
    for world in [&plain, &sphere] {
        let mut off_the_floor = 0;
        for from in 80..160_u8 {
            let from = f32::from(from) / 2.0;
            for seconds in [STEP, 0.0167, 0.007] {
                let (fall, _) = harm(world, from, seconds, false);
                let (jumped, off) = harm(world, from, seconds, true);
                off_the_floor += u16::from(off);
                let note = format!("{from} in {seconds} s: {fall:?}, {jumped:?}");
                assert!(
                    (fall.fall_distance - jumped.fall_distance).abs() < 0.01,
                    "{note}"
                );
                assert!(
                    (fall.impact_speed - jumped.impact_speed).abs() < 0.01,
                    "{note}"
                );
            }
        }
        assert!(off_the_floor > 10, "{off_the_floor}");
    }
}
