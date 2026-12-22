//! A synthetic lift between a floor and a platform no walk joins.
use super::*;
use crate::movement::{
    CollisionMesh, Lift, LiftEnd, LiftLink, Lifts, Navigator, Passage, PathProgress, Planned,
    Route, RouteStep, Scope, SearchRequest,
};
use std::sync::Arc;
use std::time::Duration;

const ID: u8 = 9;
const HEIGHT: f32 = 6.0;
/// How far the lift goes.
const TRAVEL: f32 = 40.0;
/// How far its floor stands over the zone's at either end.
const LIP: f32 = 1.0;
/// Its deck, across: out on an arm from the place the zone gives it, which
/// is the solid column it hangs on.
const DECK: [f32; 2] = [40.0, 60.0];

/// A ground floor, and a platform over it beside where the deck stops.
fn zone_triangles() -> Vec<[[f32; 3]; 3]> {
    let mut triangles = floor(0.0, -100.0, 100.0);
    triangles.extend(
        floor(TRAVEL, -20.0, 20.0)
            .into_iter()
            .map(|triangle| triangle.map(|[x, y, z]| [x + 81.0, y, z])),
    );
    triangles
}

/// The lift's own triangles with its floor `rise` over where it is at rest.
fn lift_triangles(rise: f32) -> Vec<[[f32; 3]; 3]> {
    let deck = block([DECK[0], LIP - 0.5, -10.0], [DECK[1], LIP, 10.0]);
    let arm = block([4.0, LIP - 0.5, -1.0], [DECK[0], LIP, 1.0]);
    let column = block([-4.0, LIP - 0.5, -4.0], [4.0, LIP + 20.0, 4.0]);
    deck.into_iter()
        .chain(arm)
        .chain(column)
        .map(|triangle| triangle.map(|[x, y, z]| [x, y + rise, z]))
        .collect()
}

struct Scene {
    world: CollisionWorld,
    mesh: Arc<NavMesh>,
    lift: Lift,
}

impl Scene {
    fn new() -> Self {
        let triangles = zone_triangles();
        Self {
            world: CollisionWorld::new(triangles.clone()).unwrap(),
            mesh: Arc::new(build(&triangles).0),
            lift: Lift::new(ID, Vec3::ZERO, lift_triangles(0.0), TRAVEL).unwrap(),
        }
    }

    fn links(&self, switches: &[Vec3]) -> Vec<LiftLink> {
        self.lift.links(
            &self.mesh,
            &self.world,
            switches,
            HEIGHT,
            &AtomicBool::new(false),
        )
    }

    fn lifts(&self) -> Arc<Lifts> {
        Arc::new(Lifts::find(
            &[(self.lift.clone(), Vec::new())],
            &self.mesh,
            &self.world,
            HEIGHT,
            &AtomicBool::new(false),
        ))
    }

    /// The zone with the lift standing `rise` over its base.
    fn at(&self, rise: f32) -> CollisionWorld {
        let mut world = self.world.clone();
        let mesh = CollisionMesh::new(lift_triangles(rise)).unwrap();
        world.set_door_obstacles(vec![(ID, Arc::new(mesh))]);
        world
    }

    fn route(&self, start: Vec3, goal: Vec3) -> Route {
        Route::new(start, goal, 1.0, HEIGHT)
            .with_navigator(Box::new(MeshNavigator::new(Arc::clone(&self.mesh))))
            .with_lifts(self.lifts())
    }
}

const GROUND: Vec3 = Vec3::new(20.0, 0.0, 40.0);
const PLATFORM: Vec3 = Vec3::new(90.0, TRAVEL, 5.0);

#[test]
fn a_lift_is_got_on_and_off_where_its_deck_really_stands() {
    let scene = Scene::new();
    let links = scene.links(&[]);
    for (open, from, to) in [(false, GROUND, PLATFORM), (true, PLATFORM, GROUND)] {
        let island = |at: Vec3| scene.mesh.island_of(scene.mesh.locate(at).unwrap().0);
        let found: Vec<_> = links
            .iter()
            .filter(|link| {
                link.from.open == open
                    && island(link.wait) == island(from)
                    && island(link.leave) == island(to)
            })
            .collect();
        let [link] = found[..] else {
            panic!("one way each: {links:?}")
        };
        for on in [link.board, link.arrive, link.edge] {
            assert!(
                (DECK[0]..=DECK[1]).contains(&on.x) && on.z.abs() <= 10.0,
                "{link:?}"
            );
        }
        assert!((link.arrive.y - link.board.y).abs() == TRAVEL, "{link:?}");
        assert!((link.wait.y - from.y).abs() < 0.1, "{link:?}");
        assert!((link.leave.y - to.y).abs() < 0.1, "{link:?}");
        // Clear of the deck, which would otherwise land on them.
        let clear = |at: Vec3| at.x < DECK[0] - 2.0 || at.x > DECK[1] + 2.0 || at.z.abs() > 12.0;
        assert!(clear(link.wait), "{link:?}");
    }
}

#[test]
fn a_lift_is_waited_for_and_ridden_within_reach_of_what_moves_it() {
    let scene = Scene::new();
    // Beside opposite sides of the deck, so the wait must take one or other.
    for z in [-14.0, 14.0] {
        let switches = [Vec3::new(50.0, 3.0, z), Vec3::new(62.0, TRAVEL + 3.0, z)];
        for link in scene.links(&switches) {
            let near = |at: Vec3| switches.iter().any(|switch| switch.distance(at) <= 15.0);
            assert!(near(link.wait) && near(link.board), "{link:?}");
        }
    }
}

#[test]
fn a_lever_is_no_lift_and_a_lift_between_no_floors_is_no_way() {
    assert!(Lift::new(ID, Vec3::ZERO, lift_triangles(0.0), 1.0).is_none());
    assert!(Lift::new(ID, Vec3::ZERO, Vec::new(), TRAVEL).is_none());
    // Nor is one placed where no zone reaches, or nowhere at all.
    for far in [1.0e8, f32::INFINITY, f32::NAN] {
        let mut triangles = lift_triangles(0.0);
        triangles[0][0][0] += far;
        assert!(Lift::new(ID, Vec3::ZERO, triangles, TRAVEL).is_none());
    }
    // One that stops short of the platform's height reaches only the ground.
    let mut scene = Scene::new();
    scene.lift = Lift::new(ID, Vec3::ZERO, lift_triangles(0.0), TRAVEL - 6.0).unwrap();
    assert_eq!(scene.links(&[]), []);
}

#[test]
fn a_search_rides_a_lift_to_a_platform_no_walk_reaches() {
    let scene = Scene::new();
    let mesh = MeshNavigator::new(Arc::clone(&scene.mesh));
    let links = scene.lifts();
    let search = |lifts: &Arc<Lifts>| {
        let mut search = mesh.search(SearchRequest {
            start: GROUND,
            goal: PLATFORM,
            reach: 0.5,
            height: HEIGHT,
            doors: Vec::new(),
            pads: Arc::default(),
            lifts: Arc::clone(lifts),
            drops: false,
            scope: Scope::Whole,
            goal_height: Some(1.0),
        });
        for _ in 0..1000 {
            // However the lift stands now.
            match search.advance(&scene.at(TRAVEL / 2.0), 4096) {
                PathProgress::Searching => (),
                progress => return (progress, search),
            }
        }
        panic!("lift route did not finish");
    };
    let (progress, found) = search(&links);
    assert!(matches!(progress, PathProgress::Found(_)), "{progress:?}");
    assert!(matches!(
        found.planned(),
        Planned::Mesh { fallback: None, .. }
    ));
    let (base, top) = (
        LiftEnd {
            id: ID,
            open: false,
        },
        LiftEnd { id: ID, open: true },
    );
    let taken: Vec<_> = found.passages().into_iter().flatten().collect();
    assert_eq!(
        taken,
        [
            Passage::Board(base),
            Passage::Ride(top),
            Passage::Alight(top),
            Passage::Alight(top),
        ]
    );
    assert!(!matches!(search(&Arc::default()).0, PathProgress::Found(_)));
}

/// How a walker on a lift fares: where they end, and which ends they asked
/// the lift for.
fn ride(
    scene: &Scene,
    route: &mut Route,
    trip: (Vec3, Vec3),
    lift: impl FnMut(u32, Option<LiftEnd>) -> f32,
) -> (RouteStep, Vec3, Vec<LiftEnd>) {
    ride_resting(scene, route, trip, None, lift)
}

/// [`ride`] on a lift that goes back by itself to the end it `rests` at.
fn ride_resting(
    scene: &Scene,
    route: &mut Route,
    (mut feet, goal): (Vec3, Vec3),
    rests: Option<LiftEnd>,
    mut lift: impl FnMut(u32, Option<LiftEnd>) -> f32,
) -> (RouteStep, Vec3, Vec<LiftEnd>) {
    const TICK: Duration = Duration::from_millis(150);
    let mut asked: Vec<LiftEnd> = Vec::new();
    let mut wanted = None;
    let mut rise = lift(0, None);
    for tick in 1..1200_u32 {
        let on = scene.at(rise).ground_door(feet, 0.5, 0.5) == Some(ID);
        let next = lift(tick, wanted.take());
        if on {
            feet.y += next - rise;
        }
        rise = next;
        let world = scene.at(rise);
        let away = |rest: &LiftEnd| (rise - if rest.open { TRAVEL } else { 0.0 }).abs() > 0.0;
        route.lifts_leaving(rests.into_iter().filter(away).collect());
        match route.next(&world, feet, goal, 4096, TICK * tick) {
            RouteStep::Searching => (),
            RouteStep::Lift(end) => {
                wanted = Some(end);
                if asked.last() != Some(&end) {
                    asked.push(end);
                }
            }
            RouteStep::Toward(next) => {
                let to = Vec3::new(next.x - feet.x, 0.0, next.z - feet.z).clamp_length_max(3.0);
                for _ in 0..3 {
                    feet = world.step(feet, to / 3.0, HEIGHT);
                }
            }
            end => return (end, feet, asked),
        }
    }
    panic!("route did not finish at {feet:?}, lift at {rise}");
}

/// A lift that goes to the end it is asked for, a unit a tick.
fn answering(mut rise: f32) -> impl FnMut(u32, Option<LiftEnd>) -> f32 {
    let mut to = rise;
    move |_, wanted| {
        if let Some(end) = wanted {
            to = if end.open { TRAVEL } else { 0.0 };
        }
        rise += (to - rise).clamp(-1.0, 1.0);
        rise
    }
}

#[test]
fn a_route_calls_a_lift_rides_it_and_walks_on_both_ways() {
    let scene = Scene::new();
    let (base, top) = (
        LiftEnd {
            id: ID,
            open: false,
        },
        LiftEnd { id: ID, open: true },
    );
    for (start, goal, rests, calls) in [
        // It stands at the other end, so it is called, then sent back.
        (GROUND, PLATFORM, TRAVEL, vec![base, top]),
        (PLATFORM, GROUND, 0.0, vec![top, base]),
        // It is there already.
        (GROUND, PLATFORM, 0.0, vec![top]),
    ] {
        let mut route = scene.route(start, goal);
        let (step, feet, asked) = ride(&scene, &mut route, (start, goal), answering(rests));
        assert_eq!(step, RouteStep::Arrived);
        assert!(feet.distance(goal) <= 1.5, "{feet:?}");
        assert_eq!(asked, calls);
    }
}

#[test]
fn a_lift_that_leaves_with_the_walker_barely_on_it_still_carries_them() {
    let scene = Scene::new();
    let mut route = scene.route(GROUND, PLATFORM);
    // Goes up and down by itself, whatever it is asked, stopping at the
    // ground just long enough to be stepped on.
    let goes = |tick: u32, _| {
        let at = tick % 240;
        match at {
            0..120 => (f32::from(u16::try_from(at).unwrap()) - 4.0).clamp(0.0, TRAVEL),
            _ => (160.0 - f32::from(u16::try_from(at).unwrap())).clamp(0.0, TRAVEL),
        }
    };
    let (step, feet, _) = ride(&scene, &mut route, (GROUND, PLATFORM), goes);
    assert_eq!(step, RouteStep::Arrived);
    assert!(feet.distance(PLATFORM) <= 1.5, "{feet:?}");
}

#[test]
fn a_lift_refused_is_no_way_any_more() {
    let scene = Scene::new();
    let mut route = scene.route(GROUND, PLATFORM);
    let world = scene.at(TRAVEL);
    let mut feet = GROUND;
    for tick in 0..400_u32 {
        match route.next(
            &world,
            feet,
            PLATFORM,
            4096,
            Duration::from_millis(150) * tick,
        ) {
            RouteStep::Lift(end) => route.refused_lift(end.id, feet, PLATFORM),
            RouteStep::Toward(next) => {
                let to = Vec3::new(next.x - feet.x, 0.0, next.z - feet.z).clamp_length_max(3.0);
                feet = world.step(feet, to, HEIGHT);
            }
            RouteStep::Searching => (),
            end => {
                assert!(route.partial() || end == RouteStep::Unreachable, "{end:?}");
                return;
            }
        }
    }
    panic!("route did not finish");
}

#[test]
fn the_islands_a_lift_reaches_are_carried_to() {
    let scene = Scene::new();
    let polygon = |at| scene.mesh.locate(at).unwrap().0;
    let islands = |lifts: &Lifts| {
        scene
            .mesh
            .islands_carried(polygon(GROUND), &[], lifts)
            .contains(&scene.mesh.island_of(polygon(PLATFORM)))
    };
    assert!(islands(&scene.lifts()));
    assert!(!islands(&Lifts::default()));
}

#[test]
fn a_walker_on_a_lift_rides_it_or_gets_off_it_first() {
    let scene = Scene::new();
    let mesh = MeshNavigator::new(Arc::clone(&scene.mesh));
    let end = |open| LiftEnd { id: ID, open };
    for (rise, goal, taken) in [
        // It stands at the other end from the goal, and at the same one.
        (
            0.0,
            PLATFORM,
            vec![
                Passage::Board(end(false)),
                Passage::Ride(end(true)),
                Passage::Alight(end(true)),
                Passage::Alight(end(true)),
            ],
        ),
        (0.0, GROUND, vec![Passage::Alight(end(false)); 2]),
        (TRAVEL, PLATFORM, vec![Passage::Alight(end(true)); 2]),
    ] {
        let start = Vec3::new(50.0, rise + LIP, -3.0);
        let world = scene.at(rise);
        let mut search = mesh.search(SearchRequest {
            start,
            goal,
            reach: 0.5,
            height: HEIGHT,
            doors: Vec::new(),
            pads: Arc::default(),
            lifts: scene.lifts(),
            drops: false,
            scope: Scope::Whole,
            goal_height: Some(1.0),
        });
        let path = loop {
            match search.advance(&world, 4096) {
                PathProgress::Searching => (),
                PathProgress::Found(path) => break path,
                PathProgress::Failed => panic!("no way from {start}"),
            }
        };
        assert!(
            matches!(search.planned(), Planned::Mesh { fallback: None, .. }),
            "{:?}",
            search.planned()
        );
        assert_eq!(path.len(), search.passages().len());
        assert_eq!(
            search.passages().into_iter().flatten().collect::<Vec<_>>(),
            taken
        );
        // And it is followed: here the lift goes where it is asked.
        let mut route = scene.route(start, goal);
        let (step, feet, _) = ride(&scene, &mut route, (start, goal), answering(rise));
        assert_eq!(step, RouteStep::Arrived);
        assert!(feet.distance(goal) <= 1.5, "{feet:?}");
    }
}

#[test]
fn no_way_drops_to_where_a_lift_comes_to_stand() {
    // A slab beside the deck at its base, over lower ground that goes on
    // under the deck: the near way down is off the slab's edge there.
    const UNDER: f32 = -8.0;
    let mut triangles = floor(UNDER, -100.0, 100.0);
    triangles.extend(
        floor(0.0, -20.0, 20.0)
            .into_iter()
            .map(|triangle| triangle.map(|[x, y, z]| [x + 80.1, y, z])),
    );
    let mut scene = Scene::new();
    scene.world = CollisionWorld::new(triangles.clone()).unwrap();
    scene.mesh = Arc::new(build(&triangles).0);
    let mesh = MeshNavigator::new(Arc::clone(&scene.mesh));
    let lands_under = |lifts: Arc<Lifts>| {
        let mut search = mesh.search(SearchRequest {
            start: Vec3::new(75.0, 0.0, 0.0),
            goal: Vec3::new(20.0, UNDER, 0.0),
            reach: 0.5,
            height: HEIGHT,
            doors: Vec::new(),
            pads: Arc::default(),
            lifts,
            drops: true,
            scope: Scope::Whole,
            goal_height: Some(1.0),
        });
        // The lift is away while the way is planned.
        let path = loop {
            match search.advance(&scene.at(TRAVEL), 4096) {
                PathProgress::Searching => (),
                PathProgress::Found(path) => break path,
                PathProgress::Failed => panic!("no way down"),
            }
        };
        let landing = path.iter().find(|at| at.y < UNDER + 1.0).unwrap();
        (DECK[0]..=DECK[1]).contains(&landing.x) && landing.z.abs() <= 10.0
    };
    assert!(lands_under(Arc::default()));
    assert!(!lands_under(scene.lifts()));
}

#[test]
fn a_walker_waits_for_a_lift_to_leave_the_place_it_stands_in() {
    // Under the column, which comes down there with the deck and goes back
    // up a good while later.
    let goal = Vec3::new(0.0, 0.0, 2.0);
    let scene = Scene::new();
    let (base, top) = (
        LiftEnd {
            id: ID,
            open: false,
        },
        LiftEnd { id: ID, open: true },
    );
    let returning = |starts: f32| {
        let (mut rise, mut sinks, mut stood) = (starts, false, 0);
        move |_, wanted: Option<LiftEnd>| {
            sinks |= wanted == Some(base);
            stood = if rise > 0.0 { 0 } else { stood + 1 };
            sinks &= stood < 200;
            rise = (rise
                + if sinks || (1..200).contains(&stood) {
                    -1.0
                } else {
                    1.0
                })
            .clamp(0.0, TRAVEL);
            rise
        }
    };
    // Down on it, then on to where it stands; and from the ground, with
    // the lift there when the walk is planned.
    for (start, starts, asks) in [
        (PLATFORM, TRAVEL, vec![base, top]),
        (GROUND, 0.0, vec![top]),
    ] {
        let mut route = scene.route(start, goal);
        let (step, feet, asked) = ride_resting(
            &scene,
            &mut route,
            (start, goal),
            Some(top),
            returning(starts),
        );
        assert_eq!(step, RouteStep::Arrived, "{feet:?} {asked:?} from {start}");
        assert!(feet.distance(goal) <= 1.5, "{feet:?}");
        assert_eq!(asked, asks);
    }
}
