//! Ladders: a solid that a body walks up, by hand and on a script's route.

use super::{
    Bench, PLAYER, ScriptWalk,
    edge::{mapped, routed},
    moved,
    rest::with_body,
};
use crate::{Act, Vec3};
use eq_client_assets::ui::InstalledClient;
use eq_client_core::PostureState;
use eq_client_core::movement::navmesh::{NavMesh, Settings};
use eq_client_core::movement::{AirborneController, CollisionWorld, Ledges, smooth_ladder};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

const FRAME: Duration = Duration::from_micros(16_667);
/// How far toward +x the ladder's foot is.
const FOOT: f32 = 6.0;
/// How high the floor lies that the ladder leads to.
pub(crate) const TOP: f32 = 24.0;

type Triangles = Vec<[[f32; 3]; 3]>;

/// The flat face with these corners, seen from where they run left about.
fn face(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> [[[f32; 3]; 3]; 2] {
    [[a, b, c], [a, c, d]].map(|face| face.map(|at| at.to_array()))
}

/// A bar from `low` to `high`, half as thick as `half` each way.
fn bar(low: Vec3, high: Vec3, half: Vec3) -> Triangles {
    let corner = |end: Vec3, x: f32, z: f32| end + half * Vec3::new(x, 0.0, z);
    let around = [(-1.0, -1.0), (-1.0, 1.0), (1.0, 1.0), (1.0, -1.0)];
    (0..4)
        .flat_map(|side| {
            let ((ax, az), (bx, bz)) = (around[side], around[(side + 1) % 4]);
            face(
                corner(low, ax, az),
                corner(low, bx, bz),
                corner(high, bx, bz),
                corner(high, ax, az),
            )
        })
        .collect()
}

/// A ladder of two rails and a rung for each 1.5 up, its foot at [`FOOT`],
/// that leans toward +x by this angle and ends a little over the floor at
/// [`TOP`], which begins there. With `shaft`, walls stand close at its sides.
pub(crate) fn scene(degrees: f32, shaft: bool) -> (Triangles, CollisionWorld) {
    scene_under(degrees, shaft, None, 0.5)
}

/// The same under a ceiling this far over the higher floor, which the ladder
/// goes up to, and that floor this far behind the ladder.
fn scene_under(
    degrees: f32,
    shaft: bool,
    room: Option<f32>,
    gap: f32,
) -> (Triangles, CollisionWorld) {
    scene_with(degrees, shaft, room, gap, &[])
}

/// The same with `more` ground.
fn scene_with(
    degrees: f32,
    shaft: bool,
    room: Option<f32>,
    gap: f32,
    more: &[[[f32; 3]; 3]],
) -> (Triangles, CollisionWorld) {
    let lean = degrees.to_radians().tan();
    let at = |y: f32, z: f32| Vec3::new(FOOT + y * lean, y, z);
    let brink = FOOT + TOP * lean + gap;
    let level = |y: f32, from: f32| {
        face(
            Vec3::new(from, y, -30.0),
            Vec3::new(from, y, 30.0),
            Vec3::new(50.0, y, 30.0),
            Vec3::new(50.0, y, -30.0),
        )
    };
    let mut ground = level(0.0, -50.0).to_vec();
    ground.extend(more);
    ground.extend(level(TOP, brink));
    if let Some(room) = room {
        ground.extend(level(TOP + room, -50.0).map(|[a, b, c]| [a, c, b]));
    }
    ground.extend(face(
        Vec3::new(brink, 0.0, -30.0),
        Vec3::new(brink, 0.0, 30.0),
        Vec3::new(brink, TOP, 30.0),
        Vec3::new(brink, TOP, -30.0),
    ));
    if shaft {
        let (near, far) = (Vec3::X * (FOOT - 8.0), Vec3::X * brink);
        let up = Vec3::Y * TOP;
        for side in [Vec3::Z * 2.0, Vec3::Z * -2.0] {
            let wall = face(near + side, far + side, far + side + up, near + side + up);
            let turned = wall.map(|[a, b, c]| [a, c, b]);
            ground.extend(if side.z > 0.0 { turned } else { wall });
        }
    }
    let mut ladder = Triangles::new();
    for z in [-1.6, 1.6] {
        let end = at(TOP + room.unwrap_or(1.0), z);
        ladder.extend(bar(at(-1.0, z), end, Vec3::new(0.3, 0.0, 0.3)));
    }
    let mut rung = 1.0;
    while rung < TOP {
        let ends = [-1.6, 1.6].map(|z| at(rung, z));
        let up = Vec3::Y * 0.3;
        ladder.extend(face(ends[0], ends[1], ends[1] + up, ends[0] + up));
        rung += 1.5;
    }
    let first = u32::try_from(ground.len()).unwrap();
    ground.extend(smooth_ladder(&ladder).unwrap());
    let ladder = first..u32::try_from(ground.len()).unwrap();
    let world = CollisionWorld::new(ground.clone()).unwrap();
    (ground, with_body(world.with_ladders([ladder])))
}

/// The heading into the ladder but for `turn` degrees.
fn east(turn: f32) -> f32 {
    eq_client_core::world_heading((90.0 + turn).to_radians())
}

/// A player before the ladder of `world`, this far to its side, who faces it.
fn climber(world: &CollisionWorld, aside: f32) -> Bench {
    let mut bench = Bench::new(world.clone(), Vec3::new(0.0, 3.0, aside), east(0.0));
    bench.controls.vertical.airborne = Some(AirborneController::default());
    bench
}

/// Runs `seconds` of frames, or fewer once `done` says so of the feet.
fn run(bench: &mut Bench, seconds: u16, done: impl FnMut(Vec3) -> bool) -> bool {
    run_by(bench, FRAME, seconds, done)
}

/// The same with frames of this length.
fn run_by(
    bench: &mut Bench,
    frame: Duration,
    seconds: u16,
    mut done: impl FnMut(Vec3) -> bool,
) -> bool {
    let end = bench.now + Duration::from_secs(seconds.into());
    while bench.now < end {
        let commands = bench.frame(frame);
        super::duck::grant(bench, &commands);
        for request in commands.into_iter().filter_map(moved) {
            bench.accept(&request);
        }
        if done(bench.origin() - Vec3::Y * 3.0) {
            return true;
        }
    }
    false
}

#[test]
fn a_walk_into_a_ladder_goes_up_it_and_off_onto_the_floor_it_leads_to() {
    for (degrees, shaft) in [(4.0, true), (7.0, false), (7.0, true), (10.0, false)] {
        let (_, world) = scene(degrees, shaft);
        for (aside, turn) in [(0.0, 0.0), (0.5, 20.0), (-0.5, 35.0), (0.4, -35.0)] {
            let mut bench = climber(&world, if shaft { aside / 4.0 } else { aside * 2.0 });
            bench.script.walk = ScriptWalk::Routed;
            bench.hold(&[Act::Forward]);
            // To its foot first, so that a turned one doesn't pass beside it.
            assert!(run(&mut bench, 5, |feet| feet.y > 1.0), "{degrees} {shaft}");
            bench.script.faces = Some(east(turn));
            let up = run(&mut bench, 60, |feet| feet.y > TOP - 0.1);
            let feet = bench.origin() - Vec3::Y * 3.0;
            assert!(up, "{degrees} {shaft} {aside} {turn}: {feet}");
        }
    }
}

#[test]
fn a_climb_goes_on_at_one_rate_however_long_the_frames_are() {
    // All alike, as a steady frame rate makes them: at some of these lengths a
    // step ends touching the ladder to the last bit.
    let (_, world) = scene(4.0, false);
    for micros in [2_000, 4_000, 7_990, 8_000, 8_333, 33_333] {
        let frame = Duration::from_micros(micros);
        let mut bench = climber(&world, 0.0);
        bench.script.walk = ScriptWalk::Routed;
        bench.hold(&[Act::Forward]);
        assert!(run_by(&mut bench, frame, 20, |feet| feet.y > 2.0));
        let from = bench.now;
        assert!(
            run_by(&mut bench, frame, 40, |feet| feet.y > 15.0),
            "{micros}"
        );
        let rate = 13.0 / (bench.now - from).as_secs_f32();
        assert!((rate - 0.4155).abs() < 0.01, "{micros}: {rate}");
    }
}

#[test]
fn a_script_s_walk_takes_a_ladder_for_a_footing_however_long_the_climb() {
    let (_, world) = scene(4.0, true);
    // Onto it with a short fall, which a ladder brakes and never quite ends.
    let mut bench = Bench::new(world, Vec3::new(FOOT - 1.0, 9.0, 0.0), east(0.0));
    bench.controls.vertical.airborne = Some(AirborneController::default());
    bench.controls.granted.speed = Some(13.6);
    bench.script.walk = ScriptWalk::Routed;
    bench.script.drops = Some((std::sync::Arc::default(), false));
    bench.hold(&[Act::Forward]);
    let up = run(&mut bench, 60, |feet| feet.y > TOP);
    let refused = bench.controls.sample.script_drop_refused.take();
    assert!(up && refused.is_none(), "{refused:?} at {}", bench.origin());
}

#[test]
fn a_ladder_brakes_whoever_falls_against_it_by_the_same_share_each_step() {
    let (_, world) = scene(7.0, false);
    let mut bench = Bench::new(world, Vec3::new(6.9, 40.0, 0.0), east(0.0));
    bench.controls.vertical.airborne = Some(AirborneController::default());
    bench.script.walk = ScriptWalk::Routed;
    bench.hold(&[Act::Forward]);
    let frame = Duration::from_millis(100);
    let mut fall = || {
        run_by(&mut bench, frame, 1, |_| true);
        let body = bench.controls.vertical.airborne.as_ref();
        body.map(AirborneController::velocity).unwrap()
    };
    let free = (0..5).map(|_| fall()).last().unwrap();
    assert!(free < -60.0, "{free}");
    // It takes hold in the next one.
    // Six of the program's frames, which brake by the same share each.
    let kept = 0.625_f32.powi(6);
    let (first, second) = (fall(), fall());
    assert!((second / first - kept).abs() < 0.001, "{first} {second}");
}

#[test]
fn only_the_body_that_slides_up_a_ladder_is_led_over_one() {
    let (_, world) = scene(7.0, false);
    let bench = climber(&world, 0.0);
    let led = |client| crate::ledges(client, &bench.online.world, &bench.body, 0.0).ladders;
    assert!(led(InstalledClient::Titanium));
    assert!(!led(InstalledClient::EqMac));
}

#[test]
fn who_stops_on_a_ladder_stays_and_who_backs_off_it_falls_from_there() {
    let peak = |bench: &Bench| {
        let body = bench.controls.vertical.airborne.as_ref();
        body.and_then(AirborneController::peak)
    };
    // Where they turn about, the shaft's sides stop them for a frame or two.
    // That is no place to duck in, however it falls out to the last bit.
    for (degrees, aside, micros, up) in [
        (7.0, 0.0, 16_667, 12.0),
        (4.0, 0.0, 16_667, 9.3),
        (7.01, 0.01, 16_667, 9.3),
        (10.0, 0.0, 16_666, 12.0),
    ] {
        let (_, world) = scene(degrees, true);
        let frame = Duration::from_micros(micros);
        let mut bench = climber(&world, aside);
        bench.script.walk = ScriptWalk::Routed;
        bench.hold(&[Act::Forward]);
        assert!(run_by(&mut bench, frame, 40, |feet| feet.y > up));
        bench.release();
        run_by(&mut bench, frame, 1, |_| false);
        let hangs = bench.origin();
        assert!(!run_by(&mut bench, frame, 5, |feet| {
            (feet.y + 3.0 - hangs.y).abs() > 0.05
        }));
        assert_eq!(peak(&bench), None, "it falls");
        // Away from it.
        bench.script.faces = Some(east(180.0));
        bench.hold(&[Act::Forward]);
        let falls = |feet: Vec3| feet.y + 3.0 < hangs.y - 1.0;
        assert!(run_by(&mut bench, frame, 2, falls), "{degrees}");
        let from = peak(&bench).unwrap() + 3.0;
        assert!((from - hangs.y).abs() < 0.5, "{from} from {}", hangs.y);
        assert!(run_by(&mut bench, frame, 5, |feet| feet.y < 0.1));
        assert_eq!(bench.online.world.posture(PLAYER), None, "{degrees}");
    }
}

#[test]
fn a_walk_along_a_route_gets_off_a_ladder_into_a_hall_too_low_to_stand_in() {
    // The body needs 6.5 to walk in upright. Where there is just less it is
    // refused the hall, and where its head is in the way it is stopped under
    // the hall's floor, on the ladder.
    for room in [6.4, 6.0] {
        for turn in [30.0, -30.0] {
            let (_, world) = scene_under(5.0, false, Some(room), 0.5);
            let mut bench = climber(&world, 0.0);
            bench.script.walk = ScriptWalk::Routed;
            bench.hold(&[Act::Forward]);
            assert!(run(&mut bench, 60, |feet| feet.y > TOP - 1.0), "{room}");
            // Up to where the way is shut, and then past the ladder.
            run(&mut bench, 4, |_| false);
            bench.script.faces = Some(east(turn));
            let off = run(&mut bench, 20, |feet| feet.x > 15.0);
            let feet = bench.origin() - Vec3::Y * 3.0;
            assert!(off && (feet.y - TOP).abs() < 0.1, "{room} {turn}: {feet}");
            let posture = bench.online.world.posture(PLAYER);
            assert_eq!(posture, Some(PostureState::Ducking), "{room} {turn}");
        }
    }
}

#[test]
fn a_routed_walk_goes_up_a_ladder_that_the_map_knows() {
    let ladders = Ledges {
        ladders: true,
        ..Ledges::default()
    };
    let (low, high) = (Vec3::new(-30.0, 0.0, 9.0), Vec3::new(30.0, TOP, -8.0));
    for (degrees, shaft) in [(4.0, true), (7.0, false), (10.0, true)] {
        let (ground, world) = scene(degrees, shaft);
        let end = routed(world.clone(), mapped(&ground, &world), low, high).unwrap();
        assert!((end.y - TOP).abs() < 0.1, "{degrees} {shaft}: {end}");
    }
    // One that leans over who comes to it leads nobody up.
    let (ground, world) = scene(-7.0, false);
    routed(world.clone(), mapped(&ground, &world), low, high).unwrap_err();
    // Nor does the map take one with a gap behind it that nobody crosses at a
    // walk, though a slower fall would, or a run.
    for lean in [6.9, 7.0, 7.1] {
        let up = |gap: f32| {
            let (ground, world) = scene_under(lean, false, None, gap);
            let map = mapped(&ground, &world);
            let [low, high] = [low, high].map(|at| map.locate(at).unwrap().0);
            map.reaches(low, high, ladders)
        };
        assert!(up(1.0) && !up(3.75) && !up(4.75), "{lean}");
    }
}

#[test]
fn a_route_that_starts_partway_up_a_ladder_goes_on_up_it() {
    for (degrees, shaft) in [(4.0, true), (7.0, false)] {
        let (ground, world) = scene(degrees, shaft);
        for height in [3.0, 12.0, 21.0] {
            let mut bench = climber(&world, 0.0);
            bench.hold(&[Act::Forward]);
            assert!(run(&mut bench, 60, |feet| feet.y > height));
            let feet = bench.origin() - Vec3::Y * bench.body.feet_offset;
            let map = mapped(&ground, &world);
            let end = routed(world.clone(), map, feet, Vec3::new(30.0, TOP, -8.0)).unwrap();
            assert!((end.y - TOP).abs() < 0.1, "{degrees} {height}: {end}");
        }
    }
}

#[test]
fn a_floor_with_room_for_the_short_alone_leaves_the_tall_the_one_beside_it() {
    let brink = FOOT + TOP * 5.0_f32.to_radians().tan() + 0.5;
    // A beam over the landing, and one over where the ladder is nearest.
    for (near, far, floor) in [(brink + 1.2, brink + 12.0, TOP), (2.0, 3.6, 0.0)] {
        leads_every_size(near, far, floor + 4.8);
    }
}

/// Whether the ladder leads each size of walker up past a beam this high.
fn leads_every_size(near: f32, far: f32, up: f32) {
    let at = |x: f32, z: f32| Vec3::new(x, up, z);
    let beam = face(at(near, -1.2), at(far, -1.2), at(far, 1.2), at(near, 1.2));
    let (ground, world) = scene_with(5.0, false, None, 0.5, &beam);
    let settings = Settings {
        steps_over: 1.9,
        room: [4.1, 5.35, 7.225],
        ..Settings::sized([4.0, 6.0, 9.0])
    };
    let map = NavMesh::build_in(&ground, Some(&world), &settings, 2, &AtomicBool::new(false));
    let map = map.unwrap().0;
    let ladders = Ledges {
        ladders: true,
        ..Ledges::default()
    };
    for size in 0..3 {
        let map = map.for_size(size);
        let on = |x, y| map.locate(Vec3::new(x, y, 8.0)).unwrap().0;
        assert!(
            map.reaches(on(-30.0, 0.0), on(30.0, TOP), ladders),
            "{up} {size}"
        );
    }
}
