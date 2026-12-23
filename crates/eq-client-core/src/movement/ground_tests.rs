use super::*;
use crate::movement::Liquids;

struct Dry;
impl Liquids for Dry {
    fn liquid_at(&self, _: Vec3) -> Option<Liquid> {
        None
    }
    fn passes_through(&self, _: Vec3, _: Vec3, _: Liquid) -> bool {
        false
    }
    fn segment_known(&self, _: Vec3, _: Vec3) -> bool {
        true
    }
    fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn Liquids>> {
        Some(Box::new(Self))
    }
}
fn terrain() -> Vec<[[f32; 3]; 3]> {
    vec![
        [
            [-2000., 0., -2000.],
            [-2000., 0., 2000.],
            [2000., 0., -2000.],
        ],
        [[2000., 0., -2000.], [-2000., 0., 2000.], [2000., 0., 2000.]],
    ]
}
fn world() -> CollisionWorld {
    CollisionWorld::new(terrain()).unwrap().with_liquids(Dry)
}

#[test]
fn ordinary_carrier_handover_uses_the_existing_raised_floor_once() {
    use crate::movement::{CollisionMesh, PROVISIONAL_PHYSICS};
    use std::sync::Arc;
    let mut world = world();
    let deck = terrain()
        .into_iter()
        .map(|triangle| triangle.map(|point| [point[0], 2.25, point[2]]));
    world.set_spawn_obstacles(vec![(172, Arc::new(CollisionMesh::new(deck).unwrap()))]);
    let physics = VerticalPhysics {
        climb: 3.75,
        edge_climb: Some(5.),
        ..PROVISIONAL_PHYSICS
    };
    let frame = Duration::from_nanos(16_666_667);
    let motion = GroundMotion::new(Vec3::ZERO).unwrap();
    assert_eq!(world.support(motion.feet()), Some(0.));
    assert!(
        motion
            .frame_with_physics(&world, 6., Push::lengthwise(Vec3::X * 6.), frame, physics)
            .is_none()
    );
    let ordinary = motion
        .ordinary_frame_with_physics(&world, 6., Push::lengthwise(Vec3::X * 6.), frame, physics)
        .expect("ordinary raised-floor recovery uses the same collision owner");
    assert!((ordinary.feet().y - 2.25).abs() < 0.000_01);
    assert!((ordinary.velocity().x - 2.25).abs() < 0.000_01);
    assert!((ordinary.feet().x - 2.25 / 60.).abs() < 0.000_01);
    let airborne = GroundMotion::new(Vec3::Y * 10.).unwrap();
    assert!(
        airborne
            .ordinary_frame_with_physics(&world, 6., Push::lengthwise(Vec3::X * 6.), frame, physics)
            .is_none()
    );
}

#[test]
fn ordinary_carrier_handover_can_begin_at_the_native_lookahead_boundary() {
    use crate::movement::{CollisionMesh, PROVISIONAL_PHYSICS};
    use std::sync::Arc;
    let mut world = world().with_titanium_walking(3.75);
    let deck = [
        [[43.5, 2.25, -10.], [43.5, 2.25, 10.], [70., 2.25, -10.]],
        [[70., 2.25, -10.], [43.5, 2.25, 10.], [70., 2.25, 10.]],
    ];
    world.set_spawn_obstacles(vec![(172, Arc::new(CollisionMesh::new(deck).unwrap()))]);
    let physics = VerticalPhysics {
        climb: 3.75,
        edge_climb: Some(5.),
        ..PROVISIONAL_PHYSICS
    };
    let frame = Duration::from_nanos(16_666_667);
    let mut motion = GroundMotion::new(Vec3::ZERO).unwrap();
    for _ in 0..100 {
        if let Some(next) = motion.frame_with_physics(
            &world,
            6.,
            Push::lengthwise(Vec3::X * 29.866_667),
            frame,
            physics,
        ) {
            motion = next;
        } else {
            let ordinary = motion
                .ordinary_frame_with_physics(
                    &world,
                    6.,
                    Push::lengthwise(Vec3::X * 29.866_667),
                    frame,
                    physics,
                )
                .expect("ordinary physics retains the genuinely unconsumed frame");
            assert!(ordinary.feet().x > motion.feet().x);
            assert_eq!(
                world.ground_spawn(ordinary.feet(), physics.reach(), MAX_GROUNDED_STEP),
                None
            );
            assert_eq!(
                world.ground_frame_carrier(ordinary.feet(), physics.reach()),
                Some(172)
            );
            return;
        }
    }
    panic!("fixture never reached the carrier boundary");
}

fn rolling_world() -> CollisionWorld {
    let mut triangles = Vec::new();
    let profile = [(-100., 0.), (1., 0.), (5., 1.), (9., 0.), (100., 0.)];
    for pair in profile.windows(2) {
        let [(a, ay), (b, by)] = [pair[0], pair[1]];
        triangles.extend([
            [[a, ay, -10.], [a, ay, 10.], [b, by, -10.]],
            [[b, by, -10.], [a, ay, 10.], [b, by, 10.]],
        ]);
    }
    CollisionWorld::new(triangles).unwrap().with_liquids(Dry)
}

#[test]
fn native_ground_walkable_slopes_retain_velocity_and_the_ordinary_collision_owner() {
    let world = rolling_world();
    for fps in [20_u32, 60, 144] {
        let dt = Duration::from_secs_f64(1. / f64::from(fps));
        let mut motion = GroundMotion::new(Vec3::ZERO).unwrap();
        let mut peak = 0_f32;
        for _ in 0..fps * 3 {
            let before = motion;
            motion = next(motion, &world, 6., true, dt);
            let ordinary = world.step(before.feet(), motion.velocity() * dt.as_secs_f32(), 6.);
            assert!(motion.feet().distance(ordinary) < 0.000_01);
            assert!(motion.velocity().length() <= 6.);
            assert!(world.support(motion.feet()).is_some());
            peak = peak.max(motion.feet().y);
        }
        assert!(peak > 0.99, "the fixture did not cross the hill");
        assert!(motion.feet().x > 17.4);
        assert!(motion.feet().y.abs() < 0.000_01);
        assert!(motion.velocity().x > 5.99);
    }
}

#[test]
fn native_ground_wider_floor_search_cannot_acquire_an_airborne_body() {
    let world = rolling_world();
    for height in [0.06, 0.5, 1.9] {
        let airborne = GroundMotion::new(Vec3::new(0., height, 0.)).unwrap();
        assert!(
            airborne
                .frame(
                    &world,
                    6.,
                    Push::lengthwise(Vec3::X * 6.),
                    Duration::from_millis(17)
                )
                .is_none(),
            "broad slope probes snapped an unsupported body to the floor"
        );
        assert_eq!(airborne.feet().y, height);
    }
}
fn next(
    motion: GroundMotion,
    world: &CollisionWorld,
    speed: f32,
    held: bool,
    dt: Duration,
) -> GroundMotion {
    let push = if held {
        Push::lengthwise(Vec3::X * speed)
    } else {
        Push::NONE
    };
    motion
        .frame(world, 6., push, dt)
        .expect("qualified static dry frame")
}

#[test]
fn native_ground_release_removes_input_at_each_frame_and_never_drains_a_horizon() {
    let world = world();
    for fps in [20_u32, 60, 100, 144] {
        let dt = Duration::from_secs_f64(1. / f64::from(fps));
        for speed in [6., 29.866_667] {
            for hold in [1_u32, 2, 13] {
                let mut motion = GroundMotion::new(Vec3::ZERO).unwrap();
                for _ in 0..hold {
                    motion = next(motion, &world, speed, true, dt);
                }
                assert!(motion.feet().x > 0., "no prompt first step");
                let mut prior_step = f32::INFINITY;
                for _ in 0..30 {
                    let before = motion;
                    motion = next(motion, &world, speed, false, dt);
                    assert!(motion.velocity().length() <= before.velocity().length());
                    let step = motion.feet().x - before.feet().x;
                    assert!(
                        step <= prior_step + 0.000_01,
                        "release accelerated the shown step"
                    );
                    prior_step = step;
                }
                assert_eq!(motion.velocity(), Vec3::ZERO);
                let maximum = speed * (dt * hold).as_secs_f32();
                assert!(
                    motion.feet().x <= maximum + 0.001,
                    "invented future held time"
                );
                let stopped = motion.feet();
                for _ in 0..30 {
                    motion = next(motion, &world, speed, false, dt);
                }
                assert_eq!(
                    motion.feet(),
                    stopped,
                    "a hidden endpoint was drained after rest"
                );
            }
        }
    }
}

#[test]
fn native_ground_repress_retains_only_the_owned_velocity_and_actual_held_frames() {
    let world = world();
    let dt = Duration::from_secs_f64(1. / 60.);
    for gap in [1, 3, 12] {
        let mut motion = GroundMotion::new(Vec3::ZERO).unwrap();
        for _ in 0..6 {
            motion = next(motion, &world, 6., true, dt);
        }
        for _ in 0..gap {
            motion = next(motion, &world, 6., false, dt);
        }
        let velocity = motion.velocity();
        motion = next(motion, &world, 6., true, dt);
        assert!((motion.velocity() - (velocity * 0.625 + Vec3::X * 2.25)).length() < 0.000_01);
        for _ in 0..6 {
            motion = next(motion, &world, 6., true, dt);
        }
        for _ in 0..30 {
            motion = next(motion, &world, 6., false, dt);
        }
        assert!(motion.feet().x <= 6. * (dt * 13).as_secs_f32() + 0.001);
        assert_eq!(motion.velocity(), Vec3::ZERO);
    }
}

#[test]
fn native_ground_ten_seconds_matches_the_unfitted_native_whole_ms_reference() {
    let world = world();
    for fps in [20_u32, 60, 100, 144] {
        let dt = Duration::from_secs_f64(1. / f64::from(fps));
        let frames = fps * 10;
        let speed = 29.866_667;
        let mut motion = GroundMotion::new(Vec3::ZERO).unwrap();
        let (mut native_velocity, mut native_position) = (0_f64, 0_f64);
        // Phase 0.5 ms gives the read's first 60 Hz frame its 17 ms. The
        // coefficient/clock choice is fixed before either outcome is measured.
        let mut last_ms = 0;
        for frame in 1..=frames {
            motion = next(motion, &world, speed, true, dt);
            let ms = (frame * 1000 + fps / 2) / fps;
            native_velocity = native_velocity * 0.625 + 0.8 * 0.7;
            native_position += native_velocity * (0.02 * f64::from(ms - last_ms)).min(3.);
            last_ms = ms;
        }
        let actual = f64::from(motion.feet().x);
        assert!(
            (actual - native_position).abs() / native_position < 0.04,
            "{fps}: native={native_position} current={actual}"
        );
        assert!(motion.velocity().length() <= speed);
        // An independent closed form also protects the precise-frame path
        // from losing a fraction on every collision-coordinate conversion.
        let n = f64::from(frames);
        let expected =
            f64::from(speed) * dt.as_secs_f64() * (n - 0.625 * (1. - 0.625_f64.powf(n)) / 0.375);
        assert!((actual - expected).abs() < 0.01);
    }
}

#[test]
fn native_ground_collision_uses_the_existing_sweep_and_never_crosses_the_wall() {
    let mut triangles = terrain();
    triangles.extend([
        [[3., 0., -10.], [3., 0., 10.], [3., 10., -10.]],
        [[3., 10., -10.], [3., 0., 10.], [3., 10., 10.]],
    ]);
    let world = CollisionWorld::new(triangles).unwrap().with_liquids(Dry);
    let dt = Duration::from_secs_f64(1. / 60.);
    let mut motion = GroundMotion::new(Vec3::ZERO).unwrap();
    for _ in 0..120 {
        motion = next(motion, &world, 6., true, dt);
        assert!(motion.feet().x < 2.58);
    }
    let at_wall = motion.feet();
    for _ in 0..30 {
        let before = motion.feet();
        motion = next(motion, &world, 6., false, dt);
        let ordinary = world.step(before, motion.velocity() * dt.as_secs_f32(), 6.);
        assert!(
            motion.feet().distance(ordinary) < 0.000_01,
            "native endpoint diverged from its collision owner"
        );
        assert!(motion.feet().x < 2.58);
    }
    // The ordinary sweep can approach its wall clearance differently as the
    // decaying stride gets shorter. Do not replace it with a new sticky-wall
    // rule or infer owned velocity from that resolved displacement.
    println!(
        "native ground wall: held_x={} stopped_x={} approach={}",
        at_wall.x,
        motion.feet().x,
        motion.feet().distance(at_wall)
    );
    assert_eq!(motion.velocity(), Vec3::ZERO);
}

#[test]
fn native_ground_edge_and_invalid_input_decline_without_state_change() {
    let plain = world();
    let initial = GroundMotion::new(Vec3::ZERO).unwrap();
    let dt = Duration::from_secs_f64(1. / 60.);
    for speed in [f32::NAN, f32::INFINITY] {
        for push in [Push::lengthwise, Push::sideways] {
            let push = push(Vec3::X * speed);
            assert!(initial.frame(&plain, 6., push, dt).is_none());
        }
    }
    let edge = GroundMotion::new(Vec3::new(1999.59, 0., 0.)).unwrap();
    assert!(
        edge.frame(
            &plain,
            6.,
            Push::lengthwise(Vec3::X * 29.866_667),
            Duration::from_millis(50)
        )
        .is_none()
    );
    assert_eq!(initial.feet(), Vec3::ZERO);
    assert_eq!(initial.velocity(), Vec3::ZERO);
}

#[test]
fn native_ground_frame_cap_and_zero_input_do_not_invent_subframe_holds() {
    let world = world();
    let initial = GroundMotion::new(Vec3::ZERO).unwrap();
    let stopped = next(initial, &world, 6., false, Duration::from_secs(1));
    assert_eq!(stopped.feet(), initial.feet());
    let capped = next(initial, &world, 6., true, Duration::from_secs(1));
    let regular = next(initial, &world, 6., true, Duration::from_millis(150));
    assert_eq!(capped.feet(), regular.feet());
    assert_eq!(capped.velocity(), regular.velocity());
}

#[test]
fn native_ground_dry_endpoints_do_not_prove_a_dry_path_between_them() {
    struct ThinWater;
    impl Liquids for ThinWater {
        fn liquid_at(&self, point: Vec3) -> Option<Liquid> {
            (point.x > 0.02 && point.x < 0.03).then_some(Liquid::Water)
        }
        fn passes_through(&self, from: Vec3, to: Vec3, liquid: Liquid) -> bool {
            liquid == Liquid::Water && from.x.min(to.x) < 0.03 && from.x.max(to.x) > 0.02
        }
        fn segment_known(&self, _: Vec3, _: Vec3) -> bool {
            true
        }
        fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn Liquids>> {
            Some(Box::new(Self))
        }
    }
    let world = CollisionWorld::new(terrain())
        .unwrap()
        .with_liquids(ThinWater);
    let initial = GroundMotion::new(Vec3::ZERO).unwrap();
    assert!(
        initial
            .frame(
                &world,
                6.,
                Push::lengthwise(Vec3::X * 6.),
                Duration::from_secs_f64(1. / 60.)
            )
            .is_none()
    );
    assert_eq!(initial.feet(), Vec3::ZERO);
}

/// Water or lava between two heights, everywhere or only in a curtain the
/// first step passes through.
#[derive(Clone, Copy, Debug)]
struct Band {
    from: f32,
    to: f32,
    liquid: Liquid,
    curtain: bool,
}
impl Liquids for Band {
    fn liquid_at(&self, point: Vec3) -> Option<Liquid> {
        ((self.from..self.to).contains(&point.y)
            && (!self.curtain || (0.02..0.03).contains(&point.x)))
        .then_some(self.liquid)
    }
    fn passes_through(&self, from: Vec3, to: Vec3, liquid: Liquid) -> bool {
        liquid == self.liquid
            && from.y.min(to.y) < self.to
            && from.y.max(to.y) >= self.from
            && (!self.curtain || from.x.min(to.x) < 0.03 && from.x.max(to.x) > 0.02)
    }
    fn segment_known(&self, _: Vec3, _: Vec3) -> bool {
        true
    }
    fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn Liquids>> {
        Some(Box::new(*self))
    }
}

/// A body steps on the ground only where all of it is dry. Its soles alone
/// say too little: they may stand in the corner of a step, in no region, with
/// the water higher up.
#[test]
fn water_or_lava_at_the_soles_the_middle_or_the_head_keeps_a_ground_frame_out() {
    let initial = GroundMotion::new(Vec3::ZERO).unwrap();
    for (part, from, dry) in [
        ("soles", 0., false),
        ("middle", 2.9, false),
        ("head", 5.9, false),
        ("above the head", 6.1, true),
    ] {
        for liquid in [Liquid::Water, Liquid::Lava] {
            for curtain in [false, true] {
                let band = Band {
                    from,
                    to: from + 0.2,
                    liquid,
                    curtain,
                };
                let world = CollisionWorld::new(terrain()).unwrap().with_liquids(band);
                let stepped = initial.frame(
                    &world,
                    6.,
                    Push::lengthwise(Vec3::X * 6.),
                    Duration::from_secs_f64(1. / 60.),
                );
                assert_eq!(stepped.is_some(), dry, "{part}: {band:?}");
            }
        }
    }
}

#[test]
fn an_idle_body_on_a_static_slope_settles_once_and_follows_a_changed_support() {
    use crate::movement::PROVISIONAL_PHYSICS;

    let slope = |rise: f32| {
        let faces = [
            [
                [-180., -3.1, -120.],
                [-180., 2.25, 120.],
                [180., 11.83, -120.],
            ],
            [
                [180., 11.83, -120.],
                [-180., 2.25, 120.],
                [180., 17.18, 120.],
            ],
        ];
        CollisionWorld::new(faces.map(|face| face.map(|[x, y, z]| [x, y + rise, z])))
            .unwrap()
            .with_liquids(Dry)
    };
    let world = slope(0.);
    let raised = slope(0.018);
    let idle = |body: GroundMotion, scene: &CollisionWorld| {
        body.frame_with_physics(
            scene,
            6.,
            Push::NONE,
            Duration::from_millis(16),
            PROVISIONAL_PHYSICS,
        )
        .unwrap()
    };
    for x in [-66.29, -58.41, -19.32, 27.39, 35.93] {
        let point = Vec3::new(x, 6., -46.7);
        let floor = world.support_height(point, 20., 20.).unwrap();
        let motion = GroundMotion::new(point.with_y(floor + 0.02)).unwrap();
        let settled = idle(motion, &world);
        assert!(settled.feet().y < motion.feet().y);
        let mut current = settled;
        for _ in 0..64 {
            current = idle(current, &world);
            assert_eq!(current.feet(), settled.feet());
        }
        let lifted = idle(current, &raised);
        assert!(lifted.feet().y > settled.feet().y + 0.017);
        assert_eq!(idle(lifted, &raised).feet(), lifted.feet());
    }
}
