use super::*;
use std::sync::Arc;

#[test]
fn an_empty_finished_route_cannot_authorize_a_new_tail_off_a_platform() {
    let world = CollisionWorld::new([
        [[-30.0, 0.0, -30.0], [30.0, 0.0, 30.0], [30.0, 0.0, -30.0]],
        [[-30.0, 0.0, -30.0], [-30.0, 0.0, 30.0], [30.0, 0.0, 30.0]],
        [[-30.0, 53.0, -30.0], [0.0, 53.0, 30.0], [0.0, 53.0, -30.0]],
        [[-30.0, 53.0, -30.0], [-30.0, 53.0, 30.0], [0.0, 53.0, 30.0]],
    ])
    .unwrap();
    let feet = Vec3::new(-1.0, 53.0, 0.0);
    let goal = Vec3::new(5.0, 0.0, 0.0);
    for drops in [0.0, crate::movement::HARMLESS_DROP] {
        let mut route = Route::new(feet, feet, 1.0, 6.0).with_ledges(Ledges::off(drops));
        // The old target was reached; the new target moved below it.
        route.search = None;
        assert_eq!(
            route.next(&world, feet, goal, 1, Duration::ZERO),
            RouteStep::Searching
        );
        assert!(route.is_searching());
    }
}

#[test]
fn a_finished_routes_new_tail_on_supported_ground_still_moves_directly() {
    let world = CollisionWorld::new([
        [[-30.0, 0.0, -30.0], [30.0, 0.0, 30.0], [30.0, 0.0, -30.0]],
        [[-30.0, 0.0, -30.0], [-30.0, 0.0, 30.0], [30.0, 0.0, 30.0]],
    ])
    .unwrap();
    let goal = Vec3::X * 10.0;
    let mut route = Route::new(Vec3::ZERO, Vec3::ZERO, 1.0, 6.0);
    route.search = None;
    assert_eq!(
        route.next(&world, Vec3::ZERO, goal, 1, Duration::ZERO),
        RouteStep::Toward(goal)
    );
    assert!(!route.is_searching());
}

fn quad(a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]) -> [[[f32; 3]; 3]; 2] {
    [[a, b, c], [a, c, d]]
}

#[test]
fn a_turning_route_waits_before_an_off_leg_climb_but_can_walk_its_planned_slope() {
    let mut triangles = quad(
        [-10., 0., -10.],
        [-10., 0., 10.],
        [10., 0., 10.],
        [10., 0., -10.],
    )
    .to_vec();
    // A thin, steep solid between floor samples beside the intended path.
    triangles.extend(quad(
        [1.2, 0., -5.],
        [1.2, 0., 5.],
        [1.7, 12., 5.],
        [1.7, 12., -5.],
    ));
    let world = CollisionWorld::new(triangles).unwrap();
    let feet = Vec3::ZERO;
    let toward = Vec3::Z * 10.;
    let route = Route::new(feet, toward, 1., 6.5);
    let right = std::f32::consts::FRAC_PI_2;
    assert!(!route.can_advance_facing(&world, feet, toward, right));
    assert!(route.can_advance_facing(&world, feet, toward, 0.));
    assert!(!route.can_advance_facing(&world, feet, toward, -right));
    let ramp = CollisionWorld::new(quad(
        [-10., -5., -10.],
        [-10., 5., 10.],
        [10., 5., 10.],
        [10., -5., -10.],
    ))
    .unwrap();
    assert!(route.can_advance_facing(&ramp, feet, Vec3::new(0., 5., 10.), 0.));
}

#[test]
fn a_stride_past_a_leg_goes_up_the_edge_the_way_climbs_next_and_off_no_drop() {
    // The floor changes height 2.5 ahead, past a leg that ends 1.5 ahead.
    let world = |beyond: f32| {
        let mut ground = quad(
            [-10., 0., -10.],
            [-10., 0., 2.5],
            [10., 0., 2.5],
            [10., 0., -10.],
        )
        .to_vec();
        ground.extend(quad(
            [-10., beyond, 2.5],
            [-10., beyond, 20.],
            [10., beyond, 20.],
            [10., beyond, 2.5],
        ));
        ground.extend(quad(
            [-10., 0., 2.5],
            [-10., beyond, 2.5],
            [10., beyond, 2.5],
            [10., 0., 2.5],
        ));
        CollisionWorld::new(ground).unwrap()
    };
    let (feet, toward) = (Vec3::ZERO, Vec3::Z * 1.5);
    let mut route = Route::new(feet, Vec3::Z * 10., 1., 6.);
    for (next, beyond, goes) in [
        (Some(Passage::Climb), 3.5, true),
        (Some(Passage::Climb), -6., false),
        // One to a ladder's foot ends there.
        (Some(Passage::Ladder), 3.5, true),
        (None, 3.5, false),
        (None, -6., false),
        (None, 0., true),
    ] {
        route.crossings = [None, next].into();
        let advances = route.can_advance_facing(&world(beyond), feet, toward, 0.);
        assert_eq!(advances, goes, "{next:?}, {beyond}");
    }
    // Where the way turns at the leg's end the stride ends there too, whatever
    // lies past it: a drop the way goes down, or a wall.
    let route = planned(Vec3::Z * 10., &[(toward, None), (Vec3::Z * 10., None)]);
    for beyond in [-6., 3.5] {
        assert!(
            route.can_advance_facing(&world(beyond), feet, toward, 0.),
            "{beyond}"
        );
    }
}

#[test]
fn a_routed_turn_keeps_forward_on_the_searched_leg_even_on_level_ground() {
    let world = CollisionWorld::new(quad(
        [-40., 0., -40.],
        [-40., 0., 40.],
        [40., 0., 40.],
        [40., 0., -40.],
    ))
    .unwrap();
    let feet = Vec3::ZERO;
    let toward = Vec3::Z * 30.;
    let route = Route::new(feet, toward, 1., 6.);
    // A clear first stride in any of these directions can start an arc far
    // from the ramp, or enter low headroom beside the route on the next tick.
    for degrees in [180.0_f32, 90.0, -90.0, 15.0] {
        assert!(!route.can_advance_facing(&world, feet, toward, degrees.to_radians()));
    }
    for degrees in [0.0_f32, 2.0, -2.0] {
        assert!(route.can_advance_facing(&world, feet, toward, degrees.to_radians()));
    }
}

#[test]
fn a_grounded_route_reaches_the_corner_before_taking_the_next_leg() {
    let world = CollisionWorld::new([[[-20., 0., -20.], [0., 0., 20.], [20., 0., -20.]]]).unwrap();
    let feet = Vec3::ZERO;
    let corner = Vec3::Z * 3.;
    let goal = corner + Vec3::X * 10.;
    let mut route = Route::new(feet, goal, 1., 6.);
    route.waypoints.extend([corner, goal]);
    // The next leg is walking distance across a flat floor, but starts at
    // the corner. A nearby foot sample has not reached that corner yet.
    route.advance_waypoints(&world, feet, false);
    assert_eq!(route.waypoints.front(), Some(&corner));
    // A long movement sample can legitimately cross the corner between ticks.
    route.advance_waypoints(&world, Vec3::Z * 5., false);
    assert_eq!(route.waypoints.front(), Some(&goal));
}

#[test]
fn a_walker_leaves_the_place_beside_a_ladder_once_the_way_on_from_it_holds() {
    let floor = quad(
        [-20., 0., -20.],
        [-20., 0., 20.],
        [20., 0., 20.],
        [20., 0., -20.],
    );
    // The ladder's side stands between the way on and who comes along it.
    let mut shut = floor.to_vec();
    for [a, b, c] in quad([0.6, 0., -8.], [0.6, 0., 8.], [0.6, 9., 8.], [0.6, 9., -8.]) {
        shut.extend([[a, b, c], [a, c, b]]);
    }
    let [open, shut] = [floor.to_vec(), shut].map(|ground| CollisionWorld::new(ground).unwrap());
    let (off, next) = (Vec3::Z * 2., Vec3::new(8., 0., 2.));
    // How far short of the place to get off to they are. By it they leave it
    // in any case: there is no better one.
    for (world, short, leaves) in [
        (&open, 0.5, true),
        (&open, 2.4, true),
        (&shut, 0.1, true),
        (&shut, 0.5, false),
        (&shut, 2.4, false),
    ] {
        let mut route = Route::new(off, next, 1., 6.);
        route.waypoints.extend([off, next]);
        route.crossings.extend([Some(Passage::Ladder), None]);
        let feet = off - Vec3::Z * short;
        // The sample went by the place, and the body slid back.
        route.path = Some((off, feet));
        route.advance_waypoints(world, feet, false);
        assert_eq!(route.waypoints.len(), if leaves { 1 } else { 2 }, "{short}");
    }
}

/// What plans a test's routes: every route test runs once with each of
/// [`planners`], so later tests inherit both.
#[derive(Clone)]
enum Planner {
    Grid,
    Mesh(Arc<crate::movement::navmesh::NavMesh>),
}

impl std::fmt::Debug for Planner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Grid => "grid",
            Self::Mesh(_) => "mesh",
        })
    }
}

impl Planner {
    /// A route as [`Route::new`] makes it, planned by this.
    fn route(&self, feet: Vec3, goal: Vec3, reach: f32, height: f32) -> Route {
        let route = Route::new(feet, goal, reach, height);
        match self {
            Self::Grid => route,
            Self::Mesh(mesh) => route.with_navigator(Box::new(
                crate::movement::navmesh::MeshNavigator::new(Arc::clone(mesh)),
            )),
        }
    }
}

/// The grid, then a mesh over `world`'s own triangles, its doors left
/// out as a zone's mesh leaves them, for a walker 6 tall.
fn planners(world: &CollisionWorld) -> [Planner; 2] {
    use crate::movement::navmesh::{NavMesh, Settings};
    let settings = Settings {
        cell_size: 0.25,
        tile: 16.0,
        ..Settings::walker(6.0)
    };
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let (mesh, _) =
        NavMesh::build(&world.terrain_triangles(), &settings, 2, &cancel).expect("not cancelled");
    [Planner::Grid, Planner::Mesh(Arc::new(mesh))]
}

/// Walks straight to each waypoint the route names, as a follower would.
fn follow(route: &mut Route, world: &CollisionWorld, mut feet: Vec3, goal: Vec3) -> Vec3 {
    for tick in 0..500_u64 {
        match route.next(world, feet, goal, 256, Duration::from_millis(tick * 150)) {
            RouteStep::Searching => (),
            RouteStep::Toward(next) => {
                // One online sample, stepped in slices as the live stepper does.
                let to = Vec3::new(next.x - feet.x, 0.0, next.z - feet.z).clamp_length_max(3.0);
                for _ in 0..3 {
                    feet = world.step(feet, to / 3.0, 6.0);
                }
            }
            RouteStep::Arrived => return feet,
            end @ (RouteStep::Unreachable
            | RouteStep::Stalled
            | RouteStep::OpenDoor(_)
            | RouteStep::Lift(_)
            | RouteStep::Bridge(_)) => {
                panic!("{end:?} at {feet:?}")
            }
        }
    }
    panic!("route did not finish");
}

fn falling_ledge() -> CollisionWorld {
    // An upper floor at y = 0 for z < 0, a lower one at y = -5 beyond it,
    // and the ledge's face between them.
    let mut triangles = quad(
        [-30.0, 0.0, -30.0],
        [-30.0, 0.0, 0.0],
        [30.0, 0.0, 0.0],
        [30.0, 0.0, -30.0],
    )
    .to_vec();
    triangles.extend(quad(
        [-30.0, -5.0, 0.0],
        [-30.0, -5.0, 30.0],
        [30.0, -5.0, 30.0],
        [30.0, -5.0, 0.0],
    ));
    triangles.extend(quad(
        [-30.0, -5.0, 0.0],
        [30.0, -5.0, 0.0],
        [30.0, 0.0, 0.0],
        [-30.0, 0.0, 0.0],
    ));
    CollisionWorld::new(triangles).unwrap()
}

/// Follows a route that drops off a ledge as the online walker does:
/// samples of `stride` toward the next waypoint, each stepped by the
/// airborne controller in five 50 ms slices, telling the route whether
/// it falls when `told`. Returns the feet at the end and how many samples
/// between leaving the edge and landing turned back on the one before.
fn follow_falling(planner: usize, start: Vec3, stride: f32, told: bool) -> (Vec3, usize) {
    use crate::movement::{AirborneController, MotionStep, PROVISIONAL_PHYSICS};
    let world = falling_ledge();
    let goal = Vec3::new(0.0, -5.0, 20.0);
    let mut feet = start;
    let mut route = planners(&world)[planner]
        .route(feet, goal, 1.5, 6.0)
        .with_ledges(Ledges::off(crate::movement::HARMLESS_DROP));
    let mut controller = AirborneController::default();
    let (mut reversals, mut last) = (0, None::<Vec3>);
    for tick in 0..500_u64 {
        let falling = told && controller.peak().is_some();
        let now = Duration::from_millis(tick * 250);
        match route.next_with(&world, (feet, falling), goal, 256, now) {
            RouteStep::Searching => (),
            RouteStep::Toward(next) => {
                let way = Vec3::new(next.x - feet.x, 0.0, next.z - feet.z).normalize_or_zero();
                let airborne = feet.y < -0.01 && feet.y > -4.99;
                if airborne && last.is_some_and(|last| last.dot(way) < 0.0) {
                    reversals += 1;
                }
                last = Some(way);
                for _ in 0..5 {
                    feet = controller.step(
                        &world,
                        feet,
                        PROVISIONAL_PHYSICS,
                        MotionStep {
                            horizontal: way * stride / 5.0,
                            jump: false,
                            seconds: 0.05,
                            height: 6.0,
                        },
                    );
                }
            }
            RouteStep::Arrived => return (feet, reversals),
            // Untold, the walk this test guards against may turn back
            // until its route gives up.
            RouteStep::Stalled if !told => return (feet, reversals),
            end => panic!("{end:?} at {feet:?}"),
        }
    }
    panic!("route did not finish");
}

#[test]
fn a_walker_falling_off_a_ledge_heads_on_instead_of_turning_back_under_it() {
    // At a run's sample, and at the 0.5 of a 16 ms frame.
    for planner in 0..2 {
        let mut turned_back = 0;
        for stride in [3.1, 3.26, 0.5] {
            for start in [Vec3::new(0.0, 0.0, -12.0), Vec3::new(0.81, 0.0, -11.19)] {
                let (end, reversals) = follow_falling(planner, start, stride, true);
                assert!((end.y + 5.0).abs() < 0.01, "stride {stride}: {end:?}");
                assert_eq!(reversals, 0, "turned back while falling, stride {stride}");
            }
            // Untold, the same walk turns back over the landing waypoint,
            // at strides that depend on where the planner puts it.
            let (_, untold) = follow_falling(planner, Vec3::new(0.81, 0.0, -11.19), stride, false);
            turned_back += untold;
        }
        assert!(
            turned_back > 0,
            "the walk this test guards against, planner {planner}"
        );
    }
}

/// A floor split by a wall across z = 0, with a doorway at 10 < x < 14 shut
/// by door 7, and an open gap at 16 < x < 20 when `gap` is set.
fn doorway(gap: bool) -> (CollisionWorld, Arc<crate::movement::CollisionMesh>) {
    doorway_moved(gap, Vec3::ZERO)
}

/// [`doorway`], moved by `by`.
fn doorway_moved(gap: bool, by: Vec3) -> (CollisionWorld, Arc<crate::movement::CollisionMesh>) {
    let moved = |t: [[f32; 3]; 3]| t.map(|p| (Vec3::from_array(p) + by).to_array());
    let mut triangles = quad(
        [-30.0, 0.0, -30.0],
        [-30.0, 0.0, 30.0],
        [30.0, 0.0, 30.0],
        [30.0, 0.0, -30.0],
    )
    .map(moved)
    .to_vec();
    let mut wall = |from: f32, to: f32| {
        triangles.extend(
            quad(
                [from, 0.0, 0.0],
                [to, 0.0, 0.0],
                [to, 10.0, 0.0],
                [from, 10.0, 0.0],
            )
            .map(moved),
        );
    };
    wall(-30.0, 10.0);
    if gap {
        wall(14.0, 16.0);
        wall(20.0, 30.0);
    } else {
        wall(14.0, 30.0);
    }
    let door = Arc::new(
        crate::movement::CollisionMesh::new(
            quad(
                [10.0, 0.0, 0.0],
                [14.0, 0.0, 0.0],
                [14.0, 10.0, 0.0],
                [10.0, 10.0, 0.0],
            )
            .map(moved)
            .to_vec(),
        )
        .unwrap(),
    );
    let mut world = CollisionWorld::new(triangles).unwrap();
    world.set_door_obstacles(vec![(7, Arc::clone(&door))]);
    (world, door)
}

/// Follows until the route asks for a door or ends.
fn follow_to_door(
    route: &mut Route,
    world: &CollisionWorld,
    mut feet: Vec3,
    goal: Vec3,
    from: u64,
) -> (RouteStep, Vec3) {
    for tick in from..from + 500 {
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

/// Runs each search on a thread of its own.
struct Threads;

impl Background for Threads {
    fn spawn(&self, job: Box<dyn FnOnce() + Send>) {
        std::thread::spawn(job);
    }
}

/// Keeps each search it is handed until the test runs it.
#[derive(Default)]
struct Held(std::sync::Mutex<Vec<Box<dyn FnOnce() + Send>>>);

impl Background for Held {
    fn spawn(&self, job: Box<dyn FnOnce() + Send>) {
        self.0.lock().unwrap().push(job);
    }
}

impl Held {
    fn run(&self) -> usize {
        let jobs = std::mem::take(&mut *self.0.lock().unwrap());
        let count = jobs.len();
        for job in jobs {
            job();
        }
        count
    }
}

#[test]
fn a_route_searched_off_the_caller_follows_the_same_waypoints_and_doors() {
    let (world, _) = doorway(true);
    for planner in planners(&world) {
        let (start, goal) = (Vec3::new(-20.0, 0.0, -10.0), Vec3::new(12.0, 0.0, 10.0));
        // However busy the machine, a thread of its own finishes this search.
        let first_step = |route: &mut Route| {
            let deadline = Instant::now() + Duration::from_secs(60);
            for tick in 0_u64.. {
                let now = Duration::from_millis(tick);
                match route.next(&world, start, goal, 256, now) {
                    RouteStep::Searching if Instant::now() < deadline => {
                        // The simulated tick advances above. Give the worker a turn.
                        std::thread::yield_now();
                    }
                    RouteStep::Searching => panic!("the search never finished"),
                    step => return step,
                }
            }
            unreachable!("the clock ran out first");
        };
        let mut inline = planner.route(start, goal, 1.0, 6.0).with_doors(vec![7]);
        let mut handed = planner
            .route(start, goal, 1.0, 6.0)
            .with_doors(vec![7])
            .with_background(Arc::new(Threads));
        assert_eq!(first_step(&mut handed), first_step(&mut inline));
        assert_eq!(handed.waypoints, inline.waypoints);
        assert_eq!(handed.crossings, inline.crossings);
        assert_eq!(handed.searched(), inline.searched());
        // Only the handed-off search reports where its time went.
        assert_eq!(inline.search_timing(), None);
        assert_eq!(
            handed.search_timing().map(|timing| timing.obstacles),
            Some(1)
        );
        assert!(inline.waypoints.len() > 1, "{:?}", inline.waypoints);
    }
}

#[test]
fn a_handed_off_search_holds_the_route_at_searching_until_its_result_arrives() {
    let world = open_field();
    for planner in planners(&world) {
        let (start, goal) = (Vec3::ZERO, Vec3::new(20.0, 0.0, 0.0));
        let held = Arc::new(Held::default());
        let mut route = planner
            .route(start, goal, 2.0, 6.0)
            .with_background(held.clone());
        // Every call while the search is away returns at once, whatever the budget.
        for tick in 0..20 {
            let now = Duration::from_millis(tick * 16);
            assert_eq!(
                route.next(&world, start, goal, 0, now),
                RouteStep::Searching
            );
        }
        assert_eq!(held.run(), 1);
        assert!(matches!(
            route.next(&world, start, goal, 0, Duration::from_secs(1)),
            RouteStep::Toward(_)
        ));
        assert!(!route.is_searching());

        // A search whose route is gone is told to stop, and runs safely without it.
        let mut route = planner
            .route(start, goal, 2.0, 6.0)
            .with_background(held.clone());
        assert_eq!(
            route.next(&world, start, goal, 0, Duration::ZERO),
            RouteStep::Searching
        );
        drop(route);
        assert_eq!(held.run(), 1);
    }
}

/// Follows with whole samples of `stride` toward each waypoint, never
/// shortened near it, as the online walker steps; says how it ends, and
/// how many samples turned back on the one before.
fn follow_strides(
    route: &mut Route,
    world: &CollisionWorld,
    mut feet: Vec3,
    goal: Vec3,
    stride: f32,
) -> (RouteStep, Vec3, usize) {
    let (mut reversals, mut last) = (0, None::<Vec3>);
    for tick in 0..2000_u64 {
        match route.next(world, feet, goal, 256, Duration::from_millis(tick * 100)) {
            RouteStep::Searching => (),
            RouteStep::Toward(next) => {
                let way = Vec3::new(next.x - feet.x, 0.0, next.z - feet.z).normalize_or_zero();
                if last.is_some_and(|last| last.dot(way) < 0.0) {
                    reversals += 1;
                }
                last = Some(way);
                for _ in 0..5 {
                    feet = world.step(feet, way * stride / 5.0, 6.0);
                }
            }
            end => return (end, feet, reversals),
        }
    }
    panic!("route did not finish");
}

#[test]
fn a_walker_whose_samples_step_over_a_waypoint_still_counts_it() {
    // A sample at run speed is longer than the reach circle is wide, so
    // it can end beyond a waypoint it walked through. Before the door,
    // the leg on through it fails the walk test, so no shortcut counts
    // that waypoint either: before the last sample's path counted, each
    // stride of 3.32 or more here turned back over it every sample until
    // the walk stalled; 3.32 is the stride the live stall measured, and
    // 0.5 that of a 16 ms frame.
    let (world, _) = doorway(false);
    for planner in planners(&world) {
        let goal = Vec3::new(12.0, 0.0, 10.0);
        for (stride, start) in [
            (3.32, Vec3::new(-20.0, 0.0, -20.0)),
            (3.32, Vec3::new(-10.0, 0.0, -22.0)),
            (3.32, Vec3::new(-10.0, 0.0, -10.0)),
            (0.5, Vec3::new(-20.0, 0.0, -20.0)),
            (0.5, Vec3::new(-10.0, 0.0, -10.0)),
            (0.5, Vec3::new(20.0, 0.0, -8.0)),
            (4.5, Vec3::new(-15.0, 0.0, -8.0)),
            (4.5, Vec3::new(0.0, 0.0, -8.0)),
            (4.5, Vec3::new(28.0, 0.0, -15.0)),
            (6.0, Vec3::new(-25.0, 0.0, -15.0)),
            (6.0, Vec3::new(20.0, 0.0, -8.0)),
            (7.6, Vec3::new(-15.0, 0.0, -8.0)),
            (7.6, Vec3::new(0.0, 0.0, -8.0)),
        ] {
            let mut route = planner.route(start, goal, 1.0, 6.0).with_doors(vec![7]);
            let (step, feet, reversals) = follow_strides(&mut route, &world, start, goal, stride);
            assert_eq!(
                (step, reversals),
                (RouteStep::OpenDoor(7), 0),
                "stride {stride} from {start:?}, at {feet:?}"
            );
        }
    }
}

#[test]
fn a_route_opens_a_closed_door_from_beside_it_and_walks_through_once_it_is_open() {
    let (world0, _) = doorway(false);
    for planner in planners(&world0) {
        let mut world = world0.clone();
        let (start, goal) = (Vec3::new(12.0, 0.0, -10.0), Vec3::new(12.0, 0.0, 10.0));
        let mut route = planner.route(start, goal, 1.0, 6.0).with_doors(vec![7]);
        let (step, feet) = follow_to_door(&mut route, &world, start, goal, 0);
        assert_eq!(step, RouteStep::OpenDoor(7));
        // Asked from beside the door, not from across the room.
        assert!(feet.z > -3.0 && feet.z < 0.0, "{feet:?}");
        // Waiting at the door is not a stall, however long the door takes.
        for tick in 0..100 {
            let now = Duration::from_millis(100_000 + tick * 150);
            assert_eq!(
                route.next(&world, feet, goal, 256, now),
                RouteStep::OpenDoor(7)
            );
        }
        // The door swings open: its collider leaves the doorway.
        world.set_door_obstacles(Vec::new());
        let (step, feet) = follow_to_door(&mut route, &world, feet, goal, 1000);
        assert_eq!(step, RouteStep::Arrived);
        assert!(feet.z > 8.0, "{feet:?}");
    }
}

#[test]
fn a_loaded_passage_keeps_the_original_background_search() {
    let (world, _) = doorway(false);
    for planner in planners(&world) {
        let start = Vec3::new(12., 0., -10.);
        let goal = Vec3::new(12., 0., 10.);
        let held = Arc::new(Held::default());
        let mut route = planner
            .route(start, goal, 1., 6.)
            .with_doors(vec![7])
            .with_background(held.clone());
        assert_eq!(
            route.next(&world, start, goal, 256, Duration::ZERO),
            RouteStep::Searching
        );
        route.refresh_passages(&world, start, goal, |_| true);
        assert_eq!(
            route.next(&world, start, goal, 256, Duration::ZERO),
            RouteStep::Searching
        );
        assert_eq!(held.run(), 1);
        assert_eq!(
            follow_to_door(&mut route, &world, start, goal, 1).0,
            RouteStep::OpenDoor(7)
        );
    }
}

#[test]
fn streaming_a_door_only_replans_a_complete_walk_if_a_remaining_leg_can_touch_it() {
    let (world, _) = doorway(false);
    let feet = Vec3::new(-12., 0., -10.);
    for (corner, goal, obstructed) in [
        (Vec3::new(-12., 0., 10.), Vec3::new(-10., 0., 12.), false),
        (Vec3::new(12., 0., -10.), Vec3::new(12., 0., 10.), true),
    ] {
        let mut route = Route::new(feet, goal, 1., 6.);
        route.search = None;
        route.waypoints.push_back(corner);
        route.refresh_passages(&world, feet, goal, |_| true);
        assert_eq!(route.doors, [7]);
        assert_eq!(route.is_searching(), obstructed);
        if !obstructed {
            assert_eq!(route.waypoints.front(), Some(&corner));
        }
    }
}

#[test]
fn streaming_a_door_replans_a_walk_that_ends_short_only_if_it_stands_on_the_way() {
    let (world, _) = doorway(false);
    let feet = Vec3::new(-12., 0., -10.);
    // The goal lies behind the door, where this walk doesn't get to.
    let goal = Vec3::new(12., 0., 10.);
    for (end, obstructed) in [
        (Vec3::new(12., 0., -10.), false),
        (Vec3::new(12., 0., 4.), true),
    ] {
        let mut route = planned(goal, &[(Vec3::new(12., 0., -10.), None), (end, None)]);
        route.partial = true;
        route.refresh_passages(&world, feet, goal, |_| true);
        assert_eq!(route.is_searching(), obstructed, "{end}");
    }
}

/// A quay that ends at z 0.
fn quay() -> CollisionWorld {
    CollisionWorld::new([
        [[-20., 0., -20.], [-20., 0., 0.], [20., 0., 0.]],
        [[-20., 0., -20.], [20., 0., 0.], [20., 0., -20.]],
    ])
    .unwrap()
}

#[test]
fn a_walk_that_ends_short_at_a_brink_goes_right_up_to_it() {
    let world = quay();
    let (feet, end) = (Vec3::new(0., 0., -2.), Vec3::new(0., 0., -0.2));
    let mut route = planned(Vec3::new(0., 0., 40.), &[(end, None)]);
    route.partial = true;
    assert_eq!(route.stride_end(&world, feet, end, None), Some(end));
    assert!(route.can_advance_facing(&world, feet, end, 0.0));
}

#[test]
fn a_walker_goes_into_the_water_from_a_corner_with_none_straight_ahead() {
    let (feet, corner) = (Vec3::new(0., 0., -2.), Vec3::new(0., 0., -0.2));
    let out = Vec3::new(-10., -6., 6.);
    // The water begins beside the corner, or lies ahead as well.
    for (side, end) in [(-1., Some(corner)), (20., None)] {
        let pool = (
            Vec3::new(-20., -30., 0.),
            Vec3::new(side, -2., 30.),
            crate::movement::Liquid::Water,
        );
        let world = quay().with_liquids(crate::movement::liquids::Boxes(vec![pool]));
        let route = planned(out, &[(corner, None), (out, Some(Passage::Swim))]);
        assert_eq!(route.stride_end(&world, feet, corner, None), end);
        assert!(
            route.can_advance_facing(&world, feet, corner, 0.0),
            "{side}"
        );
    }
}

/// The quay of [`quay`] with a face down into deep water.
fn deep_quay() -> CollisionWorld {
    let ground = [
        [[-20., 0., -20.], [-20., 0., 0.], [20., 0., 0.]],
        [[-20., 0., -20.], [20., 0., 0.], [20., 0., -20.]],
        [[-20., 0., 0.], [-20., -30., 0.], [20., -30., 0.]],
        [[-20., 0., 0.], [20., -30., 0.], [20., 0., 0.]],
    ];
    let pool = (
        Vec3::new(-20., -30., 0.),
        Vec3::new(20., -2., 60.),
        crate::movement::Liquid::Water,
    );
    CollisionWorld::new(ground)
        .unwrap()
        .with_liquids(crate::movement::liquids::Boxes(vec![pool]))
}

#[test]
fn one_whose_run_took_them_into_the_water_does_not_come_up_for_where_to_get_in() {
    let swim = Some(Passage::Swim);
    let (over, below) = (Vec3::new(0., 0., 3.), Vec3::new(0., -9., 3.));
    let far = Vec3::new(0., -9., 40.);
    let mut route = planned(far, &[(over, swim), (below, swim), (far, swim)]);
    route.advance_waypoints(&deep_quay(), Vec3::new(0., -7., 18.), false);
    assert_eq!(route.waypoints.front(), Some(&far));
}

#[test]
fn a_wide_swimmer_held_off_a_bank_is_there() {
    let swim = Some(Passage::Swim);
    let (float, bank) = (Vec3::new(0., -6., 1.5), Vec3::new(0., 0., -0.75));
    let inland = Vec3::new(0., 0., -15.);
    for (away, front) in [(3.8, bank), (6.0, float)] {
        let mut route = planned(inland, &[(float, swim), (bank, swim), (inland, None)]);
        route.advance_waypoints(&deep_quay(), Vec3::new(0., -6., away), false);
        assert_eq!(route.waypoints.front(), Some(&front), "{away}");
    }
}

#[test]
fn newly_streamed_door_geometry_preserves_a_refusal_and_does_not_reset_for_hinges() {
    let (mut world, leaf) = doorway(false);
    let start = Vec3::new(12., 0., -10.);
    let goal = Vec3::new(12., 0., 10.);
    let mut route = Route::new(start, goal, 1., 6.).with_doors(vec![7]);
    route.refresh_passages(&world, start, goal, |_| true);
    route.refused(7, start, goal);
    world.set_door_obstacles(vec![(26, Arc::clone(&leaf))]);
    route.refresh_passages(&world, start, goal, |_| true);
    assert_eq!(route.doors, [26]);
    assert!(matches!(route.replan, Replan::Ready));
    route.search = None;
    world.set_door_obstacles(vec![
        (26, Arc::clone(&leaf)),
        (7, Arc::clone(&leaf)),
        (9, leaf),
    ]);
    route.refresh_passages(&world, start, goal, |id| id != 9);
    assert!(!route.is_searching());
    assert_eq!(route.doors, [26]);
    world.set_door_obstacles(Vec::new());
    route.refresh_passages(&world, start, goal, |_| true);
    assert!(!route.is_searching());
}

#[test]
fn a_far_door_unseen_when_planned_and_shut_on_arrival_is_opened_without_a_stall() {
    let (world0, door) = doorway(false);
    for planner in planners(&world0) {
        let mut world = world0.clone();
        world.set_door_obstacles(Vec::new());
        let (start, goal) = (Vec3::new(12.0, 0.0, -10.0), Vec3::new(12.0, 0.0, 10.0));
        let mut route = planner.route(start, goal, 1.0, 6.0).with_doors(vec![7]);
        let mut feet = start;
        // Without a collider when planned: open, or too far away to be loaded.
        let mut shut = None;
        let mut asked = None;
        for tick in 0..500_u64 {
            // Shut as the walker nears the doorway.
            if shut.is_none() && feet.z > -6.0 {
                world.set_door_obstacles(vec![(7, Arc::clone(&door))]);
                shut = Some(tick);
            }
            match route.next(&world, feet, goal, 256, Duration::from_millis(tick * 150)) {
                RouteStep::Searching => (),
                RouteStep::Toward(next) => {
                    let to = Vec3::new(next.x - feet.x, 0.0, next.z - feet.z).clamp_length_max(3.0);
                    for _ in 0..3 {
                        feet = world.step(feet, to / 3.0, 6.0);
                    }
                }
                RouteStep::OpenDoor(id) => {
                    asked = Some((id, tick));
                    break;
                }
                end => panic!("{end:?} at {feet:?}"),
            }
        }
        let (id, tick) = asked.expect("the shut door is asked for");
        assert_eq!(id, 7);
        assert!(feet.z < 0.0, "{feet:?}");
        // Asked for as the walker meets it, well before the 3 s stall (20 ticks).
        let shut = shut.unwrap();
        assert!(tick - shut < 8, "asked {} ticks after it shut", tick - shut);
        // The walker opens it and goes on through.
        world.set_door_obstacles(Vec::new());
        let (step, feet) = follow_to_door(&mut route, &world, feet, goal, tick + 1);
        assert_eq!(step, RouteStep::Arrived);
        assert!(feet.z > 8.0, "{feet:?}");
    }
}

/// A floor split by a wall across z = 0 with a wide doorway, 6 < x < 14,
/// shut by door 7; and that door standing open with its leaf swung toward
/// the walker, across `leaf` (the x span it covers) at z = -1.5.
fn wide_doorway(leaf: (f32, f32)) -> (CollisionWorld, Vec<[[f32; 3]; 3]>) {
    let mut triangles = quad(
        [-30.0, 0.0, -30.0],
        [-30.0, 0.0, 30.0],
        [30.0, 0.0, 30.0],
        [30.0, 0.0, -30.0],
    )
    .to_vec();
    for (from, to) in [(-30.0, 6.0), (14.0, 30.0)] {
        triangles.extend(quad(
            [from, 0.0, 0.0],
            [to, 0.0, 0.0],
            [to, 10.0, 0.0],
            [from, 10.0, 0.0],
        ));
    }
    let shut = crate::movement::CollisionMesh::new(quad(
        [6.0, 0.0, 0.0],
        [14.0, 0.0, 0.0],
        [14.0, 10.0, 0.0],
        [6.0, 10.0, 0.0],
    ))
    .unwrap();
    let mut world = CollisionWorld::new(triangles).unwrap();
    world.set_door_obstacles(vec![(7, Arc::new(shut))]);
    let open = quad(
        [leaf.0, 0.0, -1.5],
        [leaf.1, 0.0, -1.5],
        [leaf.1, 10.0, -1.5],
        [leaf.0, 10.0, -1.5],
    )
    .to_vec();
    (world, open)
}

/// The collision floor continues past the mesh, too far for a walk to the
/// mesh's own end to do, so this takes the real `OffMesh` fallback before it reaches door 7. No route or crossing is injected.
fn off_mesh_door_route() -> (Route, Vec3, Vec3) {
    let approach = CollisionWorld::new(quad(
        [-30., 0., -30.],
        [-30., 0., -5.],
        [30., 0., -5.],
        [30., 0., -30.],
    ))
    .unwrap();
    let [_, planner] = planners(&approach);
    let (start, goal) = (Vec3::new(12., 0., -10.), Vec3::new(12., 0., 20.));
    let Planner::Mesh(mesh) = &planner else {
        unreachable!("the second planner is the mesh");
    };
    assert!(mesh.locate(start).is_some());
    assert!(mesh.locate(goal).is_none());
    (
        planner.route(start, goal, 1., 6.).with_doors(vec![7]),
        start,
        goal,
    )
}

#[test]
fn an_off_mesh_grid_fallback_passes_around_the_requested_doors_open_leaf() {
    let (mut world, open) = wide_doorway((10., 14.));
    let (mut route, start, goal) = off_mesh_door_route();
    let (step, feet) = follow_to_door(&mut route, &world, start, goal, 0);
    assert_eq!(step, RouteStep::OpenDoor(7));
    assert!(feet.z > -3. && feet.z < 0., "{feet:?}");
    assert!(matches!(
        route.planned(),
        Some(Planned::Mesh {
            fallback: Some(super::super::Fallback::OffMesh),
            ..
        })
    ));
    // The server's open state alone is not a collision update. Until the
    // drawn leaf leaves its shut pose, the same requested door must still block.
    assert_eq!(
        route.next(&world, feet, goal, 256, Duration::from_secs(100)),
        RouteStep::OpenDoor(7)
    );
    world.set_door_obstacles(vec![(
        7,
        Arc::new(crate::movement::CollisionMesh::new(open).unwrap()),
    )]);
    // The leaf remains solid: the original straight approach is still blocked.
    assert_eq!(
        route.next(&world, feet, goal, 256, Duration::from_secs(101)),
        RouteStep::OpenDoor(7)
    );
    route.reroute(&world, feet, goal, 7);
    let (step, feet) = follow_to_door(&mut route, &world, feet, goal, 1000);
    assert_eq!(route.detoured(), Some(true));
    assert_eq!(route.planned(), Some(&Planned::Grid));
    assert_eq!(step, RouteStep::Arrived);
    assert!(!route.partial());
    assert!(feet.z > 8., "{feet:?}");
}

#[test]
fn an_off_mesh_grid_fallback_keeps_a_truly_blocking_open_leaf_solid() {
    let (mut world, open) = wide_doorway((5., 15.));
    let (mut route, start, goal) = off_mesh_door_route();
    let (step, feet) = follow_to_door(&mut route, &world, start, goal, 0);
    assert_eq!(step, RouteStep::OpenDoor(7));
    assert!(matches!(
        route.planned(),
        Some(Planned::Mesh {
            fallback: Some(super::super::Fallback::OffMesh),
            ..
        })
    ));
    world.set_door_obstacles(vec![(
        7,
        Arc::new(crate::movement::CollisionMesh::new(open).unwrap()),
    )]);
    route.reroute(&world, feet, goal, 7);
    let (step, stopped) = follow_to_door(&mut route, &world, feet, goal, 1000);
    assert_eq!(route.detoured(), Some(false));
    assert_eq!(route.planned(), Some(&Planned::Grid));
    assert_eq!(step, RouteStep::OpenDoor(7));
    assert!(stopped.z < 0., "{stopped:?}");
}

#[test]
fn a_door_that_swings_toward_the_walker_is_passed_around_its_open_leaf() {
    let (world0, leaf) = wide_doorway((10.0, 14.0));
    for planner in planners(&world0) {
        let mut world = world0.clone();
        let (start, goal) = (Vec3::new(12.0, 0.0, -10.0), Vec3::new(12.0, 0.0, 10.0));
        let mut route = planner.route(start, goal, 1.0, 6.0).with_doors(vec![7]);
        let (step, feet) = follow_to_door(&mut route, &world, start, goal, 0);
        assert_eq!(step, RouteStep::OpenDoor(7));
        // Open: the doorway is clear but the leaf now stands in the straight way.
        let leaf = crate::movement::CollisionMesh::new(leaf.clone()).unwrap();
        world.set_door_obstacles(vec![(7, Arc::new(leaf))]);
        assert_eq!(
            route.next(&world, feet, goal, 256, Duration::from_secs(100)),
            RouteStep::OpenDoor(7)
        );
        route.reroute(&world, feet, goal, 7);
        let (step, feet) = follow_to_door(&mut route, &world, feet, goal, 1000);
        assert_eq!(step, RouteStep::Arrived);
        assert!(feet.z > 8.0, "{feet:?}");
        // Only a short way round was searched, not the whole route again.
        let (expanded, _) = route.searched().unwrap();
        assert!(expanded < 500, "{expanded}");
    }
}

#[test]
fn a_detour_keeps_a_later_door_on_the_kept_route_aligned_with_its_waypoint() {
    let (_, leaf) = wide_doorway((10.0, 14.0));
    // A second wall at z = 10, its doorway, 10 < x < 14, shut by door 8.
    let second = |z: f32| {
        crate::movement::CollisionMesh::new(quad(
            [10.0, 0.0, z],
            [14.0, 0.0, z],
            [14.0, 10.0, z],
            [10.0, 10.0, z],
        ))
        .unwrap()
    };
    let mut triangles = quad(
        [-30.0, 0.0, -30.0],
        [-30.0, 0.0, 30.0],
        [30.0, 0.0, 30.0],
        [30.0, 0.0, -30.0],
    )
    .to_vec();
    for (from, to) in [(-30.0, 6.0), (14.0, 30.0)] {
        triangles.extend(quad(
            [from, 0.0, 0.0],
            [to, 0.0, 0.0],
            [to, 10.0, 0.0],
            [from, 10.0, 0.0],
        ));
    }
    for (from, to) in [(-30.0, 10.0), (14.0, 30.0)] {
        triangles.extend(quad(
            [from, 0.0, 10.0],
            [to, 0.0, 10.0],
            [to, 10.0, 10.0],
            [from, 10.0, 10.0],
        ));
    }
    let world0 = CollisionWorld::new(triangles).unwrap();
    for planner in planners(&world0) {
        let mut world = world0.clone();
        let shut = crate::movement::CollisionMesh::new(quad(
            [6.0, 0.0, 0.0],
            [14.0, 0.0, 0.0],
            [14.0, 10.0, 0.0],
            [6.0, 10.0, 0.0],
        ))
        .unwrap();
        let door8 = Arc::new(second(10.0));
        world.set_door_obstacles(vec![(7, Arc::new(shut)), (8, Arc::clone(&door8))]);
        let (start, goal) = (Vec3::new(12.0, 0.0, -10.0), Vec3::new(12.0, 0.0, 20.0));
        let mut route = planner.route(start, goal, 1.0, 6.0).with_doors(vec![7, 8]);
        let (step, feet) = follow_to_door(&mut route, &world, start, goal, 0);
        assert_eq!(step, RouteStep::OpenDoor(7));
        let leaf = Arc::new(crate::movement::CollisionMesh::new(leaf.clone()).unwrap());
        world.set_door_obstacles(vec![(7, leaf), (8, door8)]);
        route.reroute(&world, feet, goal, 7);
        for tick in 0..50 {
            if route.next(
                &world,
                feet,
                goal,
                256,
                Duration::from_millis(200_000 + tick),
            ) != RouteStep::Searching
            {
                break;
            }
        }
        assert_eq!(route.detoured(), Some(true));
        // Door 8's crossing is still on the waypoint just past its wall.
        let crossing = route
            .crossings
            .iter()
            .position(|door| *door == Some(Passage::Door(8)))
            .unwrap();
        assert!(route.waypoints[crossing].z >= 10.0, "{:?}", route.waypoints);
        assert!(
            route.waypoints[crossing - 1].z < 10.0,
            "{:?}",
            route.waypoints
        );
        let (step, _) = follow_to_door(&mut route, &world, feet, goal, 1000);
        assert_eq!(step, RouteStep::OpenDoor(8));
    }
}

#[test]
fn the_detour_around_an_open_leaf_may_not_plan_to_open_it_again() {
    let mut world = CollisionWorld::new(quad(
        [-40., 0., -40.],
        [-40., 0., 40.],
        [40., 0., 40.],
        [40., 0., -40.],
    ))
    .unwrap();
    let leaf = crate::movement::CollisionMesh::new(quad(
        [-18., 0., 0.],
        [18., 0., 0.],
        [18., 10., 0.],
        [-18., 10., 0.],
    ))
    .unwrap();
    world.set_door_obstacles(vec![(7, Arc::new(leaf))]);
    let start = Vec3::new(0., 0., -5.);
    let goal = Vec3::new(0., 0., 15.);
    let mut route = Route::new(start, goal, 1., 6.).with_doors(vec![7]);
    // The original plan had a passage here. Its open leaf now stands across
    // the approach, with space to walk around either end.
    route.waypoints.push_back(goal);
    route.crossings.push_back(Some(Passage::Door(7)));
    route.reroute(&world, start, goal, 7);
    let (step, _) = follow_to_door(&mut route, &world, start, goal, 0);
    assert_eq!(route.detoured(), Some(true));
    assert_eq!(step, RouteStep::Arrived);
}

#[test]
fn the_detour_around_an_open_leaf_leaves_room_for_the_walkers_own_body() {
    let across = |from: f32, to: f32| {
        let mesh = quad([from, 0., 0.], [to, 0., 0.], [to, 10., 0.], [from, 10., 0.]);
        let back = mesh.map(|[a, b, c]| [c, b, a]);
        let both = mesh.into_iter().chain(back);
        Arc::new(crate::movement::CollisionMesh::new(both).unwrap())
    };
    let (feet, goal) = (Vec3::new(0., 0., -3.), Vec3::Z * 12.);
    // The near way leads through a gap 3 wide between the open leaf's end and
    // a wall, the other one round the leaf's far end.
    let passes = |radius: Option<f32>| {
        let mut world = open_field();
        world.set_door_obstacles(vec![(7, across(-8., 2.)), (9, across(5., 40.))]);
        let own = radius.and_then(|radius| crate::movement::BodySphere::new(radius, 4.4, 1.9));
        let mut route = Route::new(feet, goal, 1., 6.).with_doors(vec![7]);
        route.waypoints.push_back(goal);
        route.crossings.push_back(Some(Passage::Door(7)));
        route.walks_as(own, Vec::new());
        route.reroute(&world, feet, goal, 7);
        let own = world.clone().with_body_sphere(own);
        let (mut at, mut passed) = (feet, None);
        for tick in 0..300_u64 {
            match route.next(&world, at, goal, 256, Duration::from_millis(tick * 100)) {
                RouteStep::Searching => (),
                RouteStep::Toward(next) => {
                    let to = (next - at).with_y(0.).clamp_length_max(1.);
                    let step = own.body_segment(at, to, 6.).unwrap_or(at + to);
                    if at.z < 0. && step.z >= 0. {
                        passed = Some(step.x);
                    }
                    at = step;
                }
                RouteStep::Arrived => return passed,
                end => panic!("{end:?} at {at:?}"),
            }
        }
        panic!("still at {at:?}")
    };
    assert!(passes(None).is_some_and(|x| x > 2.));
    assert!(passes(Some(1.0)).is_some_and(|x| x > 2.));
    assert!(passes(Some(2.08)).is_some_and(|x| x < -8.));
}

#[test]
fn a_door_whose_open_leaf_still_blocks_the_doorway_is_asked_for_again() {
    let (world0, leaf) = wide_doorway((5.0, 15.0));
    for planner in planners(&world0) {
        let mut world = world0.clone();
        let (start, goal) = (Vec3::new(12.0, 0.0, -10.0), Vec3::new(12.0, 0.0, 10.0));
        let mut route = planner.route(start, goal, 1.0, 6.0).with_doors(vec![7]);
        let (step, feet) = follow_to_door(&mut route, &world, start, goal, 0);
        assert_eq!(step, RouteStep::OpenDoor(7));
        let leaf = crate::movement::CollisionMesh::new(leaf.clone()).unwrap();
        world.set_door_obstacles(vec![(7, Arc::new(leaf))]);
        route.reroute(&world, feet, goal, 7);
        // The search around it still has to pass the same door, so the walk
        // refuses it ("it opened but still blocks the way").
        let (step, _) = follow_to_door(&mut route, &world, feet, goal, 1000);
        assert_eq!(step, RouteStep::OpenDoor(7));
    }
}

/// Two floors with a gap from x = -20 to x = 20 between them, and a pit under
/// it. Doors 21 and 22 are the halves of a drawbridge, hinged at either edge,
/// each standing raised unless it is in `down`.
fn drawbridge(down: &[u8]) -> CollisionWorld {
    let floor = |from: f32, to: f32, y: f32| {
        let corner = |x: f32, z: f32| [x, y, z];
        quad(
            corner(from, -5.0),
            corner(from, 5.0),
            corner(to, 5.0),
            corner(to, -5.0),
        )
    };
    let slab = |x: f32| {
        let corner = |y: f32, z: f32| [x, y, z];
        quad(
            corner(0.0, -5.0),
            corner(0.0, 5.0),
            corner(20.0, 5.0),
            corner(20.0, -5.0),
        )
    };
    let mesh = |triangles: [[[f32; 3]; 3]; 2]| {
        Arc::new(crate::movement::CollisionMesh::new(triangles.to_vec()).unwrap())
    };
    let ground = [
        floor(-50.0, -20.0, 0.0),
        floor(20.0, 50.0, 0.0),
        floor(-50.0, 50.0, -60.0),
    ];
    let mut world = CollisionWorld::new(ground.concat()).unwrap();
    let lying = |id| match id {
        21 => mesh(floor(-20.0, 0.0, 0.0)),
        _ => mesh(floor(0.0, 20.0, 0.0)),
    };
    let stands = |id: u8| match id {
        _ if down.contains(&id) => lying(id),
        21 => mesh(slab(-20.0)),
        _ => mesh(slab(20.0)),
    };
    world.set_door_obstacles(vec![(21, stands(21)), (22, stands(22))]);
    world.set_bridges(vec![(21, lying(21)), (22, lying(22))]);
    world
}

#[test]
fn a_route_lowers_both_halves_of_a_drawbridge_from_either_side() {
    let (west, east) = (Vec3::new(-35.0, 0.0, 0.0), Vec3::new(35.0, 0.0, 0.0));
    let world = drawbridge(&[]);
    for planner in planners(&world) {
        for (start, goal, [first, second]) in [(west, east, [21, 22]), (east, west, [22, 21])] {
            let mut route = planner
                .route(start, goal, 1.0, 6.0)
                .with_doors(vec![21, 22]);
            let (step, feet) = follow_to_door(&mut route, &world, start, goal, 0);
            assert_eq!(step, RouteStep::OpenDoor(first));
            assert!(!route.partial() && feet.x.abs() > 20.0, "{feet:?}");
            // With one half down, the walk goes to its end for the other.
            let half = drawbridge(&[first]);
            let (step, feet) = follow_to_door(&mut route, &half, feet, goal, 1000);
            assert_eq!(step, RouteStep::OpenDoor(second), "{feet:?}");
            assert!(feet.x.abs() < 6.0 && feet.y.abs() < 1.0, "{feet:?}");
            let (step, feet) = follow_to_door(&mut route, &drawbridge(&[21, 22]), feet, goal, 2000);
            assert_eq!(step, RouteStep::Arrived);
            assert!(feet.distance(goal) < 2.0, "{feet:?}");
        }
        // Where one half may not be lowered, half the gap is still there.
        let mut route = planner.route(west, east, 1.0, 6.0).with_doors(vec![21]);
        follow_to_door(&mut route, &world, west, east, 0);
        assert!(route.partial());
    }
}

#[test]
fn a_route_waits_beside_a_lowered_drawbridge_that_would_rise_under_the_walker() {
    let (west, east) = (Vec3::new(-35.0, 0.0, 0.0), Vec3::new(35.0, 0.0, 0.0));
    let (up, down) = (drawbridge(&[]), drawbridge(&[21, 22]));
    let across = down.bridge_length(&[21, 22]);
    assert!((across - 41.0).abs() < 1.0, "{across}");
    for planner in planners(&up) {
        for (start, goal, [first, second]) in [(west, east, [21, 22]), (east, west, [22, 21])] {
            let route = |rising| {
                let route = planner.route(start, goal, 1.0, 6.0);
                let mut route = route.with_doors(vec![21, 22]);
                route.bridges_rising(rising);
                route
            };
            // It goes on over one that stays down, or long enough.
            for stays in [vec![], vec![(first, 200.0), (second, 200.0)]] {
                let end = follow_to_door(&mut route(stays), &down, start, goal, 0);
                assert_eq!(end.0, RouteStep::Arrived);
            }
            // With either half too soon to rise, or up already, it waits
            // on firm ground.
            for [near, far] in [[50.0, 50.0], [200.0, 50.0], [200.0, 0.0]] {
                let mut route = route(vec![(first, near), (second, far)]);
                let (step, feet) = follow_to_door(&mut route, &down, start, goal, 0);
                assert_eq!(step, RouteStep::Bridge(first));
                assert!(feet.x.abs() > 20.0, "{feet:?}");
                // Once it is up the walk lowers it afresh, and then goes over
                // it whatever little time a slow walker has.
                route.bridges_rising(vec![(first, 0.0), (second, 0.0)]);
                let (step, feet) = follow_to_door(&mut route, &up, feet, goal, 1000);
                assert_eq!(step, RouteStep::OpenDoor(first));
                // If only its near half came down with that, it waits again.
                route.bridges_rising(vec![(first, 45.0), (second, 0.0)]);
                let (step, feet) = follow_to_door(&mut route, &down, feet, goal, 1500);
                assert_eq!(step, RouteStep::Bridge(first));
                route.bridges_rising(vec![(first, 45.0), (second, 45.0)]);
                let (step, _) = follow_to_door(&mut route, &down, feet, goal, 2000);
                assert_eq!(step, RouteStep::Arrived);
            }
            // On the bridge it goes on, and never stops there to think.
            let mut route = route(vec![(first, 30.0), (second, 30.0)]);
            let on = start * (18.0 / 35.0);
            let (step, _) = follow_to_door(&mut route, &down, on, goal, 0);
            assert_eq!(step, RouteStep::Arrived);
        }
    }
}

#[test]
fn a_door_the_route_may_not_open_is_a_wall() {
    let (world, _) = doorway(false);
    for planner in planners(&world) {
        let (start, goal) = (Vec3::new(12.0, 0.0, -10.0), Vec3::new(12.0, 0.0, 10.0));
        let mut route = planner.route(start, goal, 1.0, 6.0);
        let (step, feet) = follow_to_door(&mut route, &world, start, goal, 0);
        assert_eq!(step, RouteStep::Arrived);
        assert!(route.partial());
        assert!(feet.z < 0.0, "{feet:?}");
    }
}

#[test]
fn a_door_that_does_not_open_turns_the_route_back_once() {
    let (world, _) = doorway(false);
    for planner in planners(&world) {
        let (start, goal) = (Vec3::new(12.0, 0.0, -10.0), Vec3::new(12.0, 0.0, 10.0));
        let mut route = planner.route(start, goal, 1.0, 6.0).with_doors(vec![7]);
        let (step, feet) = follow_to_door(&mut route, &world, start, goal, 0);
        assert_eq!(step, RouteStep::OpenDoor(7));
        route.refused(7, feet, goal);
        // Searched again without the door: no way is left, and it stays there.
        let (step, at) = follow_to_door(&mut route, &world, feet, goal, 1000);
        assert_eq!((step, at), (RouteStep::Unreachable, feet));
        assert!(route.met_shut_door());
        // Refused again, it was no wall after all, and the walk ends.
        route.refused(7, feet, goal);
        assert_eq!(
            route.next(&world, feet, goal, 256, Duration::from_mins(15)),
            RouteStep::Stalled
        );
    }
}

#[test]
fn a_door_that_did_not_open_stays_shut_once_it_is_too_far_away_to_be_loaded() {
    let (world, _) = doorway(true);
    let mut unloaded = world.clone();
    unloaded.set_door_obstacles(Vec::new());
    for planner in planners(&world) {
        let (start, goal) = (Vec3::new(10.5, 0.0, -10.0), Vec3::new(10.5, 0.0, 10.0));
        let mut route = planner.route(start, goal, 1.0, 6.0).with_doors(vec![7]);
        route.refused(7, start, goal);
        assert_eq!(
            route.next(&world, start, goal, 0, Duration::ZERO),
            RouteStep::Searching
        );
        // Searched afresh with the door gone from the world, the way still
        // goes round by the gap.
        route.replan(start, goal);
        let mut feet = start;
        let mut widest = f32::MIN;
        for tick in 1..500 {
            match route.next(&unloaded, feet, goal, 256, Duration::from_millis(tick * 50)) {
                RouteStep::Searching => (),
                RouteStep::Toward(next) => {
                    let to = (next - feet).with_y(0.0).clamp_length_max(1.0);
                    feet = unloaded.step(feet, to, 6.0);
                    widest = widest.max(feet.x);
                }
                end => {
                    assert_eq!(end, RouteStep::Arrived);
                    break;
                }
            }
        }
        assert!(feet.z > 8.0 && widest > 16.0, "{feet:?} {widest}");
    }
}

#[test]
fn a_short_way_round_beats_opening_a_door() {
    // Moved so the floor's low corner lies on the mesh's world grid: the
    // tiling this test was written on. Every other tiling is the next
    // test's.
    let by = Vec3::new(14.0, 0.0, 14.0);
    let (world, _) = doorway_moved(true, by);
    for planner in planners(&world) {
        let (start, goal) = (
            Vec3::new(12.0, 0.0, -10.0) + by,
            Vec3::new(12.0, 0.0, 10.0) + by,
        );
        let mut route = planner.route(start, goal, 1.0, 6.0).with_doors(vec![7]);
        let (step, feet) = follow_to_door(&mut route, &world, start, goal, 0);
        assert_eq!(step, RouteStep::Arrived);
        assert!(!route.partial());
        assert!(feet.z > 8.0 + by.z, "{feet:?}");
    }
}

/// How the floor is cut into tiles must not decide whether a door is
/// opened: over the 64 tilings of this room (steps of 2 on the 16-unit
/// grid) the mesh takes the short way round in every one. It opened the
/// door in 21 once, when the polygon search alone chose: its cost for a way
/// runs through the polygons' edges, so it follows the cut, and the way
/// round's came out longer than the door's toll in those.
#[test]
fn a_short_way_round_beats_opening_a_door_however_the_tiles_fall() {
    for by in (0..8_u8)
        .flat_map(|x| (0..8_u8).map(move |z| Vec3::new(f32::from(2 * x), 0.0, f32::from(2 * z))))
    {
        let (world, _) = doorway_moved(true, by);
        let [_, mesh] = planners(&world);
        let (start, goal) = (
            Vec3::new(12.0, 0.0, -10.0) + by,
            Vec3::new(12.0, 0.0, 10.0) + by,
        );
        let mut route = mesh.route(start, goal, 1.0, 6.0).with_doors(vec![7]);
        let (step, feet) = follow_to_door(&mut route, &world, start, goal, 0);
        assert_eq!(step, RouteStep::Arrived, "moved {by}");
        assert!(!route.partial(), "moved {by}");
        assert!(feet.z > 8.0 + by.z, "moved {by}: {feet:?}");
    }
}

#[test]
fn a_follower_reaches_the_goal_around_a_wall_or_stops_as_close_as_it_can() {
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
    let (start, goal) = (Vec3::new(0.0, 0.0, -10.0), Vec3::new(0.0, 0.0, 10.0));
    for planner in planners(&world) {
        let mut route = planner.route(start, goal, 3.0, 6.0);
        let end = follow(&mut route, &world, start, goal);
        assert!(
            Vec2::new(end.x - goal.x, end.z - goal.z).length() <= 3.0,
            "{planner:?}: {end:?}"
        );
        assert!(!route.partial());
    }

    // Closing the gap leaves only the nearest point on this side of the wall.
    triangles.extend(quad(
        [10.0, 0.0, 0.0],
        [30.0, 0.0, 0.0],
        [30.0, 10.0, 0.0],
        [10.0, 10.0, 0.0],
    ));
    let world = CollisionWorld::new(triangles).unwrap();
    for planner in planners(&world) {
        let mut route = planner.route(start, goal, 3.0, 6.0);
        let end = follow(&mut route, &world, start, goal);
        assert!(route.partial());
        // At the nearest point on the start's side of the wall.
        assert!(
            end.z < 0.0 && end.z > -2.0 - FINAL_REACH - 0.1,
            "{planner:?}: {end:?}"
        );
    }
}

/// A lower floor at y = 0 for z < 0 and a raised floor at y = 4 for z > 0,
/// split by a ledge too tall to step up, with an optional ramp between them
/// for x > 20.
fn ledge(ramp: bool) -> CollisionWorld {
    let mut triangles = quad(
        [-30.0, 0.0, -30.0],
        [-30.0, 0.0, -10.0],
        [30.0, 0.0, -10.0],
        [30.0, 0.0, -30.0],
    )
    .to_vec();
    triangles.extend(quad(
        [-30.0, 0.0, -10.0],
        [-30.0, 0.0, 0.0],
        [20.0, 0.0, 0.0],
        [20.0, 0.0, -10.0],
    ));
    triangles.extend(quad(
        [-30.0, 4.0, 0.0],
        [-30.0, 4.0, 30.0],
        [30.0, 4.0, 30.0],
        [30.0, 4.0, 0.0],
    ));
    triangles.extend(quad(
        [-30.0, 0.0, 0.0],
        [20.0, 0.0, 0.0],
        [20.0, 4.0, 0.0],
        [-30.0, 4.0, 0.0],
    ));
    if ramp {
        // Rises 4 over 10, well within a walkable slope.
        triangles.extend(quad(
            [20.0, 0.0, -10.0],
            [20.0, 4.0, 0.0],
            [30.0, 4.0, 0.0],
            [30.0, 0.0, -10.0],
        ));
        // The ramp's side above the lower floor.
        triangles.push([[20.0, 0.0, -10.0], [20.0, 0.0, 0.0], [20.0, 4.0, 0.0]]);
    } else {
        triangles.extend(quad(
            [20.0, 0.0, -10.0],
            [20.0, 0.0, 0.0],
            [30.0, 0.0, 0.0],
            [30.0, 0.0, -10.0],
        ));
        triangles.extend(quad(
            [20.0, 0.0, 0.0],
            [30.0, 0.0, 0.0],
            [30.0, 4.0, 0.0],
            [20.0, 4.0, 0.0],
        ));
    }
    CollisionWorld::new(triangles).unwrap()
}

#[test]
fn a_follower_climbs_to_a_raised_floor_by_its_ramp_or_stops_at_the_ledge() {
    let (start, goal) = (Vec3::new(0.0, 0.0, -20.0), Vec3::new(0.0, 4.0, 15.0));
    let world = ledge(true);
    for planner in planners(&world) {
        let mut route = planner.route(start, goal, 3.0, 6.0);
        let end = follow(&mut route, &world, start, goal);
        assert!(!route.partial());
        assert!(
            Vec2::new(end.x - goal.x, end.z - goal.z).length() <= 3.0 && end.y > 3.9,
            "{planner:?}: {end:?}"
        );
    }

    // Without the ramp the ledge is too tall to step up, so the route ends
    // as close as it can get on the lower floor.
    let world = ledge(false);
    for planner in planners(&world) {
        let mut route = planner.route(start, goal, 3.0, 6.0);
        let end = follow(&mut route, &world, start, goal);
        assert!(route.partial());
        assert!(
            end.y.abs() < 0.01 && end.z < 0.0 && end.z > -2.0 - FINAL_REACH - 0.1,
            "{planner:?}: {end:?}"
        );
    }
}

#[test]
fn a_walker_can_shun_the_landing_passed_while_still_above_it() {
    let world = falling_ledge();
    let feet = Vec3::new(0.0, 0.0, -0.5);
    let landing = Vec3::new(0.0, -5.0, 1.5);
    let goal = Vec3::new(0.0, -5.0, 20.0);
    for falling in [false, true] {
        let mut route = Route::new(feet, goal, 3.0, 6.0).with_ledges(Ledges::off(22.0));
        route.waypoints = [landing, goal].into();
        route.crossings = [None, None].into();
        // In the air, horizontal reach alone advances past the landing.
        route.advance_waypoints(&world, feet, falling);
        assert_eq!(route.waypoints.len(), if falling { 1 } else { 2 });
        assert!(route.shun_ledge());
        assert!((route.ledges.down - (5.0 - MAX_GROUNDED_STEP)).abs() < f32::EPSILON);
    }
}

#[test]
fn a_walker_below_the_brink_passes_it_only_with_a_way_to_its_foot() {
    let world = falling_ledge();
    let feet = Vec3::new(0.0, -5.0, 5.0);
    let brink = Vec3::new(0.0, 0.0, -0.5);
    // Heading along the lower floor works. A point across the gap beyond
    // the other end of that floor must not let the walker skip the brink.
    for (distance, passes) in [(20.0, true), (40.0, false)] {
        let foot = Vec3::new(0.0, -5.0, distance);
        let mut route = Route::new(feet, foot, 3.0, 6.0);
        route.waypoints = [brink, foot].into();
        route.crossings = [None, None].into();
        route.advance_waypoints(&world, feet, false);
        assert_eq!(
            route.waypoints.front(),
            Some(if passes { &foot } else { &brink })
        );
    }
}

#[test]
fn a_ledge_is_shunned_only_where_another_search_would_leave_it_out() {
    let world = ledge(false);
    let (feet, goal) = (Vec3::new(0.0, 0.0, -20.0), Vec3::new(10.0, 0.0, -20.0));
    // The way off a brink 1 on, as its distance and depth from here: a ledge
    // the map holds, and walls that lean, which the grid goes down in several
    // steps, each of a depth it may go, however deep the wall is.
    for (way, shuns) in [
        (&[(1.0, 0.0), (3.0, 20.0), (30.0, 20.0)][..], true),
        (&[(1.0, 0.0), (3.0, 10.0), (5.0, 20.0), (30.0, 20.0)], true),
        (&[(1.0, 0.0), (3.0, 10.0), (5.0, 20.0), (7.0, 27.0)], false),
        (&[(1.0, 0.0), (30.0, 5.0)], false),
        (&[(1.0, 0.0), (20.0, 0.0), (22.0, 10.0)], false),
    ] {
        let mut route = Route::new(feet, goal, 3.0, 6.0).with_ledges(Ledges::off(22.0));
        while route.next(&world, feet, goal, 256, Duration::ZERO) == RouteStep::Searching {}
        route.waypoints = way
            .iter()
            .map(|&(away, deep)| feet + Vec3::new(away, -deep, 0.0))
            .collect();
        assert_eq!(route.shun_ledge(), shuns, "{way:?}");
    }
}

#[test]
fn a_start_with_no_way_out_is_unreachable() {
    // A floor too small for any step, with nothing below to drop onto.
    let world = CollisionWorld::new(quad(
        [-1.0, 0.0, -1.0],
        [-1.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 0.0, -1.0],
    ))
    .unwrap();
    for planner in planners(&world) {
        let mut route = planner.route(Vec3::ZERO, Vec3::new(20.0, 0.0, 0.0), 2.0, 6.0);
        let step = loop {
            match route.next(
                &world,
                Vec3::ZERO,
                Vec3::new(20.0, 0.0, 0.0),
                64,
                Duration::ZERO,
            ) {
                RouteStep::Searching => (),
                done => break done,
            }
        };
        assert_eq!(step, RouteStep::Unreachable);
    }
}

fn open_field() -> CollisionWorld {
    CollisionWorld::new(quad(
        [-30.0, 0.0, -30.0],
        [-30.0, 0.0, 30.0],
        [30.0, 0.0, 30.0],
        [30.0, 0.0, -30.0],
    ))
    .unwrap()
}

/// Ticks every 100 ms with feet placed by `feet_at`, returning each step.
fn ticks(
    route: &mut Route,
    world: &CollisionWorld,
    goal: Vec3,
    count: u16,
    feet_at: impl Fn(u16) -> Vec3,
) -> Vec<RouteStep> {
    (0..count)
        .map(|tick| {
            let now = Duration::from_millis(u64::from(tick) * 100);
            route.next(world, feet_at(tick), goal, 4096, now)
        })
        .collect()
}

#[test]
fn a_goal_on_another_floor_is_not_reached_from_below_it() {
    let world = open_field();
    for planner in planners(&world) {
        let goal = Vec3::Y * 20.0;
        let mut route = planner.route(Vec3::X, goal, 2.0, 6.0);
        let step = route.next(&world, Vec3::X, goal, 4096, Duration::ZERO);
        assert!(step != RouteStep::Arrived || route.partial());
    }
}

#[test]
fn a_follower_that_stops_moving_searches_again_once_then_stalls() {
    let world = open_field();
    for planner in planners(&world) {
        let goal = Vec3::new(20.0, 0.0, 0.0);
        let mut route = planner.route(Vec3::ZERO, goal, 2.0, 6.0);
        // Something keeps the feet where they are while the route says to go.
        let steps = ticks(&mut route, &world, goal, 100, |_| Vec3::ZERO);
        let stalled = steps.iter().position(|step| *step == RouteStep::Stalled);
        // Three seconds, a fresh search, three more seconds.
        assert!(
            stalled.is_some_and(|tick| (60..=64).contains(&tick)),
            "{stalled:?}"
        );
        let searches = steps[1..stalled.unwrap()]
            .iter()
            .filter(|step| **step == RouteStep::Searching)
            .count();
        assert_eq!(searches, 1);
    }
}

#[test]
fn a_long_way_has_a_fresh_search_for_a_trouble_farther_on() {
    let world = open_field();
    let goal = Vec3::X * 28.0;
    // Held up for four seconds at one place, and then at another.
    for (on, ends) in [(52.0, false), (20.0, true)] {
        let mut route = Route::new(-goal, goal, 2.0, 6.0);
        let steps = ticks(&mut route, &world, goal, 80, |tick| {
            Vec3::X * if tick < 40 { -28.0 } else { on - 28.0 }
        });
        assert_eq!(steps.contains(&RouteStep::Stalled), ends, "{on}");
    }
}

/// The grid, which notes for what body each search is.
struct Noted(Arc<std::sync::Mutex<Vec<Option<crate::movement::BodySphere>>>>);

impl Navigator for Noted {
    fn search(&self, request: SearchRequest) -> Box<dyn RouteSearch> {
        self.0.lock().unwrap().push(request.body);
        GridNavigator.search(request)
    }
}

#[test]
fn who_stood_still_on_a_way_gets_the_next_one_for_their_own_body() {
    let world = open_field();
    let goal = Vec3::X * 20.0;
    let own = crate::movement::BodySphere::new(2.0, 3.0, 2.0);
    let asked = Arc::default();
    let mut route =
        Route::new(Vec3::ZERO, goal, 2.0, 6.0).with_navigator(Box::new(Noted(Arc::clone(&asked))));
    route.walks_as(own, Vec::new());
    let steps = ticks(&mut route, &world, goal, 100, |_| Vec3::ZERO);
    assert!(steps.contains(&RouteStep::Stalled));
    let asked = asked.lock().unwrap();
    assert!(own.is_some() && asked.ends_with(&[None, own]), "{asked:?}");
}

#[test]
fn a_follower_reports_where_it_heads_and_how_far_is_left() {
    let world = open_field();
    for planner in planners(&world) {
        let goal = Vec3::new(20.0, 0.0, 0.0);
        let mut route = planner.route(Vec3::ZERO, goal, 2.0, 6.0);
        let steps = ticks(&mut route, &world, goal, 2, |_| Vec3::ZERO);
        assert!(
            matches!(steps.last(), Some(RouteStep::Toward(_))),
            "{steps:?}"
        );
        assert_eq!(route.waypoints_reached(), 0);
        assert!((route.distance_left(Vec3::ZERO, goal) - 20.0).abs() < 0.01);
        let halfway = Vec3::new(10.0, 0.0, 0.0);
        assert!((route.distance_left(halfway, goal) - 10.0).abs() < 0.01);
    }
}

#[test]
fn sliding_back_and_forth_is_not_progress_but_slow_steady_walking_is() {
    let world = open_field();
    for planner in planners(&world) {
        let goal = Vec3::new(25.0, 0.0, 0.0);
        // Across the route and back, without getting any closer.
        let mut route = planner.route(Vec3::ZERO, goal, 2.0, 6.0);
        let sliding = ticks(&mut route, &world, goal, 100, |tick| {
            Vec3::new(0.0, 0.0, if tick % 20 < 10 { 1.5 } else { -1.5 })
        });
        assert!(sliding.contains(&RouteStep::Stalled));
        // Half a unit per second: a whole unit every two seconds.
        let mut route = planner.route(Vec3::ZERO, goal, 2.0, 6.0);
        let walking = ticks(&mut route, &world, goal, 150, |tick| {
            Vec3::new(f32::from(tick) * 0.05, 0.0, 0.0)
        });
        assert!(
            walking[1..]
                .iter()
                .all(|step| matches!(step, RouteStep::Toward(_))),
            "{walking:?}"
        );
    }
}

#[test]
fn a_ladder_gives_a_climber_longer_than_a_floor_gives_a_walker() {
    let world = open_field();
    let top = Vec3::new(1.0, 30.0, 0.0);
    let ways = [(Vec3::X * 9.0, None), (top, Some(Passage::Ladder))];
    // Someone who gets nowhere is told so by a fresh search.
    let waits = |way: (Vec3, Option<Passage>)| {
        let mut route = planned(way.0, &[way]);
        (0..20_u64)
            .find(|half| {
                let now = Duration::from_millis(250 * half);
                (0..2)
                    .any(|_| route.next(&world, Vec3::ZERO, way.0, 1, now) == RouteStep::Searching)
            })
            .is_some()
    };
    assert!(waits(ways[0]));
    assert!(!waits(ways[1]));
}

#[test]
fn a_walk_keeps_a_corner_when_turning_early_would_clip_a_post() {
    let mut ground = quad(
        [-100.0, 0.0, -100.0],
        [-100.0, 0.0, 100.0],
        [100.0, 0.0, 100.0],
        [100.0, 0.0, -100.0],
    )
    .to_vec();
    let (centre_x, centre_z, radius) = (0.4, 0.5, 0.3);
    let sides = [
        (centre_x - radius, centre_z - radius),
        (centre_x - radius, centre_z + radius),
        (centre_x + radius, centre_z + radius),
        (centre_x + radius, centre_z - radius),
        (centre_x - radius, centre_z - radius),
    ];
    for pair in sides.windows(2) {
        let ((a, b), (c, d)) = (pair[0], pair[1]);
        ground.extend(quad([a, 0.0, b], [a, 10.0, b], [c, 10.0, d], [c, 0.0, d]));
    }
    let world = CollisionWorld::new(ground).unwrap();
    let body = crate::movement::BodySphere::new(1.8, 3.0, 1.9).unwrap();
    let measured = world.clone().with_body_sphere(Some(body));
    let walk = |from: Vec3, to: Vec3| {
        measured
            .body_segment(from, (to - from).with_y(0.0), 6.0)
            .unwrap()
    };
    // Two ordinary legs from the grid search. Both have room for the walker.
    let prev = Vec3::X * -2.0;
    let corner = Vec3::Z * -2.0;
    let next = corner + Vec3::X * 6.0;
    let goal = Vec3::X * 12.0;
    for short in [0.6, 1.4] {
        let mut route = planned(goal, &[(corner, None), (next, None), (goal, None)]);
        route.walks_as(Some(body), Vec::new());
        let step = |route: &mut Route, at: Vec3, ms| {
            route.next(&world, at, goal, 100, Duration::from_millis(ms))
        };
        assert_eq!(step(&mut route, prev, 100), RouteStep::Toward(corner));
        let feet = walk(prev, corner + (prev - corner).normalize() * short);
        assert!(flat(feet - corner) < FINAL_REACH, "{short} {feet} {corner}");
        // The path fits the body via the corner, even when a direct turn does not.
        let turn = walk(feet, corner);
        assert!(flat(turn - corner) < 0.01);
        assert!(flat(walk(turn, next) - next) < 0.01);
        if short < 1.0 {
            assert!(flat(walk(feet, next) - next) < 0.01);
            assert_eq!(step(&mut route, feet, 200), RouteStep::Toward(next));
        } else {
            assert!(flat(walk(feet, next) - next) > 1.0);
            assert_eq!(step(&mut route, feet, 200), RouteStep::Toward(corner));
            assert_eq!(route.stride_end(&world, feet, corner, None), Some(corner));
            assert_eq!(
                route.stride_end(&world, feet, corner, Some(4.0)),
                Some(corner)
            );
            assert_eq!(step(&mut route, turn, 300), RouteStep::Toward(next));
        }
    }
}

#[test]
fn a_walker_leaves_a_ladder_s_side_before_the_way_turns_past_it() {
    // The ladder stands to the east, and the way goes on to the south-east.
    let mut ground = solid([-30.0, -1.0, -30.0], [30.0, 0.0, 30.0]);
    ground.extend(solid([1.0, 0.0, 0.5], [4.0, 9.0, 6.0]));
    let world = CollisionWorld::new(ground).unwrap();
    let (off, goal) = (Vec3::new(0.0, 0.0, -2.0), Vec3::new(9.0, 0.0, -3.0));
    let heads = |feet: Vec3| {
        let mut route = planned(goal, &[(off, Some(Passage::Ladder)), (goal, None)]);
        route.walks_as(crate::movement::BodySphere::new(1.8, 3.0, 1.9), Vec::new());
        route.next(&world, feet, goal, 100, Duration::ZERO)
    };
    assert_eq!(heads(Vec3::new(-0.6, 0.0, -0.6)), RouteStep::Toward(off));
    assert_eq!(heads(Vec3::new(0.0, 0.0, -1.9)), RouteStep::Toward(goal));
}

#[test]
fn time_between_calls_is_not_steering_time() {
    let world = open_field();
    for planner in planners(&world) {
        let goal = Vec3::new(20.0, 0.0, 0.0);
        let mut route = planner.route(Vec3::ZERO, goal, 2.0, 6.0);
        // Paused for a minute between calls, as when the window loses focus.
        for minute in 0..5_u64 {
            let step = loop {
                let now = Duration::from_secs(minute * 60);
                match route.next(&world, Vec3::ZERO, goal, 4096, now) {
                    RouteStep::Searching => (),
                    step => break step,
                }
            };
            assert!(matches!(step, RouteStep::Toward(_)), "{step:?}");
        }
    }
}

/// A box from `low` to `high`, closed on every side.
fn solid(low: [f32; 3], high: [f32; 3]) -> Vec<[[f32; 3]; 3]> {
    let [x0, y0, z0] = low;
    let [x1, y1, z1] = high;
    [
        quad([x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]),
        quad([x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]),
        quad([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]),
        quad([x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]),
        quad([x1, y0, z0], [x1, y0, z1], [x1, y1, z1], [x1, y1, z0]),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// A finished route over these waypoints, each reached by its passage.
fn planned(goal: Vec3, waypoints: &[(Vec3, Option<Passage>)]) -> Route {
    let mut route = Route::new(Vec3::ZERO, goal, 1.0, 6.0);
    route.search = None;
    route.waypoints = waypoints.iter().map(|&(at, _)| at).collect();
    route.crossings = waypoints.iter().map(|&(_, passage)| passage).collect();
    route
}

#[test]
fn a_stride_ends_at_the_corner_a_walker_turns_at() {
    let world = open_field();
    let (corner, goal) = (Vec3::X * 3.0, Vec3::new(3.0, 0.0, 20.0));
    let end = |crossings: [Option<Passage>; 2]| {
        planned(goal, &[(corner, crossings[0]), (goal, crossings[1])]).stride_end(
            &world,
            Vec3::ZERO,
            corner,
            None,
        )
    };
    assert_eq!(end([None, None]), Some(corner));
    for passage in [Passage::Door(7), Passage::Ladder] {
        assert_eq!(end([None, Some(passage)]), Some(corner), "{passage:?}");
    }
    // Off a ladder too, but not up it.
    assert_eq!(end([Some(Passage::Ladder), None]), Some(corner));
    assert_eq!(end([Some(Passage::Ladder); 2]), None);
    // These ways are taken by rules of their own.
    for passage in [Passage::Pad, Passage::Climb] {
        assert_eq!(end([None, Some(passage)]), None, "{passage:?}");
    }
    for passage in [Passage::Pad, Passage::Swim, Passage::Climb] {
        assert_eq!(end([Some(passage), None]), None, "{passage:?}");
    }
    // The goal ends the last stride, but not one that leads on past it.
    let mut last = planned(goal, &[(goal, None)]);
    let end = |route: &Route| route.stride_end(&world, Vec3::ZERO, goal, None);
    assert_eq!(end(&last), Some(goal));
    last.done_within = None;
    assert_eq!(end(&last), None);
    // A way that only comes near the goal ends where it ends.
    last.partial = true;
    assert_eq!(end(&last), Some(goal));
    // Under a corner that is still the route's, a stride goes on.
    let above = planned(goal, &[(Vec3::Y * 9.0, None), (goal, None)]);
    assert_eq!(
        above.stride_end(&world, Vec3::ZERO, Vec3::Y * 9.0, None),
        None
    );
}

/// `Route::next` looks a stride ahead for a drawbridge about to rise, toward
/// the corner. A stride goes nowhere it didn't look.
#[test]
fn no_stride_ends_on_a_drawbridge_about_to_rise_that_was_not_looked_for() {
    let world = drawbridge(&[21, 22]);
    let goal = Vec3::new(-10.0, 0.0, 1.0);
    let end = |feet, corner, rising| {
        let mut route = planned(goal, &[(corner, None), (goal, None)]);
        route.bridges_rising(rising);
        assert_eq!(route.bridge_rising(&world, feet, corner), None);
        route.stride_end(&world, feet, corner, Some(5.0)).unwrap()
    };
    let soon = || vec![(21, 5.0), (22, 5.0)];
    let late = || vec![(21, 500.0), (22, 500.0)];
    // Round a bend onto it.
    let (feet, corner) = (Vec3::new(-23.0, 0.0, -4.0), Vec3::new(-22.0, 0.0, -2.2));
    for stays in [Vec::new(), late()] {
        let end = end(feet, corner, stays);
        assert!(end.x > -20.0, "{end}");
    }
    assert_eq!(end(feet, corner, soon()), corner);
    // Straight on to a corner on it, further off than the look.
    let (feet, corner) = (Vec3::new(-25.0, 0.0, 0.0), Vec3::new(-19.0, 0.0, 0.0));
    assert_eq!(end(feet, corner, Vec::new()), corner);
    assert_eq!(end(feet, corner, soon()), Vec3::new(-21.0, 0.0, 0.0));
}

#[test]
fn a_stride_that_faces_any_way_at_once_goes_on_past_a_corner_it_stays_by() {
    let world = open_field();
    let end = |world: &CollisionWorld, waypoints: &[Vec3], reach| {
        let plain: Vec<_> = waypoints.iter().map(|&at| (at, None)).collect();
        planned(*waypoints.last().unwrap(), &plain)
            .stride_end(world, Vec3::ZERO, waypoints[0], Some(reach))
            .unwrap()
    };
    // A slight bend: on along the next way for what is left of the stride.
    let bend = [Vec3::X * 2.0, Vec3::new(8.0, 0.0, 1.0)];
    let past = end(&world, &bend, 4.0);
    assert!((flat(past - bend[0]) - 2.0).abs() < 0.001, "{past}");
    assert!(flat_to_segment(past, bend[0], bend[1]) < 0.001, "{past}");
    // Out of reach, or round a sharp one, the corner ends it.
    assert_eq!(end(&world, &bend, 1.5), bend[0]);
    let sharp = [Vec3::X * 3.0, Vec3::new(0.5, 0.0, 4.0)];
    assert_eq!(end(&world, &sharp, 6.0), sharp[0]);
    // So does a wall across the straight line there.
    let wall = solid([2.0, 0.0, 0.05], [3.5, 9.0, 0.3]);
    let mut ground = quad(
        [-20.0, 0.0, -20.0],
        [-20.0, 0.0, 20.0],
        [20.0, 0.0, 20.0],
        [20.0, 0.0, -20.0],
    )
    .to_vec();
    ground.extend(wall);
    let walled = CollisionWorld::new(ground).unwrap();
    assert_eq!(end(&walled, &bend, 4.0), bend[0]);
}

#[test]
fn a_follower_climbs_the_stairs_the_route_takes_instead_of_walking_beside_them() {
    let mut triangles = quad(
        [-30.0, 0.0, -30.0],
        [-30.0, 0.0, 30.0],
        [30.0, 0.0, 30.0],
        [30.0, 0.0, -30.0],
    )
    .to_vec();
    // Stairs rising 1.5 per unit along +x to a platform 6 high.
    for step in 0..4_u8 {
        let x = f32::from(step);
        triangles.extend(solid([x, 0.0, 0.0], [x + 1.0, 1.5 * (x + 1.0), 3.0]));
    }
    triangles.extend(solid([4.0, 0.0, 0.0], [14.0, 6.0, 3.0]));
    // A side wall: the stairs can only be climbed from their foot.
    triangles.extend(solid([0.0, 0.0, -0.2], [14.0, 8.0, 0.0]));
    let world = CollisionWorld::new(triangles).unwrap();
    for planner in planners(&world) {
        // Approaching from beside the stairs, where the first step's waypoint is
        // within flat reach long before the feet are on it.
        let (start, goal) = (Vec3::new(-1.0, 0.0, -12.0), Vec3::new(12.0, 6.0, 1.5));
        let mut route = planner.route(start, goal, 2.0, 6.0);
        let end = follow(&mut route, &world, start, goal);
        assert!((end.y - 6.0).abs() < 0.01, "{end:?}");
        assert!(
            Vec2::new(end.x - goal.x, end.z - goal.z).length() <= 2.0,
            "{end:?}"
        );
    }
}

#[test]
fn a_shut_leaf_is_opened_where_the_gap_beside_the_open_one_is_too_narrow() {
    let ground = |half: f32| {
        quad(
            [-half, 0., -half],
            [-half, 0., half],
            [half, 0., half],
            [half, 0., -half],
        )
    };
    let leaf = |from: [f32; 2], to: [f32; 2]| {
        let [(x, z), (to_x, to_z)] = [from, to].map(|[x, z]| (x, z));
        let mesh = quad([x, 0., z], [to_x, 0., to_z], [to_x, 10., to_z], [x, 10., z]);
        let back = mesh.iter().map(|[a, b, c]| [*c, *b, *a]);
        let both: Vec<_> = mesh.iter().copied().chain(back).collect();
        Arc::new(crate::movement::CollisionMesh::new(both).unwrap())
    };
    // Leaf 1 stands open, back along the way; leaf 2 is shut across half of it.
    let mut world = CollisionWorld::new(ground(20.)).unwrap();
    let open = leaf([-2., 0.], [-2., -5.]);
    world.set_door_obstacles(vec![(1, Arc::clone(&open)), (2, leaf([2., 0.], [6., 0.]))]);
    let mut opened = CollisionWorld::new(ground(20.)).unwrap();
    opened.set_door_obstacles(vec![(1, open)]);
    let (feet, goal) = (Vec3::new(0., 0., -3.), Vec3::Z * 12.);
    let asks = |world: &CollisionWorld, radius: f32, shut: Vec<u8>, usable: Vec<u8>| {
        let mut route = Route::new(feet, goal, 1., 6.).with_doors(usable);
        route.waypoints.push_back(goal);
        route.crossings.push_back(None);
        route.search = None;
        route.walks_as(crate::movement::BodySphere::new(radius, 4.4, 1.9), shut);
        route.next(world, feet, goal, 100, Duration::ZERO)
    };
    let on = RouteStep::Toward(goal);
    // The gap is 4 wide.
    assert_eq!(
        asks(&world, 2.1, vec![2], vec![1, 2]),
        RouteStep::OpenDoor(2)
    );
    assert_eq!(asks(&world, 1.8, vec![2], vec![1, 2]), on);
    assert_eq!(asks(&opened, 2.1, Vec::new(), vec![1, 2]), on);
    // One that was refused is not asked for again.
    assert_eq!(asks(&world, 2.1, vec![2], vec![1]), on);
}

#[test]
fn a_short_approach_waypoint_does_not_hide_the_door_on_the_next_stride() {
    let mut world = CollisionWorld::new(quad(
        [-20., 0., -20.],
        [-20., 0., 20.],
        [20., 0., 20.],
        [20., 0., -20.],
    ))
    .unwrap();
    let panel = crate::movement::CollisionMesh::new(quad(
        [-5., 0., 3.75],
        [5., 0., 3.75],
        [5., 10., 3.75],
        [-5., 10., 3.75],
    ))
    .unwrap();
    let panel = Arc::new(panel);
    world.set_door_obstacles(vec![(26, Arc::clone(&panel))]);
    let feet = Vec3::ZERO;
    let corner = Vec3::Z * 1.75;
    let beyond = Vec3::Z * 12.;
    let mut route = Route::new(feet, beyond, 1., 6.).with_doors(vec![26]);
    route.waypoints.extend([corner, beyond]);
    // A walker facing the short corner holds for the panel in its four-unit
    // forward stride. The remaining part of the planned stride meets door 26.
    assert!(!route.can_advance_facing(&world, feet, corner, 0.));
    route.search = None;
    route.crossings.extend([None, None]);
    // It is asked for at once, for as long as it stands shut, and none of
    // that wait counts as a stall.
    for second in 0..12 {
        assert_eq!(
            route.next(&world, feet, beyond, 100, Duration::from_secs(second)),
            RouteStep::OpenDoor(26)
        );
    }
    let open = CollisionWorld::new(quad(
        [-20., 0., -20.],
        [-20., 0., 20.],
        [20., 0., 20.],
        [20., 0., -20.],
    ))
    .unwrap();
    assert_eq!(
        route.next(&open, feet, beyond, 100, Duration::from_secs(12)),
        RouteStep::Toward(corner)
    );
    // Do not reach sideways for a door when the next leg turns away.
    route.waypoints[1] = corner + Vec3::X * 8.;
    assert_eq!(route.door_beyond(&world, feet, corner), None);
    // A walk ending at the corner asks for no door behind its goal.
    route.waypoints.pop_back();
    assert_eq!(route.door_beyond(&world, feet, corner), None);
    // An ineligible or already clear passage requires no opening.
    route.waypoints.push_back(beyond);
    route.doors.clear();
    assert_eq!(route.door_beyond(&world, feet, corner), None);
    route.doors.push(26);
    // A coincident solid from a different object still blocks the leg.
    world.set_door_obstacles(vec![(26, Arc::clone(&panel)), (91, panel)]);
    assert_eq!(route.door_beyond(&world, feet, corner), None);
    world.set_door_obstacles(Vec::new());
    assert_eq!(route.door_beyond(&world, feet, corner), None);
}

#[test]
fn a_walker_inside_the_leaf_it_opened_can_leave_and_finish_the_detour() {
    let (mut world, _) = wide_doorway((10., 14.));
    let start = Vec3::new(12., 0., -2.);
    let goal = Vec3::new(12., 0., 10.);
    // A hinge has turned the face through the standing capsule.
    let open = crate::movement::CollisionMesh::new(quad(
        [9., 0., -5.],
        [15., 0., 1.],
        [15., 9., 1.],
        [9., 9., -5.],
    ))
    .unwrap();
    world.set_door_obstacles(vec![(7, Arc::new(open))]);
    for planner in planners(&world) {
        for has_waypoint in [true, false] {
            let mut route = planner.route(start, goal, 1., 6.).with_doors(vec![7]);
            if has_waypoint {
                route.waypoints.push_back(goal);
                route.crossings.push_back(Some(Passage::Door(7)));
            }
            route.reroute(&world, start, goal, 7);
            let mut feet = start;
            let mut left = false;
            let mut arrived = false;
            for tick in 0..500 {
                match route.next(&world, feet, goal, 256, Duration::from_millis(tick * 50)) {
                    RouteStep::Searching => (),
                    RouteStep::Toward(next) => {
                        let view = world.releasing_overlapped_doors(feet, 6.);
                        if view.is_none() {
                            left = true;
                        }
                        assert!(!(left && view.is_some()), "reentered the leaf at {feet:?}");
                        feet = view.as_ref().unwrap_or(&world).step(
                            feet,
                            (next - feet).with_y(0.).clamp_length_max(0.3),
                            6.,
                        );
                    }
                    RouteStep::Arrived => {
                        arrived = true;
                        break;
                    }
                    other => panic!("unexpected {other:?} at {feet:?}"),
                }
            }
            assert!(
                left && arrived,
                "{planner:?} prior waypoint={has_waypoint} feet={feet:?}"
            );
        }
    }
}

#[test]
fn an_overlap_exit_cannot_follow_the_leaf_or_release_a_second_door() {
    let (mut world, _) = wide_doorway((10., 14.));
    let start = Vec3::new(12., 0., -2.);
    let goal = Vec3::new(12., 0., 10.);
    let leaf = Arc::new(
        crate::movement::CollisionMesh::new(quad(
            [2., 0., -2.],
            [22., 0., -2.],
            [22., 9., -2.],
            [2., 9., -2.],
        ))
        .unwrap(),
    );
    world.set_door_obstacles(vec![(7, Arc::clone(&leaf))]);
    let mut route = Route::new(start, goal, 1., 6.).with_doors(vec![7]);
    route.waypoints.push_back(goal);
    route.reroute(&world, start, goal, 7);
    world.route_exit.clone_from(&route.leaf_exit);
    assert!(path::walk(&world, start, Vec2::new(12., 0.), 6.).is_some());
    assert!(path::walk(&world, start, Vec2::new(14., -2.), 6.).is_none());
    assert!(path::walk(&world, Vec3::new(12., 0., -3.), Vec2::new(12., 0.), 6.).is_none());
    // Even a coincident closed leaf with shared geometry remains solid.
    world.set_door_obstacles(vec![(7, Arc::clone(&leaf)), (8, leaf)]);
    assert!(path::walk(&world, start, Vec2::new(12., 0.), 6.).is_none());
}

#[test]
fn leaving_one_face_cannot_cross_a_second_face_of_the_same_open_leaf() {
    let (mut world, _) = wide_doorway((10., 14.));
    let face = |z| quad([6., 0., z], [18., 0., z], [18., 9., z], [6., 9., z]);
    let leaf = Arc::new(
        crate::movement::CollisionMesh::new(face(-2.).into_iter().chain(face(-1.05))).unwrap(),
    );
    world.set_door_obstacles(vec![(7, leaf)]);
    let start = Vec3::new(12., 0., -1.64);
    let blocked = Vec3::new(12., 0., 0.);
    let mut route = Route::new(start, blocked, 0.8, 6.);
    route.reroute(&world, start, blocked, 7);
    assert!(route.leaf_exit.is_some());
    world.route_exit = route.leaf_exit;
    assert!(path::walk(&world, start, Vec2::new(blocked.x, blocked.z), 6.).is_none());
    assert!(path::walk(&world, start, Vec2::new(12., -4.), 6.).is_some());
}

#[test]
fn a_search_published_just_after_an_empty_read_is_collected_next_poll() {
    let world = open_field();
    let (start, goal) = (Vec3::ZERO, Vec3::X * 20.0);
    let held = Arc::new(Held::default());
    let mut route = Route::new(start, goal, 2.0, 6.0).with_background(held.clone());
    assert_eq!(
        route.next(&world, start, goal, 0, Duration::ZERO),
        RouteStep::Searching
    );
    let Some(Search {
        job: Job::Running(job),
        ..
    }) = &route.search
    else {
        panic!("expected a background route search");
    };
    let polled = job.poll_with(|| {
        let read = crate::locks::lock(&job.result).take();
        assert!(read.is_none());
        // Finish the real grid search after the empty read has released the
        // mutex, before the caller decides what that empty read means.
        assert_eq!(held.run(), 1);
        assert_eq!(Arc::strong_count(&job.result), 1);
        assert!(
            crate::locks::lock(&job.result)
                .as_ref()
                .is_some_and(|result| result.found)
        );
        read
    });
    assert!(
        polled.is_none(),
        "an empty poll discarded a published route"
    );
    assert!(matches!(
        route.next(&world, start, goal, 0, Duration::from_millis(16)),
        RouteStep::Toward(_)
    ));
    assert!(!route.is_searching());
    assert!(!route.partial());
    assert!(route.search_timing().is_some());
}

#[test]
fn a_search_abandoned_without_a_result_still_reports_unreachable() {
    let world = open_field();
    let (start, goal) = (Vec3::ZERO, Vec3::X * 20.0);
    let held = Arc::new(Held::default());
    let mut route = Route::new(start, goal, 2.0, 6.0).with_background(held.clone());
    assert_eq!(
        route.next(&world, start, goal, 0, Duration::ZERO),
        RouteStep::Searching
    );
    // Drop the actual queued closure without publishing anything.
    drop(held.0.lock().unwrap().pop().unwrap());
    assert_eq!(
        route.next(&world, start, goal, 0, Duration::from_millis(16)),
        RouteStep::Unreachable
    );
    assert!(!route.is_searching());
    assert_eq!(route.search_timing(), None);
}

#[test]
fn a_way_down_beside_a_lift_waits_for_the_lift_to_leave_rather_than_go_on_it() {
    const LIFT: u8 = 80;
    let level = |y: f32, x: [f32; 2]| {
        quad(
            [x[0], y, -15.0],
            [x[0], y, 15.0],
            [x[1], y, 15.0],
            [x[1], y, -15.0],
        )
    };
    // A landing over the ground, and a lift's floor level with it where the
    // way goes down.
    let ground = [level(0.0, [-30.0, 60.0]), level(9.0, [-30.0, 0.0])].concat();
    let mut world = CollisionWorld::new(ground).unwrap();
    let floor = crate::movement::CollisionMesh::new(level(9.0, [0.5, 25.0])).unwrap();
    world.set_door_obstacles(vec![(LIFT, Arc::new(floor))]);
    let (feet, goal) = (Vec3::new(-20.0, 9.0, 0.0), Vec3::new(45.0, 0.0, 0.0));
    let end = LiftEnd {
        id: LIFT,
        open: false,
    };
    let mut route =
        Route::new(feet, goal, 1.0, 6.0).with_ledges(Ledges::off(crate::movement::HARMLESS_DROP));
    route.lifts_leaving(vec![end]);
    let mut at = feet;
    let mut ms = 0;
    let mut step = |route: &mut Route, world: &CollisionWorld, at: Vec3| {
        ms += 100;
        route.next(world, at, goal, 100_000, Duration::from_millis(ms))
    };
    while let RouteStep::Toward(to) = step(&mut route, &world, at) {
        assert!(at.x < 0.0, "stepped onto the lift");
        at += (to - at).with_y(0.0).clamp_length_max(1.0);
    }
    assert!(at.x > -8.0, "{at}");
    assert_eq!(step(&mut route, &world, at), RouteStep::Lift(end));
    world.set_door_obstacles(Vec::new());
    route.lifts_leaving(Vec::new());
    assert!(matches!(step(&mut route, &world, at), RouteStep::Toward(_)));
}
