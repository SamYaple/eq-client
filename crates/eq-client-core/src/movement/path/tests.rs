use super::*;
use std::sync::Arc;

fn quad(a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]) -> [[[f32; 3]; 3]; 2] {
    [[a, b, c], [a, c, d]]
}

fn run(world: &CollisionWorld, start: Vec3, goal: Vec3) -> PathProgress {
    search(
        PathSearch::new(start, goal, 2.0, 6.0).with_drops(crate::movement::HARMLESS_DROP),
        world,
    )
}

fn search(mut search: PathSearch, world: &CollisionWorld) -> PathProgress {
    loop {
        match search.advance(world, 64) {
            PathProgress::Searching => (),
            done => return done,
        }
    }
}

fn found(world: &CollisionWorld, start: Vec3, goal: Vec3) -> Vec<Vec3> {
    let PathProgress::Found(path) = run(world, start, goal) else {
        panic!("expected a path");
    };
    path
}

/// Every leg is walkable from the one before it, as the follower walks it.
fn assert_walkable(world: &CollisionWorld, start: Vec3, legs: &[Vec3]) {
    let mut previous = start;
    for feet in legs {
        assert!(
            walk(world, previous, Vec2::new(feet.x, feet.z), 6.0).is_some(),
            "{previous:?} to {feet:?} in {legs:?}"
        );
        previous = *feet;
    }
}

fn floor() -> Vec<[[f32; 3]; 3]> {
    quad(
        [-30.0, 0.0, -30.0],
        [-30.0, 0.0, 30.0],
        [30.0, 0.0, 30.0],
        [30.0, 0.0, -30.0],
    )
    .to_vec()
}

/// Ground along x from 0 to 1,000, with a hill at x = 500: up 6 over 10,
/// then down 6 over 10, about 31 degrees, within the slope limit.
fn hill() -> CollisionWorld {
    let ground = [
        (0.0, 0.0),
        (500.0, 0.0),
        (510.0, 6.0),
        (520.0, 0.0),
        (1000.0, 0.0),
    ];
    let triangles: Vec<_> = ground
        .windows(2)
        .flat_map(|pair| {
            let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
            quad([x0, y0, -5.0], [x0, y0, 5.0], [x1, y1, 5.0], [x1, y1, -5.0])
        })
        .collect();
    CollisionWorld::new(triangles).unwrap()
}

#[test]
fn a_walk_of_any_length_follows_the_ground_a_unit_at_a_time() {
    let world = hill();
    for (from, to) in [(480.0, 540.0), (100.0, 900.0), (0.5, 999.5)] {
        let end = walk(&world, Vec3::new(from, 0.0, 0.0), Vec2::new(to, 0.0), 6.0);
        assert!(
            end.is_some_and(|end| (end.x - to).abs() < LANDING && end.y.abs() < 0.01),
            "{from} to {to}: {end:?}"
        );
    }
}

#[test]
fn a_search_passes_an_openable_door_paying_its_toll_and_keeps_the_hop_through_it() {
    // A wall across z = 0 whose only doorway, 10 < x < 14, door 3 shuts.
    let mut triangles = floor();
    for (from, to) in [(-30.0, 10.0), (14.0, 30.0)] {
        triangles.extend(quad(
            [from, 0.0, 0.0],
            [to, 0.0, 0.0],
            [to, 10.0, 0.0],
            [from, 10.0, 0.0],
        ));
    }
    let mut world = CollisionWorld::new(triangles).unwrap();
    let door = super::super::CollisionMesh::new(quad(
        [10.0, 0.0, 0.0],
        [14.0, 0.0, 0.0],
        [14.0, 10.0, 0.0],
        [10.0, 10.0, 0.0],
    ))
    .unwrap();
    world.set_door_obstacles(vec![(3, std::sync::Arc::new(door))]);
    let (start, goal) = (Vec3::new(12.0, 0.0, -10.0), Vec3::new(12.0, 0.0, 10.0));
    assert_eq!(run(&world, start, goal), PathProgress::Failed);
    let mut search = PathSearch::new(start, goal, 1.0, 6.0).with_doors(vec![3]);
    let path = loop {
        match search.advance(&world, 256) {
            PathProgress::Searching => (),
            PathProgress::Found(path) => break path,
            PathProgress::Failed => panic!("expected a path through the door"),
        }
    };
    let doors = search.doors_along();
    assert_eq!(doors.iter().flatten().collect::<Vec<_>>(), [&3]);
    let crossing = doors.iter().position(Option::is_some).unwrap();
    assert!(
        path[crossing].z >= 0.0 && path[crossing - 1].z < 0.0,
        "{path:?}"
    );
    // Straightening keeps the hop through the door and the position before it.
    let kept = straightened(&world, start, &path, 6.0);
    assert!(
        kept.contains(&crossing) && kept.contains(&(crossing - 1)),
        "{kept:?}"
    );
}

#[test]
fn a_clear_line_through_a_dip_can_be_longer_than_going_around() {
    let mut land = Vec::new();
    for (x, y, end, finish, width) in [
        (-48., 0., -10., 0., 24.),
        (-10., 0., 0., -15., 8.),
        (0., -15., 10., 0., 8.),
        (10., 0., 48., 0., 24.),
    ] {
        land.extend(quad(
            [x, y, -24.],
            [x, y, width],
            [end, finish, width],
            [end, finish, -24.],
        ));
    }
    land.extend(quad(
        [-10., 0., 8.],
        [-10., 0., 24.],
        [10., 0., 24.],
        [10., 0., 8.],
    ));
    let world = CollisionWorld::new(land).unwrap();
    let start = Vec3::new(-32., 0., 0.);
    let goal = Vec3::new(32., 0., 0.);
    assert!(clear_leg(&world, start, goal, 6.));
    let via = [Vec3::new(-10., 0., 13.), Vec3::new(10., 0., 13.), goal];
    assert_walkable(&world, start, &via);
    assert_eq!(straighten(&world, start, &via, 6.), via);
    // When the dip is already part of the way, there is no reason to ban it.
    let path = [
        Vec3::new(-10., 0., 0.),
        Vec3::new(0., -15., 0.),
        Vec3::new(10., 0., 0.),
        goal,
    ];
    assert_eq!(straighten(&world, start, &path, 6.), [goal]);
    // A single bend leaves a clear shot at the goal, back through the dip.
    let bend = [Vec3::new(0., 0., 17.), goal];
    assert!(clear_leg(&world, start, bend[0], 6.));
    assert!(clear_leg(&world, bend[0], goal, 6.));
    assert_eq!(straighten(&world, start, &bend, 6.), bend);
}

#[test]
fn a_grid_repair_cannot_walk_through_a_wide_thin_wall() {
    // The sweep against a large triangle can miss a second contact
    // when the first stopped only just clear of its face.
    let land = quad(
        [-14., 0., -3.],
        [-14., 0., 5.],
        [14., 0., 5.],
        [14., 0., -3.],
    );
    let open = CollisionWorld::new(land).unwrap();
    // Two angles exercise the ordinary stride and the fallback that
    // tries stepping off a ledge. The wall crosses the whole floor.
    for (skew, x) in [(11., 1.5), (11., 1.497), (11., 1.503), (15., 5.)] {
        let wall = quad(
            [300., -250., 1. - skew],
            [-300., -250., 1. + skew],
            [-300., 250., 1. + skew],
            [300., 250., 1. - skew],
        );
        let shut = CollisionWorld::new(land.into_iter().chain(wall)).unwrap();
        let a = Vec3::new(x, 0., -0.1);
        let b = a + 2. * Vec3::Z;
        // A capsule that sees only the front may leave through the back.
        let facing = shut.clone().with_low_clearance(1.5);
        assert!(walk_floor(&facing, b, Vec2::new(a.x, a.z), 6.).is_some());
        for drops in [0., crate::movement::HARMLESS_DROP] {
            let ask = |from, to| PathSearch::new(from, to, 0.5, 6.).with_drops(drops);
            assert!(matches!(search(ask(b, a), &facing), PathProgress::Found(_)));
            assert_eq!(
                search(ask(a, b), &facing),
                PathProgress::Failed,
                "front of the wall at {x}, skew {skew}, drop {drops}"
            );
        }
        for (start, goal) in [(a, b), (b, a)] {
            for drops in [0., crate::movement::HARMLESS_DROP] {
                let ask = || PathSearch::new(start, goal, 0.5, 6.).with_drops(drops);
                assert!(matches!(search(ask(), &open), PathProgress::Found(_)));
                assert_eq!(
                    search(ask(), &shut),
                    PathProgress::Failed,
                    "{start} toward {goal}, drop {drops}"
                );
            }
        }
    }
}

#[test]
fn an_open_floor_route_straightens_into_one_leg() {
    let world = CollisionWorld::new(floor()).unwrap();
    // Off the grid's eight directions, so the search returns a zigzag.
    let (start, goal) = (Vec3::new(-10.0, 0.0, -10.0), Vec3::new(13.0, 0.0, 1.0));
    let path = found(&world, start, goal);
    assert!(path.len() > 5, "{path:?}");
    let legs = straighten(&world, start, &path, 6.0);
    assert_eq!(legs, [*path.last().unwrap()]);
}

#[test]
fn a_route_along_a_wall_keeps_a_cell_off_it() {
    // A long wall across z = 0, with the start and goal one unit from it.
    let mut triangles = floor();
    triangles.extend(quad(
        [-30.0, 0.0, 0.0],
        [30.0, 0.0, 0.0],
        [30.0, 10.0, 0.0],
        [-30.0, 10.0, 0.0],
    ));
    let world = CollisionWorld::new(triangles).unwrap();
    let (start, goal) = (Vec3::new(-20.0, 0.0, -1.0), Vec3::new(20.0, 0.0, -1.0));
    let path = found(&world, start, goal);
    // Apart from the last hop back toward the goal, every position is a
    // cell farther off the wall than the start.
    let (_, along) = path.split_last().unwrap();
    assert!(along.len() > 10, "{path:?}");
    assert!(along.iter().all(|feet| feet.z < -2.5), "{path:?}");
}

#[test]
fn straightened_routes_keep_clear_of_walls_and_keep_narrow_doorways() {
    // A wall across z = 0 with a doorway at 10 < x < 20.
    let mut triangles = floor();
    let wall = |from: f32, to: f32| {
        quad(
            [from, 0.0, 0.0],
            [to, 0.0, 0.0],
            [to, 10.0, 0.0],
            [from, 10.0, 0.0],
        )
    };
    triangles.extend(wall(-30.0, 10.0));
    triangles.extend(wall(20.0, 30.0));
    let world = CollisionWorld::new(triangles.clone()).unwrap();
    let (start, goal) = (Vec3::new(-10.0, 0.0, -15.0), Vec3::new(-10.0, 0.0, 15.0));
    let path = found(&world, start, goal);
    let legs = straighten(&world, start, &path, 6.0);
    assert!(legs.len() < path.len() / 3, "{legs:?} from {path:?}");
    assert_walkable(&world, start, &legs);
    // The legs through the doorway pass it with room on both sides.
    let through = legs
        .windows(2)
        .find(|leg| leg[0].z < 0.0 && leg[1].z > 0.0)
        .map_or_else(|| [start, legs[0]], |leg| [leg[0], leg[1]]);
    let crossing = through[0].x
        + (through[1].x - through[0].x) * (-through[0].z / (through[1].z - through[0].z));
    assert!(
        crossing > 10.0 + CLEARANCE - 0.5 && crossing < 20.0 - CLEARANCE + 0.5,
        "{crossing} {legs:?}"
    );

    // A doorway narrower than twice the clearance keeps the grid's own
    // hops through it, so the route stays walkable.
    let mut triangles = floor();
    triangles.extend(wall(-30.0, 10.0));
    triangles.extend(wall(13.0, 30.0));
    let world = CollisionWorld::new(triangles).unwrap();
    let path = found(&world, start, goal);
    let legs = straighten(&world, start, &path, 6.0);
    assert!(legs.len() < path.len(), "{legs:?} from {path:?}");
    assert!(legs.iter().any(|feet| feet.x > 10.0 && feet.x < 13.0));
    assert_walkable(&world, start, &legs);
    assert_eq!(legs.last(), path.last());
}

#[test]
fn paths_drop_off_ledges_but_never_climb_them() {
    // A platform five units above the floor, ending in a wall at x = 0.
    let mut triangles = quad(
        [-30.0, 5.0, -30.0],
        [-30.0, 5.0, 30.0],
        [0.0, 5.0, 30.0],
        [0.0, 5.0, -30.0],
    )
    .to_vec();
    triangles.extend(quad(
        [0.0, 0.0, -30.0],
        [0.0, 0.0, 30.0],
        [30.0, 0.0, 30.0],
        [30.0, 0.0, -30.0],
    ));
    triangles.extend(quad(
        [0.0, 0.0, -30.0],
        [0.0, 0.0, 30.0],
        [0.0, 5.0, 30.0],
        [0.0, 5.0, -30.0],
    ));
    let world = CollisionWorld::new(triangles).unwrap();
    let (high, low) = (Vec3::new(-10.0, 5.0, 0.0), Vec3::new(10.0, 0.0, 0.0));
    let PathProgress::Found(path) = run(&world, high, low) else {
        panic!("expected a drop off the ledge");
    };
    assert!(path.last().unwrap().y.abs() < 0.01, "{path:?}");
    assert!(path.iter().any(|feet| feet.x > 0.0 && feet.y < 0.01));
    assert_eq!(run(&world, low, high), PathProgress::Failed);
    // Without falls, grounded movement stops at the ledge, so no route drops.
    let grounded = PathSearch::new(high, low, 2.0, 6.0);
    assert_eq!(search(grounded, &world), PathProgress::Failed);
}

#[test]
fn a_walk_meets_the_same_obstacles_in_the_world_near_its_start() {
    // Door slabs around a point, some across its steps and some beyond reach.
    let world = {
        let mut world = CollisionWorld::new(floor()).unwrap();
        let slab = |x: f32, z: f32, along_x: bool| {
            let (dx, dz) = if along_x { (4.0, 0.0) } else { (0.0, 4.0) };
            Arc::new(
                crate::movement::CollisionMesh::new(quad(
                    [x, 0.0, z],
                    [x + dx, 0.0, z + dz],
                    [x + dx, 8.0, z + dz],
                    [x, 8.0, z],
                ))
                .unwrap(),
            )
        };
        world.set_door_obstacles(vec![
            (1, slab(1.0, -2.0, false)),
            (2, slab(-3.0, 1.5, true)),
            (3, slab(-2.5, -3.5, true)),
            (4, slab(5.5, -2.0, false)),
            (5, slab(12.0, 0.0, false)),
        ]);
        world
    };
    let mut blocked = 0;
    for i in -4_i16..=4 {
        for j in -4_i16..=4 {
            let feet = Vec3::new(f32::from(i) * 0.5, 0.0, f32::from(j) * 0.5);
            let near = world.near(feet, NEAR);
            assert!(near.obstacle_count() < world.obstacle_count());
            for (di, dj) in NEIGHBORS {
                let target =
                    Vec2::new(feet.x, feet.z) + Vec2::new(f32::from(di), f32::from(dj)) * CELL;
                let whole = walk(&world, feet, target, 6.0);
                assert_eq!(
                    walk(&near, feet, target, 6.0),
                    whole,
                    "{feet:?} to {target:?}"
                );
                blocked += usize::from(whole.is_none());
            }
        }
    }
    // The doors stood in the way of some of those steps.
    assert!(blocked > 0);
}

#[test]
fn an_obstacle_at_the_edge_of_reach_is_kept_and_one_past_it_is_not() {
    let slab = |x: f32| {
        Arc::new(
            crate::movement::CollisionMesh::new(quad(
                [x, 0.0, -2.0],
                [x, 0.0, 2.0],
                [x, 8.0, 2.0],
                [x, 8.0, -2.0],
            ))
            .unwrap(),
        )
    };
    let mut world = CollisionWorld::new(floor()).unwrap();
    world.set_door_obstacles(vec![(1, slab(NEAR)), (2, slab(NEAR + 0.01))]);
    let near = world.near(Vec3::ZERO, NEAR);
    assert_eq!(near.obstacle_count(), 1);
    assert_eq!(
        near.door_between(&[1, 2], Vec3::ZERO, Vec3::X * NEAR, 0.0),
        Some(1)
    );
    // The kept one is the farthest any probe from here can meet.
    let reach = CELL * std::f32::consts::SQRT_2 + LANDING;
    assert!(reach + super::super::BODY_REACH <= NEAR && reach + DOOR_REACH <= NEAR);
}

#[test]
fn a_weighted_search_expands_less_and_stays_within_its_weight_of_the_shortest() {
    // A wall across z = 0 with a gap for x > 10, so the way bends.
    let mut triangles = floor();
    triangles.extend(quad(
        [-30.0, 0.0, 0.0],
        [10.0, 0.0, 0.0],
        [10.0, 10.0, 0.0],
        [-30.0, 10.0, 0.0],
    ));
    let world = CollisionWorld::new(triangles).unwrap();
    let (start, goal) = (Vec3::new(-20.0, 0.0, -10.0), Vec3::new(-20.0, 0.0, 10.0));
    // Without the wall toll a path's cost is its length, which the weight bounds.
    let weighed = |weight: f32| {
        let mut search = PathSearch::new(start, goal, 2.0, 6.0)
            .with_limits(MAX_EXPANSIONS, false)
            .with_weight(weight);
        let PathProgress::Found(path) = search.advance(&world, MAX_EXPANSIONS) else {
            panic!("expected a path at weight {weight}");
        };
        let length = std::iter::once(start)
            .chain(path.iter().copied())
            .collect::<Vec<_>>()
            .windows(2)
            .map(|pair| pair[0].distance(pair[1]))
            .sum::<f32>();
        (length, search.expanded())
    };
    let (shortest, expanded) = weighed(1.0);
    for weight in [1.25, 2.0] {
        let (length, fewer) = weighed(weight);
        assert!(
            length <= weight * shortest + 0.01,
            "{weight}: {length} vs {shortest}"
        );
        assert!(fewer <= expanded, "{weight}: {fewer} vs {expanded}");
    }
}

#[test]
fn paths_walk_around_walls_and_fail_when_enclosed() {
    let mut triangles = quad(
        [-30.0, 0.0, -30.0],
        [-30.0, 0.0, 30.0],
        [30.0, 0.0, 30.0],
        [30.0, 0.0, -30.0],
    )
    .to_vec();
    // A wall across z = 0 that leaves a gap for x > 10.
    triangles.extend(quad(
        [-30.0, 0.0, 0.0],
        [10.0, 0.0, 0.0],
        [10.0, 10.0, 0.0],
        [-30.0, 10.0, 0.0],
    ));
    let world = CollisionWorld::new(triangles.clone()).unwrap();
    let start = Vec3::new(0.0, 0.0, -10.0);
    let goal = Vec3::new(0.0, 0.0, 10.0);
    let PathProgress::Found(path) = run(&world, start, goal) else {
        panic!("expected a path around the wall");
    };
    assert!(path.iter().any(|feet| feet.x > 10.0), "{path:?}");
    let end = path.last().copied().unwrap();
    assert!(Vec2::new(end.x - goal.x, end.z - goal.z).length() <= 2.0);
    // Each waypoint is reachable from the previous one with ordinary steps.
    let mut previous = start;
    for feet in &path {
        assert!(walk(&world, previous, Vec2::new(feet.x, feet.z), 6.0).is_some());
        previous = *feet;
    }

    // Closing the gap leaves no route.
    triangles.extend(quad(
        [10.0, 0.0, 0.0],
        [30.0, 0.0, 0.0],
        [30.0, 10.0, 0.0],
        [10.0, 10.0, 0.0],
    ));
    let world = CollisionWorld::new(triangles).unwrap();
    assert_eq!(run(&world, start, goal), PathProgress::Failed);
    // The nearest reachable position is at the wall, on the start's side.
    let mut search = PathSearch::new(start, goal, 2.0, 6.0);
    while search.advance(&world, 64) == PathProgress::Searching {}
    let end = *search.closest().unwrap().last().unwrap();
    assert!(end.z < 0.0 && end.z > -3.0, "{end:?}");
    assert!(search.reached() > 100);
}

/// The shape of a Qeynos ramp a route once failed on: flat at 0 to
/// z = 17.5, a riser of `lip` down, then a ramp falling 0.24 a unit to
/// z = 57.5.
fn lipped_ramp(lip: f32) -> CollisionWorld {
    let (top, foot) = (-lip, -lip - 0.24 * 40.0);
    let mut triangles = Vec::new();
    triangles.extend(quad(
        [-20.0, 0.0, -30.0],
        [-20.0, 0.0, 17.5],
        [20.0, 0.0, 17.5],
        [20.0, 0.0, -30.0],
    ));
    triangles.extend(quad(
        [-20.0, 0.0, 17.5],
        [-20.0, top, 17.5],
        [20.0, top, 17.5],
        [20.0, 0.0, 17.5],
    ));
    triangles.extend(quad(
        [-20.0, top, 17.5],
        [-20.0, foot, 57.5],
        [20.0, foot, 57.5],
        [20.0, top, 17.5],
    ));
    CollisionWorld::new(triangles).unwrap()
}

/// A riser of a grounded step is walked down whatever the walk's length,
/// and a deeper one never. A step that crosses the riser ends early, so a
/// walk used to end short of its goal by what its steps left out there: it
/// stood for 110 of these 400 walks over the riser of 2, by where their
/// steps fell on it.
#[test]
fn a_walk_goes_down_a_riser_of_a_grounded_step_whatever_its_length() {
    for (lip, stands) in [(1.5_f32, true), (2.0, true), (2.05, false), (3.0, false)] {
        let world = lipped_ramp(lip);
        for start in 0..20_u8 {
            for end in 0..20_u8 {
                let from = Vec3::new(1.0, 0.0, -20.0 + f32::from(start) * 0.37);
                let to = Vec2::new(0.0, 20.0 + f32::from(end) * 0.41);
                assert_eq!(
                    walk(&world, from, to, 6.0).is_some(),
                    stands,
                    "a riser of {lip}, from {from} to {to}"
                );
            }
        }
    }
}

fn on_hillside(alternative: Vec3) {
    let world = CollisionWorld::new(
        quad(
            [-30.0, -18.0, -30.0],
            [-30.0, -18.0, 30.0],
            [30.0, 18.0, 30.0],
            [30.0, 18.0, -30.0],
        )
        .to_vec(),
    )
    .unwrap();
    let start = Vec3::ZERO;
    let downhill = Vec3::new(-18.0, -10.8, 0.0);
    let close = |at: Vec3, to: Vec3| at.distance(to) < LANDING;
    // Both ways can be walked when asked for by name.
    for to in [alternative, downhill] {
        let direct = PathSearch::new(start, to, LANDING, 6.0);
        let PathProgress::Found(path) = search(direct, &world) else {
            panic!("no path to {to:?}");
        };
        assert_walkable(&world, start, &path);
        assert!(close(*path.last().unwrap(), to), "{path:?}");
    }
    // Searching for a way off a hillside is different. The shorter
    // walk here climbs or crosses the same slope.
    let mut grid = PathSearch::outward(start, 6.0);
    let PathProgress::Found(path) = grid.advance_until(&world, 2048, |_, at| {
        close(at, alternative) || close(at, downhill)
    }) else {
        panic!("no way off the hill");
    };
    assert_walkable(&world, start, &path);
    assert!(close(*path.last().unwrap(), downhill), "{path:?}");
}

#[test]
fn leaving_a_hillside_prefers_a_descent_to_another_climb() {
    on_hillside(Vec3::new(14.0, 8.4, 0.0));
}

#[test]
fn leaving_a_hillside_accounts_for_the_slope_across_the_walk() {
    on_hillside(Vec3::Z * 20.0);
}
