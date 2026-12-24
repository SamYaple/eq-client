//! The older path taking a moving player over from the ground frames: the
//! body goes on being drawn every frame, no step is longer than a frame's
//! worth, and the session's own guard takes every sample, however late its
//! answers come.
use super::physics::{stretch, zone};
use super::surface::Water;
use super::*;
use crate::bench::{
    PLAYER, SESSION,
    boat::{BOAT, boat},
    floor,
};
use eq_client_assets::regions::ZoneRegions;
use eq_client_core::movement::physics::Physics;
use eq_client_core::movement::{Liquid, Liquids, SurfaceRegion};
use eq_client_core::world::MotionGrant;
use eq_client_core::{
    StepCommand, WorldEvent, WorldPosition, ZoningCommand,
    movement::{CarrierSample, MotionCommand, SwimBasis},
};
use eq_network_game::movement::{GroundSampleResult, MotionSession};
use std::collections::VecDeque;

/// The session's word on a sample, on its way to the client.
struct Answer {
    due: Instant,
    event: WorldEvent,
    /// The swim basis the session's worker gives after each sample.
    created: Instant,
    position: WorldPosition,
    basis: Option<SwimBasis>,
}

/// One frame as the player sees it.
#[derive(Clone, Copy, Debug)]
struct Shown {
    at: Vec3,
    physics: Option<Physics>,
}

/// A player, the session that answers them after `delay`, and what the
/// screen showed.
pub(super) struct Play {
    pub(super) bench: Bench,
    pub(super) session: MotionSession,
    pub(super) frame: Duration,
    pub(super) delay: Duration,
    answers: VecDeque<Answer>,
    shown: Vec<Shown>,
    pub(super) refused: Vec<String>,
    /// Leave out the refused steps the older path took from a place the
    /// session had, which this file does not test.
    forgives: bool,
    /// Refuse the next sample.
    refuse_next: bool,
    /// The postures the player asked for.
    pub(super) asked: Vec<Posture>,
    pub(super) jumps: usize,
    pub(super) falls: usize,
    /// The places the player asked to cross a zone line from.
    crossed: Vec<WorldPosition>,
    /// The swim samples told.
    swims: usize,
    /// What the scene does before each frame.
    scene: fn(&mut Bench),
    /// The ship the session's worker names before each step it checks.
    ship: Option<CarrierSample>,
}

pub(super) fn told(grant: &eq_client_core::MotionCalibration) -> WorldEvent {
    WorldEvent::MotionAnswer(Admitted {
        session_id: SESSION,
        event: MotionAnswer::State {
            units_per_second: Some(grant.units_per_second),
            backward_units_per_second: grant.backward.map(|rate| rate.units_per_second),
            walk_units_per_second: grant.walk.map(|rate| rate.units_per_second),
            strafe_units_per_second: grant.strafe.map(|rate| rate.units_per_second),
            strafe_walk_units_per_second: grant.strafe.and_then(|rate| rate.walk_units_per_second),
            swim_backward_units_per_second: None,
            swim: grant.swim,
            diagonal: grant.diagonal,
            falls: true,
            jump_factor: 1.0,
        },
    })
}

impl Play {
    /// A level 50 player at rest, their origin at this height, facing the
    /// way [`stretch`] goes.
    pub(super) fn new(collision: CollisionWorld, height: f32, frame: u64, delay: u64) -> Self {
        Self::facing(384.0, collision, height, (frame, delay))
    }

    /// The same, facing this way: 0 is toward greater x.
    fn facing(heading: f32, collision: CollisionWorld, height: f32, timing: (u64, u64)) -> Self {
        let bench = Bench::new(collision, Vec3::Y * height, heading);
        Self::entering(bench, heading, timing)
    }

    /// A player who has just arrived where this bench has them.
    pub(super) fn entering(bench: Bench, heading: f32, timing: (u64, u64)) -> Self {
        let mut play = Self::before_input(bench, heading, timing);
        play.lasting(350);
        play.shown.clear();
        play
    }

    /// The first grant has arrived but no frame has run yet.
    pub(super) fn before_input(mut bench: Bench, heading: f32, (frame, delay): (u64, u64)) -> Self {
        let origin = bench.origin();
        let position = world_position(origin.to_array(), heading);
        let start = bench.now.checked_sub(Duration::from_secs(2)).unwrap();
        let grant = swimmer_grant();
        let mut session = MotionSession::new(SESSION, PLAYER, position, start)
            .unwrap()
            .with_swimming(true)
            .with_falls(true)
            .with_fall_speed(Some(792.0))
            .with_heading_snapshots(true)
            .with_jump(Some((44.55, 160.0)));
        session.calibrate(grant, start).unwrap();
        bench.news([told(&grant)]);
        bench.controls.vertical.climb_sent = None;
        bench.controls.swim_reset_observed(SESSION, position);
        bench
            .controls
            .swim_receipt(SESSION, position, None, session.swim_basis());
        let play = Self {
            bench,
            session,
            frame: Duration::from_millis(frame),
            delay: Duration::from_millis(delay),
            answers: VecDeque::new(),
            shown: Vec::new(),
            refused: Vec::new(),
            forgives: false,
            refuse_next: false,
            asked: Vec::new(),
            jumps: 0,
            falls: 0,
            crossed: Vec::new(),
            swims: 0,
            scene: |_| {},
            ship: None,
        };
        // The frame has work to do before it sends anything.
        play.bench.sent.late.set(Duration::from_micros(600));
        play
    }

    pub(super) fn frames(&mut self, count: usize) -> &mut Self {
        for _ in 0..count {
            let now = self.bench.now + self.frame;
            while self.answers.front().is_some_and(|answer| answer.due <= now) {
                let answer = self.answers.pop_front().unwrap();
                self.bench.news([answer.event]);
                self.bench.controls.swim_receipt(
                    SESSION,
                    answer.position,
                    Some(answer.created),
                    answer.basis,
                );
            }
            (self.scene)(&mut self.bench);
            self.session
                .allow_carrier(self.ship.map(|ship| (ship, WorldPosition::default())));
            for command in self.bench.frame(self.frame) {
                self.take(command);
            }
            self.present();
        }
        self
    }

    /// Runs the frames of this many milliseconds.
    fn lasting(&mut self, millis: u64) -> &mut Self {
        self.frames(lasting(self, millis))
    }

    /// Draws the frame as the engine's `interpolate` does.
    fn present(&mut self) {
        let Bench {
            controls,
            drawn,
            online,
            ..
        } = &mut self.bench;
        controls.restore_observed_preview(online.world());
        controls.prepare_translation_restore(online.world());
        controls.apply_translation_restore(drawn);
        if let Some(frame) = controls.ground.current {
            *drawn = frame.drawn;
        } else {
            controls.advance_display(self.frame.as_secs_f32(), drawn);
        }
        self.shown.push(Shown {
            at: drawn.translation,
            physics: controls.physics.last().map(|choice| choice.physics),
        });
    }

    fn take(&mut self, command: ClientCommand) {
        let now = self.bench.now + self.bench.sent.late.get();
        let (stamp, step) = match command {
            ClientCommand::Motion(Stamped {
                command: MotionCommand::ClimbReach { per_step },
                ..
            }) => return self.session.set_climb(per_step),
            ClientCommand::Posture(Stamped {
                command: PostureCommand::Jump { posture, .. },
                ..
            }) => {
                if posture == JumpPosture::StandIfDucked {
                    self.duck(false);
                }
                self.session.check_jump().unwrap();
                self.jumps += 1;
                return self.session.jumped();
            }
            ClientCommand::Posture(Stamped {
                command: PostureCommand::Set { posture, .. },
                ..
            }) => {
                self.asked.push(posture);
                return self.duck(posture == Posture::Ducking);
            }
            ClientCommand::Hazard(_) => {
                self.falls += 1;
                return;
            }
            ClientCommand::Zoning(Stamped {
                command: ZoningCommand::CrossLine { position, .. },
                stamp,
            }) => return self.cross(position, stamp.created),
            ClientCommand::Step(Stamped { stamp, command }) => (stamp, command),
            other => panic!("not a movement command: {other:?}"),
        };
        let mut refuse = false;
        // Only a step from a place the session has carries its own path.
        let cycle = matches!(&step, StepCommand::Move(request) if request.history.is_some());
        let result = match step {
            StepCommand::Ground { .. } if std::mem::take(&mut self.refuse_next) => {
                refuse = true;
                Ok(())
            }
            StepCommand::Ground { request, state } => {
                let request = stamp.on(request);
                match self
                    .session
                    .try_send_ground_sample(request.as_ref(), state, now, |_| Ok(()))
                {
                    Ok(GroundSampleResult::WaitingForInterval) => {
                        self.session
                            .observe_ground_input(stamp, request.command.mode, state.held(), now)
                            .unwrap();
                        return;
                    }
                    result => result.map(|_| ()),
                }
            }
            StepCommand::Move(request) => {
                self.swims += usize::from(request.mode == MovementMode::Swim);
                refuse = std::mem::take(&mut self.refuse_next);
                if refuse {
                    Ok(())
                } else {
                    self.session
                        .send_move_sample(stamp.on(request).as_ref(), now, |_| Ok(()))
                }
            }
            StepCommand::Swim { request, controls } => self.session.send_swim_sample(
                stamp.on(request).as_ref(),
                Some(&controls),
                now,
                |_| Ok(()),
            ),
            StepCommand::Turn { .. } => panic!("not a sample"),
        };
        let refused = result
            .err()
            .map(|reason| format!("{reason:#}"))
            .or_else(|| refuse.then(|| "the test refuses it".to_owned()));
        if !(cycle && self.forgives) {
            self.refused.extend(refused.clone());
        }
        self.answers.push_back(Answer {
            due: now + self.delay,
            created: stamp.created,
            position: self.session.position(),
            basis: self.session.swim_basis(),
            event: WorldEvent::MotionAnswer(Admitted {
                session_id: SESSION,
                event: MotionAnswer::Sent {
                    created: stamp.created,
                    position: self.session.position(),
                    refused,
                },
            }),
        });
    }

    /// The session crosses a zone line only from where it has the player, and
    /// a teleport pad only where their last step entered it.
    fn cross(&mut self, position: WorldPosition, created: Instant) {
        assert_eq!(position, self.session.position());
        let from = self.session.pad_approach(created).unwrap();
        let from = eq_client_core::render_position(from);
        assert!(self.bench.online.regions.zone_line_at(from).is_none());
        self.crossed.push(position);
    }

    /// Changes the player's speeds by this factor at the session now, and at
    /// the client with the session's next answer.
    pub(super) fn regrant(&mut self, factor: f32) {
        let mut grant = swimmer_grant();
        grant.units_per_second *= factor;
        if let Some(rate) = grant.walk.as_mut() {
            rate.units_per_second *= factor;
        }
        if let Some(rate) = grant.backward.as_mut() {
            rate.units_per_second *= factor;
        }
        if let Some(rate) = grant.strafe.as_mut() {
            rate.units_per_second *= factor;
            rate.walk_units_per_second = rate.walk_units_per_second.map(|rate| rate * factor);
        }
        grant.diagonal.run = grant.diagonal.run.map(|rate| rate * factor);
        grant.diagonal.walk = grant.diagonal.walk.map(|rate| rate * factor);
        self.session.calibrate(grant, self.bench.now).unwrap();
        self.bench.news([told(&grant)]);
    }

    /// Ducks the player or stands them up, as the session does and tells it.
    pub(super) fn duck(&mut self, ducks: bool) {
        let grant = stance_grant(ducks);
        self.session.calibrate(grant, self.bench.now).unwrap();
        let posture = if ducks {
            eq_client_core::PostureState::Ducking
        } else {
            eq_client_core::PostureState::Standing
        };
        report_posture(&mut self.bench, posture);
        self.bench.news([told(&grant)]);
    }

    /// Holds these keys and no others from the next frame.
    pub(super) fn hold(&mut self, acts: &[Act]) -> &mut Self {
        for act in Act::ALL {
            let key = ActSet::of(&[act]);
            if acts.contains(&act) {
                self.bench.keys.press(key);
            } else {
                self.bench.keys.release(key);
            }
        }
        self
    }

    /// Runs until the player runs at full speed.
    fn run_up(&mut self) -> &mut Self {
        self.hold(&[Act::Forward]).lasting(640);
        assert_eq!(
            self.shown.last().unwrap().physics,
            Some(Physics::Ground),
            "{:?}",
            self.bench.controls.physics.last()
        );
        self
    }

    /// How far across the ground each of the last `count` frames moved what
    /// is drawn.
    fn steps(&self, count: usize) -> Vec<f32> {
        self.shown[self.shown.len() - count - 1..]
            .windows(2)
            .map(|pair| (pair[1].at - pair[0].at).with_y(0.0).length())
            .collect()
    }

    /// What moved the player last.
    pub(super) fn physics(&self) -> Option<Physics> {
        self.shown.last().and_then(|shown| shown.physics)
    }

    /// How many frames ago the ground frames moved the player last.
    fn since_ground(&self) -> usize {
        self.shown
            .iter()
            .rev()
            .take_while(|shown| shown.physics != Some(Physics::Ground))
            .count()
    }

    /// Nothing was refused, and the player ends where the session has them.
    pub(super) fn settled(&mut self, note: &str) {
        // Frames wait for answers a fifth of a second late, and a slide with them.
        self.hold(&[]).lasting(3000);
        assert!(self.refused.is_empty(), "{note}: {:?}", self.refused);
        let session = Vec3::from_array(eq_client_core::render_position(self.session.position()));
        let drawn = self.shown.last().unwrap().at;
        assert!(session.distance(drawn) < 0.01, "{note}: {session} {drawn}");
    }
}

/// Frame lengths and answer delays, in milliseconds.
fn pacings() -> impl Iterator<Item = (u64, u64)> {
    [7, 16, 33]
        .into_iter()
        .flat_map(|frame| [0, 50, 200].map(|delay| (frame, delay)))
}

/// The same where ground frames run on. They pause where the session's answer
/// is a quarter of a second late, and it takes one in twenty a second.
fn ground_pacings() -> impl Iterator<Item = (u64, u64)> {
    pacings().map(|(frame, delay)| (frame, delay.min(150)))
}

/// This ground over a lake whose surface is at 0.
pub(super) fn over_water(ground: Vec<[[f32; 3]; 3]>) -> CollisionWorld {
    CollisionWorld::new(ground)
        .unwrap()
        .with_liquids(Water)
        .with_swim_origin(3.0)
}

const RUN: f32 = 29.87;

/// Every one of the last `count` frames moved at least `slowest` and at most
/// `fastest` units a second.
fn assert_goes_on(play: &Play, count: usize, (slowest, fastest): (f32, f32), note: &str) {
    let seconds = play.frame.as_secs_f32();
    let steps = play.steps(count);
    assert!(
        steps
            .iter()
            .all(|step| (slowest * seconds..=fastest * seconds + 0.002).contains(step)),
        "{note}: {:?}",
        steps
            .iter()
            .map(|step| (step / seconds * 10.0).round() / 10.0)
            .collect::<Vec<_>>()
    );
}

/// The frames of this many milliseconds.
fn lasting(play: &Play, millis: u64) -> usize {
    usize::try_from(millis / u64::try_from(play.frame.as_millis()).unwrap()).unwrap()
}

#[test]
fn a_running_jump_never_stands_still() {
    for (frame, delay) in pacings() {
        let note = format!("{frame} ms frames, answers {delay} ms late");
        let mut play = Play::new(zone(10.0), 13.0, frame, delay);
        play.run_up();
        let ground = play.shown.last().unwrap().at.y;
        play.hold(&[Act::Forward, Act::Jump]).frames(1);
        play.hold(&[Act::Forward]);
        let count = lasting(&play, 180);
        play.frames(count);
        assert_eq!(play.jumps, 1, "{note}");
        // The air takes a little off the speed each step.
        assert_goes_on(&play, count + 1, (RUN * 0.85, RUN), &note);
        // It is in the air within two physics steps of the press.
        let rises = lasting(&play, 110).max(2);
        let from = play.shown.len() - count - 1;
        assert!(play.shown[from + rises].at.y > ground + 0.2, "{note}");
        // Drawn going up as evenly as the jump leaves the ground.
        let fastest = 45.0 * play.frame.as_secs_f32() + 0.01;
        assert!(
            play.shown[from..]
                .windows(2)
                .all(|pair| (pair[1].at.y - pair[0].at.y).abs() <= fastest),
            "{note}"
        );
        play.settled(&note);
    }
}

#[test]
fn a_strafe_pressed_with_a_jump_joins_it_in_the_air() {
    for (frame, delay) in pacings() {
        let note = format!("{frame} ms frames, answers {delay} ms late");
        let mut play = Play::new(zone(10.0), 13.0, frame, delay);
        play.run_up();
        play.hold(&[Act::Forward, Act::StrafeLeft, Act::Jump])
            .frames(1);
        play.hold(&[Act::Forward, Act::StrafeLeft]);
        let count = lasting(&play, 900);
        play.frames(count);
        assert_eq!(play.jumps, 1, "{note}");
        assert_goes_on(&play, count + 1, (RUN * 0.6, 33.5), &note);
        play.settled(&note);
    }
}

#[test]
fn a_run_off_a_ledge_never_stands_still() {
    for (frame, delay) in pacings() {
        let note = format!("{frame} ms frames, answers {delay} ms late");
        let mut ledge = stretch(-20.0, 40.0, 10.0);
        ledge.extend(stretch(-20.0, 200.0, 4.0));
        let collision = over_water(ledge);
        let mut play = Play::new(collision, 13.0, frame, delay);
        play.run_up();
        let mut count = 0;
        while play.shown.last().unwrap().at.y > 12.0 {
            play.frames(1);
            count += 1;
            assert!(count < 400, "{note}");
        }
        let count = play.since_ground();
        assert_goes_on(&play, count, (RUN * 0.8, RUN), &note);
        play.settled(&note);
        assert!(
            (play.shown.last().unwrap().at.y - 7.0).abs() < 0.1,
            "{note}"
        );
    }
}

#[test]
fn a_strafe_joins_a_run_without_a_stop() {
    for (frame, delay) in pacings() {
        for turning in [false, true] {
            let note = format!("{frame} ms frames, answers {delay} ms late, turning {turning}");
            let mut play = Play::new(zone(10.0), 13.0, frame, delay);
            play.run_up();
            if turning {
                play.hold(&[Act::Forward, Act::TurnLeft]).frames(6);
            }
            play.hold(&[Act::Forward, Act::StrafeLeft]);
            let count = lasting(&play, 400);
            play.frames(count);
            let count = count.min(play.since_ground());
            assert_goes_on(&play, count, (RUN * 0.9, 33.5), &note);
            // The last of it goes sideways too.
            assert_goes_on(&play, count / 4, (33.0, 33.5), &note);
            play.settled(&note);
        }
    }
}

#[test]
fn a_slower_movement_takes_a_run_over_without_a_stop() {
    for (frame, delay) in ground_pacings() {
        for (acts, slowest) in [
            // Backing up stops the run on its way.
            (&[Act::Back][..], 0.0),
            (&[Act::StrafeRight], 19.0),
            (&[Act::StrafeLeft], 19.0),
        ] {
            let note = format!("{frame} ms frames, answers {delay} ms late, {acts:?}");
            let mut play = Play::new(zone(10.0), 13.0, frame, delay);
            play.run_up();
            play.hold(acts);
            let count = lasting(&play, 300);
            play.frames(count);
            assert_goes_on(&play, count, (slowest, RUN), &note);
            play.settled(&note);
        }
        let note = format!("{frame} ms frames, answers {delay} ms late, walk");
        let mut play = Play::new(zone(10.0), 13.0, frame, delay);
        play.run_up();
        play.hold(&[Act::Forward, Act::Walk]);
        let count = lasting(&play, 300);
        play.frames(count);
        assert_goes_on(&play, count, (19.0, RUN), &note);
        play.settled(&note);
    }
}

#[test]
fn a_new_speed_on_the_run_never_stops_it() {
    for frame in [7, 16, 33] {
        for factor in [0.6, 1.4] {
            let note = format!("{frame} ms frames, {factor} times the speed");
            let mut play = Play::new(zone(10.0), 13.0, frame, 0);
            play.run_up();
            play.regrant(factor);
            let count = lasting(&play, 400);
            play.frames(count);
            let (low, high) = (factor.min(1.0) * RUN, factor.max(1.0) * RUN);
            assert_goes_on(&play, count, (low * 0.99, high), &note);
            let steady = factor * RUN;
            assert_goes_on(&play, count / 4, (steady * 0.99, steady * 1.01), &note);
            play.settled(&note);
        }
    }
}

/// The frames go on as ground frames within this many milliseconds, and the
/// run is at the speed it is granted by the end of them, coming to it evenly.
fn assert_comes_back(play: &mut Play, within: u64, speed: f32, note: &str) {
    let count = lasting(play, within);
    play.frames(count);
    let last = &play.shown[play.shown.len() - lasting(play, 100)..];
    assert!(
        last.iter()
            .all(|shown| shown.physics == Some(Physics::Ground)),
        "{note}: {:?}",
        play.bench.controls.physics.last()
    );
    let near = |rate: f32| (speed * rate * 0.99, speed * rate * 1.001);
    assert_goes_on(play, lasting(play, 50), near(1.0), note);
}

/// The frame whose step is the least of these many, as a speed.
fn slowest(play: &Play, count: usize) -> f32 {
    let steps = play.steps(count);
    steps.into_iter().fold(f32::INFINITY, f32::min) / play.frame.as_secs_f32()
}

#[test]
fn a_run_comes_back_to_the_ground_frames_after_a_jump() {
    for (frame, delay) in ground_pacings() {
        let note = format!("{frame} ms frames, answers {delay} ms late");
        let mut play = Play::new(zone(10.0), 13.0, frame, delay);
        play.run_up();
        let ground = play.shown.last().unwrap().at.y;
        play.hold(&[Act::Forward, Act::Jump]).frames(1);
        play.hold(&[Act::Forward]).lasting(200);
        let mut count = 0;
        while (play.shown.last().unwrap().at.y - ground).abs() > 0.01 {
            play.frames(1);
            count += 1;
            assert!(count < 400, "{note}");
        }
        let count = lasting(&play, 700);
        assert_comes_back(&mut play, 700, RUN, &note);
        assert!(slowest(&play, count) > RUN * 0.7, "{note}");
        play.settled(&note);
    }
}

/// A script's walk and a follow go by the older path alone, which tells the
/// session of each step as it takes it. The ground frames take the player
/// over at the speed the session reckons they had, or it refuses the first.
#[test]
fn a_walk_that_ends_slides_out_on_the_ground_frames() {
    for (frame, delay) in ground_pacings() {
        // A follow starts only from standing.
        for (follows, ducked, ran) in [(false, false), (false, true), (true, false)]
            .into_iter()
            .flat_map(|(follows, ducked)| (40..43).map(move |ran| (follows, ducked, ran)))
        {
            let note = format!(
                "{frame} ms frames, answers {delay} ms late, follows {follows}, ducked {ducked}, {ran}"
            );
            let mut play = Play::new(zone(10.0), 13.0, frame, delay);
            if ducked {
                play.duck(true);
                play.frames(10);
            }
            if follows {
                let mut friend = crate::bench::follow::target(150.0);
                friend.position.z = 13.0;
                let id = friend.spawn_id;
                play.bench.news([WorldEvent::Spawns(vec![friend])]);
                play.bench.online.world.select_target(Some(id));
                play.bench.controls.following =
                    crate::follow::start(&play.bench.online.world, true).ok();
                assert!(play.bench.controls.following.is_some(), "{note}");
            } else {
                play.bench.script.walk = crate::bench::ScriptWalk::Routed;
                play.hold(&[Act::Forward]);
            }
            play.frames(ran);
            assert_eq!(play.physics(), Some(Physics::Ordinary), "{note}");
            let gone = play.shown.last().unwrap().at - play.shown[0].at;
            assert!(gone.length() > 1.0, "{note}: {gone}");
            play.bench.script.walk = crate::bench::ScriptWalk::None;
            play.bench.controls.following = None;
            play.settled(&note);
            assert_eq!(play.physics(), Some(Physics::Ground), "{note}");
        }
    }
}

#[test]
fn a_run_begun_in_a_standing_jump_comes_to_the_ground_frames() {
    for (frame, delay) in ground_pacings() {
        let note = format!("{frame} ms frames, answers {delay} ms late");
        let mut play = Play::new(zone(10.0), 13.0, frame, delay);
        play.forgives = true;
        play.hold(&[Act::Jump]).frames(1);
        play.hold(&[]).lasting(300);
        play.hold(&[Act::Forward]).lasting(1400);
        assert_eq!(play.jumps, 1, "{note}");
        assert_comes_back(&mut play, 400, RUN, &note);
        let count = lasting(&play, 600);
        assert!(slowest(&play, count) > RUN * 0.7, "{note}");
        play.settled(&note);
    }
}

#[test]
fn a_strafe_let_go_on_the_run_leaves_it_to_the_ground_frames() {
    for (frame, delay) in ground_pacings() {
        let note = format!("{frame} ms frames, answers {delay} ms late");
        let mut play = Play::new(zone(10.0), 13.0, frame, delay);
        play.run_up();
        play.hold(&[Act::Forward, Act::StrafeLeft]).lasting(400);
        play.hold(&[Act::Forward]);
        let count = lasting(&play, 600);
        assert_comes_back(&mut play, 600, RUN, &note);
        assert!(slowest(&play, count) > RUN * 0.45, "{note}");
        play.settled(&note);
    }
}

/// The speed goes from the old to the new as the program's does, a part of
/// the way each frame, and the ground frames never stop.
#[test]
fn a_new_speed_on_the_run_leaves_it_to_the_ground_frames() {
    for (frame, delay) in ground_pacings() {
        for factor in [0.4, 0.6, 1.4] {
            let note =
                format!("{frame} ms frames, answers {delay} ms late, {factor} times the speed");
            let mut play = Play::new(zone(10.0), 13.0, frame, delay);
            play.run_up();
            play.regrant(factor);
            let from = play.shown.len();
            assert_comes_back(&mut play, 400, RUN * factor, &note);
            assert!(
                play.shown[from..]
                    .iter()
                    .all(|shown| shown.physics == Some(Physics::Ground)),
                "{note}"
            );
            let steps = play.steps(play.shown.len() - from);
            assert!(
                steps
                    .windows(2)
                    .all(|pair| (pair[1] - pair[0]) * (factor - 1.0) > -0.002),
                "{note}: {steps:?}"
            );
            play.settled(&note);
        }
    }
}

/// Letting go while the older path moves the player is no reason to slide.
#[test]
fn keys_let_go_just_after_a_jump_leave_the_player_where_they_stand() {
    for (frame, delay) in ground_pacings() {
        for more in [0, 40, 90, 140] {
            let note = format!("{frame} ms frames, answers {delay} ms late, {more} ms on");
            let mut play = Play::new(zone(10.0), 13.0, frame, delay);
            play.run_up();
            play.hold(&[Act::Forward, Act::Jump]).frames(1);
            play.hold(&[Act::Forward]).lasting(900 + more);
            let from = play.shown.len();
            play.hold(&[]).lasting(800);
            // Each step is shorter than the one before: no rest, then a slide.
            let steps = play.steps(play.shown.len() - from);
            assert!(
                steps.windows(2).all(|pair| pair[1] <= pair[0] + 0.002),
                "{note}: {steps:?}"
            );
            play.settled(&note);
        }
    }
}

#[test]
fn a_run_into_water_goes_on_to_its_edge_and_in() {
    for (frame, delay) in pacings() {
        let note = format!("{frame} ms frames, answers {delay} ms late");
        let mut shore = stretch(-20.0, 40.0, 1.0);
        shore.extend(stretch(-20.0, 400.0, -40.0));
        let mut play = Play::new(over_water(shore), 4.0, frame, delay);
        play.run_up();
        let mut count = 0;
        while play.shown.last().unwrap().at.y > 0.9 {
            play.frames(1);
            count += 1;
            assert!(count < 400, "{note}");
        }
        // The frame that ends on the water is drawn slower.
        let arrives = play.shown.pop().unwrap();
        let count = play.since_ground();
        assert_goes_on(&play, count, (RUN * 0.8, RUN), &note);
        play.shown.push(arrives);
        // The swim's first sample is a cycle long. The body comes to rest on
        // the water meanwhile and does not stop short of it.
        let falls = play.shown.len() - 1;
        play.lasting(1000);
        if delay == 0 {
            assert!(
                play.shown[falls..]
                    .windows(2)
                    .all(|pair| pair[0].at.distance(pair[1].at) > 0.001),
                "{note}"
            );
        }
        assert!(play.swims > 1, "{note}: {}", play.swims);
        assert!(play.refused.is_empty(), "{note}: {:?}", play.refused);
    }
}

/// A jump from standing leaves the ground at the end of a sample that covers
/// the wait before it too, and the next goes only once that is answered.
#[test]
fn a_jump_from_standing_is_not_refused_for_late_answers() {
    for frame in [7, 16, 33, 50] {
        for delay in [0, 100, 150, 200] {
            for held in [1, 3, 8] {
                let note = format!("{frame} ms frames, answers {delay} ms late, {held} held");
                let mut play = Play::new(zone(10.0), 13.0, frame, delay);
                play.hold(&[Act::Jump]).frames(held);
                let from = play.shown.len();
                play.hold(&[]).lasting(1500);
                assert!(play.refused.is_empty(), "{note}: {:?}", play.refused);
                assert_eq!(play.jumps, 1, "{note}");
                let height = |shown: &Shown| shown.at.y;
                let top = play.shown[from..].iter().map(height).fold(0.0, f32::max);
                assert!(top > 13.0 + 4.0, "{note}: {top}");
                play.settled(&note);
            }
        }
    }
}

#[test]
fn a_refused_sample_puts_the_player_back_and_they_go_on() {
    for (frame, delay) in pacings() {
        let note = format!("{frame} ms frames, answers {delay} ms late");
        let mut play = Play::new(zone(10.0), 13.0, frame, delay);
        play.run_up();
        play.hold(&[Act::Forward, Act::StrafeLeft]);
        play.refuse_next = true;
        for _ in 0..200 {
            if !play.refused.is_empty() && play.answers.is_empty() {
                break;
            }
            play.frames(1);
        }
        // Frames already on their way go on from the refused one, so the
        // session refuses those too.
        assert!(!play.refused.is_empty(), "{note}");
        assert!(
            delay > 0 || play.refused.len() == 1,
            "{note}: {:?}",
            play.refused
        );
        play.refused.clear();
        let before = play.session.position();
        play.lasting(600);
        let after = play.session.position();
        assert!(
            (after.x - before.x).hypot(after.y - before.y) > 5.0,
            "{note}"
        );
        play.settled(&note);
    }
}

#[test]
fn a_hard_landing_among_small_ones_still_costs() {
    let mut cliff = stretch(-20.0, 40.0, 100.0);
    cliff.extend(stretch(-20.0, 400.0, 4.0));
    let collision = over_water(cliff);
    let mut play = Play::new(collision, 103.0, 16, 0);
    play.run_up().frames(300);
    assert!(play.shown.last().unwrap().at.y < 8.0);
    assert_eq!(play.falls, 1);
    play.settled("a cliff");
}

/// A ship's deck this high from 40 to 80, still, and its report.
fn moor(play: &mut Play, height: f32) {
    use eq_client_core::movement::{Carriers, CollisionInstance, CollisionMesh};
    let deck = CollisionMesh::new(stretch(40.0, 80.0, height)).unwrap();
    play.bench.collision.set_spawn_instances(vec![(
        BOAT,
        CollisionInstance::new(std::sync::Arc::new(deck), Vec3::ZERO, Quat::IDENTITY)
            .unwrap()
            .with_spawn_kind(eq_client_core::SpawnKind::Npc),
    )]);
    let mut carriers = Carriers::default();
    let spawned = WorldEvent::Spawns(vec![boat()]);
    let observed = carriers.observe(
        &spawned,
        eq_client_core::GameDialect::Titanium,
        play.bench.now,
    );
    play.bench.news([spawned, WorldEvent::Carriers(observed)]);
    play.ship = Some(carriers.latest(BOAT).unwrap().sample());
}

#[test]
fn a_jump_onto_a_ships_deck_lands_and_rides() {
    for (frame, delay) in pacings() {
        let note = format!("{frame} ms frames, answers {delay} ms late");
        let mut dock = stretch(-20.0, 40.0, 10.0);
        dock.extend(stretch(-200.0, 200.0, -40.0));
        let mut play = Play::new(over_water(dock), 13.0, frame, delay);
        moor(&mut play, 9.0);
        play.run_up();
        while play.shown.last().unwrap().at.with_y(0.0).length() < 34.0 {
            play.frames(1);
        }
        play.hold(&[Act::Forward, Act::Jump]).frames(1);
        play.hold(&[Act::Forward]);
        play.lasting(900);
        for _ in 0..lasting(&play, 300) {
            play.frames(1);
            // On the way down to the deck, with late answers, or over it.
            let drawn = play.bench.controls.drawn_stride();
            let runs = drawn.is_some_and(|drawn| {
                drawn.forward == crate::pose::Forward::Run && drawn.horizontal.length() > 20.0
            });
            assert!(runs, "{note}: {drawn:?}");
        }
        assert_eq!(play.jumps, 1, "{note}");
        play.settled(&note);
        assert!(play.bench.controls.carrier.boat.is_some(), "{note}");
        let rests = play.shown.last().unwrap().at;
        assert!((rests.y - 12.0).abs() < 0.1, "{note}: {rests}");
    }
}

/// Puts the rising lift's floor where it is by the end of this frame.
fn lift_rises(bench: &mut Bench) {
    use eq_client_core::{doors::Solidity, movement::CollisionMesh};
    let rise = bench.online.world.doors().lift_offset(LIFT, bench.now);
    let deck = CollisionMesh::new(stretch(40.0, 70.0, 4.0 + rise.unwrap_or(0.0))).unwrap();
    bench.collision.set_door_obstacles_with(vec![(
        LIFT,
        std::sync::Arc::new(deck),
        Solidity::BOTH,
    )]);
}

const LIFT: u8 = 4;

#[test]
fn a_run_off_a_ledge_onto_a_rising_lift_rides_it() {
    use eq_client_core::doors::{Door, DoorUpdate};
    for (frame, delay) in pacings() {
        let note = format!("{frame} ms frames, answers {delay} ms late");
        let mut ledge = stretch(-20.0, 40.0, 10.0);
        ledge.extend(stretch(-20.0, 200.0, 2.0));
        let mut play = Play::new(over_water(ledge), 13.0, frame, delay);
        play.scene = lift_rises;
        play.bench.lifts = Some(std::collections::BTreeMap::from([(
            LIFT,
            (Vec3::ZERO, 310.0),
        )]));
        play.run_up();
        while play.shown.last().unwrap().at.with_y(0.0).length() < 36.0 {
            play.frames(1);
        }
        play.bench.news([
            WorldEvent::Doors(DoorUpdate::Spawn(vec![Door {
                id: LIFT,
                model: "LIFT".into(),
                position: WorldPosition::default(),
                incline: 0,
                size: 100,
                open_type: 59,
                state_at_spawn: 0,
                invert_state: 0,
                parameter: 90,
                action: None,
            }])),
            WorldEvent::Doors(DoorUpdate::Move {
                id: LIFT,
                action: 2,
            }),
        ]);
        while play.shown.last().unwrap().at.with_y(0.0).length() < 50.0 {
            play.frames(1);
        }
        play.hold(&[]).lasting(1500);
        assert!(play.refused.is_empty(), "{note}: {:?}", play.refused);
        let lift = play
            .bench
            .online
            .world
            .doors()
            .lift_offset(LIFT, play.bench.now);
        let (feet, deck) = (play.shown.last().unwrap().at.y - 3.0, 4.0 + lift.unwrap());
        // Drawn up to one sample behind, however late the answers are.
        let behind = 9.0 * (0.3 + 2.0 * play.delay.as_secs_f32());
        assert!(
            (deck - behind..=deck + 0.1).contains(&feet),
            "{note}: {feet} on {deck}"
        );
    }
}

#[test]
fn following_takes_over_from_a_run_and_a_strafe() {
    for (frame, delay) in pacings() {
        let note = format!("{frame} ms frames, answers {delay} ms late");
        let mut play = Play::new(zone(10.0), 13.0, frame, delay);
        play.run_up();
        play.hold(&[Act::Forward, Act::StrafeLeft]).lasting(250);
        let friend = play.shown.last().unwrap().at + Vec3::X * 60.0;
        play.bench.online.spawn_entry(
            5,
            eq_client_core::SpawnState {
                name: "Friend".into(),
                position: world_position(friend.to_array(), 0.0),
                ..crate::bench::session::pet(5, 0)
            },
        );
        play.bench.online.select_target(Some(5));
        play.bench.follow_asked = Some(FollowAsked);
        play.hold(&[]).lasting(3000);
        assert!(play.refused.is_empty(), "{note}: {:?}", play.refused);
        let left = play.shown.last().unwrap().at.distance(friend);
        assert!(left < 25.0, "{note}: {left} from them");
    }
}

/// A generated walk: keys, headings, frame lengths and delays at random, over
/// steps, a ledge and level ground, with a new speed now and then or none.
#[test]
fn no_mix_of_keys_is_refused() {
    generated_walks(false, false);
}

#[test]
fn no_mix_of_keys_and_speeds_is_refused() {
    generated_walks(true, false);
}

#[test]
fn no_mix_of_keys_and_ducking_is_refused() {
    generated_walks(false, true);
}

/// A new speed that comes while an answer is a fifth of a second late can put
/// more into one word than any speed covers, and the session puts that right.
/// A duck is a new speed too, and so is the crouch before a jump.
fn generated_walks(speeds: bool, ducks: bool) {
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = move |below: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % below
    };
    let keys = [
        Act::Forward,
        Act::Back,
        Act::StrafeLeft,
        Act::StrafeRight,
        Act::TurnLeft,
        Act::TurnRight,
        Act::Jump,
        Act::Walk,
    ];
    for case in 0..60 {
        let mut ground = floor(0.0).to_vec();
        for step in 0..12_u8 {
            let near = 20.0 + 4.0 * f32::from(step);
            ground.extend(stretch(near, 90.0, f32::from(step + 1) * 1.5));
        }
        let collision = over_water(ground);
        let mut play = Play::new(
            collision,
            3.0,
            5 + next(40),
            [0, 50, 120][usize::try_from(next(3)).unwrap()],
        );
        play.forgives = true;
        for change in 0..40 {
            let held: Vec<_> = keys
                .into_iter()
                .filter(|act| next(10) < if *act == Act::Forward { 7 } else { 2 })
                .collect();
            play.frame = Duration::from_millis(5 + next(60));
            if speeds && next(6) == 0 {
                play.regrant([0.5, 0.7, 1.0, 1.3, 1.6][usize::try_from(next(5)).unwrap()]);
            }
            if ducks && next(4) == 0 {
                let ducked = play.bench.online.world.posture(PLAYER)
                    == Some(eq_client_core::PostureState::Ducking);
                play.duck(!ducked);
            }
            // The mouse holds the player to a heading, or lets them be.
            let mouse = next(4) == 0;
            play.bench.look = mouse.then_some(crate::Look {
                held: true,
                left: false,
            });
            play.bench.aim = mouse.then(|| crate::Pointer {
                heading: Some(f32::from(u16::try_from(next(512)).unwrap())),
                ..crate::Pointer::default()
            });
            play.hold(&held)
                .frames(1 + usize::try_from(next(12)).unwrap());
            assert!(
                play.refused.is_empty(),
                "case {case}, change {change}, {held:?}: {:?}",
                play.refused
            );
        }
        play.settled(&format!("case {case}"));
    }
}

#[test]
fn a_grant_that_ends_movement_ends_it_at_once() {
    let mut play = Play::new(zone(10.0), 13.0, 16, 0);
    play.run_up();
    play.hold(&[Act::Forward, Act::StrafeLeft]).frames(5);
    let none = MotionGrant {
        units_per_second: None,
        ..play.bench.controls.speeds()
    };
    let root = play.bench.online.world.generation().root();
    play.bench.controls.grant(none, root);
    play.frames(1);
    let stands = play.shown.last().unwrap().at;
    let session: WorldPosition = play.session.position();
    let accepted = Vec3::from_array(eq_client_core::render_position(session));
    assert!(stands.distance(accepted) < 0.01, "{stands} {accepted}");
    play.frames(20);
    assert_eq!(play.shown.last().unwrap().at, stands);
}

/// A run with a strafe goes faster than any one movement, and a jump or a turn
/// takes its name away. Tried at moments all through the time between two
/// words.
#[test]
fn a_jump_or_a_turn_out_of_a_run_and_a_strafe_is_never_refused() {
    let moments = [4, 7, 10].into_iter().flat_map(|frame| {
        [0, 200]
            .into_iter()
            .flat_map(move |delay| (200..310).step_by(13).map(move |held| (frame, delay, held)))
    });
    for (frame, delay, held) in moments {
        for keys in [
            &[Act::Forward, Act::StrafeRight, Act::Jump][..],
            &[Act::Forward, Act::TurnLeft],
            &[Act::Forward, Act::StrafeRight, Act::TurnLeft],
        ] {
            let note = format!("{frame} ms frames, answers {delay} ms late, {held} ms, {keys:?}");
            let mut play = Play::new(zone(10.0), 13.0, frame, delay);
            play.run_up();
            play.hold(&[Act::Forward, Act::StrafeRight]).lasting(held);
            let from = play.shown.len();
            play.hold(keys).lasting(200);
            // The run catches up with the diagonal at half its pace.
            if delay == 0 {
                assert_goes_on(&play, lasting(&play, 200), (RUN * 0.45, 33.5), &note);
            }
            play.lasting(400);
            assert!(play.refused.is_empty(), "{note}: {:?}", play.refused);
            if keys.contains(&Act::Jump) {
                assert_eq!(play.jumps, 1, "{note}");
                let height = |shown: &Shown| shown.at.y;
                let top = play.shown[from..].iter().map(height).fold(0.0, f32::max);
                assert!(top > 18.0, "{note}: {top}");
            }
        }
    }
}

/// The session counts a jump's rise until a sample long enough after it. A
/// jump that lands at once on a stair leaves none, and the run after it has
/// to start on the older path.
#[test]
fn a_run_after_a_jump_cut_short_by_a_stair_is_taken() {
    let mut short = 0;
    for (frame, delay) in [(16, 0), (16, 50), (33, 0), (33, 50)] {
        for at in 26..38_u8 {
            let note = format!("{frame} ms frames, answers {delay} ms late, jump {at}");
            let mut ground = floor(0.0).to_vec();
            ground.extend(stretch(40.0, 200.0, 1.5));
            let mut play = Play::new(over_water(ground), 3.0, frame, delay);
            play.run_up();
            while play.shown.last().unwrap().at.with_y(0.0).length() < 30.0 + f32::from(at) * 0.25 {
                play.frames(1);
            }
            play.hold(&[Act::Forward, Act::Jump]).frames(1);
            play.hold(&[]).lasting(100);
            short += usize::from((play.shown.last().unwrap().at.y - 4.5).abs() < 0.01);
            play.lasting(400);
            let from = play.session.position();
            play.hold(&[Act::Forward]).lasting(500);
            let to = play.session.position();
            assert!((to.x - from.x).hypot(to.y - from.y) > 5.0, "{note}");
            play.settled(&note);
        }
    }
    assert!(short > 10, "{short}");
}

/// Ground falling by `fall` a unit along the player's way.
fn slope(fall: f32) -> Vec<[[f32; 3]; 3]> {
    let along = Vec3::from_array(eq_client_core::render_vector([-1.0, 0.0, 0.0]));
    let side = Vec3::Y.cross(along) * 200.0;
    let at = |d: f32| along * d + Vec3::Y * (40.0 - fall * d);
    let [a, b, c, d] = [
        at(-200.0) - side,
        at(400.0) - side,
        at(400.0) + side,
        at(-200.0) + side,
    ]
    .map(|p| p.to_array());
    vec![[a, b, c], [a, c, d]]
}

#[test]
fn a_player_going_downhill_stays_on_the_ground_frames() {
    // The floor falls away from the feet at every frame, and only gravity
    // brings them down after it.
    let along = Vec3::from_array(eq_client_core::render_vector([-1.0, 0.0, 0.0]));
    for fall in [-0.3_f32, 0.0, 0.02, 0.05, 0.1, 0.25, 0.4] {
        for frame in [4, 7, 16, 33] {
            for delay in [0, 50] {
                let note = format!("down {fall}, {frame} ms frames, answers {delay} ms late");
                // Going up, the floor a frame clamps to is the last one's.
                let span = std::time::Duration::from_millis(frame).as_secs_f32();
                let behind = fall.abs() * 30.0 * span + 0.05;
                let ground = crate::bench::rest::with_body(over_water(slope(fall)));
                let mut play = Play::new(ground, 43.0, frame, delay);
                play.hold(&[Act::Forward]).frames(2);
                for keys in [
                    &[Act::Forward][..],
                    &[Act::Forward, Act::StrafeRight],
                    &[Act::Forward],
                    &[Act::Forward, Act::StrafeLeft],
                    &[Act::Forward],
                    &[Act::Back],
                ] {
                    play.hold(keys);
                    for _ in 0..600 / frame {
                        play.frames(1);
                        assert_eq!(play.physics(), Some(Physics::Ground), "{note}: {keys:?}");
                        let at = play.bench.drawn.translation;
                        let over = at.y - 3.0 - (40.0 - fall * at.dot(along));
                        assert!((-behind..0.9).contains(&over), "{note}: {keys:?} {over}");
                    }
                }
                play.hold(&[]);
                play.settled(&note);
            }
        }
    }
}

/// A wall that leans back, met from behind, is a floor over the feet of a body
/// whose middle has just passed it, up to five units over them, and no step
/// the session takes rises that far. The player was held there, both ways.
#[test]
fn a_player_behind_a_leaning_wall_goes_out_through_it_and_back_to_it() {
    let along = Vec3::from_array(eq_client_core::render_vector([-1.0, 0.0, 0.0]));
    let side = Vec3::Y.cross(along) * 50.0;
    for lean in [0.15_f32, 0.2, 0.25, 0.28] {
        // It goes back by `lean` for each unit up, and faces along the way.
        let foot = along * 8.0 + Vec3::Y * 38.0;
        let top = foot + (Vec3::Y - along * lean) * 60.0;
        let [a, b, c, d] = [foot - side, foot + side, top + side, top - side].map(|p| p.to_array());
        let mut ground = slope(0.0);
        ground.extend([[a, b, c], [a, c, d]]);
        for (frame, delay) in [(4, 50), (7, 0), (7, 150), (16, 50), (33, 50)] {
            let note = format!("lean {lean}, {frame} ms frames, answers {delay} ms late");
            let ground = crate::bench::rest::with_body(over_water(ground.clone()));
            let mut play = Play::new(ground, 43.0, frame, delay);
            let gone = |play: &Play| play.bench.drawn.translation.dot(along);
            play.hold(&[Act::Forward]).lasting(1500);
            let out = gone(&play);
            assert!(out > 25.0, "{note}: held at {out}");
            // From its front the same wall stops them, but for one so slanted
            // that the body runs up it.
            if lean > 0.2 {
                play.settled(&note);
                continue;
            }
            play.hold(&[Act::Back]).lasting(4000);
            let back = gone(&play);
            assert!((6.0..14.0).contains(&back), "{note}: back at {back}");
            play.hold(&[Act::Forward]).lasting(700);
            assert!(gone(&play) > back + 5.0, "{note}: held at {back}");
            play.settled(&note);
        }
    }
}

/// Something a server hangs over such a wall, a lift's platform as scenery,
/// leaves no room to rise onto it. The body jammed between the two and no key
/// got it out. It goes on over the ground at its feet, standing or ducked, and
/// up again after a duck.
#[test]
fn a_player_goes_out_through_a_leaning_wall_under_a_platform() {
    let along = Vec3::from_array(eq_client_core::render_vector([-1.0, 0.0, 0.0]));
    let side = Vec3::Y.cross(along) * 50.0;
    let foot = along * 8.0 + Vec3::Y * 38.0;
    for lean in [0.2_f32, 0.28] {
        let top = foot + (Vec3::Y - along * lean) * 60.0;
        let [a, b, c, d] = [foot - side, foot + side, top + side, top - side].map(|p| p.to_array());
        let mut ground = slope(0.0);
        ground.extend([[a, b, c], [a, c, d]]);
        for (over, tilt) in [7.0_f32, 8.0, 9.0]
            .into_iter()
            .flat_map(|over| [0.0_f32, 0.1].map(|tilt| (over, tilt)))
        {
            // Its underside, this far over the ground where the wall is met.
            let middle = along * 7.0 + Vec3::Y * (40.0 + over);
            let ahead = (along + Vec3::Y * tilt) * 30.0;
            let [a, b, c, d] = [
                middle - ahead - side,
                middle - ahead + side,
                middle + ahead + side,
                middle + ahead - side,
            ]
            .map(|p| p.to_array());
            let platform =
                eq_client_core::movement::CollisionMesh::new(vec![[a, b, c], [a, c, d]]).unwrap();
            let mut world = crate::bench::rest::with_body(over_water(ground.clone()));
            world.set_door_obstacles(vec![(88, std::sync::Arc::new(platform))]);
            for (frame, ducks) in [(16, false), (33, false), (16, true)] {
                let note = format!("lean {lean}, {over} over, tilt {tilt}, {frame} ms, {ducks}");
                let mut play = Play::new(world.clone(), 43.0, frame, 50);
                let gone = |play: &Play| play.bench.drawn.translation.dot(along);
                if ducks {
                    play.duck(true);
                }
                play.hold(&[Act::Forward]).lasting(700);
                if ducks {
                    play.hold(&[]).lasting(100);
                    play.duck(false);
                    play.hold(&[Act::Forward]);
                }
                play.lasting(1500);
                assert!(gone(&play) > 20.0, "{note}: held at {}", gone(&play));
                play.settled(&note);
            }
        }
    }
}

#[test]
fn a_jump_goes_on_a_slope_whenever_it_is_pressed() {
    // A run downhill is off its floor by a little between two falls of the
    // body, and a jump pressed then was taken from the keys and never went.
    for fall in [-0.3_f32, 0.0, 0.05, 0.1, 0.25, 0.5] {
        for keys in [
            &[][..],
            &[Act::Forward],
            &[Act::StrafeRight],
            &[Act::Forward, Act::StrafeRight],
        ] {
            for frame in [7, 16, 33] {
                for wait in (150..260).step_by(13) {
                    let ground = crate::bench::rest::with_body(over_water(slope(fall)));
                    let mut play = Play::new(ground, 43.0, frame, 0);
                    play.hold(keys).lasting(wait);
                    let mut jump = keys.to_vec();
                    jump.push(Act::Jump);
                    play.hold(&jump).frames(1);
                    play.hold(keys).lasting(700);
                    let note = format!("{keys:?} down {fall}, {frame} ms frames, at {wait} ms");
                    assert_eq!(play.jumps, 1, "{note}");
                    assert!(play.refused.is_empty(), "{note}: {:?}", play.refused);
                }
            }
        }
    }
}

/// The player asks to cross a zone line each time they enter it, on whatever
/// frames they came and whichever way they go. A server that refuses lets
/// them walk on through.
#[test]
fn a_zone_line_is_crossed_at_every_first_touch() {
    let mut failed = Vec::new();
    for wet in [true, false] {
        for thick in [0.1, 0.5, 7.0, 30.0] {
            for (heading, acts, back) in [
                (0.0, &[Act::Forward][..], &[Act::Back][..]),
                (0.0, &[Act::Back], &[Act::Forward]),
                (384.0, &[Act::StrafeLeft], &[Act::StrafeRight]),
                (
                    0.0,
                    &[Act::Forward, Act::StrafeLeft],
                    &[Act::Back, Act::StrafeRight],
                ),
            ] {
                for (frame, delay) in ground_pacings() {
                    let ground = floor(10.0);
                    let world = if wet {
                        over_water(ground.to_vec())
                    } else {
                        CollisionWorld::new(ground).unwrap()
                    };
                    let mut play = Play::facing(heading, world, 13.0, (frame, delay));
                    play.hold(acts).lasting(400);
                    let at = play.shown.last().unwrap().at.x;
                    assert_eq!(play.physics(), Some(Physics::Ground));
                    let near = at + at.signum() * 8.0;
                    let far = near + at.signum() * thick;
                    play.bench.online.regions = ZoneRegions::test_zone_line_slab(
                        near.min(far),
                        near.max(far),
                        ZoneLine::Reference(7),
                    );
                    let mut asked = Vec::new();
                    for way in [acts, back, acts] {
                        play.hold(way).lasting(1000);
                        play.bench.controls.crossing_resolved();
                        let past = |play: &Play| {
                            let from_middle =
                                play.shown.last().unwrap().at.x - f32::midpoint(near, far);
                            from_middle.abs() > thick / 2.0 + 5.0
                        };
                        for _ in 0..lasting(&play, 5000) {
                            if past(&play) {
                                break;
                            }
                            play.frames(1);
                        }
                        asked.push(play.crossed.len());
                    }
                    if asked != [1, 2, 3] {
                        failed.push(format!(
                            "wet {wet}, {thick} thick, {acts:?}, {frame} ms frames, answers {delay} ms late: {asked:?}"
                        ));
                    }
                }
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// The lake with a zone line in it that marks water of its own, or none, as
/// the way from Dagnor's Cauldron to Kedge Keep.
#[derive(Clone, Copy)]
struct Lined {
    low: f32,
    high: f32,
    wet: bool,
}

impl Lined {
    fn holds(self, point: Vec3) -> bool {
        (self.low..self.high).contains(&point.x)
    }

    fn regions(self) -> ZoneRegions {
        ZoneRegions::test_zone_line_slab(self.low, self.high, ZoneLine::Reference(7))
    }
}

impl Liquids for Lined {
    fn surface_water_identity(&self, point: Vec3) -> Option<usize> {
        Water
            .surface_water_identity(point)
            .filter(|_| !self.holds(point))
    }
    fn surface_water_below(
        &self,
        origin: Vec3,
        bottom: f32,
        water: SurfaceRegion,
        region: usize,
    ) -> Option<f32> {
        Water
            .surface_water_below(origin, bottom, water, region)
            .filter(|_| !self.holds(origin))
    }
    fn surface_region(&self, point: Vec3) -> Option<SurfaceRegion> {
        Water.surface_region(point).filter(|_| !self.holds(point))
    }
    fn surface_segment(&self, from: Vec3, to: Vec3, water: SurfaceRegion) -> bool {
        Water.surface_segment(from, to, water)
            && !self.holds(from)
            && self.line_entry(from, to).is_none()
    }
    fn liquid_at(&self, point: Vec3) -> Option<Liquid> {
        Water
            .liquid_at(point)
            .filter(|_| self.wet || !self.holds(point))
    }
    fn passes_through(&self, from: Vec3, to: Vec3, liquid: Liquid) -> bool {
        liquid == Liquid::Water && (self.liquid_at(from).is_some() || self.liquid_at(to).is_some())
    }
    fn region_known(&self, point: Vec3) -> bool {
        point.is_finite()
    }
    fn segment_known(&self, from: Vec3, to: Vec3) -> bool {
        from.is_finite() && to.is_finite()
    }
    fn first_outside(&self, from: Vec3, to: Vec3, liquid: Liquid) -> Option<std::ops::Range<f64>> {
        if self.wet {
            return Water.first_outside(from, to, liquid);
        }
        if self.liquid_at(from).is_none() {
            return Some(0.0..1.0);
        }
        let at = |edge: f32| f64::from((edge - from.x) / (to.x - from.x));
        let (near, far) = if to.x > from.x {
            (at(self.low), at(self.high))
        } else {
            (at(self.high), at(self.low))
        };
        let above = Water.first_outside(from, to, liquid);
        if (0.0..1.0).contains(&near) && above.as_ref().is_none_or(|above| near < above.start) {
            return Some(near..far.min(1.0));
        }
        above
    }
    fn line_entry(&self, from: Vec3, to: Vec3) -> Option<Vec3> {
        self.regions()
            .zone_line_entry(from.to_array(), to.to_array())
            .map(Vec3::from_array)
    }
    fn water_surface_exit(&self, from: Vec3, to: Vec3) -> bool {
        Water.water_surface_exit(from, to) && !self.holds(from) && !self.holds(to)
    }
    fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn Liquids>> {
        None
    }
}

/// On the bottom, clear of it and at the surface.
#[test]
fn a_swimmer_crosses_a_zone_line_that_marks_water_or_none() {
    let mut failed = Vec::new();
    for wet in [true, false] {
        for up in [3.0, 5.0, 12.0, 58.0, 59.5, 62.0] {
            for (heading, acts) in [
                (0.0, &[Act::Forward][..]),
                (0.0, &[Act::Forward, Act::StrafeLeft]),
                (32.0, &[Act::Forward]),
            ] {
                for (frame, delay) in ground_pacings() {
                    for near in [6.3, 17.9] {
                        let line = Lined {
                            low: near,
                            high: near + 6.0,
                            wet,
                        };
                        let world = CollisionWorld::new(floor(-60.0))
                            .unwrap()
                            .with_liquids(line)
                            .with_swim_origin(3.0);
                        let mut play = Play::facing(heading, world, up - 60.0, (frame, delay));
                        play.bench.online.regions = line.regions();
                        play.hold(acts);
                        for _ in 0..lasting(&play, 8000) {
                            if !play.crossed.is_empty() {
                                break;
                            }
                            play.frames(1);
                        }
                        if play.crossed.len() != 1 || !play.refused.is_empty() {
                            failed.push(format!(
                                "wet {wet}, {up} up, {heading}, {acts:?}, line at {near}, {frame} ms frames, answers {delay} ms late: {:?} at {}",
                                play.refused,
                                play.shown.last().unwrap().at
                            ));
                        }
                    }
                }
            }
        }
    }
    assert!(failed.is_empty(), "{} {failed:#?}", failed.len());
}

#[test]
fn a_walking_pace_climbs_a_ladder_as_the_connection_allows_it() {
    use crate::bench::ladder::{TOP, scene};
    for (frame, delay) in [(4, 0), (16, 0), (16, 200), (50, 50)] {
        let (_, world) = scene(10.0, false);
        let mut play = Play::facing(0.0, world, 3.0, (frame, delay));
        play.hold(&[Act::Forward, Act::Walk]);
        let up = (0..80).any(|_| {
            play.lasting(500);
            play.shown.last().unwrap().at.y > TOP + 2.9
        });
        let at = play.shown.last().unwrap().at;
        assert!(up, "{frame} ms frames, answers {delay} ms late: {at}");
        assert!(play.refused.is_empty(), "{:?}", play.refused);
    }
}

/// Where the session's answers stop, the player stops within the result
/// wait and the session's shortest interval, and goes on when they come.
#[test]
fn a_player_stops_where_the_answers_stop_and_goes_on_when_they_come() {
    let along = Vec3::from_array(eq_client_core::render_vector([-1.0, 0.0, 0.0]));
    for (frame, most) in [(16_u64, 320_u128), (7, 320), (49, 350), (100, 350)] {
        for short in 60..76 {
            let note = format!("{short} frames, then none answered at {frame} ms");
            let mut play = Play::new(zone(10.0), 13.0, 16, 5);
            play.hold(&[Act::Forward]).frames(short);
            // From here no answer comes.
            play.delay = Duration::from_secs(600);
            let stalled = play.bench.now;
            play.frame = Duration::from_millis(frame);
            let mut moved_until = stalled;
            for _ in 0..1500 / frame {
                let before = play.bench.drawn.translation;
                play.frames(1);
                let step = (play.bench.drawn.translation - before).dot(along);
                assert!(step > -0.001, "{note}: {step}");
                if step > 0.001 {
                    moved_until = play.bench.now;
                }
            }
            let lasted = moved_until.duration_since(stalled).as_millis();
            assert!(lasted <= most, "{note}: went on for {lasted} ms");
            // The answers come after all.
            let now = play.bench.now;
            for answer in &mut play.answers {
                answer.due = now;
            }
            play.delay = Duration::from_millis(5);
            play.frame = Duration::from_millis(16);
            for turn in 0..40 {
                let before = play.bench.drawn.translation;
                play.frames(1);
                let step = (play.bench.drawn.translation - before).dot(along);
                assert!(step > -0.001, "{note}: {step}");
                assert!(turn < 20 || step > 0.4, "{note}: {step} at frame {turn}");
            }
            assert!(play.refused.is_empty(), "{note}: {:?}", play.refused);
        }
    }
}
