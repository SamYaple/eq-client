//! Every way a player walks, frame by frame, against the program's own step
//! worked out here from its numbers. The session's guard judges each sample.
use super::handover::{Play, over_water};
use super::physics::stretch;
use super::*;
use crate::{Look, Pointer, pose::Forward};
use eq_client_core::movement::physics::Physics;
use eq_client_core::movement::{Liquid, Liquids};
use eq_network_game::movement::MovementOptions;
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

/// What the keys lead to, ahead and to the right. The program drops the
/// sidestep of a frame that turns the player as they go ahead or back; this
/// client keeps it.
/// Ducked they go half a walk ahead and back, and half as fast aside alone
/// (0x4a1d74).
fn led(acts: &[Act], (walking, ducked): (bool, bool)) -> (f64, f64) {
    let held = |act| acts.contains(&act);
    let speed = if walking { WALK } else { RUN };
    let half = if ducked { 0.5 } else { 1.0 };
    // Back and the right strafe key win.
    let ahead = if held(Act::Back) {
        -WALK * half
    } else if held(Act::Forward) {
        if ducked { WALK * half } else { speed }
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
    if ahead == 0.0 {
        (0.0, right * half)
    } else {
        (ahead, right * 0.5)
    }
}

/// The forward input the player is drawn by: the strafe is none.
fn forward(acts: &[Act], walking: bool) -> Forward {
    if acts.contains(&Act::Back) {
        Forward::Back
    } else if !acts.contains(&Act::Forward) {
        Forward::None
    } else if walking {
        Forward::Walk
    } else {
        Forward::Run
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
fn follow(frames: u32, turning: Turning, ducked: bool, walks: impl Fn(usize) -> bool) {
    let mut play = Play::new(plain(), 13.0, 16, 0);
    play.frame = Duration::from_secs(1) / frames;
    if ducked {
        play.duck(true);
        play.frames(1);
    }
    let seconds = play.frame.as_secs_f64();
    let start = play.bench.controls.ground.current.unwrap();
    let mut program = Program {
        velocity: [0.0; 2],
        place: [start.drawn.translation.x, start.drawn.translation.z].map(f64::from),
    };
    let (mut walking, mut mouse) = (false, start.facing);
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
            let note = format!(
                "{frames} a second, {turning:?}, ducked {ducked}, way {way} {acts:?}, frame {frame}"
            );
            assert_eq!(play.physics(), Some(Physics::Ground), "{note}");
            let shown = play.bench.controls.ground.current.unwrap();
            let facing = shown.facing;
            if turning == Turning::Mouse {
                assert!(crate::arc(facing, mouse).abs() < 0.001, "{note}");
            }
            program.step(facing, led(acts, (walking, ducked)), seconds);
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
            assert_eq!(shown.pose.forward, forward(acts, walking), "{note}");
        }
    }
    play.settled(&format!("{frames} a second, {turning:?}"));
}

#[test]
fn every_way_goes_as_the_programs_step_does() {
    for frames in [30, 60, 144] {
        for turning in [Turning::Never, Turning::Keys, Turning::Mouse] {
            // At a run, at a walk, and changing between them.
            for ducked in [false, true] {
                follow(frames, turning, ducked, |_| false);
                follow(frames, turning, ducked, |_| true);
                follow(frames, turning, ducked, |way| way % 3 == 1);
            }
        }
    }
}

/// How far ahead and to the right the player is drawn going while they turn
/// this way for 1.2 seconds, by a key or by the mouse, and how far they turn.
fn turned(play: &mut Play, acts: &[Act], by: Turning, to: Act) -> (Vec2, f32) {
    let mut keys = acts.to_vec();
    keys.extend((by == Turning::Keys).then_some(to));
    play.hold(&keys);
    let facing = |drawn: Drawn| drawn.rotation * Vec3::Z;
    let mut shown = play.bench.drawn;
    let ahead = facing(shown);
    let mut mouse = eq_client_core::world_heading(ahead.x.atan2(ahead.z));
    let step = if to == Act::TurnLeft { -1.0 } else { 1.0 } * play.frame.as_secs_f32() * 200.0;
    let (mut way, mut angle) = (Vec2::ZERO, 0.0);
    for _ in 0..1200 / play.frame.as_millis() {
        if by == Turning::Mouse {
            mouse = (mouse + step).rem_euclid(512.0);
            play.bench.look = Some(Look {
                held: true,
                left: false,
            });
            play.bench.aim = Some(Pointer {
                heading: Some(mouse),
                ..Pointer::default()
            });
        }
        play.frames(1);
        let now = play.bench.drawn;
        let moved = now.translation - shown.translation;
        way += Vec2::new(
            moved.dot(facing(now)),
            moved.dot(facing(now).cross(Vec3::Y)),
        );
        angle += facing(shown).angle_between(facing(now));
        shown = now;
    }
    play.bench.look = None;
    play.bench.aim = None;
    (way, angle)
}

/// The original drops the sidestep of a frame that turns a player who goes
/// ahead or back. This client keeps it, for the keys and the mouse, on the
/// ground frames and on the ordinary path, which another run speed takes.
#[test]
fn a_strafe_goes_on_while_the_player_turns() {
    for (boosted, (frame, delay), by) in [false, true].into_iter().flat_map(|boosted| {
        [(7, 0), (16, 50), (33, 100)]
            .into_iter()
            .flat_map(move |pace| [Turning::Keys, Turning::Mouse].map(|by| (boosted, pace, by)))
    }) {
        for (autorun, acts, ahead) in [
            (false, &[R][..], 0.0),
            (false, &[L], 0.0),
            (false, &[F, R], 1.0),
            (false, &[F, L], 1.0),
            (false, &[B, R], -1.0),
            (true, &[L], 1.0),
        ] {
            let note = format!(
                "boosted {boosted}, {frame} ms frames, {delay} ms late, {by:?}, {acts:?}, \
                 autorun {autorun}"
            );
            // The way lags the facing a little, so each turn trades some of
            // the way ahead for the way aside, and the two turns even out.
            let way = [Act::TurnLeft, Act::TurnRight]
                .map(|to| {
                    let mut play = Play::new(plain(), 13.0, frame, delay);
                    if boosted {
                        let boost = eq_client_core::movement::RunSpeedMultiplier::from_percent(120)
                            .unwrap();
                        play.bench.qol.run_speed_multiplier = boost;
                        let options = MovementOptions {
                            run_speed_multiplier: boost,
                            ..MovementOptions::default()
                        };
                        let now = play.bench.now;
                        play.session.set_options(options, now).unwrap();
                    }
                    play.bench.controls.set_autorun(autorun);
                    play.hold(acts)
                        .frames(usize::try_from(600 / frame).unwrap());
                    let (way, angle) = turned(&mut play, acts, by, to);
                    assert!(angle > 2.0, "{note}, {to:?}: turned {angle}");
                    play.bench.controls.set_autorun(false);
                    play.settled(&note);
                    way
                })
                .into_iter()
                .sum::<Vec2>()
                / 2.0;
            let aside = if acts.contains(&R) { way.y } else { -way.y };
            let least = if ahead == 0.0 { 33.0 } else { 16.5 };
            assert!(aside > least, "{note}: {way}");
            assert!(ahead == 0.0 || way.x * ahead > 22.0, "{note}: {way}");
        }
    }
}

/// The path between the ground frames, which a jump starts, says it too.
/// Backing up cancels a jump, so only the frames of the press are off them.
#[test]
fn a_jump_is_drawn_with_the_forward_input_it_goes_by() {
    for acts in DIRECTIONS {
        let mut play = Play::new(plain(), 13.0, 16, 30);
        play.hold(acts).frames(30);
        let mut jump = acts.to_vec();
        jump.push(Act::Jump);
        play.hold(&jump).frames(1);
        play.hold(acts);
        let mut away = 0;
        for frame in 0..60 {
            play.frames(1);
            if play.physics() != Some(Physics::Ground) {
                let drawn = play.bench.controls.drawn_stride().unwrap();
                assert_eq!(drawn.forward, forward(acts, false), "{acts:?} {frame}");
                assert!(drawn.horizontal.length() > 5.0, "{acts:?} {frame}");
                away += 1;
            }
        }
        let jumps = usize::from(!acts.contains(&B));
        assert_eq!(play.jumps, jumps, "{acts:?}");
        assert!(away > 20 * jumps, "{acts:?}: {away}");
        play.settled(&format!("{acts:?}"));
    }
}

/// So does a stroke under water.
#[test]
fn a_stroke_is_drawn_with_the_forward_input_it_goes_by() {
    for acts in DIRECTIONS {
        let sea = over_water(stretch(-600.0, 600.0, -60.0));
        let mut play = Play::new(sea, -30.0, 16, 30);
        play.hold(acts).frames(30);
        for frame in 0..60 {
            play.frames(1);
            assert_eq!(play.physics(), Some(Physics::Swim), "{acts:?} {frame}");
            let drawn = play.bench.controls.drawn_stride().unwrap();
            assert_eq!(drawn.forward, forward(acts, false), "{acts:?} {frame}");
            // The bench's session grants no speed for the backing stroke.
            let goes = drawn.horizontal.length() > 1.0;
            assert_eq!(goes, !acts.contains(&B), "{acts:?} {frame}");
        }
        assert!(play.refused.is_empty(), "{acts:?}: {:?}", play.refused);
    }
}

/// The program asks a jump only for forward input (0x4aca17), so out of a
/// strafe alone it winds up as from rest: ducked, and going on at half the
/// speed until it goes.
#[test]
fn a_jump_out_of_a_strafe_crouches_first() {
    for acts in [&[L][..], &[R]] {
        let mut play = Play::new(plain(), 13.0, 16, 0);
        play.hold(acts).frames(30);
        play.hold(&[acts[0], Act::Jump]).frames(1);
        play.hold(acts);
        let (mut frames, mut from) = (0, Vec3::ZERO);
        while play.jumps == 0 {
            play.frames(1);
            frames += 1;
            assert!(frames < 60, "{acts:?}");
            let at = play.bench.drawn.translation;
            match frames {
                12 => from = at,
                28 => {
                    let speed = (at - from).length() / 0.256;
                    assert!((13.0..15.5).contains(&speed), "{acts:?} {speed}");
                }
                _ => (),
            }
        }
        // Half a second of it.
        assert!((29..=36).contains(&frames), "{acts:?}: {frames}");
        assert_eq!(play.asked, [Posture::Ducking], "{acts:?}");
        play.frames(80);
        play.settled(&format!("{acts:?}"));
    }
}

/// Up a slope the ground of the next step is over the feet as a jump leaves
/// it, which must not end the jump, with or without a crouch before it.
#[test]
fn a_jump_uphill_goes_up_on_whatever_frame_it_leaves() {
    for (rise, acts) in [0.05_f32, 0.2]
        .into_iter()
        .flat_map(|rise| [&[F][..], &[F, L], &[L], &[R]].map(|acts| (rise, acts)))
    {
        let height = |ahead: f32| 10.0 + rise * ahead.max(0.0);
        let world = crate::bench::rest::with_body(over_water(profile(height)));
        let uphill = Vec3::from_array(eq_client_core::render_vector([-1.0, 0.0, 0.0]));
        for (frame, ran) in [7, 16]
            .into_iter()
            .flat_map(|frame| [20, 21, 22, 23].map(|ran| (frame, ran)))
        {
            let mut play = along(world.clone(), acts);
            play.frame = Duration::from_millis(frame);
            play.hold(acts).frames(ran);
            play.hold(&[acts, &[Act::Jump]].concat()).frames(1);
            play.hold(acts);
            let mut most = 0.0_f32;
            for _ in 0..1000 / frame {
                play.frames(1);
                let at = play.bench.drawn.translation;
                most = most.max(at.y - 3.0 - height(at.dot(uphill)));
            }
            let note = format!("{rise} {acts:?} in {frame} ms after {ran}");
            assert_eq!(play.jumps, 1, "{note}");
            assert!(most > 2.0, "{note}: {most}");
            play.settled(&note);
        }
    }
}

/// A passage too low to stand in, from 20 to 32 ahead.
fn passage() -> Vec<[[f32; 3]; 3]> {
    let at = |ahead: f32, y: f32, aside: f32| [aside, y, ahead];
    let mut faces = stretch(-60.0, 200.0, 10.0);
    let (near, far, low, high) = (20.0, 32.0, 17.9, 40.0);
    faces.extend([
        [
            at(near, low, -20.0),
            at(near, low, 20.0),
            at(far, low, 20.0),
        ],
        [
            at(near, low, -20.0),
            at(far, low, 20.0),
            at(far, low, -20.0),
        ],
        [
            at(near, low, -20.0),
            at(near, high, 20.0),
            at(near, low, 20.0),
        ],
        [
            at(near, low, -20.0),
            at(near, high, -20.0),
            at(near, high, 20.0),
        ],
    ]);
    faces
}

/// A player with the body of a live one on this ground, at 10.
fn titanium(faces: Vec<[[f32; 3]; 3]>) -> Play {
    let mut play = Play::new(titanium_ground(faces), 13.75, 16, 0);
    play.bench.body = TITANIUM_BODY;
    play
}

const TITANIUM_BODY: PlayerBody = PlayerBody {
    feet_offset: 3.75,
    height: 6.677_319_5,
    size: 6.0,
};

/// The same player as they zone in with their origin at this height: the
/// session grants them their first speed here.
fn zoned_in(faces: Vec<[[f32; 3]; 3]>, height: f32, timing: (u64, u64)) -> Play {
    let mut bench = Bench::new(titanium_ground(faces), Vec3::Y * height, 384.0);
    bench.body = TITANIUM_BODY;
    bench.controls.granted.speed = None;
    Play::entering(bench, 384.0, timing)
}

fn titanium_ground(faces: Vec<[[f32; 3]; 3]>) -> CollisionWorld {
    use eq_client_core::movement::{BodySphere, HeadroomProbe};
    let radius = 1.78;
    CollisionWorld::new(faces)
        .unwrap()
        .with_liquids(super::surface::Water)
        .with_titanium_walking(3.75)
        .with_body_sphere(BodySphere::new(radius, 3.75, 1.9))
        .with_body_room(
            HeadroomProbe {
                floor_radius: 0.375,
                ceiling_radius: radius,
                floor_bias: 0.001,
                floor_offset: 0.0,
                retreat: 0.001,
                permits_missing_floor: false,
                permits_missing_ceiling: true,
            },
            7.5,
            0.5,
        )
}

/// A wall that a placement left the body over pushes it off, and a slow
/// player is pushed by more than they walk. The session lets no frame go
/// further than its speed.
#[test]
fn a_push_off_a_wall_goes_no_faster_than_the_player() {
    for aside in [-1.5_f32, -1.0, -0.5, 0.5, 1.0, 1.5] {
        let at = |ahead: f32, y: f32| [aside, y, ahead];
        // Panels in two halves: the edge between them is what pushes.
        for turned in [false, true] {
            let mut faces = stretch(-60.0, 200.0, 10.0);
            for near in [-30.0, -20.0, -10.0, 0.0, 10.0, 20.0] {
                let far = near + 10.0;
                let [a, b, c, d] = [at(near, 11.0), at(far, 11.0), at(far, 37.0), at(near, 37.0)];
                faces.extend(if turned {
                    [[a, c, b], [a, d, c]]
                } else {
                    [[a, b, c], [a, c, d]]
                });
            }
            for (acts, factor) in [&[][..], &[F], &[B], &[L], &[R]]
                .into_iter()
                .flat_map(|acts| [0.1_f32, 0.3].map(|factor| (acts, factor)))
            {
                let note = format!("{aside} aside, {acts:?} at {factor} times the speed");
                let mut play = titanium(faces.clone());
                play.regrant(factor);
                play.frames(20);
                play.hold(acts);
                for _ in 0..120 {
                    let from = play.bench.drawn.translation;
                    play.frames(1);
                    let went = (play.bench.drawn.translation - from).with_y(0.0).length();
                    if let Some(frame) = play.bench.controls.ground.current {
                        let speed = frame.motion.velocity().length();
                        assert!(went <= speed * 0.016 + 0.001, "{note}: {went} {speed}");
                    }
                }
                play.settled(&note);
            }
        }
    }
}

/// The client's own duck goes under a low ceiling on the ground frames and
/// ends on them where there is room, with the key held throughout.
#[test]
fn a_duck_the_client_took_itself_ends_where_there_is_room() {
    let mut play = titanium(passage());
    play.bench.auto.duck = true;
    play.hold(&[F]);
    let ahead = |play: &Play| play.bench.drawn.translation.with_y(0.0).length();
    let (mut crawled, mut frames) = (0, 0);
    while play.asked.len() < 2 {
        play.frames(1);
        frames += 1;
        assert!(
            frames < 1200,
            "{:?} at {}",
            play.asked,
            play.bench.drawn.translation
        );
        if play.asked == [Posture::Ducking] && play.physics() == Some(Physics::Ground) {
            crawled += 1;
        }
    }
    assert_eq!(play.asked, [Posture::Ducking, Posture::Standing]);
    assert!(ahead(&play) > 32.0, "{}", ahead(&play));
    assert!(crawled > 60, "{crawled}");
    play.frames(60);
    assert_eq!(play.physics(), Some(Physics::Ground));
    assert_eq!(play.asked.len(), 2);
    play.settled("beyond the passage");
}

/// Every way to go, with what it leads to at a run: a direction and a pace.
const DIRECTIONS: [&[Act]; 8] = [&[F], &[F, R], &[R], &[B, R], &[B], &[B, L], &[L], &[F, L]];

/// A player 10 units up who goes this way along [`stretch`], facing whatever
/// way takes them there.
///
/// [`stretch`]: super::physics::stretch
fn along(collision: CollisionWorld, acts: &[Act]) -> Play {
    let mut play = Play::new(collision, 13.0, 16, 0);
    let (ahead, right) = led(acts, (false, false));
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
            let pace = led(acts, (false, false));
            let pace = pace.0.hypot(pace.1) * SCALE * 0.8 / 0.375;
            assert!(f64::from(last.x) > 0.85 * pace, "{rise} {acts:?} {last}");
            assert!(
                way.iter().all(|at| (at.y - height(at.x)).abs() < 0.5),
                "{rise} {acts:?} {way:?}"
            );
        }
    }
}

/// The stairs' height at a distance ahead: eight steps up, 2 units deep.
fn step_height(ahead: f32) -> f32 {
    10.0 + ((ahead - 5.0) / 2.0).floor().clamp(0.0, 8.0)
}

/// A zone file's regions about the stairs: the space inside them is in none.
struct Hollow;

impl Liquids for Hollow {
    fn liquid_at(&self, _: Vec3) -> Option<Liquid> {
        None
    }
    fn region_known(&self, point: Vec3) -> bool {
        let forward = Vec3::from_array(eq_client_core::render_vector([-1.0, 0.0, 0.0]));
        point.y > step_height(point.dot(forward))
    }
    fn segment_known(&self, from: Vec3, to: Vec3) -> bool {
        (0..=32_u8).all(|part| self.region_known(from.lerp(to, f32::from(part) / 32.0)))
    }
    fn passes_through(&self, _: Vec3, _: Vec3, _: Liquid) -> bool {
        false
    }
    fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn Liquids>> {
        None
    }
}

/// The stairs of [`step_height`].
fn staircase() -> Vec<[[f32; 3]; 3]> {
    let mut stairs = stretch(-20.0, 200.0, 10.0);
    for step in 1..=8_u8 {
        let step = f32::from(step);
        stairs.extend(stretch(5.0 + 2.0 * step, 200.0, 10.0 + step));
    }
    stairs
}

#[test]
fn stairs_are_climbed_whichever_way_the_player_goes() {
    let stairs = staircase();
    // Over a lake, in a zone that marks no water, and with regions that know
    // nothing of the inside of a step, which the way up cuts through.
    let dry = CollisionWorld::new(stairs.clone()).unwrap();
    let hollow = dry.clone().with_liquids(Hollow);
    for (zone, world) in [
        ("lake", over_water(stairs)),
        ("dry", dry),
        ("hollow", hollow),
    ] {
        for (body, world) in [
            ("bare", world.clone()),
            ("whole", crate::bench::rest::with_body(world)),
        ] {
            for acts in DIRECTIONS {
                let (way, ground) = travel(world.clone(), acts, 1800);
                let last = way.last().unwrap();
                assert!(ground, "{zone} {body} {acts:?}");
                assert!(
                    (last.y - 18.0).abs() < 0.01,
                    "{zone} {body} {acts:?} {last}"
                );
                assert!(way.windows(2).all(|pair| pair[1].y >= pair[0].y - 0.01));
            }
        }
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

/// Below four frames a second a frame told at the next one is too old for
/// the session. The player still goes on, by what the program makes of so
/// long a frame, and no frame goes further than that.
#[test]
fn a_player_at_two_frames_a_second_walks_on() {
    use eq_client_core::movement::FRAME_CAP;
    let run = 30.0;
    for acts in DIRECTIONS {
        for frame in [130, 200, 249, 260, 500, 1000, 3000] {
            for delay in [5, 100] {
                let note = format!("{acts:?}, {frame} ms frames, {delay} ms late");
                let mut play = Play::new(plain(), 13.0, frame, delay);
                play.hold(acts).frames(12);
                let mut each = |frames| {
                    let from = play.bench.drawn.translation;
                    play.frames(frames);
                    play.bench.drawn.translation.distance(from)
                };
                let steady = each(1);
                let most = run * 1.2 * FRAME_CAP.as_secs_f32();
                assert!((0.5..most).contains(&steady), "{note}: {steady}");
                assert!((each(10) - steady * 10.0).abs() < 0.1, "{note}");
                assert!(play.refused.is_empty(), "{note}: {:?}", play.refused);
            }
        }
    }
}

/// A frame may last a second or more among short ones, as where the next
/// zone or its map is read. The session has had the one before it by then,
/// and gives no answer to one it had too soon after the last it took.
#[test]
fn a_long_frame_neither_holds_a_player_nor_puts_them_back() {
    for (short, count, long, longs) in [
        (16, 1, 600, 1),
        (16, 3, 260, 1),
        (16, 30, 600, 1),
        (16, 30, 3000, 1),
        (16, 31, 500, 3),
        (16, 32, 500, 3),
        (100, 1, 260, 1),
    ] {
        for delay in [0, 40, 120] {
            let note = format!("{count} of {short} ms, then {longs} of {long} ms, {delay} ms late");
            let mut play = Play::new(plain(), 13.0, short, delay);
            let start = play.bench.drawn.translation;
            play.hold(&[F]).frames(60);
            let ahead = (play.bench.drawn.translation - start).normalize();
            for _ in 0..10 {
                for (frame, count) in [(long, longs), (short, count)] {
                    play.frame = Duration::from_millis(frame);
                    for _ in 0..count {
                        let from = play.bench.drawn.translation;
                        play.frames(1);
                        let gone = (play.bench.drawn.translation - from).dot(ahead);
                        let whole = u16::try_from(frame.min(150)).unwrap();
                        let whole = f32::from(whole) * 0.001 * 30.0;
                        let whole = whole * 0.9..whole * 1.1;
                        assert!(whole.contains(&gone), "{note}: {gone}");
                    }
                }
            }
            assert!(play.refused.is_empty(), "{note}: {:?}", play.refused);
        }
    }
}

/// Where the session's answers are too late the player pauses, which is told
/// as soon as any other frame. A long frame after it does not put them back.
#[test]
fn a_pause_before_a_long_frame_does_not_put_the_player_back() {
    for delay in [260, 300, 400] {
        let mut play = Play::new(plain(), 13.0, 16, delay);
        let start = play.bench.drawn.translation;
        play.hold(&[F]).frames(60);
        let ahead = (play.bench.drawn.translation - start).normalize();
        for turn in 0..40 {
            for (frame, count) in [(500, 3), (16, 10 + turn)] {
                play.frame = Duration::from_millis(frame);
                for _ in 0..count {
                    let from = play.bench.drawn.translation;
                    play.frames(1);
                    let gone = (play.bench.drawn.translation - from).dot(ahead);
                    assert!(gone > -0.001, "{delay} ms late, turn {turn}: {gone}");
                }
            }
        }
        assert!(play.refused.is_empty(), "{delay}: {:?}", play.refused);
    }
}

/// Frames that turn very long anywhere on a stair do not hold the player there.
#[test]
fn a_stair_is_climbed_where_the_frames_turn_long() {
    let world = crate::bench::rest::with_body(over_water(staircase()));
    for delay in [0, 120] {
        for short in 1..=70 {
            let note = format!("{short} short frames, {delay} ms late");
            let mut play = Play::new(world.clone(), 13.75, 16, delay);
            let start = play.bench.drawn.translation;
            play.hold(&[F]).frames(short);
            play.frame = Duration::from_millis(500);
            for _ in 0..8 {
                let from = play.bench.drawn.translation;
                play.frames(1);
                let gone = play.bench.drawn.translation.distance(from);
                assert!(gone > 2.5, "{note}: {gone}");
            }
            let up = play.bench.drawn.translation.y - start.y;
            assert!((up - 8.0).abs() < 0.01, "{note}: {up}");
            assert!(play.refused.is_empty(), "{note}: {:?}", play.refused);
        }
    }
}

/// Sets the run speed option at the client, and at the session a little after
/// the client's last frame, which it hears of only later.
fn boost(play: &mut Play, percent: u16) {
    let run_speed_multiplier =
        eq_client_core::movement::RunSpeedMultiplier::from_percent(percent).unwrap();
    play.bench.qol.run_speed_multiplier = run_speed_multiplier;
    let options = MovementOptions {
        run_speed_multiplier,
        ..MovementOptions::default()
    };
    let told = play.bench.now + Duration::from_micros(500);
    play.session.set_options(options, told).unwrap();
}

/// The run speed option changes how fast the player runs and nothing else:
/// the same frames move them, so a sidestep down a slope stays whole.
#[test]
fn a_faster_run_keeps_its_sidestep_down_a_slope() {
    for tilt in [0.0_f32, 3.0, 8.0, 15.0] {
        let rise = tilt.to_radians().tan();
        // Down toward smaller x and z, which every way here goes.
        let at = |x: f32, z: f32| [x, 10.0 + rise * (x * 0.6 + z * 0.8), z];
        let [a, b, c, d] = [
            at(-400.0, -400.0),
            at(-400.0, 400.0),
            at(400.0, 400.0),
            at(400.0, -400.0),
        ];
        for (acts, ahead) in [(&[F, R], 1.0), (&[B, L], 0.0), (&[F, L], 1.0)] {
            let [plain, faster] = [100, 140].map(|percent| {
                let mut play = titanium(vec![[a, b, c], [a, c, d]]);
                boost(&mut play, percent);
                play.hold(acts).frames(60);
                let from = play.bench.drawn;
                play.frames(60);
                let gone = play.bench.drawn.translation - from.translation;
                let note = format!("{tilt}, {acts:?}, {percent}");
                assert_eq!(play.physics(), Some(Physics::Ground), "{note}");
                play.settled(&note);
                let front = from.rotation * Vec3::Z;
                Vec2::new(gone.dot(front.cross(Vec3::Y)), gone.dot(front))
            });
            assert!(
                (plain.x - faster.x).abs() < 0.1,
                "{tilt}, {acts:?}: {plain} {faster}"
            );
            let more = 1.0 + 0.4 * ahead;
            assert!(
                (plain.y * more - faster.y).abs() < 0.1,
                "{tilt}, {acts:?}: {plain} {faster}"
            );
        }
    }
}

/// The option may change on the run, by its slider or an option page. A lower
/// one counts for the player at once, a higher one when the session has it.
#[test]
fn the_run_speed_option_changes_on_the_run() {
    let floor = |at: [[f32; 2]; 3]| at.map(|[x, z]| [x, 10.0, z]);
    let floor = [
        floor([[-400.0, -400.0], [-400.0, 400.0], [400.0, 400.0]]),
        floor([[-400.0, -400.0], [400.0, 400.0], [400.0, -400.0]]),
    ];
    for (frame, delay) in [(7, 0), (7, 60), (16, 30), (16, 150), (33, 60)] {
        for (acts, before, after) in [&[F][..], &[F, R], &[F, Act::Jump]]
            .into_iter()
            .flat_map(|acts| [(100, 140), (140, 100), (140, 110)].map(|(a, b)| (acts, a, b)))
        {
            let note = format!("{frame} ms frames, {delay} ms late, {acts:?}, {before} to {after}");
            let mut play = titanium(floor.to_vec());
            play.frame = Duration::from_millis(frame);
            play.delay = Duration::from_millis(delay);
            boost(&mut play, before);
            let second = usize::try_from(1000 / frame).unwrap();
            play.hold(acts).frames(second);
            let shown = play.bench.qol.run_speed_multiplier;
            boost(&mut play, after);
            if after > before {
                let told = play.bench.qol.run_speed_multiplier;
                play.bench.qol.run_speed_multiplier = shown;
                play.frames(usize::try_from(delay / frame).unwrap());
                play.bench.qol.run_speed_multiplier = told;
            }
            for _ in 0..second {
                let from = play.bench.drawn.translation;
                play.frames(1);
                let gone = (play.bench.drawn.translation - from).with_y(0.0).length();
                assert!(gone > 0.01, "{note}: stands still");
            }
            play.settled(&note);
        }
    }
}

/// A jump leaves the ground frames: its steps count against how far a run
/// comes, from the places the frames left the session with. That run is the
/// faster one too, so a run that jumps gains what one on the ground does.
#[test]
fn a_faster_run_keeps_its_speed_through_jumps() {
    let floor = |at: [[f32; 2]; 3]| at.map(|[x, z]| [x, 10.0, z]);
    let floor = [
        floor([[-400.0, -400.0], [-400.0, 400.0], [400.0, 400.0]]),
        floor([[-400.0, -400.0], [400.0, 400.0], [400.0, -400.0]]),
    ];
    for (frame, delay) in [(7, 0), (16, 50), (33, 150)] {
        for side in [&[F][..], &[F, R], &[F, L]] {
            let [plain, faster] = [100, 140].map(|percent| {
                let note = format!("{frame} ms frames, {delay} ms late, {side:?}, {percent}");
                let mut play = titanium(floor.to_vec());
                play.frame = Duration::from_millis(frame);
                play.delay = Duration::from_millis(delay);
                boost(&mut play, percent);
                let second = usize::try_from(1000 / frame).unwrap();
                play.hold(side).frames(second);
                let from = play.bench.drawn;
                let jumping = [side, &[Act::Jump]].concat();
                for _ in 0..3 {
                    play.hold(&jumping).frames(second);
                    play.hold(side).frames(second / 4);
                }
                let gone = play.bench.drawn.translation - from.translation;
                assert!(play.jumps >= 2, "{note}: {} jumps", play.jumps);
                play.settled(&note);
                let front = from.rotation * Vec3::Z;
                Vec2::new(gone.dot(front.cross(Vec3::Y)), gone.dot(front))
            });
            let note = format!("{frame} ms frames, {delay} ms late, {side:?}: {plain} {faster}");
            assert!((plain.x - faster.x).abs() < 0.5, "{note}");
            // In the air a sidestep shares the run's reach, so its part ahead
            // is held less closely.
            let near = if side.len() == 1 { 0.5 } else { 1.5 };
            assert!((plain.y * 1.4 - faster.y).abs() < near, "{note}");
        }
    }
}

/// Over a gap they may miss, players fall as far as a tenth of their health
/// lasts, by what the installed client makes them lose there.
#[test]
fn a_jump_may_cost_who_misses_a_tenth_of_their_health() {
    let client = InstalledClient::Titanium;
    let mut play = titanium(vec![[[0.0; 3], [0.0, 0.0, 9.0], [9.0, 0.0, 0.0]]]);
    let mut depths = Vec::new();
    for health in [9, 100, 1000] {
        play.bench.online.news([
            eq_client_core::WorldEvent::Inventory(
                eq_client_core::inventory::InventoryUpdate::Snapshot(Vec::new()),
            ),
            eq_client_core::WorldEvent::HitPoints {
                spawn_id: 7,
                current: health,
                maximum: 1000,
                items: eq_client_core::ItemHitPoints::LeftOut,
            },
        ]);
        let world = &play.bench.online.world;
        assert_eq!(
            world.hit_points().unwrap().0,
            u32::try_from(health).unwrap()
        );
        let share = u32::try_from(health / 10).unwrap();
        let bearable = crate::bearable_fall(client, world);
        let most = crate::fall_costing(client, world, 200.0, share);
        assert!((bearable - most).abs() < f32::EPSILON, "{health}");
        depths.push(bearable);
        // Off a ledge nobody asks them to take harm.
        assert!(crate::harmless_drop(client, world) <= depths[0]);
    }
    assert!(depths[0] < depths[1] && depths[1] < depths[2], "{depths:?}");
}

/// A server can put a player who zones in under the new zone's ground. With
/// no floor below, climb to the first ground above at the session's pace.
#[test]
fn an_arrival_under_the_ground_comes_out_onto_it() {
    let flat = |y: f32, half: f32| {
        [
            [[-half, y, -half], [-half, y, half], [half, y, half]],
            [[-half, y, -half], [half, y, half], [half, y, -half]],
        ]
    };
    let hill = |half: f32| {
        flat(210.0, half).map(|face| face.map(|[x, y, z]| [x, y + f32::midpoint(x, z), z]))
    };
    let ground = flat(210.0, 400.0).to_vec();
    let cave = [&ground[..], &flat(180.0, 400.0)].concat();
    let ledge = [&ground[..], &flat(260.0, 400.0)].concat();
    let depths = &[0.5, 3.0, 5.0, 7.0, 12.0, 40.0][..];
    for (name, faces, rest, depths) in [
        ("ground", &ground, 210.0, depths),
        ("a second storey", &ledge, 210.0, depths),
        // Only a whole body between the ground and the cave's floor falls.
        ("a cave", &cave, 180.0, &[12.0]),
        ("a hill", &hill(400.0).to_vec(), 210.0, depths),
    ] {
        for depth in depths {
            for (frame, delay) in [(7, 0), (16, 50), (33, 150)] {
                for keys in [&[][..], &[F], &[R], &[Act::Jump]] {
                    let note = format!("{name}, {depth} under, {frame} ms, {delay} late, {keys:?}");
                    let mut play = zoned_in(faces.clone(), 213.75 - depth, (frame, delay));
                    play.hold(keys)
                        .frames(usize::try_from(1000 / frame).unwrap());
                    play.settled(&note);
                    let at = play.bench.drawn.translation;
                    let floor = rest
                        + if name == "a hill" {
                            f32::midpoint(at.x, at.z)
                        } else {
                            0.0
                        };
                    assert!((at.y - 3.75 - floor).abs() < 0.3, "{note}: {at}");
                }
            }
        }
    }
}

/// Only an arrival is lifted: a player who falls off an island in the sky
/// goes on falling under the ones over them.
#[test]
fn a_fall_past_a_floor_goes_on() {
    let island = |y: f32, [low, high]: [f32; 2]| {
        [
            [[-9.0, y, low], [-9.0, y, high], [9.0, y, high]],
            [[-9.0, y, low], [9.0, y, high], [9.0, y, low]],
        ]
    };
    let faces = [island(210.0, [-9.0, 9.0]), island(260.0, [12.0, 900.0])].concat();
    let mut play = zoned_in(faces, 213.75, (16, 0));
    play.frames(60).hold(&[F]).frames(200);
    let at = play.bench.drawn.translation;
    assert!(at.y < 100.0, "{at}");
}

/// A platform `thick` through, with an underside, and nothing below it.
fn platform(thick: f32) -> Vec<[[f32; 3]; 3]> {
    let under = 210.0 - thick;
    vec![
        [
            [-60.0, 210.0, -60.0],
            [-60.0, 210.0, 60.0],
            [60.0, 210.0, 60.0],
        ],
        [
            [-60.0, 210.0, -60.0],
            [60.0, 210.0, 60.0],
            [60.0, 210.0, -60.0],
        ],
        [
            [-60.0, under, -60.0],
            [60.0, under, 60.0],
            [-60.0, under, 60.0],
        ],
        [
            [-60.0, under, -60.0],
            [60.0, under, -60.0],
            [60.0, under, 60.0],
        ],
    ]
}

/// One who can't get through to the floor over them falls, as in the program,
/// and doesn't hang at its underside.
#[test]
fn an_arrival_under_a_platform_falls() {
    for thick in [0.0, 1.0, 5.0, 25.0] {
        for below in [5.75_f32, 5.9, 6.5, 7.25, 8.75, 10.25, 16.75, 33.75] {
            for timing in [(7, 0), (16, 50), (33, 150)] {
                for keys in [&[][..], &[F], &[Act::Jump]] {
                    let mut play = zoned_in(platform(thick), 213.75 - thick - below, timing);
                    play.hold(keys)
                        .frames(usize::try_from(3000 / timing.0).unwrap());
                    let at = play.bench.drawn.translation;
                    let note = format!("{below} under {thick} thick, {timing:?}, {keys:?}: {at}");
                    assert!(play.refused.is_empty(), "{note}: {:?}", play.refused);
                    assert!(at.y < 100.0, "{note}");
                }
            }
        }
    }
}

/// A room has a floor one can actually stand on. Contact with the outer
/// box below the zone would lead to a return to the safe point instead.
#[test]
fn an_arrival_takes_the_lower_storey_only_if_it_is_in_the_zone() {
    let ground = |at: f32| {
        platform(0.0)
            .into_iter()
            .take(2)
            .map(move |tri| tri.map(|[x, _, z]| [x, at, z]))
    };
    for (lower, expected) in [(80.0, 210.0), (180.0, 180.0), (150.0, 150.0)] {
        for depth in [7.0, 12.0] {
            let faces = ground(210.0).chain(ground(lower)).collect();
            let mut bench = Bench::new(titanium_ground(faces), Vec3::Y * (213.75 - depth), 384.0);
            bench.body = TITANIUM_BODY;
            bench.controls.granted.speed = None;
            bench.news([crate::bench::underworld::header(150.0)]);
            let mut play = Play::entering(bench, 384.0, (16, 50));
            play.frames(140);
            let at = play.bench.drawn.translation;
            let note = format!("depth {depth}, lower {lower}, ended at {at}");
            play.settled(&note);
            if lower < 150.0 {
                assert_eq!(play.falls, 0, "{note}");
            }
            assert!((at.y - 3.75 - expected).abs() < 0.3, "{note}");
        }
    }
}

/// A resting body spends the arrival even when the floor disappears
/// before the first walk. So does a swimmer who later comes out of water.
#[test]
fn neither_rest_nor_swimming_saves_an_arrival_for_a_later_fall() {
    let ground = |at: f32| {
        platform(0.0)[..2]
            .iter()
            .map(|tri| tri.map(|[x, _, z]| [x, at, z]))
            .collect()
    };
    let height = 203.75;
    for swimming in [false, true] {
        let world = if swimming {
            titanium_ground(ground(215.0)).with_liquids(Pool {
                top: 230.,
                liquid: Liquid::Water,
            })
        } else {
            titanium_ground(ground(200.0))
        };
        let mut bench = Bench::new(world, Vec3::Y * height, 384.0);
        bench.body = TITANIUM_BODY;
        bench.controls.granted.speed = None;
        let mut play = Play::entering(bench, 384.0, (16, 0));
        let before = play.bench.origin().y;
        assert!((before - height).abs() < 0.3, "{before}");
        play.bench.collision = titanium_ground(ground(215.0));
        play.frames(90);
        let at = play.bench.origin().y;
        assert!(at < 150.0, "swimming {swimming}, ended at {at}");
    }
}

/// The arrival is decided while the initial mode is in effect.
#[test]
fn a_flying_arrival_stays_put_but_a_levitating_one_can_surface() {
    use crate::bench::PLAYER;
    use eq_client_core::{WorldEvent, outfit::FlyMode};
    use eq_network_game::appearance::AppearanceChange;
    for (mode, height) in [(FlyMode::Flying, 201.75), (FlyMode::Levitating, 213.75)] {
        let mut bench = Bench::new(
            titanium_ground(platform(0.0)[..2].to_vec()),
            Vec3::Y * 201.75,
            384.0,
        );
        bench.body = TITANIUM_BODY;
        bench.controls.granted.speed = None;
        bench.news([WorldEvent::Appearance {
            spawn_id: PLAYER,
            change: AppearanceChange::FlyMode(mode),
        }]);
        let mut play = Play::entering(bench, 384.0, (16, 50));
        play.frames(120);
        let at = play.bench.origin();
        assert!((at.y - height).abs() < 0.3, "{mode:?}: {at}");
        if mode == FlyMode::Flying {
            play.bench.news([WorldEvent::Appearance {
                spawn_id: PLAYER,
                change: AppearanceChange::FlyMode(FlyMode::Off),
            }]);
            play.frames(90);
            assert!(
                play.bench.origin().y < 150.0,
                "flight must spend the arrival"
            );
        }
    }
}

const STREET: f32 = -43.25;

/// The zone gives the body a position as it loads. The only lower surface
/// is the outer box, beyond the limit the zone sent.
fn crossing(height: f32) -> Play {
    crossing_at(875.75, height)
}

fn crossing_at(y: f32, height: f32) -> Play {
    let at = Vec3::from_array(eq_client_core::render_vector([5045.0, y, height]));
    let faces = [STREET, -181.0].into_iter().flat_map(|y| {
        platform(0.0)
            .into_iter()
            .take(2)
            .map(move |tri| tri.map(|[x, _, z]| [x + at.x, y, z + at.z]))
    });
    let world = titanium_ground(faces.collect()).with_liquids(Pool {
        top: -300.0,
        liquid: Liquid::Water,
    });
    let mut bench = Bench::new(world, at, 384.0);
    bench.body = TITANIUM_BODY;
    bench.controls.granted.speed = None;
    bench.news([crate::bench::underworld::header(-171.0)]);
    Play::before_input(bench, 384.0, (16, 0))
}

fn stands_on_street(mut play: Play) {
    play.frames(40);
    let at = play.bench.drawn.translation;
    assert!((at.y - 3.75 - STREET).abs() < 0.3, "ended at {at}");
    play.settled("crossing under the street");
    assert_eq!(play.falls, 0);
}

#[test]
fn crossing_with_forward_held_before_the_first_frame() {
    for height in [-45.375, -45.125, -45.5] {
        let mut play = crossing(height);
        play.hold(&[F]);
        stands_on_street(play);
    }
}

#[test]
fn crossing_with_a_late_falling_controller() {
    let mut play = crossing(-45.375);
    let root = play.bench.online.world.generation().root();
    let speeds = play.bench.controls.speeds();
    play.bench.controls.grant(
        eq_client_core::world::MotionGrant {
            falls: false,
            ..speeds
        },
        root,
    );
    play.frames(1);
    assert!(play.bench.controls.vertical.airborne.is_none());
    play.bench.controls.grant(speeds, root);
    stands_on_street(play);
}

fn interrupt_crossing(mut play: Play, correction: bool, midway: bool) {
    let before = play.session.position().z;
    if midway {
        for _ in 0..20 {
            play.frames(1);
            if play.bench.origin().y > before {
                break;
            }
        }
        let height = play.bench.origin().y;
        assert!(
            height > before && height < STREET + 3.75,
            "first rise {height}"
        );
    } else {
        play.frames(1);
        assert_eq!(play.session.position().z.to_bits(), before.to_bits());
    }
    if correction {
        repeat_position(&mut play);
    } else {
        let root = play.bench.online.world.generation().root();
        let controls = &mut play.bench.controls;
        let speeds = controls.speeds();
        controls.grant(
            eq_client_core::world::MotionGrant {
                units_per_second: None,
                ..speeds
            },
            root,
        );
        controls.grant(speeds, root);
    }
    stands_on_street(play);
}

fn repeat_position(play: &mut Play) {
    correct(play, play.session.position());
}

fn correct(play: &mut Play, position: eq_client_core::WorldPosition) {
    play.session.correct(position, play.bench.now).unwrap();
    play.bench.news([eq_client_core::WorldEvent::Position {
        spawn_id: crate::bench::PLAYER,
        position,
        velocity: [0.0; 3],
        forward: 0.0,
        turn: 0.0,
    }]);
    play.regrant(1.0);
}

#[test]
fn crossing_with_a_speed_withdrawal_before_the_first_step() {
    interrupt_crossing(crossing(STREET + 3.75 - 6.0), false, false);
}

#[test]
fn crossing_with_a_speed_withdrawal_part_way_up() {
    interrupt_crossing(crossing(STREET + 3.75 - 30.0), false, true);
}

#[test]
fn crossing_with_a_correction_before_the_first_step() {
    interrupt_crossing(crossing(STREET + 3.75 - 6.0), true, false);
}

#[test]
fn crossing_with_a_correction_part_way_up() {
    interrupt_crossing(crossing(STREET + 3.75 - 30.0), true, true);
}

#[test]
fn crossing_with_the_server_repeating_the_arrival_before_input() {
    let mut play = crossing(-45.375);
    repeat_position(&mut play);
    play.hold(&[F]);
    stands_on_street(play);
}

/// The zone gives the full position, then reports the same place in
/// eighths. Use both the higher and lower starts on the same hillside.
#[test]
fn crossing_keeps_the_entry_when_the_first_update_truncates_to_eighths() {
    for (y, z, to_y, to_z) in [
        (875.703, -45.5897, 875.625, -45.5),
        (875.715, -45.378, 875.625, -45.375),
        (875.778, -45.5902, 875.75, -45.5),
        (875.709, -45.4863, 875.625, -45.375),
        (875.703, -45.592, 875.625, -45.5),
        (875.709, -45.4912, 875.625, -45.375),
        (875.73, -45.131, 875.625, -45.125),
        (875.728, -45.1684, 875.625, -45.125),
    ] {
        let mut play = crossing_at(y, z);
        let entry = play.session.position();
        let update = eq_client_core::WorldPosition {
            y: to_y,
            z: to_z,
            ..entry
        };
        correct(&mut play, update);
        play.hold(&[F]);
        stands_on_street(play);
    }
}

/// A correction can be less than an eighth away without being the
/// same place on the wire. Neither a neighbouring cell nor a general
/// small displacement is an echo.
#[test]
fn crossing_rejects_nearby_moves_that_are_not_the_packed_entry() {
    for (y, z) in [(875.75, -45.375), (875.625, -45.5), (875.71, -45.378)] {
        let mut play = crossing_at(875.715, -45.378);
        let entry = play.session.position();
        correct(&mut play, eq_client_core::WorldPosition { y, z, ..entry });
        play.frames(36);
        let end = play.session.position();
        assert!(end.z < z - 3.0, "move to {y}, {z}: {end:?}");
    }
}

#[test]
fn crossing_with_the_server_repeating_the_arrival_at_rest() {
    let mut play = crossing(-45.375);
    repeat_position(&mut play);
    stands_on_street(play);
}

#[test]
fn crossing_at_rest_without_a_correction() {
    stands_on_street(crossing(-45.375));
}

/// A real change of place ends the entry even if the server then puts
/// the player back exactly where they started, before the next frame.
#[test]
fn crossing_does_not_lift_a_new_position_or_a_return_to_the_entry() {
    for frames in [0, 1] {
        for back in [false, true] {
            let mut play = crossing(-45.375);
            let entry = play.session.position();
            play.frames(frames);
            correct(
                &mut play,
                eq_client_core::WorldPosition {
                    x: entry.x + 1.0,
                    ..entry
                },
            );
            if back {
                correct(&mut play, entry);
            }
            play.frames(36);
            let end = play.session.position();
            assert!(
                end.z < entry.z - 3.0,
                "frames {frames}, back {back}: {end:?}"
            );
        }
    }
}

#[test]
fn crossing_does_not_lift_a_same_zone_relocation_even_at_the_entry() {
    let mut play = crossing(-45.375);
    play.frames(1);
    let entry = play.session.position();
    play.session.correct(entry, play.bench.now).unwrap();
    play.bench
        .news([eq_client_core::WorldEvent::SameZoneRelocated(
            eq_client_core::SameZoneRelocation {
                session_id: crate::bench::SESSION,
                spawn_id: crate::bench::PLAYER,
                position: entry,
            },
        )]);
    assert_eq!(
        play.bench.online.server_placement().unwrap().source,
        PlacementSource::SameZoneRelocation
    );
    play.regrant(1.0);
    play.frames(36);
    assert!(play.session.position().z < entry.z - 3.0);
}

#[test]
fn crossing_below_the_limit_asks_for_the_safe_point_before_any_rise() {
    let mut play = crossing(-172.0);
    play.hold(&[F]);
    let commands = play.bench.frame(play.frame);
    assert!(
        matches!(
            &commands[..],
            [ClientCommand::Zoning(Stamped {
                command: eq_client_core::ZoningCommand::CheckUnderworld,
                ..
            })]
        ),
        "{commands:?}"
    );
    assert_eq!(play.bench.frame(play.frame).len(), 0);
    assert!(play.bench.origin().y < -171.0);
}

#[test]
fn crossing_while_the_first_answer_is_in_flight_does_not_repeat_the_step() {
    for (frame, delay) in [(7, 50), (33, 150)] {
        let mut play = crossing(-45.375);
        play.frame = Duration::from_millis(frame);
        play.delay = Duration::from_millis(delay);
        play.hold(&[F])
            .frames(usize::try_from(140 / frame).unwrap());
        play.hold(&[]);
        stands_on_street(play);
    }
}

#[test]
fn crossing_waits_for_the_player_shape_before_choosing_a_floor() {
    let mut play = crossing(-45.375);
    let terrain = CollisionWorld::new(platform(0.0)).unwrap();
    let complete = std::mem::replace(&mut play.bench.collision, terrain);
    play.frames(1);
    play.bench.collision = complete;
    stands_on_street(play);
}
