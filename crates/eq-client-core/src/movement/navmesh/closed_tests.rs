//! Walks to places that no way leads to.

use super::leaps_tests::{Triangles, block, jump, row};
use super::{MeshNavigator, NavMesh, Settings};
use crate::movement::{
    CollisionWorld, Fallback, Ledges, Navigator, PathProgress, Planned, Scope, SearchRequest,
};
use glam::Vec3;
use std::sync::{Arc, atomic::AtomicBool};

const START: f32 = -50.0;

/// The middle of the pen.
const PEN: Vec3 = Vec3::new(60.0, 0.0, 0.0);

/// A floor 240 long and 160 wide.
fn ground() -> Triangles {
    block(Vec3::new(-120.0, -5.0, -80.0), Vec3::new(120.0, 0.0, 80.0))
}

/// The walls round a pen 20 across, the one away from the start last, for all
/// but `open` of its length.
fn pen(open: f32) -> Triangles {
    let wall = |low: Vec3, high: Vec3| block(PEN + low, PEN + high);
    [
        wall(Vec3::new(-11.0, 0.0, -11.0), Vec3::new(-10.0, 12.0, 11.0)),
        wall(Vec3::new(-11.0, 0.0, -11.0), Vec3::new(11.0, 12.0, -10.0)),
        wall(Vec3::new(-11.0, 0.0, 10.0), Vec3::new(11.0, 12.0, 11.0)),
        wall(
            Vec3::new(10.0, 0.0, -11.0 + open),
            Vec3::new(11.0, 12.0, 11.0),
        ),
    ]
    .concat()
}

/// The search from x [`START`] to within `reach` of `goal`, over the mesh of `known`
/// in a world of `solids`: whether it got there, where its way ends, what
/// planned it, and the work it took.
fn walk_to(
    known: &Triangles,
    solids: Triangles,
    (goal, reach): (Vec3, f32),
    ledges: Ledges,
) -> (bool, Vec3, Option<Fallback>, (usize, bool)) {
    let settings = Settings::walker(6.0);
    let mesh = NavMesh::build_in(known, None, &settings, 2, &AtomicBool::new(false));
    let world = CollisionWorld::new(solids).unwrap();
    let mut search = MeshNavigator::new(Arc::new(mesh.unwrap().0)).search(SearchRequest {
        start: Vec3::new(START, 0.0, 0.0),
        goal,
        reach,
        goal_height: None,
        height: 6.0,
        ducks: None,
        body: None,
        doors: Vec::new(),
        pads: Arc::default(),
        lifts: Arc::default(),
        ledges,
        swims: None,
        scope: Scope::Whole,
    });
    let end = loop {
        match search.advance(&world, 256) {
            PathProgress::Searching => (),
            PathProgress::Found(path) => break (true, path),
            PathProgress::Failed => break (false, search.closest().unwrap_or_default()),
        }
    };
    let Planned::Mesh { fallback, .. } = search.planned() else {
        panic!("the grid planned");
    };
    (end.0, *end.1.last().unwrap(), fallback, search.searched())
}

#[test]
fn a_walk_into_a_closed_pen_ends_beside_it_without_a_search_of_the_whole_floor() {
    let world = [ground(), pen(0.0)].concat();
    let (there, end, fallback, (work, open)) =
        walk_to(&world, world.clone(), (PEN, 2.0), Ledges::off(4.0));
    assert!(!there);
    assert_eq!(fallback, Some(Fallback::OtherIsland));
    // A little off the wall, which is at 49, where a body fits.
    assert!(
        (47.0..=48.1).contains(&end.x) && end.z.abs() < 2.0,
        "{end:?}"
    );
    // The floor has 9,600 of the grid's places; none is left to look at.
    assert!(work < 6_000 && !open, "{work} {open}");
}

#[test]
fn a_goal_in_reach_over_the_wall_of_its_pen_is_arrived_at_beside_it() {
    let world = [ground(), pen(0.0)].concat();
    let (there, end, fallback, _) = walk_to(&world, world.clone(), (PEN, 14.0), Ledges::off(4.0));
    assert!(there);
    assert_eq!(fallback, Some(Fallback::OtherIsland));
    assert!(end.distance(PEN) <= 14.0, "{end:?}");
}

#[test]
fn an_opening_the_mesh_misses_is_found_from_beside_the_goal() {
    let known = [ground(), pen(0.0)].concat();
    let (there, end, fallback, _) = walk_to(
        &known,
        [ground(), pen(10.0)].concat(),
        (PEN, 2.0),
        Ledges::off(4.0),
    );
    assert!(there);
    assert_eq!(fallback, Some(Fallback::OtherIsland));
    assert!(end.distance(PEN) <= 2.0, "{end:?}");
}

#[test]
fn the_grid_looks_for_the_goal_itself_once_the_way_beside_it_is_barred() {
    let known = [ground(), pen(0.0)].concat();
    // The mesh misses the pen's opening, and a bay of walls round the start that
    // opens the other way too: more than a leg finds its way round.
    let bay = [
        block(Vec3::new(20.0, 0.0, -70.0), Vec3::new(22.0, 12.0, 70.0)),
        block(Vec3::new(-84.0, 0.0, -72.0), Vec3::new(22.0, 12.0, -70.0)),
        block(Vec3::new(-84.0, 0.0, 70.0), Vec3::new(22.0, 12.0, 72.0)),
    ];
    let (there, end, fallback, _) = walk_to(
        &known,
        [ground(), pen(10.0), bay.concat()].concat(),
        (PEN, 2.0),
        Ledges::off(4.0),
    );
    assert!(fallback.is_some());
    assert!(there, "{end:?}");
    assert!(end.distance(PEN) <= 2.0, "{end:?}");
}

#[test]
fn a_goal_with_no_place_near_it_is_left_to_the_grid() {
    let far = Vec3::new(160.0, 0.0, 0.0);
    let isle = block(
        far - Vec3::new(8.0, 5.0, 8.0),
        far + Vec3::new(8.0, 0.0, 8.0),
    );
    let world = [ground(), isle].concat();
    let (there, end, fallback, _) = walk_to(&world, world.clone(), (far, 2.0), Ledges::off(4.0));
    assert!(!there);
    assert_eq!(fallback, Some(Fallback::OtherIsland));
    assert!(end.x > 115.0, "{end:?}");
}

#[test]
fn nobody_jumps_a_gap_to_a_place_that_is_not_the_goal() {
    // Over the gap the floor goes on, round a block too high to get onto.
    let (low, high) = (Vec3::new(12.0, -5.0, 4.0), Vec3::new(20.0, 12.0, 12.0));
    let world = [
        row(&[(-60.0, 0.0, 0.0), (10.0, 40.0, 0.0)]),
        block(low, high),
    ]
    .concat();
    let ledges = Ledges {
        leap: jump(),
        ..Ledges::off(4.0)
    };
    let over = Vec3::new(30.0, 0.0, 0.0);
    assert!(walk_to(&world, world.clone(), (over, 2.0), ledges).0);
    let top = Vec3::new(14.0, 12.0, 8.0);
    let (there, end, fallback, _) = walk_to(&world, world.clone(), (top, 2.0), ledges);
    assert!(!there);
    assert_eq!(fallback, Some(Fallback::OtherIsland));
    assert!((-6.0..=0.0).contains(&end.x), "{end:?}");
}

#[test]
fn nobody_jumps_to_that_place_either_where_the_way_to_it_is_barred() {
    // Two floors with a gap between them and a way round, which a wall bars
    // that the mesh misses; the goal is a block on the far one, too high to get
    // onto.
    let known = [
        row(&[(-60.0, 0.0, 0.0), (10.0, 40.0, 0.0)]),
        block(Vec3::new(-20.0, -35.0, 12.0), Vec3::new(40.0, 0.0, 30.0)),
        block(Vec3::new(20.0, -5.0, -8.0), Vec3::new(28.0, 12.0, 0.0)),
    ]
    .concat();
    let wall = block(Vec3::new(4.0, 0.0, 12.0), Vec3::new(6.0, 12.0, 30.0));
    let world = [known.clone(), wall].concat();
    let ledges = Ledges {
        leap: jump(),
        ..Ledges::off(4.0)
    };
    let top = Vec3::new(24.0, 12.0, -4.0);
    let (there, end, ..) = walk_to(&known, known.clone(), (top, 2.0), ledges);
    assert!(!there && end.x > 10.0, "{end:?}");
    let (there, end, ..) = walk_to(&known, world, (top, 2.0), ledges);
    assert!(!there && end.x < 6.0, "{end:?}");
}
