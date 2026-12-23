//! Past completed held-input frames; no tentative XYZ enters presentation.
use super::choice::Why;
use super::{
    Controls, Duration, HeadingUpdate, Instant, MotionInput, MovementMode, MovementRequest,
    START_CYCLE_DURATION, Vec3, owned_swim,
};
use eq_client_core::{
    ClientCommand, StepCommand, WorldPosition,
    movement::{
        CollisionWorld, SwimBasis, SwimCalibration, SwimCollision, SwimControl, SwimControls,
        SwimInput, SwimSceneHandle, SwimSceneMotion, physics::State, water::WetVelocity,
    },
    stamp::{Stamp, Stamped},
};
use tracing::trace;

#[derive(Clone)]
struct Frame {
    at: Instant,
    stall: Option<(Instant, Instant)>,
    motion: SwimSceneMotion,
    position: WorldPosition,
    input: SwimInput,
    heading: f32,
    pitch: f32,
    seconds: f32,
    kind: eq_client_core::movement::water::WetKind,
}
struct Pending {
    request: Stamped<MovementRequest>,
    count: usize,
    frame: Frame,
    path_xy: f64,
    path_xyz: f64,
    seconds: f32,
}

/// The floor swim's ledger: the reset it may start from, the frames it has
/// observed and the request it waits on.
#[derive(Default)]
pub struct Control {
    reset: Option<(u64, WorldPosition)>,
    basis: Option<(u64, WorldPosition, SwimBasis)>,
    accepted: Option<Frame>,
    current: Option<Frame>,
    frames: Vec<Frame>,
    pending: Option<Pending>,
    collision: Option<SwimCollision>,
    rates: Option<(SwimCalibration, Option<f32>, Option<f32>)>,
    last_observed: Option<Instant>,
    stall: Option<(Instant, Instant)>,
    epoch: Option<Instant>,
    result: Option<(u64, Instant, bool)>,
    invalidated: bool,
    awaiting_basis: bool,
}
impl Control {
    /// A fresh control that keeps the reset and its basis when nothing has used
    /// them and the body is at rest in the water; otherwise an empty one.
    #[must_use]
    pub fn untouched_reset(&self, wet: WetVelocity) -> Self {
        if !self.active() && !self.pending() && wet == WetVelocity::default() {
            Self {
                reset: self.reset,
                basis: self.basis,
                ..Self::default()
            }
        } else {
            Self::default()
        }
    }
    /// Forgets the reset and its basis unless frames are being observed.
    pub fn invalidate_reset(&mut self) {
        if !self.active() {
            self.reset = None;
            self.basis = None;
        }
    }
    /// Starts over from a reset that placed this session's body at `at`.
    pub fn reset(&mut self, session: u64, at: WorldPosition) {
        *self = Self {
            reset: Some((session, at)),
            ..Self::default()
        };
    }
    /// Takes the worker's receipt: the basis of an unused reset, or the
    /// confirmation of the last resolved request. A receipt that does not
    /// confirm that request retires the control.
    pub fn receipt(
        &mut self,
        session: u64,
        at: WorldPosition,
        created: Option<Instant>,
        basis: Option<SwimBasis>,
        wet: WetVelocity,
    ) {
        if created.is_none()
            && self.reset == Some((session, at))
            && wet == WetVelocity::default()
            && basis.is_some_and(SwimBasis::is_reset)
        {
            self.basis = basis.map(|basis| (session, at, basis));
        } else if let Some((owner, stamp, accepted)) = self.result
            && owner == session
            && created == Some(stamp)
        {
            let confirmed = basis.map(|basis| (session, at, basis));
            if confirmed.is_some() && (accepted || confirmed == self.basis) {
                self.result = None;
                self.awaiting_basis = false;
                self.basis = confirmed;
            } else {
                self.retire();
            }
        }
    }
    /// Whether a request is waiting for its result.
    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }
    /// Whether held-input frames are being observed.
    pub fn active(&self) -> bool {
        self.current.is_some()
    }
    /// The heading of the latest observed frame.
    pub fn heading(&self) -> Option<f32> {
        self.current.as_ref().map(|f| f.position.heading)
    }
    /// Retires the control for a frame the floor swim cannot take, and keeps
    /// `now` as the last time it looked.
    pub fn unavailable(&mut self, now: Instant) {
        self.retire();
        self.last_observed = Some(now);
    }
    /// Drops the basis, the frames and the last result. A pending request
    /// stays, so that its result is still recognised.
    pub fn retire(&mut self) {
        self.basis = None;
        self.current = None;
        self.accepted = None;
        self.frames.clear();
        self.collision = None;
        self.rates = None;
        self.reset = None;
        self.epoch = None;
        self.result = None;
        self.stall = None;
        self.invalidated = false;
        self.awaiting_basis = false;
    }
    /// Takes the result of the pending request made at `created`: `None` when
    /// the result is not that request's, otherwise the wet velocity to go on
    /// with.
    ///
    /// # Panics
    ///
    /// Not in practice: the request is taken only after it was matched.
    pub fn resolved(
        &mut self,
        session: Option<u64>,
        created: Instant,
        at: WorldPosition,
        refused: bool,
    ) -> Option<WetVelocity> {
        if !self.pending.as_ref().is_some_and(|p| {
            Some(p.request.stamp.session_id) == session && p.request.stamp.created == created
        }) {
            return None;
        }
        let p = self.pending.take().expect("matching physical swim result");
        let accepted = !refused && at == p.request.command.position;
        self.result = Some((p.request.stamp.session_id, created, accepted));
        self.awaiting_basis = accepted;
        let velocity = if accepted {
            if self.frames.len() >= p.count {
                self.frames.drain(..p.count);
            } else {
                self.frames.clear();
                self.current = None;
            }
            self.accepted = Some(p.frame.clone());
            p.frame.motion.velocity().quarter_turn(true)
        } else {
            let velocity = self.accepted.as_ref().map_or(WetVelocity::default(), |f| {
                f.motion.velocity().quarter_turn(true)
            });
            // A failed local send can leave the worker's accepted scene intact.
            // Keep the observed frames only until the matching worker receipt
            // confirms that exact scene. The ordinary prefix limits still apply.
            if refused
                && !self.invalidated
                && self.basis.is_some_and(|(_, position, _)| position == at)
            {
                self.awaiting_basis = true;
            } else {
                self.retire();
            }
            velocity
        };
        trace!(target:"eq_client_render::motion::swim", basis=?self.basis, proposed=?p.request.command.position,
            created=?created,dt=p.seconds,accepted_path_xy=if accepted {p.path_xy}else{0.0},
            accepted_path_xyz=if accepted {p.path_xyz}else{0.0},refused=!accepted,
            mode="physical_floor_swim", verdict=if accepted {"local_accepted"}else{"local_refused"},
            "Completed frame prefix resolved; no packet ACK implied");
        Some(velocity)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Context<'a> {
    pub world: &'a CollisionWorld,
    pub online: super::Online<'a>,
    pub outbox: &'a dyn eq_client_core::outbox::Sender,
    pub now: Instant,
    pub delta: Duration,
    pub height: f32,
    pub offset: f32,
    /// The state that rules the swim frame out, where one does.
    pub against: Option<State>,
    pub facing: f32,
    pub pitch: f32,
    pub body_pitch: f32,
}

/// Keep camera-relative steering and unsupported control mappings with the
/// ordinary controller before consuming its reset receipt or any physics.
pub(crate) fn supports(controls: &Controls, intent: &MotionInput, facing: f32, pitch: f32) -> bool {
    let Some((input, heading)) = owned_swim::observed(intent.mode, intent.direction, facing) else {
        return false;
    };
    if matches!(input, SwimInput::Forward(_) | SwimInput::ForwardStrafe(..))
        && !intent.preserve_facing
        && super::arc(facing, heading).abs() > 0.001
    {
        return false;
    }
    let Some(swim) = controls.granted.swim else {
        return false;
    };
    let Ok(native) = input.wet_input(
        heading,
        pitch,
        swim,
        controls.granted.strafe_speed,
        controls.granted.strafe_walk_speed,
    ) else {
        return false;
    };
    // Pitched forward strokes and shore impulses retain their existing controller.
    if native.vertical != 0.0 {
        return false;
    }
    let applied = Vec3::new(native.horizontal[1], 0.0, -native.horizontal[0]).normalize_or_zero();
    let actual = Vec3::new(intent.direction.x, 0.0, intent.direction.z).normalize_or_zero();
    applied == Vec3::ZERO || (applied - actual).length_squared() <= 1e-10
}

/// Collects one actual physical frame before report/pending gates. A pending
/// prefix may have future completed frames, but only its matching acceptance
/// enters presentation. Retry requires a matching unchanged worker receipt.
#[allow(clippy::too_many_lines)]
pub(crate) fn input(
    controls: &mut Controls,
    context: Context<'_>,
    intent: MotionInput,
) -> Result<(), Why> {
    let Context {
        world,
        online,
        outbox,
        now,
        delta,
        height,
        offset,
        against,
        facing,
        pitch,
        body_pitch,
    } = context;
    let session = online.world().session_id();
    let mut owner = std::mem::take(&mut controls.water.floor_swim);
    let handled = (|| {
        let observed = owned_swim::observed(intent.mode, intent.direction, facing);
        let rates = controls.granted.swim.map(|swim| {
            (
                swim,
                controls.granted.strafe_speed,
                controls.granted.strafe_walk_speed,
            )
        });
        let compatible = against.is_none()
            && !delta.is_zero()
            && !owner.invalidated
            && observed.is_some()
            && owner.rates.is_none_or(|old| Some(old) == rates)
            && owner
                .collision
                .as_ref()
                .is_none_or(|scene| scene.matches(world, height, offset));
        if !compatible {
            owner.invalidated = owner.active();
            owner.last_observed = Some(now);
            if owner.pending() {
                return Ok(());
            }
            if owner.active() {
                controls.water.wet = owner.accepted.as_ref().map_or(controls.water.wet, |f| {
                    f.motion.velocity().quarter_turn(true)
                });
                controls.water.swim_owner.withdraw();
                owner.retire();
            }
            return Err(against.map_or(
                Why::Declined("the swim frames under way could not go on"),
                Why::State,
            ));
        }
        let Some((admission, at, basis)) = owner.basis else {
            // A result can precede its continuation receipt. Preserve observed
            // frames while waiting, never create a replacement basis.
            return if owner.active() || owner.pending() {
                Ok(())
            } else {
                Err(Why::Declined("no session point to start from"))
            };
        };
        if session != Some(admission) {
            owner.retire();
            return Err(Why::Declined("the session point is another session's"));
        }
        let Some((swim, strafe, walk)) = rates else {
            return Err(Why::Declined("no swim rates are granted"));
        };
        if owner.current.is_none() {
            if !basis.is_reset()
                || owner.reset != Some((admission, at))
                || controls.water.wet != WetVelocity::default()
                || controls.sample.pending.is_some()
            {
                return Err(Why::Declined("no untouched reset to start from"));
            }
            if online.world().player().is_none_or(|p| p.position != at) {
                owner.retire();
                return Err(Why::Declined("the player has left the session point"));
            }
            let origin = Vec3::from_array(eq_client_core::render_position(at));
            let Some(scene) = SwimCollision::new(world, origin, height, offset) else {
                return Err(Why::Declined("no wet scene around the player"));
            };
            let handle = SwimSceneHandle::new(scene.clone());
            let Ok(motion) = SwimSceneMotion::at_reset(handle, [at.x, at.y, at.z]) else {
                return Err(Why::Declined("no wet scene around the player"));
            };
            let rest = Frame {
                at: basis.started_at(),
                stall: None,
                motion,
                position: at,
                input: SwimInput::Idle,
                heading: at.heading,
                pitch: 0.0,
                seconds: 0.0,
                kind: swim_kind(world, origin, height, offset),
            };
            owner.reset = None;
            owner.current = Some(rest.clone());
            owner.accepted = Some(rest);
            owner.collision = Some(scene);
            owner.rates = Some((swim, strafe, walk));
            // Begin at this observed boundary; no call is invented before
            // this owner saw the matched reset, body and input. Epoch only
            // schedules publication and is not a new accepted-state stamp.
            owner.last_observed = Some(now);
            owner.epoch = Some(now);
            controls.water.swim_owner.withdraw();
            return Ok(());
        }
        let (input, heading) = observed.expect("checked input");
        let last = owner.last_observed.replace(now).unwrap_or(now);
        let elapsed = now.saturating_duration_since(last);
        let seconds = elapsed.as_secs_f32();
        // Freeze a stalled prefix. Never catch up the unobserved time later.
        if elapsed > eq_client_core::movement::FRAME_CAP {
            let stopped = owner.stall.map_or(last, |(start, _)| start);
            owner.stall = Some((stopped, now));
            return Ok(());
        }
        let consumed: f32 = owner.frames.iter().map(|f| f.seconds).sum();
        if seconds > 1e-5 && consumed + seconds <= 0.24 && owner.frames.len() < 64 {
            let current = owner.current.as_ref().expect("started swim");
            let Ok(kind) = current.motion.kind() else {
                if owner.pending() {
                    owner.invalidated = true;
                    return Ok(());
                }
                owner.retire();
                return Err(Why::Declined("the water around the player is not read"));
            };
            let Ok(native) = input.wet_input(heading, pitch, swim, strafe, walk) else {
                if owner.pending() {
                    owner.invalidated = true;
                    return Ok(());
                }
                owner.retire();
                return Err(Why::Declined("the stroke is not one the frames follow"));
            };
            let (motion, frame) = match current.motion.frame(swim.set_for(kind), native, seconds) {
                Ok(frame) => frame,
                Err(reason) => {
                    trace!(target:"eq_client_render::motion::swim",?reason,mode="physical_floor_swim",verdict="scene_declined",
                        "Physical swim keeps conservative fallback");
                    if owner.pending() {
                        owner.invalidated = true;
                        return Ok(());
                    }
                    controls.water.wet = owner.accepted.as_ref().map_or(controls.water.wet, |f| {
                        f.motion.velocity().quarter_turn(true)
                    });
                    owner.retire();
                    return Err(Why::Declined("the scene gave the stroke up"));
                }
            };
            let from = Vec3::from_array(eq_client_core::render_position(current.position));
            let [x, y, z] = frame.origin;
            let to = Vec3::new(y, z, -x);
            if !online.permits_region_step(from, to, 0.0)
                || super::stop_at_zone_line(online.regions, from, to) != to
            {
                if owner.pending() {
                    owner.invalidated = true;
                    return Ok(());
                }
                controls.water.wet = owner.accepted.as_ref().map_or(controls.water.wet, |f| {
                    f.motion.velocity().quarter_turn(true)
                });
                owner.retire();
                return Err(Why::Declined("the stroke leaves the region"));
            }
            let [x, y, z] = frame.origin;
            let position = WorldPosition {
                x,
                y,
                z,
                heading: facing,
            };
            trace!(target:"eq_client_render::motion::swim", basis=?current.position, proposed=?position,
                dt=seconds,?kind,?input,heading,pitch,body_look_pitch=body_pitch,raw_delta=?frame.raw,floor_snap=frame.floor_snap,
                mode="physical_floor_swim",verdict="completed_unaccepted", "Actual held-input frame; no presentation credit");
            let next = Frame {
                at: now,
                stall: owner.stall.take(),
                motion,
                position,
                input,
                heading,
                pitch,
                seconds,
                kind,
            };
            owner.current = Some(next.clone());
            owner.frames.push(next);
        } else if consumed + seconds > 0.24 || owner.frames.len() >= 64 {
            owner.invalidated = true;
            if owner.pending() {
                return Ok(());
            }
            owner.retire();
            return Err(Why::Declined("the frames under way ran out of time"));
        }
        if owner.pending()
            || owner.awaiting_basis
            || now.saturating_duration_since(
                controls
                    .sample
                    .last_accepted
                    .max(owner.epoch.unwrap_or(controls.sample.last_accepted)),
            ) < START_CYCLE_DURATION
            || owner.frames.is_empty()
        {
            return Ok(());
        }
        let frame = owner.current.as_ref().expect("current frame").clone();
        let mut until = Duration::ZERO;
        let pieces: Result<Vec<_>, _> = owner
            .frames
            .iter()
            .map(|f| {
                until += Duration::from_secs_f32(f.seconds);
                let piece = SwimControl::physical(
                    until, f.heading, f.kind, f.input, f.seconds, f.pitch, f.at,
                )?;
                match f.stall {
                    Some((stopped, resumed)) => piece.after_stall(stopped, resumed),
                    None => Ok(piece),
                }
            })
            .collect();
        let Ok(pieces) = pieces else {
            owner.retire();
            return Err(Why::Declined("the frames under way make no piece"));
        };
        let Ok(tape) = SwimControls::from_physical_frames(
            basis,
            pieces,
            frame.position.heading,
            frame.motion.scene().clone(),
        ) else {
            owner.retire();
            return Err(Why::Declined("the frames under way make no path"));
        };
        let mut request = Stamp {
            session_id: admission,
            created: frame.at,
        }
        .on(MovementRequest::new(MovementMode::Swim, frame.position));
        request.command.heading = HeadingUpdate::Snapshot;
        request.command.asked = owner.frames.iter().any(|f| f.input != SwimInput::Idle);
        let mut poses = super::pose::Path::default();
        let start = owner.accepted.as_ref().expect("accepted swim basis");
        let start_origin = Vec3::from_array(eq_client_core::render_position(start.position));
        poses.completed_position(0.0, start_origin);
        let mut elapsed = 0.0;
        let mut path_xy = 0.0_f64;
        let mut path_xyz = 0.0_f64;
        let mut previous = start.position;
        for frame in &owner.frames {
            let dx = f64::from(frame.position.x) - f64::from(previous.x);
            let dy = f64::from(frame.position.y) - f64::from(previous.y);
            let dz = f64::from(frame.position.z) - f64::from(previous.z);
            path_xy += dx.hypot(dy);
            path_xyz += dx.hypot(dy).hypot(dz);
            previous = frame.position;
            elapsed += frame.seconds;
            let ([x, z], y) = frame
                .motion
                .velocity()
                .quarter_turn(true)
                .units_per_second();
            poses.push(
                elapsed,
                super::pose::Snapshot {
                    horizontal: super::Vec2::new(x, z),
                    vertical: y,
                    forward: match frame.input {
                        SwimInput::Forward(super::Pace::Run)
                        | SwimInput::ForwardStrafe(_, super::Pace::Run) => {
                            super::pose::Forward::Run
                        }
                        SwimInput::Forward(super::Pace::Walk)
                        | SwimInput::ForwardStrafe(_, super::Pace::Walk) => {
                            super::pose::Forward::Walk
                        }
                        SwimInput::Backward => super::pose::Forward::Back,
                        _ => super::pose::Forward::None,
                    },
                },
            );
            poses.completed_position(
                elapsed,
                Vec3::from_array(eq_client_core::render_position(frame.position)),
            );
        }
        poses.origins(
            0.0,
            start_origin,
            Vec3::from_array(eq_client_core::render_position(frame.position)),
            until.as_secs_f32(),
        );
        if let Err(reason) = outbox.post(online.world(), |_| {
            ClientCommand::Step(request.clone().map(|request| StepCommand::Swim {
                request,
                controls: Box::new(tape),
            }))
        }) {
            controls.send_failed(reason);
            return Ok(());
        }
        controls.display.sample_pose = Some(poses);
        controls.turn.sent_yaw = if controls.turn.mouse_heading.is_some() {
            super::SentYaw::MouseSnapshot
        } else {
            super::SentYaw::KeyboardRate
        };
        controls.sample.last_sent = Some(frame.at);
        controls.sample.sent_span = until.as_secs_f32();
        owner.pending = Some(Pending {
            request,
            count: owner.frames.len(),
            path_xy,
            path_xyz,
            seconds: until.as_secs_f32(),
            frame,
        });
        Ok(())
    })();
    controls.water.floor_swim = owner;
    handled
}

fn swim_kind(
    world: &CollisionWorld,
    origin: Vec3,
    height: f32,
    offset: f32,
) -> eq_client_core::movement::water::WetKind {
    world.wet_kind(origin - Vec3::Y * offset, height)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn reset_basis(now: Instant) -> SwimBasis {
        use eq_network_game::movement::{MotionSession, SpeedState, titanium_speeds};
        let calibration = titanium_speeds(&SpeedState {
            run: 0.7,
            walk: 0.46,
            level: 50,
            hit_points: Some((500, 500)),
            rate: 0,
            weight: 0,
            capacity: 100,
            sneaking: false,
            ducking: false,
            zone_id: 1,
            swimming_skill: Some(100),
        })
        .motion
        .unwrap();
        let mut session = MotionSession::new(11, 7, WorldPosition::default(), now)
            .unwrap()
            .with_swimming(true)
            .with_heading_snapshots(true);
        session.calibrate(calibration, now).unwrap();
        session.swim_basis().unwrap()
    }
    #[test]
    fn receipt_alone_or_a_consumed_reset_never_anchors_physical_swim() {
        let now = Instant::now();
        let basis = reset_basis(now);
        let at = WorldPosition::default();
        let mut owner = Control::default();
        owner.receipt(11, at, None, Some(basis), WetVelocity::default());
        assert!(owner.basis.is_none());
        owner.reset(11, at);
        owner.invalidate_reset();
        owner.receipt(11, at, None, Some(basis), WetVelocity::default());
        assert!(owner.basis.is_none());
    }
    #[test]
    fn only_an_untouched_matching_real_reset_survives_a_grant() {
        let now = Instant::now();
        let basis = reset_basis(now);
        let at = WorldPosition::default();
        let mut owner = Control::default();
        owner.reset(11, at);
        let mut preserved = owner.untouched_reset(WetVelocity::default());
        preserved.receipt(11, at, None, Some(basis), WetVelocity::default());
        assert!(preserved.basis.is_some());
        let carried = WetVelocity::from_units_per_second([1.0, 0.0], 0.0);
        let mut consumed = owner.untouched_reset(carried);
        consumed.receipt(11, at, None, Some(basis), WetVelocity::default());
        assert!(consumed.basis.is_none());
        let shifted = WorldPosition { x: 1.0, ..at };
        owner.receipt(11, shifted, None, Some(basis), WetVelocity::default());
        assert!(owner.basis.is_none());
    }
}
