//! Synthetic lakes, sewers and ledges a route has to swim.
use super::*;
use crate::movement::liquids::Boxes;
use crate::movement::{
    Fallback, Ledges, Liquid, Liquids, Navigator, Passage, PathProgress, Planned, RouteSearch,
    Scope, SearchRequest,
};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const HEIGHT: f32 = 6.0;
/// The top of the water.
const SURFACE: f32 = -1.0;

/// A strip of ground 40 wide through these points, each `(x, y)`.
fn strip(points: &[(f32, f32)]) -> Vec<[[f32; 3]; 3]> {
    points
        .windows(2)
        .flat_map(|pair| {
            let ((a, ay), (b, by)) = (pair[0], pair[1]);
            quad([a, ay, -20.0], [a, ay, 20.0], [b, by, 20.0], [b, by, -20.0])
        })
        .collect()
}

fn zone(triangles: &[[[f32; 3]; 3]], water: Vec<(Vec3, Vec3)>) -> (CollisionWorld, MeshNavigator) {
    let boxes = water
        .into_iter()
        .map(|(low, high)| (low, high, Liquid::Water))
        .collect();
    let world = CollisionWorld::new(triangles.to_vec())
        .unwrap()
        .with_liquids(Boxes(boxes));
    let (mesh, _) = NavMesh::build_in(
        triangles,
        Some(&world),
        &settings(),
        2,
        &AtomicBool::new(false),
    )
    .unwrap();
    (world, MeshNavigator::new(Arc::new(mesh)))
}

/// A lake 100 across and 20 deep between two sloping banks.
fn lake() -> (CollisionWorld, MeshNavigator) {
    let ground = strip(&[
        (-90.0, 0.0),
        (-50.0, 0.0),
        (-10.0, -20.0),
        (10.0, -20.0),
        (50.0, 0.0),
        (90.0, 0.0),
    ]);
    let water = (
        Vec3::new(-90.0, -40.0, -20.0),
        Vec3::new(90.0, SURFACE, 20.0),
    );
    zone(&ground, vec![water])
}

fn search(
    mesh: &MeshNavigator,
    world: &CollisionWorld,
    (start, goal): (Vec3, Vec3),
    swims: Option<f32>,
) -> (PathProgress, Box<dyn RouteSearch>) {
    let mut search = mesh.search(SearchRequest {
        start,
        goal,
        reach: 1.0,
        height: HEIGHT,
        doors: Vec::new(),
        pads: Arc::default(),
        lifts: Arc::default(),
        ledges: Ledges::default(),
        swims,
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
    panic!("the search did not finish");
}

fn found(progress: PathProgress) -> Vec<Vec3> {
    match progress {
        PathProgress::Found(path) => path,
        other => panic!("no way was found: {other:?}"),
    }
}

/// The positions of `path` swum to.
fn swum(path: &[Vec3], search: &dyn RouteSearch) -> Vec<Vec3> {
    path.iter()
        .zip(search.passages())
        .filter(|(_, passage)| *passage == Some(Passage::Swim))
        .map(|(at, _)| *at)
        .collect()
}

fn fallback(search: &dyn RouteSearch) -> Option<Fallback> {
    match search.planned() {
        Planned::Mesh { fallback, .. } => fallback,
        Planned::Grid => panic!("the mesh planned nothing"),
    }
}

#[test]
fn a_lake_with_no_dry_way_round_is_swum_with_the_head_out() {
    let (world, mesh) = lake();
    let ends = (Vec3::new(-80.0, 0.0, 0.0), Vec3::new(80.0, 0.0, 0.0));
    let (progress, search) = search(&mesh, &world, ends, Some(0.0));
    let path = found(progress);
    let swum = swum(&path, &*search);
    assert_eq!(fallback(&*search), None);
    assert!(swum.len() >= 6, "{path:?}");
    for at in &swum {
        assert!(at.y + HEIGHT > SURFACE, "the head goes under at {at}");
        assert!(at.y < SURFACE - HEIGHT / 2.0, "out of the water at {at}");
        assert!(at.z.abs() < 5.0, "straight across, not {at}");
    }
    assert!(path.last().unwrap().distance(ends.1) < 1.0);
}

#[test]
fn a_walker_who_keeps_out_of_water_has_no_way_over_a_lake() {
    let (world, mesh) = lake();
    let ends = (Vec3::new(-80.0, 0.0, 0.0), Vec3::new(80.0, 0.0, 0.0));
    let (progress, _) = search(&mesh, &world, ends, None);
    assert!(!matches!(progress, PathProgress::Found(_)), "{progress:?}");
}

/// Two pools in one floor, joined by nothing but a tunnel `long` under it.
fn pools(long: f32) -> (CollisionWorld, MeshNavigator) {
    let end = long / 2.0;
    // Each pool is a basin with a bank to walk out by, open to the tunnel at
    // its foot; the tunnel is 10 high.
    let bank = strip(&[
        (-end - 120.0, 0.0),
        (-end - 80.0, 0.0),
        (-end - 20.0, -30.0),
    ]);
    let mirrored = |triangle: [[f32; 3]; 3]| {
        let [a, b, c] = triangle.map(|[x, y, z]| [-x, y, z]);
        [a, c, b]
    };
    let far: Vec<_> = bank.iter().copied().map(mirrored).collect();
    let bed = strip(&[(-end - 20.0, -30.0), (end + 20.0, -30.0)]);
    let roof = block([-end, -20.0, -20.0], [end, 20.0, 20.0]);
    let under = quad(
        [-end, -20.0, -20.0],
        [end, -20.0, -20.0],
        [end, -20.0, 20.0],
        [-end, -20.0, 20.0],
    );
    let ground = [bank, far, bed, roof, under.to_vec()].concat();
    let water = (
        Vec3::new(-end - 120.0, -60.0, -20.0),
        Vec3::new(end + 120.0, SURFACE, 20.0),
    );
    zone(&ground, vec![water])
}

#[test]
fn a_tunnel_under_water_is_swum_for_as_long_as_the_breath_lasts() {
    let (world, mesh) = pools(60.0);
    let ends = (Vec3::new(-140.0, 0.0, 0.0), Vec3::new(140.0, 0.0, 0.0));
    let (progress, held) = search(&mesh, &world, ends, Some(150.0));
    let path = found(progress);
    let deepest = swum(&path, &*held)
        .into_iter()
        .map(|at| at.y)
        .fold(0.0, f32::min);
    assert!(deepest + HEIGHT <= -20.0, "{path:?}");
    let (progress, _) = search(&mesh, &world, ends, Some(50.0));
    assert!(!matches!(progress, PathProgress::Found(_)), "{progress:?}");
}

#[test]
fn water_that_goes_on_past_the_top_of_a_shaft_gives_no_air() {
    // The far pool's water has no surface anywhere near, as in a shaft drawn
    // without a lid: a way in and out of it stays down where it came in.
    let long = 60.0;
    let (world, mesh) = pools(long);
    let end = long / 2.0;
    let boxes = vec![
        (
            Vec3::new(-end - 120.0, -60.0, -20.0),
            Vec3::new(0.0, SURFACE, 20.0),
            Liquid::Water,
        ),
        (
            Vec3::new(0.0, -60.0, -20.0),
            Vec3::new(end + 20.0, 400.0, 20.0),
            Liquid::Water,
        ),
    ];
    let world = world.with_liquids(Boxes(boxes));
    let bank = Vec3::new(-140.0, 0.0, 0.0);
    let shaft = Vec3::new(end + 10.0, -28.0, 0.0);
    for ends in [(bank, shaft), (shaft, bank)] {
        let (progress, held) = search(&mesh, &world, ends, Some(150.0));
        let path = found(progress);
        assert_eq!(fallback(&*held), None);
        let highest = path.iter().filter(|at| at.x > 0.0).map(|at| at.y);
        assert!(highest.fold(f32::MIN, f32::max) < -20.0, "{path:?}");
    }
}

#[test]
fn one_already_under_water_is_led_out_however_far_it_is() {
    let (world, mesh) = pools(60.0);
    let bank = Vec3::new(-140.0, 0.0, 0.0);
    let middle = Vec3::new(0.0, -28.0, 0.0);
    let (progress, _) = search(&mesh, &world, (bank, middle), Some(5.0));
    assert!(!matches!(progress, PathProgress::Found(_)), "{progress:?}");
    let (progress, out) = search(&mesh, &world, (middle, bank), Some(5.0));
    let path = found(progress);
    assert_eq!(fallback(&*out), None);
    assert!(path.last().unwrap().distance(bank) < 1.0, "{path:?}");
}

#[test]
fn a_place_under_water_is_swum_to_and_from() {
    let (world, mesh) = lake();
    let bank = Vec3::new(-80.0, 0.0, 0.0);
    let deep = Vec3::new(3.0, -17.0, 5.0);
    let (progress, there) = search(&mesh, &world, (bank, deep), Some(200.0));
    let path = found(progress);
    assert_eq!(fallback(&*there), None);
    assert!(path.last().unwrap().distance(deep) < 0.1, "{path:?}");
    let (progress, up) = search(&mesh, &world, (deep, bank), Some(200.0));
    let path = found(progress);
    assert_eq!(fallback(&*up), None);
    assert!(path.last().unwrap().distance(bank) < 1.0, "{path:?}");
    // From one place in the water to another.
    let near = Vec3::new(6.0, -15.0, 8.0);
    let (progress, both) = search(&mesh, &world, (deep, near), Some(200.0));
    let path = found(progress);
    assert_eq!(swum(&path, &*both), path);
    assert!(path.last().unwrap().distance(near) < 0.1, "{path:?}");
}

#[test]
fn a_dry_way_is_taken_however_much_shorter_the_water_is() {
    // A bridge along the lake's one side.
    let (world, mesh) = {
        let mut ground = strip(&[
            (-90.0, 0.0),
            (-50.0, 0.0),
            (-10.0, -20.0),
            (10.0, -20.0),
            (50.0, 0.0),
            (90.0, 0.0),
        ]);
        ground.extend(quad(
            [-55.0, 0.2, 12.0],
            [-55.0, 0.2, 20.0],
            [55.0, 0.2, 20.0],
            [55.0, 0.2, 12.0],
        ));
        // A table nobody gets onto.
        ground.extend(quad(
            [76.0, 12.0, -14.0],
            [76.0, 12.0, -6.0],
            [84.0, 12.0, -6.0],
            [84.0, 12.0, -14.0],
        ));
        let water = (
            Vec3::new(-90.0, -40.0, -20.0),
            Vec3::new(90.0, SURFACE, 20.0),
        );
        zone(&ground, vec![water])
    };
    let ends = (Vec3::new(-80.0, 0.0, -10.0), Vec3::new(80.0, 0.0, -10.0));
    let (progress, dry) = search(&mesh, &world, ends, Some(200.0));
    let path = found(progress);
    assert_eq!(swum(&path, &*dry), Vec::<Vec3>::new(), "{path:?}");
    // And to the place nearest a goal that neither leads to.
    let on_table = (ends.0, Vec3::new(80.0, 12.0, -10.0));
    let (progress, dry) = search(&mesh, &world, on_table, Some(200.0));
    assert_eq!(progress, PathProgress::Failed);
    let path = dry.closest().unwrap();
    let end = path.last().unwrap();
    assert!((60.0..=90.0).contains(&end.x) && end.y < 1.0, "{path:?}");
    assert_eq!(swum(&path, &*dry), Vec::<Vec3>::new(), "{path:?}");
}

#[test]
fn a_ledge_over_water_is_a_way_in_but_not_out() {
    // A quay 6 over the water on one side, a bank on the other.
    let ground = [
        strip(&[(-90.0, 5.0), (-30.0, 5.0)]),
        quad(
            [-30.0, 5.0, -20.0],
            [-30.0, 5.0, 20.0],
            [-30.0, -20.0, 20.0],
            [-30.0, -20.0, -20.0],
        )
        .to_vec(),
        strip(&[(-30.0, -20.0), (10.0, -20.0), (50.0, 0.0), (90.0, 0.0)]),
    ]
    .concat();
    let water = (
        Vec3::new(-30.0, -40.0, -20.0),
        Vec3::new(90.0, SURFACE, 20.0),
    );
    let (world, mesh) = zone(&ground, vec![water]);
    let ends = (Vec3::new(-80.0, 5.0, 0.0), Vec3::new(80.0, 0.0, 0.0));
    let (progress, off) = search(&mesh, &world, ends, Some(0.0));
    let path = found(progress);
    assert!(!swum(&path, &*off).is_empty(), "{path:?}");
    let (progress, back) = search(&mesh, &world, (ends.1, ends.0), Some(0.0));
    assert!(!matches!(progress, PathProgress::Found(_)), "{progress:?}");
    // No shore leads up there, which is known without a look at the water.
    assert_eq!(fallback(&*back), Some(Fallback::OtherIsland));
}

/// A pool with a rim 3 over the water on its far side, and a plank bridge over
/// it that comes to that rim at z `middle`, 3 wide.
fn bridged(middle: f32) -> (CollisionWorld, MeshNavigator) {
    let rim = 2.0;
    let mut ground = strip(&[(-90.0, 0.0), (-50.0, 0.0), (-10.0, -20.0), (20.0, -20.0)]);
    ground.extend(quad(
        [20.0, -20.0, -20.0],
        [20.0, -20.0, 20.0],
        [20.0, rim, 20.0],
        [20.0, rim, -20.0],
    ));
    ground.extend(strip(&[(20.0, rim), (60.0, rim)]));
    let (low, top) = (rim, rim + 0.4);
    let (near, far) = (middle - 1.5, middle + 1.5);
    for (y, a, b) in [(low, far, near), (top, near, far)] {
        ground.extend(quad([5.0, y, a], [5.0, y, b], [20.0, y, b], [20.0, y, a]));
    }
    ground.extend(quad(
        [5.0, low, near],
        [5.0, top, near],
        [20.0, top, near],
        [20.0, low, near],
    ));
    ground.extend(quad(
        [5.0, low, far],
        [20.0, low, far],
        [20.0, top, far],
        [5.0, top, far],
    ));
    let water = (
        Vec3::new(-90.0, -40.0, -20.0),
        Vec3::new(20.0, SURFACE, 20.0),
    );
    zone(&ground, vec![water])
}

#[test]
fn a_swimmer_climbs_out_where_a_wide_body_has_room() {
    for middle in [0.0, 2.5, 4.0, 5.5, 7.0, 9.0] {
        let (world, mesh) = bridged(middle);
        for z in [-3.0, -1.0, 2.0, 5.0] {
            let ends = (Vec3::new(-80.0, 0.0, z), Vec3::new(45.0, 2.0, z));
            let (progress, search) = search(&mesh, &world, ends, Some(0.0));
            let path = found(progress);
            let ways: Vec<_> = path.iter().zip(search.passages()).collect();
            let out = ways.iter().rfind(|(_, way)| *way == Some(Passage::Swim));
            let (at, _) = out.expect("it swims");
            // The planks' side, and the widest body off it.
            let off = (at.z - middle).abs();
            assert!(off > 1.5 + 2.1, "bridge at {middle}, from {z} out at {at}");
        }
    }
}

/// Water that counts how often it is asked where it ends.
struct Counted(Boxes, Arc<AtomicUsize>);

impl Liquids for Counted {
    fn liquid_at(&self, point: Vec3) -> Option<Liquid> {
        self.0.liquid_at(point)
    }
    fn passes_through(&self, from: Vec3, to: Vec3, liquid: Liquid) -> bool {
        self.0.passes_through(from, to, liquid)
    }
    fn liquid_surface(&self, top: Vec3, bottom: f32) -> Option<(f32, Liquid)> {
        self.0.liquid_surface(top, bottom)
    }
    fn first_outside(&self, from: Vec3, to: Vec3, liquid: Liquid) -> Option<Range<f64>> {
        self.1.fetch_add(1, Ordering::Relaxed);
        self.0.first_outside(from, to, liquid)
    }
    fn within(&self, low: Vec3, high: Vec3) -> Option<Box<dyn Liquids>> {
        self.0.within(low, high)
    }
}

#[test]
fn a_search_that_goes_round_again_keeps_what_it_knows_of_the_water() {
    let (_, mesh) = lake();
    // A wall the map knows nothing of, across the far beach.
    let water = (
        Vec3::new(-90.0, -40.0, -20.0),
        Vec3::new(90.0, SURFACE, 20.0),
        Liquid::Water,
    );
    let ends = (Vec3::new(-80.0, 0.0, 0.0), Vec3::new(80.0, 0.0, 0.0));
    let looked = |walled: bool| {
        let mut ground = strip(&[
            (-90.0, 0.0),
            (-50.0, 0.0),
            (-10.0, -20.0),
            (10.0, -20.0),
            (50.0, 0.0),
            (90.0, 0.0),
        ]);
        if walled {
            ground.extend(block([65.0, -5.0, -20.0], [67.0, 60.0, 20.0]));
        }
        let count = Arc::new(AtomicUsize::new(0));
        let world = CollisionWorld::new(ground)
            .unwrap()
            .with_liquids(Counted(Boxes(vec![water]), Arc::clone(&count)));
        let (progress, search) = search(&mesh, &world, ends, Some(0.0));
        assert_eq!(matches!(progress, PathProgress::Found(_)), !walled);
        assert_eq!(fallback(&*search).is_some(), walled);
        count.load(Ordering::Relaxed)
    };
    let (once, again) = (looked(false), looked(true));
    // It looks over all of the lake, and straightens each way it finds: 4
    // times as much. Starting from nothing every time, it was 15 times.
    assert!(again < once * 8, "{again} looks, {once} for one way over");
}

#[test]
fn a_wide_sea_is_crossed_without_a_search_all_over_it() {
    // Two beaches 1,600 apart on open water as wide, with a rock 500 across
    // between them: far more of it than one search looks at.
    let near = strip(&[(-840.0, 0.0), (-800.0, -20.0)]);
    let far = strip(&[(800.0, -20.0), (840.0, 0.0)]);
    let rock = block([-20.0, -60.0, -250.0], [20.0, 30.0, 250.0]);
    let sea = (
        Vec3::new(-840.0, -60.0, -840.0),
        Vec3::new(840.0, SURFACE, 840.0),
    );
    let (world, mesh) = zone(&[near, far, rock].concat(), vec![sea]);
    let ends = (Vec3::new(-839.0, -0.5, 0.0), Vec3::new(839.0, -0.5, 0.0));
    let (progress, search) = search(&mesh, &world, ends, Some(0.0));
    let path = found(progress);
    assert!(swum(&path, &*search).len() > 100, "{}", path.len());
    let (looked, _) = search.searched();
    assert!(looked < 20_000, "{looked}");
}

/// The farthest `path` from `start` goes with the head under in one go, before
/// it first comes up and after.
fn dives(start: Vec3, path: &[Vec3], search: &dyn RouteSearch) -> (f32, f32) {
    let (mut at, mut run, mut first) = (start, 0.0_f32, start.y + HEIGHT < SURFACE);
    let (mut before, mut after) = (0.0_f32, 0.0_f32);
    for (&to, passage) in path.iter().zip(search.passages()) {
        for share in super::super::shares(at.distance(to), 0.2).windows(2) {
            if passage == Some(Passage::Swim) && at.lerp(to, share[0]).y + HEIGHT < SURFACE {
                run += at.distance(to) * (share[1] - share[0]);
                let most = if first { &mut before } else { &mut after };
                *most = most.max(run);
            } else {
                (run, first) = (0.0, false);
            }
        }
        at = to;
    }
    (before, after)
}

/// The farther of the two.
fn longest_dive(start: Vec3, path: &[Vec3], search: &dyn RouteSearch) -> f32 {
    let (before, after) = dives(start, path, search);
    before.max(after)
}

#[test]
fn a_dive_counts_from_the_surface_and_back_to_it() {
    // A wall 50 deep across a basin of 70.
    let ground = [
        strip(&[(-60.0, -70.0), (60.0, -70.0)]),
        block([-30.0, -50.0, -20.0], [30.0, 20.0, 20.0]),
        quad(
            [-30.0, -50.0, -20.0],
            [30.0, -50.0, -20.0],
            [30.0, -50.0, 20.0],
            [-30.0, -50.0, 20.0],
        )
        .to_vec(),
        strip(&[(60.0, 0.0), (90.0, 0.0)]),
    ]
    .concat();
    let water = (
        Vec3::new(-60.0, -90.0, -20.0),
        Vec3::new(60.0, SURFACE, 20.0),
    );
    let (world, mesh) = zone(&ground, vec![water]);
    let ends = (Vec3::new(-50.0, -5.0, 0.0), Vec3::new(50.0, -5.0, 0.0));
    let mut found = 0;
    for breath in [60.0, 120.0, 140.0, 160.0, 180.0, 200.0, 240.0] {
        let (progress, held) = search(&mesh, &world, ends, Some(breath));
        if let PathProgress::Found(path) = progress {
            let most = longest_dive(ends.0, &path, &*held);
            assert!(most <= breath, "{most} on {breath}");
            found += 1;
        }
    }
    assert!((2..6).contains(&found), "{found}");
}

#[test]
fn a_straightened_way_comes_up_where_the_search_did() {
    let bed = strip(&[(-840.0, 0.0), (-800.0, -40.0), (800.0, -40.0), (840.0, 0.0)]);
    let sea = (
        Vec3::new(-840.0, -60.0, -20.0),
        Vec3::new(840.0, SURFACE, 20.0),
    );
    let (world, mesh) = zone(&bed, vec![sea]);
    let bank = Vec3::new(-839.0, -0.5, 0.0);
    let deep = Vec3::new(600.0, -30.0, 5.0);
    let afloat = Vec3::new(-700.0, -5.0, 0.0);
    for (start, goal) in [(afloat, deep), (bank, deep), (deep, bank)] {
        let (progress, held) = search(&mesh, &world, (start, goal), Some(150.0));
        let most = longest_dive(start, &found(progress), &*held);
        assert!(most <= 60.0, "{most} from {start}");
    }
}

/// A solid from `low` to `high` with its own underside.
fn lid(low: Vec3, high: Vec3) -> Vec<[[f32; 3]; 3]> {
    let mut lid = block(low.to_array(), high.to_array());
    lid.extend(quad(
        [low.x, low.y, low.z],
        [high.x, low.y, low.z],
        [high.x, low.y, high.z],
        [low.x, low.y, high.z],
    ));
    lid
}

#[test]
fn a_straightened_way_keeps_the_air_between_two_dives() {
    let ground = [
        strip(&[(-120.0, -45.0), (120.0, -45.0)]),
        lid(Vec3::new(-90.0, -30.0, -20.0), Vec3::new(-8.0, 20.0, 20.0)),
        lid(Vec3::new(8.0, -30.0, -20.0), Vec3::new(90.0, 20.0, 20.0)),
        strip(&[(120.0, 0.0), (150.0, 0.0)]),
    ]
    .concat();
    let water = (
        Vec3::new(-120.0, -60.0, -20.0),
        Vec3::new(120.0, SURFACE, 20.0),
    );
    let (world, mesh) = zone(&ground, vec![water]);
    let ends = (Vec3::new(-110.0, -5.0, 0.0), Vec3::new(110.0, -5.0, 0.0));
    for breath in [160.0, 200.0, 240.0] {
        let (progress, held) = search(&mesh, &world, ends, Some(breath));
        let most = longest_dive(ends.0, &found(progress), &*held);
        assert!(most <= breath, "{most} on {breath}");
    }
}

#[test]
fn one_deep_under_open_water_comes_up_first() {
    let bed = strip(&[
        (-840.0, 0.0),
        (-740.0, -120.0),
        (740.0, -120.0),
        (840.0, 0.0),
    ]);
    let sea = (
        Vec3::new(-840.0, -160.0, -20.0),
        Vec3::new(840.0, SURFACE, 20.0),
    );
    let (world, mesh) = zone(&bed, vec![sea]);
    let bank = Vec3::new(-839.0, -0.5, 0.0);
    for depth in [20.0, 60.0, 80.0, 118.0] {
        for breath in [60.0, 150.0, 400.0] {
            let start = Vec3::new(600.0, -depth, 5.0);
            let (progress, held) = search(&mesh, &world, (start, bank), Some(breath));
            let most = longest_dive(start, &found(progress), &*held);
            assert!(most <= depth + 20.0, "{most} from {depth} on {breath}");
        }
    }
}

/// Numbers that look random and are the same every time.
struct Dice(u64);

impl Dice {
    fn between(&mut self, low: f32, high: f32) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        low + (high - low) * f32::from((self.0 >> 48) as u16) / f32::from(u16::MAX)
    }
}

#[test]
fn a_way_through_any_water_is_found_and_never_outlasts_the_breath() {
    let mut dice = Dice(7);
    let (mut dived, mut gasped) = (0, 0);
    for shape in 0..15 {
        // A basin between two banks, with lids that hang into it here and there
        // and walls that stand up in it.
        let bed = dice.between(-90.0, -25.0);
        let mut ground = strip(&[
            (-180.0, 0.0),
            (-150.0, 0.0),
            (-120.0, bed),
            (120.0, bed),
            (150.0, 0.0),
            (180.0, 0.0),
        ]);
        let (mut from, mut solids) = (-115.0, Vec::new());
        while from < 90.0 {
            let to = from + dice.between(6.0, 70.0);
            let (low, high) = if dice.between(0.0, 1.0) < 0.7 {
                (dice.between(bed + 10.0, SURFACE + 5.0), 20.0)
            } else {
                (bed - 5.0, dice.between(bed + 5.0, SURFACE - 8.0))
            };
            let solid = (Vec3::new(from, low, -20.0), Vec3::new(to, high, 20.0));
            ground.extend(lid(solid.0, solid.1));
            solids.push(solid);
            from = to + dice.between(10.0, 50.0);
        }
        let water = (
            Vec3::new(-150.0, bed - 10.0, -20.0),
            Vec3::new(150.0, SURFACE, 20.0),
        );
        let (world, mesh) = zone(&ground, vec![water]);
        for _ in 0..6 {
            let mut place = || {
                if dice.between(0.0, 1.0) < 0.4 {
                    return Some(Vec3::new(-170.0, 0.0, 0.0));
                }
                let at = Vec3::new(
                    dice.between(-118.0, 118.0),
                    dice.between(bed, SURFACE - 4.0),
                    dice.between(-15.0, 15.0),
                );
                let within = |&(low, high): &(Vec3, Vec3)| {
                    at.cmpge(low - Vec3::Y * HEIGHT).all() && at.cmple(high).all()
                };
                let open = !solids.iter().any(within);
                open.then(|| world.swimmer_at(at, HEIGHT)).flatten()
            };
            let (Some(start), Some(goal)) = (place(), place()) else {
                continue;
            };
            let breath = dice.between(5.0, 17.0).powi(2);
            let (progress, held) = search(&mesh, &world, (start, goal), Some(breath));
            let PathProgress::Found(path) = progress else {
                // Then there is none that the breath lasts for.
                let (free, held) = search(&mesh, &world, (start, goal), Some(1e6));
                let most = longest_dive(start, &found(free), &*held);
                assert!(
                    most > breath,
                    "{most} on {breath} in {shape}, {start} to {goal}"
                );
                continue;
            };
            let (before, after) = dives(start, &path, &*held);
            let what = format!("{after} on {breath} in {shape}, {start} to {goal}: {path:?}");
            assert!(after <= breath + 0.5, "{what}");
            // Only one who starts too far down for it gasps.
            if before > breath + 0.5 {
                gasped += 1;
                let near = (-14_i8..=14).find_map(|x| {
                    let top = Vec3::new(f32::from(x) * 8.0, SURFACE - 4.5, 0.0);
                    let top = world.swimmer_at(top, HEIGHT)?;
                    let (up, held) = search(&mesh, &world, (start, top), Some(breath));
                    let PathProgress::Found(path) = up else {
                        return None;
                    };
                    (dives(start, &path, &*held).0 <= breath).then_some(top)
                });
                assert_eq!(near, None, "{before}, {what}");
            }
            dived += u32::from(before.max(after) > 20.0);
        }
    }
    assert!(dived > 15 && gasped > 0, "{dived} {gasped}");
}

/// A start in a tunnel `long` from the open water before it to that behind it,
/// `inside` from its near end, and a place past its far end.
fn tunnel(long: f32, inside: f32) -> (CollisionWorld, MeshNavigator, Vec3, Vec3) {
    let ground = [
        strip(&[(-110.0, -45.0), (long + 60.0, -45.0)]),
        lid(Vec3::new(0.0, -20.0, -20.0), Vec3::new(long, 20.0, 20.0)),
        strip(&[(long + 60.0, 0.0), (long + 90.0, 0.0)]),
    ]
    .concat();
    let water = (
        Vec3::new(-110.0, -60.0, -20.0),
        Vec3::new(long + 60.0, SURFACE, 20.0),
    );
    let (world, mesh) = zone(&ground, vec![water]);
    let start = Vec3::new(inside, -40.0, 0.0);
    (world, mesh, start, Vec3::new(long + 80.0, 0.0, 0.0))
}

#[test]
fn one_under_water_with_air_close_behind_is_not_sent_on_past_their_breath() {
    // Not through what they couldn't swim from the open water either.
    for breath in [60.0, 150.0] {
        let (world, mesh, start, past) = tunnel(400.0, 10.0);
        let (progress, _) = search(&mesh, &world, (start, past), Some(breath));
        assert!(!matches!(progress, PathProgress::Found(_)), "{progress:?}");
        let afloat = Vec3::new(-60.0, -5.0, 0.0);
        let (progress, held) = search(&mesh, &world, (start, afloat), Some(breath));
        let most = longest_dive(start, &found(progress), &*held);
        assert!(most < 60.0, "{most}");
    }
    // Out by the near end alone, though their breath lasts to neither.
    let (world, mesh, start, past) = tunnel(400.0, 130.0);
    let (progress, _) = search(&mesh, &world, (start, past), Some(60.0));
    assert!(!matches!(progress, PathProgress::Found(_)), "{progress:?}");
    let afloat = Vec3::new(-60.0, -5.0, 0.0);
    let (progress, held) = search(&mesh, &world, (start, afloat), Some(60.0));
    let most = longest_dive(start, &found(progress), &*held);
    assert!((130.0..180.0).contains(&most), "{most}");
}
