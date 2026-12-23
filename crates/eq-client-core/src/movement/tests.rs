use super::*;
use crate::stamp::Stamp;

#[test]
fn ducked_capsule_keeps_its_radius_and_bottom_and_never_undercuts_the_sphere() {
    let standing = 6.677_319_5;
    let height = ducked_height(3.75, 5.25, 0.65, standing);
    let (pose, capsule) = body(Vec3::ZERO, height);
    assert_eq!(capsule.radius.to_bits(), CAPSULE_RADIUS.to_bits());
    assert!((pose.translation.y - height * 0.5 - LIFT).abs() < 1e-6);
    assert!((height + LIFT - 5.25).abs() < 1e-6);
    assert!(ducked_height(3.75, 3.8, 0.65, standing) + LIFT >= 3.75 + 0.65);
    assert_eq!(
        ducked_height(f32::NAN, 5.25, 0.65, standing).to_bits(),
        standing.to_bits()
    );
}

#[test]
fn a_ducked_sweep_refuses_the_exact_top_and_passes_just_above_it() {
    let standing = 6.677_319_5;
    let height = ducked_height(3.75, 5.25, 0.65, standing);
    let make = |ceiling| {
        let mut triangles = floor(0.0);
        triangles.extend([
            [
                [0.0, ceiling, -20.0],
                [20.0, ceiling, 20.0],
                [20.0, ceiling, -20.0],
            ],
            [
                [0.0, ceiling, -20.0],
                [0.0, ceiling, 20.0],
                [20.0, ceiling, 20.0],
            ],
        ]);
        CollisionWorld::new(triangles).unwrap()
    };
    let start = Vec3::new(-2.0, 0.0, 0.0);
    for (ceiling, passes) in [(5.25, false), (5.30, true)] {
        let world = make(ceiling);
        let ducked = world.clone().with_collision_height(height);
        let next = ducked.step(start, Vec3::X * 4.0, standing);
        assert_eq!(next.x > 1.5, passes, "{ceiling}: {next:?}");
        let unchanged = world.step(start, Vec3::X * 4.0, standing);
        assert!(unchanged.x < 0.0, "standing {ceiling}: {unchanged:?}");
    }
}

#[test]
fn manual_posture_clearance_is_strict_and_also_checks_room_above_the_origin() {
    let make = |ceiling| {
        CollisionWorld::new(floor(0.0).into_iter().chain(floor(ceiling).into_iter().map(
            |mut face| {
                face.swap(1, 2);
                face
            },
        )))
        .unwrap()
    };
    assert!(!make(8.0).posture_clearance(Vec3::Y * 3.75, 3.75, 8.0));
    assert!(make(8.001).posture_clearance(Vec3::Y * 3.75, 3.75, 8.0));
    // The total gap passes, but less than S remains above this origin.
    assert!(!make(10.0).posture_clearance(Vec3::Y * 8.0, 3.75, 8.0));
}

#[test]
fn a_collision_height_override_preserves_liquid_probes_and_world_snapshots() {
    let standing = 6.677_319_5;
    let world = CollisionWorld::new(floor(0.0))
        .unwrap()
        .with_liquids(liquids::Boxes(vec![(
            Vec3::splat(-20.0),
            Vec3::new(20.0, 5.0, 20.0),
            Liquid::Water,
        )]));
    let ducked = world
        .clone()
        .with_collision_height(ducked_height(3.75, 5.25, 0.65, standing));
    assert_eq!(
        world.guard_view(Vec3::ZERO, standing),
        ducked.guard_view(Vec3::ZERO, standing)
    );
    assert_eq!(
        world.origin_in_liquid(Vec3::ZERO, standing),
        ducked.origin_in_liquid(Vec3::ZERO, standing)
    );
    assert_eq!(
        ducked.without_doors(&[]).body.height_or(standing),
        ducked.body.height_or(standing)
    );
    assert_eq!(
        ducked.near(Vec3::ZERO, 20.0).body.height_or(standing),
        ducked.body.height_or(standing)
    );
    assert_eq!(world.body.height_or(7.), 7.);
}

fn floor(y: f32) -> Vec<[[f32; 3]; 3]> {
    vec![
        [[-20.0, y, -20.0], [20.0, y, 20.0], [20.0, y, -20.0]],
        [[-20.0, y, -20.0], [-20.0, y, 20.0], [20.0, y, 20.0]],
    ]
}
/// A wall across x = `x`, two units thick, from the floor up.
fn wall(x: f32) -> Arc<CollisionMesh> {
    let (near, far) = (x, x + 2.0);
    Arc::new(
        CollisionMesh::new([
            [[near, 0.0, -10.0], [near, 20.0, -10.0], [near, 20.0, 10.0]],
            [[near, 0.0, -10.0], [near, 20.0, 10.0], [near, 0.0, 10.0]],
            [[far, 0.0, -10.0], [far, 20.0, 10.0], [far, 20.0, -10.0]],
            [[far, 0.0, -10.0], [far, 0.0, 10.0], [far, 20.0, 10.0]],
        ])
        .unwrap(),
    )
}

#[test]
fn a_contact_names_the_nearest_door_carrier_or_nothing() {
    let mut world = CollisionWorld::new(floor(0.0)).unwrap();
    world.set_door_obstacles(vec![(7, wall(8.0))]);
    world.set_spawn_obstacles(vec![(50, wall(4.0))]);
    let feet = Vec3::new(0.0, 0.0, 0.0);
    let contact = world
        .first_contact(feet, Vec3::X * 12.0, 6.0)
        .expect("the carrier stands nearer");
    assert_eq!(contact.obstacle, Obstacle::Carrier(50));
    assert!(contact.normal.x > 0.9, "{:?}", contact.normal);
    assert!((0.0..1.0).contains(&contact.time_of_impact));
    world.set_spawn_obstacles(Vec::new());
    assert_eq!(
        world
            .first_contact(feet, Vec3::X * 12.0, 6.0)
            .map(|c| c.obstacle),
        Some(Obstacle::Door(7))
    );
    assert!(world.first_contact(feet, -Vec3::X * 5.0, 6.0).is_none());
    assert!(world.first_contact(feet, Vec3::ZERO, 6.0).is_none());
}

#[test]
fn a_doors_nearest_point_lies_on_its_leaf() {
    let mut world = CollisionWorld::new(floor(0.0)).unwrap();
    world.set_door_obstacles(vec![(7, wall(8.0))]);
    let near = world.door_point(7, Vec3::new(3.0, 2.0, 1.0)).unwrap();
    assert!(near.distance(Vec3::new(8.0, 2.0, 1.0)) < 1e-4, "{near}");
    assert_eq!(world.door_point(8, Vec3::ZERO), None);
}

#[test]
fn object_passthrough_filters_closed_doors_while_preserving_lifts_carriers_and_terrain() {
    let mut world = CollisionWorld::new(floor(0.0)).unwrap();
    world.set_door_obstacles(vec![(1, wall(4.0)), (2, wall(9.0))]);
    let first = |world: &CollisionWorld| {
        world
            .first_contact(Vec3::ZERO, Vec3::X * 15.0, 6.0)
            .map(|c| c.obstacle)
    };
    let view = world.for_object_passthrough(None, |id| id == 2);
    assert_eq!(first(&world), Some(Obstacle::Door(1)));
    assert_eq!(first(&view), Some(Obstacle::Door(2)));
    assert_eq!(
        view.ground(Vec3::ZERO, 1.0, 1.0),
        world.ground(Vec3::ZERO, 1.0, 1.0)
    );
    world.set_spawn_obstacles(vec![(3, wall(7.0))]);
    let empty = ZoneTerrain::new(&[]).unwrap();
    let view = world.for_object_passthrough(Some(&empty), |_| false);
    assert!(view.ground(Vec3::ZERO, 1.0, 1.0).is_none());
    assert_eq!(first(&view), Some(Obstacle::Carrier(3)));
    assert_eq!(first(&world), Some(Obstacle::Door(1)));
    // A ladder is placed in the zone too: the bare ground's faces have the
    // numbers its had, and are no ladder's.
    let ladder = 0..2;
    let world = world.with_ladders([ladder]);
    let bare = ZoneTerrain::new(&floor(0.0)).unwrap();
    let view = world.for_object_passthrough(Some(&bare), |_| false);
    assert!(world.is_ladder(Obstacle::Terrain, 0));
    assert!(!view.is_ladder(Obstacle::Terrain, 0));
}

#[test]
fn placement_checks_require_a_nearby_surface_and_no_lower_floor() {
    let level = CollisionWorld::new(floor(0.0)).unwrap();
    let below = Vec3::Y * -5.0;
    assert!(level.floor_above_placement(below, 1.0, 7.0).unwrap().abs() < 0.001);
    assert!(level.floor_above_placement(below, 1.0, 4.0).is_none());
    // A surface already in the native probe's reach stays on the
    // ordinary collision path.
    assert!(
        level
            .floor_above_placement(Vec3::Y * -0.5, 1.0, 7.0)
            .is_none()
    );
    assert!(
        level
            .floor_above_placement(Vec3::Y * 12.0, 1.0, 7.0)
            .is_none()
    );
    assert!(
        level
            .floor_above_placement(below + Vec3::X * 20.0, 1.0, 7.0)
            .is_none()
    );

    let layers = CollisionWorld::new(floor(-18.0).into_iter().chain(floor(0.0))).unwrap();
    assert!(layers.floor_above_placement(below, 1.0, 7.0).is_none());
}

#[test]
fn view_rays_use_nearest_static_or_dynamic_solid_and_respect_range() {
    let mut world = CollisionWorld::new(floor(0.0)).unwrap();
    let origin = Vec3::Y * 10.0;
    assert!((world.ray_distance(origin, -Vec3::Y, 20.0).unwrap() - 10.0).abs() < 0.001);
    world.set_obstacles(vec![Arc::new(CollisionMesh::new(floor(3.0)).unwrap())]);
    assert!((world.ray_distance(origin, -Vec3::Y, 20.0).unwrap() - 7.0).abs() < 0.001);
    assert!(world.ray_distance(origin, -Vec3::Y, 6.0).is_none());
    assert!(world.ray_distance(origin, Vec3::Y, 20.0).is_none());
    assert!(world.ray_distance(origin, Vec3::ZERO, 20.0).is_none());
    assert!(
        world
            .ray_distance(origin, Vec3::splat(f32::NAN), 20.0)
            .is_none()
    );
}

#[test]
fn pressing_or_sliding_into_a_door_never_releases_it() {
    // A box of door walls 8 across; the player walks from its middle
    // straight at a wall, into a corner, sliding shallowly along a wall
    // and wobbling sideways, at strides from 0.01 to 3, and is never left
    // overlapping it, at their own height or a taller or shorter one.
    let mut triangles = Vec::new();
    for (a, b) in [
        ([-4.0, -4.0], [4.0, -4.0]),
        ([4.0, -4.0], [4.0, 4.0]),
        ([4.0, 4.0], [-4.0, 4.0]),
        ([-4.0, 4.0], [-4.0, -4.0]),
    ] {
        let low = |p: [f32; 2]| [p[0], 0.0, p[1]];
        let high = |p: [f32; 2]| [p[0], 12.0, p[1]];
        triangles.push([low(a), low(b), high(b)]);
        triangles.push([low(a), high(b), high(a)]);
    }
    let mut world = CollisionWorld::new(floor(0.0)).unwrap();
    world.set_door_obstacles_with(vec![(
        1,
        Arc::new(CollisionMesh::new(triangles).unwrap()),
        Solidity::BOTH,
    )]);
    let directions = [
        Vec3::X,
        Vec3::new(1.0, 0.0, 1.0),
        Vec3::new(1.0, 0.0, 0.05),
        Vec3::new(0.05, 0.0, -1.0),
        Vec3::new(-1.0, 0.0, 0.3),
    ];
    for direction in directions {
        // Each stride with at least 200 steps, and enough to cross the box.
        for (stride, steps) in [
            (0.01, 600),
            (0.1, 200),
            (0.5, 200),
            (1.0, 200),
            (2.0, 200),
            (3.0, 200),
        ] {
            let mut feet = Vec3::ZERO;
            for step in 0..steps {
                // Every other step wobbles sideways.
                let wobble = if step % 2 == 0 { 0.3 } else { -0.3 };
                let toward = (direction + Vec3::new(-direction.z, 0.0, direction.x) * wobble)
                    .normalize()
                    * stride;
                feet = world.step(feet, toward, 6.0);
                for height in [3.0, 6.0, 6.5, 9.0] {
                    assert!(
                        world.releasing_overlapped_doors(feet, height).is_none(),
                        "{direction} by {stride}, step {step}, at {feet} for {height}"
                    );
                }
            }
            // The walk did reach the walls: within a radius and the skin.
            assert!(
                feet.x.abs().max(feet.z.abs()) > 3.5,
                "{direction} by {stride}: {feet}"
            );
        }
    }
}

#[test]
fn a_door_that_moved_into_the_body_lets_it_walk_out_but_still_holds_it_up() {
    // A box of walls 8 across, a door, dropped around a player at the
    // origin, who could not otherwise take a step.
    let walls = |half: f32| {
        let mut triangles = Vec::new();
        for (a, b) in [
            ([-half, -half], [half, -half]),
            ([half, -half], [half, half]),
            ([half, half], [-half, half]),
            ([-half, half], [-half, -half]),
        ] {
            let low = |p: [f32; 2]| [p[0], 0.0, p[1]];
            let high = |p: [f32; 2]| [p[0], 10.0, p[1]];
            triangles.push([low(a), low(b), high(b)]);
            triangles.push([low(a), high(b), high(a)]);
        }
        Arc::new(CollisionMesh::new(triangles).unwrap())
    };
    let mut world = CollisionWorld::new(floor(0.0)).unwrap();
    let feet = Vec3::new(3.8, 0.0, 0.0);
    world.set_door_obstacles_with(vec![(1, walls(4.0), Solidity::BOTH)]);
    assert!(world.step(feet, Vec3::X, 6.0).x - feet.x < 0.01);
    let released = world.releasing_overlapped_doors(feet, 6.0).unwrap();
    assert!(released.step(feet, Vec3::X, 6.0).x - feet.x > 0.9);
    // Clear of it, or only standing on a door's floor, nothing changes.
    assert!(world.releasing_overlapped_doors(Vec3::ZERO, 6.0).is_none());
    let mut deck = CollisionWorld::new(floor(0.0)).unwrap();
    deck.set_door_obstacles_with(vec![(
        1,
        Arc::new(CollisionMesh::new(floor(1.0)).unwrap()),
        Solidity::BOTH,
    )]);
    assert!(deck.releasing_overlapped_doors(Vec3::Y, 6.0).is_none());
}

#[test]
fn a_portcullis_coming_down_on_a_player_under_it_lets_them_walk_out_either_way() {
    // Bars of one plane across x = 0, every face a wall (a door's
    // passable faces too), come down around a player standing in the
    // gateway: they may step out on either side, and once clear the bars
    // stop them again (reviewer W2, recording checklist 6.439).
    let bars = Arc::new(
        CollisionMesh::new(vec![
            [[0.0, 0.0, -5.0], [0.0, 0.0, 5.0], [0.0, 10.0, 5.0]],
            [[0.0, 0.0, -5.0], [0.0, 10.0, 5.0], [0.0, 10.0, -5.0]],
        ])
        .unwrap(),
    );
    let mut world = CollisionWorld::new(floor(0.0)).unwrap();
    world.set_door_obstacles_with(vec![(
        1,
        bars,
        Solidity {
            floor: false,
            wall: true,
        },
    )]);
    // Unreleased, the one-sided plane would hold them on its back side.
    assert!(world.step(Vec3::ZERO, Vec3::X * 3.0, 6.0).x < 0.01);
    let released = world.releasing_overlapped_doors(Vec3::ZERO, 6.0).unwrap();
    for direction in [Vec3::X, -Vec3::X] {
        let out = released.step(Vec3::ZERO, direction * 3.0, 6.0);
        assert!(out.distance(direction * 3.0) < 0.01, "stepped out to {out}");
    }
    let clear = Vec3::new(3.0, 0.0, 0.0);
    assert!(world.releasing_overlapped_doors(clear, 6.0).is_none());
    assert!(world.step(clear, -Vec3::X * 6.0, 6.0).x > 0.0);
}

#[test]
fn a_door_holds_the_player_up_or_stops_them_only_as_its_solidity_says() {
    let wall = || {
        Arc::new(
            CollisionMesh::new([
                [[0.5, 0.0, -10.0], [0.5, 10.0, -10.0], [0.5, 10.0, 10.0]],
                [[0.5, 0.0, -10.0], [0.5, 10.0, 10.0], [0.5, 0.0, 10.0]],
            ])
            .unwrap(),
        )
    };
    let deck = || Arc::new(CollisionMesh::new(floor(1.0)).unwrap());
    let mut world = CollisionWorld::new(floor(0.0)).unwrap();
    let only = |floor, wall| Solidity { floor, wall };
    world.set_door_obstacles_with(vec![
        (1, deck(), only(true, false)),
        (2, wall(), only(false, true)),
    ]);
    assert!((world.ground(Vec3::Y * 1.5, 0.8, 1.5).unwrap() - 1.0).abs() < 0.001);
    assert_eq!(world.ground_door(Vec3::Y * 1.5, 0.8, 1.5), Some(1));
    assert!(world.step(Vec3::Y * 1.0, Vec3::X, 6.0).x < 0.5);
    // A deck that is no floor holds no one up, and a wall that is no
    // wall stops no one; the zone below still does.
    world.set_door_obstacles_with(vec![
        (1, deck(), only(false, true)),
        (2, wall(), only(true, false)),
    ]);
    assert!(world.ground(Vec3::Y * 1.5, 0.8, 1.0).is_none());
    assert_eq!(world.ground_door(Vec3::Y * 0.5, 0.8, 1.5), None);
    assert!(world.ground(Vec3::Y * 0.5, 0.8, 1.5).unwrap().abs() < 0.001);
    assert!(world.step(Vec3::Y * 1.0, Vec3::X, 6.0).x > 0.9);
}

#[test]
fn replaceable_obstacles_block_sweeps_and_supply_ground_without_stale_geometry() {
    let mut world = CollisionWorld::new(floor(0.0)).unwrap();
    let wall = Arc::new(
        CollisionMesh::new([
            [[0.5, 0.0, -10.0], [0.5, 10.0, -10.0], [0.5, 10.0, 10.0]],
            [[0.5, 0.0, -10.0], [0.5, 10.0, 10.0], [0.5, 0.0, 10.0]],
        ])
        .unwrap(),
    );
    let platform = Arc::new(CollisionMesh::new(floor(0.5)).unwrap());
    world.set_obstacles(vec![platform, wall]);
    assert!((world.ground(Vec3::ZERO, 0.8, 1.5).unwrap() - 0.5).abs() < 0.001);
    let contact = world.step(Vec3::ZERO, Vec3::X, 6.0);
    assert!(contact.x >= 0.0 && contact.x < 0.1, "{contact:?}");
    world.set_obstacles(Vec::new());
    assert!(world.ground(Vec3::ZERO, 0.8, 1.5).unwrap().abs() < 0.001);
    assert!(world.step(Vec3::ZERO, Vec3::X, 6.0).distance(Vec3::X) < 0.001);
    assert!(world.step(Vec3::new(19.9, 0.0, 0.0), Vec3::X, 6.0).x <= 20.4);
}

#[test]
fn roof_cannot_capture_a_character_walking_below_it() {
    let world = CollisionWorld::new(floor(0.0).into_iter().chain(floor(10.0))).unwrap();
    assert!(world.ground(Vec3::ZERO, 0.8, 1.5).unwrap().abs() < 0.001);
    assert!(
        world
            .step(Vec3::ZERO, Vec3::X * 0.2, 6.0)
            .distance(Vec3::X * 0.2)
            < 0.001
    );
}
#[test]
fn capsule_stops_at_a_thin_wall_and_at_a_cliff() {
    let wall = [
        [[0.5, 0.0, -10.0], [0.5, 10.0, -10.0], [0.5, 10.0, 10.0]],
        [[0.5, 0.0, -10.0], [0.5, 10.0, 10.0], [0.5, 0.0, 10.0]],
    ];
    let world = CollisionWorld::new(floor(0.0).into_iter().chain(wall)).unwrap();
    let contact = world.step(Vec3::ZERO, Vec3::X, 6.0);
    assert!(contact.x >= 0.0 && contact.x < 0.1);
    let edge = world.step(Vec3::new(-19.9, 0.0, 0.0), -Vec3::X, 6.0);
    assert!(edge.x < -20.39 && edge.x >= -20.4, "{edge:?}");
    let repeated = world.step(edge, -Vec3::X, 6.0);
    assert!(repeated.x >= -20.4, "{repeated:?}");
}
#[test]
fn sliding_down_a_slope_stays_inside_one_grounded_packet_height_budget() {
    let slope = floor(0.0)
        .into_iter()
        .map(|triangle| triangle.map(|[x, _, z]| [x, 0.4 * x - 0.8 * z, z]));
    let wall = [
        [[1.9, -20.0, -20.0], [1.9, 20.0, -20.0], [1.9, 20.0, 20.0]],
        [[1.9, -20.0, -20.0], [1.9, 20.0, 20.0], [1.9, -20.0, 20.0]],
    ];
    let world = CollisionWorld::new(slope.chain(wall)).unwrap();
    let position = world.step(Vec3::ZERO, Vec3::new(3.0, 0.0, 3.0), 6.0);
    assert!(position.x > 0.0 && position.z > 0.0, "{position:?}");
    assert!(position.y.abs() <= MAX_GROUNDED_STEP, "{position:?}");
    let start = std::time::Instant::now();
    let now = start + std::time::Duration::from_millis(100);
    let mut guard =
        eq_network_game::movement::MovementGuard::new(7, crate::WorldPosition::default(), start);
    guard.set_speed(Some(60.0), start);
    let request = Stamp {
        session_id: 7,
        created: now,
    }
    .on(eq_network_game::movement::MovementRequest::new(
        eq_network_game::movement::MovementMode::Forward,
        crate::world_position(position.to_array(), 0.0),
    ));
    assert!(guard.accept(request.as_ref(), now).is_ok());
}

#[test]
fn diagonal_contact_slides_without_crossing_wall_or_gaining_distance() {
    let wall = [
        [[0.5, 0.0, -10.0], [0.5, 10.0, -10.0], [0.5, 10.0, 10.0]],
        [[0.5, 0.0, -10.0], [0.5, 10.0, 10.0], [0.5, 0.0, 10.0]],
    ];
    let world = CollisionWorld::new(floor(0.0).into_iter().chain(wall)).unwrap();
    let requested = Vec3::new(1.0, 0.0, 1.0);
    let position = world.step(Vec3::ZERO, requested, 6.0);
    assert!(position.x >= 0.0 && position.x < 0.1, "{position:?}");
    assert!(position.z > 0.9, "{position:?}");
    assert!(position.length() <= requested.length());
    let next = world.step(position, requested, 6.0);
    assert!(next.x < 0.1 && next.z > 1.8, "{next:?}");
}
#[test]
fn starting_in_contact_refuses_only_moves_that_go_deeper() {
    let wall = [
        [[0.5, 0.0, -10.0], [0.5, 10.0, -10.0], [0.5, 10.0, 10.0]],
        [[0.5, 0.0, -10.0], [0.5, 10.0, 10.0], [0.5, 0.0, 10.0]],
    ];
    let world = CollisionWorld::new(floor(0.0).into_iter().chain(wall)).unwrap();
    // Inside the sweep's contact margin, then overlapping the wall slightly.
    for gap in [0.01, -0.02] {
        let start = Vec3::new(0.1 - gap, 0.0, 0.0);
        let clearance = world.clearance(start, 6.0, 1.0).unwrap();
        assert!((clearance - gap).abs() < 0.001, "{clearance}");
        let away = world.step(start, -Vec3::X * 0.5, 6.0);
        assert!(away.distance(start - Vec3::X * 0.5) < 0.001, "{away:?}");
        let along = world.step(start, Vec3::Z * 0.5, 6.0);
        assert!(along.distance(start + Vec3::Z * 0.5) < 0.001, "{along:?}");
        let into = world.step(start, Vec3::X * 0.5, 6.0);
        assert!(into.x <= start.x + 0.000_1, "{into:?}");
        let diagonal = world.step(start, Vec3::new(0.5, 0.0, 0.5), 6.0);
        assert!(diagonal.x <= start.x + 0.000_1, "{diagonal:?}");
        assert!(diagonal.z > 0.49, "{diagonal:?}");
        // Online falls walk through the airborne controller instead.
        let online = AirborneController::default().step(
            &world,
            start,
            PROVISIONAL_PHYSICS,
            MotionStep {
                horizontal: -Vec3::X * 0.5,
                jump: false,
                seconds: 0.05,
                height: 6.0,
            },
        );
        assert!(online.distance(start - Vec3::X * 0.5) < 0.001, "{online:?}");
    }
}

#[test]
fn sliding_into_a_corner_cannot_cross_either_wall() {
    let walls = [
        [[0.5, 0.0, -10.0], [0.5, 10.0, -10.0], [0.5, 10.0, 10.0]],
        [[0.5, 0.0, -10.0], [0.5, 10.0, 10.0], [0.5, 0.0, 10.0]],
        [[-10.0, 0.0, 0.5], [10.0, 10.0, 0.5], [-10.0, 10.0, 0.5]],
        [[-10.0, 0.0, 0.5], [10.0, 0.0, 0.5], [10.0, 10.0, 0.5]],
    ];
    let world = CollisionWorld::new(floor(0.0).into_iter().chain(walls)).unwrap();
    let mut position = Vec3::ZERO;
    for _ in 0..10 {
        position = world.step(position, Vec3::new(1.0, 0.0, 1.0), 6.0);
        assert!(position.x < 0.1 && position.z < 0.1, "{position:?}");
    }
}

#[test]
fn a_face_at_any_angle_under_the_feet_is_floor_at_its_height() {
    // Faces of 30, 55 and 80 degrees, rising along +x from x 0: each is
    // floor straight under the feet, as both programs' floor finders
    // take it, discarding the normal (Decompile R-s, 11-01).
    for degrees in [30.0_f32, 55.0, 80.0] {
        let rise = degrees.to_radians().tan() * 10.0;
        let world = CollisionWorld::new([
            [[0.0, 0.0, -20.0], [10.0, rise, 20.0], [10.0, rise, -20.0]],
            [[0.0, 0.0, -20.0], [0.0, 0.0, 20.0], [10.0, rise, 20.0]],
        ])
        .unwrap();
        let at = Vec3::new(5.0, rise * 0.5, 0.0);
        for floor in [
            world.ground(at, 0.1, 0.1),
            world.nearest_ground(at, 0.1, 0.1),
        ] {
            assert!(
                floor.is_some_and(|y| (y - at.y).abs() < 0.001),
                "{degrees}: {floor:?}"
            );
        }
    }
}

#[test]
fn ground_query_includes_its_exact_lower_boundary_without_extending_the_budget() {
    let world = CollisionWorld::new(floor(0.0)).unwrap();
    assert!(world.ground(Vec3::Y * 2.0, 2.0, 2.0).is_some());
    assert!(world.ground(Vec3::Y * 2.0005, 2.0, 2.0).is_none());
}

#[test]
fn one_unit_stair_can_be_climbed_but_not_through_a_low_ceiling() {
    let stair = [
        [[0.0, 1.0, -10.0], [10.0, 1.0, 10.0], [10.0, 1.0, -10.0]],
        [[0.0, 1.0, -10.0], [0.0, 1.0, 10.0], [10.0, 1.0, 10.0]],
        [[0.0, 0.0, -10.0], [0.0, 1.0, -10.0], [0.0, 1.0, 10.0]],
        [[0.0, 0.0, -10.0], [0.0, 1.0, 10.0], [0.0, 0.0, 10.0]],
    ];
    let start = Vec3::new(-0.8, 0.0, 0.0);
    let world = CollisionWorld::new(floor(0.0).into_iter().chain(stair)).unwrap();
    let end = world.step(start, Vec3::X * 1.6, 6.0);
    assert!(end.distance(Vec3::new(0.8, 1.0, 0.0)) < 0.001, "{end:?}");
    let mut incremental = start;
    for _ in 0..16 {
        incremental = world.step(incremental, Vec3::X * 0.1, 6.0);
    }
    assert!(incremental.distance(end) < 0.001, "{incremental:?}");
    let covered =
        CollisionWorld::new(floor(0.0).into_iter().chain(stair).chain(floor(7.0))).unwrap();
    let blocked = covered.step(start, Vec3::X * 1.6, 6.0);
    assert!(blocked.x < 0.0, "{blocked:?}");
}

/// The walk a step on the ground makes, as the airborne controller
/// calls it: a fixed 3.15-unit climb for these fixtures and the
/// on-ground tolerance.
const STANDING: Support = Support::Optional {
    drop: 0.501,
    climb: 3.15,
};

/// A face rising toward -x at `degrees` through the origin.
fn steep_face(degrees: f32) -> CollisionWorld {
    let rise = 20.0 * degrees.to_radians().tan();
    CollisionWorld::new(quad(
        [20.0, -rise, -20.0],
        [-20.0, rise, -20.0],
        [-20.0, rise, 20.0],
        [20.0, -rise, 20.0],
    ))
    .unwrap()
}

#[test]
fn a_step_climbs_a_steep_face_at_pace_until_its_reach_runs_out() {
    // No angle stops a step on a face: the programs take a floor at any
    // angle (R-z), and what one step climbs is its reach alone (6.344).
    // The capsule, lifted over the feet, never touches a face below
    // about 70°, so a run (1.6 a step) and a walk (0.6) go at full pace
    // while the rise they need is within the 3.15, and past it go only
    // as far as the reach allows. Feet left inside the face, as a
    // server's move can leave them, climb the same.
    for degrees in [45.0_f32, 50.0, 55.0, 60.0, 65.0, 70.0, 75.0, 80.0, 85.0] {
        let world = steep_face(degrees);
        let slope = degrees.to_radians().tan();
        for (pace, sunk) in [(1.6_f32, 0.0_f32), (0.6, 0.0), (1.6, 1.0), (0.6, 1.0)] {
            // On the floor the footprint stands on: the face under its
            // uphill edge.
            let feet = Vec3::new(0.0, SUPPORT_SPREAD * slope - sunk, 0.0);
            let next = world.walk(feet, -Vec3::X * pace, 6.0, STANDING);
            let (moved, rise) = (feet.x - next.x, next.y - feet.y);
            let case = format!("{degrees}° at {pace}, {sunk} in: moved {moved}, rose {rise}");
            assert!(rise <= 3.15 + 0.001, "{case}");
            // Never under the face beneath the feet.
            assert!(next.y >= -next.x * slope - sunk - 0.001, "{case}");
            if (pace * slope + sunk) <= 3.15 {
                assert!((moved - pace).abs() < 0.001, "{case}");
            } else {
                assert!(moved < pace - 0.1, "{case}");
            }
        }
    }
    // 50° and 60° at a run: full pace, as the reach rule has them.
    for degrees in [50.0_f32, 60.0] {
        let world = steep_face(degrees);
        let feet = Vec3::new(0.0, SUPPORT_SPREAD * degrees.to_radians().tan(), 0.0);
        let next = world.walk(feet, -Vec3::X * 1.6, 6.0, STANDING);
        assert!((feet.x - next.x - 1.6).abs() < 0.001, "{degrees}°: {next}");
    }
}

#[test]
fn a_step_up_a_face_that_steepens_slows_only_by_its_reach() {
    // 50° up to a crease, then a steeper face: the stride stops where
    // the rise passes the step's reach, not at the crease; at 85° a
    // 0.4 stride already rises past it, so the step stops there.
    for steep in [60.0_f32, 70.0, 80.0, 85.0] {
        let (lower, upper) = (50.0_f32.to_radians().tan(), steep.to_radians().tan());
        let top = 10.0 * upper;
        let mut triangles = quad(
            [0.0, 0.0, -20.0],
            [-10.0, top, -20.0],
            [-10.0, top, 20.0],
            [0.0, 0.0, 20.0],
        )
        .to_vec();
        triangles.extend(quad(
            [20.0, -20.0 * lower, -20.0],
            [0.0, 0.0, -20.0],
            [0.0, 0.0, 20.0],
            [20.0, -20.0 * lower, 20.0],
        ));
        let world = CollisionWorld::new(triangles).unwrap();
        let mut feet = Vec3::new(1.0, 0.0, 0.0);
        let mut climbed = Vec::new();
        for _ in 0..6 {
            let next = world.walk(feet, -Vec3::X * 1.6, 6.0, STANDING);
            assert!(
                next.y - feet.y <= 3.15 + 0.001,
                "{steep}°: {feet} to {next}"
            );
            climbed.push(feet.x - next.x);
            feet = next;
        }
        // Past the crease each step moves on, as far as the reach allows.
        if steep < 85.0 {
            assert!(feet.x < -0.2, "{steep}°: {climbed:?}");
        } else {
            assert!(feet.x > -0.2, "{steep}°: {climbed:?}");
        }
        let reach = 3.15 / upper;
        assert!(
            climbed[2..]
                .iter()
                .all(|moved| *moved <= reach.min(1.6) + 0.001),
            "{steep}°: {climbed:?} within {reach}"
        );
    }
}

#[test]
fn a_step_stops_at_a_wall_whatever_its_reach() {
    // A vertical face taller than the reach is a wall: the step stops
    // at it, and moving on along it slides.
    let wall = quad(
        [-1.0, 0.0, -10.0],
        [-1.0, 20.0, -10.0],
        [-1.0, 20.0, 10.0],
        [-1.0, 0.0, 10.0],
    );
    let world = CollisionWorld::new(floor(0.0).into_iter().chain(wall)).unwrap();
    let blocked = world.walk(Vec3::ZERO, -Vec3::X * 1.6, 6.0, STANDING);
    assert!(
        blocked.x > -1.0 + CAPSULE_RADIUS - 0.001 && blocked.y.abs() < 0.001,
        "{blocked}"
    );
    let again = world.walk(blocked, -Vec3::X * 1.6, 6.0, STANDING);
    assert!(again.x > -1.0 + CAPSULE_RADIUS - 0.001, "{again}");
    let along = world.walk(blocked, Vec3::new(-1.6, 0.0, 1.6), 6.0, STANDING);
    assert!(
        along.x > -1.0 + CAPSULE_RADIUS - 0.001 && along.z > 1.0,
        "{along}"
    );
}

fn quad(a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]) -> [[[f32; 3]; 3]; 2] {
    [[a, b, c], [a, c, d]]
}

/// Open stairs rising along +x from a floor at y 0: `steps` risers of `rise`
/// on `tread`-deep treads, the last tread running on to x 60.
fn stairs(rise: f32, tread: f32, steps: u8) -> CollisionWorld {
    let mut triangles = quad(
        [-30.0, 0.0, -30.0],
        [-30.0, 0.0, 30.0],
        [0.0, 0.0, 30.0],
        [0.0, 0.0, -30.0],
    )
    .to_vec();
    for step in 0..steps {
        let x = f32::from(step) * tread;
        let (low, high) = (rise * f32::from(step), rise * f32::from(step + 1));
        let end = if step + 1 == steps { 60.0 } else { x + tread };
        triangles.extend(quad(
            [x, low, -30.0],
            [x, low, 30.0],
            [x, high, 30.0],
            [x, high, -30.0],
        ));
        triangles.extend(quad(
            [x, high, -30.0],
            [x, high, 30.0],
            [end, high, 30.0],
            [end, high, -30.0],
        ));
    }
    CollisionWorld::new(triangles).unwrap()
}

#[test]
fn samples_of_any_length_climb_stairs_within_the_height_budget() {
    for (rise, tread) in [(1.0, 0.6), (1.5, 1.0), (1.3, 1.9), (2.0, 1.5)] {
        let world = stairs(rise, tread, 4);
        let top = 4.0 * rise;
        for sample in [0.3, 1.5, 3.0, 7.5] {
            for start in 0..10_u8 {
                let mut feet = Vec3::new(-3.0 + f32::from(start) * 0.13, 0.0, 0.0);
                for _ in 0..100 {
                    let next = world.step(feet, Vec3::X * sample, 6.0);
                    assert!(
                        (next.y - feet.y).abs() <= MAX_GROUNDED_STEP + 0.001,
                        "rise {rise} tread {tread} sample {sample}: {feet:?} -> {next:?}"
                    );
                    feet = next;
                }
                assert!(
                    feet.x > 15.0 && (feet.y - top).abs() < 0.01,
                    "rise {rise} tread {tread} sample {sample} start {start}: {feet:?}"
                );
            }
        }
    }
}

#[test]
fn stepping_off_a_riser_lands_on_the_floor_below() {
    for riser in [0.5, 1.0, 1.5, 2.0] {
        let mut triangles = floor(0.0);
        triangles.extend(quad(
            [-20.0, riser, -10.0],
            [-20.0, riser, 10.0],
            [0.0, riser, 10.0],
            [0.0, riser, -10.0],
        ));
        triangles.extend(quad(
            [0.0, 0.0, -10.0],
            [0.0, riser, -10.0],
            [0.0, riser, 10.0],
            [0.0, 0.0, 10.0],
        ));
        let world = CollisionWorld::new(triangles).unwrap();
        for sample in [0.5, 1.5, 3.0, 4.5] {
            for start in 0..10_u8 {
                let mut feet = Vec3::new(-3.0 + f32::from(start) * 0.137, riser, 0.0);
                for _ in 0..30 {
                    feet = world.step(feet, Vec3::X * sample, 6.0);
                    // Never left between the two floors.
                    assert!(
                        feet.y.abs() < 0.001 || (feet.y - riser).abs() < 0.001,
                        "riser {riser} sample {sample}: {feet:?}"
                    );
                }
                assert!(
                    feet.x > 5.0 && feet.y.abs() < 0.001,
                    "riser {riser}: {feet:?}"
                );
            }
        }
    }
}

#[test]
fn diagonal_motion_and_long_frames_do_not_increase_speed() {
    let straight = displacement(Vec3::X, 6.0, 0.05);
    let diagonal = displacement(Vec3::X + Vec3::Z, 6.0, 4.0);
    assert!((straight.length() - diagonal.length()).abs() < 0.0001);
    assert!(displacement(Vec3::X, f32::NAN, 1.0).length() < 0.0001);
}
