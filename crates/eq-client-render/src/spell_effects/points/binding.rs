use super::*;
use crate::online::{OnlineState, testing};

fn slot(point: u32) -> Slot {
    Slot {
        emitter: 1,
        from_level: 0,
        origin: 1,
        point,
        placement: Placement::from_number(point),
    }
}

#[test]
fn fallback_binds_its_chosen_default_or_actor_without_later_point_switching() {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    let owner = Actor::of(online.world(), 7, true).unwrap();
    let mut points = [None; 10];
    points[0] = Some(Vec3::new(1.0, 2.0, 3.0));
    let mut scene = Scene::default();
    scene.bodies.insert(
        owner,
        Body {
            origin: Vec3::Y * 9.0,
            points,
        },
    );
    let (_, chest) = scene
        .attach(online.world(), &slot(2), Some(owner), Some(owner), None)
        .unwrap();
    let (_, mouth) = scene
        .attach(online.world(), &slot(11), Some(owner), Some(owner), None)
        .unwrap();
    let body = scene.bodies.get_mut(&owner).unwrap();
    body.points[0] = Some(Vec3::new(4.0, 5.0, 6.0));
    body.points[1] = Some(Vec3::splat(99.0));
    body.points[9] = Some(Vec3::splat(88.0));
    body.origin = Vec3::X * 7.0;
    assert_eq!(chest.position(&scene), Some(Vec3::new(4.0, 5.0, 6.0)));
    assert_eq!(mouth.position(&scene), Some(Vec3::X * 7.0));
}

#[test]
fn ground_uses_spawn_query_offset_and_keeps_chest_horizontal_coordinates_fixed() {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    let owner = Actor::of(online.world(), 7, true).unwrap();
    let terrain = crate::scene_collision::TerrainSurface(vec![
        [
            Vec3::new(-1.0, 0.05, -1.0),
            Vec3::new(-1.0, 0.05, 1.0),
            Vec3::new(1.0, 0.05, 1.0),
        ],
        [
            Vec3::new(-1.0, 0.05, -1.0),
            Vec3::new(1.0, 0.05, 1.0),
            Vec3::new(1.0, 0.05, -1.0),
        ],
    ]);
    let mut points = [None; 10];
    points[0] = Some(Vec3::splat(99.0));
    points[1] = Some(Vec3::new(5.0, 20.0, 6.0));
    let mut scene = Scene {
        terrain: Some(&terrain),
        ..default()
    };
    scene.bodies.insert(
        owner,
        Body {
            origin: Vec3::Y * 90.0,
            points,
        },
    );
    let (_, ground) = scene
        .attach(online.world(), &slot(12), Some(owner), Some(owner), None)
        .unwrap();
    let expected = Vec3::new(5.0, 0.05, 6.0);
    assert!(ground.position(&scene).unwrap().distance(expected) < 0.00001);
    scene.bodies.get_mut(&owner).unwrap().points[1] = None;
    assert!(ground.position(&scene).unwrap().distance(expected) < 0.00001);
    let (_, fallback) = scene
        .attach(online.world(), &slot(12), Some(owner), Some(owner), None)
        .unwrap();
    assert!(fallback.position(&scene).unwrap().distance(Vec3::Y * 0.05) < 0.00001);
}

#[test]
fn live_point_adapter_is_lazy_and_follows_only_the_bound_point() {
    use std::cell::Cell;
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    let owner = Actor::of(online.world(), 7, true).unwrap();
    let origins = Cell::new(0);
    let points = Cell::new(0);
    let origin = |_| {
        origins.set(origins.get() + 1);
        Some(Vec3::Y)
    };
    let point = |_, index| {
        points.set(points.get() + 1);
        assert_eq!(index, 0);
        Some(Vec3::X)
    };
    let scene = Scene {
        origin: Some(&origin),
        point: Some(&point),
        ..default()
    };
    assert_eq!((origins.get(), points.get()), (0, 0));
    let (_, anchor) = scene
        .attach(online.world(), &slot(1), Some(owner), Some(owner), None)
        .unwrap();
    origins.set(0);
    points.set(0);
    assert_eq!(anchor.position(&scene), Some(Vec3::X));
    assert_eq!((origins.get(), points.get()), (1, 1));
    assert_eq!(scene.bodies.len(), 0);
}
