//! Completed native dry frames; prediction and local admission remain separate.
use super::choice::Why;
use super::stride::{Basis, Stride};
use super::{
    Controls, DiagonalAlong, Drawn, Held, LiquidBasis, MOVE_RESULT_WAIT, MotionInput, PendingKind,
    PlayerBody, START_CYCLE_DURATION, StrafeSide, TURN_RATE, TapBuffer, VisualMotion, arc, boats,
    headroom, pose, stop_at_zone_line, turn_cap, turn_toward,
};
use eq_client_assets::ui::InstalledClient;
use eq_client_core::movement::MotionCommand;
use eq_client_core::movement::physics::State;
use eq_client_core::{
    ClientCommand, GroundState, HeadingUpdate, MovementMode, MovementRequest, PostureState,
    StepCommand, WorldPosition,
    movement::{
        CollisionWorld, GroundMotion, MAX_GROUNDED_STEP, MIN_SAMPLE_INTERVAL, Push,
        VerticalPhysics, climb_reach, program_steps,
    },
    stamp::{Stamp, Stamped},
    world::ClientWorld,
    world_position,
};
use glam::{Quat, Vec2, Vec3};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

// Normal queue refusal bounds this much earlier. Keeping identities is needed
// to retire delayed receipts without playing their distance for a second time.
const MAX_OBSERVATIONS: usize = 4096;

// Host scheduling only, by the ordinary guard's own minimum.
// Each genuine completed Move still passes that guard; this is not permission
// to accept a queued observation or spend its time twice.
const ORDINARY_OBSERVATION_INTERVAL: Duration = eq_client_core::movement::MIN_SAMPLE_INTERVAL;

// The session counts its intervals in single precision.
const CLOCK: Duration = Duration::from_millis(1);

/// One completed observation of the ground simulation: where the body is,
/// how it moves and how it is drawn.
#[derive(Clone, Copy)]
pub struct Frame {
    /// When the frame was observed.
    pub at: Instant,
    /// The ground simulation's state at the frame.
    pub motion: GroundMotion,
    // The explicit basis used by this observation, retained through receipts.
    feet_offset: f32,
    /// The body's world position and heading.
    pub position: WorldPosition,
    /// The movement whose keys are held, or a run where none are.
    mode: MovementMode,
    /// The ground state sent with the frame.
    pub state: GroundState,
    /// Where the body is drawn.
    pub drawn: Drawn,
    /// The drawn point's velocities, for the animation.
    pub pose: pose::Snapshot,
    /// Whether the drawn model turns to the frame's heading.
    pub follows: bool,
    /// The heading update sent with the frame.
    pub heading: HeadingUpdate,
    /// The heading the body faces, which a held turn may keep apart from the
    /// sent heading.
    pub facing: f32,
    /// The carrier the body rides, when it rides one.
    pub carrier: Option<boats::Riding>,
    support: Option<eq_client_core::movement::CarrierSample>,
    /// The frame only faces its heading at the session's own point, and is
    /// sent as a turn, which names no point.
    turn: bool,
}

impl Frame {
    /// Engine-free resting fixture, without session or movement admission.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn resting_for_test(at: Instant, origin: Vec3, feet_offset: f32) -> Option<Self> {
        Self::observed(
            at,
            GroundMotion::new(origin - Vec3::Y * feet_offset)?,
            feet_offset,
            (0.0, 0.0),
            None,
            HeadingUpdate::Rate,
            false,
        )
    }

    pub(crate) fn observed(
        at: Instant,
        motion: GroundMotion,
        feet_offset: f32,
        (heading, facing): (f32, f32),
        held: Option<MovementMode>,
        update: HeadingUpdate,
        follows: bool,
    ) -> Option<Self> {
        let origin = motion.feet() + Vec3::Y * feet_offset;
        let velocity = world_position(motion.velocity().to_array(), 0.);
        let state = GroundState::new([velocity.x, velocity.y], held.is_some()).ok()?;
        Some(Self {
            at,
            motion,
            feet_offset,
            position: world_position(origin.to_array(), heading),
            mode: held.unwrap_or(MovementMode::Forward),
            state,
            drawn: Drawn::from_translation(origin).with_rotation(Quat::from_rotation_y(
                eq_client_core::render_heading(facing),
            )),
            // Keep owned momentum for the pose as the existing airborne/dry
            // snapshots do. Collision travel never invents a new velocity.
            pose: pose::Snapshot {
                horizontal: Vec2::new(motion.velocity().x, motion.velocity().z),
                vertical: 0.,
                forward: held.map_or(pose::Forward::None, pose::Forward::of),
            },
            follows,
            heading: update,
            facing,
            carrier: None,
            support: None,
            turn: false,
        })
    }

    /// Whether the frame goes both ahead or back and sideways.
    pub(crate) const fn diagonal(&self) -> bool {
        matches!(self.mode, MovementMode::GroundedDiagonal(_))
    }

    /// Makes this the frame of a body that only turns where the session
    /// has it. The program's keys neither move nor turn a seated player
    /// (eqgame.exe 0x4a1e42, 0x4a1e50), so nothing rests the body again
    /// and the frame stands at the session's point with its own heading.
    fn turning_at(mut self, held: WorldPosition) -> Self {
        self.position = WorldPosition {
            heading: self.position.heading,
            ..held
        };
        self.drawn.translation = Vec3::from_array(eq_client_core::render_position(self.position));
        self.turn = true;
        self
    }

    /// The step that tells the session of this frame.
    fn command(self, session: u64, ordinary: bool) -> ClientCommand {
        let request = self.request(session);
        ClientCommand::Step(if self.turn {
            request.map(|request| StepCommand::Turn {
                heading: request.position.heading,
                update: request.heading,
            })
        } else if ordinary {
            request.map(StepCommand::Move)
        } else {
            request.map(|request| StepCommand::Ground {
                request,
                state: self.state,
            })
        })
    }
    fn same_state(self, other: Self) -> bool {
        let owner =
            |sample: eq_client_core::movement::CarrierSample| (sample.spawn_id, sample.incarnation);
        self.position == other.position
            && self.mode == other.mode
            && self.state == other.state
            && self.support.map(owner) == other.support.map(owner)
            && self.carrier.map(|ride| owner(ride.sample))
                == other.carrier.map(|ride| owner(ride.sample))
    }

    /// When an idle floor sweep only rounds the accepted origin to its
    /// neighbouring height, keep that origin for reporting and drawing.
    /// Collision keeps its own feet for the next frame.
    #[allow(
        clippy::float_cmp,
        reason = "Only adjacent heights with unchanged position and heading are roundoff"
    )]
    fn retain_idle_height(&mut self, accepted: &Self) {
        let from = accepted.position;
        let to = self.position;
        if self.state == accepted.state
            && !self.state.held()
            && self.state.velocity() == [0.; 2]
            && !self.follows
            && self.support.is_none()
            && accepted.support.is_none()
            && self.carrier.is_none()
            && accepted.carrier.is_none()
            && to.x == from.x
            && to.y == from.y
            && to.heading == from.heading
            && (to.z - from.z).abs() < 0.001
            && (to.z == from.z.next_up() || to.z == from.z.next_down())
        {
            self.position.z = from.z;
            self.drawn.translation.y = from.z;
        }
    }
    fn request(self, session: u64) -> Stamped<MovementRequest> {
        let mut request = MovementRequest::new(self.mode, self.position);
        request.heading = self.heading;
        request.support = self.support.map(eq_client_core::Support::Spawn);
        request.asked = self.state.held();
        Stamp {
            session_id: session,
            created: self.at,
        }
        .on(request)
    }
}

#[derive(Clone, Copy)]
struct Sent {
    session: u64,
    frame: Frame,
}

/// One current simulation and the genuine completed observations it published.
/// Receipts never advance this simulation or enqueue display playback.
#[derive(Default)]
pub struct Control {
    /// The latest observed frame, while this control runs the simulation.
    pub current: Option<Frame>,
    session: Option<u64>,
    accepted: Option<Frame>,
    sent: VecDeque<Sent>,
    last_posted: Option<Instant>,
    /// The position a refused or changed result gives back, until the
    /// controller takes it.
    pub restore: Option<WorldPosition>,
    /// Set by such a result: the player stands until the frames sent before it
    /// are answered too. Their answers would put back a new start each time.
    pub blocked: bool,
    admitted: Option<Instant>,
    epoch: Option<Instant>,
    /// When the frames began that another owner goes on from. The session may
    /// still have some of them to take.
    retired: Option<Instant>,
    /// Whether the control handed back to the ordinary controller and its last
    /// frame is still to be settled.
    pub cold_handback: bool,
    ordinary: bool,
    /// The last frame the mouse gave its heading.
    snapped: Option<Instant>,
}

impl Control {
    // This seeds only the already observed stationary state. The frame's
    // observation stamp is never treated as a new accepted worker time.
    /// Starts observing from a body at rest in this session.
    pub fn start(&mut self, session: u64, rest: &Frame) {
        self.start_at(session, rest, rest.position);
    }

    fn start_at(&mut self, session: u64, rest: &Frame, position: WorldPosition) {
        if self.session != Some(session) {
            self.sent.clear();
        }
        self.session = Some(session);
        let mut accepted = *rest;
        accepted.position = position;
        accepted.drawn.translation = Vec3::from_array(eq_client_core::render_position(position));
        self.accepted = Some(accepted);
        self.last_posted = None;
        self.admitted = None;
        self.epoch = Some(rest.at);
        self.retired = None;
        self.cold_handback = false;
        self.ordinary = false;
        self.observe(Some(rest));
    }

    /// Goes on from a word another owner told the session at this frame's
    /// time, which these frames wait for where it is still unanswered. The
    /// session may also have some of the frames before it to take.
    fn resume(&mut self, session: u64, told: &Frame, position: WorldPosition, unanswered: bool) {
        let retired = self.retired;
        self.start_at(session, told, position);
        self.retired = retired;
        self.last_posted = Some(told.at);
        if unanswered && let Some(frame) = self.accepted.take() {
            self.sent.push_back(Sent { session, frame });
        }
    }

    fn observe(&mut self, frame: Option<&Frame>) {
        self.current = frame.copied();
        self.retain_idle_height();
    }

    fn retain_idle_height(&mut self) {
        if !self.ordinary
            && self.sent.is_empty()
            && let (Some(current), Some(accepted)) = (self.current.as_mut(), self.accepted.as_ref())
        {
            current.retain_idle_height(accepted);
        }
    }

    /// Retire presentation on a correction/control seam; pending identities
    /// remain known so their eventual local results cannot become playback.
    pub fn retire(&mut self) {
        self.current = None;
        self.accepted = None;
        self.last_posted = None;
        self.retired = None;
        self.cold_handback = false;
        self.ordinary = false;
    }

    /// Whether a simulation is being observed.
    pub fn active(&self) -> bool {
        self.current.is_some()
    }

    /// Whether the frames are sent as ordinary moves. For tests.
    #[cfg(any(test, feature = "testing"))]
    pub fn ordinary_for_test(&self) -> bool {
        self.ordinary
    }

    /// The creation time of the last observation the worker admitted.
    pub fn admitted(&self) -> Option<Instant> {
        self.admitted
    }

    /// How far up and how far down the walk may now take a player whose origin
    /// is here, by the session's guard. Either may be under nothing.
    fn walk_budget(&self, at: Instant, origin: Vec3, climb: f32) -> (f32, f32) {
        // A delayed receipt does not tell which newer posted observation the
        // worker has already admitted. Check every possible current basis,
        // without treating any queued frame as an acceptance or reusing its
        // interval. This keeps per-sample rise/drop bounds before presentation.
        self.accepted
            .into_iter()
            .chain(self.sent.iter().filter_map(|sent| {
                (Some(sent.session) == self.session
                    && self.epoch.is_some_and(|epoch| sent.frame.at >= epoch))
                .then_some(sent.frame)
            }))
            .map(|basis| {
                let elapsed = at.saturating_duration_since(basis.at).as_secs_f32();
                let risen = origin.y - basis.drawn.translation.y;
                (
                    climb_reach(climb, program_steps(elapsed)) - risen,
                    MAX_GROUNDED_STEP + risen,
                )
            })
            .fold((f32::INFINITY, f32::INFINITY), |most, left| {
                (most.0.min(left.0), most.1.min(left.1))
            })
    }

    fn within_walk_budget(&self, at: Instant, origin: Vec3, climb: f32) -> bool {
        let (up, down) = self.walk_budget(at, origin, climb);
        up >= 0.0 && down >= 0.0
    }

    /// Whether the ordinary controller may take over: every observation is
    /// settled and the last was posted at least a start cycle ago.
    pub fn handback_ready(&self, now: Instant) -> bool {
        // Every native request already queued has a genuine creation stamp
        // no later than last_posted. A normal cold span is therefore safe
        // after this interval even if a redundant receipt is still delayed.
        self.settled()
            && self
                .last_posted
                .is_none_or(|at| now.saturating_duration_since(at) >= START_CYCLE_DURATION)
    }

    fn handback(&mut self) {
        self.retire();
        self.retired = self.epoch;
        self.cold_handback = true;
    }

    /// Hands a player on the move to the ordinary path a frame at a time,
    /// from the place they are shown. Any frame the session has not answered
    /// may be the last it took.
    fn stride(&mut self, run: f32) -> Option<Stride> {
        let current = self.current?;
        let epoch = self.epoch?;
        // The session takes a frame unless it took one less than its shortest
        // interval before, so nothing older than that is still its last.
        let last = self.last_posted.or(self.accepted.map(|frame| frame.at))?;
        let bases: Vec<Basis> = self
            .accepted
            .into_iter()
            .chain(
                self.sent
                    .iter()
                    .filter(|sent| Some(sent.session) == self.session && sent.frame.at >= epoch)
                    .map(|sent| sent.frame),
            )
            .filter(|frame| {
                last.saturating_duration_since(frame.at) <= ORDINARY_OBSERVATION_INTERVAL + CLOCK
            })
            .map(|frame| Basis {
                at: frame.at,
                place: frame.position,
                // The frames may have gone faster, out of a diagonal or
                // before a slower grant. The run has to catch up with them.
                ran: run * current.at.saturating_duration_since(frame.at).as_secs_f32(),
                until: current.at,
            })
            .collect();
        let retired = self.retired.unwrap_or(epoch);
        let mut stride = Stride::new(current.position, bases);
        stride.snapped = self.snapped;
        self.retire();
        self.retired = Some(retired);
        Some(stride)
    }

    /// The liquid basis while this control runs the session's movement; `None`
    /// when it does not.
    pub fn basis(&self, session: Option<u64>, now: Instant) -> Option<LiquidBasis> {
        if self.current.is_none() || self.session != session {
            return None;
        }
        Some(if self.settled() {
            LiquidBasis::Observed
        } else if self.timed_out(now) {
            LiquidBasis::Unconfirmed
        } else {
            LiquidBasis::Pending
        })
    }

    /// Report the last completed state where it has not been told: once it is
    /// over, and before the next input where it was too soon by a ship.
    /// This never changes its creation stamp to manufacture an interval.
    ///
    /// # Errors
    ///
    /// The outbox's refusal, or `NotAdmitted` when the session is no longer
    /// the one the frames were observed in.
    pub fn report(
        &mut self,
        world: &ClientWorld,
        outbox: &dyn eq_client_core::outbox::Sender,
        _now: Instant,
    ) -> Result<Option<Instant>, eq_client_core::outbox::Refusal> {
        let Some(frame) = self.current else {
            return Ok(None);
        };
        if self
            .accepted
            .is_some_and(|accepted| frame.same_state(accepted))
            || self.last_posted == Some(frame.at)
        {
            return Ok(None);
        }
        if self.sent.len() >= MAX_OBSERVATIONS {
            return Err(eq_client_core::outbox::Refusal::Busy);
        }
        let session = self
            .session
            .ok_or(eq_client_core::outbox::Refusal::NotAdmitted)?;
        if world.session_id() != Some(session) {
            return Err(eq_client_core::outbox::Refusal::NotAdmitted);
        }
        if self.ordinary
            && self.last_posted.is_some_and(|at| {
                frame.at.saturating_duration_since(at) < ORDINARY_OBSERVATION_INTERVAL
            })
        {
            return Ok(None);
        }
        outbox.post(world, |_| frame.command(session, self.ordinary))?;
        if self.ordinary {
            tracing::debug!(
                target: "eq_client_render::motion::ground", session_id = session,
                created = ?frame.at,
                position = ?frame.position,
                support = ?frame.support,
                "Ordinary carrier handover current-state observation submitted"
            );
        }
        self.sent.push_back(Sent { session, frame });
        self.last_posted = Some(frame.at);
        Ok(Some(frame.at))
    }

    /// Whether the entire displayed native prefix is genuinely admitted.
    pub fn settled(&self) -> bool {
        self.current
            .zip(self.accepted)
            .is_some_and(|(a, b)| a.same_state(b))
    }

    /// The carrier link of the last accepted frame.
    pub fn carrier(&self) -> Option<boats::Riding> {
        self.accepted.and_then(|frame| frame.carrier)
    }

    /// A stalled result bounds speculation by the unchanged maximum cycle.
    /// Waiting freezes simulation; it never catches up missed held time later.
    /// The session never answers a frame made sooner after the last it took
    /// than its shortest interval, so such a frame is not waited for.
    pub fn timed_out(&self, now: Instant) -> bool {
        let Some(epoch) = self.epoch.filter(|_| self.active()) else {
            return false;
        };
        self.sent
            .iter()
            .find(|sent| {
                sent.frame.at >= epoch
                    && self.accepted.is_none_or(|accepted| {
                        !sent.frame.same_state(accepted)
                            && sent.frame.at.saturating_duration_since(accepted.at)
                                >= MIN_SAMPLE_INTERVAL
                    })
            })
            .is_some_and(|sent| now.saturating_duration_since(sent.frame.at) >= MOVE_RESULT_WAIT)
    }

    /// How this frame tells its heading. One the mouse gave is no turn at a
    /// rate, so it is told as it is until the session has a later frame, also
    /// where the mouse has let go since.
    fn heading_update(&mut self, mouse: Option<f32>, now: Instant) -> HeadingUpdate {
        if mouse.is_some() {
            self.snapped = Some(now);
        }
        let told = self.accepted.map(|frame| frame.at);
        if self
            .snapped
            .is_some_and(|at| told.is_none_or(|told| told <= at))
        {
            HeadingUpdate::Snapshot
        } else {
            HeadingUpdate::Rate
        }
    }

    /// Whether the session still owes this one's frames an answer that may come.
    fn awaits(&self, now: Instant) -> bool {
        self.sent.iter().any(|sent| {
            Some(sent.session) == self.session
                && now.saturating_duration_since(sent.frame.at) < MOVE_RESULT_WAIT
        })
    }

    /// Whether the oldest unanswered observation has waited past the result
    /// wait. For tests.
    #[cfg(any(test, feature = "testing"))]
    pub fn old_timeout(&self, now: Instant) -> bool {
        self.sent
            .front()
            .is_some_and(|sent| now.saturating_duration_since(sent.frame.at) >= MOVE_RESULT_WAIT)
    }

    /// Recognize only a state actually queued by this owner. Acceptance retires
    /// its prefix once; a refusal/changed result restores the worker's position.
    pub fn reconcile(
        &mut self,
        session: Option<u64>,
        created: Instant,
        position: WorldPosition,
        refused: bool,
        _received: Instant,
    ) -> bool {
        let Some(index) = self
            .sent
            .iter()
            .position(|sent| Some(sent.session) == session && sent.frame.at == created)
        else {
            return false;
        };
        let sent = self.sent[index];
        self.sent.drain(..=index);
        if !refused
            && position == sent.frame.position
            && (self.current.is_none() || self.epoch.is_some_and(|epoch| sent.frame.at < epoch))
            && self.retired.is_some_and(|epoch| sent.frame.at >= epoch)
        {
            // Another owner goes on from the last of these frames. The
            // session took this one, so there is nothing to put back.
            self.admitted = Some(created);
            return true;
        }
        let current_owner =
            self.current.is_some() && self.epoch.is_some_and(|epoch| sent.frame.at >= epoch);
        if refused || position != sent.frame.position || !current_owner {
            self.retire();
            self.restore = Some(position);
            self.blocked = true;
        } else {
            self.accepted = Some(sent.frame);
            self.admitted = Some(created);
            self.retain_idle_height();
        }
        true
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Headroom {
    stand: f32,
    ducking: bool,
    mounted: bool,
    probe: eq_client_core::movement::HeadroomProbe,
    lift: f32,
}

impl Headroom {
    pub(crate) fn new(
        client: InstalledClient,
        world: &ClientWorld,
        body: &PlayerBody,
        posture: Option<PostureState>,
        (mounted, raised): (bool, bool),
    ) -> Self {
        let stand = super::stance::stand_height(client, world, body);
        Self {
            stand,
            ducking: posture == Some(PostureState::Ducking),
            mounted,
            probe: super::stance::headroom_probe(client, world, stand),
            lift: headroom::walking_lift(client, world, body, raised),
        }
    }

    fn allows(
        self,
        client: InstalledClient,
        world: &CollisionWorld,
        body: &PlayerBody,
        points: (Vec3, Vec3),
        seconds: f32,
    ) -> bool {
        headroom::refused_probe(
            client,
            world,
            (body, self.stand),
            points,
            (self.ducking, self.mounted),
            (self.probe, self.lift, seconds),
        )
        .is_none()
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Context<'a> {
    pub client: InstalledClient,
    pub online: super::Online<'a>,
    pub world: &'a CollisionWorld,
    pub body: &'a PlayerBody,
    pub drawn: &'a Drawn,
    pub outbox: &'a dyn eq_client_core::outbox::Sender,
    pub now: Instant,
    pub first_span: Duration,
    pub physics: VerticalPhysics,
    /// The state that rules the ground frame out, where one does.
    pub against: Option<State>,
    /// Whether the ordinary path may go on with a moving player a frame at a
    /// time.
    pub strides: bool,
    pub mouse_heading: Option<f32>,
    pub headroom: Headroom,
}

/// Why the ground frames do not start yet: the last sample is told, and is
/// still being drawn.
pub(crate) const STILL_DRAWN: Why = Why::Declined("the last step is still drawn");

/// The movement the held keys make of a frame that faces this way, and where
/// they push the player. None where they ask for none.
///
/// The program drops the sidestep of a frame that turns the player as they go
/// forward or back (0x4bfe0f). This client keeps it, so a strafe goes on
/// through any turn (labelled departure `strafe-through-turns`).
fn asked(intent: &MotionInput, facing: f32) -> Option<(MovementMode, Push)> {
    let ahead = if intent.preserve_facing || intent.diagonal.is_some() {
        let yaw = eq_client_core::render_heading(facing);
        Vec3::new(yaw.sin(), 0., yaw.cos())
    } else {
        intent.direction.normalize_or_zero()
    };
    let aside = |side| match side {
        StrafeSide::Left => -ahead.cross(Vec3::Y),
        StrafeSide::Right => ahead.cross(Vec3::Y),
    };
    if let Some(diagonal) = intent.diagonal {
        let along = match diagonal.request.along {
            DiagonalAlong::Run | DiagonalAlong::Walk => ahead,
            DiagonalAlong::Backward { .. } => -ahead,
        };
        let along = along * diagonal.longitudinal;
        return Some((
            MovementMode::GroundedDiagonal(diagonal.request),
            Push::lengthwise(along + aside(diagonal.request.side) * diagonal.lateral),
        ));
    }
    if intent.direction == Vec3::ZERO || intent.speed <= 0. {
        return None;
    }
    let push = match (intent.mode, intent.strafing) {
        (MovementMode::Strafe(_), Some(side)) => Push::sideways(aside(side) * intent.speed),
        (MovementMode::Backward, _) => Push::lengthwise(-ahead * intent.speed),
        _ => Push::lengthwise(ahead * intent.speed),
    };
    Some((intent.mode, push))
}

/// Starts the ground frames at the last place the session was told, with the
/// speed the player has there.
fn start(controls: &mut Controls, context: &Context<'_>) -> Result<(), Why> {
    let Context {
        client,
        online,
        world,
        body,
        drawn,
        now,
        physics,
        headroom,
        ..
    } = *context;
    let (Some(player), Some(session)) = (online.world().player(), online.world().session_id())
    else {
        return Err(Why::State(State::NotReady));
    };
    if controls.counts_jump(physics) {
        return Err(Why::Declined("the session still counts a jump"));
    }
    // A stride has the player drawn where it last told the session they are,
    // when it did. The next frame goes on from there, answered or not.
    if controls
        .sample
        .pending
        .is_some_and(|pending| controls.stride.is_none() || pending.kind != PendingKind::Move)
    {
        return Err(Why::Declined("the last sample has not ended"));
    }
    let (at, place) = if let Some(stride) = controls.stride.as_ref() {
        stride
            .all_told()
            .filter(|told| controls.sample.last_sent == Some(*told))
            .map(|told| (told, stride.place))
            .ok_or(Why::Declined("the ordinary path goes on"))?
    } else {
        (now, player.position)
    };
    let origin = Vec3::from_array(eq_client_core::render_position(place));
    let feet = origin - Vec3::Y * body.feet_offset;
    // An invalid starting room belongs to the existing posture controller,
    // even when known dry geometry would otherwise qualify native input.
    if !headroom.allows(client, world, body, (feet, feet), 0.) {
        return Err(Why::Declined("no headroom to start in"));
    }
    let Some(motion) = GroundMotion::new(feet) else {
        return Err(Why::Declined("the place is no point to start from"));
    };
    // Establish the same positive geometry evidence even on an idle frame.
    let Some(motion) =
        motion.frame_with_physics(world, body.height, Push::NONE, Duration::ZERO, physics)
    else {
        return Err(Why::Declined("no clear ground to start on"));
    };
    // Only a start that nothing else stands in the way of is worth waiting for.
    if controls.stride.is_none() {
        let display = &controls.display;
        let playing = |visual: &VisualMotion| !visual.finished();
        if display.visual.as_ref().is_some_and(playing) || display.preview.is_some() {
            return Err(STILL_DRAWN);
        }
        let shown = display.restored_translation.unwrap_or(drawn.translation);
        if shown.distance_squared(origin) > 0.000_001 {
            return Err(Why::Declined("the player is drawn away from their place"));
        }
    }
    // The speed of the last word, where nothing else has moved them since.
    let velocity = if controls.sample.told == controls.sample.last_sent {
        controls.sample.pace
    } else {
        Vec3::ZERO
    };
    let Some(first) = motion.going(velocity).and_then(|motion| {
        Frame::observed(
            at,
            motion,
            body.feet_offset,
            (place.heading, controls.turn.facing.unwrap_or(place.heading)),
            None,
            HeadingUpdate::Rate,
            false,
        )
    }) else {
        return Err(Why::Declined("the place is no point to start from"));
    };
    controls.sample.pace = Vec3::ZERO;
    let unanswered = controls.sample.pending.take().is_some();
    if controls.stride.take().is_some() {
        controls.ground.resume(session, &first, place, unanswered);
    } else {
        controls.ground.start_at(session, &first, place);
    }
    Ok(())
}

/// Tells the session of the last frame, where it has not been told. False
/// where that failed, which holds the player.
///
/// A frame is told as soon as it is over. By the end of the next one it may be
/// older than the session takes: a player whose every frame is that long would
/// never move, and one long frame would put them back.
fn tell(controls: &mut Controls, context: &Context<'_>) -> bool {
    let told = controls
        .ground
        .report(context.online.world(), context.outbox, context.now);
    match told {
        Ok(Some(created)) => {
            controls.sample.last_sent = Some(created);
            controls.sample.refused = None;
        }
        Ok(None) => (),
        Err(reason) => {
            controls.send_failed(reason);
            controls.sample.held = Some(Held::Refused);
            return false;
        }
    }
    true
}

/// Own only observed, collision-resolved ordinary ground frames. All other
/// modes retain their existing controller after the displayed prefix settles.
#[allow(
    clippy::too_many_lines,
    reason = "one completed-frame publication and disposable physics transaction"
)]
pub(crate) fn input(
    controls: &mut Controls,
    context: Context<'_>,
    intent: MotionInput,
) -> Result<(), Why> {
    let Context {
        client,
        online,
        world,
        body,
        outbox,
        now,
        first_span,
        physics,
        against,
        strides,
        mouse_heading,
        headroom,
        ..
    } = context;
    if controls.ground.blocked {
        controls.ground.blocked = controls.ground.awaits(now);
        return Ok(());
    }
    if !tell(controls, &context) {
        return Ok(());
    }
    if controls.ground.current.is_none() {
        if let Some(state) = against {
            return Err(Why::State(state));
        }
        if intent.speed <= 0. {
            return Err(Why::Declined("the player may not move"));
        }
        start(controls, &context)?;
    }
    // Only an established native owner publishes its body reach. A restored
    // grant on unsupported geometry must not manufacture a setup command.
    if against.is_none()
        && let Some(session) = online.world().session_id()
        && controls.vertical.climb_sent != Some((session, physics.reach()))
    {
        let per_step = physics.reach();
        if let Err(reason) = outbox.post(online.world(), |stamp| {
            ClientCommand::Motion(stamp.on(MotionCommand::ClimbReach { per_step }))
        }) {
            controls.send_failed(reason);
            controls.sample.held = Some(Held::Refused);
            return Ok(());
        }
        controls.vertical.climb_sent = Some((session, per_step));
    }
    let current = controls.ground.current.expect("active ground frame");
    // A new model/scale basis cannot reinterpret a completed old frame's
    // soles or manufacture a vertical move. Settle and hand back normally.
    let eligible = against.is_none()
        && current.feet_offset.to_bits() == body.feet_offset.to_bits()
        && !(controls.ground.ordinary
            && controls.ground.settled()
            && current.motion.velocity() == Vec3::ZERO
            && intent.direction == Vec3::ZERO
            && intent.turn == 0.);
    let seconds = if current.at == now {
        first_span
    } else {
        now.saturating_duration_since(current.at)
    };
    let seconds = seconds.min(eq_client_core::movement::FRAME_CAP);
    let goes = intent.direction != Vec3::ZERO;
    let mut facing = current.facing;
    if let Some(owned) = controls
        .turn
        .key_facing
        .as_ref()
        .filter(|_| mouse_heading.is_none())
    {
        facing = owned.heading;
    } else if let Some(mouse) = mouse_heading {
        facing = mouse;
    } else if intent.preserve_facing || !goes {
        let cap = turn_cap(online.world().player().map_or(0, |player| player.race));
        facing =
            controls
                .turn
                .sampled_heading(now, facing, intent.turn, seconds.as_secs_f32(), cap);
    } else {
        facing = eq_client_core::world_heading(intent.direction.x.atan2(intent.direction.z));
    }
    let heading = mouse_heading.unwrap_or_else(|| {
        turn_toward(
            current.position.heading,
            facing,
            TURN_RATE * seconds.as_secs_f32(),
        )
    });
    let asked = asked(&intent, facing);
    let held = asked.map(|(mode, _)| mode);
    let push = asked.map_or(Push::NONE, |(_, push)| push);
    // The program's keys neither move nor turn a seated player (eqgame.exe
    // 0x4a1e42, 0x4a1e50): a seated body that is asked to go nowhere and
    // has no speed of its own takes no floor step at all, and its frame is
    // a turn. A seated rider keeps the carrier's own path.
    let turns = eligible
        && asked.is_none()
        && current.carrier.is_none()
        && current.motion.velocity() == Vec3::ZERO
        && controls.seat_turns()
        && online.world().player().is_some_and(|player| {
            online.world().posture(player.spawn_id) == Some(eq_client_core::PostureState::Sitting)
        });
    // A root holds the player at once, so there is no slide to step.
    let steps = eligible && !turns && intent.speed > 0.;
    // The feet rise no further than the session's guard takes, which is less
    // than the body's reach where they have just climbed.
    let origin = current.motion.feet() + Vec3::Y * body.feet_offset;
    let (up, _) = controls.ground.walk_budget(now, origin, physics.reach());
    let physics = VerticalPhysics {
        most_rise: physics.most_rise.map(|most| most.min(up).max(0.0)),
        ..physics
    };
    let trial = (steps && !controls.ground.ordinary)
        .then(|| {
            current
                .motion
                .frame_with_physics(world, body.height, push, seconds, physics)
        })
        .flatten();
    // The rejected static proof consumed no part of this actual frame. Use
    // the ordinary body sweep on a copy, retaining its owned velocity and
    // the whole unconsumed span once. A genuine carrier floor is required
    // to enter this bridge; it never widens GroundFrame's static guard. Only
    // a run goes over it.
    let bridges = steps && held.is_none_or(|mode| mode == MovementMode::Forward);
    let ordinary_trial = if trial.is_none() && bridges {
        let carrier_unchanged = current.carrier.is_none_or(|riding| {
            riding
                .carried(online.world().carriers(), now)
                .is_some_and(|carried| carried.pose == riding.pose)
        });
        carrier_unchanged
            .then(|| {
                current.motion.ordinary_frame_with_physics(
                    world,
                    body.height,
                    push,
                    seconds,
                    physics,
                )
            })
            .flatten()
            .and_then(|motion| {
                let carrier = boats::under(
                    world,
                    online.world().carriers(),
                    motion.feet(),
                    current.carrier.map(|riding| riding.sample.spawn_id),
                    now,
                )
                .map(|(sample, pose)| boats::Riding {
                    sample,
                    pose,
                    position: world_position(
                        (motion.feet() + Vec3::Y * body.feet_offset).to_array(),
                        heading,
                    ),
                });
                // The static footprint can meet an elevated deck before
                // the narrow down-sweep links the feet to it. Positive
                // ordinary-reach geometry can select the ordinary owner;
                // only the actual down-sweep above supplies wire support.
                (controls.ground.ordinary
                    || carrier.is_some()
                    || world
                        .ground_frame_carrier(motion.feet(), physics.reach())
                        .is_some_and(|id| online.world().carriers().latest(id).is_some()))
                .then_some((motion, carrier))
            })
    } else {
        None
    };
    let ordinary = if turns {
        controls.ground.ordinary
    } else {
        ordinary_trial.is_some()
    };
    let carrier = ordinary_trial.and_then(|(_, carrier)| carrier);
    let trial = trial
        .or(ordinary_trial.map(|(motion, _)| motion))
        .or(turns.then_some(current.motion));
    let trial = trial.and_then(|motion| {
        let origin = motion.feet() + Vec3::Y * body.feet_offset;
        let before = Vec3::from_array(eq_client_core::render_position(current.position));
        let within_height = controls
            .ground
            .within_walk_budget(now, origin, physics.reach());
        (within_height
            && online.permits_region_step(before, origin, headroom.lift)
            && stop_at_zone_line(online.regions, before, origin) == origin
            && headroom.allows(
                client,
                world,
                body,
                (current.motion.feet(), motion.feet()),
                seconds.as_secs_f32(),
            ))
        .then_some(motion)
    });
    if let Some(trial) = trial.filter(|_| !controls.ground.timed_out(now)) {
        let Some(mut frame) = Frame::observed(
            now,
            trial,
            body.feet_offset,
            (heading, facing),
            held,
            controls.ground.heading_update(mouse_heading, now),
            mouse_heading.is_some() || intent.turn != 0.,
        ) else {
            return Ok(());
        };
        frame.carrier = carrier;
        frame.support = controls
            .ground
            .carrier()
            .and_then(|riding| riding.carried(online.world().carriers(), now))
            .or(carrier)
            .map(|riding| riding.sample);
        if turns
            && frame.support.is_none()
            && let Some(player) = online.world().player()
        {
            frame = frame.turning_at(player.position);
        }
        let legal = online
            .world()
            .session_id()
            .ok_or(eq_client_core::outbox::Refusal::NotAdmitted)
            .and_then(|session| {
                let command = frame.command(session, ordinary);
                outbox.check_command(online.world(), &command)
            });
        if let Err(reason) = legal {
            controls.send_failed(reason);
            controls.sample.held = Some(Held::Refused);
            return Ok(());
        }
        if ordinary && !controls.ground.ordinary {
            tracing::debug!(
                target: "eq_client_render::motion::ground", seconds = seconds.as_secs_f32(),
                velocity = ?trial.velocity(),
                "Static-ground scope handed its unconsumed frame to ordinary carrier physics"
            );
        }
        controls.ground.ordinary = ordinary;
        controls.ground.observe(Some(&frame));
        controls.sample.moving = held.is_some() || trial.velocity() != Vec3::ZERO;
        controls.display.visual = None;
        controls.display.preview = None;
        controls.display.sample_pose = None;
        controls.turn.facing = (arc(heading, facing) != 0.).then_some(facing);
        controls.turn.released_turn = 0.;
        controls.sample.taps = TapBuffer::default();
        controls.water.surface.pause();
        controls.sample.held = None;
        tell(controls, &context);
        return Ok(());
    }
    if strides
        && controls.sample.moving
        && !controls.ground.ordinary
        && current.carrier.is_none()
        && current.support.is_none()
        && !controls.ground.timed_out(now)
    {
        controls.stride = controls
            .ground
            .stride(controls.granted.speed.unwrap_or(0.0));
        controls.sample.last_accepted = current.at;
        controls.sample.last_sent = Some(current.at);
        controls.clear_poses();
        return Err(against.map_or(
            Why::Declined("the ground frames under way could not go on"),
            Why::State,
        ));
    }
    if controls.ground.handback_ready(now) {
        let admitted = controls.ground.admitted();
        let carrier = controls.ground.carrier();
        controls.ground.handback();
        if carrier.is_some() {
            controls.carrier.boat = carrier;
        }
        if let Some(admitted) = admitted {
            // This is an actual admitted creation time, never a fabricated
            // interval and never the time a delayed receipt arrived.
            controls.sample.last_accepted = admitted;
            controls.sample.last_sent = Some(admitted);
        }
        // No frozen interval becomes a catch-up sample. The existing cold
        // span is bounded by time since every queued native observation.
        controls.clear_poses();
        return Err(against.map_or(
            Why::Declined("the ground frames under way could not go on"),
            Why::State,
        ));
    }
    // A genuine observation of a paused simulation. No old request is
    // restamped, no refused step is committed and no lost time is replayed.
    let paused = Frame::observed(
        now,
        current.motion,
        current.feet_offset,
        (current.position.heading, current.facing),
        held,
        current.heading,
        current.follows,
    )
    .map(|mut frame| {
        frame.carrier = current.carrier;
        frame.support = current.support;
        frame
    });
    controls.ground.observe(paused.as_ref());
    controls.sample.held = Some(Held::Waiting);
    tell(controls, &context);
    Ok(())
}

#[cfg(test)]
mod height_tests;

#[cfg(test)]
mod walk_budget_tests {
    use super::*;

    fn receipt_controls(start: Instant, posted: Instant) -> (Controls, Frame) {
        let sample = frame(posted, 0.);
        let mut controls = Controls::default();
        controls.sample.last_accepted = start;
        controls.sample.last_sent = Some(posted);
        controls.sample.moving = true;
        controls.ground.start(7, &frame(start, 0.));
        controls.ground.observe(Some(&sample));
        controls.ground.sent.push_back(Sent {
            session: 7,
            frame: sample,
        });
        (controls, sample)
    }

    #[test]
    fn accepted_ground_receipts_anchor_ordinary_spans_at_the_creation_time() {
        for delay in [20, 400] {
            let start = Instant::now();
            let posted = start + Duration::from_secs(2);
            let received = posted + Duration::from_millis(delay);
            let (mut controls, sample) = receipt_controls(start, posted);
            controls.test.now = Some(received);
            assert!(controls.ground_result(Some(7), posted, sample.position, None));
            assert_eq!(controls.sample.last_accepted, posted);
            assert_eq!(controls.ground.admitted(), Some(posted));
            let next = received + Duration::from_millis(40);
            let expected = next.duration_since(posted).as_secs_f32().min(0.25);
            assert!((controls.next_span(next) - expected).abs() < 0.000_001);
            assert!(!controls.ground_result(Some(7), posted, sample.position, None));
            assert_eq!(controls.sample.last_accepted, posted);
        }
    }

    #[test]
    fn unadmitted_ground_receipts_cannot_advance_the_sampling_anchor() {
        for kind in ["refused", "changed", "foreign", "unposted", "retired"] {
            let start = Instant::now();
            let posted = start + Duration::from_secs(2);
            let (mut controls, sample) = receipt_controls(start, posted);
            controls.test.now = Some(posted + Duration::from_millis(20));
            let mut position = sample.position;
            if kind == "changed" {
                position.x += 1.;
            }
            if kind == "unposted" {
                controls.ground.sent.clear();
            }
            if kind == "retired" {
                controls.ground.retire();
            }
            let handled = controls.ground_result(
                Some(if kind == "foreign" { 8 } else { 7 }),
                posted,
                position,
                (kind == "refused").then_some("refused by owner"),
            );
            assert_eq!(handled, !matches!(kind, "foreign" | "unposted"));
            assert_eq!(controls.sample.last_accepted, start, "{kind}");
        }
    }

    #[test]
    fn a_ground_receipt_never_regresses_a_newer_ordinary_sampling_anchor() {
        let start = Instant::now();
        let posted = start + Duration::from_secs(2);
        let newer = posted + Duration::from_millis(50);
        let (mut controls, sample) = receipt_controls(start, posted);
        controls.sample.last_accepted = newer;
        controls.test.now = Some(newer + Duration::from_millis(20));
        assert!(controls.ground_result(Some(7), posted, sample.position, None));
        assert_eq!(controls.sample.last_accepted, newer);
    }

    fn frame(at: Instant, height: f32) -> Frame {
        Frame::observed(
            at,
            GroundMotion::new(Vec3::Y * height).unwrap(),
            0.,
            (0., 0.),
            Some(MovementMode::Forward),
            HeadingUpdate::Rate,
            false,
        )
        .unwrap()
    }
    #[test]
    fn delayed_receipts_do_not_multiply_the_existing_per_sample_height_budget() {
        let start = Instant::now();
        let mut control = Control::default();
        let rest = frame(start, 0.);
        control.start(7, &rest);
        let posted = start + Duration::from_millis(50);
        control.sent.push_back(Sent {
            session: 7,
            frame: frame(posted, 0.),
        });
        let now = start + Duration::from_millis(100);
        assert!(control.within_walk_budget(now, Vec3::Y * 3., 3.));
        assert!(
            !control.within_walk_budget(now, Vec3::Y * 6., 3.),
            "the older receipt alone permits6, but the50ms posted basis permits only3"
        );
        assert!(!control.within_walk_budget(now, Vec3::Y * -2.01, 3.));
        control.retire();
        let rest = frame(now, 100.);
        control.start(7, &rest);
        assert!(
            control.within_walk_budget(now + Duration::from_millis(50), Vec3::Y * 101., 3.),
            "a retained old receipt identity is not a new epoch's movement basis"
        );
    }
}
