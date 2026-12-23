use super::*;

fn close(actual: Vec3, expected: Vec3) {
    assert!(
        actual.distance(expected) < 0.00001,
        "{actual:?} != {expected:?}"
    );
}

#[test]
fn walls_at_thirty_forty_five_and_sixty_degrees_keep_projected_remaining_length() {
    for degrees in [30.0_f32, 45.0, 60.0] {
        let angle = degrees.to_radians();
        let delta = Vec3::new(angle.cos(), 0.0, angle.sin()) * 10.0;
        let actual = tangent(
            delta,
            Hit {
                ladder: false,
                fraction: 0.25,
                outward: Vec3::NEG_X,
            },
        )
        .unwrap();
        assert!((actual.length() - angle.sin() * 7.5).abs() < 0.00001);
        assert!(actual.x < 0.0 && actual.z > 0.0);
        assert!(actual.y.abs() < f32::EPSILON);
    }
}

#[test]
fn vertical_edge_response_keeps_the_three_dimensional_tangent() {
    let normal = Vec3::new(-0.6, 0.8, 0.0);
    let result = tangent(
        Vec3::X * 10.0,
        Hit {
            ladder: false,
            fraction: 0.5,
            outward: normal,
        },
    )
    .unwrap();
    assert!(result.y > 0.0);
    assert!((result.length() - 4.0).abs() < 0.00001);
}

#[test]
fn exact_initial_contact_threshold_skips_the_direction_adjustment() {
    let ordinary = tangent(
        Vec3::new(1.0, 0.0, 1.0),
        Hit {
            ladder: false,
            fraction: 0.001,
            outward: Vec3::NEG_X,
        },
    )
    .unwrap()
    .normalize();
    let below = tangent(
        Vec3::new(1.0, 0.0, 1.0),
        Hit {
            ladder: false,
            fraction: 0.001_f32.next_down(),
            outward: Vec3::NEG_X,
        },
    )
    .unwrap()
    .normalize();
    let above = tangent(
        Vec3::new(1.0, 0.0, 1.0),
        Hit {
            ladder: false,
            fraction: 0.001_f32.next_up(),
            outward: Vec3::NEG_X,
        },
    )
    .unwrap()
    .normalize();
    close(ordinary, above);
    assert!(ordinary.distance(below) > 0.5);
}

#[test]
fn no_tangent_stops_and_a_positive_remainder_uses_its_own_minimum() {
    assert!(
        tangent(
            Vec3::X,
            Hit {
                ladder: false,
                fraction: 0.5,
                outward: Vec3::NEG_X
            }
        )
        .is_none()
    );
    let result = tangent(
        Vec3::new(1.0, 0.0, 1.0),
        Hit {
            ladder: false,
            fraction: 1.0,
            outward: Vec3::NEG_X,
        },
    )
    .unwrap();
    assert!((result.length() - 0.0001).abs() < 1e-9);
}

#[test]
fn a_wall_met_twice_ends_the_step_and_the_retry_starts_at_the_original_origin() {
    let start = Vec3::new(2.0, 3.0, 4.0);
    let delta = Vec3::new(10.0, 0.0, 10.0);
    let mut calls = Vec::new();
    let result = resolve(start, delta, |from, step| {
        calls.push((from, step));
        Ok(Some(Hit {
            ladder: false,
            fraction: if calls.len() == 1 { 0.4 } else { 0.5 },
            outward: Vec3::NEG_X,
        }))
    })
    .unwrap();
    assert!(calls[..2].iter().all(|(from, _)| *from == start));
    let held = reached(start, calls[1].1, 0.5);
    // What goes on from there is a way along the wall, not into it.
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[2].0, held);
    assert!(calls[2].1.x < 0.0);
    close(result, reached(held, calls[2].1, 0.5));
    assert!(result.z < start.z + delta.z);
}

#[test]
fn a_step_into_a_corner_goes_on_along_the_edge_the_two_faces_share() {
    // Down, and into walls to the east and to the north. A touch nearer than
    // 0.001 has a push-off of its own.
    let down = 1.0;
    let mut calls = 0;
    let result = resolve(Vec3::ZERO, Vec3::new(2.0, -down, 1.0), |_, _| {
        calls += 1;
        Ok(match calls {
            1 => Some(Hit {
                fraction: 0.01,
                outward: Vec3::NEG_X,
                ladder: false,
            }),
            2 => Some(Hit {
                fraction: 0.01,
                outward: Vec3::NEG_Z,
                ladder: false,
            }),
            _ => None,
        })
    })
    .unwrap();
    assert_eq!(calls, 3);
    assert!((result.y + down).abs() < 0.04, "{result:?}");
    assert!(result.x.abs() < 0.05 && result.z.abs() < 0.05, "{result:?}");
}

#[test]
fn clear_and_tiny_segments_keep_the_distinct_position_retreat() {
    close(
        resolve(Vec3::ZERO, Vec3::X * 10.0, |_, _| Ok(None)).unwrap(),
        Vec3::X * 9.999,
    );
    close(
        resolve(Vec3::ZERO, Vec3::X * 0.0005, |_, _| Ok(None)).unwrap(),
        Vec3::ZERO,
    );
    close(
        resolve(Vec3::ZERO, Vec3::ZERO, |_, _| panic!("zero must not cast")).unwrap(),
        Vec3::ZERO,
    );
    assert!(resolve(Vec3::ZERO, Vec3::X, |_, _| Err(())).is_none());
}

fn plane() -> CollisionWorld {
    CollisionWorld::new([
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, 20.0]],
        [[-20.0, 0.0, -20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
    ])
    .unwrap()
}

#[test]
fn candidate_floor_uses_the_separate_small_sphere_and_distinct_bias() {
    let world = plane();
    for stand in [0.0, 1.0, 3.75, 12.0] {
        let floor = world.body_candidate_floor(Vec3::Y * 10.0, stand).unwrap();
        assert!((floor - 0.002).abs() < 0.00001, "{stand}: {floor}");
    }
    assert!(
        world
            .body_candidate_floor(Vec3::splat(f32::NAN), 3.0)
            .is_none()
    );
    assert!(world.body_candidate_floor(Vec3::Y, -1.0).is_none());
    assert!(world.body_segment(Vec3::ZERO, Vec3::X, 7.5).is_none());
}

#[test]
fn floor_probe_width_scales_with_standing_reference_not_body_radius() {
    let ledge = CollisionWorld::new([
        [[0.0, 0.0, -20.0], [0.0, 0.0, 20.0], [20.0, 0.0, 20.0]],
        [[0.0, 0.0, -20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
    ])
    .unwrap();
    let origin = Vec3::new(-0.25, 10.0, 0.0);
    assert!(ledge.body_candidate_floor(origin, 1.0).is_none());
    assert!(ledge.body_candidate_floor(origin, 10.0).is_some());
    let huge_body = ledge
        .clone()
        .with_body_sphere(super::super::BodySphere::new(9.0, 3.75, 9.0));
    assert_eq!(huge_body.body_candidate_floor(origin, 1.0), None);
    assert_eq!(
        huge_body.body_candidate_floor(origin, 10.0),
        ledge.body_candidate_floor(origin, 10.0)
    );
    assert!(
        ledge
            .body_candidate_floor(Vec3::new(-100.0, 10.0, 0.0), 10.0)
            .is_none()
    );
}

fn body_world(triangles: Vec<[[f32; 3]; 3]>) -> CollisionWorld {
    let radius = 2.0;
    CollisionWorld::new(triangles)
        .unwrap()
        .with_body_sphere(super::super::BodySphere::new(radius, 3.0, 2.0))
        .with_body_room(
            HeadroomProbe {
                floor_radius: 0.3,
                ceiling_radius: radius,
                floor_bias: 0.001,
                floor_offset: 0.0,
                retreat: 0.001,
                permits_missing_floor: false,
                permits_missing_ceiling: true,
            },
            6.0,
            0.5,
        )
}

fn plane_at(y: f32, start: f32) -> Vec<[[f32; 3]; 3]> {
    vec![
        [[start, y, -20.0], [start, y, 20.0], [30.0, y, 20.0]],
        [[start, y, -20.0], [30.0, y, 20.0], [30.0, y, -20.0]],
    ]
}

#[test]
fn resolved_wall_contact_does_not_borrow_an_elevated_floor() {
    let faces = plane_at(0.0, -20.0)
        .into_iter()
        .chain([
            [[10.0, 0.0, -20.0], [10.0, 30.0, 20.0], [10.0, 30.0, -20.0]],
            [[10.0, 0.0, -20.0], [10.0, 0.0, 20.0], [10.0, 30.0, 20.0]],
        ])
        .collect();
    let world = body_world(faces);
    let result = world.walk_with_guard(
        Vec3::ZERO,
        Vec3::X * 20.0,
        6.0,
        Support::Optional {
            climb: 100.0,
            drop: 0.0,
        },
        LiquidGuard::Lava,
    );
    assert!(result.x < 8.0 && result.x > 7.99, "{result:?}");
    assert!(result.y.abs() < f32::EPSILON, "{result:?}");
    let cached = world
        .body_move(
            Vec3::ZERO,
            Vec3::X * 20.0,
            6.0,
            Support::Optional {
                climb: 100.0,
                drop: 0.0,
            },
            LiquidGuard::Lava,
            false,
        )
        .unwrap_or_else(|_| panic!("dry fixture"));
    assert!(cached.refreshed && !cached.refused);
    assert!((cached.floor.unwrap() - 0.002).abs() < 0.00001);
}

#[test]
fn clear_body_crossing_refreshes_the_candidate_floor_without_a_fixed_climb() {
    let faces = plane_at(0.0, -20.0)
        .into_iter()
        .chain(plane_at(2.0, 10.0))
        .chain([
            [[10.0, 0.0, -20.0], [10.0, 2.0, -20.0], [10.0, 2.0, 20.0]],
            [[10.0, 0.0, -20.0], [10.0, 2.0, 20.0], [10.0, 0.0, 20.0]],
        ])
        .collect();
    let world = body_world(faces);
    let result = world.walk_with_guard(
        Vec3::X * 7.0,
        Vec3::X * 5.0,
        6.0,
        Support::Optional {
            climb: 0.0,
            drop: 0.0,
        },
        LiquidGuard::Lava,
    );
    assert!(result.x > 11.99, "{result:?}");
    assert!(
        result.y.abs() < f32::EPSILON,
        "body does not consume its new floor: {result:?}"
    );
    let cache = world
        .body_move(
            Vec3::X * 7.0,
            Vec3::X * 5.0,
            6.0,
            Support::Optional {
                climb: 0.0,
                drop: 0.0,
            },
            LiquidGuard::Lava,
            false,
        )
        .unwrap_or_else(|_| panic!("dry fixture"));
    assert!((cache.floor.unwrap() - 2.002).abs() < 0.00001);
}

#[test]
fn candidate_floor_and_ceiling_refusal_restores_the_whole_move() {
    let mut roof = plane_at(7.5, -20.0);
    for face in &mut roof {
        face.swap(1, 2);
    }
    let faces = plane_at(0.0, -20.0)
        .into_iter()
        .chain(plane_at(2.0, 10.0))
        .chain(roof)
        .collect();
    let world = body_world(faces);
    let start = Vec3::X * 7.0;
    let result = world.walk_with_guard(
        start,
        Vec3::X * 5.0,
        6.0,
        Support::Optional {
            climb: 100.0,
            drop: 100.0,
        },
        LiquidGuard::Lava,
    );
    assert_eq!(result, start);
}

fn raised_riser(height: f32, end: f32) -> CollisionWorld {
    let mut faces = plane_at(0.0, -20.0);
    faces.extend([
        [
            [10.0, height, -20.0],
            [10.0, height, 20.0],
            [end, height, 20.0],
        ],
        [
            [10.0, height, -20.0],
            [end, height, 20.0],
            [end, height, -20.0],
        ],
        [
            [10.0, 0.0, -20.0],
            [10.0, height, 20.0],
            [10.0, height, -20.0],
        ],
        [[10.0, 0.0, -20.0], [10.0, 0.0, 20.0], [10.0, height, 20.0]],
        [[end, 0.0, -20.0], [end, height, -20.0], [end, height, 20.0]],
        [[end, 0.0, -20.0], [end, height, 20.0], [end, 0.0, 20.0]],
    ]);
    CollisionWorld::new(faces)
        .unwrap()
        .with_body_sphere(super::super::BodySphere::new(6.0, 3.75, 6.0))
        .with_body_room(
            HeadroomProbe {
                floor_radius: 0.375,
                ceiling_radius: 6.0,
                floor_bias: 0.001,
                floor_offset: 0.0,
                retreat: 0.001,
                permits_missing_floor: false,
                permits_missing_ceiling: true,
            },
            7.5,
            0.5,
        )
}

#[test]
fn combined_controller_climbs_explicit_five_high_post_and_four_high_thin_rail() {
    use super::super::{AirborneController, MotionStep, PROVISIONAL_PHYSICS};
    for (height, end, stride, steps, reaches_top) in [
        (5.0, 16.0, 0.5, 60, true),
        (4.0, 10.2, 0.5, 60, false),
        (4.0, 10.2, 0.1, 300, true),
    ] {
        let world = raised_riser(height, end);
        let mut controller = AirborneController::default();
        let mut feet = Vec3::ZERO;
        let mut highest = feet.y;
        let mut highest_at = feet;
        let mut highest_from = feet;
        let physics = super::super::VerticalPhysics {
            ground_tolerance: 0.501,
            climb: 0.0,
            edge_climb: None,
            airborne_clear: 0.0,
            ..PROVISIONAL_PHYSICS
        };
        // Each sampling phase stays inside the same authored landing floor.
        for _ in 0..steps {
            let from = feet;
            feet = controller.step_into_water(
                &world,
                feet,
                physics,
                MotionStep {
                    horizontal: Vec3::X * stride,
                    jump: false,
                    seconds: 0.05,
                    height: 7.5,
                },
            );
            if feet.y > highest {
                highest = feet.y;
                highest_at = feet;
                highest_from = from;
            }
        }
        if reaches_top {
            assert!(
                highest >= height,
                "height={height}, stride={stride}, peak={highest}, at={highest_at:?}, from={highest_from:?}, end={feet:?}"
            );
        } else {
            // The original half-unit strides skip the .2-wide top. Its previous
            // floor probe meets the near edge, returning the small sphere's
            // bottom below that top; the next frame consumes exactly that cache.
            assert!(highest_from.x < 10.0 && highest_at.x > end);
            let sphere = world.body_sphere().unwrap();
            let floor = world
                .body_candidate_floor(
                    highest_from + Vec3::Y * (sphere.origin_height() + sphere.lift()),
                    sphere.origin_height(),
                )
                .unwrap();
            assert!(floor < height && floor > height - sphere.origin_height() * 0.1);
            // .001 is the separate body distance retreat, not a fitted epsilon.
            assert!(
                highest <= floor && highest >= floor - 0.001,
                "{highest} / {floor}"
            );
        }
        assert!(feet.x > 20.0, "height={height}, end={feet:?}");
        assert!(feet.y >= 0.0 && feet.y < 0.01, "{feet:?}");
    }
}

#[test]
fn high_face_remains_blocked_with_no_fixed_step_or_airborne_clearance() {
    use super::super::{AirborneController, MotionStep, PROVISIONAL_PHYSICS};
    let world = raised_riser(30.0, 16.0);
    let mut controller = AirborneController::default();
    let mut feet = Vec3::ZERO;
    for _ in 0..50 {
        feet = controller.step_into_water(
            &world,
            feet,
            PROVISIONAL_PHYSICS,
            MotionStep {
                horizontal: Vec3::X * 0.5,
                jump: false,
                seconds: 0.05,
                height: 7.5,
            },
        );
    }
    assert!(feet.x < 4.0 && feet.x > 3.9, "{feet:?}");
    assert!(feet.y < 0.01 && feet.y >= 0.0, "{feet:?}");
}

#[test]
fn falling_inside_support_band_keeps_descent_until_the_previous_floor_clamp() {
    use super::super::{AirborneController, MotionStep, PROVISIONAL_PHYSICS};
    let world = body_world(plane_at(0.0, -20.0));
    let mut controller = AirborneController::default();
    let physics = super::super::VerticalPhysics {
        gravity: 20.0,
        ground_tolerance: 0.0,
        ..PROVISIONAL_PHYSICS
    };
    let input = MotionStep {
        horizontal: Vec3::ZERO,
        jump: false,
        seconds: 0.05,
        height: 6.0,
    };
    let approaching = controller.step_into_water(&world, Vec3::Y * 0.1, physics, input);
    assert!((approaching.y - 0.051).abs() < 0.00001, "{approaching:?}");
    assert_eq!(controller.velocity().to_bits(), (-1.0_f32).to_bits());
    let landed = controller.step_into_water(&world, approaching, physics, input);
    assert!(
        (landed.y - 0.003).abs() < 0.00001,
        "{approaching:?} -> {landed:?}"
    );
    assert!(controller.velocity().abs() < f32::EPSILON);
    assert!(controller.take_landing().is_some());
}

#[test]
fn near_floor_rest_still_receives_gravity_before_the_cached_floor_clamp() {
    use super::super::{AirborneController, MotionStep, PROVISIONAL_PHYSICS};
    let world = body_world(plane_at(0.0, -20.0));
    let mut controller = AirborneController::default();
    let physics = super::super::VerticalPhysics {
        gravity: 20.0,
        ground_tolerance: 0.501,
        ..PROVISIONAL_PHYSICS
    };
    let input = MotionStep {
        horizontal: Vec3::ZERO,
        jump: false,
        seconds: 0.05,
        height: 6.0,
    };
    let mut feet = controller.step_into_water(&world, Vec3::Y * 0.2, physics, input);
    assert!((feet.y - 0.151).abs() < 0.00001, "{feet:?}");
    assert_eq!(controller.velocity().to_bits(), (-1.0_f32).to_bits());
    for _ in 0..10 {
        feet = controller.step_into_water(&world, feet, physics, input);
    }
    assert!((feet.y - 0.003).abs() < 0.00001, "{feet:?}");
    assert!(controller.velocity().abs() < f32::EPSILON);
}

#[test]
fn body_ceiling_contact_does_not_cancel_fall_in_the_near_floor_band() {
    use super::super::{AirborneController, MotionStep, PROVISIONAL_PHYSICS};
    let mut roof = plane_at(7.4, -20.0);
    for face in &mut roof {
        face.swap(1, 2);
    }
    let world = body_world(plane_at(0.0, -20.0).into_iter().chain(roof).collect());
    let mut controller = AirborneController::default();
    let physics = super::super::VerticalPhysics {
        ground_tolerance: 0.501,
        ..PROVISIONAL_PHYSICS
    };
    let input = MotionStep {
        horizontal: Vec3::ZERO,
        jump: true,
        seconds: 0.05,
        height: 6.0,
    };
    let mut feet = controller.step_into_water(&world, Vec3::ZERO, physics, input);
    assert!(controller.take_jump());
    // An unblocked first jump travels .42; this body's top meets the roof at .4.
    assert!(feet.y > 0.0 && feet.y < 0.4, "{feet:?}");
    // Touching the roof keeps the rise; the next move goes nowhere and ends it
    // (0x48b3cd).
    assert!(controller.velocity() > 0.0);
    for step in 0..30 {
        feet = controller.step_into_water(
            &world,
            feet,
            physics,
            MotionStep {
                jump: false,
                ..input
            },
        );
        assert!(controller.velocity() <= 0.0, "step {step}");
    }
    assert!((feet.y - 0.003).abs() < 0.00001, "{feet:?}");
    assert!(controller.take_landing().is_some());
}

#[test]
fn combined_jump_hits_the_same_body_sphere_then_falls_and_lands() {
    use super::super::{AirborneController, MotionStep, PROVISIONAL_PHYSICS};
    let mut roof = plane_at(10.0, -20.0);
    for face in &mut roof {
        face.swap(1, 2);
    }
    let world = body_world(plane_at(0.0, -20.0).into_iter().chain(roof).collect());
    let mut controller = AirborneController::default();
    let mut feet = Vec3::ZERO;
    let mut highest = feet.y;
    let mut launched = false;
    for index in 0..100 {
        feet = controller.step_into_water(
            &world,
            feet,
            PROVISIONAL_PHYSICS,
            MotionStep {
                horizontal: Vec3::ZERO,
                jump: index == 0,
                seconds: 0.05,
                height: 6.0,
            },
        );
        launched |= controller.take_jump();
        highest = highest.max(feet.y);
    }
    assert!(launched);
    assert!(highest > 0.2 && highest <= 3.01, "{highest}");
    assert!(
        (feet.y - 0.003).abs() < 0.00001,
        "floor return plus distinct body position retreat: {feet:?}"
    );
    assert!(controller.velocity().abs() < f32::EPSILON);
}

struct OriginKind {
    kind: Option<u8>,
    observed: std::sync::Arc<std::sync::Mutex<Vec<Vec3>>>,
}
impl super::super::Liquids for OriginKind {
    fn body_region(&self, origin: Vec3) -> Option<u8> {
        self.observed.lock().unwrap().push(origin);
        self.kind
    }
    fn liquid_at(&self, _: Vec3) -> Option<super::super::Liquid> {
        None
    }
    fn passes_through(&self, _: Vec3, _: Vec3, _: super::super::Liquid) -> bool {
        false
    }
    fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn super::super::Liquids>> {
        None
    }
}

#[test]
fn actual_segment_refreshes_region_at_the_unlifted_origin_and_unknown_does_not_move() {
    use std::sync::{Arc, Mutex};
    let sampled = Arc::new(Mutex::new(Vec::new()));
    let world = body_world(plane_at(0.0, -20.0))
        .with_liquids(OriginKind {
            kind: Some(0),
            observed: sampled.clone(),
        })
        .with_body_regions(2.0, false);
    let moved = world.walk_with_guard(
        Vec3::X * 4.0,
        Vec3::X,
        6.0,
        Support::Optional {
            climb: 0.0,
            drop: 0.0,
        },
        LiquidGuard::Lava,
    );
    assert!(moved.x > 4.9);
    assert_eq!(
        sampled.lock().unwrap().as_slice(),
        &[Vec3::new(4.0, 3.0, 0.0)]
    );
    let unknown = body_world(plane_at(0.0, -20.0))
        .with_liquids(OriginKind {
            kind: None,
            observed: sampled,
        })
        .with_body_regions(2.0, false);
    let start = Vec3::X * 4.0;
    assert_eq!(
        unknown.walk_with_guard(
            start,
            Vec3::X,
            6.0,
            Support::Optional {
                climb: 100.0,
                drop: 100.0
            },
            LiquidGuard::Lava
        ),
        start
    );
}

#[test]
fn deliberate_duck_and_stand_trials_preserve_radius_and_restore_standing_lift() {
    let world = body_world(plane_at(0.0, -20.0));
    let ducked = world.clone().with_body_posture(true);
    assert!((ducked.body_sphere().unwrap().radius() - 2.0).abs() < f32::EPSILON);
    assert!(ducked.body_sphere().unwrap().lift().abs() < f32::EPSILON);
    assert!((ducked.body.room().unwrap().need - 4.0).abs() < f32::EPSILON);
    let standing = ducked.with_body_posture(false);
    assert!((standing.body_sphere().unwrap().lift() - 2.0).abs() < f32::EPSILON);
    assert!((standing.body.room().unwrap().need - 6.0).abs() < f32::EPSILON);
}

#[test]
fn raised_candidate_floor_is_latched_then_consumed_inside_the_next_body_segment() {
    use super::super::{AirborneController, MotionStep, PROVISIONAL_PHYSICS};
    let world = body_world(
        plane_at(0.0, -20.0)
            .into_iter()
            .chain(plane_at(2.0, 10.0))
            .collect(),
    );
    let mut controller = AirborneController::default();
    let step = |horizontal| MotionStep {
        horizontal,
        jump: false,
        seconds: 0.05,
        height: 6.0,
    };
    let first = controller.step_into_water(
        &world,
        Vec3::X * 7.0,
        PROVISIONAL_PHYSICS,
        step(Vec3::X * 5.0),
    );
    assert!(
        first.x > 11.99 && first.y < 0.01,
        "new floor is not snapped early: {first:?}"
    );
    let second = controller.step_into_water(&world, first, PROVISIONAL_PHYSICS, step(Vec3::ZERO));
    assert!(
        second.y > 2.0 && second.y <= 2.002,
        "cached floor is consumed next: {second:?}"
    );
    // Moving to a different actual position cannot reuse that elevated cache.
    let corrected = controller.step_into_water(
        &world,
        Vec3::X * -10.0,
        PROVISIONAL_PHYSICS,
        step(Vec3::ZERO),
    );
    assert!(corrected.y >= 0.0 && corrected.y < 0.01, "{corrected:?}");
}

#[test]
fn headroom_refusal_does_not_publish_the_unaccepted_candidates_floor_cache() {
    use super::super::{AirborneController, MotionStep, PROVISIONAL_PHYSICS};
    let mut roof = plane_at(7.5, -20.0);
    for face in &mut roof {
        face.swap(1, 2);
    }
    let world = body_world(
        plane_at(0.0, -20.0)
            .into_iter()
            .chain(plane_at(2.0, 10.0))
            .chain(roof)
            .collect(),
    );
    let mut controller = AirborneController::default();
    let step = |horizontal| MotionStep {
        horizontal,
        jump: false,
        seconds: 0.05,
        height: 6.0,
    };
    let start =
        controller.step_into_water(&world, Vec3::X * 7.0, PROVISIONAL_PHYSICS, step(Vec3::ZERO));
    let refused =
        controller.step_into_water(&world, start, PROVISIONAL_PHYSICS, step(Vec3::X * 5.0));
    assert_eq!(refused, start);
    let after = controller.step_into_water(&world, refused, PROVISIONAL_PHYSICS, step(Vec3::ZERO));
    assert!(
        after.y < 0.01,
        "refused floor leaked into the next physics step: {after:?}"
    );
}

#[test]
fn actual_room_refusal_survives_stopped_output_then_clears_on_next_step_and_reset() {
    use super::super::{AirborneController, MotionStep, PROVISIONAL_PHYSICS};
    let mut roof = plane_at(7.5, -20.0);
    for face in &mut roof {
        face.swap(1, 2);
    }
    let world = body_world(
        plane_at(0.0, -20.0)
            .into_iter()
            .chain(plane_at(2.0, 10.0))
            .chain(roof)
            .collect(),
    );
    let mut controller = AirborneController::default();
    let start = Vec3::X * 7.0;
    let step = |horizontal| MotionStep {
        horizontal,
        jump: false,
        seconds: 0.05,
        height: 6.0,
    };
    let stopped =
        controller.step_into_water(&world, start, PROVISIONAL_PHYSICS, step(Vec3::X * 5.0));
    assert_eq!(stopped, start);
    let refused = controller
        .body_refusal()
        .expect("actual raised candidate refused room");
    assert!(refused.candidate.x > start.x + 4.99);
    close(refused.hit.origin, refused.candidate + Vec3::Y * 5.0);
    assert!(refused.hit.bounds.floor.unwrap() > 2.0);
    controller.step_into_water(&world, start, PROVISIONAL_PHYSICS, step(Vec3::ZERO));
    assert!(
        controller.body_refusal().is_none(),
        "clear current step cannot retain an old refusal"
    );
    controller.step_into_water(&world, start, PROVISIONAL_PHYSICS, step(Vec3::X * 5.0));
    assert!(controller.body_refusal().is_some());
    controller.reset();
    assert!(controller.body_refusal().is_none());
}

#[test]
fn ordinary_ground_owner_keeps_the_refreshed_floor_for_its_next_frame() {
    struct Dry;
    impl super::super::Liquids for Dry {
        fn liquid_at(&self, _: Vec3) -> Option<super::super::Liquid> {
            None
        }
        fn passes_through(&self, _: Vec3, _: Vec3, _: super::super::Liquid) -> bool {
            false
        }
        fn segment_known(&self, _: Vec3, _: Vec3) -> bool {
            true
        }
        fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn super::super::Liquids>> {
            Some(Box::new(Self))
        }
    }
    use super::super::{GroundMotion, PROVISIONAL_PHYSICS, Push};
    use std::time::Duration;
    let world = body_world(
        plane_at(0.0, -20.0)
            .into_iter()
            .chain(plane_at(4.0, 10.0))
            .collect(),
    )
    // Deliberately synthetic separated query origins: the raised body clears
    // this floor, while a fresh unlifted initializer is wholly below it. This
    // isolates cache ownership, not any player's native lift/radius constants.
    .with_body_sphere(super::super::BodySphere::new(2.0, 3.0, 5.0))
    .with_liquids(Dry);
    let before = GroundMotion::new(Vec3::X * 7.0).unwrap();
    let first = before
        .frame_with_physics(
            &world,
            6.0,
            Push::lengthwise(Vec3::X * 100.0),
            Duration::from_millis(150),
            PROVISIONAL_PHYSICS,
        )
        .unwrap();
    assert!(first.feet().x > 11.99 && first.feet().y < 0.01);
    let second = first
        .frame_with_physics(
            &world,
            6.0,
            Push::NONE,
            Duration::from_millis(50),
            PROVISIONAL_PHYSICS,
        )
        .unwrap();
    assert!(
        second.feet().y > 4.0,
        "short-lived vertical adapter lost previous floor: {:?}",
        second.feet()
    );
}

#[test]
fn placed_body_under_the_floor_finds_it_at_once_and_rises_a_reach_at_a_time() {
    use super::super::{AirborneController, MotionStep, PROVISIONAL_PHYSICS};
    // Origin height 3: at depth 3 the origin lies in the floor's plane,
    // where the resting probe's own radius still meets it.
    let world = body_world(plane_at(0.0, -20.0));
    let physics = super::super::VerticalPhysics {
        ground_tolerance: 0.501,
        most_rise: Some(PROVISIONAL_PHYSICS.reach()),
        ..PROVISIONAL_PHYSICS
    };
    let input = MotionStep {
        horizontal: Vec3::ZERO,
        jump: false,
        seconds: 0.05,
        height: 6.0,
    };
    let run = |mut controller: AirborneController, depth: f32| {
        let mut feet = Vec3::NEG_Y * depth;
        let (mut first, mut most) = (None, 0.0_f32);
        for _ in 0..6 {
            let next = controller.step(&world, feet, physics, input);
            first.get_or_insert(next.y - feet.y);
            most = most.max(next.y - feet.y);
            feet = next;
        }
        (feet, first.unwrap(), most, controller.velocity())
    };
    for depth in [3.0_f32, 3.5, 3.9] {
        let (feet, first, most, velocity) = run(AirborneController::placed(1.0), depth);
        assert!(first > 0.0, "{depth}: {first}");
        assert!((feet.y - 0.001).abs() < 0.002, "{depth}: {feet:?}");
        assert!(most <= physics.reach() + 0.001, "{depth}: {most}");
        assert!(velocity.abs() < f32::EPSILON, "{depth}: {velocity}");
        // A body at rest probes from its origin, finds no floor there and
        // starts to fall.
        let (_, first, _, _) = run(AirborneController::default(), depth);
        assert!(first <= 0.0 || depth <= 3.3, "{depth}: {first}");
    }
}

#[test]
fn a_still_frame_without_the_body_sphere_rests_on_the_plain_face() {
    struct Dry;
    impl super::super::Liquids for Dry {
        fn liquid_at(&self, _: Vec3) -> Option<super::super::Liquid> {
            None
        }
        fn passes_through(&self, _: Vec3, _: Vec3, _: super::super::Liquid) -> bool {
            false
        }
        fn segment_known(&self, _: Vec3, _: Vec3) -> bool {
            true
        }
        fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn super::super::Liquids>> {
            Some(Box::new(Self))
        }
    }
    use super::super::{GroundMotion, PROVISIONAL_PHYSICS, Push};
    use std::time::Duration;
    let frame = |motion: GroundMotion, world: &CollisionWorld, forward: bool| {
        motion.frame_with_physics(
            world,
            6.0,
            if forward {
                Push::lengthwise(Vec3::X * 10.0)
            } else {
                Push::NONE
            },
            Duration::from_millis(50),
            PROVISIONAL_PHYSICS,
        )
    };
    let standing = body_world(plane_at(0.0, -20.0)).with_liquids(Dry);
    // Sitting has no body sphere: the same floor, the plain query.
    let seated = CollisionWorld::new(plane_at(0.0, -20.0))
        .unwrap()
        .with_liquids(Dry);
    let mut motion = GroundMotion::new(Vec3::X).unwrap();
    for step in 0..60 {
        motion = frame(motion, &standing, step < 20).unwrap();
    }
    assert_eq!(motion.velocity(), Vec3::ZERO);
    let rest = motion.feet();
    assert!(rest.y > 0.0 && rest.y < 0.005, "{rest:?}");
    // A still frame with no body sphere rests the body on the plain face,
    // the sliver the sphere stood it over included. A seated player, who
    // has no sphere, is never given such a frame: its turn is a step of
    // its own that names no point.
    let stepped = frame(motion, &seated, false).unwrap();
    assert!(
        stepped.feet().y.abs() < f32::EPSILON,
        "{:?}",
        stepped.feet()
    );
    // As a body further above the face does.
    let high = GroundMotion::new(rest.with_y(0.05)).unwrap();
    let settled = frame(high, &seated, false).unwrap();
    assert!(
        settled.feet().y.abs() < f32::EPSILON,
        "{:?}",
        settled.feet()
    );
}

#[test]
fn a_zone_without_liquids_still_reads_the_body_region_and_moves() {
    use super::super::{AirborneController, MotionStep, PROVISIONAL_PHYSICS};
    use std::sync::{Arc, Mutex};
    let sampled = Arc::new(Mutex::new(Vec::new()));
    // A dry zone keeps no liquids. Its regions answer the body's read.
    let dry = body_world(plane_at(0.0, -20.0)).with_body_regions(2.0, false);
    let known = dry.clone().with_body_region_source(OriginKind {
        kind: Some(0),
        observed: sampled.clone(),
    });
    assert!(known.liquids.is_none());
    let input = MotionStep {
        horizontal: Vec3::X * 0.5,
        jump: false,
        seconds: 0.05,
        height: 6.0,
    };
    // Feet a server left a little over the floor: outside the resting
    // band, so every step is the falling controller's.
    let start = Vec3::Y * 0.094;
    let walk = |world: &CollisionWorld| {
        let mut controller = AirborneController::default();
        let mut feet = start;
        for _ in 0..6 {
            feet = controller.step_into_water(world, feet, PROVISIONAL_PHYSICS, input);
        }
        feet
    };
    let moved = walk(&known);
    assert!(moved.x > 2.9, "{moved:?}");
    assert!((moved.y - 0.002).abs() < 0.001, "{moved:?}");
    assert!(!sampled.lock().unwrap().is_empty());
    // With no regions at all the read is unknown and the body stays.
    assert_eq!(walk(&dry), start);
}

/// A wall across x near 10 with its front to the body, a ceiling at 12 and a
/// floor at 0. The wall's odd corners give a sweep along it some rounding.
fn corner() -> CollisionWorld {
    let mut roof = plane_at(12.0, -20.0);
    for face in &mut roof {
        face.swap(1, 2);
    }
    let wall = [
        [[9.97, 0.0, -8.03], [9.97, 12.0, 14.97], [9.97, 12.0, -8.03]],
        [[9.97, 0.0, -8.03], [9.97, 0.0, 14.97], [9.97, 12.0, 14.97]],
    ];
    body_world(
        plane_at(0.0, -20.0)
            .into_iter()
            .chain(roof)
            .chain(wall)
            .collect(),
    )
}

#[test]
fn a_body_put_into_a_wall_under_a_ceiling_falls_to_the_floor() {
    use super::super::{AirborneController, MotionStep, PROVISIONAL_PHYSICS};
    let world = corner();
    // Its sphere starts up to one deep in the wall and in the ceiling.
    for across in (0..20_u8).map(f32::from) {
        for along in (0..10_u8).map(f32::from) {
            let start = Vec3::new(8.05 + 0.05 * across, 5.05 + 0.03 * across, 0.37 * along);
            let mut controller = AirborneController::default();
            let mut feet = start;
            for _ in 0..100 {
                feet = controller.step_into_water(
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
            assert!(feet.y.abs() < 0.01, "{start} -> {feet}");
        }
    }
}

#[test]
fn a_body_held_over_a_floor_gathers_no_speed_and_never_lands_on_it() {
    use super::super::{AirborneController, MotionStep, PROVISIONAL_PHYSICS};
    // A gap too narrow for the body, over a floor its middle finds.
    let slope = |side: f32| {
        let (top, low) = ([side * 5.0, 10.0], [side, 5.0]);
        let mut faces = [
            [
                [top[0], top[1], -20.0],
                [low[0], low[1], -20.0],
                [low[0], low[1], 20.0],
            ],
            [
                [top[0], top[1], -20.0],
                [low[0], low[1], 20.0],
                [top[0], top[1], 20.0],
            ],
        ];
        if side < 0.0 {
            for face in &mut faces {
                face.swap(1, 2);
            }
        }
        faces
    };
    let world = body_world(
        plane_at(0.0, -20.0)
            .into_iter()
            .chain(slope(-1.0))
            .chain(slope(1.0))
            .collect(),
    );
    let mut controller = AirborneController::default();
    let mut feet = Vec3::Y * 6.0;
    for step in 0..200 {
        feet = controller.step_into_water(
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
        assert!(controller.take_landing().is_none(), "step {step}: {feet}");
    }
    assert!(feet.y > 1.5, "{feet}");
    assert!(controller.velocity().abs() < f32::EPSILON);
}

/// Ground at 0 with a shelf 2 over it, and a door over both that leaves the
/// body no room on the shelf.
fn shelf_under_a_door() -> CollisionWorld {
    let shelf = plane_at(2.0, 10.0);
    let mut world = body_world(plane_at(0.0, -20.0).into_iter().chain(shelf).collect());
    let under = plane_at(8.0, -20.0).into_iter().map(|[a, b, c]| [a, c, b]);
    let door = super::super::CollisionMesh::new(under.collect::<Vec<_>>()).unwrap();
    world.set_door_obstacles(vec![(1, std::sync::Arc::new(door))]);
    world
}

#[test]
fn under_a_door_the_floor_is_the_one_at_the_feet() {
    let world = shelf_under_a_door();
    let floor = |y: f32| world.floor_with_room(Vec3::new(14.0, y, 0.0), 2.0).unwrap();
    let step = |y: f32| {
        world
            .body_move(
                Vec3::new(14.0, y, 0.0),
                Vec3::X * 0.5,
                6.0,
                Support::Optional {
                    climb: 100.0,
                    drop: 0.0,
                },
                LiquidGuard::Lava,
                false,
            )
            .unwrap_or_else(|_| panic!("dry fixture"))
    };
    for y in [0.002, 0.3] {
        assert!(floor(y).unwrap() < 0.01, "{y}");
        assert!(!step(y).refused, "{y}");
    }
    // The ground a body has left is none at its feet. It stays where it is.
    assert!(floor(1.0).unwrap() > 1.9);
    let held = step(1.0);
    assert!(held.refused);
    assert!((held.position - Vec3::new(14.0, 1.0, 0.0)).length() < 1e-6);
}

#[test]
fn a_body_put_under_a_door_walks_on_over_the_floor_at_its_feet() {
    use super::super::{AirborneController, MotionStep, PROVISIONAL_PHYSICS};
    let world = shelf_under_a_door();
    let mut controller = AirborneController::default();
    let mut feet = Vec3::new(14.0, 0.002, 0.0);
    for _ in 0..10 {
        feet = controller.step_into_water(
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
        assert!(feet.y < 0.01, "{feet}");
    }
    assert!(feet.x > 18.5, "{feet}");
}

#[test]
fn a_step_ends_no_farther_from_its_start_than_it_is_long() {
    // Along a wall to the south that the body touches, into a wall to the
    // east that it touches too. The push-off of a touch nearer than 0.001
    // goes north, and what is left of it goes on along the east wall.
    let grazing = 3.0_f32.to_radians();
    for length in [0.73_f32, 1.5, 6.6] {
        let delta = Vec3::new(grazing.cos(), 0.0, -grazing.sin()) * length;
        let mut calls = 0;
        let result = resolve(Vec3::ZERO, delta, |_, _| {
            calls += 1;
            Ok(match calls {
                1 => Some(Hit {
                    fraction: 0.0005,
                    outward: Vec3::Z,
                    ladder: false,
                }),
                2 => Some(Hit {
                    fraction: 0.0,
                    outward: Vec3::NEG_X,
                    ladder: false,
                }),
                _ => None,
            })
        })
        .unwrap();
        assert_eq!(calls, 3);
        assert!(result.z > 0.9 * length, "{length}: {result:?}");
        assert!(
            result.length() <= length,
            "{length}: {} too far",
            result.length() - length
        );
    }
}
