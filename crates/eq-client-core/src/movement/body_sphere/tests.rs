use super::*;
fn wall(x: f32) -> CollisionWorld {
    CollisionWorld::new([
        [[x, -100.0, -100.0], [x, 100.0, 100.0], [x, 100.0, -100.0]],
        [[x, -100.0, -100.0], [x, -100.0, 100.0], [x, 100.0, 100.0]],
    ])
    .unwrap()
}
#[test]
fn world_radius_is_not_halved_and_does_not_inherit_the_capsule_skin() {
    let raw = wall(10.0);
    let world = raw.clone().with_body_sphere(BodySphere::new(2.0, 3.0, 2.0));
    let hit = world
        .first_contact(Vec3::ZERO, Vec3::X * 20.0, 7.0)
        .unwrap();
    assert!((hit.time_of_impact - 0.4).abs() < 1e-5);
    assert_eq!(hit.normal.to_array(), Vec3::X.to_array());
    assert!(
        raw.first_contact(Vec3::ZERO, Vec3::X * 20.0, 7.0)
            .unwrap()
            .time_of_impact
            > 0.47
    );
    assert!(
        raw.body_sphere().is_none(),
        "a query view cannot mutate its source"
    );
}
#[test]
fn both_endpoints_use_origin_height_plus_lift_and_height_does_not_resize_the_sphere() {
    let sphere = BodySphere::new(2.0, 3.0, 4.0).unwrap();
    let (pose, shape) = sphere.placed(Vec3::new(5.0, 6.0, 7.0));
    assert_eq!(pose.translation.to_array(), [5.0, 13.0, 7.0]);
    assert!((shape.as_ball().unwrap().radius - 2.0).abs() < f32::EPSILON);
    let world = wall(10.0).with_body_sphere(Some(sphere));
    let first = world
        .first_contact(Vec3::ZERO, Vec3::X * 20.0, 1.0)
        .unwrap();
    let changed = world
        .clone()
        .with_collision_height(20.0)
        .first_contact(Vec3::ZERO, Vec3::X * 20.0, 20.0)
        .unwrap();
    assert!((first.time_of_impact - changed.time_of_impact).abs() < f32::EPSILON);
}
#[test]
fn fall_jump_and_horizontal_segments_keep_the_same_sphere_instead_of_a_feet_surrogate() {
    let world = wall(10.0).with_body_sphere(BodySphere::new(2.0, 3.0, 4.0));
    for y in [-2.0, 0.0, 2.0] {
        let hit = world
            .first_contact(Vec3::ZERO, Vec3::new(20.0, y, 0.0), 7.0)
            .unwrap();
        assert!((hit.time_of_impact - 0.4).abs() < 1e-5);
    }
    let floor = CollisionWorld::new([
        [
            [-100.0, 0.0, -100.0],
            [100.0, 0.0, 100.0],
            [100.0, 0.0, -100.0],
        ],
        [
            [-100.0, 0.0, -100.0],
            [-100.0, 0.0, 100.0],
            [100.0, 0.0, 100.0],
        ],
    ])
    .unwrap()
    .with_body_sphere(BodySphere::new(2.0, 3.0, 2.0));
    let from = Vec3::Y * 4.0;
    let direct = floor.sweep(from, Vec3::NEG_Y * 20.0, 7.0).unwrap().unwrap();
    let falling = floor.fall_sweep(from, -20.0, 7.0).unwrap().unwrap();
    assert!((direct.time_of_impact - 0.35).abs() < 1e-5);
    assert!((falling.time_of_impact - direct.time_of_impact).abs() < f32::EPSILON);
}
#[test]
fn unresolved_or_invalid_measurements_do_not_become_a_sphere() {
    for (radius, origin, lift) in [
        (f32::NAN, 3.0, 1.0),
        (0.0, 3.0, 1.0),
        (2.0, 0.0, 1.0),
        (2.0, 3.0, -1.0),
    ] {
        assert!(BodySphere::new(radius, origin, lift).is_none());
    }
    assert!(wall(10.0).with_body_sphere(None).body_sphere().is_none());
}

#[test]
fn raised_sphere_reaches_a_post_edge_with_a_vertical_tangent() {
    let world = CollisionWorld::new([
        [[10.0, 0.0, -100.0], [10.0, 5.0, 100.0], [10.0, 5.0, -100.0]],
        [[10.0, 0.0, -100.0], [10.0, 0.0, 100.0], [10.0, 5.0, 100.0]],
    ])
    .unwrap()
    .with_body_sphere(BodySphere::new(6.0, 3.75, 6.0));
    let hit = world
        .first_contact(Vec3::ZERO, Vec3::X * 20.0, 7.5)
        .unwrap();
    assert!(
        hit.normal.y.abs() > 0.7,
        "this edge needs a three-dimensional response"
    );
    assert!(
        (hit.normal.y.abs() - (9.75 - 5.0) / 6.0).abs() < 1e-4,
        "normal={:?}, toi={}",
        hit.normal,
        hit.time_of_impact
    );
    // Contact geometry alone does not establish a climbed/accepted endpoint.
}

#[test]
fn ordinary_clearance_uses_the_sphere_while_swim_keeps_its_existing_separate_shape() {
    let world = wall(10.0).with_body_sphere(BodySphere::new(2.0, 3.0, 2.0));
    assert!(
        world
            .clearance(Vec3::X * 9.0, 7.0, 0.0)
            .is_some_and(|distance| distance < 0.0)
    );
    assert!(world.swim_clearance(Vec3::X * 9.0, 7.0).is_none());
}

/// The wall at `x` with its front to the other side.
fn wall_from_behind(x: f32) -> CollisionWorld {
    let faces = [
        [[x, -100.0, -100.0], [x, 100.0, -100.0], [x, 100.0, 100.0]],
        [[x, -100.0, -100.0], [x, 100.0, 100.0], [x, -100.0, 100.0]],
    ];
    CollisionWorld::new(faces).unwrap()
}

#[test]
fn a_wall_with_one_side_stops_the_program_s_body_from_that_side_alone() {
    let sphere = |world: CollisionWorld| world.with_body_sphere(BodySphere::new(2.0, 3.0, 2.0));
    let capsule = |world: CollisionWorld| world.with_low_clearance(1.9);
    let on = Vec3::X * 20.0;
    for body in [
        &sphere as &dyn Fn(CollisionWorld) -> CollisionWorld,
        &capsule,
    ] {
        let [front, behind] = [wall(10.0), wall_from_behind(10.0)].map(body);
        assert!(front.first_contact(Vec3::ZERO, on, 7.0).is_some());
        assert!(behind.first_contact(Vec3::ZERO, on, 7.0).is_none());
        // The other way round, past it.
        assert!(front.first_contact(on, -on, 7.0).is_none());
        assert!(behind.first_contact(on, -on, 7.0).is_some());
        // Its middle behind the face already, the rest of it still in front:
        // nothing holds it on the way through, or on the way back.
        for (world, from) in [(&front, 10.5), (&behind, 9.5)] {
            let from = Vec3::X * from;
            assert!(world.first_contact(from, on, 7.0).is_none());
            assert!(world.first_contact(from, -on, 7.0).is_none());
        }
    }
    // The capsule of the older client is this client's own body, and meets
    // both sides.
    let [front, behind] = [wall(10.0), wall_from_behind(10.0)];
    assert!(front.first_contact(Vec3::ZERO, on, 7.0).is_some());
    assert!(behind.first_contact(Vec3::ZERO, on, 7.0).is_some());
}

#[test]
fn a_sphere_that_touches_a_face_at_the_start_is_told_that_face_s_own_way_out() {
    // A wall that leans away by a tenth.
    let lean = |y: f32, z: f32| [y / 10.0, y, z];
    let world = CollisionWorld::new([
        [lean(-9.0, -9.0), lean(9.0, 9.0), lean(9.0, -9.0)],
        [lean(-9.0, -9.0), lean(-9.0, 9.0), lean(9.0, 9.0)],
    ])
    .unwrap()
    .with_body_sphere(BodySphere::new(2.0, 3.0, 2.0));
    let out = Vec3::new(-1.0, 0.1, 0.0).normalize();
    let (mut touching, mut worst) = (0, 0.0_f32);
    for place in 0..200_u8 {
        // To the last bit, more or less, in the middle of the first face.
        let on = f32::from(place) / 100.0;
        let centre = Vec3::new(on / 10.0, on, -3.0) + out * 2.0;
        let feet = centre - Vec3::Y * 5.0;
        let Some(hit) = world.first_contact(feet, Vec3::X * 0.3, 6.0) else {
            continue;
        };
        touching += u8::from(hit.time_of_impact <= 0.0);
        worst = worst.max(hit.normal.distance(-out));
    }
    assert!(touching > 100 && worst < 1e-5, "{worst} of {touching}");
}

#[test]
fn a_step_off_an_edge_that_the_sphere_touches_is_not_held_there() {
    // A block whose edge runs along z, and a sphere that touches it from above
    // and before it, to the last bit, more or less.
    let at = |x: f32, y: f32, z: f32| [x, y, z];
    let [near, far] =
        [-30.0, 30.0].map(|z| [at(10.0, 8.0, z), at(40.0, 8.0, z), at(10.0, -20.0, z)]);
    let block = [
        [near[0], far[0], far[1]],
        [near[0], far[1], near[1]],
        [far[0], near[0], near[2]],
        [far[0], near[2], far[2]],
    ];
    let world = CollisionWorld::new(block)
        .unwrap()
        .with_body_sphere(BodySphere::new(2.0, 3.0, 2.0));
    for around in [3.0_f32, 12.0, 30.0, 45.0, 60.0, 78.0] {
        let (sin, cos) = around.to_radians().sin_cos();
        let out = Vec3::new(-cos, sin, 0.0);
        for (place, degrees) in (0..200_u8).flat_map(|at| [0.7, 2.0, 5.0].map(|turn| (at, turn))) {
            let on = Vec3::new(10.0, 8.0, f32::from(place) * 0.083 - 7.0);
            let feet = on + out * 2.0 - Vec3::Y * 5.0;
            let (sin, cos) = f32::to_radians(degrees).sin_cos();
            for along in [Vec3::new(out.y, -out.x, 0.0), Vec3::Z] {
                let step = (along * cos + out * sin) * 0.3;
                let end = world.body_segment(feet, step, 6.0).unwrap();
                assert!(end.distance(feet) > 0.1, "{around} {place} {degrees}");
            }
        }
    }
}
