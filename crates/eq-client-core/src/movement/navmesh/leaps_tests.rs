//! Gaps that a search jumps, and those it leaves alone.

use super::{MeshNavigator, NavMesh, Settings};
use crate::movement::{
    CollisionWorld, HARMLESS_DROP, Leap, Ledges, Liquid, Navigator, Passage, PathProgress, Route,
    RouteStep, Scope, SearchRequest, liquids::Boxes,
};
use glam::Vec3;
use std::sync::{Arc, atomic::AtomicBool};
use std::time::Duration;

pub(super) type Triangles = Vec<[[f32; 3]; 3]>;

/// How far under the others the floor of a gap lies.
const PIT: f32 = -30.0;

/// The top and the four sides of a box.
pub(super) fn block(low: Vec3, high: Vec3) -> Triangles {
    let ring = [
        Vec3::new(low.x, low.y, low.z),
        Vec3::new(high.x, low.y, low.z),
        Vec3::new(high.x, low.y, high.z),
        Vec3::new(low.x, low.y, high.z),
    ];
    let up = |at: Vec3| at.with_y(high.y);
    let face = |a: Vec3, b: Vec3, c: Vec3, d: Vec3| [[a, b, c], [a, c, d]];
    let mut faces = face(up(ring[0]), up(ring[3]), up(ring[2]), up(ring[1])).to_vec();
    for side in 0..4 {
        let (a, b) = (ring[side], ring[(side + 1) % 4]);
        faces.extend(face(a, up(a), up(b), b));
    }
    faces
        .into_iter()
        .map(|corners| corners.map(|at| at.to_array()))
        .collect()
}

/// Floors 24 wide in a row along x over a deep one: where each begins and
/// ends, and how high it lies.
pub(super) fn row(floors: &[(f32, f32, f32)]) -> Triangles {
    let wide = |x: f32, y: f32, z: f32| Vec3::new(x, y, z * 12.0);
    let mut ground = block(wide(-60.0, PIT - 5.0, -1.0), wide(90.0, PIT, 1.0));
    for &(from, to, top) in floors {
        ground.extend(block(wide(from, PIT, -1.0), wide(to, top, 1.0)));
    }
    ground
}

/// A jump 5 up at its highest that comes down 12 away at the height it began,
/// for a walker who takes any gap.
pub(super) fn jump() -> Option<Leap> {
    let leap = Leap::new(
        1.5,
        std::array::from_fn(|point| {
            let along = f32::from(u8::try_from(point).unwrap()) + 1.0;
            (along, 5.0 - (along - 6.0).powi(2) * 5.0 / 36.0)
        }),
    );
    leap.map(Leap::over_any_gap)
}

/// How many gaps the way jumps from x -20 to `goal` over `ground`, for one who
/// jumps by `leap`; None where there is no way.
fn jumps(
    ground: &Triangles,
    world: &CollisionWorld,
    goal: Vec3,
    leap: Option<Leap>,
) -> Option<usize> {
    let settings = Settings {
        cell_size: 0.25,
        tile: 16.0,
        ..Settings::walker(6.0)
    };
    let (mesh, _) = NavMesh::build(ground, &settings, 2, &AtomicBool::new(false)).unwrap();
    let mut search = MeshNavigator::new(Arc::new(mesh)).search(SearchRequest {
        start: Vec3::new(-20.0, 0.0, 1.0),
        goal,
        reach: 1.0,
        height: 6.0,
        doors: Vec::new(),
        pads: Arc::default(),
        lifts: Arc::default(),
        ledges: Ledges {
            down: HARMLESS_DROP,
            leap,
            ..Ledges::default()
        },
        swims: None,
        ducks: None,
        body: None,
        scope: Scope::Whole,
        goal_height: None,
    });
    loop {
        match search.advance(world, 1024) {
            PathProgress::Searching => (),
            PathProgress::Found(_) => {
                let ways = search.passages();
                return Some(
                    ways.iter()
                        .filter(|way| **way == Some(Passage::Leap))
                        .count(),
                );
            }
            PathProgress::Failed => return None,
        }
    }
}

/// The same with nothing in the way but the ground itself.
fn over(ground: &Triangles, goal: Vec3, leap: Option<Leap>) -> Option<usize> {
    jumps(
        ground,
        &CollisionWorld::new(ground.clone()).unwrap(),
        goal,
        leap,
    )
}

#[test]
fn a_gap_is_jumped_as_far_as_the_walkers_own_jump_carries() {
    // How wide the gap is, how high the far floor, and whether it is jumped.
    for (wide, high, jumped) in [
        (8.0, 0.0, true),
        (11.0, 0.0, true),
        (13.0, 0.0, false),
        (13.0, -4.0, true),
        (8.0, 4.0, true),
        (10.5, 4.0, false),
        (4.5, 5.5, false),
    ] {
        let ground = row(&[(-40.0, 0.0, 0.0), (wide, wide + 40.0, high)]);
        let goal = Vec3::new(wide + 20.0, high, -3.0);
        let way = over(&ground, goal, jump());
        assert_eq!(way, jumped.then_some(1), "{wide} to {high}");
        assert_eq!(over(&ground, goal, None), None, "{wide} to {high}");
    }
}

#[test]
fn a_way_leads_over_one_gap_after_another() {
    let ground = row(&[(-40.0, 0.0, 0.0), (9.0, 30.0, 0.0), (39.0, 70.0, 0.0)]);
    let goal = Vec3::new(55.0, 0.0, 0.0);
    assert_eq!(over(&ground, goal, jump()), Some(2));
}

#[test]
fn no_gap_is_jumped_that_a_way_leads_round() {
    let mut ground = row(&[(-40.0, 0.0, 0.0), (9.0, 50.0, 0.0)]);
    // Far round, over floor of the same height.
    let round = [
        (Vec3::new(-40.0, PIT, 12.0), Vec3::new(-32.0, 0.0, 80.0)),
        (Vec3::new(-40.0, PIT, 80.0), Vec3::new(50.0, 0.0, 88.0)),
        (Vec3::new(42.0, PIT, 12.0), Vec3::new(50.0, 0.0, 80.0)),
    ];
    for (low, high) in round {
        ground.extend(block(low, high));
    }
    let goal = Vec3::new(20.0, 0.0, 0.0);
    assert_eq!(over(&ground, goal, jump()), Some(0));
}

/// Steps up out of the gap from x 0 to 9, beside the floor before it or the one
/// `beyond`.
fn steps(beyond: bool) -> Triangles {
    let beside = |(from, to): (f32, f32), low: f32, top: f32| {
        let (from, to) = if beyond {
            (9.0 - to, 9.0 - from)
        } else {
            (from, to)
        };
        block(Vec3::new(from, low, 12.0), Vec3::new(to, top, 16.0))
    };
    let step = |n: u8| {
        let n = f32::from(n);
        let x = 6.0 - 2.0 * n;
        beside((x, x + 2.0), PIT, PIT + 1.5 * n)
    };
    let landing = beside((-2.0, 9.0), PIT - 5.0, PIT);
    (1..=20).flat_map(step).chain(landing).collect()
}

#[test]
fn a_gap_nothing_leads_out_of_is_jumped_only_by_who_takes_any() {
    let closed = row(&[(-40.0, 0.0, 0.0), (9.0, 50.0, 0.0)]);
    let goal = Vec3::new(20.0, 0.0, 0.0);
    let careful = jump().map(|leap| leap.over_gaps(-PIT + 1.0));
    // Back, or on to where the jump goes.
    for beyond in [false, true] {
        let open = [closed.clone(), steps(beyond)].concat();
        assert_eq!(over(&open, goal, careful), Some(1), "{beyond}");
    }
    assert_eq!(over(&closed, goal, careful), None);
    // Not even one so shallow that a step down into it does no harm.
    let bottom = block(Vec3::new(0.0, PIT, -12.0), Vec3::new(9.0, -6.0, 12.0));
    let shallow = [closed.clone(), bottom].concat();
    assert_eq!(over(&shallow, goal, careful), None);
    assert_eq!(over(&shallow, goal, jump()), Some(1));
    assert_eq!(over(&closed, goal, jump()), Some(1));
}

#[test]
fn no_gap_is_jumped_that_is_too_deep_to_fall_into() {
    let ground = [row(&[(-40.0, 0.0, 0.0), (9.0, 50.0, 0.0)]), steps(false)].concat();
    let goal = Vec3::new(20.0, 0.0, 0.0);
    for (down, jumped) in [(-PIT + 1.0, Some(1)), (-PIT - 1.0, None)] {
        let leap = jump().map(|leap| leap.over_gaps(down));
        assert_eq!(over(&ground, goal, leap), jumped, "{down}");
        // Water takes the fall however deep it is.
        let pool = (
            Vec3::new(0.0, PIT, -12.0),
            Vec3::new(9.0, PIT + 4.0, 12.0),
            Liquid::Water,
        );
        let world = CollisionWorld::new(ground.clone()).unwrap();
        let world = world.with_liquids(Boxes(vec![pool]));
        assert_eq!(jumps(&ground, &world, goal, leap), Some(1), "{down}");
    }
}

#[test]
fn a_jump_down_may_hurt_no_more_than_a_drop_from_its_top_does() {
    let careful = jump().map(|leap| leap.over_gaps(-PIT + 1.0));
    let rise = careful.unwrap().rise();
    assert!(rise > 4.0, "{rise}");
    // By how much the far floor lies less deep than a drop may be.
    for (less, takes_care) in [(1.0, false), (rise + 0.5, false), (rise + 1.5, true)] {
        let low = less - HARMLESS_DROP;
        let ground = row(&[(-40.0, 0.0, 0.0), (9.0, 50.0, low)]);
        let ground = [ground, steps(false)].concat();
        let goal = Vec3::new(20.0, low, 0.0);
        assert_eq!(
            over(&ground, goal, careful),
            takes_care.then_some(1),
            "{less}"
        );
        assert_eq!(over(&ground, goal, jump()), Some(1), "{less}");
    }
}

#[test]
fn nobody_jumps_into_a_beam_or_over_lava() {
    let ground = row(&[(-40.0, 0.0, 0.0), (9.0, 50.0, 0.0)]);
    let goal = Vec3::new(20.0, 0.0, 0.0);
    let mut barred = ground.clone();
    barred.extend(block(Vec3::new(4.0, 6.5, -12.0), Vec3::new(5.0, 9.0, 12.0)));
    assert_eq!(over(&barred, goal, jump()), None);
    for (liquid, jumped) in [(Liquid::Water, Some(1)), (Liquid::Lava, None)] {
        let pool = (
            Vec3::new(0.0, PIT, -12.0),
            Vec3::new(9.0, PIT + 4.0, 12.0),
            liquid,
        );
        let world = CollisionWorld::new(ground.clone()).unwrap();
        let world = world.with_liquids(Boxes(vec![pool]));
        assert_eq!(jumps(&ground, &world, goal, jump()), jumped, "{liquid:?}");
    }
}

/// A walk from x -20 to 40 over `ground`, by a walker who jumps by `leap`, and
/// its clock.
struct Walk {
    world: CollisionWorld,
    route: Route,
    now: Duration,
}

const GOAL: Vec3 = Vec3::new(40.0, 0.0, 0.0);

impl Walk {
    fn new(ground: &Triangles, leap: Option<Leap>) -> Self {
        let settings = Settings::walker(6.0);
        let (mesh, _) = NavMesh::build(ground, &settings, 2, &AtomicBool::new(false)).unwrap();
        let ledges = Ledges {
            leap,
            ..Ledges::default()
        };
        Self {
            world: CollisionWorld::new(ground.clone()).unwrap(),
            route: Route::new(Vec3::new(-20.0, 0.0, 0.0), GOAL, 2.0, 6.0)
                .with_navigator(Box::new(MeshNavigator::new(Arc::new(mesh))))
                .with_ledges(ledges),
            now: Duration::ZERO,
        }
    }

    /// The step from `feet`, a frame later.
    fn at(&mut self, feet: Vec3, falling: bool) -> RouteStep {
        self.now += Duration::from_millis(16);
        self.route
            .next_with(&self.world, (feet, falling), GOAL, 4096, self.now)
    }

    /// Goes from place to place up to where it jumps: there, and where to.
    fn walk_to_the_brink(&mut self) -> (Vec3, Vec3) {
        let mut feet = Vec3::new(-20.0, 0.0, 0.0);
        loop {
            let step = self.at(feet, false);
            if let Some(over) = self.route.leaps() {
                return (feet, over);
            }
            match step {
                RouteStep::Toward(next) => feet = next,
                step => assert_eq!(step, RouteStep::Searching),
            }
        }
    }

    /// Stands at `feet` until the way is planned again.
    fn planned_again(&mut self, feet: Vec3) {
        let mut searched = false;
        for _ in 0..2_000 {
            let searching = self.at(feet, false) == RouteStep::Searching;
            if searched && !searching {
                return;
            }
            searched |= searching;
        }
        panic!("no new plan at {feet}");
    }
}

#[test]
fn one_carried_far_past_the_landing_goes_on_from_there() {
    let ground = row(&[(-40.0, 0.0, 0.0), (9.0, 50.0, 0.0)]);
    let mut walk = Walk::new(&ground, jump());
    let (_, over) = walk.walk_to_the_brink();
    // One sample from in the air to farther beyond it than counts as there.
    walk.at(over + Vec3::new(-1.0, 1.0, 0.0), true);
    assert_eq!(walk.route.leaps(), Some(over));
    let step = walk.at(over + Vec3::new(4.5, 0.0, 0.0), false);
    assert_eq!(walk.route.leaps(), None);
    assert!(
        matches!(step, RouteStep::Toward(next) if next.x > over.x + 4.5),
        "{step:?}"
    );
}

#[test]
fn who_missed_a_jump_climbs_out_and_tries_again() {
    let ground = [row(&[(-40.0, 0.0, 0.0), (9.0, 50.0, 0.0)]), steps(false)].concat();
    // Who never left the brink plans on without the jump, and gets no farther.
    for (fell, again) in [(true, true), (false, false)] {
        let mut walk = Walk::new(&ground, jump());
        let (brink, over) = walk.walk_to_the_brink();
        let feet = if fell {
            Vec3::new(4.0, PIT, over.z)
        } else {
            brink
        };
        walk.planned_again(feet);
        assert_eq!(!walk.route.partial(), again, "{fell}");
    }
}
