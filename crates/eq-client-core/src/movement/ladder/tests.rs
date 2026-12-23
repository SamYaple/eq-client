use super::*;
use crate::movement::{
    Ledges, Route, RouteStep,
    navmesh::{MeshNavigator, NavMesh, Settings, cache},
};
use std::{
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

type Triangles = Vec<[[f32; 3]; 3]>;

/// A step of half a unit into a face at each cast, and how many were asked.
fn met(outward: impl Fn(usize) -> Vec3, ladder: bool) -> (Vec3, usize) {
    let mut asked = 0;
    let end = climb(Vec3::ZERO, Vec3::X * 0.5, |_, _| {
        asked += 1;
        Ok(Some(Hit {
            fraction: 0.1,
            outward: outward(asked),
            ladder,
        }))
    });
    (end.unwrap(), asked)
}

#[test]
fn a_step_on_a_ladder_ends_however_many_faces_it_meets() {
    // Faces all round, each a little further about than the last.
    let around = |cast: usize| {
        let turn = f32::from(u8::try_from(cast).unwrap()) * 2.4;
        Vec3::new(turn.cos(), 0.1, turn.sin()).normalize()
    };
    for ladder in [false, true] {
        let (end, asked) = met(around, ladder);
        assert!(asked <= FACES, "{asked}");
        assert!(end.is_finite() && end.length() <= 0.5, "{end}");
    }
    // A wedge: the two faces close in ahead, and there is nowhere to go.
    let wedge = |cast: usize| Vec3::new(-1.0, 0.0, [-1.0, 1.0][cast % 2]).normalize();
    let (end, asked) = met(wedge, true);
    assert!(asked <= FACES && end.length() < 0.2, "{end} in {asked}");
}

#[test]
fn a_push_into_a_ladder_leads_straight_up_it_and_one_past_it_does_not() {
    // It leans toward +x by a tenth.
    let face = Vec3::new(-1.0, 0.1, 0.0).normalize();
    for z in [0.0, 0.3, -0.3] {
        let push = up(Vec3::new(0.5, 0.0, z), face);
        assert!(push.y > 0.04 && push.z.abs() < 1e-6, "{z}: {push}");
        assert!(push.dot(face).abs() < 1e-6, "{z}: {push}");
    }
    for past in [Vec3::new(0.2, 0.0, 0.5), Vec3::NEG_X, Vec3::Z] {
        assert_eq!(up(past, face), past);
    }
}

fn quad(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> [[[f32; 3]; 3]; 2] {
    [[a, b, c], [a, c, d]].map(|face| face.map(|at| at.to_array()))
}

/// Rungs three wide with nothing between them, for a unit up a tenth along.
fn rungs(high: f32) -> Triangles {
    let mut rungs = Triangles::new();
    let mut y = 0.0;
    while y <= high {
        let [near, far] = [-1.5, 1.5].map(|z| Vec3::new(y / 10.0, y, z));
        let up = Vec3::new(0.03, 0.3, 0.0);
        rungs.extend(quad(near, far, far + up, near + up));
        rungs.extend(quad(near + Vec3::X * 0.2, near, near + up, near + up));
        y += 1.5;
    }
    rungs
}

#[test]
fn a_smooth_ladder_is_one_solid_that_faces_out_and_holds_every_rung() {
    let ladder = rungs(18.0);
    let smooth = smooth(&ladder).unwrap();
    let middle = Vec3::new(0.95, 9.0, 0.0);
    for face in &smooth {
        let [a, b, c] = face.map(Vec3::from_array);
        let outward = (b - a).cross(c - a).normalize();
        assert!(outward.dot(a - middle) > 0.0, "{face:?} faces in");
        for corner in ladder.as_flattened() {
            let over = outward.dot(Vec3::from_array(*corner) - a);
            assert!(over < 0.001, "{corner:?} is {over} out of {face:?}");
        }
    }
    assert!(super::smooth(&[]).is_none());
}

/// A floor with a higher one from x = 3 on, and a ladder between them; which
/// of the triangles are its.
fn floors(high: f32) -> (Triangles, Range<u32>) {
    let level = |y: f32, from: f32| {
        let [near, far] = [-20.0, 20.0].map(|z| Vec3::new(from, y, z));
        quad(near, far, far.with_x(40.0), near.with_x(40.0))
    };
    let mut ground = level(0.0, -40.0).to_vec();
    ground.extend(level(high, 3.0));
    let first = u32::try_from(ground.len()).unwrap();
    ground.extend(smooth(&rungs(high + 1.0)).unwrap());
    let end = u32::try_from(ground.len()).unwrap();
    (ground, first..end)
}

const START: Vec3 = Vec3::new(-20.0, 0.0, 5.0);
const GOAL: Vec3 = Vec3::new(20.0, 18.0, -5.0);

/// A route over `mesh` up from the lower floor.
fn over(mesh: NavMesh, ladders: bool) -> Route {
    Route::new(START, GOAL, 1.0, 6.0)
        .with_navigator(Box::new(MeshNavigator::new(Arc::new(mesh))))
        .with_ledges(Ledges {
            ladders,
            ..Ledges::default()
        })
}

/// Where such a route leads: its first way.
fn planned(world: &CollisionWorld, mesh: NavMesh, ladders: bool) -> Vec<Vec3> {
    let mut route = over(mesh, ladders);
    for frame in 0..1000 {
        let now = Duration::from_millis(16) * frame;
        match route.next(world, START, GOAL, 4096, now) {
            RouteStep::Searching => (),
            RouteStep::Toward(_) => break,
            _ => return Vec::new(),
        }
    }
    route.points_ahead().collect()
}

#[test]
fn a_map_joins_floors_by_a_ladder_and_reads_the_way_back_from_its_file() {
    let (ground, ladder) = floors(18.0);
    let world = CollisionWorld::new(ground.clone())
        .unwrap()
        .with_ladders([ladder]);
    let folder = std::env::temp_dir().join(format!("eq-ladder-map-{}", std::process::id()));
    let load = |world: &CollisionWorld| {
        let settings = Settings::walker(6.0);
        let cancel = AtomicBool::new(false);
        let folder = Some(folder.as_path());
        cache::load_or_build(folder, "zone", &ground, Some(world), &settings, 2, &cancel).unwrap()
    };
    let built = load(&world);
    let read = load(&world);
    assert!(matches!(built.source, cache::Source::Built(_)));
    assert!(matches!(read.source, cache::Source::Cache));
    let way = planned(&world, built.mesh, true);
    // To its foot, up it, and off it.
    let off = way.iter().position(|at| at.y > 17.0).unwrap();
    let (foot, rungs) = (way[off - 1], way[off]);
    assert!(foot.y.abs() < 0.1 && foot.x < 0.0, "{way:?}");
    assert!(rungs.z.abs() < 1.6 && rungs.x < 5.0, "{way:?}");
    assert_eq!(planned(&world, read.mesh, true), way);
    // Whose body slides up no ladder gets no way over one.
    assert!(
        planned(&world, load(&world).mesh, false)
            .iter()
            .all(|at| at.y < 1.0)
    );
    // A file whose way over a ledge is neither with nor without a ladder.
    let settings = Settings::walker(6.0);
    let key = cache::key(&ground, Some(&world), &settings).unwrap();
    let path = cache::path(&folder, "zone", key).unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    let rungs: Vec<u8> = rungs
        .to_array()
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let at = bytes.windows(12).rposition(|at| at == rungs).unwrap() - 4;
    assert_eq!(bytes[at..at + 4], 1_u32.to_le_bytes());
    bytes[at] = 2;
    std::fs::write(&path, bytes).unwrap();
    assert!(matches!(load(&world).source, cache::Source::Built(_)));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_way_up_a_ladder_that_did_not_work_is_not_taken_again() {
    let (ground, ladder) = floors(18.0);
    let world = CollisionWorld::new(ground.clone())
        .unwrap()
        .with_ladders([ladder]);
    let settings = Settings::walker(6.0);
    let cancel = AtomicBool::new(false);
    let (mesh, _) = NavMesh::build_in(&ground, Some(&world), &settings, 2, &cancel).unwrap();
    let mut route = over(mesh, true);
    let (mut feet, mut tried) = (START, false);
    // Someone who comes to its foot and is never lifted off the floor.
    for frame in 0..4_000 {
        let now = Duration::from_millis(16) * frame;
        match route.next(&world, feet, GOAL, 4096, now) {
            RouteStep::Toward(next) if next.y > 1.0 => tried = true,
            RouteStep::Toward(next) => feet += (next - feet).with_y(0.0).clamp_length_max(0.4),
            RouteStep::Searching if tried => break,
            RouteStep::Searching => (),
            other => panic!("{other:?} at {feet}"),
        }
    }
    assert!(tried, "never at the ladder: {feet}");
    for frame in 4_000..4_400 {
        let now = Duration::from_millis(16) * frame;
        let next = route.next(&world, feet, GOAL, 4096, now);
        assert!(!matches!(next, RouteStep::Toward(next) if next.y > 1.0));
    }
    assert!(route.points_ahead().all(|at| at.y < 1.0));
}

#[test]
fn a_push_goes_on_past_a_ladder_whose_way_up_is_shut() {
    // The ladder leans toward +x, under a ceiling it all but touches.
    let (face, ceiling) = (Vec3::new(-1.0, 0.1, 0.0).normalize(), Vec3::NEG_Y);
    let end = |delta: Vec3| {
        climb(Vec3::ZERO, delta, |at, step| {
            let hit = |outward: Vec3, off: f32, ladder: bool| {
                let nearer = -step.dot(outward);
                let fraction = (off / nearer).max(0.0);
                (nearer > 1e-9 && fraction <= 1.0).then_some(Hit {
                    fraction,
                    outward,
                    ladder,
                })
            };
            let above = hit(ceiling, 0.001 - at.y, false);
            Ok(hit(face, at.dot(face).max(0.0), true).or(above))
        })
        .unwrap()
    };
    // Straight at it there is no way on, and at a slant there is, to the side.
    assert!(end(Vec3::X * 0.5).length() < 0.02);
    let past = end(Vec3::new(0.4, 0.0, 0.2));
    assert!(past.z > 0.15 && past.y < 0.01, "{past}");
}
