//! Synthetic platforms joined only by teleporter pads.
use super::*;
use crate::movement::{
    CollisionMesh, Ledges, Navigator, PadLink, Passage, PathProgress, Planned, Route, RouteSearch,
    RouteStep, Scope, SearchRequest,
};
use std::sync::Arc;
use std::time::Duration;

/// How far a pad leaves the player's origin over their feet.
const STAND: f32 = 3.0;

/// A square floor 24 across at each of `centres`, 60 or more apart.
fn platforms(centres: &[Vec3]) -> Vec<[[f32; 3]; 3]> {
    centres
        .iter()
        .flat_map(|at| {
            floor(0.0, -12.0, 12.0)
                .into_iter()
                .map(|triangle| triangle.map(|corner| (Vec3::from_array(corner) + *at).to_array()))
        })
        .collect()
}

fn zone(triangles: &[[[f32; 3]; 3]]) -> (CollisionWorld, MeshNavigator) {
    let (mesh, _) = NavMesh::build(triangles, &settings(), 2, &AtomicBool::new(false)).unwrap();
    (
        CollisionWorld::new(triangles.to_vec()).unwrap(),
        MeshNavigator::new(Arc::new(mesh)),
    )
}

/// The pad at `entrance` that lands a player with their feet at `landing`.
fn pad(world: &CollisionWorld, entrance: Vec3, landing: Vec3) -> PadLink {
    world
        .pad_link(entrance, landing + Vec3::Y * STAND, STAND)
        .expect("a pad with a floor under its landing")
}

fn search(
    mesh: &MeshNavigator,
    world: &CollisionWorld,
    (start, goal): (Vec3, Vec3),
    pads: &[PadLink],
) -> (PathProgress, Box<dyn RouteSearch>) {
    let mut search = mesh.search(SearchRequest {
        start,
        goal,
        reach: 0.5,
        height: 6.0,
        doors: vec![7],
        pads: pads.into(),
        lifts: Arc::default(),
        ledges: Ledges::default(),
        swims: None,
        ducks: None,
        body: None,
        scope: Scope::Whole,
        goal_height: Some(1.0),
    });
    for _ in 0..1000 {
        match search.advance(world, 256) {
            PathProgress::Searching => (),
            progress => return (progress, search),
        }
    }
    panic!("pad route did not finish");
}

fn pads_taken(search: &dyn RouteSearch) -> usize {
    search
        .passages()
        .iter()
        .filter(|passage| **passage == Some(Passage::Pad))
        .count()
}

#[test]
fn a_chain_of_pads_joins_platforms_no_walk_reaches() {
    let centres = [
        Vec3::ZERO,
        Vec3::new(-300.0, 40.0, 0.0),
        Vec3::new(200.0, -20.0, 90.0),
    ];
    let (world, mesh) = zone(&platforms(&centres));
    let hop = |from: usize, to: usize| {
        pad(
            &world,
            centres[from] + Vec3::X * 8.0,
            centres[to] - Vec3::X * 6.0,
        )
    };
    let pads = [hop(0, 1), hop(1, 2)];
    let (start, goal) = (centres[0] - Vec3::X * 8.0, centres[2] + Vec3::Z * 8.0);
    let (progress, search) = search(&mesh, &world, (start, goal), &pads);
    let PathProgress::Found(path) = progress else {
        panic!("{progress:?}")
    };
    assert!(
        matches!(search.planned(), Planned::Mesh { fallback: None, .. }),
        "{:?}",
        search.planned()
    );
    assert_eq!(pads_taken(&*search), 2, "{path:?}");
    for (index, passage) in search.passages().iter().enumerate() {
        if *passage == Some(Passage::Pad) {
            // Each pad is stepped on, and left from where it lands.
            let taken = pads
                .iter()
                .find(|pad| pad.landing.distance(path[index]) < 0.1)
                .expect("a pad's landing");
            assert!(path[index - 1].distance(taken.entrance) < 0.1, "{path:?}");
        }
    }
    assert!(path.last().unwrap().distance(goal) <= 0.5, "{path:?}");
}

#[test]
fn the_islands_pads_reach_follow_each_pad_one_way() {
    let centres = [0.0, 100.0, 200.0, 300.0].map(|x| Vec3::X * x);
    let (world, mesh) = zone(&platforms(&centres));
    let mesh = mesh.mesh();
    let polygon = |at: usize| mesh.locate(centres[at]).unwrap().0;
    let hop = |from: usize, to: usize| pad(&world, centres[from], centres[to]);
    let reached = |from: usize, pads: &[PadLink]| -> Vec<bool> {
        let islands = mesh.islands_carried(polygon(from), pads, &crate::movement::Lifts::default());
        assert_eq!(islands[0], mesh.island_of(polygon(from)));
        (0..4)
            .map(|at| islands.contains(&mesh.island_of(polygon(at))))
            .collect()
    };
    // Listed against the way they are taken, with one that leads back.
    let pads = [hop(1, 2), hop(0, 1), hop(1, 0)];
    assert_eq!(reached(0, &pads), [true, true, true, false]);
    assert_eq!(reached(2, &pads), [false, false, true, false]);
    assert_eq!(reached(0, &[]), [true, false, false, false]);
}

#[test]
fn a_pad_leads_one_way_and_nowhere_without_the_zone_naming_it() {
    let centres = [Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0)];
    let (world, mesh) = zone(&platforms(&centres));
    let pads = [pad(&world, centres[0], centres[1])];
    let found = |ends, pads: &[PadLink]| {
        matches!(search(&mesh, &world, ends, pads).0, PathProgress::Found(_))
    };
    let (near, far) = (Vec3::X * 8.0, centres[1] + Vec3::X * 8.0);
    assert!(found((near, far), &pads));
    assert!(!found((far, near), &pads));
    assert!(!found((near, far), &[]));
}

#[test]
fn a_pad_is_taken_where_it_saves_a_long_walk_and_not_a_short_one() {
    let (world, mesh) = zone(&floor(0.0, -150.0, 150.0));
    let (start, goal) = (Vec3::X * -140.0, Vec3::X * 140.0);
    let pads = [pad(&world, start + Vec3::Z * 10.0, goal + Vec3::Z * 10.0)];
    assert_eq!(
        pads_taken(&*search(&mesh, &world, (start, goal), &pads).1),
        1
    );
    // The same pad, for a walk about as long as going to it.
    let near = start + Vec3::X * 20.0;
    assert_eq!(
        pads_taken(&*search(&mesh, &world, (start, near), &pads).1),
        0
    );
}

#[test]
fn a_pad_that_would_harm_the_walker_or_lands_on_nothing_is_no_way() {
    let centres = [Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0)];
    let triangles = platforms(&centres);
    let world = CollisionWorld::new(triangles.clone()).unwrap();
    let origin = centres[1] + Vec3::Y * STAND;
    let link = |world: &CollisionWorld, origin| world.pad_link(Vec3::ZERO, origin, STAND);
    assert!(link(&world, origin).is_some());
    // Over the void between the platforms.
    assert_eq!(link(&world, origin - Vec3::X * 50.0), None);
    // A drop no route takes on foot either.
    assert!(link(&world, origin + Vec3::Y * 15.0).is_some());
    assert_eq!(link(&world, origin + Vec3::Y * 25.0), None);
    // Water over the walker's head.
    let deep = with_water(
        &triangles,
        &[(
            centres[1] - Vec3::new(20.0, 5.0, 20.0),
            centres[1] + Vec3::new(20.0, 20.0, 20.0),
        )],
    );
    assert_eq!(link(&deep, origin), None);
}

#[test]
fn a_door_on_the_way_to_a_pad_is_still_opened() {
    let centres = [Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0)];
    let (mut world, mesh) = zone(&platforms(&centres));
    let door = CollisionMesh::new(block([0.0, 0.0, -12.0], [0.5, 10.0, 12.0])).unwrap();
    world.set_door_obstacles(vec![(7, Arc::new(door))]);
    let pads = [pad(&world, centres[0] + Vec3::X * 8.0, centres[1])];
    let ends = (centres[0] - Vec3::X * 8.0, centres[1] + Vec3::X * 8.0);
    let (progress, search) = search(&mesh, &world, ends, &pads);
    assert!(matches!(progress, PathProgress::Found(_)), "{progress:?}");
    let taken: Vec<_> = search.passages().into_iter().flatten().collect();
    assert_eq!(taken, [Passage::Door(7), Passage::Pad]);
}

/// Walks `route` as a follower does until it ends or `moves` says a pad took
/// the walker, for at most a minute.
fn walk(
    route: &mut Route,
    world: &CollisionWorld,
    mut feet: Vec3,
    goal: Vec3,
    moves: impl Fn(Vec3) -> bool,
) -> (RouteStep, Vec3) {
    for tick in 0..400_u64 {
        if moves(feet) {
            return (RouteStep::Searching, feet);
        }
        match route.next(world, feet, goal, 256, Duration::from_millis(tick * 150)) {
            RouteStep::Searching => (),
            RouteStep::Toward(next) => {
                let to = Vec3::new(next.x - feet.x, 0.0, next.z - feet.z).clamp_length_max(3.0);
                for _ in 0..3 {
                    feet = world.step(feet, to / 3.0, 6.0);
                }
            }
            end => return (end, feet),
        }
    }
    panic!("route did not finish");
}

#[test]
fn a_route_holds_on_a_pad_until_it_moves_the_walker() {
    let centres = [Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0)];
    let triangles = platforms(&centres);
    let world = CollisionWorld::new(triangles.clone()).unwrap();
    let mesh = Arc::new(build(&triangles).0);
    let pads: Arc<[PadLink]> = [pad(&world, centres[0] + Vec3::X * 6.0, centres[1])].into();
    let (start, goal) = (centres[0] - Vec3::X * 8.0, centres[1] + Vec3::X * 8.0);
    let route = |from| {
        Route::new(from, goal, 1.0, 6.0)
            .with_navigator(Box::new(MeshNavigator::new(Arc::clone(&mesh))))
            .with_pads(Arc::clone(&pads))
    };
    let on_pad = |feet: Vec3| feet.distance(pads[0].entrance) <= 0.5;
    let (_, feet) = walk(&mut route(start), &world, start, goal, on_pad);
    assert!(on_pad(feet));
    // It really moved them, though not quite where it was thought to.
    let landed = pads[0].landing + Vec3::Z * 2.0;
    let (step, feet) = walk(&mut route(landed), &world, landed, goal, |_| false);
    assert_eq!(step, RouteStep::Arrived);
    assert!(feet.distance(goal) <= 1.0);
    // A pad that never fires leaves them standing on it, not walking off the
    // platform toward where it leads, and the route gives up.
    let (step, feet) = walk(&mut route(start), &world, start, goal, |_| false);
    assert_eq!(step, RouteStep::Stalled);
    assert!(feet.distance(pads[0].entrance) <= 3.0, "{feet:?}");
}
