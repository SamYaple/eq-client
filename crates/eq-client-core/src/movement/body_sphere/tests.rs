use super::*;
fn wall(x: f32) -> CollisionWorld {
    CollisionWorld::new([
        [[x, -100.0, -100.0], [x, 100.0, -100.0], [x, 100.0, 100.0]],
        [[x, -100.0, -100.0], [x, 100.0, 100.0], [x, -100.0, 100.0]],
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
