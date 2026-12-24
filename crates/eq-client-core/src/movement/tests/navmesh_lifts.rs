//! A synthetic lift between a floor and a platform no walk joins.
use super::*;
use crate::movement::{
    CollisionMesh, Ledges, Lift, LiftEnd, LiftLink, Lifts, Navigator, Passage, PathProgress,
    Planned, Route, RouteStep, Scope, SearchRequest, path,
};
use glam::Vec3Swizzles;
use std::f32::consts::PI;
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
/// The top of the column, which no way leads to the deck from.
const COLUMN: f32 = LIP + 15.0;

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

/// A level floor `y` high between these sides.
fn slab(x: [f32; 2], y: f32, z: [f32; 2]) -> [[[f32; 3]; 3]; 2] {
    [
        [[x[0], y, z[0]], [x[0], y, z[1]], [x[1], y, z[1]]],
        [[x[0], y, z[0]], [x[1], y, z[1]], [x[1], y, z[0]]],
    ]
}

/// The lift's own triangles with its floor `rise` over where it is at rest,
/// and its deck between these sides.
fn lift_triangles(sides: [f32; 2], rise: f32) -> Vec<[[f32; 3]; 3]> {
    let deck = block([sides[0], LIP - 0.5, -10.0], [sides[1], LIP, 10.0]);
    let arm = block([4.0, LIP - 0.5, -1.0], [sides[0], LIP, 1.0]);
    let column = block([-4.0, LIP - 0.5, -4.0], [4.0, COLUMN, 4.0]);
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
    /// The deck's sides.
    deck: [f32; 2],
}

impl Scene {
    fn new() -> Self {
        let triangles = zone_triangles();
        Self {
            world: CollisionWorld::new(triangles.clone()).unwrap(),
            mesh: Arc::new(build(&triangles).0),
            lift: Lift::new(ID, Vec3::ZERO, lift_triangles(DECK, 0.0), TRAVEL).unwrap(),
            deck: DECK,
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
        let mesh = CollisionMesh::new(lift_triangles(self.deck, rise)).unwrap();
        world.set_door_obstacles(vec![(ID, Arc::new(mesh))]);
        world
    }

    fn route(&self, start: Vec3, goal: Vec3) -> Route {
        Route::new(start, goal, REACH, HEIGHT)
            .with_navigator(Box::new(MeshNavigator::new(Arc::clone(&self.mesh))))
            .with_lifts(self.lifts())
    }
}

const GROUND: Vec3 = Vec3::new(20.0, 0.0, 40.0);
const PLATFORM: Vec3 = Vec3::new(90.0, TRAVEL, 5.0);

#[test]
fn a_post_between_the_walker_and_the_lift_calls_for_a_step_aside() {
    let scene = Scene::new();
    let links = scene.lifts();
    let ride = links.rides().find(|ride| !ride.from.open).unwrap();
    let (wait, board) = (ride.wait, ride.board);
    let across = (board - wait).cross(Vec3::Y).normalize();
    let feet = wait + across * 1.4;
    let away = scene.at(TRAVEL);
    let mut route = scene.route(wait, PLATFORM);
    let step = |route: &mut Route, world: &CollisionWorld, at| {
        route.next(world, at, PLATFORM, 4096, Duration::ZERO)
    };
    for _ in 0..100 {
        if step(&mut route, &away, wait) != RouteStep::Searching {
            break;
        }
    }
    assert_eq!(step(&mut route, &away, feet), RouteStep::Lift(ride.from));
    let with_posts = |posts: &[Vec3]| {
        let mut triangles = lift_triangles(DECK, 0.0);
        for post in posts {
            triangles.extend(block(
                [post.x - 0.15, 0.0, post.z - 0.15],
                [post.x + 0.15, 10.0, post.z + 0.15],
            ));
        }
        let mut world = scene.world.clone();
        world.set_door_obstacles(vec![(ID, Arc::new(CollisionMesh::new(triangles).unwrap()))]);
        world
    };
    // The narrow walk can clear a post where the walker's own body cannot.
    let body = crate::movement::BodySphere::new(1.8, 3.0, 1.9).unwrap();
    let beside = wait + (board - wait).with_y(0.0).normalize() * 2.3 + across * 2.15;
    let wide = with_posts(&[beside]);
    assert!(path::walk(&wide, feet, board.xz(), HEIGHT).is_some());
    let sphere = wide.clone().with_body_sphere(Some(body));
    let fits = |from: Vec3, to: Vec3| {
        sphere
            .body_segment(from, (to - from).with_y(0.0), HEIGHT)
            .is_some_and(|at| at.xz().distance(to.xz()) <= 0.5)
    };
    assert!(!fits(feet, board), "{feet} {wait} {board} {beside}");
    assert!(fits(feet, wait) && fits(wait, board));
    assert_eq!(step(&mut route, &wide, feet), RouteStep::Toward(board));
    route.walks_as(Some(body), Vec::new());
    assert_eq!(step(&mut route, &wide, feet), RouteStep::Toward(wait));
    route.walks_as(None, Vec::new());

    // A post across each line leaves no way onto the deck.
    let post = feet.lerp(board, 0.3);
    let blocked = with_posts(&[post, wait.lerp(board, 0.3)]);
    assert!(path::walk(&blocked, wait, board.xz(), HEIGHT).is_none());
    assert_eq!(step(&mut route, &blocked, feet), RouteStep::Lift(ride.from));

    // With just the nearer post the planned approach is still clear.
    let here = with_posts(&[post]);
    assert!(
        path::walk(&here, feet, board.xz(), HEIGHT).is_none(),
        "{feet} {wait} {board}"
    );
    assert!(path::walk(&here, feet, wait.xz(), HEIGHT).is_some());
    assert!(path::walk(&here, wait, board.xz(), HEIGHT).is_some());
    assert_eq!(step(&mut route, &here, feet), RouteStep::Toward(wait));
    assert!(route.can_advance_facing(&here, feet, wait, (-across.x).atan2(-across.z)));
    assert_eq!(route.stride_end(&here, feet, wait, None), Some(wait));
    assert_eq!(step(&mut route, &here, wait), RouteStep::Toward(board));
    assert_eq!(step(&mut route, &here, board), RouteStep::Lift(ride.to()));
}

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
    assert!(Lift::new(ID, Vec3::ZERO, lift_triangles(DECK, 0.0), 1.0).is_none());
    assert!(Lift::new(ID, Vec3::ZERO, Vec::new(), TRAVEL).is_none());
    // Nor is one placed where no zone reaches, or nowhere at all.
    for far in [1.0e8, f32::INFINITY, f32::NAN] {
        let mut triangles = lift_triangles(DECK, 0.0);
        triangles[0][0][0] += far;
        assert!(Lift::new(ID, Vec3::ZERO, triangles, TRAVEL).is_none());
    }
    // One that stops short of the platform's height reaches only the ground.
    let mut scene = Scene::new();
    scene.lift = Lift::new(ID, Vec3::ZERO, lift_triangles(DECK, 0.0), TRAVEL - 6.0).unwrap();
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
            ledges: Ledges::default(),
            swims: None,
            ducks: None,
            body: None,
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

/// How far a walker goes from one look at the way to the next.
const STRIDE: f32 = 3.8;
/// How far they turn meanwhile, in radians.
const TURN: f32 = 0.4;
/// How near the goal ends the walk: a stride has to fall within it.
const REACH: f32 = 2.0;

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
    let mut yaw = 0.0_f32;
    let mut rise = lift(0, None);
    for tick in 1..1200_u32 {
        let deck = scene.at(rise);
        let on = deck.ground_door(feet, 0.5, 1.5) == Some(ID);
        let next = lift(tick, wanted.take());
        // It lifts them with it, but they only fall after it.
        if on && let Some(floor) = deck.nearest_ground(feet, 0.5, 1.5) {
            feet.y = floor + (next - rise).max(0.0);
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
                // They turn as fast as play lets them, and then take a whole
                // stride, which can end past the place they head for.
                let to = next - feet;
                let turn = (to.x.atan2(to.z) - yaw + PI).rem_euclid(2.0 * PI) - PI;
                yaw += turn.clamp(-TURN, TURN);
                if route.can_advance_facing(&world, feet, next, yaw) {
                    let uneven = f32::from(u8::try_from(tick % 5).unwrap()) * 0.2;
                    let way = Vec3::new(yaw.sin(), 0.0, yaw.cos()) * (STRIDE + uneven);
                    let from = feet;
                    for _ in 0..4 {
                        feet = world.step(feet, way / 4.0, HEIGHT);
                    }
                    // A grounded step stops at a ledge that play falls off.
                    if feet.distance(from) < 1.0 && next.y < feet.y - 2.0 {
                        feet = path::drop(
                            &world,
                            feet,
                            (feet + way).xz(),
                            HEIGHT,
                            crate::movement::HARMLESS_DROP,
                        )
                        .unwrap_or(feet);
                    }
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
        assert!(feet.distance(goal) <= REACH + 0.5, "{feet:?}");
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
    assert!(feet.distance(PLATFORM) <= REACH + 0.5, "{feet:?}");
}

#[test]
fn a_goal_on_a_lift_is_got_to_where_the_lift_takes_its_floor() {
    let scene = Scene::new();
    let (base, top) = (
        LiftEnd {
            id: ID,
            open: false,
        },
        LiftEnd { id: ID, open: true },
    );
    // Near a corner of the deck, off the way across it.
    let goal = Vec3::new(43.0, TRAVEL + LIP, -7.0);
    let below = Vec3::new(50.0, LIP, 0.0);
    for (start, at, calls) in [
        // It is brought to where they are, then taken to where the goal is.
        (GROUND, TRAVEL, vec![base, top]),
        (GROUND, 0.0, vec![top]),
        // It stands at the other end, or there already.
        (PLATFORM, 0.0, vec![top]),
        (PLATFORM, TRAVEL, vec![]),
        // They start on it, with the goal's floor away or not.
        (below, 0.0, vec![top]),
        (below + Vec3::Y * TRAVEL, TRAVEL, vec![]),
    ] {
        let mut route = scene.route(start, goal);
        let (step, feet, asked) = ride(&scene, &mut route, (start, goal), answering(at));
        assert_eq!(step, RouteStep::Arrived, "from {start} with it at {at}");
        assert!(feet.distance(goal) <= REACH + 0.5, "{feet:?}");
        assert_eq!(asked, calls, "from {start} with it at {at}");
    }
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
            ledges: Ledges::default(),
            swims: None,
            ducks: None,
            body: None,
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
        assert!(feet.distance(goal) <= REACH + 0.5, "{feet:?}");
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
            ledges: Ledges::off(crate::movement::HARMLESS_DROP),
            swims: None,
            ducks: None,
            body: None,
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
        assert!(feet.distance(goal) <= REACH + 0.5, "{feet:?}");
        assert_eq!(asked, asks);
    }
}

#[test]
fn a_way_off_a_lift_that_leaves_goes_on_where_it_stood() {
    // Aboard at the ground, to where the column stands until the lift goes
    // back up; whether they are still to ride it or not.
    let scene = Scene::new();
    let start = Vec3::new(50.0, LIP, -3.0);
    let goal = Vec3::new(0.0, 0.0, 2.0);
    let world = scene.at(0.0);
    for refused in [false, true] {
        let mut route = scene.route(start, goal);
        route.lifts_leaving(vec![LiftEnd { id: ID, open: true }]);
        if refused {
            route.refused_lift(ID, start, goal);
        }
        let step = (0..1000_u32)
            .map(|tick| {
                route.next(
                    &world,
                    start,
                    goal,
                    4096,
                    Duration::from_millis(tick.into()),
                )
            })
            .find(|step| *step != RouteStep::Searching);
        assert!(matches!(step, Some(RouteStep::Toward(_))), "{step:?}");
        assert!(!route.partial());
        let planned = route.planned().unwrap();
        assert!(
            matches!(planned, Planned::Mesh { fallback: None, .. }),
            "{planned:?}"
        );
    }
}

#[test]
fn no_stride_on_a_lift_misses_the_way_off_it() {
    // The platform reaches along the deck only from its middle, or from past
    // it, so the way off can be round a corner with no floor in it.
    for corner in [3.5, 6.0, 8.0] {
        let mut triangles = floor(0.0, -100.0, 100.0);
        triangles.extend(slab([60.0, 101.0], TRAVEL, [corner, 40.0]));
        let mut scene = Scene::new();
        scene.world = CollisionWorld::new(triangles.clone()).unwrap();
        scene.mesh = Arc::new(build(&triangles).0);
        scene.deck[1] = 59.5;
        scene.lift = Lift::new(ID, Vec3::ZERO, lift_triangles(scene.deck, 0.0), TRAVEL).unwrap();
        let goal = Vec3::new(90.0, TRAVEL, 25.0);
        let end = |open| LiftEnd { id: ID, open };
        // However their strides fall, from anywhere on the deck.
        for x in 0..8_u8 {
            for z in [-6.0, -3.0, 0.0, 3.0, 6.0] {
                let start = Vec3::new(42.0 + f32::from(x) * 2.1, LIP, z);
                let mut route = scene.route(start, goal);
                let (step, feet, asked) = ride(&scene, &mut route, (start, goal), answering(0.0));
                assert_eq!(step, RouteStep::Arrived, "{feet:?} from {start}, {corner}");
                assert_eq!(asked, [end(true)], "from {start}, {corner}");
            }
        }
    }
}

#[test]
fn a_walker_on_a_part_of_a_lift_away_from_its_deck_steps_down() {
    let scene = Scene::new();
    let start = Vec3::new(1.0, COLUMN, 0.5);
    for goal in [GROUND, PLATFORM] {
        let mut route = scene
            .route(start, goal)
            .with_ledges(Ledges::off(crate::movement::HARMLESS_DROP));
        let (step, feet, _) = ride(&scene, &mut route, (start, goal), answering(0.0));
        assert_eq!(step, RouteStep::Arrived, "{feet:?} to {goal}");
        assert!(feet.distance(goal) <= REACH + 0.5, "{feet:?}");
    }
}

#[test]
fn a_step_down_off_a_lift_is_no_deeper_than_the_walker_takes() {
    use crate::movement::{HARMLESS_DROP, lift::WayOff};
    let scene = Scene::new();
    let lifts = scene.lifts();
    let off = |rise: f32, down: f32| {
        let on = Vec3::new(1.0, COLUMN + rise, 0.5);
        let world = scene.at(rise);
        let way = lifts.off(&world, on, HEIGHT, Ledges::off(down));
        (way, lifts.standing(&world, on, HEIGHT))
    };
    assert!(matches!(off(0.0, COLUMN + 1.0).0, Some(WayOff::Down(..))));
    assert!(matches!(off(0.0, COLUMN - 1.0).0, Some(WayOff::Ride(_))));
    // Where they stand for the mesh is told without knowing their load.
    let high = HARMLESS_DROP + 2.0;
    let (way, stands) = off(high - COLUMN, high + 1.0);
    let Some(WayOff::Down(_, landing)) = way else {
        panic!("{way:?}")
    };
    assert_ne!(stands, landing);
}

#[test]
fn a_clear_step_back_remains_possible_when_the_body_will_slide_on_board() {
    let scene = Scene::new();
    let links = scene.lifts();
    let ride = links.rides().find(|ride| !ride.from.open).unwrap();
    let (wait, board) = (ride.wait, ride.board);
    let ahead = (board - wait).with_y(0.0).normalize();
    let across = ahead.cross(Vec3::Y);
    let feet = wait + ahead * 0.86 + across * 0.75;
    let post = feet.lerp(board, 0.26) + across * 0.35;
    let mut triangles = zone_triangles();
    triangles.extend(block(
        [post.x - 0.15, 0.0, post.z - 0.15],
        [post.x + 0.15, 10.0, post.z + 0.15],
    ));
    let mut world = CollisionWorld::new(triangles).unwrap();
    let deck = CollisionMesh::new(lift_triangles(DECK, 0.0)).unwrap();
    world.set_door_obstacles(vec![(ID, Arc::new(deck))]);
    let body = crate::movement::BodySphere::new(1.78, 3.75, 1.9).unwrap();
    let sphere = world.clone().with_body_sphere(Some(body));
    let fits = |from: Vec3, to: Vec3| {
        sphere
            .body_segment(from, (to - from).with_y(0.0), HEIGHT)
            .is_some_and(|at| at.xz().distance(to.xz()) <= 0.5)
    };
    assert!(
        path::walk(&world, feet, board.xz(), HEIGHT).is_none(),
        "{feet} {board} {post}"
    );
    assert!(path::walk(&world, feet, wait.xz(), HEIGHT).is_some());
    assert!(fits(feet, wait));
    assert!(path::walk(&world, wait, board.xz(), HEIGHT).is_some());
    assert!(!fits(wait, board));

    let away = scene.at(TRAVEL);
    let mut route = scene.route(wait, PLATFORM);
    route.walks_as(Some(body), Vec::new());
    let step = |route: &mut Route, world: &CollisionWorld, at| {
        route.next(world, at, PLATFORM, 4096, Duration::ZERO)
    };
    for _ in 0..100 {
        if step(&mut route, &away, wait) != RouteStep::Searching {
            break;
        }
    }
    assert_eq!(step(&mut route, &away, feet), RouteStep::Lift(ride.from));
    assert_eq!(step(&mut route, &world, feet), RouteStep::Toward(wait));
    assert_eq!(route.stride_end(&world, feet, wait, None), Some(wait));
    assert_eq!(step(&mut route, &world, wait), RouteStep::Toward(board));
    assert_eq!(step(&mut route, &world, board), RouteStep::Lift(ride.to()));
}
