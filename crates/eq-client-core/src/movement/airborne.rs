//! Explicit vertical physics for offline locomotion; no protocol tuning is assumed.
use super::{CollisionWorld, LiquidGuard, Support, ladder::Grip};
use glam::Vec3;

/// Ground at a zone entry. A missing height means the probe did not
/// reach a floor on that side, or did not have to look there.
#[derive(Clone, Copy, Debug, Default)]
pub struct ArrivalFloor {
    /// Support under the feet, including one outside the zone.
    pub below: Option<f32>,
    /// The first terrain surface overhead when no lower floor counts.
    pub above: Option<f32>,
    /// Why the body takes its ordinary step or rises instead.
    pub reason: &'static str,
    rise: Option<f32>,
}

impl ArrivalFloor {
    /// Check a zone entry once. Labelled departure `zone-entry-ground`.
    /// A floor below wins, even if another storey is closer overhead.
    /// Disregard one below the zone's underworld level: standing there
    /// would immediately send the player to the safe point. Without a
    /// known limit every floor counts. Never climb through a ceiling.
    /// Returns None until the collision world can probe with this body.
    #[must_use]
    pub fn find(world: &CollisionWorld, feet: Vec3, underworld: Option<f32>) -> Option<Self> {
        let mut result = Self::default();
        let below = world.floor_with_room(feet, 0.0).ok()?;
        let limit = underworld
            .filter(|low| low.is_finite())
            .unwrap_or(f32::NEG_INFINITY);
        result.below = world.body_support(feet, below);
        if result.below.is_some_and(|floor| floor >= limit) {
            result.reason = "floor below in zone";
            return Some(result);
        }
        let up = super::Ray::new(super::Vector::from_array(feet.to_array()), super::Vector::Y);
        result.above = world
            .terrain_surface()
            .and_then(|terrain| terrain.resting_floor(&up, f32::MAX));
        result.reason = match result.above {
            None => "no floor above",
            Some(y) if y <= feet.y || y < limit => "no higher floor in zone",
            Some(y) if world.ceiling(feet).is_some_and(|lid| lid <= y) => "ceiling in the way",
            Some(y) => {
                result.rise = Some(y);
                "rise to ground"
            }
        };
        Some(result)
    }

    /// The height the feet should reach, if the entry calls for a rise.
    #[must_use]
    pub const fn target(&self) -> Option<f32> {
        self.rise
    }

    /// Move the rise into the falling body before input and any unfinished
    /// part back into the entry afterwards.
    pub fn exchange(&mut self, body: &mut AirborneController) {
        std::mem::swap(&mut self.rise, &mut body.arrival);
    }
}

/// Explicit local tuning, separate from network motion calibration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VerticalPhysics {
    /// Downward acceleration in world units per second squared; a zone may
    /// have none.
    pub gravity: f32,
    /// Maximum downward speed in world units per second.
    pub terminal_speed: f32,
    /// Initial upward speed for a grounded jump.
    pub jump_speed: f32,
    /// The share of the speed kept after each program frame in the air,
    /// vertical and horizontal alike; 1 keeps all of it.
    pub air_factor: f32,
    /// How many program frames each 50 ms step stands for: the programs slow
    /// a body in the air once a rendered frame, and add gravity and move it
    /// by the frame's share of a step (R49-24 b). 1 slows it once a step.
    pub frames_per_step: u32,
    /// How far below the feet a floor may lie for a walking step to keep
    /// them on it, in world units; past it the step leaves the ground and
    /// falls. Both programs count a spawn on the ground while its feet,
    /// moved by this step's vertical speed, are within 0.5 + 0.001 of the
    /// floor (R-s: Titanium 0x48a2f4, `EQMac` 0x50ba07).
    pub ground_tolerance: f32,
    /// How far one step on the ground may lift the feet onto a floor ahead,
    /// in world units: the player's own reach in the programs (the floor
    /// sweep from the origin, read 6.344), a riser where unread.
    pub climb: f32,
    /// How far one step walking on the ground may lift the feet onto an edge
    /// it runs into, in world units, where that reaches past [`Self::climb`]:
    /// the horizontal move's own climb (Titanium, checklist 6.482). The floor
    /// sweep under a falling, alighting or placed body keeps `climb`. None
    /// walks by `climb`.
    pub edge_climb: Option<f32>,
    /// The most one step may raise the feet onto a floor over them, in world
    /// units. The programs stand them on it at once, however far that is: a
    /// slanted wall the middle has just passed is a floor under the raised
    /// origin, five units up. The session takes a rise only by the walk's
    /// reach, so its player climbs the rest in the next steps. None rises as
    /// the programs do.
    pub most_rise: Option<f32>,
    /// How far above the feet an edge's top may be without stopping a move
    /// in the air, which then lands on it, in world units; 0 stops at every
    /// face, as before. The Titanium program sweeps a jump or fall with the
    /// walk's raised sphere and has no lower test, so an edge under its
    /// floor sweep's reach is passed over and stood on (read R42; the
    /// sphere's bottom at or over the origin is inferred, checklist 6.484).
    pub airborne_clear: f32,
    /// Whether the walk's input still moves the body in the air. Neither
    /// program's does: off the ground a step adds no input and keeps the air
    /// factor's share of the take-off speed (Titanium 0x4c0462-0x4c04ba,
    /// TAKP R1). The provisional physics keep steering, which makes no
    /// claim about either program.
    pub steers_in_air: bool,
}

impl VerticalPhysics {
    /// How far a body that steps off a ledge may fall, up to `most`, and still
    /// land no faster than `harmless` allows, a speed down in world units a
    /// second. By whole steps, so a fall that ends within one is no faster.
    #[must_use]
    pub fn harmless_fall(self, most: f32, harmless: impl Fn(f32) -> bool) -> f32 {
        // Ten seconds, past any harmless fall there is; a zone without gravity
        // drops nobody.
        const STEPS: usize = 200;
        let (mut velocity, mut fallen) = (0.0_f32, 0.0_f32);
        for _ in 0..STEPS {
            let (speed, travel) = frames(velocity, self, false, STEP);
            velocity = speed.max(-self.terminal_speed);
            if !harmless(-velocity) {
                return fallen;
            }
            fallen -= travel * STEP;
            if fallen >= most {
                return most;
            }
        }
        fallen
    }

    /// The most one step on the ground lifts the feet: the walk's climb onto
    /// an edge, or the floor sweep's where that is higher or no edge climb is
    /// set. The session's guard counts a grounded climb by this.
    #[must_use]
    pub fn reach(&self) -> f32 {
        self.edge_climb
            .map_or(self.climb, |edge| edge.max(self.climb))
    }
}

/// The frames in the air from `velocity` that `span` seconds stand for, a
/// step's or one drawn frame's, in units a second: each
/// frame adds its share of the step's gravity and keeps the air's share of
/// the speed (R49-24 b). A body still `swimming` out of the water loses a
/// small rise each frame ([`super::water::surface_rise`]). Gives the speed at
/// the span's end and the mean speed it moved at, which the move goes by.
fn frames(velocity: f32, physics: VerticalPhysics, swimming: bool, span: f32) -> (f32, f32) {
    let count = physics.frames_per_step.max(1);
    #[allow(clippy::cast_precision_loss)] // A handful of frames.
    let share = 1.0 / count as f32;
    // A span that is no whole step takes its part of a step's slowing.
    let kept = physics.air_factor.powf(span / STEP);
    let (mut speed, mut moved) = (velocity, 0.0);
    for _ in 0..count {
        speed = (speed - physics.gravity * span * share) * kept;
        if swimming {
            speed = super::water::surface_rise(speed * STEP) / STEP;
        }
        moved += speed * share;
    }
    (speed, moved)
}

/// Provisional tuning shared by the offline preview, online falls and path search.
/// Not measured EQ gravity or jump impulse; the terminal speed is the fastest
/// descent the network accepts for a fall. A walk keeps the feet on a floor
/// up to a riser below or above them, the grounded step's own rule.
pub const PROVISIONAL_PHYSICS: VerticalPhysics = VerticalPhysics {
    gravity: 32.0,
    terminal_speed: super::MAX_FALL_SPEED,
    jump_speed: 10.0,
    air_factor: 1.0,
    frames_per_step: 1,
    ground_tolerance: super::MAX_GROUNDED_STEP,
    climb: super::MAX_GROUNDED_STEP,
    edge_climb: None,
    most_rise: None,
    airborne_clear: 0.0,
    steers_in_air: true,
};

/// The length of the programs' movement step, in seconds: a fall's speed
/// changes, and the feet move by it, once a step (R-s).
const STEP: f32 = super::PROGRAM_STEP_SECONDS;

/// Whether the program puts back a move that asked for `delta` and went
/// from `from` to `to`: one that went nowhere (eqgame.exe 0x48b1fe-0x48b235,
/// 0x48b3cd; [0x6485d8]), which stops the body's rise or fall, so one held
/// off its floor gathers no speed to land there with. A move that slides
/// along what it met keeps it, so a wall or the underside of a rim never ends
/// a hop or a jump by its touch alone.
pub(super) fn put_back(from: Vec3, to: Vec3, delta: Vec3) -> bool {
    const NOWHERE: f32 = 1e-6;
    delta.length_squared() >= NOWHERE && to.distance_squared(from) < NOWHERE
}

#[derive(Clone, Copy, Debug)]
pub(super) struct BodyFloor {
    at: Vec3,
    dimensions: (u32, u32),
    value: Option<f32>,
}

/// One bounded local simulation step, using renderer Y-up coordinates.
#[derive(Clone, Copy)]
pub struct MotionStep {
    /// Requested horizontal displacement, already bounded by the caller's speed budget.
    pub horizontal: Vec3,
    /// A new jump press, not a held key.
    pub jump: bool,
    /// Elapsed simulation time; capped at 50 ms rather than catching up after stalls.
    pub seconds: f32,
    /// Character collision height.
    pub height: f32,
}

/// A local airborne-to-ground transition, independent of server damage rules.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landing {
    /// Drop from the highest simulated position, in world units.
    pub fall_distance: f32,
    /// Downward speed at contact, in world units per second, not damage or wire velocity.
    pub impact_speed: f32,
}

/// Ground directly under feet that are below its surface, within the capsule's
/// lift, when there is head room to stand on it. Feet end up there after a
/// server-placed move made with a different feet offset; since the floating
/// capsule never touches that floor, the character would otherwise fall until
/// the capsule rested on the ground, leaving the feet buried in it.
fn buried_floor(world: &CollisionWorld, feet: Vec3, height: f32) -> Option<f32> {
    let floor = world.ground(feet, super::LIFT, 0.0)?;
    (floor > feet.y + 0.001
        && matches!(
            world.sweep(feet, Vec3::Y * (floor - feet.y), height),
            Ok(None)
        ))
    .then_some(floor)
}

/// The floor above the feet, up to `climb` over them, that a step stands
/// them on: the highest under their footprint, met straight down from
/// `climb` up, as the programs' floor sweep from the origin meets it.
fn risen_floor(world: &CollisionWorld, feet: Vec3, climb: f32) -> Option<f32> {
    world
        .support_height(feet, climb, 0.0)
        .filter(|floor| *floor > feet.y + 0.001)
}

/// Whether feet stand on ground the next step finds: under the footprint, or a
/// floor they are buried in.
fn supported(world: &CollisionWorld, feet: Vec3, height: f32) -> bool {
    world.support(feet).is_some() || buried_floor(world, feet, height).is_some()
}

fn valid_step(feet: Vec3, physics: VerticalPhysics, input: &MotionStep) -> bool {
    feet.is_finite()
        && input.horizontal.is_finite()
        && input.height.is_finite()
        && input.height >= 1.0
        && input.seconds.is_finite()
        && input.seconds > 0.0
        && [physics.terminal_speed, physics.jump_speed]
            .iter()
            .all(|v| v.is_finite() && *v > 0.0)
        && physics.gravity.is_finite()
        && physics.gravity >= 0.0
        && physics.air_factor > 0.0
        && physics.air_factor <= 1.0
        && physics.ground_tolerance.is_finite()
        && physics.ground_tolerance >= 0.0
        && physics.climb.is_finite()
        && physics.climb >= 0.0
        && physics
            .edge_climb
            .is_none_or(|edge| edge.is_finite() && edge >= 0.0)
        && physics
            .most_rise
            .is_none_or(|most| most.is_finite() && most >= 0.0)
        && physics.airborne_clear.is_finite()
        && physics.airborne_clear >= 0.0
}

/// A body's motion as the programs step it, one 50 ms step at a time (R-s,
/// both generations): on the ground the walk moves it; in the air each
/// step takes the zone's gravity off its vertical speed, keeps the air
/// factor's share of all its speed, and moves the feet by it, with no
/// steering (Titanium 0x4c0462-0x4c04ba, TAKP R1: no input off the ground).
/// A step that ends with the feet below a floor lands there, at that
/// step's speed. Vertical velocity survives frames with no keyboard input.
#[derive(Clone, Default)]
pub struct AirborneController {
    velocity: f32,
    /// A grounded launch not yet consumed by the host. A ceiling may remove
    /// its upward velocity in the same step without undoing this event.
    jump_started: bool,
    /// Whether the body left the water swimming and its soles are still in
    /// it: the program keeps the swim pose there (0x450022), which its dry
    /// frame reads ([`super::water::surface_rise`]).
    swimming: bool,
    /// The horizontal speed carried in the air, in world units a second:
    /// the walk's at take-off, less the air's share each step.
    drift: Vec3,
    /// Seconds since the last step, under one step.
    clock: f32,
    /// Whether every call is a frame of its own, as the programs' are, and
    /// moves the body down by what that frame takes. A call otherwise only
    /// adds to the clock until a whole step has passed.
    by_frame: bool,
    /// How far the step the last call completed moved the feet up, in world
    /// units; None when that call completed no step.
    rise: Option<f32>,
    peak: Option<f32>,
    landing: Option<Landing>,
    pub(super) body_floor: Option<BodyFloor>,
    body_refusal: Option<super::BodyRoomRefusal>,
    /// How far above the origin the first floor probe after a server's
    /// same-zone placement starts, until a step has used it.
    placed: Option<f32>,
    /// A floor chosen on the first frame of a zone entry. Only the
    /// remaining rise to this floor can outlast that frame.
    arrival: Option<f32>,
    pub(super) grip: Grip,
}

impl AirborneController {
    /// The body of a player on the ground, falling at `velocity` behind a
    /// floor that goes down, for one frame of its own length; `grip` is
    /// the last frame's.
    pub(super) fn on_ground(body_floor: Option<BodyFloor>, velocity: f32, grip: Grip) -> Self {
        Self {
            body_floor,
            velocity,
            grip,
            by_frame: true,
            ..Self::default()
        }
    }

    /// The programs' on-ground test (0x48a2f4): the body does not rise, and
    /// its feet, moved by the speed it falls at, are within the tolerance of
    /// the floor under it.
    pub(super) fn stands(
        &self,
        world: &CollisionWorld,
        feet: Vec3,
        physics: VerticalPhysics,
    ) -> bool {
        let floor = if world.body.coupled().is_some() {
            self.body_floor_at(world, feet).ok().flatten()
        } else {
            let fall = -self.velocity * STEP;
            world.support_height(feet, 0.01, fall + physics.ground_tolerance)
        };
        floor.is_some_and(|floor| self.near(feet, floor, physics))
    }

    /// Whether the body's last step met a ladder.
    #[must_use]
    pub fn on_ladder(&self) -> bool {
        self.grip == Grip::Ladder
    }

    /// Whether a ladder holds the body, so that a fall from here on starts here.
    /// One that only brushes a ladder falls on.
    fn held(&self, physics: VerticalPhysics) -> bool {
        self.grip == Grip::Ladder && -self.velocity * STEP <= physics.ground_tolerance
    }

    fn near(&self, feet: Vec3, floor: f32, physics: VerticalPhysics) -> bool {
        self.velocity <= 0.0 && feet.y + self.velocity * STEP <= floor + physics.ground_tolerance
    }

    /// Adds a call's seconds to the clock. Gives the seconds the body's
    /// height moves by in this call, if it does.
    fn tick(&mut self, seconds: f32) -> Option<f32> {
        if self.by_frame {
            return Some(seconds);
        }
        let dt = seconds.min(STEP);
        let stepped = (self.clock + dt + 1e-6) / STEP >= 1.0;
        self.clock = if stepped {
            (self.clock + dt - STEP).max(0.0)
        } else {
            self.clock + dt
        };
        stepped.then_some(STEP)
    }

    /// A body the server has just placed inside the zone: its first floor
    /// probe starts `probe` above the origin, as the program's same-zone
    /// placement probes (eqgame.exe 0x48ab46-0x48abaf), where a body at
    /// rest probes from the origin itself. A floor found over the feet
    /// stands them on it by the ordinary clamp (0x48b6c5-0x48b7aa).
    #[must_use]
    pub fn placed(probe: f32) -> Self {
        Self {
            placed: (probe.is_finite() && probe > 0.0).then_some(probe),
            ..Self::default()
        }
    }

    /// The last actual body's room refusal, cleared by every new step or reset.
    /// It grants no displacement and does not publish a floor cache.
    #[must_use]
    pub const fn body_refusal(&self) -> Option<super::BodyRoomRefusal> {
        self.body_refusal
    }

    /// Whether the next valid step can launch a jump: from its starting
    /// floor, including the ordinary raised-floor refresh, or from a little
    /// over one. This queries the same start as
    /// [`Self::step`], without changing momentum or emitting an event.
    /// Invalid body or physics inputs return false.
    #[must_use]
    pub fn can_launch(
        &self,
        world: &CollisionWorld,
        feet: Vec3,
        physics: VerticalPhysics,
        height: f32,
    ) -> bool {
        let input = MotionStep {
            horizontal: Vec3::ZERO,
            jump: true,
            seconds: STEP,
            height,
        };
        if !valid_step(feet, physics, &input) || self.velocity > 0.0 {
            return false;
        }
        let (feet, floor) = self.starting_floor(world, feet, physics.climb, height);
        floor.is_some() || self.near_floor(world, feet, physics).is_some()
    }

    /// The floor a body off it is near enough to for a jump. The programs
    /// ask at the launch what they ask of a walk (0x4ac9f3-0x4acb3d,
    /// 0x48a2f4): that the feet, moved by the speed they fall at, come to
    /// within the ground tolerance. They ask it on every frame, after that
    /// frame's gravity (0x4c0391). A step here falls once for several frames,
    /// and a run downhill is over its floor by all the ground fell away since
    /// the last one, so this asks it of the feet and the speed the step ends
    /// with. A floor lower than a walk keeps to never counts, so a long fall
    /// ends on its floor (our limit; the programs have none).
    fn near_floor(
        &self,
        world: &CollisionWorld,
        feet: Vec3,
        physics: VerticalPhysics,
    ) -> Option<f32> {
        if self.velocity > 0.0 {
            return None;
        }
        let (speed, travel) = frames(self.velocity, physics, false, STEP);
        let reach =
            (physics.ground_tolerance - (travel + speed) * STEP).min(super::MAX_GROUNDED_STEP);
        let floor = if world.body.coupled().is_some() {
            self.body_floor_at(world, feet).ok().flatten()
        } else {
            world.support_height(feet, 0.01, reach)
        };
        floor.filter(|floor| feet.y - floor <= reach)
    }

    /// Starts a jump off the floor the body stands on, or off one near
    /// enough under it. A fall under way ends on that floor first, so a jump
    /// never saves the player its harm.
    fn launch(
        &mut self,
        world: &CollisionWorld,
        feet: Vec3,
        stood: Option<f32>,
        physics: VerticalPhysics,
    ) -> bool {
        let Some(floor) = stood.or_else(|| self.near_floor(world, feet, physics)) else {
            return false;
        };
        if self.velocity < 0.0 {
            // The speed this step would have landed at: the coupled body
            // takes the step's gravity first, the other lands without it.
            let speed = if world.body.coupled().is_some() {
                frames(self.velocity, physics, false, STEP).0
            } else {
                self.velocity
            };
            self.finish_landing(floor, (-speed).min(physics.terminal_speed));
        }
        self.velocity = physics.jump_speed;
        self.grip = Grip::Nothing;
        self.jump_started = true;
        true
    }

    /// Takes the latest unconsumed grounded jump launch. A clipped arc still
    /// launched; this reports local simulation, never a server acknowledgment.
    pub fn take_jump(&mut self) -> bool {
        std::mem::take(&mut self.jump_started)
    }

    /// Whether the body's own next whole step, with nothing asked of it,
    /// would leave it where it is, within the reach that step itself takes
    /// for standing: it stands on the floor the step finds, or it has no
    /// room or no way to go. The program runs that step on every dry tick
    /// at rest: gravity always applies, and only the clamp onto the floor
    /// stands the feet (eqgame.exe 0x4c0391, 0x48b6c5). Its on-ground test,
    /// up to 0.501 over a floor, chooses the coefficients and holds nothing
    /// up (0x48a2f4). That the Mac-era program (0x50ba07) does the same is
    /// inferred. The floor is asked of the world as it is now: the one the
    /// last step kept may have gone since, as an opened door's or a ship's
    /// deck does. `water` is for a session that can go on into water, as
    /// [`Self::step_into_water`] is.
    #[must_use]
    pub fn at_rest(
        &self,
        world: &CollisionWorld,
        feet: Vec3,
        physics: VerticalPhysics,
        height: f32,
        water: bool,
    ) -> bool {
        if self.velocity != 0.0 || self.arrival.is_some() {
            return false;
        }
        let still = MotionStep {
            horizontal: Vec3::ZERO,
            jump: false,
            seconds: STEP,
            height,
        };
        let mut trial = self.clone();
        trial.body_floor = None;
        let next = if water {
            trial.step_into_water(world, feet, physics, still)
        } else {
            trial.step(world, feet, physics, still)
        };
        trial.velocity == 0.0 && next.distance(feet) <= super::SUPPORT_DOWN
    }

    fn starting_floor(
        &self,
        world: &CollisionWorld,
        feet: Vec3,
        climb: f32,
        height: f32,
    ) -> (Vec3, Option<f32>) {
        if world.body.coupled().is_some() {
            let floor = self
                .body_floor_at(world, feet)
                .ok()
                .flatten()
                .filter(|floor| feet.y - floor <= super::SUPPORT_DOWN);
            return (feet, floor);
        }
        let feet =
            match risen_floor(world, feet, climb).or_else(|| buried_floor(world, feet, height)) {
                Some(floor) if self.velocity <= 0.0 => Vec3::new(feet.x, floor, feet.z),
                _ => feet,
            };
        (feet, world.support(feet))
    }

    /// Instantaneous upward-positive velocity; not an EQ wire velocity.
    #[must_use]
    pub const fn velocity(&self) -> f32 {
        self.velocity
    }

    /// Seconds since the last whole step's vertical move, under one step.
    #[must_use]
    pub const fn since_step(&self) -> f32 {
        self.clock
    }

    /// How far the step the last call completed moved the feet up, in world
    /// units, after the call's move across: the rise or fall the step took in
    /// one piece, [`Self::since_step`] seconds before the call's end. None
    /// when the call completed no step. For drawing only: the feet returned
    /// already hold it.
    #[must_use]
    pub const fn step_rise(&self) -> Option<f32> {
        self.rise
    }

    /// The highest the feet have been since they left the ground; None
    /// while they stand on it.
    #[must_use]
    pub const fn peak(&self) -> Option<f32> {
        self.peak
    }

    /// The horizontal speed carried in the air, in world units a second.
    #[must_use]
    pub const fn drift(&self) -> Vec3 {
        self.drift
    }

    /// Bounds carry into the existing fall mode after a grounded diagonal.
    pub fn limit_drift(&mut self, speed: f32) {
        if speed.is_finite() && speed >= 0.0 {
            self.drift = self.drift.clamp_length_max(speed);
        }
    }

    /// Carries a body leaving water on as a fall: its vertical velocity and
    /// horizontal drift, in world units a second, as the program's dry step
    /// takes the wet velocity on with no input (0x4bfe0f; read R33). The
    /// fall starts at `feet_height`, so a landing counts from its peak.
    pub fn carry_from_water(&mut self, vertical: f32, drift: Vec3, feet_height: f32) {
        if vertical.is_finite() && drift.is_finite() && feet_height.is_finite() {
            self.velocity = vertical;
            self.drift = Vec3::new(drift.x, 0.0, drift.z);
            self.clock = 0.0;
            self.peak = Some(feet_height);
            self.landing = None;
            self.jump_started = false;
            self.swimming = true;
        }
    }

    /// The existing full water-exit conversion with the actual surface
    /// dry-span history. This applies no update or travel. Old exit callers
    /// keep their unchanged conversion; surface ownership supplies the
    /// highest original-owner feet point since its last wet frame.
    pub fn carry_surface_exit(&mut self, vertical: f32, drift: Vec3, feet_height: f32, peak: f32) {
        if peak.is_finite() && vertical.is_finite() && drift.is_finite() && feet_height.is_finite()
        {
            self.carry_from_water(vertical, drift, feet_height);
            self.peak = Some(peak.max(feet_height));
        }
    }

    /// Resets momentum after a correction, teleport, or a new admission.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Takes the latest unconsumed landing; standing frames never repeat it.
    pub fn take_landing(&mut self) -> Option<Landing> {
        self.landing.take()
    }

    fn finish_landing(&mut self, floor: f32, impact_speed: f32) {
        if let Some(peak) = self.peak.take() {
            self.landing = Some(Landing {
                fall_distance: (peak - floor).max(0.0),
                impact_speed,
            });
        }
        self.velocity = 0.0;
    }

    /// The pad's first-step cached-floor snap uses the existing landing
    /// observation before clearing vertical speed and fall start. This does
    /// not broaden the ordinary floor/climb path (read6.654).
    pub(super) fn pad_floor(&mut self, floor: f32) {
        self.finish_landing(floor, (-self.velocity).max(0.0));
    }

    /// Ends a fall the water and lava guard stopped short of them. It lands
    /// on nothing, so it leaves no landing: one in water or lava would do
    /// no harm ([`CollisionWorld::landing_damage`]).
    fn hold(&mut self) {
        self.peak = None;
        self.velocity = 0.0;
    }

    /// Advances horizontal collision and vertical flight, clipping against floors and ceilings.
    /// Invalid inputs preserve position and momentum; no network packets are generated.
    ///
    /// Each call adds its seconds to the step clock; the vertical motion
    /// moves once for each whole step, so a call shorter than a step may
    /// move only across. The programs' on-ground test is made where the
    /// feet stand before the move. The legacy split-axis fallback suppresses
    /// gravity inside its ground tolerance (0x48a2f4 / 0x50ba07). The supported
    /// combined body path keeps gravity until the previous cached floor clamps
    /// the proposed position (Titanium 0x4c0391 / 0x48b78f).
    pub fn step(
        &mut self,
        world: &CollisionWorld,
        feet: Vec3,
        physics: VerticalPhysics,
        input: MotionStep,
    ) -> Vec3 {
        self.step_with_guard(world, feet, physics, input, LiquidGuard::All)
    }

    /// Ground and air motion for a session that can transition into water.
    /// The caller stops the ordinary motion at water entry and resets the fall.
    pub fn step_into_water(
        &mut self,
        world: &CollisionWorld,
        feet: Vec3,
        physics: VerticalPhysics,
        input: MotionStep,
    ) -> Vec3 {
        self.step_with_guard(world, feet, physics, input, LiquidGuard::Lava)
    }

    fn step_with_guard(
        &mut self,
        world: &CollisionWorld,
        feet: Vec3,
        physics: VerticalPhysics,
        input: MotionStep,
        liquids: LiquidGuard,
    ) -> Vec3 {
        self.rise = None;
        self.body_refusal = None;
        if !valid_step(feet, physics, &input) {
            return feet;
        }
        self.swimming &= !input.jump && world.in_liquid(feet);
        if world.body.coupled().is_some() {
            return self.body_step(world, feet, physics, input, liquids);
        }
        let dt = input.seconds.min(STEP);
        // The programs' floor sweep starts at the origin, the stand height
        // above the feet, and takes the first surface it meets, so feet a
        // server's move left under a floor within the body's reach stand on
        // it at once (6.344, R-s); deeper, it starts under the floor, meets
        // nothing and the body falls.
        let start = feet;
        let (feet, floor) = self.starting_floor(world, feet, physics.climb, input.height);
        // That one sweep is the whole step's rise: a step that stands up
        // walks on only by the reach the lift left it, so it never rises
        // more than its climb from where it started. Its move goes as far
        // up as that allows (inferred, checklist 6.366: the program's
        // horizontal sphere against the face is unread).
        let climb = (physics.reach() - (feet.y - start.y)).max(0.0);
        let grounded = self.velocity <= 0.0 && floor.is_some();
        if grounded {
            self.finish_landing(floor.unwrap_or(feet.y), -self.velocity);
            self.velocity = 0.0;
        }
        let stood = floor.filter(|_| grounded);
        let launches = input.jump && self.launch(world, feet, stood, physics);
        // A body in the air whose feet this step's speed would carry to
        // within the tolerance of a floor counts as on the ground: it takes
        // no gravity, and the walk moves it.
        let alighting = !grounded && self.stands(world, feet, physics);
        let on_ground = grounded || alighting || launches;
        let span = self.tick(input.seconds);
        let stepped = span.is_some();
        // This body probes from its origin, so a placement asks only for
        // its first whole step.
        if stepped {
            self.placed = None;
        }
        let horizontal = if on_ground || physics.steers_in_air {
            self.drift = input.horizontal / dt;
            input.horizontal
        } else {
            if stepped {
                self.drift *= physics
                    .air_factor
                    .powi(i32::try_from(physics.frames_per_step.max(1)).unwrap_or(1));
            }
            self.drift * dt
        };
        let support = if grounded && !input.jump {
            Support::Optional {
                drop: physics.ground_tolerance,
                climb,
            }
        } else {
            Support::Airborne {
                clear: physics.airborne_clear,
            }
        };
        if liquids == LiquidGuard::Lava && world.in_swimmable_water(feet, input.height) {
            return feet;
        }
        let position = world.walk_with_guard(feet, horizontal, input.height, support, liquids);
        if liquids == LiquidGuard::Lava && world.in_swimmable_water(position, input.height) {
            return position;
        }
        // A move in the air that passed over an edge stands on its top, as
        // the program's floor refresh finds it and its put-back stops the
        // body, rising or not (R42): the landing takes the speed it came at.
        let lifted = !on_ground && position.y > feet.y + 0.001;
        if (self.velocity <= 0.0 || lifted)
            && let Some(floor) = world.support(position)
        {
            self.finish_landing(floor, (-self.velocity).max(0.0));
            return Vec3::new(position.x, floor, position.z);
        }
        // A lift whose walk went on past the top keeps no upward speed, so
        // an edge never boosts a jump (inferred, 6.484).
        if lifted {
            self.velocity = self.velocity.min(0.0);
        }
        self.peak = Some(self.peak.unwrap_or(feet.y).max(position.y));
        let Some(span) = span else {
            return position;
        };
        let end = self.vertical(
            world,
            position,
            (physics, span),
            &input,
            liquids,
            (on_ground && !launches, alighting),
        );
        self.rise = Some(end.y - position.y);
        end
    }

    /// Whether the body still has a rise to finish from its zone entry.
    #[must_use]
    pub const fn arriving(&self) -> bool {
        self.arrival.is_some()
    }

    fn body_floor_at(
        &self,
        world: &CollisionWorld,
        feet: Vec3,
    ) -> Result<Option<f32>, parry3d::query::Unsupported> {
        let body = world.body.sphere().ok_or(parry3d::query::Unsupported)?;
        let dimensions = (body.radius().to_bits(), body.origin_height().to_bits());
        if let Some(cache) = self
            .body_floor
            .filter(|cache| cache.at == feet && cache.dimensions == dimensions)
        {
            return Ok(world.body_support(feet, cache.value));
        }
        // eqgame.exe 0x478512-0x478553: cold actor initialization at unlifted P.
        // [I] Other placement offsets/cache-counter optimizations stay separate.
        let solid = world.floor_with_room(feet, self.placed.unwrap_or(0.0))?;
        Ok(world.body_support(feet, solid))
    }

    // Keep the existing clock/velocity owner. Physics consumes its previous
    // floor before one full three-dimensional body query refreshes the cache.
    fn body_step(
        &mut self,
        world: &CollisionWorld,
        feet: Vec3,
        physics: VerticalPhysics,
        input: MotionStep,
        liquids: LiquidGuard,
    ) -> Vec3 {
        let arrival = self.arrival.take().filter(|y| *y > feet.y);
        let Ok(floor) = self.body_floor_at(world, feet) else {
            return feet;
        };
        let floor = arrival.or(floor);
        let dt = input.seconds.min(STEP);
        let guarded = !world.inside_guarded_liquid(feet, input.height, liquids);
        let grounded = self.velocity <= 0.0
            && floor.is_some_and(|floor| feet.y - floor <= super::SUPPORT_DOWN);
        // eqgame.exe 0x4c0462-0x4c04ba classifies the near-floor state;
        // 0x4c0993-0x4c09b4 still integrates descent before 0x48b78f-0x48b7a0
        // clears it at the floor clamp. Classification alone is not landing.
        let stood = floor.filter(|_| grounded);
        let launches = input.jump && self.launch(world, feet, stood, physics);
        // eqgame.exe 0x48a2f4-0x48a323. Existing installed tolerance/units.
        let alighting = !grounded && floor.is_some_and(|floor| self.near(feet, floor, physics));
        let on_ground = grounded || alighting || launches || self.grip == Grip::Ladder;
        let physics = self.grip.physics(physics);
        let span = self.tick(input.seconds);
        let stepped = span.is_some();
        let horizontal = if on_ground || physics.steers_in_air {
            self.drift = input.horizontal / dt;
            input.horizontal
        } else {
            if stepped {
                self.drift *= physics
                    .air_factor
                    .powi(i32::try_from(physics.frames_per_step.max(1)).unwrap_or(1));
            }
            self.drift * dt
        };
        if liquids == LiquidGuard::Lava && world.in_swimmable_water(feet, input.height) {
            return feet;
        }
        let mut vertical = 0.0;
        if let Some(span) = span {
            // eqgame.exe 0x4c0391-0x4c03a1 applies gravity independently of
            // the near-floor classification at 0x4c0464. Keep this host's
            // support/steering predicates, but do not let them cancel gravity
            // before the cached-floor clamp actually owns a landing.
            let (velocity, travel) = frames(self.velocity, physics, self.swimming, span);
            self.velocity = velocity.max(-physics.terminal_speed);
            vertical = travel.max(-physics.terminal_speed) * span;
        }
        let impact = (-self.velocity).max(0.0);
        let mut proposal = feet + horizontal + Vec3::Y * vertical;
        // eqgame.exe 0x4c0acb ->0x48b6c5. Clamp from the PREVIOUS cache;
        // include that displacement in the body segment from its original start.
        let landing = floor.filter(|floor| proposal.y < *floor);
        // A floor further over the feet than the session lets one step rise is
        // climbed that far at a time: the next step's refreshed floor carries
        // the rest.
        let most = physics.most_rise.unwrap_or(f32::INFINITY);
        let rising = landing.filter(|floor| *floor - feet.y > most);
        if let Some(floor) = landing {
            proposal.y = if rising.is_some() {
                // Just inside it, so rounding never passes the guard.
                feet.y + (most - 0.001).max(0.0)
            } else {
                floor
            };
        }
        // The clamp ends a fall, or a rise the ground outran. A jump that has
        // only just left the ground has not risen yet: part of a step carries
        // no rise, and the ground of a slope is over the feet all the same.
        // The program's first frame after a launch already rises.
        let landing = landing.filter(|_| stepped || self.velocity <= 0.0);
        if landing.is_some() {
            self.velocity = 0.0;
        }
        let Ok(moved) = world.body_move(
            feet,
            proposal - feet,
            input.height,
            Support::Airborne { clear: 0.0 },
            liquids,
            guarded,
        ) else {
            world.observe_liquid_stop();
            self.hold();
            return feet;
        };
        if moved.refused {
            self.body_refusal = moved.headroom;
            self.velocity = 0.0;
            return feet;
        }
        let position = moved.position;
        // A refused rise cannot leave the body waiting under an obstacle.
        if position.y > feet.y && rising.is_some() {
            self.arrival = arrival;
        }
        if proposal != feet {
            self.grip = Grip::on(moved.ladder);
        }
        // The placement's probe is spent once a whole step has moved by it:
        // a shorter frame applies no gravity yet, so the body still owes
        // its descent.
        if stepped {
            self.placed = None;
        }
        self.rise = stepped.then_some(position.y - feet.y);
        if moved.refreshed
            && let Some(body) = world.body.sphere()
        {
            self.body_floor = Some(BodyFloor {
                at: position,
                dimensions: (body.radius().to_bits(), body.origin_height().to_bits()),
                value: moved.floor,
            });
        }
        // A part of a step carries no rise yet, so standing still against a
        // wall says nothing about it.
        if stepped && put_back(feet, position, proposal - feet) {
            self.velocity = 0.0;
        }
        if let Some(floor) = landing.filter(|_| rising.is_none()) {
            self.finish_landing(floor, impact);
        } else if self.held(physics) {
            self.peak = None;
        } else if rising.is_none() && (!grounded || input.jump) {
            self.peak = Some(self.peak.unwrap_or(feet.y).max(feet.y).max(position.y));
        }
        position
    }

    /// A whole step's vertical move from `position`, where the call's move
    /// across left the feet: gravity and the air's share for a body off the
    /// ground, then the fall or rise swept against floors and ceilings.
    fn vertical(
        &mut self,
        world: &CollisionWorld,
        position: Vec3,
        (physics, span): (VerticalPhysics, f32),
        input: &MotionStep,
        liquids: LiquidGuard,
        (on_ground, alighting): (bool, bool),
    ) -> Vec3 {
        let mut moved = self.velocity;
        if !on_ground {
            let (velocity, travel) = frames(self.velocity, physics, self.swimming, span);
            self.velocity = velocity.max(-physics.terminal_speed);
            moved = travel.max(-physics.terminal_speed);
        }
        let speed = self.velocity;
        let distance = moved * span;
        let mut target = position + Vec3::Y * distance;
        let mut landed = false;
        // A step on the ground stands the feet on the floor it found; the
        // programs' land a step later at the same speed, and a body at rest
        // there would hover.
        let reach = if alighting {
            -distance + physics.ground_tolerance
        } else {
            -distance
        };
        if distance <= 0.0
            && let Some(floor) = world.support_height(position, 0.01, reach + 0.05)
            && (alighting || target.y <= floor)
        {
            target.y = floor;
            landed = true;
        }
        // A fall that comes down lower than it was judged stops short of
        // water and lava.
        let held = if distance < 0.0 {
            world.held(position, target, input.height, liquids)
        } else {
            None
        };
        if held.is_some() {
            world.observe_liquid_stop();
        }
        let target = held.unwrap_or(target);
        let distance = target.y - position.y;
        if distance.abs() < 0.000_001 {
            if held.is_some() {
                self.hold();
            } else if landed {
                self.finish_landing(target.y, -speed);
            }
            return position;
        }
        match world.fall_sweep(position, distance, input.height) {
            Ok(None) if held.is_some() => {
                self.hold();
                target
            }
            Ok(None) => {
                if liquids == LiquidGuard::Lava
                    && let Some(entry) = world.water_entry(position, target, input.height)
                {
                    return entry;
                }
                self.peak = self.peak.map(|peak| peak.max(target.y));
                if landed {
                    // The program lands at the speed of the step that ended
                    // below the floor (0x48b6c5 / 0x4b479e).
                    self.finish_landing(target.y, -speed);
                }
                target
            }
            Ok(Some(hit)) => self.blocked(
                world,
                position,
                distance,
                &hit,
                speed,
                input.height,
                liquids,
            ),
            Err(_) => position,
        }
    }

    /// Ends a vertical move that met something: rests on it, or keeps falling
    /// along it when no floor is under the feet (the edge of a step the feet
    /// came down beside) instead of hanging there. A face at any angle under
    /// the feet is floor ([`CollisionWorld::ground`]), so nothing slides down
    /// a slope.
    /// A slide that would carry the feet into lava or the head under water
    /// stops short of it, and the fall is held where it stops.
    #[allow(clippy::too_many_arguments)]
    fn blocked(
        &mut self,
        world: &CollisionWorld,
        position: Vec3,
        distance: f32,
        hit: &parry3d::query::ShapeCastHit,
        end: f32,
        height: f32,
        liquids: LiquidGuard,
    ) -> Vec3 {
        let fraction = (hit.time_of_impact - 0.005 / distance.abs()).clamp(0.0, 1.0);
        let contact = position + Vec3::Y * distance * fraction;
        if liquids == LiquidGuard::Lava
            && let Some(entry) = world.water_entry(position, contact, height)
        {
            return entry;
        }
        self.peak = self.peak.map(|peak| peak.max(contact.y));
        // The obstacle's surface normal (the hit's is the capsule's own).
        let surface = -Vec3::new(hit.normal1.x, hit.normal1.y, hit.normal1.z);
        let rest = Vec3::Y * distance * (1.0 - fraction);
        let slide = rest - surface * rest.dot(surface);
        let resting = distance >= 0.0
            || surface.y <= 0.0
            || slide.length_squared() <= 1e-8
            || supported(world, contact, height);
        // A slide stops short of deep water and lava, as a step does.
        let (slide, held) = if resting {
            (Vec3::ZERO, false)
        } else {
            let fraction = world.dry_fraction(contact, slide, height, liquids);
            (slide * fraction, fraction < 1.0)
        };
        if slide.length_squared() <= 1e-8 {
            if held {
                self.hold();
            } else {
                self.velocity = 0.0;
            }
            return contact;
        }
        self.velocity = end;
        let end = match world.sweep(contact, slide, height) {
            Ok(None) => contact + slide,
            Ok(Some(block)) => {
                contact + slide * (block.time_of_impact - 0.005 / slide.length()).clamp(0.0, 1.0)
            }
            Err(_) => contact,
        };
        if liquids == LiquidGuard::Lava {
            world.water_entry(contact, end, height).unwrap_or(end)
        } else {
            end
        }
    }
}

#[cfg(test)]
mod tests;
