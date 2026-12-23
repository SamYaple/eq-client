//! The input system's ninth phase: the surface run's plan, the wet step
//! of a swimmer, and the speed following and melee positioning leave.

use super::aim::Aim;
use super::choice::Why;
use super::enter::Entered;
use super::frames::{held, owned};
use super::lead::Led;
use super::place::{Carry, Placed};
use super::ready::Ready;
use super::{
    Act, Before, Capability, Controls, Fix, InputReads, InputWrites, Instant, MotionInput,
    MovementMode, PROGRAM_TICK_SECONDS, SURFACE_HOP_INTERVAL, SurfaceRollback, Vec2, Vec3,
    WATER_JUMP, debug, owned_swim, stroke_pitch, swim_speed, swim_stroke, wet_stroke_rate,
};
use eq_client_core::movement::physics::{Physics, State, States};
use eq_client_core::movement::water::{
    SURFACE_HOP_PUSH, SURFACE_HOP_RISE, WetCoefficients, WetInput,
};
use eq_client_core::movement::{SurfaceDecline, SurfacePlan, SwimCalibration};

/// What the water made of a sample.
pub(crate) struct Swum {
    /// The water's state before the surface run's plan, as a rollback
    /// restores it.
    pub rollback: SurfaceRollback,
    /// The surface run's plan for this sample, where it has one.
    pub surface_plan: Option<SurfacePlan>,
    /// Why the surface run has no plan, where it was not tried.
    pub surface_against: Option<Why>,
    /// The travel the wet step gives, before collision.
    pub wet_travel: Option<Vec3>,
    /// The seconds that travel takes: the sample's, or fewer where the
    /// origin leaves the water on the way.
    pub wet_seconds: f32,
    /// The swim owner's view of the stroke.
    pub swim_capture: Option<owned_swim::Capture>,
    /// The input the wet step ran on.
    pub native_wet_input: Option<WetInput>,
    /// The intent as the water and the speed limits left it.
    pub moved: MotionInput,
}

/// Plans the surface run, takes the wet step and limits the speed, in the
/// order the system always had it.
pub(crate) fn wet(
    reads: &InputReads,
    writes: &mut InputWrites,
    before: &Before,
    led: &Led,
    surface_input: bool,
) -> Swum {
    let InputWrites { controls, .. } = writes;
    let Aim { span, .. } = *before.aimed;
    let Led {
        melee_step,
        follow_step,
        ..
    } = *led;
    let melee_orbit = led
        .steering
        .as_ref()
        .and_then(|steering| steering.orbit.as_ref());
    #[cfg(any(test, feature = "testing"))]
    {
        let MotionInput {
            mode,
            speed,
            direction,
            turn,
            preserve_facing,
            ..
        } = led.intent;
        controls.test.sampling.motion_intent =
            Some((mode, direction, speed, turn, preserve_facing));
    }
    let (rollback, surface_plan, surface_against) =
        surface(reads, controls, before, led, surface_input);
    let Stroked {
        wet_travel,
        wet_seconds,
        swim_capture,
        native_wet_input,
        moved,
    } = swim(reads, controls, before, led, rollback.hop_applied);
    let MotionInput { mut speed, .. } = moved;
    if let Some(step) = follow_step.filter(|_| wet_travel.is_none() && melee_orbit.is_none()) {
        // Stop within one frame of reach at the selected movement rate.
        // Water selects its ordinary swim rate above, so it shares this
        // limit rather than replacing an already limited land speed.
        let margin = if melee_step.is_some() {
            0.
        } else {
            speed / 60.0
        };
        speed = speed.min((step.beyond + margin) / span.max(f32::EPSILON));
    }
    if melee_step.is_some() {
        speed = speed.min(controls.granted.speed.unwrap_or(0.0).max(0.0));
    }
    Swum {
        rollback,
        surface_plan,
        surface_against,
        wet_travel,
        wet_seconds,
        swim_capture,
        native_wet_input,
        moved: MotionInput { speed, ..moved },
    }
}

/// Keeps the water's state as it was and plans the surface run.
fn surface(
    reads: &InputReads,
    controls: &mut Controls,
    before: &Before,
    led: &Led,
    surface_input: bool,
) -> (SurfaceRollback, Option<SurfacePlan>, Option<Why>) {
    let surface_before_wet = controls.water.wet;
    let surface_before_airborne = controls.vertical.airborne.clone();
    let surface_before_hop = controls.water.surface_hop;
    let surface_before_hop_applied = controls.water.surface_hop_applied;
    let surface_before_water_jump = controls.water.water_jump;
    let against = states(reads, controls, before, led, surface_input).against(Physics::Surface);
    #[cfg(any(test, feature = "testing"))]
    let against = against.or(controls.test.suppress_surface.then_some(State::WaterOff));
    let rates = controls.granted.swim.is_some();
    let against = against
        .map(Why::State)
        .or((!rates).then_some(Why::Declined("no swim rates are granted")));
    let mut rollback = SurfaceRollback {
        wet: surface_before_wet,
        airborne: surface_before_airborne,
        hop: surface_before_hop,
        hop_applied: surface_before_hop_applied,
        water_jump: surface_before_water_jump,
    };
    let surface_plan = plan(
        reads,
        controls,
        before,
        led,
        against.is_none(),
        &mut rollback,
    );
    (rollback, surface_plan, against)
}

/// The states a surface trial meets.
fn states(
    reads: &InputReads,
    controls: &Controls,
    before: &Before,
    led: &Led,
    surface_input: bool,
) -> States {
    let MotionInput {
        mode, direction, ..
    } = led.intent;
    let Ready { now, .. } = *before.settled;
    let InputReads { online, qol, .. } = reads;
    let water = &controls.water;
    let recent =
        |at: Option<Instant>, span| at.is_some_and(|at| now.saturating_duration_since(at) < span);
    held(controls, before.entered, before.settled)
        .and(owned(reads, controls, before.entered))
        .with(State::PlacementHeld, before.placed.placement_blocked)
        .with(State::Following, led.follow_step.is_some())
        .with(State::WaterOff, !before.settled.water_enabled)
        .with(
            State::WalksOnWater,
            qol.on(Fix::JesusMode) && online.world().can(Capability::GameplayDepartures),
        )
        .with(State::Shoreline, water.shoreline.active())
        .with(State::WaterJumpRecent, recent(water.water_jump, WATER_JUMP))
        .with(State::SurfaceIdle, !surface_input)
        .with(
            State::NotTravelling,
            direction == Vec3::ZERO
                || !matches!(
                    mode,
                    MovementMode::Forward
                        | MovementMode::Backward
                        | MovementMode::Walk
                        | MovementMode::Strafe(_)
                ),
        )
}

/// Tries the surface clock's plan for the stroke, or says why it declined.
fn plan(
    reads: &InputReads,
    controls: &mut Controls,
    before: &Before,
    led: &Led,
    surface_eligible: bool,
    rollback: &mut SurfaceRollback,
) -> Option<SurfacePlan> {
    let MotionInput {
        mode,
        speed,
        direction,
        ..
    } = led.intent;
    let Ready { swimming, .. } = *before.settled;
    let Placed {
        body,
        camera,
        carry: Carry { feet, .. },
        ..
    } = *before.placed;
    let Aim {
        current_heading,
        span,
        ..
    } = *before.aimed;
    let Aim { sampled, .. } = before.aimed;
    let world = before.placed.world();
    let InputReads { keys, look, .. } = reads;
    let scripted = before.settled.scripted(keys);
    let mut surface_plan = None;
    if surface_eligible && let Some(swim) = controls.granted.swim {
        let radians = eq_client_core::render_heading(current_heading);
        let ahead = Vec3::new(radians.sin(), 0., radians.cos());
        let pitch = stroke_pitch(
            direction,
            mode,
            (sampled, scripted),
            (camera, look.as_ref()),
            controls.choices.autorun,
        )
        .map_or(0., |(pitch, _)| pitch);
        let rested = controls
            .water
            .surface_hop
            .is_none_or(|ready| before.settled.now >= ready);
        let looks = swimming && rested && pitch > 0.;
        if looks && world.hop_ground(feet, body.feet_offset, ahead) {
            // The hop is the ordinary path's.
            controls
                .water
                .surface
                .declined(eq_client_core::movement::SurfaceDecline::Contact);
        } else {
            let rate = wet_stroke_rate(
                swim,
                mode,
                speed,
                controls.choices.walking,
                controls.granted.strafe_speed,
            );
            let flat = Vec2::new(direction.x, direction.z).normalize_or_zero() * rate;
            let seed = controls.water.wet;
            let mut ordinary_seed = seed;
            ordinary_seed.clamp(swim.caps());
            // Take the actual snapshot as is. If ordinary ownership still
            // owes its next-stroke clamp, let that unchanged path do it.
            let set = swim.set_for(world.wet_kind(feet, body.height));
            let trial = if controls.water.surface.prior().is_none() && ordinary_seed != seed {
                Err(eq_client_core::movement::SurfaceDecline::Context)
            } else {
                eq_client_core::movement::SurfaceClock::plan(
                    controls.water.surface.prior(),
                    world,
                    feet,
                    seed,
                    eq_client_core::movement::SurfaceStroke {
                        set,
                        input: eq_client_core::movement::water::WetInput {
                            horizontal: [flat.x, flat.y],
                            vertical: rate * pitch.sin(),
                            jump: false,
                        },
                        seconds: span,
                        height: body.height,
                        look: (rested && !looks && pitch > 0.).then_some(ahead),
                    },
                )
            };
            // A look that finds no dry ground waits out the interval too
            // (0x48a793), whichever path takes the stroke.
            let nothing = Some(eq_client_core::movement::HopLook::Nothing);
            if looks || trial.as_ref().is_ok_and(|plan| plan.hop == nothing) {
                let next = Some(before.settled.now + SURFACE_HOP_INTERVAL);
                controls.water.surface_hop = next;
                rollback.hop = next;
            }
            surface_plan = settle(controls, before, rollback, set, trial);
        }
    } else {
        controls.water.surface.pause();
    }
    surface_plan
}

/// Keeps the plan the surface clock gave, with the state a rollback
/// restores, or says why the clock declined the stroke.
fn settle(
    controls: &mut Controls,
    before: &Before,
    rollback: &SurfaceRollback,
    set: WetCoefficients,
    trial: Result<SurfacePlan, SurfaceDecline>,
) -> Option<SurfacePlan> {
    let SurfaceRollback {
        wet: surface_before_wet,
        hop: surface_before_hop,
        water_jump: surface_before_water_jump,
        ..
    } = *rollback;
    let surface_before_airborne = &rollback.airborne;
    let Placed {
        body,
        carry: Carry { feet, .. },
        ..
    } = *before.placed;
    let world = before.placed.world();
    let mut surface_plan = None;
    match trial {
        Ok(plan) => {
            if plan.active {
                controls.water.surface_rollback = Some(SurfaceRollback {
                    wet: surface_before_wet,
                    airborne: surface_before_airborne.clone(),
                    hop: surface_before_hop,
                    hop_applied: controls.water.surface_hop_applied,
                    water_jump: surface_before_water_jump,
                });
            }
            surface_plan = Some(plan);
        }
        Err(reason) => {
            if reason == eq_client_core::movement::SurfaceDecline::Context {
                let change = controls.water.surface.prior().map_or(
                    Some("the ordinary velocity still owes its water clamp"),
                    |prior| prior.context_change(world, feet, body.height, set),
                );
                debug!(
                    target: "eq_client_render::motion::swim",
                    ?change,
                    "Surface clock declined a stroke for its context"
                );
            }
            controls.water.surface.declined(reason);
        }
    }
    surface_plan
}

/// What the wet step left of the sample.
struct Stroked {
    wet_travel: Option<Vec3>,
    wet_seconds: f32,
    swim_capture: Option<owned_swim::Capture>,
    native_wet_input: Option<WetInput>,
    moved: MotionInput,
}

impl Stroked {
    /// A sample the wet step did not take.
    fn dry(moved: MotionInput) -> Self {
        Self {
            wet_travel: None,
            wet_seconds: 0.0,
            swim_capture: None,
            native_wet_input: None,
            moved,
        }
    }
}

/// Takes the swimmer's step: the program's wet step where the grant reads
/// the generation's water, else the ordinary stroke.
fn swim(
    reads: &InputReads,
    controls: &mut Controls,
    before: &Before,
    led: &Led,
    surface_before_hop_applied: Option<Instant>,
) -> Stroked {
    let Ready { swimming, .. } = *before.settled;
    // The program's wet step for this sample, where the grant reads the
    // generation's water: the travel it gives, before collision.
    if swimming && let Some(swim) = controls.granted.swim {
        native(
            reads,
            controls,
            before,
            led,
            swim,
            surface_before_hop_applied,
        )
    } else if swimming {
        Stroked::dry(ordinary(reads, controls, before, led))
    } else {
        controls.water.water_jump = None;
        Stroked::dry(led.intent)
    }
}

/// The program's wet step for the sample: the stroke's input, a hop toward
/// dry ground, and the travel the water gives.
fn native(
    reads: &InputReads,
    controls: &mut Controls,
    before: &Before,
    led: &Led,
    swim: SwimCalibration,
    surface_before_hop_applied: Option<Instant>,
) -> Stroked {
    let MotionInput {
        mode,
        mut speed,
        mut direction,
        mut turn,
        mut preserve_facing,
        strafing,
        diagonal,
    } = led.intent;
    let Entered { session_id, .. } = *before.entered;
    let Ready { free, now, .. } = *before.settled;
    let Placed {
        camera, accepted, ..
    } = *before.placed;
    let Aim { shown, .. } = *before.aimed;
    let Aim { sampled, .. } = before.aimed;
    let Led { follow_step, .. } = *led;
    let InputReads { keys, look, .. } = reads;
    let scripted = before.settled.scripted(keys);
    // Residual water travel has no facing input of its own. Keep the
    // turn keys' facing when no horizontal stroke was requested.
    preserve_facing |= Vec2::new(direction.x, direction.z) == Vec2::ZERO;
    let caps = swim.caps();
    // The water leaves a strafe as on land, so its input keeps the
    // walking and ducking shares the grant gave the strafe (R28, R33).
    let input = wet_stroke_rate(
        swim,
        mode,
        speed,
        controls.choices.walking,
        controls.granted.strafe_speed,
    );
    let mut horizontal = Vec3::ZERO;
    let mut vertical = 0.0;
    let mut jump = false;
    if controls.choices.stun_active || !(free || follow_step.is_some()) {
        turn = 0.0;
        controls.water.water_jump = None;
    } else {
        horizontal = Vec3::new(direction.x, 0.0, direction.z).normalize_or_zero() * input;
        if free {
            if let Some((pitch, _)) = stroke_pitch(
                direction,
                mode,
                (sampled, scripted),
                (camera, look.as_ref()),
                controls.choices.autorun,
            ) {
                vertical = input * pitch.sin();
            }
            // A jump in water pushes up for half a second (read R39 B),
            // before the frame's step (read R41 b).
            let jumping = sampled.holding(scripted).held(Act::Jump);
            jump = controls.water_jump(jumping, now);
        }
    }
    controls.water.wet.clamp(caps);
    hop(controls, before, vertical);
    let input = eq_client_core::movement::water::WetInput {
        horizontal: [horizontal.x, horizontal.z],
        vertical,
        jump,
    };
    let native_wet_input = Some(input);
    // Observe resolved input before the integrator replaces direction
    // with residual travel. Special impulses/entry/surface keep the old path.
    let ordinary = follow_step.is_none()
        && !controls.choices.stun_active
        && controls.water.surface_hop_applied == surface_before_hop_applied
        && controls.granted.straddle.is_none()
        && !controls.choices.movement_options.fly;
    let mut swim_capture = controls.water.swim_owner.begin(
        session_id,
        accepted.position,
        ordinary
            .then(|| owned_swim::observed(mode, horizontal, shown))
            .flatten(),
    );
    let (mut travel, wet_seconds) = advance(controls, before, swim, input, &mut swim_capture);
    if let Some(step) = follow_step {
        // Stop within one frame of reach, as on land.
        let reach = step.beyond + caps.horizontal / 60.0;
        let flat = Vec3::new(travel.x, 0.0, travel.z);
        if flat.length() > reach {
            travel = flat.normalize_or_zero() * reach + Vec3::Y * travel.y;
        }
    }
    direction = Vec3::new(travel.x, 0.0, travel.z).normalize_or_zero();
    speed = caps.horizontal;
    let wet_travel = Some(travel);
    Stroked {
        wet_travel,
        wet_seconds,
        swim_capture,
        native_wet_input,
        moved: MotionInput {
            mode,
            speed,
            direction,
            turn,
            preserve_facing,
            strafing,
            diagonal,
        },
    }
}

/// Hops a swimmer stroking with the look up toward dry ground just ahead.
fn hop(controls: &mut Controls, before: &Before, vertical: f32) {
    let Ready { now, .. } = *before.settled;
    let Placed {
        body,
        carry: Carry { feet, .. },
        ..
    } = *before.placed;
    let Aim {
        current_heading, ..
    } = *before.aimed;
    let world = before.placed.world();
    // A swimmer stroking with the look up hops toward dry ground just
    // ahead, at most once in 1500 ms: a fixed lift added to the rise and
    // half a unit a tick along the heading, before the frame's step
    // (0x4a1d74 to 0x48a793, read R33b 3). The test runs on the stroke's
    // pitch; the program reads its input record's pitch (+0x2c), taken as
    // the same (inferred, checklist 6.483c).
    if vertical > 0.0 && controls.water.surface_hop.is_none_or(|ready| now >= ready) {
        controls.water.surface_hop = Some(now + SURFACE_HOP_INTERVAL);
        let heading = eq_client_core::render_heading(current_heading);
        let facing = Vec3::new(heading.sin(), 0.0, heading.cos());
        if world.hop_ground(feet, body.feet_offset, facing) {
            controls.water.surface_hop_applied = Some(now);
            let ([x, z], y) = controls.water.wet.units_per_second();
            let push = facing * SURFACE_HOP_PUSH / PROGRAM_TICK_SECONDS;
            let lift = SURFACE_HOP_RISE / PROGRAM_TICK_SECONDS;
            controls.water.wet =
                eq_client_core::movement::water::WetVelocity::from_units_per_second(
                    [x + push.x, z + push.z],
                    y + lift,
                );
        }
    }
}

/// Steps the wet velocity through the sample, and gives its travel and the
/// seconds it took.
fn advance(
    controls: &mut Controls,
    before: &Before,
    swim: SwimCalibration,
    input: WetInput,
    swim_capture: &mut Option<owned_swim::Capture>,
) -> (Vec3, f32) {
    let Placed {
        body,
        carry: Carry { feet, .. },
        ..
    } = *before.placed;
    let Aim { span, .. } = *before.aimed;
    let world = before.placed.world();
    // The program steps the wet set only while the origin is in the
    // water and the dry one from the next frame (read R33): the sample
    // ends at the frame whose travel takes the origin out, and the fall
    // that follows carries the velocity it left with.
    // Each frame takes the set of the liquid at the origin, so a body
    // crossing from one kind into another changes set on the next whole
    // frame with its velocity kept (read R49-26).
    let mut travel = Vec3::ZERO;
    let mut left = span;
    while left > 0.0 {
        let piece = left.min(eq_client_core::movement::water::WET_FRAME_SECONDS);
        let kind = world.wet_kind(feet + travel, body.height);
        let set = swim.set_for(kind);
        if let Some(capture) = swim_capture.as_mut() {
            capture.applied(kind, piece);
        }
        controls
            .water
            .swim_owner
            .invalidate_reset("wet_model_advanced");
        controls.water.floor_swim.invalidate_reset();
        let (across, up) = controls.water.wet.advance(set, input, piece);
        travel += Vec3::new(across[0], up, across[1]);
        left -= piece;
        if !world.origin_in_liquid(feet + travel, body.height) {
            break;
        }
    }
    (travel, span - left.max(0.0))
}

/// The ordinary stroke of a swimmer whose grant reads no water.
fn ordinary(
    reads: &InputReads,
    controls: &mut Controls,
    before: &Before,
    led: &Led,
) -> MotionInput {
    let MotionInput {
        mode,
        mut direction,
        mut turn,
        ..
    } = led.intent;
    let Ready { free, now, .. } = *before.settled;
    let Placed { camera, .. } = *before.placed;
    let Aim { sampled, .. } = before.aimed;
    let Led { follow_step, .. } = *led;
    let InputReads { keys, look, .. } = reads;
    let scripted = before.settled.scripted(keys);
    // Titanium backs up in water only by the buffs' modifier (0x4a2bd8;
    // read R13 b), so not at all without one; the grant carries it. A
    // ducking player backs up on the land rule there (R23), which their
    // grant carries too.
    let speed = swim_speed(
        controls
            .granted
            .swim_backward_speed
            .filter(|_| mode == MovementMode::Backward)
            .or(controls.granted.speed)
            .unwrap_or(0.0),
    );
    // Following supplies its own horizontal input, as it does on land. A
    // stun still stops every water stroke.
    if controls.choices.stun_active || !(free || follow_step.is_some()) {
        direction = Vec3::ZERO;
        turn = 0.0;
    } else if free {
        direction = swim_stroke(
            direction,
            mode,
            (sampled, scripted),
            (camera, look.as_ref()),
            controls.choices.autorun,
        )
        .0;
        // A jump in water is an up stroke (read R39 B), held within the
        // same three-axis budget as every stroke.
        let jumping = sampled.holding(scripted).held(Act::Jump);
        if controls.water_jump(jumping, now) {
            direction = (direction + Vec3::Y).normalize_or_zero();
        }
    }
    MotionInput {
        speed,
        direction,
        turn,
        ..led.intent
    }
}
