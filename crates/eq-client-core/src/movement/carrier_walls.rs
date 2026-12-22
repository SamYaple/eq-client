//! Walking object filters must not discard support or other body queries.
use super::*;
use eq_network_game::world::SpawnKind;
use glam::Quat;

fn deck(y: f32) -> Vec<[[f32; 3]; 3]> {
    vec![
        [[-10.0, y, -10.0], [10.0, y, 10.0], [10.0, y, -10.0]],
        [[-10.0, y, -10.0], [-10.0, y, 10.0], [10.0, y, 10.0]],
    ]
}

fn partition() -> Vec<[[f32; 3]; 3]> {
    vec![
        [[0.0, 0.0, -8.0], [0.0, 12.0, -8.0], [0.0, 12.0, 8.0]],
        [[0.0, 0.0, -8.0], [0.0, 12.0, 8.0], [0.0, 0.0, 8.0]],
    ]
}

fn carrier(kind: Option<SpawnKind>, origin: Vec3, rotation: Quat) -> CollisionWorld {
    let mut world = CollisionWorld::new(deck(-100.0)).unwrap();
    let triangles = deck(0.0).into_iter().chain(partition());
    let mut instance = CollisionInstance::new(
        Arc::new(CollisionMesh::new(triangles).unwrap()),
        origin,
        rotation,
    )
    .unwrap();
    if let Some(kind) = kind {
        instance = instance.with_spawn_kind(kind);
    }
    world.set_spawn_instances(vec![(8, instance)]);
    world
}

#[test]
fn carrier_walls_npc_walk_crosses_still_and_moved_partition_with_deck_support() {
    for (origin, rotation) in [
        (Vec3::ZERO, Quat::IDENTITY),
        (Vec3::new(30.0, 5.0, -20.0), Quat::from_rotation_y(0.7)),
    ] {
        let world = carrier(Some(SpawnKind::Npc), origin, rotation).with_titanium_walking(1.5);
        let start = origin + rotation * Vec3::new(-3.0, 0.0, 0.0);
        let end = world.step(start, rotation * Vec3::X * 6.0, 3.0);
        let local = rotation.inverse() * (end - origin);
        assert!(local.x > 2.99, "walking was blocked at {local:?}");
        assert!((local.y).abs() < 0.001);
        assert_eq!(world.ground_spawn(end, 0.01, 0.05), Some(8));
        // A fresh press from inside the rigging must also get out.
        let overlap = origin - rotation * Vec3::X * 0.1;
        let escaped = world.step(overlap, rotation * Vec3::X, 3.0);
        assert!(
            escaped.distance(overlap) > 0.99,
            "{origin:?}: {overlap:?} -> {escaped:?}"
        );
    }
}

#[test]
fn carrier_walls_preserve_player_unknown_unclassified_and_default_queries() {
    for kind in [Some(SpawnKind::Player), Some(SpawnKind::Unknown(9)), None] {
        let world = carrier(kind, Vec3::ZERO, Quat::IDENTITY).with_titanium_walking(1.5);
        let stopped = world.step(-Vec3::X * 3.0, Vec3::X * 6.0, 3.0);
        assert!(stopped.x < 0.0, "{kind:?} changed: {stopped:?}");
    }
    let world = carrier(Some(SpawnKind::Npc), Vec3::ZERO, Quat::IDENTITY);
    assert!(world.step(-Vec3::X * 3.0, Vec3::X * 6.0, 3.0).x < 0.0);
    let walking = world.with_titanium_walking(1.5);
    assert!(
        walking
            .flight_sweep(-Vec3::X * 3.0, Vec3::X * 6.0, 3.0)
            .unwrap()
            .is_some()
    );
    assert!(
        walking
            .ray_distance(-Vec3::X * 3.0 + Vec3::Y * 2.0, Vec3::X, 6.0)
            .is_some()
    );
    let airborne = walking.walk(
        -Vec3::X * 3.0,
        Vec3::X * 6.0,
        3.0,
        Support::Airborne { clear: 0.0 },
    );
    assert!(airborne.x > 2.99);
}

#[test]
fn carrier_walls_keep_vertical_landing_and_a_rise_under_a_boom() {
    let mut world = CollisionWorld::new(deck(-100.0)).unwrap();
    let mut triangles = deck(0.0);
    // An underside over the right half of the deck, within the standing body.
    triangles.extend([
        [[0.0, 3.0, -8.0], [8.0, 3.0, -8.0], [8.0, 3.0, 8.0]],
        [[0.0, 3.0, -8.0], [8.0, 3.0, 8.0], [0.0, 3.0, 8.0]],
    ]);
    let instance = CollisionInstance::new(
        Arc::new(CollisionMesh::new(triangles).unwrap()),
        Vec3::ZERO,
        Quat::IDENTITY,
    )
    .unwrap()
    .with_spawn_kind(SpawnKind::Npc);
    world.set_spawn_instances(vec![(8, instance)]);
    let world = world.with_titanium_walking(1.5);
    let under = Vec3::new(4.0, 0.0, 0.0);
    assert!(world.fall_sweep(under, 4.0, 1.0).unwrap().is_some());
    let above_deck = Vec3::new(-4.0, 5.0, 0.0);
    assert_eq!(world.ground_spawn(above_deck, 0.0, 8.0), Some(8));
    assert_eq!(
        world.ground_spawn(Vec3::new(-4.0, 0.0, 0.0), 0.01, 0.05),
        Some(8)
    );
}

#[test]
fn carrier_walls_airborne_foot_travel_passes_only_a_titanium_npc_partition() {
    let start = Vec3::new(-3.0, 5.0, 0.0);
    for (kind, titanium, passes) in [
        (Some(SpawnKind::Npc), true, true),
        (Some(SpawnKind::Npc), false, false),
        (Some(SpawnKind::Player), true, false),
        (Some(SpawnKind::Unknown(9)), true, false),
        (None, true, false),
    ] {
        let world = carrier(kind, Vec3::ZERO, Quat::IDENTITY);
        let world = if titanium {
            world.with_titanium_walking(1.5)
        } else {
            world
        };
        assert!(world.support(start).is_none());
        let mut air = AirborneController::default();
        let mut feet = start;
        // Three short falling frames: the feet are still well above the deck
        // on both sides of the partition.
        for _ in 0..3 {
            feet = air.step(
                &world,
                feet,
                PROVISIONAL_PHYSICS,
                MotionStep {
                    horizontal: Vec3::X * 2.0,
                    height: 3.0,
                    seconds: 0.05,
                    jump: false,
                },
            );
        }
        assert!(
            feet.y > 3.0 && feet.y < start.y,
            "{kind:?} {titanium}: {feet:?}"
        );
        if passes {
            assert!(feet.x > 2.99, "{kind:?} {titanium}: {feet:?}");
        } else {
            assert!(feet.x < 0.0, "{kind:?} {titanium}: {feet:?}");
        }
    }
}

#[test]
fn carrier_walls_falling_rider_lands_on_raised_rigging_before_the_deck() {
    let mut world = CollisionWorld::new(deck(-100.0)).unwrap();
    let rigging = deck(5.0)
        .into_iter()
        .map(|triangle| triangle.map(|[x, y, z]| [x / 3.0, y, z / 3.0]));
    let mesh = CollisionMesh::new(deck(0.0).into_iter().chain(rigging)).unwrap();
    world.set_spawn_instances(vec![(
        8,
        CollisionInstance::new(Arc::new(mesh), Vec3::ZERO, Quat::IDENTITY)
            .unwrap()
            .with_spawn_kind(SpawnKind::Npc),
    )]);
    let walking = world.with_titanium_walking(1.5);
    for (x, expected) in [(0.0, 5.0), (7.0, 0.0)] {
        let mut feet = Vec3::new(x, 14.0, 0.0);
        let mut air = AirborneController::default();
        for _ in 0..60 {
            feet = air.step(
                &walking,
                feet,
                PROVISIONAL_PHYSICS,
                MotionStep {
                    horizontal: Vec3::ZERO,
                    height: 3.0,
                    seconds: 0.05,
                    jump: false,
                },
            );
        }
        assert!((feet.y - expected).abs() < 0.001, "{x}: {feet:?}");
        assert_eq!(walking.ground_spawn(feet, 0.01, 0.05), Some(8));
        assert!(air.take_landing().is_some());
    }
}

#[test]
fn carrier_walls_falling_past_an_unsupported_back_face_reaches_the_deck() {
    let mut world = CollisionWorld::new(deck(-100.0)).unwrap();
    let underside = deck(6.0).into_iter().map(|[a, b, c]| [a, c, b]);
    let mesh = CollisionMesh::new(deck(0.0).into_iter().chain(underside)).unwrap();
    world.set_spawn_instances(vec![(
        8,
        CollisionInstance::new(Arc::new(mesh), Vec3::ZERO, Quat::IDENTITY)
            .unwrap()
            .with_spawn_kind(SpawnKind::Npc),
    )]);
    let walking = world.with_titanium_walking(1.5);
    let mut feet = Vec3::Y * 14.0;
    assert!(
        walking
            .ground(feet, 0.0, 20.0)
            .is_some_and(|floor| floor.abs() < 0.001)
    );
    let mut air = AirborneController::default();
    for _ in 0..60 {
        feet = air.step(
            &walking,
            feet,
            PROVISIONAL_PHYSICS,
            MotionStep {
                horizontal: Vec3::ZERO,
                height: 3.0,
                seconds: 0.05,
                jump: false,
            },
        );
    }
    assert!(
        feet.y.abs() < 0.001,
        "feet={feet:?} support={:?}",
        walking.support(feet)
    );
    assert_eq!(walking.ground_spawn(feet, 0.01, 0.05), Some(8));
}

/// A coupled Titanium body on a ship's deck, with these faces over the
/// deck's right half: feet offset 3.75, radius 1.5, lifted by 1.9.
fn body_on_deck(overhead: Vec<[[f32; 3]; 3]>, origin: Vec3, rotation: Quat) -> CollisionWorld {
    let mut world = CollisionWorld::new(deck(-100.0)).unwrap();
    let mesh = CollisionMesh::new(deck(0.0).into_iter().chain(overhead)).unwrap();
    world.set_spawn_instances(vec![(
        8,
        CollisionInstance::new(Arc::new(mesh), origin, rotation)
            .unwrap()
            .with_spawn_kind(SpawnKind::Npc),
    )]);
    world
        .with_titanium_walking(3.75)
        .with_body_sphere(BodySphere::new(1.5, 3.75, 1.9))
        .with_body_room(
            HeadroomProbe {
                floor_radius: 0.375,
                ceiling_radius: 1.5,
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
fn carrier_walls_a_ships_overhead_stops_the_body_by_its_room_alone() {
    let boom = |y: f32| {
        vec![
            [[0.0, y, -8.0], [8.0, y, -8.0], [8.0, y, 8.0]],
            [[0.0, y, -8.0], [8.0, y, 8.0], [0.0, y, 8.0]],
        ]
    };
    // A rail or shroud that leans a little over the deck, foot at 2.
    let leaning = vec![
        [[0.0, 2.0, -8.0], [0.01, 8.0, -8.0], [0.01, 8.0, 8.0]],
        [[0.0, 2.0, -8.0], [0.01, 8.0, 8.0], [0.0, 2.0, 8.0]],
    ];
    for (origin, rotation) in [
        (Vec3::ZERO, Quat::IDENTITY),
        (Vec3::new(30.0, 5.0, -20.0), Quat::from_rotation_y(0.7)),
    ] {
        for (name, overhead, blocked) in [
            // The probe starts at the raised origin, 5.65 over the feet
            // (0x43a0a0), so a rope below it is no ceiling.
            ("low rope", boom(2.5), false),
            ("boom in the body", boom(7.0), true),
            ("boom with room", boom(9.0), false),
            // Only a face turned down is a ceiling (DLL 0x1018771c).
            ("face turned up", deck(7.0), false),
        ] {
            let world = body_on_deck(overhead, origin, rotation);
            let start = origin - rotation * Vec3::X * 3.0;
            let end = world.step(start, rotation * Vec3::X * 6.0, 7.5);
            let local = rotation.inverse() * (end - origin);
            assert_eq!(local.x < 0.0, blocked, "{name}: {local:?}");
            assert_eq!(world.ground_spawn(end, 0.01, 0.05), Some(8), "{name}");
        }
        // The program's walk ignores a ship's faces, and past the rail the
        // body has room again: nothing keeps a rider in.
        let world = body_on_deck(leaning.clone(), origin, rotation);
        let start = origin - rotation * Vec3::X * 3.0;
        let end = world.step(start, rotation * Vec3::X * 6.0, 7.5);
        let local = rotation.inverse() * (end - origin);
        assert!(local.x > 2.9, "leaning rail: {local:?}");
    }
}

#[test]
fn carrier_walls_keep_zone_placement_and_door_walls() {
    for kind in 0..3 {
        let mut world = CollisionWorld::new(if kind == 0 {
            deck(0.0).into_iter().chain(partition()).collect()
        } else {
            deck(0.0)
        })
        .unwrap();
        let mesh = Arc::new(CollisionMesh::new(partition()).unwrap());
        match kind {
            0 => (),
            1 => world.set_obstacles(vec![mesh]),
            _ => world.set_door_obstacles_with(vec![(80, mesh, Solidity::BOTH)]),
        }
        let start = -Vec3::X * 3.0;
        let baseline = world.step(start, Vec3::X * 6.0, 3.0);
        let changed = world
            .with_titanium_walking(1.5)
            .step(start, Vec3::X * 6.0, 3.0);
        assert!(baseline.x < 0.0);
        assert!(baseline.abs_diff_eq(changed, 0.0001));
    }
}

#[test]
fn carrier_walls_do_not_contain_a_walker_at_the_deck_edge() {
    let world =
        carrier(Some(SpawnKind::Npc), Vec3::ZERO, Quat::IDENTITY).with_titanium_walking(1.5);
    let end = world.walk(
        -Vec3::X * 3.0,
        Vec3::X * 16.0,
        3.0,
        Support::Optional {
            drop: 0.5,
            climb: 1.0,
        },
    );
    assert!(
        end.x > 12.9,
        "partition or edge contained the walker: {end:?}"
    );
    assert!(world.ground_spawn(end, 0.01, 0.5).is_none());
}

#[test]
fn carrier_walls_diagonal_step_keeps_floor_reach_without_reinstating_the_partition() {
    let mut world = CollisionWorld::new(deck(-100.0)).unwrap();
    let mut triangles = partition();
    triangles.extend([
        [[-10.0, 0.0, -10.0], [0.0, 0.0, 10.0], [0.0, 0.0, -10.0]],
        [[-10.0, 0.0, -10.0], [-10.0, 0.0, 10.0], [0.0, 0.0, 10.0]],
        [[0.0, 1.0, -10.0], [10.0, 1.0, 10.0], [10.0, 1.0, -10.0]],
        [[0.0, 1.0, -10.0], [0.0, 1.0, 10.0], [10.0, 1.0, 10.0]],
    ]);
    let instance = CollisionInstance::new(
        Arc::new(CollisionMesh::new(triangles).unwrap()),
        Vec3::ZERO,
        Quat::IDENTITY,
    )
    .unwrap()
    .with_spawn_kind(SpawnKind::Npc);
    world.set_spawn_instances(vec![(8, instance)]);
    let end = world.with_titanium_walking(1.5).walk(
        -Vec3::X * 3.0,
        Vec3::X * 6.0,
        3.0,
        Support::Optional {
            drop: 0.5,
            climb: 1.1,
        },
    );
    assert!(end.abs_diff_eq(Vec3::new(3.0, 1.0, 0.0), 0.001), "{end:?}");
}

#[test]
fn carrier_walls_wide_translated_partitions_do_not_pin_their_centre_line() {
    for (scale, origin, rotation) in [
        (
            1.0,
            Vec3::new(0.0, 5.0, 10.0),
            Quat::from_rotation_y(crate::static_yaw(128.0)),
        ),
        (
            0.64,
            Vec3::new(30.0, 5.0, -20.0),
            Quat::from_rotation_y(0.7),
        ),
    ] {
        let faces = [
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
            [
                [0.0, 0.0, -100.0],
                [0.0, 100.0, -100.0],
                [0.0, 100.0, 100.0],
            ],
            [[0.0, 0.0, -100.0], [0.0, 100.0, 100.0], [0.0, 0.0, 100.0]],
        ];
        let mesh = CollisionMesh::new(
            faces.map(|face| face.map(|point| (Vec3::from_array(point) * scale).to_array())),
        )
        .unwrap();
        let instance = CollisionInstance::new(Arc::new(mesh), origin, rotation)
            .unwrap()
            .with_spawn_kind(SpawnKind::Npc);
        let mut world = CollisionWorld::new(deck(-100.0))
            .unwrap()
            .with_titanium_walking(1.5 * scale);
        world.set_spawn_instances(vec![(8, instance)]);
        let start = origin - rotation * Vec3::X * (20.0 * scale);
        let end = world.step(
            start,
            rotation * Vec3::X * (40.0 * scale),
            (3.0 * scale).max(1.0),
        );
        let local = rotation.inverse() * (end - origin) / scale;
        assert!(
            local.x > 19.99,
            "scale={scale}, origin={origin:?}: {local:?}"
        );
        let escaped = world.step(origin, rotation * Vec3::X, (3.0 * scale).max(1.0));
        assert!(
            escaped.distance(origin) > 0.99,
            "centre-line escape: {origin:?} -> {escaped:?}"
        );
    }
}
