//! Every way a player walks, frame by frame, against the program's own step
//! worked out here from its numbers. The session's guard judges each sample.
use super::handover::{Play, over_water};
use super::physics::stretch;
use super::*;
use crate::{Look, Pointer};
use eq_client_core::movement::physics::Physics;
use glam::Vec2;

/// The program's base speeds (0x4a2b5b).
const RUN: f64 = 0.7;
const WALK: f64 = 0.46;
/// Units a second for each 1 of its velocity, which it counts in 0.02 units a
/// millisecond.
const SCALE: f64 = 20.0;

/// The program's step (0x4bfe0f): what is left of the last velocity, the
/// input, and with no forward input the end of a drift.
#[derive(Clone, Copy, Debug)]
struct Program {
    /// To the east and the south, as the scene has them.
    velocity: [f64; 2],
    place: [f64; 2],
}

impl Program {
    /// One frame that faces this way, in 512ths of a turn, with this speed
    /// ahead and this to the right.
    fn step(&mut self, facing: f32, (ahead, right): (f64, f64), seconds: f64) {
        let radians = eq_client_core::render_heading(facing);
        let (sin, cos) = f64::from(radians).sin_cos();
        let push = [ahead * sin - right * cos, ahead * cos + right * sin];
        for ((velocity, place), push) in self.velocity.iter_mut().zip(&mut self.place).zip(push) {
            *velocity = *velocity * 0.625 + push * 0.8;
            if ahead == 0.0 && velocity.abs() < 0.01 {
                *velocity = 0.0;
            }
            *place += *velocity * SCALE * seconds;
        }
    }
}

/// What the keys lead to, ahead and to the right. A frame that turns the
/// player takes no sidestep with the rest.
fn led(acts: &[Act], walking: bool, turned: bool) -> (f64, f64) {
    let held = |act| acts.contains(&act);
    let speed = if walking { WALK } else { RUN };
    // Back and the right strafe key win.
    let ahead = if held(Act::Back) {
        -WALK
    } else if held(Act::Forward) {
        speed
    } else {
        0.0
    };
    let right = if held(Act::StrafeRight) {
        speed
    } else if held(Act::StrafeLeft) {
        -speed
    } else {
        0.0
    };
    match (ahead == 0.0, turned) {
        (true, _) => (0.0, right),
        (false, false) => (ahead, right * 0.5),
        (false, true) => (ahead, 0.0),
    }
}

/// How the player turns while they go.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Turning {
    Never,
    /// A turn key down for every other tenth of a second.
    Keys,
    /// The mouse, on some frames.
    Mouse,
}

/// Level ground far beyond any of these ways.
fn plain() -> CollisionWorld {
    let far = 4000.0;
    CollisionWorld::new(vec![
        [[-far, 10.0, -far], [-far, 10.0, far], [far, 10.0, far]],
        [[-far, 10.0, -far], [far, 10.0, far], [far, 10.0, -far]],
    ])
    .unwrap()
    .with_liquids(super::surface::Water)
}

const F: Act = Act::Forward;
const B: Act = Act::Back;
const L: Act = Act::StrafeLeft;
const R: Act = Act::StrafeRight;

/// The keys held for a time each: every movement from rest and out of each
/// other one, a change of side, and keys held against each other.
const WAYS: [&[Act]; 34] = [
    &[F],
    &[],
    &[B],
    &[],
    &[L],
    &[],
    &[R],
    &[],
    &[F, L],
    &[],
    &[B, R],
    &[],
    &[F],
    &[F, L],
    &[F, R],
    &[F],
    &[B],
    &[B, L],
    &[B, R],
    &[B],
    &[F],
    &[L],
    &[R],
    &[L],
    &[F, L],
    &[R],
    &[B, R],
    &[L],
    &[F, B],
    &[L, R],
    &[F, B, L, R],
    &[F, L, R],
    &[F, B, L],
    &[],
];

/// Goes these ways and holds every frame to the program's.
fn follow(frames: u32, turning: Turning, walks: impl Fn(usize) -> bool) {
    let mut play = Play::new(plain(), 13.0, 16, 0);
    play.frame = Duration::from_secs(1) / frames;
    let seconds = play.frame.as_secs_f64();
    let start = play.bench.controls.ground.current.unwrap();
    let mut program = Program {
        velocity: [0.0; 2],
        place: [start.drawn.translation.x, start.drawn.translation.z].map(f64::from),
    };
    let (mut facing, mut walking, mut mouse) = (start.facing, false, start.facing);
    let mut count = 0;
    for (way, acts) in WAYS.iter().enumerate() {
        for frame in 0..frames.div_ceil(4) {
            let toggles = frame == 0 && walks(way) != walking;
            walking ^= toggles;
            let turns = turning == Turning::Keys && count / frames.div_ceil(10) % 2 == 1;
            let mut keys = acts.to_vec();
            keys.extend(toggles.then_some(Act::Walk));
            keys.extend(turns.then_some(Act::TurnRight));
            play.hold(&keys);
            if turning == Turning::Mouse {
                play.bench.look = Some(Look {
                    held: true,
                    left: false,
                });
                let moves = count % 5 < 2;
                if moves {
                    mouse = (mouse + 3.0).rem_euclid(512.0);
                }
                play.bench.aim = Some(Pointer {
                    heading: moves.then_some(mouse),
                    ..Pointer::default()
                });
            }
            play.frames(1);
            count += 1;
            let note = format!("{frames} a second, {turning:?}, way {way} {acts:?}, frame {frame}");
            assert_eq!(play.physics(), Some(Physics::Ground), "{note}");
            let shown = play.bench.controls.ground.current.unwrap();
            let turned = crate::arc(facing, shown.facing) != 0.0;
            facing = shown.facing;
            if turning == Turning::Mouse {
                assert!(crate::arc(facing, mouse).abs() < 0.001, "{note}");
            }
            program.step(facing, led(acts, walking, turned || turns), seconds);
            let velocity = shown.motion.velocity();
            let place = shown.drawn.translation;
            let off = |ours: [f32; 2], theirs: [f64; 2]| {
                (f64::from(ours[0]) - theirs[0]).hypot(f64::from(ours[1]) - theirs[1])
            };
            assert!(
                off(
                    [velocity.x, velocity.z],
                    program.velocity.map(|v| v * SCALE)
                ) < 0.001,
                "{note}: {velocity} {program:?}"
            );
            assert!(
                off([place.x, place.z], program.place) < 0.01,
                "{note}: {place} {program:?}"
            );
        }
    }
    play.settled(&format!("{frames} a second, {turning:?}"));
}

#[test]
fn every_way_goes_as_the_programs_step_does() {
    for frames in [30, 60, 144] {
        for turning in [Turning::Never, Turning::Keys, Turning::Mouse] {
            // At a run, at a walk, and changing between them.
            follow(frames, turning, |_| false);
            follow(frames, turning, |_| true);
            follow(frames, turning, |way| way % 3 == 1);
        }
    }
}

#[test]
fn autorun_goes_straight_on_through_a_turn_with_a_strafe_held() {
    let mut play = Play::new(plain(), 13.0, 16, 0);
    play.bench.controls.set_autorun(true);
    for (acts, sideways) in [
        (&[R][..], true),
        (&[R, Act::TurnRight], false),
        (&[R], true),
    ] {
        play.hold(acts).frames(40);
        let frame = play.bench.controls.ground.current.unwrap();
        let yaw = eq_client_core::render_heading(frame.facing);
        let ahead = Vec3::new(yaw.sin(), 0.0, yaw.cos());
        let right = frame.motion.velocity().dot(ahead.cross(Vec3::Y));
        let along = frame.motion.velocity().dot(ahead);
        assert!((25.0..30.0).contains(&along), "{acts:?} {along}");
        assert_eq!(right > 10.0, sideways, "{acts:?} {right}");
    }
    play.bench.controls.set_autorun(false);
    play.settled("autorun");
}

/// Every way to go, with what it leads to at a run: a direction and a pace.
const DIRECTIONS: [&[Act]; 8] = [&[F], &[F, R], &[R], &[B, R], &[B], &[B, L], &[L], &[F, L]];

/// A player 10 units up who goes this way along [`stretch`], facing whatever
/// way takes them there.
///
/// [`stretch`]: super::physics::stretch
fn along(collision: CollisionWorld, acts: &[Act]) -> Play {
    let mut play = Play::new(collision, 13.0, 16, 0);
    let (ahead, right) = led(acts, false, false);
    #[allow(clippy::cast_possible_truncation, reason = "an angle under a turn")]
    let sideways = right.atan2(ahead) as f32;
    let facing = eq_client_core::render_heading(384.0) + sideways;
    play.bench.look = Some(Look {
        held: true,
        left: false,
    });
    play.bench.aim = Some(Pointer {
        heading: Some(eq_client_core::world_heading(facing)),
        ..Pointer::default()
    });
    play.frames(20);
    play.bench.aim = None;
    play
}

/// Goes this way for this many milliseconds and gives how far the player
/// came at each frame, how high, and whether by ground frames alone.
fn travel(collision: CollisionWorld, acts: &[Act], millis: u64) -> (Vec<Vec2>, bool) {
    let forward = Vec3::from_array(eq_client_core::render_vector([-1.0, 0.0, 0.0]));
    let mut play = along(collision, acts);
    play.hold(acts);
    let (mut way, mut ground) = (Vec::new(), true);
    for _ in 0..millis / 16 {
        play.frames(1);
        let at = play.bench.drawn.translation;
        assert!(at.cross(forward).y.abs() < 0.05, "{acts:?} {at}");
        way.push(Vec2::new(at.dot(forward), at.y - 3.0));
        ground &= play.physics() == Some(Physics::Ground);
    }
    play.settled(&format!("{acts:?}"));
    (way, ground)
}

/// Ground whose height at a distance ahead this gives, in pieces of 1 unit.
fn profile(height: impl Fn(f32) -> f32) -> Vec<[[f32; 3]; 3]> {
    (-20_i16..200)
        .map(f32::from)
        .flat_map(|near| {
            let far = stretch(near, near + 1.0, 0.0);
            far.into_iter().map(|face| {
                face.map(|[x, _, z]| {
                    let ahead = Vec3::from_array(eq_client_core::render_vector([-1.0, 0.0, 0.0]))
                        .dot(Vec3::new(x, 0.0, z));
                    [x, height(ahead), z]
                })
            })
        })
        .collect()
}

#[test]
fn slopes_are_the_same_whichever_way_the_player_goes() {
    // Down as far as stays over the lake.
    for (rise, acts) in [-0.25, -0.05, 0.5]
        .into_iter()
        .flat_map(|rise| DIRECTIONS.map(|acts| (rise, acts)))
    {
        let height = |ahead: f32| 10.0 + rise * (ahead - 5.0).max(0.0);
        let bare = over_water(profile(height));
        for body in [bare.clone(), crate::bench::rest::with_body(bare)] {
            let (way, ground) = travel(body, acts, 1000);
            assert!(ground, "{rise} {acts:?}");
            let last = way.last().unwrap();
            let pace = led(acts, false, false);
            let pace = pace.0.hypot(pace.1) * SCALE * 0.8 / 0.375;
            assert!(f64::from(last.x) > 0.85 * pace, "{rise} {acts:?} {last}");
            assert!(
                way.iter().all(|at| (at.y - height(at.x)).abs() < 0.5),
                "{rise} {acts:?} {way:?}"
            );
        }
    }
}

#[test]
fn stairs_are_climbed_whichever_way_the_player_goes() {
    let mut stairs = stretch(-20.0, 200.0, 10.0);
    for step in 1..=8_u8 {
        let step = f32::from(step);
        stairs.extend(stretch(5.0 + 2.0 * step, 200.0, 10.0 + step));
    }
    for acts in DIRECTIONS {
        let (way, ground) = travel(over_water(stairs.clone()), acts, 1800);
        let last = way.last().unwrap();
        assert!(ground, "{acts:?}");
        assert!((last.y - 18.0).abs() < 0.01, "{acts:?} {last}");
        assert!(way.windows(2).all(|pair| pair[1].y >= pair[0].y - 0.01));
    }
}

#[test]
fn a_wall_stops_the_player_whichever_way_they_go() {
    let across = Vec3::from_array(eq_client_core::render_vector([-1.0, 0.0, 0.0]));
    let side = Vec3::Y.cross(across) * 50.0;
    let corner = |side: Vec3, up: f32| (across * 12.0 + side + Vec3::Y * up).to_array();
    let [a, b, c, d] = [
        corner(-side, 0.0),
        corner(side, 0.0),
        corner(side, 40.0),
        corner(-side, 40.0),
    ];
    let mut room = stretch(-20.0, 200.0, 10.0);
    room.extend([[a, b, c], [a, c, d], [a, c, b], [a, d, c]]);
    let stops = |acts| {
        let (way, ground) = travel(over_water(room.clone()), acts, 1500);
        assert!(ground, "{acts:?}");
        let farthest = way.iter().map(|at| at.x).fold(0.0, f32::max);
        assert!((10.0..12.0).contains(&farthest), "{acts:?} {farthest}");
        farthest
    };
    let running = stops(&[F]);
    for acts in DIRECTIONS {
        let stopped = stops(acts);
        assert!(
            (stopped - running).abs() < 0.1,
            "{acts:?} {stopped} {running}"
        );
    }
}
