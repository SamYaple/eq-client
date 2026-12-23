//! The input system's twelfth phase: where a sample's step lands. A
//! combined diagonal is tried, the step is taken, the surface run's plan
//! is selected or dropped, the headroom over the landing is probed, and a
//! jump is told.

use super::aim::Aim;
use super::choice::{Choice, Why};
use super::enter::Entered;
use super::frames::Passed;
use super::idle::Moving;
use super::launch::Launched;
use super::lead::Led;
use super::place::{Carry, Placed};
use super::ready::Ready;
use super::wet::Swum;
use super::{
    AirborneController, Before, ClientCommand, Controls, DiagonalIntent, GroundedDiagonal, Held,
    InputReads, InputWrites, JumpPosture, MotionInput, MovementMode, PostureCommand,
    SurfaceRollback, Vec3, arc, fall_step_pressed, fall_step_with_water, frame, headroom,
    jump_endurance, pose, shoreline, stop_at_zone_line, trace, world_position,
};
use eq_client_core::movement::SurfacePlan;
use eq_client_core::movement::physics::Physics;

/// Where a sample's step lands.
pub(crate) struct Landed {
    /// The travel the step took.
    pub delta: Vec3,
    /// The shoreline's plan, where the step follows it.
    pub shore: Option<shoreline::Proposal>,
    /// The poses a fall passed through.
    pub poses: pose::Path,
    /// The feet after the step.
    pub landing: Vec3,
    pub mode: MovementMode,
    /// The step launched a jump.
    pub jumped: bool,
    /// The surface run's plan, where it still stands.
    pub surface_plan: Option<SurfacePlan>,
    /// The surface run's plan is the step.
    pub surface_selected: bool,
    /// The headroom over the landing refused it.
    pub refused: Option<headroom::Refused>,
}

/// A combined diagonal that passed its trial: the landing, the fall after
/// it, the request and the travel.
type Combined = (Vec3, Option<AirborneController>, GroundedDiagonal, Vec3);

/// Lands the step in the order the system always had it: the combined
/// diagonal's trial, the step, the surface run's plan, the headroom
/// probe, and the jump's command. It takes the shoreline's plan out of
/// `launched` and the surface run's out of `swum`. None means the jump's
/// send was refused and the frame ends here.
pub(crate) fn land(
    reads: &InputReads,
    writes: &mut InputWrites,
    before: &Before,
    led: &Led,
    swum: &mut Swum,
    launched: &mut Launched,
) -> Option<Landed> {
    let InputWrites { controls, .. } = writes;
    let moving = launched.moving;
    // A combined input keeps one body heading and both signed component
    // budgets. Run the usual sweep on a copy before selecting that sample.
    // A slide that spends one component on the other or a ledge that needs
    // a Fall sample uses the ordinary cardinal path from the original state.
    // A ducking player the generation moves ducked goes diagonally too, the
    // grant's diagonal rates being the standing ones (read R28).
    let combined = swum
        .moved
        .diagonal
        .filter(|_| {
            combines(controls, before, moving, launched)
                && !controls.counts_jump(moving.physics)
                && controls
                    .stride
                    .as_ref()
                    .is_none_or(|stride| stride.heads(before.aimed.current_heading))
        })
        .and_then(|intent| diagonal(reads, controls, before, led, moving, launched, intent));
    let chosen = choose(controls, before, swum, moving, launched, combined);
    let shore = launched.shore.take();
    let surface_plan = swum.surface_plan.take();
    let step = surface(reads, controls, before, swum, chosen, shore, surface_plan);
    let mut step = probe(reads, controls, before, moving, launched, step);
    hold(controls, before, &mut step);
    jump(reads, writes, before, launched, step.jumped)?;
    Some(step)
}

/// Whether a combined input may go as one diagonal sample.
fn combines(controls: &Controls, before: &Before, moving: Moving, launched: &Launched) -> bool {
    let Moving { airborne, .. } = moving;
    let Launched {
        jump,
        script_drop_blocked,
        ..
    } = *launched;
    let shore = launched.shore.as_ref();
    let world = launched.world(before.placed);
    let Ready {
        standing,
        moves_ducked,
        swimming,
        ..
    } = *before.settled;
    let Placed {
        carry: Carry { feet, .. },
        ..
    } = *before.placed;
    let Aim {
        current_heading,
        active_mouse_yaw,
        ..
    } = *before.aimed;
    frame::combines_diagonal(frame::DiagonalFacts {
        drop_blocked: script_drop_blocked,
        standing,
        moves_ducked,
        jump,
        airborne,
        swimming,
        shore: shore.is_some(),
        facing_pending: controls.turn.facing.is_some(),
        // A diagonal's component budgets use the accepted body
        // heading. Keep the existing cardinal path while that
        // rate-limited heading catches the stopped keyboard facing.
        key_facing_behind: controls
            .turn
            .key_facing
            .as_ref()
            .is_some_and(|facing| arc(current_heading, facing.heading) != 0.),
        mouse_yaw: active_mouse_yaw,
        supported: world.support(feet).is_some(),
    })
}

/// The speed over the ground the session grants, in units a second.
fn granted_run(controls: &Controls) -> f32 {
    controls.granted.speed.unwrap_or(0.0)
        * controls
            .choices
            .movement_options
            .run_speed_multiplier
            .factor()
}

/// Tries a combined diagonal on a copy of the fall. None where a script
/// refuses its drop, it would fall, swim or slide, or the session would
/// not admit it.
fn diagonal(
    reads: &InputReads,
    controls: &Controls,
    before: &Before,
    led: &Led,
    moving: Moving,
    launched: &Launched,
    intent: DiagonalIntent,
) -> Option<Combined> {
    let Moving { physics, .. } = moving;
    let Launched {
        diagonal_heading, ..
    } = *launched;
    let previous_airborne = &launched.previous_airborne;
    let Led { heading_update, .. } = *led;
    let world = launched.world(before.placed);
    let Entered { client, .. } = *before.entered;
    let Ready { water_enabled, .. } = *before.settled;
    let Placed {
        body,
        carry: Carry {
            carried_position,
            feet,
            ..
        },
        ..
    } = *before.placed;
    let Aim { span, .. } = *before.aimed;
    let InputReads { keys, online, .. } = reads;
    let displacement = intent.velocity * span;
    // A combined proposal may reach an edge the cardinal fallback
    // does not. It must satisfy the same consent before selection.
    if let Some((_, allowed)) = keys.script_drop_policy()
        && super::drops::input(
            world,
            online.world(),
            client,
            previous_airborne.as_ref(),
            super::drops::Probe {
                feet,
                delta: displacement,
                seconds: span,
                height: body.height,
                jump: false,
                physics,
            },
            allowed,
        )
        .is_err()
    {
        return None;
    }
    let mut trial = previous_airborne.clone();
    let landing = if let Some(controller) = trial.as_mut() {
        let landed = fall_step_with_water(
            controller,
            world,
            physics,
            client.falls().map(|_| physics.reach()),
            feet,
            displacement,
            span,
            body.height,
            false,
            water_enabled,
        );
        if water_enabled && world.in_swimmable_water(landed, body.height) {
            return None;
        }
        if controller.velocity() != 0.0
            || controller.peak().is_some()
            || controller.take_landing().is_some()
        {
            return None;
        }
        // Airborne combined momentum is outside this grounded
        // budget. Keep any subsequent Fall inside its normal grant.
        controller.limit_drift(granted_run(controls));
        landed
    } else {
        world.step(feet, displacement, body.height)
    };
    let resolved = world_position(
        (landing + Vec3::Y * body.feet_offset).to_array(),
        diagonal_heading,
    );
    (world.support(landing).is_some()
        && intent.request.admits_with_heading(
            carried_position,
            resolved,
            heading_update,
            intent.longitudinal,
            intent.lateral,
            span,
        ))
    .then_some((landing, trial, intent.request, displacement))
}

/// The step a sample took, before the surface run's plan and the headroom
/// probe have their say.
struct Chosen {
    delta: Vec3,
    poses: pose::Path,
    landing: Vec3,
    mode: MovementMode,
    jumped: bool,
}

/// Takes the step: held in place, along the shoreline, through water, as
/// the combined diagonal, flying, falling or walking.
fn choose(
    controls: &mut Controls,
    before: &Before,
    swum: &Swum,
    moving: Moving,
    launched: &Launched,
    combined: Option<Combined>,
) -> Chosen {
    let MotionInput { mode, .. } = swum.moved;
    let Moving { physics, .. } = moving;
    let Launched {
        mut delta, jump, ..
    } = *launched;
    let shore = launched.shore.as_ref();
    let world = launched.world(before.placed);
    let Entered { client, flying, .. } = *before.entered;
    let Ready {
        water_enabled,
        swimming,
        ..
    } = *before.settled;
    let Placed {
        body,
        placement_blocked,
        carry: Carry { feet, .. },
        ..
    } = *before.placed;
    let Aim { span, .. } = *before.aimed;
    let Swum {
        wet_travel,
        wet_seconds,
        ..
    } = *swum;
    let mut poses = pose::Path::default();
    let (landing, mode, jumped) = if placement_blocked {
        (feet, MovementMode::Forward, false)
    } else if let Some(plan) = &shore {
        (plan.feet, MovementMode::Shoreline(plan.trace), false)
    } else if swimming && wet_travel.is_some() {
        let moved = world.wet_sample(feet, delta, wet_seconds, body.height);
        // A body that couldn't sink keeps its velocity but a fast fall
        // (0x48acef; read R41 c).
        if delta.y < 0.0 {
            controls.water.wet.floor_blocked(feet.y - moved.y);
        }
        (moved, MovementMode::Swim, false)
    } else if swimming {
        (
            world.swim_step(feet, delta, body.height),
            MovementMode::Swim,
            false,
        )
    } else if let Some((landing, trial, request, displacement)) = combined {
        controls.vertical.airborne = trial;
        delta = displacement;
        (landing, MovementMode::GroundedDiagonal(request), false)
    } else {
        match controls.vertical.airborne.as_mut() {
            _ if flying => (world.fly_step(feet, delta, body.height), mode, false),
            Some(airborne) => {
                // Consume only this frame's grounded launch. Its arc may
                // hit a ceiling immediately and have no upward speed left.
                let _ = airborne.take_jump();
                let landing = fall_step_pressed(
                    airborne,
                    world,
                    physics,
                    client.falls().map(|_| physics.reach()),
                    feet,
                    delta,
                    span,
                    body.height,
                    jump.then_some(launched.pressed),
                    water_enabled,
                    Some(&mut poses),
                );
                let falling = airborne.velocity() < 0.0
                    || feet.y - landing.y > eq_client_core::movement::MAX_GROUNDED_STEP;
                let jumped = airborne.take_jump();
                (
                    landing,
                    if falling { MovementMode::Fall } else { mode },
                    jumped,
                )
            }
            None => (world.step(feet, delta, body.height), mode, false),
        }
    };
    Chosen {
        delta,
        poses,
        landing,
        mode,
        jumped,
    }
}

/// Drops a surface run's plan the shoreline or a zone line clips, and
/// makes one that stands the step, with the water's state put back.
fn surface(
    reads: &InputReads,
    controls: &mut Controls,
    before: &Before,
    swum: &Swum,
    chosen: Chosen,
    shore: Option<shoreline::Proposal>,
    mut surface_plan: Option<SurfacePlan>,
) -> Landed {
    let Chosen {
        mut delta,
        poses,
        mut landing,
        mut mode,
        mut jumped,
    } = chosen;
    let SurfaceRollback {
        wet: surface_before_wet,
        hop: surface_before_hop,
        water_jump: surface_before_water_jump,
        ..
    } = swum.rollback;
    let surface_before_airborne = &swum.rollback.airborne;
    let Placed {
        body,
        carry: Carry { origin, feet, .. },
        ..
    } = *before.placed;
    let InputReads { online, .. } = reads;
    let surface_clipped = surface_plan.as_ref().is_some_and(|plan| {
        plan.active
            && (shore.is_some()
                || stop_at_zone_line(
                    online.regions,
                    origin,
                    plan.feet + Vec3::Y * body.feet_offset,
                ) != plan.feet + Vec3::Y * body.feet_offset)
    });
    if surface_clipped {
        controls.water.surface_rollback = None;
        surface_plan = None;
        controls
            .water
            .surface
            .declined(eq_client_core::movement::SurfaceDecline::Region);
    }
    let surface_selected = surface_plan.as_ref().is_some_and(|p| p.active);
    if let Some(plan) = surface_plan.as_ref().filter(|p| p.active) {
        // Both plans were disposable. Keep the ordinary accepted raw state
        // until the exact local result settles this continuation once.
        controls.water.wet = surface_before_wet;
        controls
            .vertical
            .airborne
            .clone_from(surface_before_airborne);
        controls.water.surface_hop = surface_before_hop;
        if let Some(before) = controls.water.surface_rollback.as_ref() {
            controls.water.surface_hop_applied = before.hop_applied;
        }
        controls.water.water_jump = surface_before_water_jump;
        landing = plan.feet;
        mode = if plan.wet {
            MovementMode::Swim
        } else {
            MovementMode::Fall
        };
        jumped = false;
        delta = landing - feet;
    }
    Landed {
        delta,
        shore,
        poses,
        landing,
        mode,
        jumped,
        surface_plan,
        surface_selected,
        refused: None,
    }
}

/// Resolves room refusal without changing the current movement trial.
fn room_refusal(
    reads: &InputReads,
    controls: &Controls,
    before: &Before,
    moving: Moving,
    launched: &Launched,
    landing: Vec3,
) -> Option<headroom::Refused> {
    let Moving { raised, .. } = moving;
    let client = before.entered.client;
    let Ready {
        posture, swimming, ..
    } = *before.settled;
    let Placed {
        body,
        placement_blocked,
        carry: Carry { feet, .. },
        ..
    } = *before.placed;
    let InputReads {
        online, mounted, ..
    } = reads;
    let jump_posture = launched.jump_posture;
    let span = before.aimed.span;
    let world = launched.world(before.placed);
    // Body/floor resolution precedes the strict candidate room test. The
    // swimmer exemption is retained from the old draft pending H1's full
    // Kedge entry/retreat check; it is not a native water rule. Fly and a
    // held server placement also keep their existing paths.
    frame::probes_headroom(before.entered.flying, swimming, placement_blocked)
        .then(|| {
            controls
                .vertical
                .airborne
                .as_ref()
                .and_then(AirborneController::body_refusal)
                .and_then(|refused| {
                    headroom::body_refused(
                        client,
                        world,
                        refused,
                        posture == Some(eq_client_core::PostureState::Ducking)
                            && jump_posture != JumpPosture::StandIfDucked,
                        *mounted,
                    )
                })
                .or_else(|| {
                    headroom::refused_probe(
                        client,
                        world,
                        (
                            body,
                            super::stance::stand_height(client, online.world(), body),
                        ),
                        (feet, landing),
                        (
                            posture == Some(eq_client_core::PostureState::Ducking)
                                && jump_posture != JumpPosture::StandIfDucked,
                            *mounted,
                        ),
                        {
                            let stand = super::stance::stand_height(client, online.world(), body);
                            // Native 0x489a32 reads no boat link: a rider's
                            // probe is raised as any walker's.
                            let lift = headroom::walking_lift(client, online.world(), body, raised);
                            (
                                super::stance::headroom_probe(client, online.world(), stand),
                                lift,
                                span,
                            )
                        },
                    )
                })
        })
        .flatten()
}

/// Probes the headroom over the landing. A refused landing keeps the
/// feet where they are and drops the fall, the surface run and the
/// shoreline's plan.
fn probe(
    reads: &InputReads,
    controls: &mut Controls,
    before: &Before,
    moving: Moving,
    launched: &Launched,
    step: Landed,
) -> Landed {
    let Landed {
        delta,
        mut shore,
        mut poses,
        landing,
        mut mode,
        jumped,
        mut surface_plan,
        mut surface_selected,
        ..
    } = step;
    let previous_airborne = &launched.previous_airborne;
    let Entered {
        client, session_id, ..
    } = *before.entered;
    let Ready { posture, .. } = *before.settled;
    let Placed {
        body,
        carry: Carry { feet, .. },
        ..
    } = *before.placed;
    let InputReads { online, .. } = reads;
    let refused = room_refusal(reads, controls, before, moving, launched, landing);
    controls.vertical.headroom_refused = refused.is_some();
    controls.vertical.headroom_retry = false;
    if let Some(refused) = refused {
        trace!(target: "eq_client_render::motion::land", ?client, ?posture, session = ?session_id, floor = ?refused.floor,
            ceiling = ?refused.ceiling, stand = refused.stand, room = refused.room,
            origin = ?refused.origin, candidate = ?refused.candidate, "Movement headroom refused");
    }
    let candidate = landing + Vec3::Y * body.feet_offset;
    let accepted = controls.stands(before.placed.accepted.position);
    let start = Vec3::from_array(eq_client_core::render_position(accepted));
    let lift = headroom::walking_lift(client, online.world(), body, moving.raised);
    let landing = if refused.is_some() || !online.permits_region_step(start, candidate, lift) {
        controls.vertical.airborne.clone_from(previous_airborne);
        // A refused endpoint cannot own an unsubmitted surface frame.
        controls.restore_surface_trial();
        controls.water.surface.pause();
        surface_plan = None;
        surface_selected = false;
        poses = pose::Path::default();
        shore = None;
        mode = MovementMode::Forward;
        feet
    } else {
        landing
    };
    Landed {
        delta,
        shore,
        poses,
        landing,
        mode,
        jumped,
        surface_plan,
        surface_selected,
        refused,
    }
}

/// Ends the step as far across as the session lets a sample at this speed go.
///
/// A rock the body rises against turns part of the rise sideways, by more
/// than the walk asked for. The program takes all of it in one frame, but
/// the session counts it as walking and would refuse the sample, and the
/// same one again. The next sample goes on from where this one ends.
fn hold(controls: &Controls, before: &Before, step: &mut Landed) {
    if step.surface_selected {
        return;
    }
    let most = granted_run(controls) * before.aimed.span;
    if let Some(end) = step.poses.hold(most.max(step.delta.with_y(0.0).length())) {
        step.landing = end;
    }
}

/// Tells the session of the jump and takes its endurance. None where the
/// send was refused: the fall is put back and the frame ends there.
fn jump(
    reads: &InputReads,
    writes: &mut InputWrites,
    before: &Before,
    launched: &Launched,
    jumped: bool,
) -> Option<()> {
    let Launched { jump_posture, .. } = *launched;
    let previous_airborne = &launched.previous_airborne;
    let Ready { now, .. } = *before.settled;
    let InputReads {
        online, resources, ..
    } = reads;
    let InputWrites {
        outbox, controls, ..
    } = writes;
    // The server charges the jump's endurance; the arc travels in position
    // updates. A refused movement candidate does not cancel an otherwise
    // eligible launch's command or endurance (the accepted jump bridge).
    let mut made = now;
    if jumped
        && let Err(reason) = outbox.post(online.world(), |stamp| {
            made = made.max(stamp.created);
            ClientCommand::Posture(stamp.on(PostureCommand::Jump {
                posture: jump_posture,
            }))
        })
    {
        controls.vertical.airborne.clone_from(previous_airborne);
        controls.send_failed(reason);
        controls.sample.held = Some(Held::Refused);
        return None;
    }
    if jumped {
        // The session spaces jumps by their commands' stamps, so the next one
        // is counted from this one's, not from the frame's earlier start.
        controls.vertical.last_jump = Some(made);
        // The program takes the jump's endurance off at take-off; the
        // server's next report replaces it.
        controls.vertical.endurance_spent =
            resources.map(|(_, endurance)| jump_endurance(endurance));
    }
    Some(())
}

/// What moved a player whose frame no completed-frame producer took: the
/// surface run, or else the ordinary path, with the reason. No landing means
/// the ordinary path kept them at rest.
pub(crate) fn choice(
    controls: &Controls,
    settled: &Ready,
    passed: &Passed,
    swum: &Swum,
    landed: Option<&Landed>,
) -> Choice {
    if landed.is_some_and(|landed| landed.surface_selected) {
        return Choice::taken(Physics::Surface);
    }
    let (why, surface) = if settled.swimming {
        let surface = if let Some(why) = swum.surface_against {
            why
        } else if swum.surface_plan.is_some()
            || landed.is_some_and(|landed| landed.surface_plan.is_some())
        {
            Why::Declined("the stroke stays clear of the surface")
        } else if landed.is_some_and(|landed| landed.refused.is_some()) {
            Why::Declined("no headroom over the landing")
        } else {
            controls
                .water
                .surface
                .last_decline
                .map_or(Why::Declined("the landing leaves the region"), Why::Surface)
        };
        (passed.swim, Some(surface))
    } else {
        (passed.ground, None)
    };
    Choice {
        physics: Physics::Ordinary,
        why: Some(why),
        surface,
    }
}
