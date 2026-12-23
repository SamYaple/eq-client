//! Ordinary dry velocity belongs to observed frames, never to a future sample.
use super::{
    AirborneController, CollisionWorld, Liquid, MAX_GROUNDED_STEP, MotionStep,
    PROGRAM_STEP_SECONDS, SUPPORT_OFFSETS, VerticalPhysics, ladder::Grip, liquids::SOLES,
};
use glam::{DVec3, Vec3};
use std::time::Duration;

pub(super) const DRAG: f32 = 0.625;
const OWN_CLEAR: f32 = 0.01;

/// Where the held movement keys push the player.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Push {
    /// The velocity it leads to when it is held.
    steady: Vec3,
    /// Whether a part of it is forward or back.
    lengthwise: bool,
}

impl Push {
    /// No movement key is held.
    pub const NONE: Self = Self {
        steady: Vec3::ZERO,
        lengthwise: false,
    };

    /// Forward or back, with a sidestep or without: held, it leads to this
    /// velocity.
    #[must_use]
    pub fn lengthwise(steady: Vec3) -> Self {
        Self {
            steady: steady.with_y(0.0),
            lengthwise: true,
        }
    }

    /// A sidestep alone.
    #[must_use]
    pub fn sideways(steady: Vec3) -> Self {
        Self {
            steady: steady.with_y(0.0),
            lengthwise: false,
        }
    }
}

/// Locally owned ordinary dry position and horizontal velocity.
///
/// The Titanium read (6.670/253) supplies the per-frame drag/input recurrence,
/// the own-velocity clear and the 150 ms frame cap. The host uses its existing
/// precise frame clock rather than emulating a whole-millisecond OS clock.
/// This choice must be compared separately with the native whole-ms reference.
/// Construction, stepping and a drawn pose establish no movement admission.
#[derive(Clone, Copy, Debug)]
pub struct GroundMotion {
    // Retain sub-coordinate rounding in clear travel. Every collision query and
    // drawn/network position still uses the same f32 scene coordinates.
    position: DVec3,
    velocity: Vec3,
    /// How fast the feet come down behind a floor that falls away, in scene
    /// units a second, never up. The program adds gravity to a walk on every
    /// frame and only the floor stops it (eqgame.exe 0x4c0391, 0x48b6c5).
    fall: f32,
    body_floor: Option<super::airborne::BodyFloor>,
    grip: Grip,
}

impl GroundMotion {
    /// Begins at an observed, stationary placement. The first step still has
    /// to establish its dry, static, grounded support from the real collision owner.
    #[must_use]
    pub fn new(feet: Vec3) -> Option<Self> {
        feet.is_finite().then_some(Self {
            position: feet.as_dvec3(),
            velocity: Vec3::ZERO,
            fall: 0.0,
            body_floor: None,
            grip: Grip::default(),
        })
    }

    /// The same body, going this fast across the ground. A player who was
    /// moved by another physics comes to the ground frames with the speed
    /// they have. None where the speed is no number.
    #[must_use]
    pub fn going(self, velocity: Vec3) -> Option<Self> {
        velocity.is_finite().then_some(Self {
            velocity: velocity.with_y(0.0),
            ..self
        })
    }

    /// Latest collision-resolved feet, in the scene's render coordinates.
    #[must_use]
    pub fn feet(self) -> Vec3 {
        self.position.as_vec3()
    }

    /// Current owned horizontal velocity, in scene units per second.
    #[must_use]
    pub const fn velocity(self) -> Vec3 {
        self.velocity
    }

    /// One actual frame's input and geometry, on a disposable copy.
    ///
    /// `push` is the genuinely observed input; a zero displacement never
    /// implies release. The velocity remains owned state when collision stops
    /// a position; it is not rebuilt from interval travel. No native
    /// stationary-delta inference is added.
    ///
    /// None changes nothing. Liquid, moving support, an unsupported edge or
    /// an invalid body/control keeps the existing ordinary movement path.
    #[must_use]
    pub fn frame(
        self,
        world: &CollisionWorld,
        height: f32,
        push: Push,
        elapsed: Duration,
    ) -> Option<Self> {
        self.frame_using(world, height, push, elapsed, None, true)
    }

    /// Uses the same grounded body physics as the ordinary walking controller.
    /// A body the program no longer counts as on the ground (0x48a2f4)
    /// declines: it falls by the ordinary controller.
    #[must_use]
    pub fn frame_with_physics(
        self,
        world: &CollisionWorld,
        height: f32,
        push: Push,
        elapsed: Duration,
        physics: VerticalPhysics,
    ) -> Option<Self> {
        self.frame_using(world, height, push, elapsed, Some(physics), true)
    }

    /// The ordinary grounded collision step after a static-ground handover.
    ///
    /// This preserves this frame's existing velocity recurrence and consumes
    /// its elapsed time once, but establishes no native/static-ground proof.
    /// The caller must obtain genuine carrier support and submit the resulting
    /// observation through the existing ordinary movement guard.
    #[must_use]
    pub fn ordinary_frame_with_physics(
        self,
        world: &CollisionWorld,
        height: f32,
        push: Push,
        elapsed: Duration,
        physics: VerticalPhysics,
    ) -> Option<Self> {
        self.frame_using(world, height, push, elapsed, Some(physics), false)
    }

    fn land_step(
        self,
        world: &CollisionWorld,
        physics: Option<VerticalPhysics>,
        step: MotionStep,
    ) -> Option<(Vec3, Self)> {
        let feet = self.feet();
        let Some(physics) = physics else {
            let landed = world.step(feet, step.horizontal, step.height);
            world.support(landed)?;
            return Some((landed, Self { fall: 0.0, ..self }));
        };
        let mut airborne = self.airborne();
        let landed = airborne.step(world, feet, physics, step);
        // A refusal hands back the unconsumed trial so the persistent ordinary
        // controller exposes the actual candidate to automatic posture.
        if airborne.body_refusal().is_some() || !airborne.stands(world, landed, physics) {
            return None;
        }
        let after = Self {
            fall: airborne.velocity(),
            body_floor: airborne.body_floor,
            grip: airborne.grip,
            ..self
        };
        Some((landed, after))
    }

    fn airborne(self) -> AirborneController {
        AirborneController::on_ground(self.body_floor, self.fall, self.grip)
    }

    fn frame_using(
        self,
        world: &CollisionWorld,
        height: f32,
        push: Push,
        elapsed: Duration,
        physics: Option<VerticalPhysics>,
        static_ground: bool,
    ) -> Option<Self> {
        let climb = physics.map_or(MAX_GROUNDED_STEP, |physics| physics.reach());
        if !climb.is_finite() || climb <= 0.0 {
            return None;
        }
        let feet = self.feet();
        if !push.steady.is_finite()
            || !height.is_finite()
            || height < 1.0
            || !physics.map_or_else(
                || world.support(feet).is_some(),
                |physics| self.airborne().stands(world, feet, physics),
            )
            || world.liquid_support
            || world.meets_liquid(feet, height)
            || static_ground && !world.plain_ground(feet, height, climb)
        {
            return None;
        }
        // The program keeps this much of its velocity each frame and adds the
        // input; the granted steady speeds say what is added.
        let mut velocity = self.velocity * DRAG + push.steady * (1.0 - DRAG);
        // With no forward input it drops the last of either part, a sidestep's
        // drift along the way it faces included (0x4bfe0f).
        if !push.lengthwise {
            for component in [&mut velocity.x, &mut velocity.z] {
                if (*component * PROGRAM_STEP_SECONDS).abs() <= OWN_CLEAR {
                    *component = 0.0;
                }
            }
        }
        // A body with nothing to do stays where it is, by the ordinary path's
        // own test. Where faces meet on a slope the floor found from one frame
        // to the next differs by a hair, and each change was told to the server.
        if push == Push::NONE
            && velocity == Vec3::ZERO
            && self.fall == 0.0
            && world.body_probe().is_some()
            && physics.is_some_and(|physics| {
                AirborneController::default().at_rest(world, feet, physics, height, false)
            })
        {
            return Some(Self {
                velocity,
                body_floor: None,
                ..self
            });
        }
        let seconds = elapsed.min(super::FRAME_CAP).as_secs_f32();
        let proposed = self.position + (velocity * seconds).as_dvec3();
        let target = proposed.as_vec3();
        // Keep the ordinary water-entry handback: a grounded sweep can stop
        // at a dry prefix, which must not strand this owner at the shoreline.
        if world.crosses_liquid(feet, target, height) {
            return None;
        }
        // The existing ordinary sweep is the collision owner. Its diagnostic
        // first-contact query is deliberately not used as movement evidence.
        let (landed, after) = self.land_step(
            world,
            physics,
            MotionStep {
                horizontal: target - feet,
                jump: false,
                seconds,
                height,
            },
        )?;
        let landed = no_further(feet, target, landed);
        // Only a stationary, genuinely dry body can anchor its resolved height
        // to the static face. Re-query support every frame, including real
        // height changes and handovers to the ordinary carrier owner.
        let landed = if world.body_probe().is_none()
            && static_ground
            && push == Push::NONE
            && velocity == Vec3::ZERO
            && seconds > 0.
        {
            landed.with_y(world.resting_support(landed)?)
        } else {
            landed
        };
        if static_ground && !world.plain_ground(landed, height, climb)
            || world.crosses_liquid(feet, landed, height)
        {
            return None;
        }
        let position = if (landed.x, landed.z) == (target.x, target.z) {
            DVec3::new(proposed.x, f64::from(landed.y), proposed.z)
        } else {
            landed.as_dvec3()
        };
        Some(Self {
            position,
            velocity,
            ..after
        })
    }
}

/// Where a frame's step ends that asked to go `from` here `to` there and was
/// put at `moved`. A wall the body overlaps pushes it off on top of its own
/// step (EQGraphicsDX9.dll 0x1018f80d). No frame goes further across than its
/// speed, which is as far as the session lets it go: the rest of the push is
/// left to the next frames.
pub(super) fn no_further(from: Vec3, to: Vec3, moved: Vec3) -> Vec3 {
    let most = (to - from).with_y(0.0).length();
    let across = (moved - from).with_y(0.0);
    if across.length() > most {
        (from + across.clamp_length_max(most)).with_y(moved.y)
    } else {
        moved
    }
}

impl CollisionWorld {
    fn resting_support(&self, feet: Vec3) -> Option<f32> {
        self.footprint_support(feet, |point| {
            self.solid_ground_using(
                point,
                super::SUPPORT_UP,
                super::SUPPORT_DOWN,
                super::Surface::resting_floor,
            )
        })
    }

    /// A received carrier floor met by the native frame's conservative
    /// static-ground lookahead, using the exact same geometry and footprint.
    /// This can select ordinary physics before the feet stand over the deck;
    /// it is not a standing link or permission to name carrier wire support.
    #[must_use]
    pub fn ground_frame_carrier(&self, feet: Vec3, climb: f32) -> Option<u16> {
        if !climb.is_finite() || climb <= 0. {
            return None;
        }
        SUPPORT_OFFSETS.into_iter().find_map(|(x, z)| {
            self.ground_spawn(
                feet + Vec3::new(x, 0., z),
                climb,
                climb.max(MAX_GROUNDED_STEP),
            )
        })
    }

    /// Positive footprint evidence from this same geometry; virtual liquid
    /// floors and transient door/carrier coordinates never qualify it.
    fn plain_ground(&self, feet: Vec3, height: f32, climb: f32) -> bool {
        if self.liquid_support || self.meets_liquid(feet, height) {
            return false;
        }
        // A footprint can straddle the low tread while the body has climbed
        // onto the high one. This search is evidence only, not a drop budget.
        let spread = climb.max(MAX_GROUNDED_STEP);
        let mut low = f32::INFINITY;
        let mut high = f32::NEG_INFINITY;
        for (x, z) in SUPPORT_OFFSETS {
            let point = feet + Vec3::new(x, 0., z);
            let Some(floor) = self.solid_ground(point, climb, spread) else {
                return false;
            };
            if self.ground_door(point, climb, spread).is_some()
                || self.ground_spawn(point, climb, spread).is_some()
            {
                return false;
            }
            low = low.min(floor);
            high = high.max(floor);
        }
        // Use the ordinary walk's existing rise/drop budget for the footprint,
        // not a flatness test. The caller separately requires actual narrow
        // support at the starting and resolved feet: this wider lookahead can
        // never acquire an airborne body. world.step still owns every move.
        high - low <= spread
    }

    /// Whether a body with its feet here has water or lava at its soles, its
    /// middle or its head. A zone that marks none is dry. So is a point in no
    /// region: the space inside a solid has none, and a step up a stair passes
    /// through the corner of the tread.
    fn meets_liquid(&self, feet: Vec3, height: f32) -> bool {
        self.body_heights(height)
            .into_iter()
            .any(|rise| self.liquid_at(feet + rise).is_some())
    }

    /// Whether that body meets water or lava anywhere on the straight way
    /// between two places, their ends included.
    fn crosses_liquid(&self, from: Vec3, to: Vec3, height: f32) -> bool {
        self.meets_liquid(to, height)
            || from != to
                && self.liquids.as_ref().is_some_and(|liquids| {
                    self.body_heights(height).into_iter().any(|rise| {
                        [Liquid::Water, Liquid::Lava]
                            .into_iter()
                            .any(|liquid| liquids.passes_through(from + rise, to + rise, liquid))
                    })
                })
    }

    fn body_heights(&self, height: f32) -> [Vec3; 3] {
        [Vec3::Y * SOLES, self.swim_probe(height), Vec3::Y * height]
    }
}

#[cfg(test)]
#[path = "ground_tests.rs"]
mod tests;
