//! Calibrated P99 input; no movement is generated without a session grant.
pub mod aim;
#[cfg(test)]
mod bench;
pub mod boats;
pub mod body;
pub mod body_model;
pub mod choice;
pub mod drawn;
pub mod drops;
pub use drawn::Drawn;
pub mod enter;
mod generations;
pub use generations::water_read;
pub mod launch;
pub mod lead;
pub mod ready;
pub use boats::sweep_depth;
pub mod follow;
pub mod frame_swim;
pub mod frames;
pub mod gate;
pub mod ground;
pub mod headroom;
pub mod idle;
pub mod key_turn;
pub mod land;
pub mod levitation;
pub mod melee;
pub mod owned_swim;
pub mod pad;
pub mod place;
pub mod placement;
pub mod pose;
pub mod propose;
pub mod send;
pub mod shoreline;
pub mod stance;
pub mod steer;
pub mod stride;
pub mod surface;
#[cfg(test)]
mod tests;
pub mod translation;
pub mod wet;

/// What a refused surface proposal puts back: the wet velocity, the
/// airborne state and the hop and jump times.
pub struct SurfaceRollback {
    wet: eq_client_core::movement::water::WetVelocity,
    airborne: Option<eq_client_core::movement::AirborneController>,
    hop: Option<std::time::Instant>,
    hop_applied: Option<std::time::Instant>,
    water_jump: Option<std::time::Instant>,
}

/// What a refused water entry puts back: the airborne state and the wet
/// velocity.
pub struct WaterEntryRollback {
    airborne: Option<AirborneController>,
    wet: eq_client_core::movement::water::WetVelocity,
}

pub use body::PlayerBody;
use eq_client_assets::{
    falls::{ClientFalls, FallCost, FallLanding},
    regions::ZoneLine,
    ui::InstalledClient,
};
use eq_client_core::PostureCommand;
use eq_client_core::ZoningCommand;
use eq_client_core::chat::Notice;
use eq_client_core::hazards::HazardCommand;
use eq_client_core::movement::MotionCommand;
use eq_client_core::movement::keys::{Act, ActSet, Keyboard};
use eq_client_core::{
    Capability, ClientCommand, DiagonalAlong, DiagonalRates, GroundedDiagonal, HeadingUpdate,
    JumpPosture, MovementMode, MovementRequest, Pace, Posture, StepCommand, StrafeSide, Support,
    hazards::Hazard,
    movement::{
        AirborneController, CollisionWorld, Landing, PROVISIONAL_PHYSICS, VerticalPhysics, frame,
        frame::{SentYaw, arc},
        swim_speed,
    },
    qol::{Fix, Settings},
    stamp::Stamp,
    world::ClientWorld,
    world_position,
};
use glam::{Quat, Vec2, Vec3};
pub use placement::{PlacementSource, Placements, ServerPlacement};
use std::time::{Duration, Instant};
use tracing::{debug, trace};

/// `/follow` asked, for the input system to start following the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FollowAsked;

impl FollowAsked {
    /// Whether a typed line is `/follow`, by the official parser's prefix
    /// rule (program read R6: `/fo` and longer).
    pub fn typed(input: &str) -> bool {
        input
            .strip_prefix('/')
            .and_then(|command| command.split_whitespace().next())
            .is_some_and(|name| eq_client_core::chat::abbreviates(name, "follow", 2))
    }
}

/// An observed controller floor sweep, retained without recomputing its basis.
#[derive(Clone, Copy, Debug)]
pub struct CarrierFloor {
    /// The session the sweep was made in.
    pub admission: u64,
    /// When it was made.
    pub queried: Instant,
    /// The feet it was made from.
    pub feet: Vec3,
    /// The carrier the body rode then, by spawn id.
    pub current: Option<u16>,
    /// The carrier found under the feet and its pose, when one was.
    pub support: Option<(
        eq_client_core::movement::CarrierSample,
        eq_client_core::WorldPosition,
    )>,
}

/// What the session grants: the speeds and rates, and a grant still
/// coming into force.
#[derive(Clone)]
pub struct GrantedControls {
    /// The run speed, in units a second.
    pub speed: Option<f32>,
    /// The backward speed.
    pub backward_speed: Option<f32>,
    /// The walk speed.
    pub walk_speed: Option<f32>,
    /// The strafe speed.
    pub strafe_speed: Option<f32>,
    /// The strafe speed with walking selected, where it is slower than
    /// [`Self::strafe_speed`].
    pub strafe_walk_speed: Option<f32>,
    /// Backing up in water, before the water's share applies; the session's
    /// grant (`MotionGrant::swim_backward_units_per_second`).
    pub swim_backward_speed: Option<f32>,
    /// Swimming as the program moves it, where the session's grant reads
    /// it (`MotionGrant::swim`): the inputs and the zone's water set.
    pub swim: Option<eq_client_core::movement::SwimCalibration>,
    /// The rates a diagonal is taken at.
    pub diagonal_rates: DiagonalRates,
    /// The share of the jump speed a jump starts with, as the session
    /// grants it: the health and weight factor.
    pub jump_factor: f32,
    /// The latest grant applied in place and when it arrived, while the
    /// speeds above are still the lower of each across it (`grant`); it
    /// applies whole from the first span that starts after it arrived.
    pub straddle: Option<(Instant, eq_client_core::world::MotionGrant)>,
}

impl Default for GrantedControls {
    fn default() -> Self {
        Self {
            speed: None,
            backward_speed: None,
            walk_speed: None,
            strafe_speed: None,
            strafe_walk_speed: None,
            swim_backward_speed: None,
            swim: None,
            diagonal_rates: DiagonalRates::default(),
            jump_factor: 1.0,
            straddle: None,
        }
    }
}

impl GrantedControls {
    /// The speeds and rates of a grant, and nothing else.
    fn set(&mut self, grant: eq_client_core::world::MotionGrant) {
        self.speed = grant.units_per_second;
        self.backward_speed = grant.backward_units_per_second;
        self.walk_speed = grant.walk_units_per_second;
        self.strafe_speed = grant.strafe_units_per_second;
        self.strafe_walk_speed = grant.strafe_walk_units_per_second;
        self.swim_backward_speed = grant.swim_backward_units_per_second;
        self.swim = grant.swim;
        self.diagonal_rates = grant.diagonal;
        self.jump_factor = if grant.jump_factor.is_finite() {
            grant.jump_factor.clamp(0.0, 1.0)
        } else {
            1.0
        };
    }

    /// Whether the session takes a diagonal.
    const fn diagonals(&self) -> bool {
        self.diagonal_rates.run.is_some() || self.diagonal_rates.walk.is_some()
    }

    /// These with the latest grant whole, where it is still coming into
    /// force for the sample under way.
    pub(crate) fn latest(&self) -> Self {
        let mut latest = self.clone();
        if let Some((_, grant)) = latest.straddle.take() {
            latest.set(grant);
        }
        latest
    }

    /// The strafe speed at `pace`: walking has its own where the session
    /// grants one, and strafes at the running speed otherwise.
    fn strafe(&self, pace: Pace) -> Option<f32> {
        self.strafe_speed.map(|rate| match pace {
            Pace::Walk => self.strafe_walk_speed.unwrap_or(rate),
            Pace::Run => rate,
        })
    }
}

/// What the player has chosen and may do: the pace, autorun, the posture
/// last seen, a stun, and the movement options.
#[derive(Default)]
#[allow(clippy::struct_excessive_bools)] // Independent movement states.
pub struct ChoiceControls {
    /// Walk is selected in place of run.
    pub walking: bool,
    /// Running forward by itself: on and off by the autorun key; a forward
    /// or back key or a posture change turns it off, while turning,
    /// strafing, jumping and attacking leave it on (Titanium program read
    /// N6 of 11-01; the Mac-era client's is unread, and other ways the
    /// program sets it, such as following, are not in this client:
    /// recording checklist 6.359).
    pub autorun: bool,
    /// The other commands the autorun latch holds: what the player held,
    /// but for forward, as the chat line opened. The program keeps
    /// them in one latch with autorun ([`frame::autorun`]), so whatever ends
    /// autorun ends these ([`ChoiceControls::end_autorun`]).
    pub carried: ActSet,
    /// The player's posture as last seen, so a change turns autorun off.
    pub posture: Option<eq_client_core::PostureState>,
    /// The world's count of the player's posture changes as last seen.
    pub posture_changes: u32,
    /// Admission and revision last used to withdraw voluntary input.
    pub stun_revision: Option<(u64, u64)>,
    /// Emission permission, separate from actual held-key/autorun intent.
    pub stunned: bool,
    /// The actual stun also blocks jump and flight's voluntary height changes.
    pub stun_active: bool,
    /// Explicit departures; the session checks the same choices independently.
    pub movement_options: eq_client_core::movement::MovementOptions,
}

impl ChoiceControls {
    /// The pace selected.
    const fn pace(&self) -> Pace {
        if self.walking { Pace::Walk } else { Pace::Run }
    }

    /// Every command the autorun latch holds.
    #[must_use]
    pub const fn latched(&self) -> ActSet {
        let mut latched = self.carried;
        if self.autorun {
            latched.insert(Act::Forward);
        }
        latched
    }

    /// Sets the whole autorun latch.
    pub const fn latch(&mut self, latched: ActSet) {
        self.autorun = latched.contains(Act::Forward);
        self.carried = latched.without(ActSet::of(&[Act::Forward]));
    }

    /// Clears the autorun latch, all of it.
    pub const fn end_autorun(&mut self) {
        self.latch(ActSet::NONE);
    }
}

/// The turn in hand: where the player faces, what the keys and the mouse
/// have turned since the last sample, and how the last yaw sent was chosen.
#[derive(Default)]
pub struct TurnControls {
    /// Actual frame-observed keyboard facing, independent of queued translation.
    pub key_facing: Option<key_turn::Facing>,
    /// A key facing was withdrawn: the next presentation turns the model
    /// back to the accepted heading.
    pub restore_key_facing: bool,
    /// How the last yaw sent was chosen.
    pub sent_yaw: SentYaw,
    /// Where the player faces while the heading sent still turns toward it;
    /// None once the two match.
    pub facing: Option<f32>,
    /// Owned horizontal mouse input waiting for a movement sample, in heading units.
    pub mouse_turn: f32,
    /// Whether a turn key turns left (else right) and when it was first
    /// held, which the turn ramp counts from; None while neither or both
    /// are held.
    pub turn_held: Option<(bool, Instant)>,
    /// Turn completed between samples, retained after the key is released.
    pub released_turn: f32,
    /// Latest immediately displayed Titanium mouse heading awaiting a sample.
    pub mouse_heading: Option<f32>,
}

/// Jumping, falling and headroom.
#[derive(Default)]
pub struct VerticalControls {
    /// The latest underworld check, retained across frames for refusal back-off.
    pub underworld_check: Option<place::UnderworldCheck>,
    /// A safe-point placement awaiting its first floor query in the installed scene.
    pub underworld_floor: Option<eq_client_core::WorldPosition>,
    /// Vertical momentum, present only when the session accepts falls; without it,
    /// stepping off a ledge stops at the edge.
    pub airborne: Option<eq_client_core::movement::AirborneController>,
    /// When a jump was pressed since the last sample; only where falls are simulated.
    pub jump: Option<Instant>,
    /// When the latest jump started; it outlasts a reset, so a new
    /// admission cannot hurry the next.
    pub last_jump: Option<Instant>,
    /// What the jump that just took off costs in endurance, for
    /// the renderer's `spend_endurance` to show.
    pub endurance_spent: Option<u32>,
    /// A jump from standing still crouching first, as both installed
    /// clients do.
    pub crouch: Option<Crouch>,
    /// That crouch sends no posture: it began while the player held a Feign
    /// Death standing (Move While Feigned, 6.454), whose feign the crouch's
    /// duck and stand would end. It keeps its wait (6.600).
    pub quiet_crouch: bool,
    /// The automatic duck's state and scope.
    pub headroom: headroom::State,
    /// The latest resolved own move failed the strict room test; a route
    /// can stop instead of continuing to push at the same ceiling.
    pub headroom_refused: bool,
    /// That refusal was standing and armed an admission-local automatic Duck.
    pub headroom_retry: bool,
    /// The cost of a landing the session's queue had no room to tell; it
    /// goes before the next sample.
    pub unreported: Option<FallCost>,
    /// The admission and the climb a step last told to the session
    /// (`ClimbReach`), so it goes again at each admission and whenever the
    /// body's climb changes.
    pub climb_sent: Option<(u64, f32)>,
}

/// The water: the surface, the shoreline, the wet body and the swim
/// frames.
#[derive(Default)]
pub struct WaterControls {
    /// Both sides of the conversion, until the proposed entry is accepted.
    pub water_entry_rollback: Option<WaterEntryRollback>,
    /// The shoreline hop's ledger.
    pub shoreline: shoreline::Control,
    /// The surface motion's ledger.
    pub surface: surface::Control,
    /// What a refused surface proposal puts back, until its result comes.
    pub surface_rollback: Option<SurfaceRollback>,
    /// When the last jump in water began its up stroke (read R39 B).
    pub water_jump: Option<Instant>,
    /// When the next surface hop may come (actor +0x6c, read R33b 3).
    pub surface_hop: Option<Instant>,
    /// A real shoreline hop, distinct from its attempted-probe cooldown.
    pub surface_hop_applied: Option<Instant>,
    /// The wet body's velocity between samples (0x4bfe0f; reads R33 and
    /// R41). A correction, placement or admission starts it at rest.
    pub wet: eq_client_core::movement::water::WetVelocity,
    /// Matched worker state and the actual physical call ledger.
    pub swim_owner: owned_swim::Owner,
    /// The floor swim's ledger of observed frames.
    pub floor_swim: frame_swim::Control,
}

/// The lift or boat under the player.
#[derive(Default)]
pub struct CarrierControls {
    /// The lift the last sample sent stood on, that sample's stamp and the
    /// height it put the model at: the next pass carries the feet by the
    /// lift's own rise since then, and the model is drawn on the floor.
    pub riding: Option<(u8, Instant, f32)>,
    /// The boat the body rides, by its last submitted sample.
    pub boat: Option<boats::Riding>,
    /// A queued endpoint never becomes the next physics/display basis until
    /// its exact movement result accepts it.
    pub boat_pending: Option<(Instant, Option<boats::Riding>)>,
    /// The last actual controller floor query, distinct from the accepted link.
    pub carrier_floor: Option<CarrierFloor>,
    /// The boat frame the drawn queue is kept in.
    pub visual_boat: Option<boats::DisplayFrame>,
}

/// The samples sent: the one that waits for its answer, when one was last
/// sent and accepted, and why the latest frame sent none.
pub struct SampleControls {
    /// The sample that waits for its answer.
    pub pending: Option<Pending>,
    /// When a sample was last accepted.
    pub last_accepted: Instant,
    /// Whether the body was moving at the last sample.
    pub moving: bool,
    /// Seconds of play the latest sample sent covers: the model shows it
    /// over that long once the session accepts it.
    pub sent_span: f32,
    /// The zone line the body stands in, so that a crossing is asked once.
    pub boundary: BoundaryTracker,
    /// The hold for a server placement with no supported path down.
    pub placement: placement::Check,
    /// Key taps too short for a sample to see held.
    pub taps: TapBuffer,
    /// The latest submitted sample is an ordinary own ground step. Display
    /// catch-up never grants movement or changes the sample's timing.
    pub release_sample: bool,
    /// Why the movement guard refused the latest sample, until one is sent.
    pub refused: Option<String>,
    /// A script-owned proposal refused before it could step off an unsafe edge.
    pub script_drop_refused: Option<(std::sync::Arc<()>, Instant, &'static str)>,
    /// What the samples sent lately asked of the controller and moved.
    pub recent: RecentMotion,
    /// The latest sample's request stamp, and when the session last answered
    /// one; both outlast a reset, so a walk that stops can say how long ago.
    pub last_sent: Option<Instant>,
    /// The request stamp of the latest sample that went out. Unlike
    /// `last_sent`, a step that is not told yet does not move it.
    pub told: Option<Instant>,
    /// How fast the latest sample that went out took the player across the
    /// ground, in the scene's units a second.
    pub pace: Vec3,
    /// When a sample was last answered, accepted or refused.
    pub last_answer: Option<Instant>,
    /// Why the latest frame sent no sample; None when it sent one.
    pub held: Option<Held>,
}

impl Default for SampleControls {
    fn default() -> Self {
        Self {
            pending: None,
            last_accepted: Instant::now(),
            moving: false,
            sent_span: 0.1,
            boundary: BoundaryTracker::default(),
            placement: placement::Check::default(),
            taps: TapBuffer::default(),
            release_sample: false,
            refused: None,
            script_drop_refused: None,
            recent: RecentMotion::default(),
            last_sent: None,
            told: None,
            pace: Vec3::ZERO,
            last_answer: None,
            held: None,
        }
    }
}

/// What is drawn between samples: the playback, the poses, the preview,
/// and what a withdrawn one restores.
#[derive(Default)]
pub struct DisplayControls {
    /// The playback of accepted samples.
    pub visual: Option<VisualMotion>,
    /// Display-only history waiting for this sample's presentation segment.
    pub sample_pose: Option<pose::Path>,
    /// The velocities at the point now drawn.
    pub drawn_pose: Option<pose::Snapshot>,
    /// A submitted, collision-checked dry-ground endpoint may be shown before
    /// its local worker result. It never changes the observed world position.
    pub preview: Option<Preview>,
    /// A withdrawn preview must return to the current observed placement.
    pub restore_preview: bool,
    /// A view turned with a relocated player retires the previous
    /// mouse-display basis.
    pub view_carried: bool,
    /// Accepted catch-up restores translation alone on interruption. Rotation
    /// keeps the existing playback and authority rules.
    pub restore_translation: bool,
    /// World-space placement prepared before input, applied when a root exists.
    pub restored_translation: Option<Vec3>,
}

/// Switches and clocks that only tests set.
#[cfg(any(test, feature = "testing"))]
#[derive(Default)]
#[allow(clippy::struct_excessive_bools)] // Independent movement states.
pub struct TestControls {
    /// Turns the frame-observed key facing off.
    pub suppress_key_facing: bool,
    /// Private timing probes compare the unchanged accepted-only path in the
    /// same binary. This switch is absent from production builds.
    pub suppress_submitted_preview: bool,
    /// Turns the completed ground frames off.
    pub suppress_ground: bool,
    /// Counts of the melee assist's decisions and proposals.
    pub melee: MeleeObservations,
    /// What a test gives the sampler and reads back from it.
    pub sampling: TestSampling,
    /// Deterministic elapsed time for command-equivalence fixtures only.
    pub suppress_release_catchup: bool,
    /// Turns surface motion off.
    pub suppress_surface: bool,
    /// Deterministic frame clock for the command-parity fixture only.
    pub now: Option<Instant>,
    /// Turns the floor swim off.
    pub suppress_floor_swim: bool,
}

/// The movement system's state between frames, in groups by what each part
/// serves.
#[derive(Default)]
#[cfg_attr(feature = "bevy", derive(bevy_ecs::resource::Resource))]
pub struct Controls {
    /// What the session grants: the speeds and rates, and a grant still
    /// coming into force.
    pub granted: GrantedControls,
    /// What the player has chosen and may do: the pace, autorun, the posture
    /// last seen, a stun, and the movement options.
    pub choices: ChoiceControls,
    /// The turn in hand: where the player faces, what the keys and the mouse
    /// have turned since the last sample, and how the last yaw sent was chosen.
    pub turn: TurnControls,
    /// Jumping, falling and headroom.
    pub vertical: VerticalControls,
    /// The water: the surface, the shoreline, the wet body and the swim
    /// frames.
    pub water: WaterControls,
    /// The lift or boat under the player.
    pub carrier: CarrierControls,
    /// The samples sent: the one that waits for its answer, when one was last
    /// sent and accepted, and why the latest frame sent none.
    pub sample: SampleControls,
    /// What is drawn between samples: the playback, the poses, the preview,
    /// and what a withdrawn one restores.
    pub display: DisplayControls,
    /// The teleport pad crossing under way.
    pub pad: Option<pad::PendingPad>,
    /// The landing a pad's first step ended with, kept for the next frame's
    /// fall report.
    pub pad_landing: Option<Landing>,
    /// The group member the player follows on foot (`/follow`).
    pub following: Option<follow::Following>,
    /// Opt-in melee positioning; every reset discards its target and approach.
    pub melee: melee::Assist,
    /// The completed ground frames' ledger.
    pub ground: ground::Control,
    /// The ordinary path a frame at a time, while it moves a player the
    /// ground frame had on the move.
    pub stride: Option<stride::Stride>,
    /// What moves the player, and why nothing nearer the program does.
    pub physics: choice::Choices,
    /// Switches and clocks that only tests set.
    #[cfg(any(test, feature = "testing"))]
    pub test: TestControls,
}

/// What a pending sample asked for.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum PendingKind {
    /// A movement sample.
    Move,
    /// A zone line crossing.
    Crossing,
    /// A local-player underworld check.
    Underworld,
}

/// A sample sent and not yet answered.
#[derive(Clone, Copy)]
pub struct Pending {
    /// The session it was sent in.
    pub session_id: u64,
    /// When it was made, which its answer names.
    pub created: Instant,
    /// What it asked for.
    pub kind: PendingKind,
}

/// A submitted dry-ground endpoint shown before its result.
#[derive(Clone, Copy)]
pub struct Preview {
    session_id: u64,
    /// When its sample was made.
    pub created: Instant,
    position: eq_client_core::WorldPosition,
}

/// Whether local liquid checks have a worker position on which to base a sample.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum LiquidBasis {
    /// No sample waits: the world position is the worker's.
    Observed,
    /// A sample waits for its result.
    Pending,
    /// A sample has waited past [`MOVE_RESULT_WAIT`].
    Unconfirmed,
}

/// How long a sample's result is waited for before the position counts as
/// unconfirmed.
pub const MOVE_RESULT_WAIT: Duration = Duration::from_millis(250);

/// How far a jump from standing still has come: with no forward input,
/// Titanium (0x4acb42-0x4acb50) and the Mac-era client both crouch before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Crouch {
    /// Crouched; it stands up and jumps at this time.
    Until(Instant),
    /// Stood up: the jump waiting for the next sample goes as it is.
    Over,
}

/// Why a frame sent no movement sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// The session took movement away, or never granted it.
    Withdrawn,
    /// A sample is out and its answer has not come back.
    Waiting,
    /// Too soon after the last answer, or a landing's damage or a zone
    /// crossing went first.
    Gate,
    /// Nothing asked to move: no direction, turn, fall or jump.
    NoSpeed,
    /// The player's body, the camera or the zone's collision is missing.
    NoBody,
    /// A fresh server placement is below the installed collision floor.
    PlacementBlocked,
    /// The session's queue refused the sample.
    Refused,
}

/// The level displacement each sample sent over the last second asked of the
/// controller, and what it moved, so a walk that stops can say which.
#[derive(Default)]
pub struct RecentMotion(std::collections::VecDeque<(Instant, Vec3, Vec3)>);

/// What the samples sent over the last second asked and moved, as level
/// distances.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MotionSummary {
    /// How many samples were sent.
    pub samples: usize,
    /// The distance asked, summed sample by sample.
    pub asked: f32,
    /// The distance moved, summed sample by sample.
    pub moved: f32,
    /// How far the samples moved altogether, start to end.
    pub net: f32,
}

impl RecentMotion {
    const SPAN: Duration = Duration::from_secs(1);

    /// Adds a sample sent at `now` and drops those over a second old.
    pub fn record(&mut self, now: Instant, asked: Vec3, moved: Vec3) {
        self.0.push_back((now, asked, moved));
        while self
            .0
            .front()
            .is_some_and(|(at, ..)| now.duration_since(*at) > Self::SPAN)
        {
            self.0.pop_front();
        }
    }

    /// The samples sent within the second before `now`.
    pub fn last_second(&self, now: Instant) -> MotionSummary {
        let level = |v: Vec3| Vec2::new(v.x, v.z).length();
        let (mut summary, mut net) = (MotionSummary::default(), Vec3::ZERO);
        for (_, asked, moved) in self
            .0
            .iter()
            .filter(|(at, ..)| now.saturating_duration_since(*at) <= Self::SPAN)
        {
            summary.samples += 1;
            summary.asked += level(*asked);
            summary.moved += level(*moved);
            net += *moved;
        }
        summary.net = level(net);
        summary
    }
}

/// Trigger once on entry, never merely because admission places us on a line.
#[derive(Default)]
pub struct BoundaryTracker {
    initialized: bool,
    current: Option<ZoneLine>,
}
impl BoundaryTracker {
    /// Takes the zone line the body is in now. The line's destination comes
    /// back once, on the frame the body enters it.
    pub fn observe(
        &mut self,
        next: Option<ZoneLine>,
    ) -> Option<eq_client_core::ZoneLineDestination> {
        let entered = self.initialized && next != self.current;
        self.initialized = true;
        self.current = next;
        if !entered {
            return None;
        }
        next.map(line_destination)
    }
}

/// An installed zone's line as the session is asked to cross it.
#[must_use]
pub const fn line_destination(line: ZoneLine) -> eq_client_core::ZoneLineDestination {
    match line {
        ZoneLine::Reference(number) => eq_client_core::ZoneLineDestination::Reference(number),
        ZoneLine::Absolute {
            zone_id,
            position: [x, y, z],
            heading,
        } => eq_client_core::ZoneLineDestination::Absolute {
            zone_id,
            position: eq_client_core::WorldPosition { x, y, z, heading },
        },
    }
}
impl Controls {
    fn melee_input(&self, side: f32) -> melee::OrbitInput {
        melee::OrbitInput {
            side,
            strafe: if self.choices.walking {
                self.granted.strafe_walk_speed.or(self.granted.strafe_speed)
            } else {
                self.granted.strafe_speed
            }
            .unwrap_or(0.)
            .min(self.granted.speed.unwrap_or(0.).max(0.)),
            walking: self.choices.walking,
            ..Default::default()
        }
    }

    /// Whether melee positioning holds the camera on its target.
    pub fn melee_camera_locked(&self, world: &ClientWorld) -> bool {
        self.melee.camera_locked(world, self.now())
    }

    /// The melee assist's phase, its reason and its target, for the status
    /// display.
    pub fn melee_status(&self) -> (&'static str, &'static str, Option<u16>) {
        let (state, reason) = self.melee.status();
        (state, reason, self.melee.target_id())
    }

    /// The melee assist's state as JSON, for the script report.
    pub fn melee_report(&self) -> serde_json::Value {
        let (state, reason, target) = self.melee_status();
        serde_json::json!({"state":state,"reason":reason,"target_id":target,
            "admission_id":self.melee.admission_id(), "motion_proposed":self.melee.proposed(),
            "radius":self.melee.radius(),"facing_owner":self.melee.owns_facing_name()})
    }

    /// The session the melee assist was decided in.
    pub fn melee_admission(&self) -> Option<u64> {
        self.melee.admission_id()
    }
    /// Whether melee positioning proposed a move this pass.
    pub fn melee_proposed(&self) -> bool {
        self.melee.proposed()
    }
    /// Who steers the facing, as a word: `melee` or `ordinary`.
    pub fn melee_facing_owner(&self) -> &'static str {
        self.melee.owns_facing_name()
    }
    /// The time now; a test's clock where one is set.
    #[cfg_attr(
        not(test),
        allow(
            clippy::unused_self,
            reason = "the injected test clock is per controller"
        )
    )]
    pub fn now(&self) -> Instant {
        #[cfg(any(test, feature = "testing"))]
        if let Some(now) = self.test.now {
            return now;
        }
        Instant::now()
    }

    /// Whether the playback has a translation cursor of its own.
    pub fn has_translation_playhead(&self) -> bool {
        self.display
            .visual
            .as_ref()
            .is_some_and(|visual| visual.translation.is_some())
    }

    fn refuse_key_facing(&mut self) {
        if self.turn.key_facing.take().is_some() {
            self.turn.restore_key_facing = true;
            self.turn.released_turn = 0.;
            self.turn.facing = None;
        }
    }

    fn yield_key_facing(&mut self, drawn: Drawn) {
        if self.turn.key_facing.take().is_some() {
            // A new orientation owner starts from the actual drawn yaw;
            // old keyboard samples must not resume their heading playback.
            // During keyboard ownership the queue is left untouched so
            // translation's existing compatibility checks stay intact.
            let rotation = self.carrier.visual_boat.map_or(drawn.rotation, |frame| {
                boats::to_local(frame.pose, drawn).rotation
            });
            if let Some(visual) = self.display.visual.as_mut() {
                visual.face(rotation);
            }
        }
    }

    /// Starts only the exact endpoint already accepted by the local command
    /// queue and collision sweep. The worker remains authoritative for the
    /// simulation, permission checks and the next movement sample's basis.
    pub fn preview_sample(
        &mut self,
        session_id: Option<u64>,
        created: Instant,
        from: Drawn,
        position: eq_client_core::WorldPosition,
    ) {
        #[cfg(any(test, feature = "testing"))]
        if self.test.suppress_submitted_preview {
            return;
        }
        let Some(session_id) = session_id else { return };
        // Only a matching worker result can retire the immediately shown
        // mouse heading. Doing so while queuing a preview restores old yaw.
        let mouse_heading = self.turn.mouse_heading;
        let pose = self.display.sample_pose.take();
        self.display_in_frame(from, position, self.turn.facing, pose);
        self.turn.mouse_heading = mouse_heading;
        self.display.preview = Some(Preview {
            session_id,
            created,
            position,
        });
    }

    /// A matching result settles the preview once. Acceptance cannot replay
    /// its distance; a refusal or changed endpoint replaces it with the
    /// worker's observed placement, never a second provisional segment.
    pub fn reconcile_preview(
        &mut self,
        session_id: Option<u64>,
        created: Instant,
        position: eq_client_core::WorldPosition,
        refused: bool,
    ) -> bool {
        let changed = self.display.preview.is_some_and(|preview| {
            Some(preview.session_id) == session_id
                && preview.created == created
                && preview.position != position
        });
        if self.is_pending_move(session_id, created) && (refused || changed) {
            // Boat motion has no submitted translation preview, but its
            // held-facing preview must also yield to a genuine local refusal.
            self.refuse_key_facing();
        }
        let Some(preview) = self
            .display
            .preview
            .filter(|preview| Some(preview.session_id) == session_id && preview.created == created)
        else {
            return false;
        };
        self.display.preview = None;
        // A local translation refusal never withdraws the player's mouse
        // orientation. Only its matching accepted heading retires that
        // preview; a genuine server placement still resets the controls.
        if !refused
            && self
                .turn
                .mouse_heading
                .is_some_and(|heading| arc(heading, position.heading) == 0.0)
        {
            self.turn.mouse_heading = None;
        }
        if refused || preview.position != position {
            self.display.visual = Some(VisualMotion::at(position));
            self.display.drawn_pose = None;
            self.display.sample_pose = None;
        }
        true
    }

    /// Puts the playback back at the observed position after a withdrawn
    /// preview.
    pub fn restore_observed_preview(&mut self, world: &ClientWorld) {
        if std::mem::take(&mut self.display.restore_preview) {
            self.display.preview = None;
            self.display.visual = world
                .player()
                .map(|player| VisualMotion::at(player.position));
        }
    }

    fn translation_basis(&self, position: Vec3) -> Vec3 {
        self.carrier.visual_boat.map_or(position, |frame| {
            if let Some(riding) = self.carrier.boat.filter(|riding| {
                riding.sample.spawn_id == frame.sample.spawn_id
                    && riding.sample.incarnation == frame.sample.incarnation
            }) {
                Vec3::from_array(eq_client_core::render_position(
                    eq_client_core::movement::carrier_local(riding.pose, riding.position),
                ))
            } else {
                boats::to_local(frame.pose, Drawn::from_translation(position)).translation
            }
        })
    }

    /// Works out, before input, where an interrupted catch-up puts the
    /// translation back.
    pub fn prepare_translation_restore(&mut self, world: &ClientWorld) {
        if self.display.restore_translation
            && let Some(player) = world.player()
        {
            let position = Vec3::from_array(eq_client_core::render_position(player.position));
            let basis = self.translation_basis(position);
            self.display.restore_translation = false;
            self.display.restored_translation = Some(position);
            if let Some(visual) = self.display.visual.as_mut() {
                // Clear the interrupted path before input can append a fresh
                // legal step. Present must not discard that step a second time.
                visual.translation = Some(translation::Playhead::at(basis));
            }
        }
    }

    /// Puts the prepared translation on the drawn root.
    pub fn apply_translation_restore(&mut self, transform: &mut Drawn) {
        if let Some(position) = self.display.restored_translation.take() {
            transform.translation = position;
        }
    }

    /// Turns the drawn root to the key facing, or back to the accepted heading
    /// after a withdrawn one. Returns whether the model follows the heading,
    /// while a key facing is in force.
    pub fn present_key_facing(
        &mut self,
        world: &ClientWorld,
        transform: &mut Drawn,
    ) -> Option<bool> {
        let now = self.now();
        let carrier = self.carrier.visual_boat;
        let keyboard = self.turn.key_facing.as_mut().map(|facing| {
            facing.carry(carrier);
            (facing.heading, facing.follow)
        });
        let heading = if let Some((heading, _)) = keyboard {
            self.turn.restore_key_facing = false;
            Some(heading)
        } else if std::mem::take(&mut self.turn.restore_key_facing) {
            world.player().map(|player| {
                self.carrier
                    .boat
                    .and_then(|riding| riding.carried(world.carriers(), now))
                    .map_or(player.position.heading, |riding| riding.position.heading)
            })
        } else {
            None
        };
        if let Some(heading) = heading {
            transform.rotation = Quat::from_rotation_y(eq_client_core::render_heading(heading));
            if keyboard.is_none() {
                // A refused prediction restores the accepted orientation.
                let rotation = carrier.map_or(transform.rotation, |frame| {
                    boats::to_local(frame.pose, *transform).rotation
                });
                if let Some(visual) = self.display.visual.as_mut() {
                    visual.face(rotation);
                }
            }
        }
        keyboard.map(|(_, follow)| follow)
    }

    /// Plays the accepted samples on by `seconds`. Returns whether the model
    /// follows the heading.
    pub fn advance_display(&mut self, seconds: f32, transform: &mut Drawn) -> bool {
        let Some(visual) = self.display.visual.as_mut() else {
            return false;
        };
        visual.advance(seconds, transform);
        let follow_heading = visual.follow_heading;
        let pose = visual.drawn_pose();
        if visual.finished() {
            self.display.visual = None;
        }
        self.display.drawn_pose = pose;
        follow_heading
    }

    /// Queues a locally accepted sample without changing the simulation
    /// position. Samples play in order over their own spans. A dry-ground
    /// submission may already be playing through `preview_sample`; its exact
    /// result is settled by `reconcile_preview` rather than queued twice.
    /// No playback advances beyond its submitted, collision-checked endpoint.
    /// A sample accepted while the last still plays waits its turn; when
    /// none is left the model stands at the newest endpoint. Display only;
    /// inferred, recording checklist 6.340 (the official client moves its
    /// own player every frame).
    ///
    /// The model shows where the player faces, which the heading sent may
    /// still be turning toward. A facing change beyond what the turn keys
    /// turn in the sample's span is the player facing a new way at once, so
    /// it shows at once while the positions still play.
    pub fn display_sample(&mut self, from: Drawn, position: eq_client_core::WorldPosition) {
        let pose = self
            .display
            .sample_pose
            .take()
            .filter(|_| self.sample.refused.is_none());
        self.display_in_frame(from, position, self.turn.facing, pose);
    }

    /// Plays accepted rider motion in the boat frame; carry is applied only
    /// when drawing. Pending and refused endpoints never enter this queue.
    pub fn display_carrier_sample(
        &mut self,
        from: Drawn,
        position: eq_client_core::WorldPosition,
        carriers: &eq_client_core::movement::Carriers,
    ) {
        let now = self.now();
        let carried = self.carrier.boat.and_then(|riding| {
            riding
                .carried(carriers, now)
                .map(|carried| (riding, carried))
        });
        if let Some(frame) = self.carrier.visual_boat
            && carried.is_none_or(|(_, riding)| {
                riding.sample.spawn_id != frame.sample.spawn_id
                    || riding.sample.incarnation != frame.sample.incarnation
            })
        {
            if let Some(visual) = self.display.visual.as_mut() {
                visual.map(|transform| boats::to_world(frame.pose, transform));
            }
            self.carrier.visual_boat = None;
        }
        if let Some((riding, carried)) = carried {
            if self.carrier.visual_boat.is_none()
                && let Some(visual) = self.display.visual.as_mut()
            {
                visual.map(|transform| boats::to_local(carried.pose, transform));
            }
            let drawn_pose = self
                .carrier
                .visual_boat
                .map_or(carried.pose, |frame| frame.pose);
            let from = Drawn {
                // The drawn root still belongs to the last displayed frame.
                // Converting its position with the newer sample's pose invents
                // deck travel whenever an idle display queue is restarted.
                // Rotation retains the existing sample clock and basis.
                translation: boats::to_local(drawn_pose, from).translation,
                ..boats::to_local(carried.pose, from)
            };
            let local = eq_client_core::movement::carrier_local(riding.pose, position);
            let facing = self
                .turn
                .facing
                .map(|heading| (heading - carried.pose.heading).rem_euclid(512.0));
            self.carrier.visual_boat = Some(boats::DisplayFrame {
                sample: carried.sample,
                pose: carried.pose,
            });
            // The path was walked in the world, so only its velocities say
            // anything of a deck.
            let mut pose = self
                .display
                .sample_pose
                .take()
                .filter(|_| self.sample.refused.is_none());
            if let Some(pose) = pose.as_mut() {
                pose.clear_positions();
            }
            self.display_in_frame(from, local, facing, pose);
        } else {
            self.display_sample(from, position);
        }
    }

    fn display_in_frame(
        &mut self,
        mut from: Drawn,
        position: eq_client_core::WorldPosition,
        facing: Option<f32>,
        pose: Option<pose::Path>,
    ) {
        if let Some(position) = self.display.restored_translation {
            from.translation = self.translation_basis(position);
        }
        if self
            .turn
            .mouse_heading
            .is_some_and(|heading| arc(heading, position.heading) == 0.0)
        {
            self.turn.mouse_heading = None;
        }
        let rotation = Quat::from_rotation_y(eq_client_core::render_heading(
            facing.unwrap_or(position.heading),
        ));
        let to =
            Drawn::from_translation(Vec3::from_array(eq_client_core::render_position(position)))
                .with_rotation(rotation);
        let span = self.sample.sent_span;
        // Measured from the facing the last sample asked for, which the
        // model shows once that sample has played: a turn key's sample can
        // arrive before then.
        let asked = self
            .display
            .visual
            .as_ref()
            .map_or(from.rotation, |visual| visual.last().rotation);
        let limit = TURN_RATE * span / 512.0 * std::f32::consts::TAU;
        // A turn key turns at most the limit in a span; the 1% margin keeps
        // rounding in the angle between two rotations from making that a snap.
        let snap = match self.turn.sent_yaw {
            SentYaw::Ordinary | SentYaw::KeyboardRate => {
                asked.angle_between(rotation) > limit * 1.01
            }
            SentYaw::MouseRate => false,
            SentYaw::MouseSnapshot => true,
        };
        let segment = Segment {
            to,
            span,
            snap,
            follow_heading: self.turn.sent_yaw != SentYaw::Ordinary,
            pose,
        };
        let restored = self.display.restored_translation.is_some();
        match self
            .display
            .visual
            .as_mut()
            .filter(|visual| !visual.finished())
        {
            Some(visual) if visual.played() => {
                // Only step heights are still being drawn: the model is
                // shown under or over the endpoint it has played to, which
                // is where this sample starts.
                if !restored {
                    from.translation = visual.to.translation;
                }
                *visual = visual.restart(from, segment);
            }
            Some(visual) => {
                // A new way shows at once, though the samples before it are
                // still playing their positions.
                if snap {
                    visual.face(rotation);
                }
                if let Some(playhead) = visual.translation.as_mut() {
                    playhead.push(&segment);
                }
                visual.queue.push_back(segment);
            }
            None => self.display.visual = Some(VisualMotion::start(from, segment)),
        }
    }
    /// Selects a granted locomotion mode without modifying its timing budget.
    pub fn intent(
        &self,
        keys: &Keyboard,
        scripted: ActSet,
        focused: bool,
        (yaw, heading): (f32, f32),
        look: Option<&Look>,
    ) -> MotionInput {
        self.intent_at(&self.granted, keys, scripted, focused, (yaw, heading), look)
    }

    /// The same at these speeds.
    pub(crate) fn intent_at(
        &self,
        granted: &GrantedControls,
        keys: &Keyboard,
        scripted: ActSet,
        focused: bool,
        (yaw, heading): (f32, f32),
        look: Option<&Look>,
    ) -> MotionInput {
        let focused = focused && !self.choices.stunned;
        let looking = look.filter(|look| focused && look.held);
        let looking_ahead = looking.is_some_and(|look| look.left);
        // A complete tap can arrive between render frames. Preserve its press edge
        // for this one sample without mutating the frame's held-key state.
        let keys = keys.sampled();
        let held = keys.holding(scripted);
        let turn = if focused {
            let turning = |act| scripted.contains(act) || (looking.is_none() && keys.held(act));
            f32::from(turning(Act::TurnLeft)) - f32::from(turning(Act::TurnRight))
        } else {
            0.0
        };
        let mut intent = movement_input(
            held,
            (
                focused,
                looking_ahead,
                self.choices.autorun && !self.choices.stunned,
            ),
            yaw,
            heading,
            granted.speed.unwrap_or(0.0),
            granted.backward_speed,
            turn,
        );
        if self.choices.walking && intent.mode == MovementMode::Forward {
            intent.mode = MovementMode::Walk;
            intent.speed = granted.walk_speed.unwrap_or(0.0);
        }
        // Only physical turn bindings change meaning while looking.
        let sideways = |replace_turn| {
            let strafing = |strafe, turn| held.held(strafe) || (replace_turn && keys.held(turn));
            // The program reads the right key last, and it wins.
            if strafing(Act::StrafeRight, Act::TurnRight) {
                1.0
            } else {
                -f32::from(strafing(Act::StrafeLeft, Act::TurnLeft))
            }
        };
        let diagonal_available = granted.diagonals();
        if diagonal_available
            && focused
            && !self.choices.movement_options.fly
            && !self.choices.stun_active
        {
            intent.diagonal = self.diagonal(
                granted,
                &intent,
                (heading, looking_ahead),
                sideways(looking.is_some()),
            );
        }
        // Retain the existing cardinal choice as the collision/fall fallback.
        let sideways =
            sideways(looking.is_some() && (!looking_ahead || self.choices.movement_options.fly));
        // Autorun is a held forward key.
        let longitudinal_key =
            held.held(Act::Forward) || held.held(Act::Back) || self.choices.autorun;
        if focused && sideways != 0.0 {
            let radians = eq_client_core::render_heading(heading);
            let right = Vec3::new(radians.sin(), 0.0, radians.cos()).cross(Vec3::Y) * sideways;
            let strafe = granted.strafe(self.choices.pace());
            if self.choices.movement_options.fly
                && intent.direction != Vec3::ZERO
                && (longitudinal_key || looking_ahead)
            {
                if let Some(diagonal) =
                    self.diagonal(granted, &intent, (heading, looking_ahead), sideways)
                {
                    intent.direction = diagonal.velocity / diagonal.longitudinal;
                } else if let Some(rate) = strafe
                    && intent.speed > 0.0
                {
                    intent.direction += right * (rate / intent.speed);
                }
            } else if !longitudinal_key {
                intent.preserve_facing = true;
                if let Some(rate) = strafe {
                    intent.mode = MovementMode::Strafe(self.choices.pace());
                    intent.strafing = Some(side(sideways));
                    intent.speed = rate;
                    intent.direction = right;
                } else {
                    intent.mode = MovementMode::Forward;
                    intent.direction = Vec3::ZERO;
                }
            }
        }
        let run_factor = if intent.mode == MovementMode::Forward {
            self.choices.movement_options.run_speed_multiplier.factor()
        } else {
            1.0
        };
        intent.speed *= run_factor;
        if self.choices.movement_options.fly && focused {
            intent.direction.y = if self.choices.stun_active {
                0.0
            } else {
                held.axis(Act::Duck, Act::Jump)
            };
            intent.direction = intent.direction.normalize_or_zero();
            // Run boost changes only horizontal speed, including during flight.
            intent.direction.y /= run_factor;
        }
        intent
    }

    /// Composes granted longitudinal and lateral ground motion as independent components.
    fn diagonal(
        &self,
        granted: &GrantedControls,
        intent: &MotionInput,
        (heading, looking_ahead): (f32, bool),
        sideways: f32,
    ) -> Option<DiagonalIntent> {
        if sideways == 0.0 || intent.direction == Vec3::ZERO || intent.speed <= 0.0 {
            return None;
        }
        let radians = eq_client_core::render_heading(heading);
        let facing = Vec3::new(radians.sin(), 0.0, radians.cos());
        // The mouse's forward path follows the camera in this client. It
        // can use the body-relative budget once those headings agree.
        if !(intent.preserve_facing || looking_ahead && intent.direction.abs_diff_eq(facing, 1e-5))
        {
            return None;
        }
        let along = match intent.mode {
            MovementMode::Forward => DiagonalAlong::Run,
            MovementMode::Walk => DiagonalAlong::Walk,
            MovementMode::Backward => DiagonalAlong::Backward {
                walking: self.choices.walking,
            },
            _ => return None,
        };
        let request = GroundedDiagonal {
            along,
            side: side(sideways),
        };
        let lateral = granted.diagonal_rates.for_mode(request)?;
        let longitudinal = if along == DiagonalAlong::Run {
            intent.speed * self.choices.movement_options.run_speed_multiplier.factor()
        } else {
            intent.speed
        };
        let velocity = intent.direction * longitudinal + facing.cross(Vec3::Y) * sideways * lateral;
        Some(DiagonalIntent {
            request,
            longitudinal,
            lateral,
            velocity,
        })
    }
    /// Whether autorun is latched, for tests elsewhere in the crate.
    #[cfg(any(test, feature = "testing"))]
    pub const fn autorun(&self) -> bool {
        self.choices.autorun
    }

    /// Latches autorun, for tests elsewhere in the crate.
    #[cfg(any(test, feature = "testing"))]
    pub const fn set_autorun(&mut self, on: bool) {
        self.choices.autorun = on;
    }

    /// Starts motion afresh, as an admission, a zone or a server's
    /// correction does. The walk toggle is the player's and stays as they
    /// left it, as walking is never faster than running. Across a zone line
    /// that is read: Titanium's zone-in reset (0x4a861d) doesn't write the
    /// run flag (read R28b). Whether it is kept across a new login is
    /// unread, as the two setup routines that set it to running (0x4a4ea7,
    /// 0x4a7eb7) aren't placed yet (recording checklist 6.363). Autorun ends:
    /// the online reset of every admission and zoning calls this, as
    /// Titanium's zone setup clears the autorun latch on every zone-in (read
    /// R26; 0x4a861d), and a grant or a server's move that keeps it restores
    /// it around the call.
    pub fn reset(&mut self, speed: Option<f32>) {
        self.water.shoreline.reset();
        let mut ground = std::mem::take(&mut self.ground);
        let native = ground.active() || self.stride.is_some();
        ground.retire();
        let restore_preview =
            self.display.restore_preview || self.display.preview.is_some() || native;
        let restore_translation = self.display.restore_translation
            || self.display.restored_translation.is_some()
            || self.has_translation_playhead()
            || native;
        *self = Self {
            granted: GrantedControls {
                speed,
                ..GrantedControls::default()
            },
            display: DisplayControls {
                restore_preview,
                view_carried: self.display.view_carried,
                restore_translation,
                ..DisplayControls::default()
            },
            sample: SampleControls {
                last_sent: self.sample.last_sent,
                told: self.sample.told,
                last_answer: self.sample.last_answer,
                placement: self.sample.placement,
                // A grant or correction resets prediction, but the same
                // worker can still consume a move that was already queued.
                pending: self
                    .sample
                    .pending
                    .filter(|pending| pending.kind == PendingKind::Move),
                #[cfg(any(test, feature = "testing"))]
                last_accepted: self.now(),
                ..SampleControls::default()
            },
            vertical: VerticalControls {
                last_jump: self.vertical.last_jump,
                ..VerticalControls::default()
            },
            water: WaterControls {
                shoreline: std::mem::take(&mut self.water.shoreline),
                ..WaterControls::default()
            },
            choices: ChoiceControls {
                walking: self.choices.walking,
                stun_revision: self.choices.stun_revision,
                movement_options: self.choices.movement_options,
                ..ChoiceControls::default()
            },
            // A correction or a server's move keeps following, which then
            // ends by its own rules; a new admission ends it in `input`.
            following: self.following.take(),
            ground,
            #[cfg(any(test, feature = "testing"))]
            test: TestControls {
                suppress_release_catchup: self.test.suppress_release_catchup,
                suppress_surface: self.test.suppress_surface,
                suppress_floor_swim: self.test.suppress_floor_swim,
                now: self.test.now,
                ..TestControls::default()
            },
            ..Self::default()
        };
    }

    /// A same-zone landing ends the old move and probes collision afresh.
    /// Input goes on as after any server's move: the program's same-zone
    /// warp touches no input (read R18, 0x48aaa6).
    pub fn same_zone_landed(&mut self) {
        self.rebase();
        self.sample.pending = None;
        self.sample.placement = placement::Check::default();
        // The program's same-zone placement probes for its floor from a
        // unit above the received origin and stands a body left under that
        // floor on it (eqgame.exe 0x48ab46-0x48abaf, 0x48b6c5-0x48b7aa).
        // A body that does not fall here has no controller to probe with.
        if let Some(airborne) = self.vertical.airborne.as_mut() {
            *airborne = AirborneController::placed(placement::TITANIUM_PLACEMENT_PROBE);
        }
    }

    /// The safe point keeps facing and discards momentum, including a turn
    /// still ramping up, the old airborne peak, and carrier and door links.
    pub fn underworld_landed(&mut self, landing: eq_client_core::WorldPosition) {
        self.same_zone_landed();
        self.vertical.underworld_floor = Some(landing);
        self.turn = TurnControls::default();
        self.vertical.jump = None;
        self.vertical.crouch = None;
    }

    /// A local pad assigns the origin but leaves the actual velocities in
    /// place (0x48aaa6, read6.654). Its first physics step, not this reset,
    /// may clear vertical speed using the separately cached arrival floor.
    /// \[R\] This move also keeps fall-start (actor +0x4c); landing at
    /// 0x48b6c5 clears it. A below-soles first step keeps the old peak (H2).
    pub fn local_pad_landed(&mut self) {
        let airborne = self.vertical.airborne.take();
        let wet = self.water.wet;
        self.same_zone_landed();
        self.vertical.airborne = airborne;
        self.water.wet = wet;
    }

    /// A control transition never revokes calibrated speed or existing
    /// vertical momentum. Remember revisions so start/expiry in one frame
    /// still discard pending taps, facing and a crouched jump. Native input
    /// collection (0x4a1d74) leaves actual autorun/held intent in place while
    /// permission is blocked; fresh samples may resume after expiry.
    fn observe_stun(&mut self, world: &ClientWorld) -> bool {
        let revision = world.session_id().zip(world.stun_revision());
        let changed = revision != self.choices.stun_revision;
        self.choices.stun_revision = revision;
        let stunned = world.is_stunned();
        self.choices.stun_active = stunned;
        self.choices.stunned = stunned && !self.choices.movement_options.walk_while_stunned;
        if stunned || (changed && revision.is_some()) {
            self.turn.restore_key_facing |= self.turn.key_facing.take().is_some();
            self.water.shoreline.reset();
            self.sample.taps = TapBuffer::default();
            self.vertical.jump = None;
            self.vertical.crouch = None;
            self.turn.facing = None;
            self.turn.mouse_turn = 0.0;
            self.turn.turn_held = None;
            self.turn.released_turn = 0.0;
            self.turn.mouse_heading = None;
        }
        if changed && revision.is_some() {
            self.sample.moving = false;
            self.stop_leading();
            self.display.restore_preview |= self.display.preview.take().is_some();
        }
        self.choices.stunned
    }

    /// A permission change cannot bank displacement or carry a jump/fall into flight.
    pub fn choose_movement(&mut self, options: eq_client_core::movement::MovementOptions) {
        let previous = std::mem::replace(&mut self.choices.movement_options, options);
        if previous.same_permissions(options) {
            return;
        }
        self.turn.restore_key_facing |= self.turn.key_facing.take().is_some();
        self.stop_leading();
        self.display.restore_preview |= self.display.preview.take().is_some();
        self.water.shoreline.reset();
        if previous.fly != options.fly {
            self.vertical.airborne = self
                .vertical
                .airborne
                .as_ref()
                .map(|_| AirborneController::default());
            self.clear_poses();
        }
        self.sample.taps = TapBuffer::default();
        self.vertical.jump = None;
        self.vertical.crouch = None;
        self.turn.facing = None;
        self.turn.mouse_turn = 0.0;
        self.turn.turn_held = None;
        self.turn.released_turn = 0.0;
        self.turn.mouse_heading = None;
        self.sample.moving = false;
        // The session schedules its paced stop when the permission changes.
        // Resume with a fresh local sample window.
        self.sample.last_accepted = self.now();
    }

    /// Takes a seat the player asked for. Sitting zeroes the program's
    /// forward speed (0x483720..0x48379c): autorun ends and the old ground
    /// and playback tail retire, with held keys and gravity kept. Travel
    /// the last sample reported still owes the session its stop
    /// (`seat_turns`), so that is kept through the pause.
    pub fn take_seat(&mut self) {
        let travelling = self.sample.moving;
        self.choices.end_autorun();
        self.pause_prediction();
        self.sample.moving = travelling;
    }

    /// Stops prediction without revoking the session's calibration. A pending
    /// proposal still owns the movement slot until its result or its admission ends.
    pub fn pause_prediction(&mut self) {
        self.turn.restore_key_facing |= self.turn.key_facing.take().is_some();
        self.restore_surface_trial();
        self.water.surface.pause();
        self.stop_leading();
        self.display.restore_preview |= self.display.preview.take().is_some();
        self.water.shoreline.reset();
        self.sample.moving = false;
        self.display.visual = None;
        self.clear_poses();
        self.sample.taps = TapBuffer::default();
        self.vertical.jump = None;
        self.turn.mouse_turn = 0.0;
        self.turn.turn_held = None;
        self.turn.released_turn = 0.0;
        if self.vertical.crouch == Some(Crouch::Over) {
            self.vertical.crouch = None;
        }
        self.sample.last_accepted = self.now();
    }

    /// A full queue sent nothing and can be retried with a fresh bounded sample.
    /// Other refusals invalidate the admission/capability as before.
    pub fn send_failed(&mut self, reason: eq_client_core::outbox::Refusal) {
        self.restore_surface_trial();
        if reason == eq_client_core::outbox::Refusal::Busy {
            self.pause_prediction();
        } else {
            self.reset(None);
        }
    }

    fn restore_surface_trial(&mut self) {
        if let Some(before) = self.water.surface_rollback.take() {
            self.water.wet = before.wet;
            self.vertical.airborne = before.airborne;
            self.water.surface_hop = before.hop;
            self.water.surface_hop_applied = before.hop_applied;
            self.water.water_jump = before.water_jump;
        }
    }
    /// Continuous motion covers the time since the previous sample went
    /// out, its round trip included, up to the longest sample the session
    /// admits; a fresh start covers at most 0.1 s so an idle gap never
    /// becomes a jump.
    fn span(&self, elapsed: Duration) -> f32 {
        #[cfg(any(test, feature = "testing"))]
        if let Some(span) = self.test.sampling.span {
            return span;
        }
        elapsed.as_secs_f32().min(self.span_limit().as_secs_f32())
    }

    fn span_limit(&self) -> Duration {
        if self.sample.moving && !self.ground.cold_handback {
            MAX_CYCLE_DURATION
        } else {
            START_CYCLE_DURATION
        }
    }
    /// Takes the session's word on how the player may move. A new speed
    /// for a player already granted, at a speed or rooted at none, only
    /// replaces the speeds, as the program reads its speed modifier live
    /// (read R7, 0x4a1d74): held keys, taps, a queued or crouched jump,
    /// autorun and a jump or fall under way all go on, the sideways carry in
    /// the air limited to the lower run speed. The sample under way when
    /// it arrives takes the lower of each earlier and new speed, and the
    /// new ones apply from the next (`settle`). A root keeps the autorun latch
    /// where the generation's program does (`root`). Anything else starts
    /// motion afresh.
    pub fn grant(
        &mut self,
        grant: eq_client_core::world::MotionGrant,
        root: eq_client_core::RootRules,
    ) {
        // Rooted is granted too, at no speed: the program zeroes the speed
        // once and blocks nothing else, so input goes on and the player
        // turns (reads R18, R22).
        let granted =
            |speed: Option<f32>| speed.is_some_and(|value| value.is_finite() && value >= 0.0);
        let rooted = |speed: Option<f32>| speed == Some(0.0);
        if granted(self.granted.speed) && granted(grant.units_per_second) {
            let latest = self
                .granted
                .straddle
                .map_or_else(|| self.speeds(), |(_, latest)| latest);
            // Titanium keeps the autorun latch through a root, so the player
            // runs again by themselves once it ends (read R22 b); the
            // Mac-era program is unread and drops it, as before.
            if rooted(grant.units_per_second)
                && !rooted(latest.units_per_second)
                && !root.keeps_autorun
            {
                self.choices.end_autorun();
            }
            // The session bounds the sample under way span by span: the
            // earlier speeds up to the change, these after. The client
            // builds a sample over its whole span at once, so that sample
            // takes the lower of each speed, and this grant applies whole
            // from the first span that starts after it arrived (`settle`).
            // It arrives after the session's stamp, so this is never faster.
            let lower = lower_speeds(self.speeds(), grant);
            self.set_speeds(lower);
            let run = self.granted.speed.map(|_| self.run_speed());
            if let Some(stride) = self.stride.as_mut() {
                stride.slow(&self.granted, run);
            }
            // On the controller's clock, which a span's start is measured
            // on (`settle`).
            self.granted.straddle = Some((self.now(), grant));
            if let (Some(airborne), Some(speed)) =
                (self.vertical.airborne.as_mut(), lower.units_per_second)
            {
                airborne.limit_drift(speed);
            }
            if !grant.falls {
                self.vertical.airborne = None;
            } else if self.vertical.airborne.is_none() {
                self.vertical.airborne = Some(AirborneController::default());
            }
            return;
        }
        // A withdrawal or a first grant clears intent, including death and
        // zoning.
        let moves =
            |speed: Option<f32>| speed.is_some_and(|value| value.is_finite() && value > 0.0);
        let latched = if moves(self.granted.speed) && moves(grant.units_per_second) {
            self.choices.latched()
        } else {
            ActSet::NONE
        };
        let in_flight = self
            .vertical
            .airborne
            .take()
            .filter(|airborne| airborne.peak().is_some());
        let unreported = self.vertical.unreported;
        let pad = self.pad.take();
        let pad_landing = self.pad_landing;
        // Following outlasts a change of speed, and a withdrawal while the
        // session places the player; a root ends it in `input`.
        let reset = self.water.swim_owner.untouched_reset(self.water.wet);
        let floor_reset = self.water.floor_swim.untouched_reset(self.water.wet);
        self.reset(grant.units_per_second);
        self.water.swim_owner = reset;
        self.water.floor_swim = floor_reset;
        self.pad = pad;
        self.pad_landing = pad_landing;
        self.choices.latch(latched);
        self.set_speeds(grant);
        if grant.falls {
            // A speed recalibration may withdraw input anywhere in the jump
            // or fall. Keep the vertical history and any unsent cost, and
            // release lateral drift. Placement and lifecycle events reset it.
            let mut airborne = in_flight.unwrap_or_default();
            airborne.limit_drift(0.0);
            self.vertical.airborne = Some(airborne);
            self.vertical.unreported = unreported;
        }
    }

    /// The run in units a second, as granted and by the run speed option.
    pub(crate) fn run_speed(&self) -> f32 {
        self.granted.speed.unwrap_or(0.0)
            * self.choices.movement_options.run_speed_multiplier.factor()
    }

    /// The speeds in force, as a grant.
    pub fn speeds(&self) -> eq_client_core::world::MotionGrant {
        eq_client_core::world::MotionGrant {
            units_per_second: self.granted.speed,
            backward_units_per_second: self.granted.backward_speed,
            walk_units_per_second: self.granted.walk_speed,
            strafe_units_per_second: self.granted.strafe_speed,
            strafe_walk_units_per_second: self.granted.strafe_walk_speed,
            swim_backward_units_per_second: self.granted.swim_backward_speed,
            swim: self.granted.swim,
            diagonal: self.granted.diagonal_rates,
            falls: self.vertical.airborne.is_some(),
            jump_factor: self.granted.jump_factor,
        }
    }

    /// The elapsed time available to the next sample, ending `now`.
    fn next_elapsed(&self, now: Instant) -> Duration {
        let elapsed = now.saturating_duration_since(self.sample.last_accepted);
        self.sample.last_sent.map_or(elapsed, |sent| {
            now.saturating_duration_since(sent).max(elapsed)
        })
    }

    /// The time the next sample covers, ending `now`.
    pub fn next_span(&self, now: Instant) -> f32 {
        self.span(self.next_elapsed(now))
    }

    /// How far forward the next sample goes at most, were it sent `now`.
    pub fn next_stride(&self, now: Instant) -> f32 {
        self.pace() * self.next_span(now)
    }

    /// How fast the player goes forward, in units a second.
    fn pace(&self) -> f32 {
        if self.choices.walking {
            // The option for a faster run leaves a walk as it is.
            return self.granted.walk_speed.unwrap_or(0.0);
        }
        self.run_speed()
    }

    /// How far a running jump carries the player over a gap, at their own
    /// speed and with this body, if it is known; None for one it carries
    /// nowhere.
    pub fn leap(
        &self,
        client: InstalledClient,
        world: &ClientWorld,
        body: &PlayerBody,
        sphere: Option<eq_client_core::movement::BodySphere>,
    ) -> Option<eq_client_core::movement::Leap> {
        drops::flight(world, client, body, self.pace(), self.granted.jump_factor)
            .map(|leap| leap.with_body(sphere))
    }

    /// Whether a jump pressed for `now` at `from`, the way the player faces,
    /// ends on the floor about `to`, unhurt or with leave to take `harm`: told
    /// by their own body's flight at the speed they go. The step looks once
    /// more, at the very sample that takes the jump ([`RouteStride::over`]).
    pub fn leaps_to(
        &self,
        client: InstalledClient,
        world: &ClientWorld,
        body: PlayerBody,
        collision: &CollisionWorld,
        (from, to, harm): (Vec3, Vec3, bool),
        now: Instant,
    ) -> bool {
        // Pressed before the session takes one, it would wait for a later one.
        let due = self.next_elapsed(now) >= JUMP_CYCLE_DURATION;
        if !due || self.sample.pending.is_some() {
            return false;
        }
        let Some(heading) = self
            .guided_heading()
            .or_else(|| world.player().map(|player| player.position.heading))
        else {
            return false;
        };
        let facing = eq_client_core::render_heading(heading);
        let along = Vec3::new(facing.sin(), 0.0, facing.cos());
        // Straight at it, so that the way the far floor was looked at holds.
        let turned = (to - from).with_y(0.0).normalize_or_zero().dot(along);
        let run = (
            along * self.next_stride(now),
            self.next_span(now),
            self.granted.jump_factor,
        );
        turned > 0.99 && drops::leap(collision, world, client, body, (from, to), run, harm)
    }

    /// The heading a script's guidance has turned the player to so far, which
    /// is the way the next sample goes.
    pub fn guided_heading(&self) -> Option<f32> {
        let facing = self.turn.key_facing.as_ref()?;
        matches!(facing.source, Some(key_turn::Source::Script(_))).then_some(facing.heading)
    }

    /// Keeps the part of a key turn that ended before the next sample.
    pub fn observe_turn(&mut self, turning: f32, now: Instant, cap: f32, owned: bool) {
        if !owned {
            self.turn.turn_held = None;
            self.turn.released_turn = 0.0;
            return;
        }
        if let Some((left, since)) = self.turn.turn_held {
            if turning != 0.0 && left == (turning > 0.0) {
                return;
            }
            let held =
                now.saturating_duration_since(since).as_secs_f32() + 1.0 / TURN_STEPS_PER_SECOND;
            let sign = if left { 1.0 } else { -1.0 };
            // The last answer can predate an in-flight request. Count only
            // time after that request, never the turn it already consumed.
            let span = self.sample.last_sent.map_or_else(
                || self.next_span(now),
                |sent| self.span(now.saturating_duration_since(sent)),
            );
            self.turn.released_turn += sign * ramped_turn(held - span, held, cap);
        }
        self.turn.turn_held = (turning != 0.0).then_some((turning > 0.0, now));
    }

    /// Applies a grant made in place whole once the next sample's span
    /// starts at or after its arrival, so no part of that sample ran under
    /// the earlier speeds. The span's start only moves later as time goes
    /// on, so settling on a frame that sends nothing is never early.
    pub fn settle(&mut self, now: Instant) {
        let Some((arrived, grant)) = self.granted.straddle else {
            return;
        };
        // Keep the boundary in clock units: a float round trip can move it
        // before an equal grant/send stamp, or after a grant inside the span.
        let span = self.next_elapsed(now).min(self.span_limit());
        // A stride's steps go into one word, which names one speed for all.
        let start = match self.stride.as_ref() {
            Some(stride) => stride.all_told(),
            // The next sample starts from the one that waits, however long.
            None if self.sample.pending.is_some() => self.sample.last_sent,
            None => now.checked_sub(span),
        };
        if start.is_some_and(|start| start >= arrived) {
            self.set_speeds(grant);
            self.granted.straddle = None;
        }
    }

    /// Whether the player moved in the latest pass: the emotes' stand-in
    /// for the program's own spawn speed (+0x48, recording checklist 6.488).
    pub const fn moving(&self) -> bool {
        self.sample.moving
    }

    /// Whether a seated, still player's sample is a turn that names no
    /// point. One who sat while travelling (a follower, whom the seat
    /// holds) still owes the session the stop that ends that travel: the
    /// first still sample after a moving one is an ordinary sample at the
    /// point they have, and the turns come after it. The one rule for both
    /// the ordinary sample and the ground frame.
    pub(crate) const fn seat_turns(&self) -> bool {
        !self.sample.moving
    }

    /// How fast the player's water step moves it across, in units a
    /// second, where the water step runs (a grant with swim inputs); none
    /// otherwise.
    pub fn wet_speed(&self) -> Option<f32> {
        self.granted.swim.map(|_| {
            let ([x, z], _) = self.water.wet.units_per_second();
            x.hypot(z)
        })
    }

    /// The speeds of a grant, and nothing else.
    pub fn set_speeds(&mut self, grant: eq_client_core::world::MotionGrant) {
        if self.granted.swim != grant.swim {
            // A queued endpoint still belongs to its ordinary result slot,
            // but old calibration cannot commit a continuation snapshot.
            self.water.surface = surface::Control::default();
        }
        self.granted.set(grant);
    }

    /// A server's move: prediction starts afresh where it put the player,
    /// and the speeds in force stay, as the session grants them again at
    /// once (the speeds do not depend on where the player stands). The
    /// program's handler of a server update to the player's own spawn, and
    /// its same-zone warp, touch no input: autorun, the held keys, the jump
    /// request and the crouch go on driving from the new place on the next
    /// frame (read R18, 0x451aba, 0x48aaa6). Only the heading and vertical
    /// momentum are the server's.
    pub fn rebase(&mut self) {
        let latched = self.choices.latched();
        let jump = self.vertical.jump;
        let crouch = self.vertical.crouch.take();
        let taps = std::mem::take(&mut self.sample.taps);
        let turn_held = self.turn.turn_held;
        let released_turn = self.turn.released_turn;
        let speeds = self.speeds();
        let straddle = self.granted.straddle;
        // A same-admission placement resets prediction, not the provenance
        // of an observed automatic Duck. Its destination still decides return.
        let headroom = std::mem::take(&mut self.vertical.headroom);
        self.reset(None);
        self.vertical.headroom = headroom;
        self.set_speeds(speeds);
        self.granted.straddle = straddle;
        self.choices.latch(latched);
        (
            self.vertical.jump,
            self.vertical.crouch,
            self.sample.taps,
            self.turn.turn_held,
        ) = (jump, crouch, taps, turn_held);
        self.turn.released_turn = released_turn;
        // Falls go on from the new place, with no momentum carried.
        if speeds.falls {
            self.vertical.airborne = Some(AirborneController::default());
        }
    }

    /// Ends the wait for the pending sample: it was answered now.
    pub fn finish(&mut self) {
        let now = self.now();
        self.sample.pending = None;
        self.sample.last_accepted = now;
        self.sample.last_answer = Some(now);
    }

    /// Takes an accepted result for the pending move. False when it is not
    /// that move's.
    pub fn moved(&mut self, session_id: Option<u64>, created: Instant) -> bool {
        if self.is_pending_move(session_id, created) {
            self.ground.cold_handback = false;
            self.finish();
            return true;
        }
        false
    }

    /// Tells both swim ledgers of a placement or admission at `position`.
    pub fn swim_reset_observed(&mut self, session: u64, position: eq_client_core::WorldPosition) {
        self.water.swim_owner.reset_observed(session, position);
        self.water.floor_swim.reset(session, position);
    }

    /// Hands the worker's swim receipt to both swim ledgers.
    pub fn swim_receipt(
        &mut self,
        session: u64,
        position: eq_client_core::WorldPosition,
        created: Option<Instant>,
        basis: Option<eq_client_core::movement::SwimBasis>,
    ) {
        self.water
            .floor_swim
            .receipt(session, position, created, basis, self.water.wet);
        self.water
            .swim_owner
            .receipt(session, position, created, basis, &mut self.water.wet);
    }

    /// Takes a result for the floor swim's pending request. False when it is
    /// not that request's.
    pub fn floor_swim_result(
        &mut self,
        session: Option<u64>,
        created: Instant,
        position: eq_client_core::WorldPosition,
        refused: Option<&str>,
    ) -> bool {
        let Some(wet) =
            self.water
                .floor_swim
                .resolved(session, created, position, refused.is_some())
        else {
            return false;
        };
        self.water.wet = wet;
        let (horizontal, _) = wet.units_per_second();
        self.sample.moving = horizontal[0].hypot(horizontal[1]) > 0.001;
        if refused.is_some() {
            self.display.sample_pose = None;
        } else {
            self.sample.last_accepted = self.now();
        }
        self.sample.last_answer = Some(self.now());
        self.sample.refused = refused.map(str::to_owned);
        true
    }

    /// Hands a local result to the ordinary swim's ledger.
    pub fn resolve_swim(&mut self, session: Option<u64>, created: Instant, refused: bool) {
        self.water
            .swim_owner
            .resolved(session, created, refused, &mut self.water.wet);
    }

    /// Native current-state receipts retire observation identities and retain
    /// their confirmed creation time for ordinary sampling. Their already
    /// drawn distance never becomes a playback segment.
    pub fn ground_result(
        &mut self,
        session: Option<u64>,
        created: Instant,
        position: eq_client_core::WorldPosition,
        refused: Option<&str>,
    ) -> bool {
        let received = self.now();
        if !self
            .ground
            .reconcile(session, created, position, refused.is_some(), received)
        {
            return false;
        }
        if refused.is_none() && self.ground.admitted() == Some(created) {
            // Ordinary sampling may take over after any control seam. This
            // interval already belongs to the confirmed ground prefix, not
            // to a fresh ordinary step or the receipt's arrival time.
            self.sample.last_accepted = self.sample.last_accepted.max(created);
        }
        self.sample.last_answer = Some(self.now());
        self.sample.refused = refused.map(str::to_owned);
        if refused.is_some() {
            self.refuse_key_facing();
        }
        if refused.is_none()
            && self
                .turn
                .mouse_heading
                .is_some_and(|heading| arc(heading, position.heading) == 0.)
        {
            self.turn.mouse_heading = None;
        }
        if let Some(restore) = self.ground.restore.take() {
            self.stride = None;
            self.stand_at(restore);
        }
        true
    }

    /// Draws the player at `position`, where the session has them, and
    /// drops the motion that was shown ahead of it.
    pub(crate) fn stand_at(&mut self, position: eq_client_core::WorldPosition) {
        self.display.restored_translation =
            Some(Vec3::from_array(eq_client_core::render_position(position)));
        self.display.visual = Some(VisualMotion::at(position));
        self.display.preview = None;
        self.clear_poses();
        self.sample.moving = false;
        self.sample.pace = Vec3::ZERO;
    }

    /// Takes the worker's local result for the player's move: whichever of
    /// the ground frames, the floor swim or the pending sample it answers
    /// settles with it, and an accepted position is shown on the carrier
    /// the model is drawn on. `drawn` is where the model is drawn now, when
    /// there is one.
    pub fn answered(
        &mut self,
        admission_id: Option<u64>,
        moved: &eq_client_core::world::Moved,
        drawn: Option<Drawn>,
        carriers: &eq_client_core::movement::Carriers,
    ) {
        if self.ground_result(
            admission_id,
            moved.created,
            moved.position,
            moved.refused.as_deref(),
        ) {
            return;
        }
        if self.floor_swim_result(
            admission_id,
            moved.created,
            moved.position,
            moved.refused.as_deref(),
        ) {
            if moved.refused.is_none()
                && let Some(drawn) = drawn
            {
                self.display_carrier_sample(drawn, moved.position, carriers);
            }
            return;
        }
        let mut previewed = self.reconcile_preview(
            admission_id,
            moved.created,
            moved.position,
            moved.refused.is_some(),
        );
        if self.moved(admission_id, moved.created) {
            self.resolve_swim(admission_id, moved.created, moved.refused.is_some());
            self.resolve_surface(
                admission_id,
                moved.created,
                moved.position,
                moved.refused.is_some(),
            );
            self.resolve_carrier(moved.created, moved.refused.is_some());
            self.resolve_water_entry(moved.refused.is_some());
            self.sample.refused.clone_from(&moved.refused);
            previewed |= self.stride_answered(moved.position, moved.refused.is_some());
        }
        if !previewed && let Some(drawn) = drawn {
            self.display_carrier_sample(drawn, moved.position, carriers);
        }
    }

    /// Takes a refusal of the move made at `created`: as a ground frame's when
    /// it is one, as the pending move's otherwise.
    pub fn refuse_move(&mut self, world: &ClientWorld, created: Instant, reason: &str) {
        let native = world.player().is_some_and(|player| {
            self.ground_result(world.session_id(), created, player.position, Some(reason))
        });
        if !native {
            self.move_refused(world.session_id(), created, reason);
        }
    }

    /// Settles only the matching proposed carrier link. A rejection retains
    /// the previously accepted frame, which the carrier may still carry.
    ///
    /// # Panics
    ///
    /// Not in practice: the link is taken only after it was matched.
    pub fn resolve_carrier(&mut self, created: Instant, refused: bool) {
        if self
            .carrier
            .boat_pending
            .is_some_and(|(at, _)| at == created)
        {
            let (_, proposed) = self
                .carrier
                .boat_pending
                .take()
                .expect("matching carrier proposal");
            if !refused {
                self.carrier.boat = proposed;
            }
        }
    }

    /// The boat the drawn player stands on and the pose it was last drawn
    /// at, which the player's drawn root moved with.
    pub fn drawn_carrier(
        &self,
    ) -> Option<(
        eq_client_core::movement::CarrierSample,
        eq_client_core::WorldPosition,
    )> {
        self.carrier
            .visual_boat
            .map(|frame| (frame.sample, frame.pose))
    }

    /// The lift the latest movement sample stood on. Its vertical travel
    /// does not make the drawn player walk across its deck.
    pub fn drawn_lift(&self) -> Option<u8> {
        self.carrier.riding.map(|(door, _, _)| door)
    }

    /// The surface motion's state as JSON, for the script report.
    pub fn surface_report(&self) -> serde_json::Value {
        serde_json::json!({"active":self.water.surface.active(),"tracked":self.water.surface.prior().is_some(),
            "pending_local_result":self.water.surface.pending(),"last_decline":self.water.surface.last_decline.map(|r|format!("{r:?}")),
            "physical_pieces":self.water.surface.pieces,"numeric_tails":self.water.surface.tails,"owner_checks":self.water.surface.checks,
            "frame":self.water.surface.prior().and_then(|c|c.velocity().frame_phase()).map(|p|serde_json::json!({"remaining_seconds":p.remaining_seconds,"at_boundary":p.at_boundary}))})
    }

    /// Whether a jump in water strokes up this frame, given whether the jump
    /// key is `held` now. The program strokes up for 500 ms from a jump
    /// request in water (0x4ac9f3-0x4acbac, read R39 B); a key still held
    /// when that runs out starts another. The rate is this client's: the
    /// program adds 0.5 to vz each frame under the water's damping, here the
    /// stroke takes a unit up within the swim budget (both inferred,
    /// recording checklist 6.480).
    pub fn water_jump(&mut self, held: bool, now: Instant) -> bool {
        if self
            .water
            .water_jump
            .is_some_and(|since| now.saturating_duration_since(since) < WATER_JUMP)
        {
            return true;
        }
        self.water.water_jump = held.then_some(now);
        held
    }

    /// Keeps the existing carrier display queue in its received world frame.
    pub fn carry_display(
        &mut self,
        carriers: &eq_client_core::movement::Carriers,
        advanced_in_boat: bool,
        transform: &mut Drawn,
    ) {
        if let Some(frame) = self.carrier.visual_boat {
            if let Some(report) = carriers
                .latest(frame.sample.spawn_id)
                .filter(|report| report.sample().incarnation == frame.sample.incarnation)
            {
                let pose = report.pose(self.now());
                // advance() above writes local coordinates. With no remaining
                // segment, recover the shown local point from its last frame.
                if !advanced_in_boat {
                    *transform = boats::to_local(frame.pose, *transform);
                }
                *transform = boats::to_world(pose, *transform);
                self.carrier.visual_boat = Some(boats::DisplayFrame {
                    sample: report.sample(),
                    pose,
                });
            } else {
                if let Some(visual) = self.display.visual.as_mut() {
                    visual.map(|transform| boats::to_world(frame.pose, transform));
                }
                if advanced_in_boat {
                    *transform = boats::to_world(frame.pose, *transform);
                }
                self.carrier.visual_boat = None;
            }
        }
    }

    /// Accepted local carrier basis, for explicit script diagnostics.
    pub fn carrier_support(
        &self,
    ) -> Option<(
        eq_client_core::movement::CarrierSample,
        eq_client_core::WorldPosition,
        eq_client_core::WorldPosition,
    )> {
        self.ground
            .carrier()
            .or(self.carrier.boat)
            .map(|riding| (riding.sample, riding.pose, riding.position))
    }

    /// The last floor sweep's own feet, result and time, for diagnostics.
    pub fn carrier_floor(&self) -> Option<&CarrierFloor> {
        self.carrier.carrier_floor.as_ref()
    }

    /// Sweeps for a carrier under the feet and keeps what was asked and found.
    pub fn probe_carrier_floor(
        &mut self,
        collision: &CollisionWorld,
        world: &ClientWorld,
        feet: Vec3,
        current: Option<u16>,
        now: Instant,
    ) -> Option<(
        eq_client_core::movement::CarrierSample,
        eq_client_core::WorldPosition,
    )> {
        let support = boats::under(collision, world.carriers(), feet, current, now);
        self.carrier.carrier_floor = world.session_id().map(|admission| CarrierFloor {
            admission,
            queried: now,
            feet,
            current,
            support,
        });
        support
    }

    /// Ends the wait for a pending zone line crossing.
    pub fn crossing_resolved(&mut self) {
        if self
            .sample
            .pending
            .is_some_and(|pending| pending.kind == PendingKind::Crossing)
        {
            self.finish();
        }
    }

    /// Resume ordinary movement after the worker refuses an underworld check.
    pub fn underworld_refused(&mut self) {
        if self
            .sample
            .pending
            .is_some_and(|pending| pending.kind == PendingKind::Underworld)
        {
            let now = self.now();
            if let Some(check) = self.vertical.underworld_check.as_mut() {
                check.refused = Some(now);
            }
            self.finish();
        }
    }

    /// Takes a refusal of the pending move: every prediction made with it is
    /// put back.
    pub fn move_refused(&mut self, session_id: Option<u64>, created: Instant, reason: &str) {
        if self.is_pending_move(session_id, created) {
            self.resolve_swim(session_id, created, true);
            self.refuse_key_facing();
            self.water.surface.refuse(session_id, created);
            if self.stride.is_some() {
                self.stop_leading();
                self.sample.moving = false;
            }
            self.display.restore_preview |= self.display.preview.take().is_some();
            self.resolve_carrier(created, true);
            self.finish();
            self.resolve_water_entry(true);
            self.sample.refused = Some(reason.to_owned());
        }
    }

    fn is_pending_move(&self, session_id: Option<u64>, created: Instant) -> bool {
        self.sample.pending.is_some_and(|pending| {
            pending.kind == PendingKind::Move
                && Some(pending.session_id) == session_id
                && pending.created == created
        })
    }

    /// A local result keeps the conversion or restores both preceding owners.
    pub fn resolve_water_entry(&mut self, refused: bool) {
        self.water.shoreline.resolved(refused);
        if let Some(previous) = self.water.water_entry_rollback.take()
            && refused
        {
            self.vertical.airborne = previous.airborne;
            self.water.wet = previous.wet;
        }
    }

    /// Takes the result of a surface proposal and hands its velocity to the
    /// wet body and the airborne state.
    pub fn resolve_surface(
        &mut self,
        session: Option<u64>,
        created: Instant,
        position: eq_client_core::WorldPosition,
        refused: bool,
    ) {
        if let Some(transfer) = self
            .water
            .surface
            .resolved(session, created, position, refused)
        {
            self.water.wet = transfer.velocity;
            if let Some(air) = self.vertical.airborne.as_mut() {
                if transfer.medium == eq_client_core::movement::SurfaceRegion::Air {
                    let ([x, z], y) = transfer.velocity.units_per_second();
                    if let Some(peak) = transfer.dry_peak {
                        air.carry_surface_exit(y, Vec3::new(x, 0., z), transfer.feet.y, peak);
                    }
                } else {
                    air.reset();
                }
            }
        }
    }

    /// Starts the wait for a sample made at `created`.
    pub fn wait_for(&mut self, session_id: Option<u64>, created: Instant, kind: PendingKind) {
        if matches!(kind, PendingKind::Move) {
            self.water.swim_owner.invalidate_reset("submitted_motion");
            self.water.floor_swim.invalidate_reset();
            self.sample.told = Some(created);
            self.sample.pace = Vec3::ZERO;
        }
        self.sample.pending = session_id.map(|session_id| Pending {
            session_id,
            created,
            kind,
        });
    }

    /// Whether a movement or crossing request still owns the slot.
    pub fn waiting(&self) -> bool {
        self.sample.pending.is_some()
            || self.water.floor_swim.pending()
            || self.ground.active() && !self.ground.settled()
            || self.stride.is_some()
    }

    /// What the local liquid checks have to go on for this session.
    pub fn liquid_basis(&self, session_id: Option<u64>, now: Instant) -> LiquidBasis {
        if let Some(basis) = self.ground.basis(session_id, now) {
            return basis;
        }
        match self
            .sample
            .pending
            .filter(|pending| Some(pending.session_id) == session_id)
        {
            None => LiquidBasis::Observed,
            Some(pending) if now.saturating_duration_since(pending.created) >= MOVE_RESULT_WAIT => {
                LiquidBasis::Unconfirmed
            }
            Some(_) => LiquidBasis::Pending,
        }
    }

    /// Velocity at the point currently drawn, never the newest simulated
    /// endpoint. A carrier or lift retains its own presentation precedence.
    pub fn drawn_pose(&self) -> Option<pose::Snapshot> {
        (!self.choices.movement_options.fly
            && self.carrier.boat.is_none()
            && self.carrier.visual_boat.is_none()
            && self.carrier.riding.is_none())
        .then_some(self.display.drawn_pose)
        .flatten()
    }

    /// The player's own motion at the point currently drawn, over whatever
    /// carries them: what their walk, run and backpedal are drawn by.
    pub fn drawn_stride(&self) -> Option<pose::Snapshot> {
        self.display.drawn_pose
    }

    /// Drops the poses waiting and drawn.
    pub fn clear_poses(&mut self) {
        self.display.sample_pose = None;
        self.display.drawn_pose = None;
        if let Some(visual) = self.display.visual.as_mut() {
            visual.pose = None;
            // A step's height is drawn against its path's positions, so
            // it goes with them.
            visual.settling.clear();
            for segment in &mut visual.queue {
                segment.pose = None;
            }
        }
    }

    /// Sets the drawn pose. For tests.
    #[cfg(any(test, feature = "testing"))]
    pub fn set_test_pose(&mut self, pose: Option<pose::Snapshot>) {
        self.display.drawn_pose = pose;
    }
}

/// What a test gives the sampler and reads back from it.
#[cfg(any(test, feature = "testing"))]
#[derive(Default)]
pub struct TestSampling {
    /// The span every sample takes, in place of the clock's.
    pub span: Option<f32>,
    /// The path length of the last proposal.
    pub proposal_path: Option<f64>,
    /// The last wet sample's intent: mode, direction, speed, turn and whether
    /// the facing is kept.
    pub motion_intent: Option<(MovementMode, Vec3, f32, f32, bool)>,
}

/// Counts a test reads of the melee assist.
#[cfg(any(test, feature = "testing"))]
#[derive(Default)]
pub struct MeleeObservations {
    /// How many times the assist decided a step.
    pub decisions: u64,
    /// How many moves were proposed while it drove.
    pub proposals: u64,
}

/// Longest span one proposal may cover: the most the session admits.
pub const MAX_CYCLE_DURATION: Duration = eq_client_core::movement::MAX_SAMPLE_INTERVAL;
/// [`MAX_CYCLE_DURATION`] in seconds.
pub const MAX_CYCLE: f32 = MAX_CYCLE_DURATION.as_secs_f32();
/// The shortest time between an accepted sample and the next one sent.
pub const START_CYCLE_DURATION: Duration = Duration::from_millis(100);
/// The shortest time between an accepted sample and one that launches a
/// jump: the session's least sample interval, one program step.
pub const JUMP_CYCLE_DURATION: Duration = eq_client_core::movement::MIN_SAMPLE_INTERVAL;

/// The lower of each speed of two grants, as the sample that straddles a
/// change made in place may ask (`Controls::grant`). A mode either grant
/// lacks is not available; a speed a grant leaves to another (strafing
/// walked, backing up in water) is compared as that one.
pub fn lower_speeds(
    earlier: eq_client_core::world::MotionGrant,
    grant: eq_client_core::world::MotionGrant,
) -> eq_client_core::world::MotionGrant {
    let lower = |a: Option<f32>, b: Option<f32>| a.zip(b).map(|(a, b)| a.min(b));
    eq_client_core::world::MotionGrant {
        units_per_second: lower(earlier.units_per_second, grant.units_per_second),
        backward_units_per_second: lower(
            earlier.backward_units_per_second,
            grant.backward_units_per_second,
        ),
        walk_units_per_second: lower(earlier.walk_units_per_second, grant.walk_units_per_second),
        strafe_units_per_second: lower(
            earlier.strafe_units_per_second,
            grant.strafe_units_per_second,
        ),
        strafe_walk_units_per_second: lower(
            earlier
                .strafe_walk_units_per_second
                .or(earlier.strafe_units_per_second),
            grant
                .strafe_walk_units_per_second
                .or(grant.strafe_units_per_second),
        ),
        swim_backward_units_per_second: lower(
            earlier
                .swim_backward_units_per_second
                .or(earlier.units_per_second),
            grant
                .swim_backward_units_per_second
                .or(grant.units_per_second),
        ),
        // The lower inputs, in the later grant's water: a zone's set
        // changes only with the zone, which starts afresh.
        swim: earlier.swim.zip(grant.swim).map(|(a, b)| {
            eq_client_core::movement::SwimCalibration {
                forward: a.forward.min(b.forward),
                walk: a.walk.min(b.walk),
                strafe: a.strafe.min(b.strafe),
                backward: a.backward.min(b.backward),
                set: b.set,
                slower: b.slower,
            }
        }),
        diagonal: DiagonalRates {
            run: lower(earlier.diagonal.run, grant.diagonal.run),
            walk: lower(earlier.diagonal.walk, grant.diagonal.walk),
        },
        falls: grant.falls,
        jump_factor: earlier.jump_factor.min(grant.jump_factor),
    }
}

/// How fast the heading sent follows the way the player faces, in heading
/// units a second: the turn keys' fastest rate.
pub const TURN_RATE: f32 = 240.0;

/// What one step of the turn ramp adds to the turn keys' rate, in heading
/// units a second (0x4a1d74).
const TURN_STEP: f32 = 20.0;

/// How often the turn ramp steps. The program steps it once a frame with no
/// time scale (R49-24 c, R49-24b), so this is the frame rate taken for its
/// once-a-frame steps, 60 a second (inferred, recording checklist 6.416).
pub const TURN_STEPS_PER_SECOND: f32 = eq_client_assets::falls::PROGRAM_FRAME_RATE;

/// The most steps the turn ramp takes for the controlled spawn's `race`
/// (0x4a1d74, read R49-24b): 8 for races 216 and 472 (0x47bfd0), 3 for race
/// 141, else 12 (240 units a second). Walking or running doesn't change it.
pub fn turn_cap(race: u32) -> f32 {
    match race {
        216 | 472 => 8.0,
        141 => 3.0,
        _ => 12.0,
    }
}

/// How far the turn keys turn between `from` and `to` seconds after one was
/// first held, in heading units: the ramp's first step turns at 20 units a
/// second, each later step 20 more, up to the cap. It applies standing and
/// going forward or back, which keep the facing; camera-relative movement
/// faces its own direction and takes no ramp.
pub fn ramped_turn(from: f32, to: f32, cap: f32) -> f32 {
    let turned = |seconds: f32| {
        let seconds = seconds.max(0.0);
        let full = (cap - 1.0) / TURN_STEPS_PER_SECOND;
        let rising = seconds.min(full);
        let steps = (rising * TURN_STEPS_PER_SECOND).floor();
        let ramp = TURN_STEP * steps * (steps + 1.0) / (2.0 * TURN_STEPS_PER_SECOND)
            + TURN_STEP * (steps + 1.0) * (rising - steps / TURN_STEPS_PER_SECOND);
        ramp + TURN_STEP * cap * (seconds - full).max(0.0)
    };
    (turned(to) - turned(from)).max(0.0)
}

/// A tapped key bound only to moving forward, as the tap buffer keeps it.
#[cfg(any(test, feature = "testing"))]
pub const FORWARD_KEY: ActSet = ActSet::of(&[Act::Forward]);

/// Where the wire has no heading snapshot intent, keep mouse turning inside
/// the existing rate representation.
const MOUSE_WIRE_RATE: f32 = 511.0;

/// Holds short press edges across the send throttle, never across focus loss or expiry.
/// A tapped key is kept by the commands it is bound to.
#[derive(Default)]
pub struct TapBuffer(pub Vec<(ActSet, Instant)>);

impl TapBuffer {
    /// Keeps the movement keys freshly pressed, each for a quarter second;
    /// none while the game lacks the keyboard.
    pub fn observe(&mut self, keys: &Keyboard, movement: ActSet, focused: bool, now: Instant) {
        if !focused {
            self.0.clear();
            return;
        }
        self.0
            .retain(|(_, time)| now.saturating_duration_since(*time) < Duration::from_millis(250));
        for key in keys.fresh(movement) {
            self.0.retain(|(pending, _)| *pending != key);
            self.0.push((key, now));
        }
    }

    fn sample(&self, keys: &Keyboard) -> Keyboard {
        let mut sampled = keys.clone();
        for &(key, _) in &self.0 {
            sampled.press(key);
        }
        sampled
    }

    /// The keys with the kept taps pressed. The taps are forgotten.
    pub fn take(&mut self, keys: &Keyboard) -> Keyboard {
        let sampled = self.sample(keys);
        self.0.clear();
        sampled
    }
}

/// How long a jump in water strokes up (0x4acbac, read R39 B).
const WATER_JUMP: Duration = Duration::from_millis(500);

/// How often a swimmer looking up may hop (0x48a793 re-arms actor +0x6c
/// 1500 ms on, read R33b 3).
const SURFACE_HOP_INTERVAL: Duration = Duration::from_millis(1500);

/// Seconds in one program tick: velocities a tick to units a second.
const PROGRAM_TICK_SECONDS: f32 = 0.05;

/// A swim stroke along `direction`, pitched by the character's look pitch,
/// and whether it is a forward stroke looking up (the shoreline boost's
/// cue). The program keeps the full horizontal input and adds sin(pitch) x
/// speed upward (0x4bfe0f, read R39 C); here the stroke is one unit long
/// so the session's three-axis swim budget holds it, never faster than the
/// program on any axis (inferred, recording checklist 6.390).
fn swim_stroke(
    direction: Vec3,
    mode: MovementMode,
    keys: (&Keyboard, ActSet),
    view: (Viewing, Option<&Look>),
    autorun: bool,
) -> (Vec3, bool) {
    match stroke_pitch(direction, mode, keys, view, autorun) {
        Some((pitch, forward_up)) => (
            (direction * pitch.cos() + Vec3::Y * pitch.sin()).normalize_or_zero(),
            forward_up,
        ),
        None => (direction, false),
    }
}

/// The look pitch a swim stroke along `direction` takes, signed for a
/// backing stroke, and whether it is a forward stroke looking up; None for
/// no vertical input: a strafe, no longitudinal input, or a level look.
/// The program's vertical input is the forward speed (signed, so backing
/// reverses it) times sin(pitch) (0x4bfe0f, read R39 C).
fn stroke_pitch(
    direction: Vec3,
    mode: MovementMode,
    (keys, scripted): (&Keyboard, ActSet),
    (camera, look): (Viewing, Option<&Look>),
    autorun: bool,
) -> Option<(f32, bool)> {
    let keys = keys.sampled();
    let held = keys.holding(scripted);
    let camera_forward = held.held(Act::CameraForward);
    let camera_back = held.held(Act::CameraBack);
    let longitudinal = mode == MovementMode::Backward
        || held.held(Act::Forward)
        || held.held(Act::Back)
        || autorun
        || camera_forward != camera_back
        || look.is_some_and(|look| look.held && look.left);
    // The character's look pitch, which the look keys move in every view
    // and the mouse only in first person; a chase view's mouse look and
    // camera keys move only the camera (reads R13 d, R33, R39 A).
    let pitch = camera.look_pitch();
    if pitch == 0.0
        || !longitudinal
        || matches!(mode, MovementMode::Strafe(_))
        || direction == Vec3::ZERO
    {
        return None;
    }
    let backing = mode == MovementMode::Backward || camera_back && !camera_forward;
    let pitch = if backing { -pitch } else { pitch };
    Some((pitch, !backing && pitch > 0.0))
}

/// Both owners use the ordinary calibrated wet input, including the
/// existing walking/ducking share of a strafe. Turning changes the input
/// axes, not this rate or the frame clock.
fn wet_stroke_rate(
    swim: eq_client_core::movement::SwimCalibration,
    mode: MovementMode,
    speed: f32,
    walking: bool,
    strafe_speed: Option<f32>,
) -> f32 {
    match mode {
        MovementMode::Backward => swim.backward,
        MovementMode::Strafe(_) => {
            swim.strafe * (speed / strafe_speed.unwrap_or(speed).max(f32::EPSILON))
        }
        _ if walking => swim.walk,
        _ => swim.forward,
    }
}

/// The session's side of a frame: the world as it stands, and what the
/// zone's files and the server's last placement say beside it.
#[derive(Clone, Copy)]
pub struct Online<'a> {
    /// The world as the session has it.
    pub world: &'a ClientWorld,
    /// The current zone's regions, from its assets.
    pub regions: &'a eq_client_assets::regions::ZoneRegions,
    /// The session's own switch for online play.
    pub enabled: bool,
    /// The server's last placement for this admission.
    pub server_placement: Option<ServerPlacement>,
    /// The count of placements and resets, to tell one from the next.
    pub placement_revision: u64,
}

impl<'a> Online<'a> {
    /// The world as the session has it.
    pub const fn world(&self) -> &'a ClientWorld {
        self.world
    }

    /// Titanium refuses an endpoint in no region: beyond the region tree, or
    /// inside a solid. It asks about the point the body was swept to, raised
    /// by the step's `lift`, and takes the lift off afterwards (eqgame.exe
    /// 0x48b1a5-0x48b1b7, 0x48b390-0x48b3b8), so a body on an edge can rest
    /// with its origin a little inside the solid. For a body placed outside
    /// the tree, allow movement to resume so gravity can reach the underworld.
    fn permits_region_step(&self, from: Vec3, to: Vec3, lift: f32) -> bool {
        let inside = |origin: Vec3| self.regions.inside((origin + Vec3::Y * lift).to_array());
        !crate::generations::dialect(self.world.generation()).region_tree_bounds_steps
            || inside(to)
            || (from.is_finite() && to.is_finite() && !inside(from))
    }

    /// The server's last placement for this admission, while connected.
    pub(crate) const fn server_placement(&self) -> Option<ServerPlacement> {
        self.server_placement
    }

    pub(crate) const fn placement_revision(&self) -> u64 {
        self.placement_revision
    }
}

/// What a frame sees of the mouse look: a right press over the world keeps
/// the look until release, and left presses during it belong to movement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The right button is held from a press over the world.
    pub held: bool,
    /// The left button is held from a press that belonged to this look.
    pub left: bool,
}

/// What a frame sees of the mouse's aim.
#[derive(Clone, Copy, Default)]
pub struct Pointer {
    /// Horizontal input owned by an attached online look this frame.
    pub horizontal: Option<f32>,
    /// A captured press starts this frame's look from the existing view.
    pub acquired: bool,
    /// Completed facing along the camera's horizontal sightline on
    /// acquisition or drag.
    pub heading: Option<f32>,
    /// Focus, admission or exclusive input ownership changed.
    pub interrupted: bool,
}

/// The lifts a rider can be carried by: each one's centre and how far from
/// it the program carries its riders (the renderer's `doors::LiftReach`).
type LiftReach = std::collections::BTreeMap<u8, (Vec3, f32)>;

/// What a frame sees of the keys: the movement keys through the key table,
/// whether the game has the keyboard, and what a running script holds.
#[allow(clippy::struct_excessive_bools)] // Each is its own question of the keys.
pub struct KeyFacts {
    /// The movement keys, with the held arrows and their taps merged in.
    pub board: Keyboard,
    /// The movement acts a running script holds itself.
    pub scripted: ActSet,
    /// The movement acts whose keys are down.
    pub pressed: ActSet,
    /// The movement acts whose keys were down as the chat line opened this
    /// frame. They go on by themselves ([`frame::autorun`]).
    pub taken: ActSet,
    /// Whether the game has the keyboard.
    pub focused: bool,
    /// Whether a script's routed walk may move while a text field owns the
    /// keys.
    pub script_walk: bool,
    /// Whether a running script's walk steers by a route this client chose.
    pub script_routing: bool,
    /// Whether a script run is queued, running or paused.
    pub script_active: bool,
    /// Whether a running script steers the player now: holds a movement or
    /// turn key, faces them, walks a route or holds a look.
    pub script_steers: bool,
    /// A running script's side keys resolved through its current bindings.
    pub script_orbit_keys: ActSet,
    /// The heading a running script's `face` step turns the player to.
    pub scripted_facing: Option<f32>,
    /// The heading a running script guides toward, with its run's token.
    pub scripted_guidance: Option<(f32, std::sync::Arc<()>)>,
    /// How a running script's walk along a route strides.
    pub script_stride: RouteStride,
    /// A running script's choice on damaging drops, with its run's token.
    pub script_drop_policy: Option<(std::sync::Arc<()>, bool)>,
}

/// How a script's walk along a route takes its next stride.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RouteStride {
    /// Where the stride ends at the latest, in render space
    /// ([`eq_client_core::movement::Route::stride_end`]).
    pub end: Option<Vec3>,
    /// The walk faces each new way at once ([`snaps_to_route`]).
    pub snaps: bool,
    /// Where on the far side of a gap the walk is to come down, for one that
    /// stands at its brink ([`eq_client_core::movement::Route::leaps`]): it
    /// goes on by a jump that ends there, or not at all.
    pub over: Option<Vec3>,
}

/// Whether a walk along a route faces each new way at once and takes corners
/// without stopping: [`Fix::EfficientPathing`] is on, the session allows
/// departures, and its wire takes absolute headings.
#[must_use]
pub fn snaps_to_route(qol: &Settings, world: &ClientWorld) -> bool {
    qol.on(Fix::EfficientPathing)
        && world.can(Capability::GameplayDepartures)
        && world.generation().supports_heading_snapshots()
}

impl KeyFacts {
    /// Whether the game has the keyboard.
    pub(crate) const fn focused(&self) -> bool {
        self.focused
    }

    /// A routed walk keeps its own acts while a text field owns native keys.
    pub(crate) const fn script_walk_available(&self) -> bool {
        self.script_walk
    }

    /// The movement acts a running script holds itself.
    pub(crate) const fn scripted(&self) -> ActSet {
        self.scripted
    }

    /// Whether a running script's `walk` steers by a route this client
    /// chose, whose moves keep the routes' guards.
    pub(crate) const fn script_routing(&self) -> bool {
        self.script_routing
    }

    pub(crate) fn script_drop_policy(&self) -> Option<(&std::sync::Arc<()>, bool)> {
        self.script_drop_policy
            .as_ref()
            .map(|(run, allowed)| (run, *allowed))
    }

    /// A queued or paused run keeps its input sequence ahead of automatic
    /// melee positioning, even on frames when it holds no movement key.
    pub(crate) const fn script_active(&self) -> bool {
        self.script_active
    }

    /// Whether a running script steers the player now.
    pub(crate) const fn script_steers(&self) -> bool {
        self.script_steers
    }

    pub(crate) const fn orbit_input(&self) -> ActSet {
        self.scripted.with(self.script_orbit_keys)
    }

    /// The heading a running script's `face` step turns the player to.
    pub(crate) const fn scripted_facing(&self) -> Option<f32> {
        self.scripted_facing
    }

    /// Desired guidance is distinct from a mouse/camera orientation write.
    pub(crate) fn scripted_guidance(&self) -> Option<(f32, std::sync::Arc<()>)> {
        self.scripted_guidance.clone()
    }

    /// A fresh press of the action, while the game has the keyboard.
    pub(crate) const fn pressed(&self, act: Act) -> bool {
        self.pressed.contains(act)
    }

    /// Whether a running script asks for a jump, which it holds and doesn't
    /// press: it is asked for afresh in every frame, till one goes.
    pub(crate) const fn script_jumps(&self) -> bool {
        self.script_walk && self.scripted.contains(Act::Jump)
    }
}

/// What a frame sees of the camera.
#[derive(Clone, Copy)]
pub struct Viewing {
    /// The orbit's yaw.
    pub yaw: f32,
    /// The character's look pitch in radians, upward positive.
    pub look: f32,
    /// The camera is in first person.
    pub first_person: bool,
    /// The camera flies free of the player.
    pub detached: bool,
}

impl Viewing {
    pub(crate) const fn look_pitch(&self) -> f32 {
        self.look
    }

    pub(crate) const fn is_first_person(&self) -> bool {
        self.first_person
    }
}

/// What a frame sees of auto attack.
#[derive(Clone, Copy)]
pub struct Attack {
    /// Attack was asked for in this admission.
    pub requested: bool,
    /// The count melee positioning tells one request from the next by.
    pub intent: u64,
}

/// What the input system only reads: plain values and references, read
/// from the engine once before the first phase. Its phases share one borrow
/// of it, and what a phase works out may borrow from it for the rest of
/// the frame.
#[allow(clippy::struct_excessive_bools)] // Each is its own fact of the frame.
pub struct InputReads<'a> {
    /// The keys.
    pub keys: KeyFacts,
    /// The frame's length by the engine's clock. None where no clock runs.
    pub delta: Option<Duration>,
    /// The session's side of the frame.
    pub online: Online<'a>,
    /// The zone's collision, once loaded.
    pub collision: Option<&'a CollisionWorld>,
    /// The fixes and conveniences chosen.
    pub qol: &'a Settings,
    /// Allow Auto-Duck.
    pub auto_duck: bool,
    /// Allow Auto-Stand.
    pub auto_stand: bool,
    /// The movement options the session has agreed, None while they are
    /// still being applied.
    pub movement: Option<eq_client_core::movement::MovementOptions>,
    /// The lifts a rider can be carried by.
    pub lifts: Option<&'a LiftReach>,
    /// Auto attack. None where the engine keeps no combat state.
    pub attack: Option<Attack>,
    /// A question waits for its answer, or an answer waits to be taken.
    pub question: bool,
    /// The player's body and where it is drawn. None unless exactly one
    /// player is spawned.
    pub spawned: Option<(PlayerBody, Drawn)>,
    /// The camera. None unless exactly one is spawned.
    pub viewing: Option<Viewing>,
    /// The installed client the rules are taken from.
    pub client: InstalledClient,
    /// The HUD's estimate of mana and endurance, where it has one.
    pub resources: Option<(u32, u32)>,
    /// The mouse's look.
    pub look: Option<Look>,
    /// The mouse's aim.
    pub aim: Option<Pointer>,
    /// A summon-mount buff is on the player.
    pub mounted: bool,
    /// The local Titanium actor has received flight or levitation.
    pub levitating: bool,
    /// A root holds the player. Worked out only while following, which is
    /// all that asks.
    pub rooted: bool,
}

/// What the phases of the input system that ran first found, for the ones
/// after them.
#[derive(Clone, Copy)]
struct Before<'a> {
    entered: &'a enter::Entered,
    settled: &'a ready::Ready,
    steered: &'a steer::Steered,
    placed: &'a place::Placed<'a>,
    aimed: &'a aim::Aim,
}

/// What the phases of a frame change: the movement state, the lines the
/// frame says, the sender it sends through, and the frame's own memories.
/// [`step`] makes it from its arguments.
pub(crate) struct InputWrites<'a> {
    /// A send leaves at once and answers at once.
    pub(crate) outbox: &'a dyn eq_client_core::outbox::Sender,
    /// The movement state.
    pub(crate) controls: &'a mut Controls,
    /// The lines the frame says in the chat, in the order it says them.
    pub(crate) said: Vec<Notice>,
    /// A `/follow` the chat took, until the frame answers it.
    pub(crate) follow_asked: &'a mut Option<FollowAsked>,
    /// The session last told to wait for its movement settings.
    pub(crate) told_wait: &'a mut Option<u64>,
    /// The melee assist's count of input passes.
    pub(crate) input_trace: &'a mut melee::InputTrace,
}

/// What a frame of movement keeps between frames and may change: the
/// movement state and the three memories that live outside it.
pub struct StepState<'a> {
    /// The movement state.
    pub controls: &'a mut Controls,
    /// A `/follow` the chat took, until the frame answers it.
    pub follow_asked: &'a mut Option<FollowAsked>,
    /// The session last told to wait for its movement settings.
    pub told_wait: &'a mut Option<u64>,
    /// The melee assist's count of input passes.
    pub input_trace: &'a mut melee::InputTrace,
}

/// What a frame of movement hands back beside what it changed and sent.
#[derive(Debug, Default)]
pub struct StepOutput {
    /// The lines the frame says in the chat, in the order it says them.
    pub said: Vec<Notice>,
}

/// One frame of the player's own movement. It reads `inputs`, changes
/// `state`, sends at most one movement proposal and what goes with it
/// through `sender`, and hands back the lines to say. It touches nothing
/// else: no engine, no clock but `inputs`' and the state's own, no file.
pub fn step(
    inputs: &InputReads,
    state: &mut StepState<'_>,
    sender: &dyn eq_client_core::outbox::Sender,
) -> StepOutput {
    let mut writes = InputWrites {
        outbox: sender,
        controls: &mut *state.controls,
        said: Vec::new(),
        follow_asked: &mut *state.follow_asked,
        told_wait: &mut *state.told_wait,
        input_trace: &mut *state.input_trace,
    };
    phases(inputs, &mut writes);
    StepOutput { said: writes.said }
}

/// One frame of the input system: its fourteen phases in order. A phase
/// that answers None ends the frame.
fn phases(reads: &InputReads, writes: &mut InputWrites) {
    let Some(entered) = enter::enter(reads, writes) else {
        return;
    };
    let Some(settled) = ready::ready(reads, writes, &entered) else {
        return;
    };
    travel(reads, writes, &entered, &settled);
    placement::finish(writes.controls);
    stride::report(reads, writes, &entered, &settled);
}

/// The phases that move the player.
fn travel(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &enter::Entered,
    settled: &ready::Ready,
) {
    let underworld = place::underworld(reads, writes, entered, settled);
    placement::arrive(
        reads,
        writes.controls,
        entered,
        settled.swimming,
        underworld,
    );
    if underworld {
        return;
    }
    let steered = steer::steer(reads, writes, entered, settled);
    if place::cross(reads, writes, entered, settled).is_none() {
        return;
    }
    let Some(passed) = frames::frames(reads, writes, entered, settled, &steered) else {
        return;
    };
    let Some(elapsed) = gate::gate(reads, writes, entered, settled, &passed) else {
        return;
    };
    let Some(placed) = place::place(reads, writes, entered, settled) else {
        return;
    };
    let aimed = aim::aim(reads, writes, settled, &steered, &placed, elapsed);
    let before = Before {
        entered,
        settled,
        steered: &steered,
        placed: &placed,
        aimed: &aimed,
    };
    let led = lead::lead(reads, writes, entered, settled, &steered, &placed, &aimed);
    let mut swum = wet::wet(reads, writes, &before, &led, passed.surface_input);
    let Some(moving) = idle::idle(reads, writes, &before, &led, &swum) else {
        let choice = land::choice(writes.controls, settled, &passed, &swum, None);
        writes.controls.physics.observe(choice, settled.now);
        return;
    };
    let Some(mut launched) = launch::launch(reads, writes, &before, &swum, moving) else {
        return;
    };
    let Some(landed) = land::land(reads, writes, &before, &mut swum, &mut launched) else {
        return;
    };
    let choice = land::choice(writes.controls, settled, &passed, &swum, Some(&landed));
    writes.controls.physics.observe(choice, settled.now);
    let Some(proposed) = propose::propose(reads, writes, &before, &led, &swum, &launched, landed)
    else {
        return;
    };
    send::send(reads, writes, &before, &led, &mut swum, &launched, proposed);
}

/// How the lift the last sample stood on moved the feet since that sample.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ride {
    /// The lift that carried them, when it rose.
    pub carried: Option<u8>,
    /// How far it raised them.
    pub rise: f32,
    /// Whether it sank away from under them, so they fall at once.
    pub sinking: bool,
}

/// How far the lift a rider stood on at `riding`'s stamp has carried their
/// `feet` by `now`: its own rise over the gap, exact however long the gap
/// ([`eq_client_core::doors::titanium::Lifts::rise`]); or that it sank. The
/// program tests nothing above the rider as it carries them: the lift only
/// resets their floor, and their own downward floor sweep stands them on it
/// (read R1d, 0x4368b3 and 0x48a0fc).
pub fn ride(
    reach: Option<&LiftReach>,
    doors: &eq_client_core::doors::DoorTable,
    riding: Option<(u8, Instant)>,
    now: Instant,
) -> Ride {
    let Some((door, since)) =
        riding.filter(|(door, _)| reach.is_some_and(|reach| reach.contains_key(door)))
    else {
        return Ride::default();
    };
    let lifts = doors.lifts();
    let rise = lifts.rise(door, since, now);
    if rise > 0.0 {
        Ride {
            carried: Some(door),
            rise,
            sinking: false,
        }
    } else {
        Ride {
            sinking: lifts.sinks(door, since, now),
            ..Ride::default()
        }
    }
}

/// The lift a sample names, and the one that carries the next pass. The
/// sample names the lift that carried its origin this pass, even when the
/// step lands off it, or else the one under its landing; the session still
/// checks the rider's reach. Only the lift under the landing carries the
/// next pass, so a rider who stepped off is not raised beside it.
pub fn request_support(
    ride: Ride,
    world: &eq_client_core::movement::CollisionWorld,
    lifts: Option<&LiftReach>,
    landing: Vec3,
) -> (Option<u8>, Option<u8>) {
    let under = lifts.and_then(|lifts| lift_support(world, lifts, landing));
    (ride.carried.or(under), under)
}

/// The rideable lift whose floor holds the feet up, when they stand within
/// its reach (the renderer's `doors::LiftReach`).
pub fn lift_support(
    world: &eq_client_core::movement::CollisionWorld,
    lifts: &LiftReach,
    feet: Vec3,
) -> Option<u8> {
    let door = world.ground_door(feet, 0.05, 0.05)?;
    let (center, reach) = lifts.get(&door)?;
    (center.distance(feet) <= *reach).then_some(door)
}

/// A rideable lift that rose into the still feet: the door, and the feet
/// stood on its new floor, as the program's own floor sweep stands a rider
/// on the risen floor with nothing tested above them (read R1d).
pub fn lift_under(
    world: &eq_client_core::movement::CollisionWorld,
    lifts: &LiftReach,
    feet: Vec3,
) -> Option<(u8, Vec3)> {
    let rise = eq_client_core::movement::MAX_GROUNDED_STEP;
    let door = world.ground_door(feet, rise, 0.05)?;
    let (center, reach) = lifts.get(&door)?;
    if center.distance(feet) > *reach {
        return None;
    }
    let floor = world.ground(feet, rise, 0.05)?;
    if floor <= feet.y + 0.001 {
        return None;
    }
    Some((door, Vec3::new(feet.x, floor, feet.z)))
}

/// Our own vertical speed for a sample, as the programs send their actor's
/// (6.617): the jump's or fall's at that moment, in world units a second,
/// up positive, while the body is in the air; none on the ground and on
/// the sample that lands, which sends 0. It is the body's own, so a rider's
/// carries none of the boat's. A body in the air with no vertical speed,
/// as one the ground tolerance holds, sends none too. Flight, the water and
/// the shoreline's samples send their own or none, not this.
pub fn own_vertical_speed(airborne: Option<&AirborneController>) -> Option<f32> {
    airborne
        .filter(|airborne| airborne.peak().is_some())
        .map(AirborneController::velocity)
        .filter(|speed| *speed != 0.0 && speed.is_finite())
}

/// Walks like a grounded step but keeps going past ledges and falls under gravity,
/// in the 50 ms slices the airborne controller steps; `jump` starts a jump
/// in the first slice when the character stands on the ground. Each slice may
/// climb, so the sample stops before its total rise passes what the session's
/// movement guard accepts: `climb` (the body's reach a step, which the session
/// has heard) in each program step the sample has spanned, or one riser a
/// sample where none is told, or one riser for a sample that ends falling
/// (the guard's fall rule); and while a jump rises, as far as the jump's
/// speed less gravity carries it in the sample (the guard's own rule after
/// the session's jump notice). A larger climb takes several accepted
/// samples instead of one that would be refused and retried forever.
#[cfg(any(test, feature = "testing"))]
#[allow(clippy::too_many_arguments)]
pub fn fall_step(
    airborne: &mut eq_client_core::movement::AirborneController,
    world: &eq_client_core::movement::CollisionWorld,
    physics: VerticalPhysics,
    climb: Option<f32>,
    feet: Vec3,
    delta: Vec3,
    span: f32,
    height: f32,
    jump: bool,
) -> Vec3 {
    fall_step_with_water(
        airborne, world, physics, climb, feet, delta, span, height, jump, false,
    )
}

/// One sample of the airborne controller: the fall or jump from `feet` by
/// `delta` over `span` seconds, in the slices the session's guard accepts.
/// `water_enabled` lets the body come into water.
#[allow(clippy::too_many_arguments)]
pub fn fall_step_with_water(
    airborne: &mut AirborneController,
    world: &CollisionWorld,
    physics: VerticalPhysics,
    climb: Option<f32>,
    feet: Vec3,
    delta: Vec3,
    span: f32,
    height: f32,
    jump: bool,
    water_enabled: bool,
) -> Vec3 {
    fall_step_observed(
        airborne,
        world,
        physics,
        climb,
        feet,
        delta,
        span,
        height,
        jump,
        water_enabled,
        None,
    )
}

/// Observes the same accepted slices without changing their physics or commands.
#[allow(clippy::too_many_arguments)]
pub fn fall_step_observed(
    airborne: &mut AirborneController,
    world: &CollisionWorld,
    physics: VerticalPhysics,
    climb: Option<f32>,
    feet: Vec3,
    delta: Vec3,
    span: f32,
    height: f32,
    jump: bool,
    water_enabled: bool,
    poses: Option<&mut pose::Path>,
) -> Vec3 {
    fall_step_pressed(
        airborne,
        world,
        physics,
        climb,
        feet,
        delta,
        span,
        height,
        jump.then_some(0.0),
        water_enabled,
        poses,
    )
}

/// As [`fall_step_observed`], with the jump leaving the ground in the
/// slice that holds `jump`, seconds into the span: the span before it
/// walks, and a jump that leaves in the last slice reports about the
/// take-off speed, as the program's update the frame after its launch
/// does to other clients' pickers (0x4ac9f3..0x4acb3d, 0x4868ee).
#[allow(clippy::too_many_arguments)]
pub fn fall_step_pressed(
    airborne: &mut AirborneController,
    world: &CollisionWorld,
    physics: VerticalPhysics,
    climb: Option<f32>,
    feet: Vec3,
    delta: Vec3,
    span: f32,
    height: f32,
    jump: Option<f32>,
    water_enabled: bool,
    mut poses: Option<&mut pose::Path>,
) -> Vec3 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // At most five slices.
    let slices = (span / 0.05).ceil().clamp(1.0, 5.0) as u8;
    let slice = f32::from(slices);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // Within the slices.
    let launch = jump.map(|at| {
        let at = if at.is_finite() { at } else { 0.0 };
        ((at / span.max(f32::EPSILON) * slice).floor() as u8).min(slices - 1)
    });
    let mut position = feet;
    let start = airborne.velocity().max(0.0);
    let mut rising = start;
    if let Some(path) = poses.as_deref_mut() {
        path.position(
            0.0,
            feet,
            airborne.velocity() != 0.0 || world.support(feet).is_none(),
        );
    }
    for index in 0..slices {
        let mut trial = airborne.clone();
        let step = eq_client_core::movement::MotionStep {
            horizontal: delta / slice,
            jump: launch == Some(index),
            seconds: span / slice,
            height,
        };
        let next = if water_enabled {
            trial.step_into_water(world, position, physics, step)
        } else {
            trial.step(world, position, physics, step)
        };
        // A jump that started in this slice rises from its own speed.
        if launch == Some(index) && trial.velocity() > start {
            rising = physics.jump_speed.max(start);
        }
        let elapsed = span / slice * f32::from(index + 1);
        let riser = eq_client_core::movement::MAX_GROUNDED_STEP;
        let reach = match climb {
            Some(per_step) if trial.velocity() >= 0.0 => eq_client_core::movement::climb_reach(
                per_step,
                eq_client_core::movement::program_steps(elapsed),
            ),
            _ => riser,
        };
        let allowed = reach + jump_rise(rising, physics.gravity, elapsed);
        if next.y - feet.y > allowed {
            break;
        }
        if let Some(poses) = poses.as_deref_mut() {
            poses.position(
                elapsed,
                next,
                step.jump
                    || trial.velocity() != 0.0
                    || world.support(position).is_none()
                    || world.support(next).is_none(),
            );
            if let Some(height) = trial.step_rise() {
                poses.rise(
                    (elapsed - step.seconds, elapsed),
                    trial.since_step(),
                    height,
                );
            }
            #[cfg(any(test, feature = "testing"))]
            poses.test_steps.push((position, next));
            let horizontal = Vec2::new(next.x - position.x, next.z - position.z)
                / step.seconds.max(f32::EPSILON);
            // Observe the launch speed before this slice's gravity. Reading
            // only trial.velocity() can miss L03 in a long movement sample.
            let vertical = if step.jump && airborne.can_launch(world, position, physics, height) {
                physics.jump_speed
            } else {
                airborne.velocity()
            };
            poses.push(
                elapsed - step.seconds,
                pose::Snapshot {
                    horizontal,
                    vertical,
                    ..Default::default()
                },
            );
            poses.push(
                elapsed,
                pose::Snapshot {
                    horizontal,
                    vertical: trial.velocity(),
                    ..Default::default()
                },
            );
        }
        *airborne = trial;
        position = next;
        if water_enabled && world.in_swimmable_water(position, height) {
            break;
        }
    }
    position
}

/// How far a body rising at `speed` climbs in `seconds` under `gravity`,
/// and no farther than the top: the rise the session's movement guard
/// grants after a jump notice. The controller's air factor only slows the
/// rise, so the body climbs no farther than this.
pub fn jump_rise(speed: f32, gravity: f32, seconds: f32) -> f32 {
    let seconds = if gravity > 0.0 {
        seconds.min(speed / gravity)
    } else {
        seconds
    };
    (speed * seconds - gravity * seconds * seconds / 2.0).max(0.0)
}

/// How the installed client's player falls: its program's physics under
/// the zone header's gravity once it comes, or the provisional ones until
/// they are read for it. A walking step keeps the feet on the floor only
/// within the program's on-ground tolerance and falls past it, so a steep
/// face goes down at the walk's own pace as a run of short falls, each
/// landing by the program's rule (R-s). This client steps once each 50 ms,
/// the program one step per update, so how often those short falls land
/// waits on the update-rate question for the owner. A body climbs a riser
/// a step until [`climbing`] gives it its own reach.
pub fn physics(client: InstalledClient, zone_gravity: Option<f32>) -> VerticalPhysics {
    client.falls().map_or(PROVISIONAL_PHYSICS, |falls| {
        let gravity = zone_gravity.map_or(falls.gravity, |per_step| falls.zone_gravity(per_step));
        VerticalPhysics {
            gravity,
            terminal_speed: falls.terminal_under(gravity),
            jump_speed: falls.jump_speed,
            air_factor: falls.air_factor,
            frames_per_step: falls.frames_per_step,
            ground_tolerance: falls.ground_tolerance,
            climb: eq_client_core::movement::MAX_GROUNDED_STEP,
            edge_climb: None,
            most_rise: None,
            airborne_clear: 0.0,
            steers_in_air: false,
        }
    })
}

/// `physics` for the player's own body: a step climbs onto a floor up to
/// its reach, the program's floor sweep from the origin, which stands the
/// body's feet offset above the feet (read for TAKP; for Titanium that the
/// origin stands there is inferred, 6.347). Unchanged where the
/// generation's falls are unread.
pub fn climbing(
    physics: VerticalPhysics,
    client: InstalledClient,
    body: &PlayerBody,
) -> VerticalPhysics {
    client.falls().map_or(physics, |falls| VerticalPhysics {
        climb: falls.climb_per_step(body.feet_offset, body.size),
        ..physics
    })
}

/// `physics` for the player's own walking body: [`climbing`] for the floor
/// sweep, which a falling, alighting or placed body keeps, and for the walk
/// on the ground the climb the generation's horizontal move gives an edge it
/// runs into (`ClientFalls::walk_climb`), by the body's `race`, unless
/// `raised` is false ([`raised_walk`]). The session's guard hears the higher
/// of the two (`VerticalPhysics::reach`, sent as `ClimbReach`), so the walk
/// and the guard read one climb.
pub fn walking(
    physics: VerticalPhysics,
    client: InstalledClient,
    body: &PlayerBody,
    race: u32,
    (raised, leaving_water): (bool, bool),
) -> VerticalPhysics {
    let physics = climbing(physics, client, body);
    client.falls().map_or(physics, |falls| {
        let edge_climb = falls.walk_climb(eq_client_assets::falls::EdgeBody {
            race,
            stand_height: body.feet_offset,
            size: body.size,
            lifted: raised,
        });
        VerticalPhysics {
            edge_climb: Some(edge_climb),
            most_rise: Some(edge_climb.max(physics.climb)),
            // A raised jump or fall passes over an edge its floor sweep
            // reaches and lands on it (R42, 6.484); where the walk climbs
            // edges at all. A body whose origin has just left the water,
            // the soles still in it, passes over what its walk would climb:
            // the program's sweep has no lower test, and a swimmer pops out
            // over a rim that way (inferred, recording checklist 6.483b).
            airborne_clear: match (raised && falls.edge_lift.is_some(), leaving_water) {
                (true, true) => edge_climb.max(physics.climb),
                (true, false) => physics.climb,
                (false, _) => 0.0,
            },
            ..physics
        }
    })
}

/// The collision with Titanium's walking sweep at this feet offset. `None`
/// for another client, a flyer or a swimmer.
pub fn carrier_walking_world(
    world: &CollisionWorld,
    client: InstalledClient,
    feet_offset: f32,
    flying: bool,
    swimming: bool,
) -> Option<CollisionWorld> {
    let titanium = crate::generations::installed(client).carrier_walking_sweep;
    (titanium && !flying && !swimming).then(|| world.clone().with_titanium_walking(feet_offset))
}

/// Whether the player's walk is swept raised over the origin, so it climbs
/// edges ([`walking`]): not while ducking or in posture 120 (0x78), nor in
/// deep liquid, where the program sweeps at the origin itself (L = 0 in
/// 0x489a32 for +0xad of 5 or more: the origin's region is water or lava,
/// every liquid kind; reads R33, R40 and R49-26; its dry hazard levels 3 and
/// 4 are under it). Feet wading with the origin dry climb, as a swimmer
/// whose origin has just left the water does.
pub fn raised_walk(
    world: &eq_client_core::movement::CollisionWorld,
    feet: Vec3,
    height: f32,
    posture: Option<eq_client_core::PostureState>,
) -> bool {
    use eq_client_core::PostureState;
    let swept_at_origin = matches!(
        posture,
        Some(PostureState::Ducking | PostureState::Unknown(0x78))
    );
    !swept_at_origin && !world.origin_in_liquid(feet, height)
}

/// Asks the session to change the player's stance.
fn post_posture(
    outbox: &dyn eq_client_core::outbox::Sender,
    world: &ClientWorld,
    posture: Posture,
) -> Result<(), eq_client_core::outbox::Refusal> {
    let spawn_id = world.player().map(|player| player.spawn_id);
    let spawn_id = spawn_id.ok_or(eq_client_core::outbox::Refusal::NotAdmitted)?;
    outbox.post(world, |stamp| {
        ClientCommand::Posture(stamp.on(PostureCommand::Set { spawn_id, posture }))
    })
}

/// Whether a jump now comes no later after the last take-off than the
/// installed client's spacing, which the programs refuse (they take a jump
/// only when more than the spacing has passed).
/// The official line for a jump refused as too tired, by `eqstr_us.txt`
/// number.
const TOO_TIRED_TO_JUMP: u32 = 12362;

/// Whether the program refuses a jump as too tired: endurance at or under 50
/// and at or under a tenth of the maximum (Titanium 0x4a2796-0x4a27f4, after
/// the spacing check). The maximum is the client's own estimate; without one
/// the rule can't be worked out, so the jump goes as before (inferred,
/// recording checklist 6.415).
pub fn too_tired_to_jump(endurance: Option<u32>, maximum: Option<u32>) -> bool {
    endurance
        .zip(maximum)
        .is_some_and(|(now, maximum)| now <= 50 && now <= maximum / 10)
}

/// What a jump costs in endurance at take-off: a tenth of the maximum, at
/// most 50 (Titanium 0x4acb38). The maximum is the client's own estimate, as
/// for [`too_tired_to_jump`] (inferred, recording checklist 6.415); without
/// one, nothing is taken off and the server's report shows the cost.
pub fn jump_endurance(maximum: u32) -> u32 {
    (maximum / 10).min(50)
}

/// Use the same landing hooks for ordinary steps and the pad's first step.
#[allow(
    clippy::too_many_arguments,
    reason = "the two landing paths share their existing report context"
)]
fn observe_landing(
    fall: Landing,
    client: InstalledClient,
    collision: &CollisionWorld,
    feet: Vec3,
    world: &ClientWorld,
    outbox: &dyn eq_client_core::outbox::Sender,
    qol: &Settings,
    said: &mut Vec<Notice>,
) -> Option<FallCost> {
    let reports_damage =
        !qol.on(Fix::IgnoreEnvironmentalDamage) && world.can(Capability::EnvironmentalDamage);
    if let Some(cost) = landing_cost(client, collision, feet, fall, world) {
        debug!(target: "eq_client_render::motion", fall_distance = fall.fall_distance, impact_speed = fall.impact_speed,
            carried_weight = ?world.fall_weight(), damage = cost.damage, safe_fall = cost.safe_fall, "Landing");
        if reports_damage {
            say_fall(client, cost, world, said);
        }
        report_fall(outbox, world, qol, cost)
    } else {
        if reports_damage {
            said.push(
                "Fall damage could not be reported because carried weight is unknown.".into(),
            );
        }
        None
    }
}

/// What a landing with the feet here costs the player: nothing in water or
/// lava (`EQEmu` ignores a fall reported there, `Client::Handle_OP_EnvDamage`,
/// and the Mac-era program's liquids slow a fall to nothing), else the
/// installed client's rule. Until a client's rule is read, its fall costs the
/// inferred [`CollisionWorld::landing_damage`], and Safe Fall is announced,
/// as both programs announce it, wherever the player has the skill and the
/// fall did damage for it to lessen (Titanium: recording checklist item
/// 6.148). The rank of the ability that raises Safe Fall is not in what the
/// sessions decode, so it counts as none (unsure).
pub fn landing_cost(
    client: InstalledClient,
    collision: &CollisionWorld,
    feet: Vec3,
    landing: Landing,
    world: &ClientWorld,
) -> Option<FallCost> {
    if collision.in_liquid(feet) {
        return Some(FallCost::default());
    }
    let skill = safe_fall(client, world);
    if let Some(falls) = client.falls() {
        return speed_cost(&falls, landing.impact_speed, world, skill);
    }
    Some(FallCost {
        damage: collision.landing_damage(feet, landing, skill),
        safe_fall: skill > 0 && collision.landing_damage(feet, landing, 0) > 0,
    })
}

/// What a landing at `impact_speed` costs the player by the installed client's
/// own rule; None where that depends on a carried weight nobody knows.
fn speed_cost(
    falls: &ClientFalls,
    impact_speed: f32,
    world: &ClientWorld,
    safe_fall: u32,
) -> Option<FallCost> {
    let zone = eq_client_core::zones::number(world.zone()).unwrap_or(0);
    let Some(carried_weight) = world.fall_weight() else {
        return falls.landing_cost_without_weight(impact_speed, zone);
    };
    let landing = FallLanding {
        impact_speed,
        carried_weight,
        safe_fall,
        safe_fall_ranks: 0,
        zone,
    };
    let mut cost = falls.landing_cost(landing);
    if cost.safe_fall && world.worker_inventory().ground_drop_projected() {
        // Extra mass can make an otherwise harmless landing eligible
        // for Safe Fall. Award the notice only when even zero weight
        // would have used the skill and the upper bound still uses it.
        cost.safe_fall = falls
            .landing_cost(FallLanding {
                carried_weight: 0.0,
                ..landing
            })
            .safe_fall;
    }
    Some(cost)
}

/// How far the player may step down off a ledge and take no harm, at most
/// [`DEEPEST_DROP`](eq_client_core::movement::DEEPEST_DROP): by the installed
/// client's own rule, which a heavy load makes hurt sooner, less a little to
/// spare. Where the load is unknown, only as far as hurts nobody.
#[must_use]
pub fn harmless_drop(client: InstalledClient, world: &ClientWorld) -> f32 {
    fall_costing(client, world, eq_client_core::movement::DEEPEST_DROP, 0) - SPARE_DROP
}

/// How much less deep than would just do no harm a walk's ledges are: on ground
/// that slopes the player lands a little lower or higher than was looked ahead.
const SPARE_DROP: f32 = 0.25;

/// How far the player may fall over a gap they jump, for one who misses: as far
/// as costs them at most a tenth of the health they have now.
fn bearable_fall(client: InstalledClient, world: &ClientWorld) -> f32 {
    /// The part of their health it may cost: one in so many.
    const SHARE: u32 = 10;
    /// No fall deeper than this is looked at.
    const DEEPEST: f32 = 200.0;
    let health = world.hit_points().map_or(0, |(now, _)| now);
    fall_costing(client, world, DEEPEST, health / SHARE)
}

/// Whether a fall of about `depth` with these physics can hurt the player, by
/// the installed client's own rule.
fn may_hurt(
    client: InstalledClient,
    world: &ClientWorld,
    physics: VerticalPhysics,
    depth: f32,
) -> bool {
    // Less than a planned ledge spares, which is as deep as it looks.
    let depth = depth + 0.8 * SPARE_DROP;
    client.falls().is_some_and(|falls| {
        let skill = safe_fall(client, world);
        let harmless =
            |speed| speed_cost(&falls, speed, world, skill).is_some_and(|cost| cost.damage == 0);
        physics.harmless_fall(depth, harmless) < depth
    })
}

/// How far the player may fall, up to `most`, for no more than `damage`.
fn fall_costing(client: InstalledClient, world: &ClientWorld, most: f32, damage: u32) -> f32 {
    let known = most.min(eq_client_core::movement::HARMLESS_DROP);
    client.falls().map_or(known, |falls| {
        let skill = safe_fall(client, world);
        physics(client, world.zone_gravity()).harmless_fall(most, |speed| {
            speed_cost(&falls, speed, world, skill).is_some_and(|cost| cost.damage <= damage)
        })
    })
}

/// How high an edge a route may lead the player's own stride up onto, on dry
/// ground and upright: what their walk climbs ([`walking`]), less a little for
/// a body wider than the estimate and for ground that isn't level before it.
/// 0 for a program that doesn't lift the body over what it walks into, which
/// climbs no more than a step.
#[must_use]
pub fn stride_up(client: InstalledClient, world: &ClientWorld, body: &PlayerBody) -> f32 {
    const SPARE: f32 = 0.25;
    let race = world.player().map_or(0, |player| player.race);
    if client.falls().is_none_or(|falls| falls.edge_lift.is_none()) {
        return 0.0;
    }
    let physics = walking(
        physics(client, world.zone_gravity()),
        client,
        body,
        race,
        (true, false),
    );
    (physics.reach() - SPARE).max(0.0)
}

/// The ledges a route may lead the player's own body over: off those as deep as
/// `down`, up what their stride takes ([`stride_up`]), and up ladders with the
/// body that slides up one.
#[must_use]
pub fn ledges(
    client: InstalledClient,
    world: &ClientWorld,
    body: &PlayerBody,
    down: f32,
) -> eq_client_core::movement::Ledges {
    eq_client_core::movement::Ledges {
        down,
        up: stride_up(client, world, body),
        ladders: client
            .falls()
            .is_some_and(|falls| falls.edge_lift.is_some()),
        leap: None,
    }
}

/// Says in the chat what a landing that hurt did, in the installed client's
/// lines where its program's are read: the damage, then, on a fall the
/// player lives through, the second line.
fn say_fall(client: InstalledClient, cost: FallCost, world: &ClientWorld, said: &mut Vec<Notice>) {
    let Some(falls) = client.falls().filter(|_| cost.damage > 0) else {
        return;
    };
    if let Some(line) = falls.damage_line {
        said.push(Notice::Line {
            id: line,
            arguments: vec![cost.damage.to_string()],
        });
    }
    let survived = world
        .hit_points()
        .is_some_and(|(current, _)| i64::from(current) - i64::from(cost.damage) > -10);
    if let Some(line) = falls.survived_line.filter(|_| survived) {
        said.push(Notice::Line {
            id: line,
            arguments: Vec::new(),
        });
    }
}

/// Tells the server what a landing cost the player, where the session
/// reports the world's damage and the player takes it
/// ([`Fix::IgnoreEnvironmentalDamage`]): Safe Fall's use first, where it was
/// used, then the damage. A landing that cost nothing sends nothing. Gives
/// the cost back when the session's queue has no room for it, to tell again
/// before the next sample.
pub fn report_fall(
    outbox: &dyn eq_client_core::outbox::Sender,
    world: &ClientWorld,
    qol: &Settings,
    cost: FallCost,
) -> Option<FallCost> {
    let stamp = outbox.peek(world)?;
    let wanted = (cost.damage > 0 || cost.safe_fall)
        && !qol.on(Fix::IgnoreEnvironmentalDamage)
        && world.can(Capability::EnvironmentalDamage);
    let told = wanted
        && outbox.tell(
            world,
            ClientCommand::Hazard(stamp.on(HazardCommand::Environmental {
                hazard: Hazard::Falling,
                amount: cost.damage,
                safe_fall: cost.safe_fall,
            })),
        );
    debug!(
        target: "eq_client_render::motion", damage = cost.damage,
        safe_fall = cost.safe_fall,
        told,
        "Fall damage"
    );
    (wanted && !told).then_some(cost)
}

/// Titanium checks the same skill as the Skills window, then subtracts
/// the full profile word (0x420edd to 0x420f37). Values 254 and 255 can
/// be trained skills there. Keep the old reset rule on other clients.
fn safe_fall(client: InstalledClient, world: &ClientWorld) -> u32 {
    use eq_client_assets::skills::{LookAhead, Presence, SkillInputs};
    use eq_client_core::skills::{RESET, SAFE_FALL};

    let Some(player) = world.player() else {
        return 0;
    };
    let Some(&skill) = player
        .skills
        .as_ref()
        .and_then(|skills| skills.get(usize::try_from(SAFE_FALL).ok()?))
    else {
        return 0;
    };
    if !generations::installed(client).trained_safe_fall {
        return if skill < RESET { skill } else { 0 };
    }
    let inputs = SkillInputs {
        race: player.race,
        class: player.class,
        level: player.level,
        look_ahead: LookAhead::default(),
    };
    match client.skill_rules().presence(SAFE_FALL, skill, inputs) {
        Presence::Shown => skill,
        Presence::Hidden | Presence::Unresolved => 0,
    }
}

/// One accepted sample waiting to play: where it ends, how many seconds of
/// play it covers, and whether its facing shows at once.
#[derive(Clone, Debug)]
pub struct Segment {
    /// Where the sample ends.
    pub to: Drawn,
    /// The seconds of play it covers.
    pub span: f32,
    /// Whether its facing shows at once.
    pub snap: bool,
    /// Whether the model follows the heading over it.
    pub follow_heading: bool,
    /// Its velocity and position history, where it has one.
    pub pose: Option<pose::Path>,
}

/// Local samples played in order over their own spans. A marked dry-ground
/// submission may play before its worker result, never beyond its exact
/// collision-checked endpoint; acceptance does not queue it again.
pub struct VisualMotion {
    /// Where the playing sample starts.
    pub from: Drawn,
    /// Where it ends.
    pub to: Drawn,
    /// The seconds of it played.
    pub elapsed: f32,
    /// The seconds it covers.
    pub duration: f32,
    /// Whether the model follows the heading over it.
    pub follow_heading: bool,
    /// Its velocity and position history, where it has one.
    pub pose: Option<pose::Path>,
    /// Samples accepted while an earlier one still plays, oldest first.
    pub queue: std::collections::VecDeque<Segment>,
    /// Only translation may drain faster after a qualified release. The
    /// ordinary fields above remain the rotation/input timeline.
    pub translation: Option<translation::Playhead>,
    /// The physics steps whose height is still being drawn, on the playing
    /// sample's clock: each is drawn over the step's length after it
    /// happened, which can end after its sample has played.
    pub settling: Vec<pose::Rise>,
}

impl VisualMotion {
    fn at(position: eq_client_core::WorldPosition) -> Self {
        let transform =
            Drawn::from_translation(Vec3::from_array(eq_client_core::render_position(position)))
                .with_rotation(Quat::from_rotation_y(eq_client_core::render_heading(
                    position.heading,
                )));
        Self::start(
            transform,
            Segment {
                to: transform,
                span: 0.0,
                snap: false,
                follow_heading: false,
                pose: None,
            },
        )
    }

    /// Plays `segment` from where the model is shown now.
    pub fn start(from: Drawn, segment: Segment) -> Self {
        let settling = segment.pose.as_ref().map_or_else(Vec::new, |path| {
            path.rises(from.translation, segment.to.translation)
                .to_vec()
        });
        Self {
            from: if segment.snap {
                from.with_rotation(segment.to.rotation)
            } else {
                from
            },
            to: segment.to,
            elapsed: 0.0,
            duration: segment.span,
            follow_heading: segment.follow_heading,
            pose: segment.pose,
            queue: std::collections::VecDeque::new(),
            translation: None,
            settling,
        }
    }

    /// Plays `segment` from the endpoint everything accepted has played to,
    /// as a sample starts when nothing is shown, while the step rises still
    /// being drawn play on with it.
    fn restart(&self, from: Drawn, segment: Segment) -> Self {
        let mut next = Self::start(from, segment);
        next.settling.splice(
            0..0,
            self.settling.iter().map(|rise| rise.earlier(self.elapsed)),
        );
        next
    }

    /// Faces the model `rotation` from now on, through every sample still
    /// to play.
    pub fn face(&mut self, rotation: Quat) {
        self.from.rotation = rotation;
        self.to.rotation = rotation;
        for segment in &mut self.queue {
            segment.to.rotation = rotation;
        }
    }

    /// Re-expresses the whole accepted queue when entering or leaving a
    /// carrier frame, preserving its timing and accepted endpoints.
    fn map(&mut self, mut map: impl FnMut(Drawn) -> Drawn) {
        self.from = map(self.from);
        self.to = map(self.to);
        if let Some(path) = self.pose.as_mut() {
            path.map_positions(|point| map(Drawn::from_translation(point)).translation);
        }
        for segment in &mut self.queue {
            segment.to = map(segment.to);
            if let Some(path) = segment.pose.as_mut() {
                path.map_positions(|point| map(Drawn::from_translation(point)).translation);
            }
        }
        if let Some(playhead) = self.translation.as_mut() {
            playhead.map(|point| map(Drawn::from_translation(point)).translation);
        }
    }

    /// Tells the playback whether the movement keys were released, so that a
    /// level, straight queue may finish its translation early.
    pub fn release_translation(&mut self, released: bool) {
        let flat = |from: Drawn, to: Drawn| {
            (from.translation.y - to.translation.y).abs() < 0.000_1
                && (from.rotation * Vec3::Z).distance_squared(to.rotation * Vec3::Z) < 1e-8
        };
        let mut prior = self.to;
        let compatible = flat(self.from, self.to)
            && self.pose.as_ref().is_none_or(|path| !path.has_positions())
            && self.queue.iter().all(|segment| {
                let same = flat(prior, segment.to)
                    && segment
                        .pose
                        .as_ref()
                        .is_none_or(|path| !path.has_positions());
                prior = segment.to;
                same
            });
        let released = released && compatible;
        if released && self.translation.is_none() && !self.played() {
            self.translation = Some(translation::Playhead::from_visual(self));
        }
        if let Some(playhead) = self.translation.as_mut() {
            playhead.release(released);
        }
    }

    /// Where the newest accepted sample ends.
    fn last(&self) -> Drawn {
        self.queue.back().map_or(self.to, |segment| segment.to)
    }

    /// Whether everything accepted has played to its endpoint.
    pub fn played(&self) -> bool {
        self.queue.is_empty()
            && self.elapsed >= self.duration
            && self
                .translation
                .as_ref()
                .is_none_or(translation::Playhead::finished)
    }

    /// Whether everything accepted has played and the model stands on the
    /// endpoint: no step's height is still being drawn.
    pub fn finished(&self) -> bool {
        self.played() && self.settling.is_empty()
    }

    fn drawn_pose(&self) -> Option<pose::Snapshot> {
        if self
            .translation
            .as_ref()
            .is_some_and(translation::Playhead::rested)
        {
            // The orientation timeline can still be playing after the feet
            // reach the release endpoint. Only a genuine release overrides
            // its velocity: held input or restore can also exhaust a cursor.
            return Some(pose::Snapshot::default());
        }
        self.pose.as_ref().and_then(|pose| pose.at(self.elapsed))
    }

    /// Plays on `seconds`, moving to the next accepted sample as each ends,
    /// with the time left over carried into it.
    pub fn advance(&mut self, seconds: f32, transform: &mut Drawn) {
        self.elapsed += seconds.max(0.0);
        while self.elapsed >= self.duration
            && let Some(next) = self.queue.pop_front()
        {
            self.elapsed -= self.duration;
            for rise in &mut self.settling {
                *rise = rise.earlier(self.duration);
            }
            let mut from = self.to;
            if next.snap {
                from.rotation = next.to.rotation;
            }
            self.from = from;
            self.to = next.to;
            self.duration = next.span;
            self.follow_heading = next.follow_heading;
            self.pose = next.pose;
            if let Some(path) = self.pose.as_ref() {
                self.settling
                    .extend_from_slice(path.rises(self.from.translation, self.to.translation));
            }
        }
        let fraction = (self.elapsed / self.duration.max(f32::EPSILON)).clamp(0.0, 1.0);
        transform.translation = self
            .pose
            .as_ref()
            .and_then(|path| {
                path.position_at(self.elapsed, self.from.translation, self.to.translation)
            })
            .unwrap_or_else(|| self.from.translation.lerp(self.to.translation, fraction));
        transform.rotation = self.from.rotation.slerp(self.to.rotation, fraction);
        if let Some(playhead) = self.translation.as_mut() {
            transform.translation = playhead.advance(seconds);
        }
        // The physics move the height once a step. Each step's height is
        // drawn over the step's length after it, so the arc has no flat
        // piece where a sample's piece held no step.
        transform.translation.y += self
            .settling
            .iter()
            .map(|rise| rise.lag(self.elapsed))
            .sum::<f32>();
        self.settling.retain(|rise| !rise.drawn(self.elapsed));
    }
}

/// Keeps a crossing inside its boundary until the accepted position triggers a handoff.
fn stop_at_zone_line(
    regions: &eq_client_assets::regions::ZoneRegions,
    start: Vec3,
    end: Vec3,
) -> Vec3 {
    regions
        .zone_line_entry(start.to_array(), end.to_array())
        .map_or(end, Vec3::from_array)
}

/// Logs displacement magnitudes, the heading sent and the facing, without
/// recording the character's world coordinates.
fn trace_proposal(mode: MovementMode, requested: Vec3, resolved: Vec3, heading: f32, facing: f32) {
    debug!(
        target: "eq_client_render::motion", ?mode,
        requested_distance = requested.length(),
        resolved_distance = resolved.length(),
        heading,
        facing,
        "Movement proposal after local collision"
    );
}

/// Names what stopped or turned a proposal that resolved short: the
/// obstacle (zone, door id or carrier spawn id) and the contact normal, never
/// the character's world coordinates. Diagnostic only: the sweep is repeated
/// at debug level and changes nothing.
fn trace_contact(
    world: &eq_client_core::movement::CollisionWorld,
    feet: Vec3,
    requested: Vec3,
    resolved: Vec3,
    height: f32,
) {
    if !tracing::enabled!(target: "eq_client_render::motion", tracing::Level::DEBUG)
        || !short(requested, resolved)
    {
        return;
    }
    let contact = world.first_contact(feet, requested, height);
    debug!(
        target: "eq_client_render::motion", obstacle = ?contact.map(|contact| contact.obstacle),
        normal = ?contact.map(|contact| contact.normal.to_array()),
        reached = contact.map(|contact| contact.time_of_impact),
        "Movement contact"
    );
}

/// A proposal that resolved to less than 95% of its requested length.
fn short(requested: Vec3, resolved: Vec3) -> bool {
    requested.length_squared() > 1e-8 && resolved.length() < 0.95 * requested.length()
}

/// Input intent remains separate from collision, timing and network submission.
#[derive(Clone, Copy)]
pub struct MotionInput {
    /// The movement mode.
    pub mode: MovementMode,
    /// The speed, in units a second.
    pub speed: f32,
    /// The direction, in render space.
    pub direction: Vec3,
    /// The turn asked for.
    pub turn: f32,
    /// Whether the facing stays while the body moves another way.
    pub preserve_facing: bool,
    /// The side a sidestep alone goes to.
    pub strafing: Option<StrafeSide>,
    /// The diagonal, when the input is one.
    pub diagonal: Option<DiagonalIntent>,
}

impl MotionInput {
    /// What is held ahead or back.
    pub(crate) fn forward(&self) -> pose::Forward {
        if let Some(diagonal) = self.diagonal {
            pose::Forward::of(MovementMode::GroundedDiagonal(diagonal.request))
        } else if self.direction == Vec3::ZERO {
            pose::Forward::None
        } else {
            pose::Forward::of(self.mode)
        }
    }
}

/// A grounded diagonal: its request and its parts along and across the
/// facing.
#[derive(Clone, Copy)]
pub struct DiagonalIntent {
    request: GroundedDiagonal,
    /// The part along the facing.
    pub longitudinal: f32,
    /// The part across it.
    pub lateral: f32,
    velocity: Vec3,
}

/// The side these keys strafe to: below zero is left.
const fn side(sideways: f32) -> StrafeSide {
    if sideways < 0.0 {
        StrafeSide::Left
    } else {
        StrafeSide::Right
    }
}

/// Resolves character-relative arrows and camera-relative actions without mixing
/// modes. `looking_ahead` is the left button held
/// while the right one looks around, which runs the way the camera faces as
/// the camera-relative forward key does (Adam's observation of the official
/// client; inferred, recording checklist 6.341).
fn movement_input(
    held: eq_client_core::movement::keys::Holding,
    (focused, looking_ahead, autorun): (bool, bool, bool),
    camera_yaw: f32,
    current_heading: f32,
    speed: f32,
    backward_speed: Option<f32>,
    turn: f32,
) -> MotionInput {
    // The program reads Back after Forward, and it wins over the key and
    // over autorun.
    let backing = focused && held.held(Act::Back);
    // Autorun runs on whatever has the keyboard, as held forward does.
    let forward = !backing && (focused && held.held(Act::Forward) || autorun);
    let heading_radians = eq_client_core::render_heading(current_heading);
    let facing = Vec3::new(heading_radians.sin(), 0.0, heading_radians.cos());
    let (mode, speed, direction) = if backing {
        (
            MovementMode::Backward,
            backward_speed.unwrap_or(0.0),
            -facing,
        )
    } else if forward {
        (MovementMode::Forward, speed, facing)
    } else if focused {
        (
            MovementMode::Forward,
            speed,
            camera_relative_direction(
                held.axis(Act::CameraLeft, Act::CameraRight),
                f32::from(looking_ahead || held.held(Act::CameraForward))
                    - f32::from(held.held(Act::CameraBack)),
                camera_yaw,
            ),
        )
    } else {
        (MovementMode::Forward, speed, Vec3::ZERO)
    };
    // An unavailable backward mode can stop previous motion, but cannot send
    // a backward proposal or inherit the forward speed.
    let (mode, direction) = if speed == 0.0 {
        (MovementMode::Forward, Vec3::ZERO)
    } else {
        (mode, direction)
    };
    MotionInput {
        mode,
        speed,
        direction,
        turn,
        preserve_facing: backing || forward,
        strafing: None,
        diagonal: None,
    }
}

/// Rotates through the shortest arc without snapping across the heading wrap.
pub fn turn_toward(current: f32, desired: f32, limit: f32) -> f32 {
    key_turn::wrapped_heading(current + arc(current, desired).clamp(-limit, limit))
}

/// The orbit yaw that puts the camera behind whatever faces the render yaw
/// `facing`, looking along it, so the camera-relative forward walks that way: the camera sits opposite
/// the direction it looks.
pub fn behind(facing: f32) -> f32 {
    facing + std::f32::consts::PI
}

/// The level direction of a camera-relative input at orbit yaw `yaw`:
/// `horizontal` to the right, `vertical` forward.
pub fn camera_relative_direction(horizontal: f32, vertical: f32, yaw: f32) -> Vec3 {
    let forward = Vec3::new(-yaw.sin(), 0.0, -yaw.cos());
    let right = Vec3::new(-forward.z, 0.0, forward.x);
    (right * horizontal + forward * vertical).normalize_or_zero()
}
