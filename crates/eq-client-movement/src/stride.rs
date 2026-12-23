//! The ordinary path a frame at a time, for a player already on the move.
//!
//! The ground frame shows the player a place it may still have to tell, and
//! the ordinary path starts from the place the session has. A player who
//! jumped, ran off a ledge or added a strafe therefore used to stand still
//! until the session had it all, a tenth of a second or more. Now the
//! ordinary path goes on from the place the player is shown. It steps each
//! frame over that frame's own time and only its word to the session waits,
//! as often as the session takes one. One sample may so hold a piece of the
//! run and a piece of what came after it; it goes by the name of the newest
//! movement whose speed covers it all.
//!
//! It ends when the player rests, or when something it does not move them by
//! takes over ([`Physics::Stride`]): it stands, tells what it owes, and once
//! the session has that, the next owner starts from there.
//!
//! [`Physics::Stride`]: eq_client_core::movement::physics::Physics::Stride

use super::enter::Entered;
use super::ready::Ready;
use super::{
    Controls, DiagonalAlong, DiagonalIntent, Drawn, Duration, GrantedControls, Held, InputReads,
    InputWrites, Instant, JUMP_CYCLE_DURATION, Landing, LiquidBasis, MAX_CYCLE_DURATION,
    MovementMode, MovementRequest, PendingKind, START_CYCLE_DURATION, Segment, SentYaw, Stamp,
    StepCommand, Support, Vec3, VerticalPhysics, VisualMotion, boats, gate, observe_landing,
};
use eq_client_core::movement::{CarrierSample, MAX_GROUNDED_STEP, climb_reach, program_steps};
use eq_client_core::{ClientCommand, HeadingUpdate, WorldPosition, render_position};
use std::cmp::Ordering;

/// How much of the session's own rounding a sample may lean on.
const ROUNDING: f32 = 0.005;

/// The least part of a step that is taken while the run catches up with what
/// a faster diagonal covered, so the player slows for a moment rather than
/// stops. The word waits for the run meanwhile.
const CATCHING_UP: f32 = 0.5;

/// A place the session may judge the next sample from.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Basis {
    /// When the player was there.
    pub at: Instant,
    /// Where that is.
    pub place: WorldPosition,
    /// How far the player could have run from then until `until`.
    pub ran: f32,
    pub until: Instant,
}

/// A movement a sample may be named by, and the speeds it was made at.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Name {
    pub mode: MovementMode,
    pub speed: f32,
    /// A diagonal's speed to the side.
    pub lateral: f32,
}

impl Name {
    /// A step of this mode at this speed, or at the diagonal's own.
    pub(crate) fn of(mode: MovementMode, speed: f32, diagonal: Option<DiagonalIntent>) -> Self {
        let (speed, lateral) = diagonal
            .filter(|_| matches!(mode, MovementMode::GroundedDiagonal(_)))
            .map_or((speed, 0.0), |diagonal| {
                (diagonal.longitudinal, diagonal.lateral)
            });
        Self {
            mode,
            speed,
            lateral,
        }
    }

    /// The same at the slower of its speeds and the granted ones, with the
    /// run at this speed. The run's own speed is asked for apart.
    fn slowed(self, granted: &GrantedControls, run: Option<f32>) -> Self {
        let (speed, lateral) = match self.mode {
            MovementMode::Walk => (granted.walk_speed, None),
            MovementMode::Backward => (granted.backward_speed, None),
            MovementMode::Strafe(pace) => (granted.strafe(pace), None),
            MovementMode::GroundedDiagonal(diagonal) => (
                match diagonal.along {
                    DiagonalAlong::Run => run,
                    DiagonalAlong::Walk => granted.walk_speed,
                    DiagonalAlong::Backward { .. } => granted.backward_speed,
                },
                granted.diagonal_rates.for_mode(diagonal),
            ),
            _ => (run, None),
        };
        let slower = |had: f32, granted: Option<f32>| granted.map_or(had, |rate| had.min(rate));
        Self {
            speed: slower(self.speed, speed),
            lateral: slower(self.lateral, lateral),
            ..self
        }
    }

    /// The fastest it goes across the ground.
    pub(crate) fn fastest(self) -> f32 {
        self.speed.hypot(self.lateral)
    }
}

/// One step, before it is taken.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Asked {
    pub name: Name,
    pub from: Vec3,
    /// Where it ends.
    pub to: WorldPosition,
    /// The run's speed now.
    pub run: f32,
    /// How high the body steps in one program step, and None where a jump or
    /// a lift takes it up.
    pub climb: Option<f32>,
    pub heading: HeadingUpdate,
    /// The step starts a jump.
    pub jumps: bool,
}

/// One step that was taken.
#[derive(Clone, Copy, Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "each says one independent thing of the step"
)]
pub(crate) struct Taken {
    pub name: Name,
    pub from: Vec3,
    pub to: WorldPosition,
    pub heading: HeadingUpdate,
    pub asked: bool,
    /// The step turned the player or moved them.
    pub moved: bool,
    pub support: Option<u8>,
    pub boat_sample: Option<CarrierSample>,
    /// The boat the step ended on.
    pub boat: Option<boats::Riding>,
    pub vertical_speed: Option<f32>,
    /// The step started a jump.
    pub jumped: bool,
    /// The step ended in water or in a zone line it met.
    pub entered: bool,
}

/// What was done since the session was last told.
#[derive(Clone, Debug)]
struct Untold {
    /// The movements made, oldest first, each once.
    names: Vec<Name>,
    last: Taken,
    heading: HeadingUpdate,
    asked: bool,
    moved: bool,
    support: Option<u8>,
    jumped: bool,
}

/// A player the ordinary path moves each frame.
#[derive(Clone, Debug)]
pub struct Stride {
    /// Where the player is.
    pub(crate) place: WorldPosition,
    /// Where the session may have the player, oldest first. The last is
    /// where it was told they are.
    bases: Vec<Basis>,
    untold: Option<Untold>,
    /// The hardest landing not yet told.
    landing: Option<Landing>,
    /// The last step ended where another owner takes over.
    arrived: bool,
    /// How fast the last step went across the ground.
    speed: f32,
    /// The last ground frame the mouse gave its heading.
    pub(crate) snapped: Option<Instant>,
}

fn across(from: WorldPosition, to: WorldPosition) -> f32 {
    (to.x - from.x).hypot(to.y - from.y)
}

impl Basis {
    /// Counts the run on to now, at the speed it has.
    fn pass(&mut self, run: f32, now: Instant) {
        self.ran += run * now.saturating_duration_since(self.until).as_secs_f32();
        self.until = self.until.max(now);
    }

    fn seconds(&self, now: Instant) -> f32 {
        now.saturating_duration_since(self.at)
            .min(MAX_CYCLE_DURATION)
            .as_secs_f32()
    }

    /// Whether the session takes a sample from here to `to` by this name.
    fn covers(&self, name: Name, asked: &Asked, now: Instant) -> bool {
        let seconds = self.seconds(now);
        match name.mode {
            MovementMode::GroundedDiagonal(diagonal) => diagonal.admits_with_heading(
                self.place,
                asked.to,
                asked.heading,
                name.speed,
                name.lateral,
                seconds,
            ),
            MovementMode::Forward | MovementMode::Fall => {
                across(self.place, asked.to) <= self.reach(asked.run, now)
            }
            _ => across(self.place, asked.to) <= name.speed * seconds + ROUNDING,
        }
    }

    /// How far a run comes from here by now.
    fn reach(&self, run: f32, now: Instant) -> f32 {
        let longest = if now.saturating_duration_since(self.at) > MAX_CYCLE_DURATION {
            run * MAX_CYCLE_DURATION.as_secs_f32()
        } else {
            f32::INFINITY
        };
        self.ran.min(longest) + ROUNDING
    }
}

impl Stride {
    /// Goes on from `place`, which is the last of these, or a frame that
    /// told the session nothing new.
    pub(crate) const fn new(place: WorldPosition, bases: Vec<Basis>) -> Self {
        Self {
            place,
            bases,
            untold: None,
            landing: None,
            arrived: false,
            speed: 0.0,
            snapped: None,
        }
    }

    /// When the session was last told where the player is.
    fn told(&self) -> Option<Instant> {
        self.bases.last().map(|basis| basis.at)
    }

    /// When the session was told of the place the player is at, where they
    /// go on from it on the way they had.
    pub(crate) fn all_told(&self) -> Option<Instant> {
        self.told()
            .filter(|_| self.untold.is_none() && !self.arrived)
    }

    /// How fast a word told now by this name has the player go across the
    /// ground: as the last step did, and no faster than the name goes and
    /// the session measures from any place it may have them at.
    fn pace(&self, mode: MovementMode, run: f32, now: Instant) -> Vec3 {
        let fastest = self
            .untold
            .iter()
            .flat_map(|untold| &untold.names)
            .find(|name| name.mode == mode)
            .map_or(run, |name| name.fastest());
        self.bases
            .iter()
            .map(|basis| {
                let seconds = now.saturating_duration_since(basis.at).as_secs_f32();
                (self.scene() - Vec3::from_array(render_position(basis.place))).with_y(0.0)
                    / seconds.max(f32::EPSILON)
            })
            .min_by(|one, other| one.length().total_cmp(&other.length()))
            .unwrap_or(Vec3::ZERO)
            .clamp_length_max(self.speed.min(fastest))
    }

    /// Where the player is, in the scene.
    fn scene(&self) -> Vec3 {
        Vec3::from_array(render_position(self.place))
    }

    /// Whether every place the session may have the player at has this
    /// heading, which it takes a combined diagonal by.
    pub(crate) fn heads(&self, heading: f32) -> bool {
        self.bases
            .iter()
            .all(|basis| basis.place.heading.partial_cmp(&heading) == Some(Ordering::Equal))
    }

    /// Whether a jump waits for the session's next word. It counts a jump's
    /// rise from the sample before, so one that leaves long after that would
    /// still climb when the session thinks it over.
    pub(crate) fn holds_jump(&self, now: Instant) -> bool {
        self.told()
            .is_some_and(|at| now.saturating_duration_since(at) > START_CYCLE_DURATION)
    }

    /// The names the sample may go by if this step joins it, newest first.
    fn names(&self, asked: &Asked) -> impl Iterator<Item = Name> {
        let untold = self.untold.iter().flat_map(|untold| &untold.names);
        // The session takes no combined diagonal that holds a jump.
        let jumps = asked.jumps || self.untold.as_ref().is_some_and(|untold| untold.jumped);
        let (step, run) = (asked.name, asked.run);
        let forward = Name {
            mode: MovementMode::Forward,
            speed: run,
            lateral: 0.0,
        };
        std::iter::once(step)
            .chain(untold.rev().copied())
            .chain([forward])
            .filter(move |name| !(jumps && matches!(name.mode, MovementMode::GroundedDiagonal(_))))
    }

    /// Whether the sample would fall with this step in it.
    fn falls(&self, mode: MovementMode, to: WorldPosition) -> bool {
        mode == MovementMode::Fall
            || self.untold.as_ref().is_some_and(|untold| {
                untold
                    .names
                    .iter()
                    .any(|name| name.mode == MovementMode::Fall)
            })
            || self
                .bases
                .iter()
                .any(|basis| basis.place.z - to.z > MAX_GROUNDED_STEP)
    }

    /// The name the sample goes by, or None where no speed covers it.
    fn name(&self, asked: &Asked, now: Instant) -> Option<MovementMode> {
        let covers = |name: Name| {
            self.bases
                .iter()
                .all(|basis| basis.covers(name, asked, now))
        };
        if self.falls(asked.name.mode, asked.to) {
            let fall = Name {
                mode: MovementMode::Fall,
                ..asked.name
            };
            return covers(fall).then_some(MovementMode::Fall);
        }
        self.names(asked)
            .find(|name| covers(*name))
            .map(|name| name.mode)
    }

    /// How much of this step the session would take with what it has not been
    /// told, from none to all of it.
    pub(crate) fn share(&mut self, asked: &Asked, now: Instant) -> f32 {
        for basis in &mut self.bases {
            basis.pass(asked.run, now);
        }
        let falls = self.falls(asked.name.mode, asked.to);
        let climbs = asked.climb.is_none_or(|per_step| {
            self.bases.iter().all(|basis| {
                let reach = if falls {
                    MAX_GROUNDED_STEP
                } else {
                    climb_reach(per_step, program_steps(basis.seconds(now)))
                };
                asked.to.z - basis.place.z <= reach
            })
        });
        if !climbs {
            return 0.0;
        }
        if self.name(asked, now).is_some() {
            return 1.0;
        }
        let from = eq_client_core::world_position(asked.from.to_array(), 0.0);
        let (dx, dy) = (asked.to.x - from.x, asked.to.y - from.y);
        let step = dx * dx + dy * dy;
        if step <= f32::EPSILON {
            return 1.0;
        }
        // The run catches up in a small part of the time a word may wait.
        let least = if self.told().is_some_and(|at| {
            now.saturating_duration_since(at) + 2 * JUMP_CYCLE_DURATION < MAX_CYCLE_DURATION
        }) {
            CATCHING_UP
        } else {
            0.0
        };
        let share = self.bases.iter().fold(1.0, |share: f32, basis| {
            // The farthest point of the step within the run's reach.
            let (px, py) = (from.x - basis.place.x, from.y - basis.place.y);
            let along = px * dx + py * dy;
            let reach = basis.reach(asked.run, now);
            let room = along * along - step * (px * px + py * py - reach * reach);
            share.min(((room.max(0.0).sqrt() - along) / step).clamp(0.0, 1.0))
        });
        share.max(least)
    }

    /// Takes a step.
    fn take(&mut self, step: &Taken, seconds: f32) {
        self.place = step.to;
        self.speed = (self.scene() - step.from).with_y(0.0).length() / seconds.max(f32::EPSILON);
        self.arrived |= step.entered || step.boat.is_some();
        // The session may still have the player from before that frame.
        let snapped = self
            .snapped
            .is_some_and(|at| self.bases.iter().any(|basis| basis.at <= at));
        let untold = self.untold.get_or_insert_with(|| Untold {
            names: Vec::new(),
            last: *step,
            heading: if snapped {
                HeadingUpdate::Snapshot
            } else {
                step.heading
            },
            asked: false,
            moved: false,
            support: None,
            jumped: false,
        });
        untold.last = *step;
        if step.heading == HeadingUpdate::Snapshot {
            untold.heading = step.heading;
        }
        untold.asked |= step.asked;
        untold.moved |= step.moved;
        untold.support = step.support.or(untold.support);
        untold.jumped |= step.jumped;
        if step.moved || step.name.mode == MovementMode::Fall {
            // The slower of its speeds, where it changed on the way.
            let slower = untold
                .names
                .iter()
                .filter(|name| name.mode == step.name.mode)
                .fold(step.name, |slower, name| Name {
                    speed: slower.speed.min(name.speed),
                    lateral: slower.lateral.min(name.lateral),
                    ..slower
                });
            untold.names.retain(|name| name.mode != step.name.mode);
            untold.names.push(slower);
        }
    }

    /// Names what was done by speeds the session may already have taken back.
    pub(crate) fn slow(&mut self, granted: &GrantedControls, run: Option<f32>) {
        for name in self.untold.iter_mut().flat_map(|untold| &mut untold.names) {
            *name = name.slowed(granted, run);
        }
    }

    /// Keeps the hardest landing.
    fn land(&mut self, landing: Landing) {
        if self
            .landing
            .is_none_or(|kept| kept.fall_distance < landing.fall_distance)
        {
            self.landing = Some(landing);
        }
    }

    /// The word the session is owed, once it is due. A diagonal goes faster
    /// than the run, so where a jump or a turn has taken its name away the
    /// word waits the frame or two until the run comes as far.
    fn request(&mut self, run: f32, now: Instant) -> Option<MovementRequest> {
        for basis in &mut self.bases {
            basis.pass(run, now);
        }
        let untold = self.untold.as_ref()?;
        let told = self.told()?;
        let least = if self.arrived || untold.jumped {
            JUMP_CYCLE_DURATION
        } else {
            START_CYCLE_DURATION
        };
        if now.saturating_duration_since(told) < least {
            return None;
        }
        let step = untold.last;
        let asked = Asked {
            name: untold.names.last().copied().unwrap_or(Name {
                mode: MovementMode::Forward,
                ..step.name
            }),
            from: step.from,
            to: self.place,
            run,
            climb: None,
            heading: untold.heading,
            jumps: untold.jumped,
        };
        let mode = match self.name(&asked, now) {
            Some(mode) => mode,
            None if now.saturating_duration_since(told) < MAX_CYCLE_DURATION => return None,
            // No later word would cover it either: the session puts it right.
            None if self.falls(asked.name.mode, asked.to) => MovementMode::Fall,
            None => MovementMode::Forward,
        };
        Some(MovementRequest {
            mode,
            position: self.place,
            heading: untold.heading,
            support: step
                .boat_sample
                .map(Support::Spawn)
                .or(untold.support.map(Support::Door)),
            vertical_speed: step.vertical_speed,
            history: None,
            asked: untold.asked,
            deflected: false,
        })
    }
}

impl Controls {
    /// The place the next step starts from: where the stride has the player,
    /// else where the session does.
    pub(crate) fn stands(&self, accepted: WorldPosition) -> WorldPosition {
        self.stride.as_ref().map_or(accepted, |stride| stride.place)
    }

    /// Takes the session's answer to a stride's word. False where no stride
    /// waited for it.
    pub(crate) fn stride_answered(&mut self, position: WorldPosition, refused: bool) -> bool {
        let Some(stride) = self.stride.as_ref() else {
            return false;
        };
        if refused
            || stride
                .bases
                .last()
                .is_none_or(|told| told.place != position)
        {
            self.stride = None;
            self.stand_at(position);
        } else if stride.arrived && stride.untold.is_none() {
            // The body waits where another owner takes it on, a boat's deck,
            // water or a zone line, and the session has it there now.
            self.stride = None;
            return self.carrier.boat.is_none();
        }
        true
    }

    /// Whether the session still counts the last jump's rise, going by the
    /// last sample it was told, and so takes no combined diagonal and no
    /// ground frame. A player who rests tells it nothing, so it can still
    /// count long after the jump.
    pub(crate) fn counts_jump(&self, physics: VerticalPhysics) -> bool {
        // It counts by the whole speed, whatever weighs on the jump.
        let rises =
            physics.jump_speed / (physics.gravity * self.granted.jump_factor).max(f32::EPSILON);
        self.vertical
            .last_jump
            .zip(self.sample.told)
            .is_some_and(|(jump, told)| told.saturating_duration_since(jump).as_secs_f32() < rises)
    }

    /// Whether the player is shown ahead of the place the session has told.
    pub(crate) fn leads(&self) -> bool {
        self.ground.active() || self.stride.is_some()
    }

    /// Gives up the place the player is shown ahead at: the next frame draws
    /// them where the session has them.
    pub(crate) fn stop_leading(&mut self) {
        let leads = self.leads();
        self.display.restore_preview |= leads;
        self.display.restore_translation |= self.has_translation_playhead() || leads;
        self.ground.retire();
        self.stride = None;
    }
}

/// Whether the stride goes on this frame, or there is none. One that does
/// not stands, and ends once the session has all of it.
pub(crate) fn goes_on(
    controls: &mut Controls,
    session: Option<u64>,
    now: Instant,
    may: bool,
) -> bool {
    let Some(stride) = controls.stride.as_ref() else {
        return true;
    };
    if may && !stride.arrived {
        return true;
    }
    if stride.untold.is_none() && controls.sample.pending.is_none() {
        controls.stride = None;
        return true;
    }
    if controls.liquid_basis(session, now) == LiquidBasis::Unconfirmed {
        controls.pause_prediction();
    }
    // The time it stands is not made up for later.
    controls.sample.last_sent = Some(now);
    controls.sample.held = Some(Held::Waiting);
    false
}

/// The time the next step covers. None where the stride may not step.
pub(crate) fn gate(
    controls: &mut Controls,
    session: Option<u64>,
    now: Instant,
) -> Option<Duration> {
    let waits = controls
        .sample
        .pending
        .is_some_and(|pending| pending.kind != PendingKind::Move);
    if controls.liquid_basis(session, now) == LiquidBasis::Unconfirmed {
        controls.pause_prediction();
        controls.sample.held = Some(Held::Waiting);
        return None;
    }
    let elapsed = controls
        .sample
        .last_sent
        .map_or(Duration::ZERO, |at| now.saturating_duration_since(at));
    if waits || elapsed.is_zero() {
        controls.sample.last_sent = Some(now);
        controls.sample.held = Some(Held::Waiting);
        return None;
    }
    Some(elapsed)
}

/// A frame with nothing to move ends the stride, once the session has it all.
pub(crate) fn rest(controls: &mut Controls, now: Instant) {
    if let Some(stride) = controls.stride.as_mut() {
        stride.speed = 0.0;
    }
    if controls.sample.pending.is_none()
        && let Some(told) = controls
            .stride
            .as_ref()
            .filter(|stride| stride.untold.is_none())
            .map(Stride::told)
    {
        controls.stride = None;
        controls.sample.last_accepted = told.unwrap_or(now);
    }
    controls.sample.last_sent = Some(now);
}

/// Takes the step and shows it: the player is drawn at its end once the
/// frame's own time has played.
pub(crate) fn take(
    controls: &mut Controls,
    drawn: Drawn,
    (now, delta): (Instant, Option<Duration>),
    step: &Taken,
) {
    let Some(stride) = controls.stride.as_mut() else {
        return;
    };
    stride.take(step, controls.sample.sent_span);
    let delta = delta.unwrap_or(Duration::ZERO).as_secs_f32();
    let waits = if stride.arrived {
        let since = stride
            .told()
            .map_or(Duration::ZERO, |at| now.saturating_duration_since(at));
        (JUMP_CYCLE_DURATION.saturating_sub(since) + START_CYCLE_DURATION).as_secs_f32() + delta
    } else {
        0.0
    };
    controls.sample.moving |= step.moved;
    let to = Drawn {
        translation: Vec3::from_array(render_position(step.to)),
        rotation: glam::Quat::from_rotation_y(eq_client_core::render_heading(
            controls.turn.facing.unwrap_or(step.to.heading),
        )),
        ..drawn
    };
    // The next owner's first step waits for the session to have the body here
    // and for that owner's own first cycle. Until then the body is shown
    // coming to its place, slower, rather than standing still.
    let span = controls.sample.sent_span + waits;
    let mut pose = controls.display.sample_pose.take();
    if let Some(pose) = pose.as_mut().filter(|_| waits > 0.0) {
        pose.clear_positions();
    }
    let segment = Segment {
        to,
        span,
        snap: true,
        follow_heading: controls.turn.sent_yaw != SentYaw::Ordinary,
        pose,
    };
    let from = Drawn {
        translation: step.from,
        ..drawn
    };
    let mut visual = match controls.display.visual.as_ref() {
        Some(visual) if visual.played() => visual.restart(from, segment),
        _ => VisualMotion::start(from, segment),
    };
    visual.elapsed = (controls.sample.sent_span - delta).max(0.0);
    controls.display.visual = Some(visual);
    controls.display.preview = None;
    controls.display.restored_translation = None;
    controls.sample.release_sample = false;
}

/// Keeps a landing for the word that tells it.
pub(crate) fn land(controls: &mut Controls, landing: Landing) {
    if let Some(stride) = controls.stride.as_mut() {
        stride.land(landing);
    }
}

/// Tells the session where the stride has the player, as often as it takes
/// one: once it has answered the last, a tenth of a second after it, or
/// sooner after a jump and where another owner waits.
pub(crate) fn report(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
) {
    let now = settled.now;
    let run = writes.controls.run_speed();
    if writes.controls.sample.pending.is_some() {
        return;
    }
    let Some(request) = writes
        .controls
        .stride
        .as_mut()
        .and_then(|stride| stride.request(run, now))
    else {
        return;
    };
    if !gate::settle_fall(reads, writes) {
        return;
    }
    let InputWrites {
        outbox,
        controls,
        said,
        ..
    } = writes;
    let (position, mode) = (request.position, request.mode);
    let sent = outbox.post(reads.online.world(), |stamp| {
        ClientCommand::Step(
            Stamp {
                session_id: stamp.session_id,
                created: now,
            }
            .on(StepCommand::Move(request)),
        )
    });
    if let Err(reason) = sent {
        controls.send_failed(reason);
        controls.sample.held = Some(Held::Refused);
        return;
    }
    controls.wait_for(entered.session_id, now, PendingKind::Move);
    let Some(stride) = controls.stride.as_mut() else {
        return;
    };
    controls.sample.pace = stride.pace(mode, run, now);
    let untold = stride.untold.take();
    // One that says the player moved is owed another that says they stopped.
    let moves = stride.bases.iter().any(|told| told.place != position)
        || untold.as_ref().is_some_and(|untold| untold.moved);
    stride.bases = vec![Basis {
        at: now,
        place: position,
        ran: 0.0,
        until: now,
    }];
    let landing = stride.landing.take();
    controls.sample.moving = moves;
    if let Some(boat) = untold.and_then(|untold| untold.last.boat) {
        controls.carrier.boat_pending = Some((now, Some(boat)));
    }
    if let Some(landing) = landing
        && let Some(world) = settled.own_world.as_ref().or(reads.collision)
        && let Some((body, _)) = reads.spawned.as_ref()
    {
        let feet = Vec3::from_array(render_position(position)) - Vec3::Y * body.feet_offset;
        controls.vertical.unreported = observe_landing(
            landing,
            entered.client,
            world,
            feet,
            reads.online.world(),
            *outbox,
            reads.qol,
            said,
        );
    }
}
