//! The input system's fourteenth and last phase: the sample is built
//! and sent, and what a sent sample leaves behind is kept.

use super::aim::Aim;
use super::enter::Entered;
use super::land::Landed;
use super::launch::Launched;
use super::lead::Led;
use super::place::{Carry, Placed};
use super::propose::Proposed;
use super::ready::Ready;
use super::wet::Swum;
use super::{
    AirborneController, Before, ClientCommand, Controls, Held, InputReads, InputWrites, Instant,
    MotionInput, MovementMode, MovementRequest, PendingKind, Stamp, StepCommand, Support,
    SurfaceRollback, Vec2, Vec3, WaterEntryRollback, arc, boats, debug, frame, headroom,
    observe_landing, own_vertical_speed, owned_swim, pose, raised_walk, request_support, shoreline,
    trace, world_position,
};
use eq_client_core::WorldPosition;
use eq_client_core::movement::{CarrierSample, MovementPath, SurfacePlan, SwimControls};
use eq_client_core::stamp::Stamped;

/// What the phases before this one found.
#[derive(Clone, Copy)]
struct Found<'a> {
    before: &'a Before<'a>,
    led: &'a Led,
    swum: &'a Swum,
    launched: &'a Launched,
}

/// The step the sample reports.
#[derive(Clone, Copy)]
struct Step {
    mode: MovementMode,
    delta: Vec3,
    landing: Vec3,
    jumped: bool,
    refused: Option<headroom::Refused>,
    surface_selected: bool,
    position: Vec3,
    entering: bool,
    facing: f32,
    heading: f32,
}

/// What the request is built from.
#[derive(Clone, Copy)]
struct Built {
    position_sent: WorldPosition,
    /// The lift that carried the origin, or the one under the landing.
    support: Option<u8>,
    /// The lift under the landing.
    under: Option<u8>,
    sample_state: frame::SampleStateFacts,
    /// The boat floor under the landing.
    boat_under: Option<(CarrierSample, WorldPosition)>,
    boat_sample: Option<CarrierSample>,
    vertical_speed: Option<f32>,
    sample: frame::SampleFacts,
    dry_pose: bool,
    /// The sample is a seated player's turn: it goes with no point.
    turn: bool,
    /// A solid or a body turned the swimmer from where its velocity led.
    deflected: bool,
}

/// What the request carries beside the sample.
struct Cargo {
    history: Option<MovementPath>,
    swim_controls: Option<SwimControls>,
}

/// A sample that was sent.
#[derive(Clone, Copy)]
struct Sent {
    step: Step,
    built: Built,
    /// The landing is in water a body can swim in.
    landing_wet: bool,
    /// The stamp the request budgets from.
    created: Instant,
}

/// Builds the sample and sends it, then keeps what a sent sample leaves
/// behind, in the order the system always had it. A refused send ends the
/// frame with `Controls::sample.held` saying so. It takes the swim
/// owner's capture out of `swum`.
pub(crate) fn send(
    reads: &InputReads,
    writes: &mut InputWrites,
    before: &Before,
    led: &Led,
    swum: &mut Swum,
    launched: &Launched,
    proposed: Proposed,
) {
    let swim_capture = swum.swim_capture.take();
    let found = Found {
        before,
        led,
        swum,
        launched,
    };
    let InputWrites { controls, .. } = writes;
    let built = build(reads, controls, &found, &proposed);
    let Proposed {
        landed:
            Landed {
                delta,
                shore,
                mut poses,
                landing,
                mode,
                jumped,
                surface_plan,
                surface_selected,
                refused,
            },
        position,
        entering,
        facing,
        heading,
        turn: _,
    } = proposed;
    let step = Step {
        mode,
        delta,
        landing,
        jumped,
        refused,
        surface_selected,
        position,
        entering,
        facing,
        heading,
    };
    let strides = controls.stride.is_some();
    let (cargo, landing_wet) = load(&found, &step, &built, &mut poses, (swim_capture, strides));
    let Some((created, owned_request)) =
        post(reads, writes, &found, &step, &built, shore.as_ref(), cargo)
    else {
        return;
    };
    let InputWrites { controls, .. } = writes;
    let Placed { accepted, .. } = *found.before.placed;
    let Aim { span, .. } = *found.before.aimed;
    let Led { melee_step, .. } = *found.led;
    let SurfaceRollback {
        wet: surface_before_wet,
        ..
    } = found.swum.rollback;
    if melee_step.is_some() {
        controls.melee.submitted();
    }
    #[cfg(any(test, feature = "testing"))]
    {
        let Carry { feet, .. } = before.placed.carry;
        controls.test.sampling.proposal_path = Some(if surface_selected {
            surface_plan.as_ref().expect("selected surface plan").path
        } else if !poses.test_steps.is_empty() {
            poses
                .test_steps
                .iter()
                .map(|(from, to)| (*to - *from).as_dvec3().length())
                .sum()
        } else {
            (landing - feet).as_dvec3().length()
        });
    }
    controls.water.surface_rollback = None;
    if let Some(request) = owned_request {
        controls
            .water
            .swim_owner
            .submitted(request, accepted.position, span, surface_before_wet);
    }
    let sent = Sent {
        step,
        built,
        landing_wet,
        created,
    };
    stand(reads, writes, &found, &sent);
    let InputWrites { controls, .. } = writes;
    water(controls, &found, &sent, shore);
    let first_sample = controls.sample.last_sent.is_none();
    surface(controls, &found, &sent, surface_plan);
    remember(controls, &found, &sent, poses);
    fall(reads, writes, &found, &sent);
    let InputWrites { controls, .. } = writes;
    preview(reads, controls, &found, &sent, first_sample);
}

/// What the request is built from: the position sent, the lift and the
/// boat that support it, the vertical speed, and the facts of the sample.
fn build(reads: &InputReads, controls: &mut Controls, found: &Found, proposed: &Proposed) -> Built {
    let Proposed {
        position,
        entering,
        heading,
        ..
    } = *proposed;
    let Placed { accepted, .. } = *found.before.placed;
    let Landed {
        delta,
        landing,
        mode,
        surface_selected,
        ..
    } = proposed.landed;
    let shore = proposed.landed.shore.as_ref();
    let surface_plan = proposed.landed.surface_plan.as_ref();
    let Entered { flying, .. } = *found.before.entered;
    let Ready { now, swimming, .. } = *found.before.settled;
    let Placed {
        placement_blocked,
        carry:
            Carry {
                boat,
                linked,
                ride,
                feet,
                ..
            },
        ..
    } = *found.before.placed;
    let world = found.launched.world(found.before.placed);
    let InputReads { online, lifts, .. } = reads;
    let position_sent = if placement_blocked {
        eq_client_core::WorldPosition {
            heading,
            ..accepted.position
        }
    } else {
        world_position(position.to_array(), heading)
    };
    // The sample names the lift that carried the origin, or the one under
    // the landing; only the one under the landing carries the next pass.
    let (support, under) = request_support(ride, world, *lifts, landing);
    let sample_state = frame::SampleStateFacts {
        placement_blocked,
        flying,
        swimming,
        surface: surface_selected,
    };
    let boat_under = if frame::probes_carrier_floor(sample_state) {
        controls.probe_carrier_floor(world, online.world(), landing, linked, now)
    } else {
        None
    };
    // The sample that walks off still removes the carrying motion from its
    // own budget. Only the floor under the landing carries the next pass.
    let boat_sample = boat
        .map(|riding| riding.sample)
        .or(boat_under.map(|(sample, _)| sample));
    let vertical_speed = match frame::vertical_speed(sample_state, shore.is_some()) {
        frame::VerticalSpeed::Surface => surface_plan
            .as_ref()
            .filter(|p| !p.wet)
            .map(|p| p.clock.velocity().units_per_second().1),
        frame::VerticalSpeed::Unsent => None,
        frame::VerticalSpeed::Own => own_vertical_speed(controls.vertical.airborne.as_ref()),
    };
    let sample = frame::SampleFacts {
        state: sample_state,
        entering,
        shoreline: shore.is_some(),
        boat: boat_sample.is_some(),
        lift: support.is_some(),
    };
    let dry_pose = frame::dry_pose(sample);
    let led = surface_plan
        .filter(|_| surface_selected)
        .map_or(delta, |plan| plan.led);
    // Less than the guard's own rounding turns nothing.
    let turned = (landing - feet - led).with_y(0.0).length() > 0.01;
    Built {
        position_sent,
        support,
        under,
        sample_state,
        boat_under,
        boat_sample,
        vertical_speed,
        sample,
        dry_pose,
        turn: proposed.turn
            && support.is_none()
            && boat_sample.is_none()
            && vertical_speed.is_none(),
        deflected: mode == MovementMode::Swim && turned,
    }
}

/// Keeps the poses that reached the endpoint, and gives what the request
/// carries beside the sample and whether the landing is in water a body
/// can swim in.
fn load(
    found: &Found,
    step: &Step,
    built: &Built,
    poses: &mut pose::Path,
    (swim_capture, strides): (Option<owned_swim::Capture>, bool),
) -> (Cargo, bool) {
    let Ready { now, swimming, .. } = *found.before.settled;
    let Placed {
        body,
        camera,
        accepted,
        carry: Carry {
            carried_position,
            origin,
            ..
        },
        ..
    } = *found.before.placed;
    let Aim { span, shown, .. } = *found.before.aimed;
    let Swum {
        native_wet_input, ..
    } = *found.swum;
    let world = found.launched.world(found.before.placed);
    let Step {
        mode,
        delta,
        landing,
        position,
        heading,
        ..
    } = *step;
    let Built {
        position_sent,
        sample,
        dry_pose,
        ..
    } = *built;
    // Retain only the path that reached this exact, unclipped endpoint.
    // Actor origins and collision feet differ by the existing model offset.
    // A stride shows the fall into water too, a frame of it at a time.
    if (dry_pose || strides) && position == landing + Vec3::Y * body.feet_offset {
        poses.origins(body.feet_offset, origin, position, span);
    } else {
        poses.clear_positions();
    }
    let history = poses.history(carried_position, position_sent);
    let landing_wet = world.in_swimmable_water(landing, body.height);
    let swim_controls = swim_capture
        .filter(|_| frame::owned_swim(sample, mode == MovementMode::Swim, landing_wet))
        .and_then(|capture| capture.finish(heading));
    if swimming {
        trace!(target: "eq_client_render::motion::swim", basis = ?accepted.position,
            proposed = ?position_sent, dt = span, ?mode, input_ledger = ?swim_controls,
            raw_renderer_delta = ?delta, resolved_renderer_delta = ?(position - origin),
            native_renderer_input = ?native_wet_input, control_eq_heading = shown,
            physical_sample_time = ?now,
            body_look_pitch = camera.look_pitch(),
            verdict = "proposed", "Ordinary swim proposal before local worker validation");
    }
    (
        Cargo {
            history,
            swim_controls,
        },
        landing_wet,
    )
}

/// Sends the request and gives the stamp it budgets from, with the
/// request where the swim owner keeps it. None where the send was
/// refused: the fall and the wet velocity are put back and the frame
/// ends there.
fn post(
    reads: &InputReads,
    writes: &mut InputWrites,
    found: &Found,
    step: &Step,
    built: &Built,
    shore: Option<&shoreline::Proposal>,
    cargo: Cargo,
) -> Option<(Instant, Option<Stamped<MovementRequest>>)> {
    let Cargo {
        history,
        swim_controls,
    } = cargo;
    let Ready { now, .. } = *found.before.settled;
    let SurfaceRollback {
        wet: surface_before_wet,
        ..
    } = found.swum.rollback;
    let surface_before_airborne = &found.swum.rollback.airborne;
    let previous_airborne = &found.launched.previous_airborne;
    let InputReads { online, .. } = reads;
    let InputWrites {
        outbox, controls, ..
    } = writes;
    let Step {
        mode,
        surface_selected,
        ..
    } = *step;
    let Built {
        position_sent,
        support,
        boat_sample,
        vertical_speed,
        turn,
        deflected,
        ..
    } = *built;
    // A stride tells the session of its steps by itself.
    if controls.stride.is_some() {
        return Some((now, None));
    }
    let owned_swim = swim_controls.is_some();
    let mut owned_request = None;
    let mut created = now;
    let sent = outbox.post(online.world(), |stamp| {
        // Shoreline physics already ended at the observed frame. Its next
        // request must budget from that same tick, even if planning was slow.
        created = if frame::budgets_from_now(surface_selected, boat_sample.is_some(), owned_swim) {
            now
        } else {
            shore.as_ref().map_or(stamp.created, |plan| plan.created)
        };
        let request = Stamp {
            session_id: stamp.session_id,
            created,
        }
        .on(MovementRequest {
            mode,
            position: position_sent,
            heading: found.launched.heading_update(mode, found.led),
            support: boat_sample
                .map(Support::Spawn)
                .or(support.map(Support::Door)),
            vertical_speed,
            history,
            // Whatever else moves the body leaves a seated player seated.
            asked: found.swum.moved.direction != Vec3::ZERO,
            deflected,
        });
        match swim_controls {
            Some(controls) => {
                owned_request = Some(request.clone());
                ClientCommand::Step(request.map(|request| StepCommand::Swim {
                    request,
                    controls: Box::new(controls),
                }))
            }
            // The program's keys neither move nor turn a seated player
            // (eqgame.exe 0x4a1e42, 0x4a1e50): the session keeps its point.
            None if turn => ClientCommand::Step(request.map(|request| StepCommand::Turn {
                heading: request.position.heading,
                update: request.heading,
            })),
            None => ClientCommand::Step(request.map(StepCommand::Move)),
        }
    });
    if let Err(reason) = sent {
        controls.vertical.airborne = if surface_selected {
            surface_before_airborne.clone()
        } else {
            previous_airborne.clone()
        };
        if surface_selected || owned_swim {
            controls.water.wet = surface_before_wet;
        }
        controls.send_failed(reason);
        controls.sample.held = Some(Held::Refused);
        return None;
    }
    Some((created, owned_request))
}

/// Queues the automatic return to standing on the move just sent.
fn stand(reads: &InputReads, writes: &mut InputWrites, found: &Found, sent: &Sent) {
    let Entered { client, flying, .. } = *found.before.entered;
    let Ready { posture, now, .. } = *found.before.settled;
    let Placed {
        body,
        placement_blocked,
        ..
    } = *found.before.placed;
    let Aim { span, .. } = *found.before.aimed;
    let world = found.launched.world(found.before.placed);
    let InputReads {
        online, mounted, ..
    } = reads;
    let InputWrites {
        outbox, controls, ..
    } = writes;
    let Step {
        mode,
        delta,
        landing,
        jumped,
        refused,
        position,
        ..
    } = sent.step;
    // Native return tests the successful move's candidate, not its retained
    // origin before the sweep (0x48bd31..0x48be35). A higher next floor can
    // fail 2S+r even when the approach origin passed it. Queue after the
    // move succeeds; a jump has already made its one stand decision.
    if frame::automatic_return(frame::ReturnFacts {
        flying,
        placement_blocked,
        jumped,
        refused: refused.is_some(),
        ducking: posture == Some(eq_client_core::PostureState::Ducking),
    }) && let Err(reason) = controls.vertical.headroom.drive(
        client,
        online.world(),
        world,
        body,
        *mounted,
        *outbox,
        now,
        Some(position),
        Some(headroom::StandingPath {
            displacement: delta,
            seconds: span,
            diagonal: matches!(mode, MovementMode::GroundedDiagonal(_)),
            lift: headroom::walking_lift(
                client,
                online.world(),
                body,
                raised_walk(
                    world,
                    landing,
                    body.height,
                    Some(eq_client_core::PostureState::Standing),
                ),
            ),
        }),
    ) {
        // Keep the submitted move and retry posture on a later candidate.
        debug!(target: "eq_client_render::motion::send", ?reason, "Automatic return could not be queued");
    }
}

/// Tells the shoreline of the sample, keeps the state a refused water
/// entry puts back, and carries velocity into and out of the water.
fn water(controls: &mut Controls, found: &Found, sent: &Sent, shore: Option<shoreline::Proposal>) {
    let Placed {
        carry: Carry { origin, .. },
        ..
    } = *found.before.placed;
    let Aim { span, .. } = *found.before.aimed;
    let Swum { wet_travel, .. } = *found.swum;
    let SurfaceRollback {
        wet: surface_before_wet,
        ..
    } = found.swum.rollback;
    let previous_airborne = &found.launched.previous_airborne;
    let Step {
        mode,
        landing,
        position,
        entering,
        ..
    } = sent.step;
    let Built { sample_state, .. } = sent.built;
    let Sent {
        landing_wet,
        created,
        ..
    } = *sent;
    controls.water.shoreline.sent(mode, shore, created);
    if entering {
        controls.water.water_entry_rollback = Some(WaterEntryRollback {
            airborne: previous_airborne.clone(),
            wet: surface_before_wet,
        });
    }
    // The velocity the body enters water with: the fall's own, where it
    // falls, so a wall that stopped the move doesn't stop it (the program
    // keeps it and damps it, read R33). This sample's travel elsewhere.
    let entry_velocity = controls
        .vertical
        .airborne
        .as_ref()
        .filter(|airborne| airborne.velocity() != 0.0 || airborne.drift() != Vec3::ZERO)
        .map(|airborne| (airborne.drift(), airborne.velocity()));
    if frame::water_ends_fall(
        sample_state,
        entering,
        matches!(mode, MovementMode::Shoreline(_)),
    ) && let Some(airborne) = controls.vertical.airborne.as_mut()
    {
        airborne.reset();
    }
    match frame::wet_carry(sample_state, entering, wet_travel.is_some(), landing_wet) {
        frame::WetCarry::Enters => {
            // The program keeps the velocity a body enters water with and damps
            // it (read R33): a falling body brings its fall's velocity in, so a
            // wall that stopped the move doesn't stop it; otherwise this
            // sample's travel. The next stroke holds it to the water's caps,
            // where the program would damp it down instead (recording
            // checklists 6.483 and 6.483b).
            let moved = (position - origin) / span.max(f32::EPSILON);
            let (across, up) = entry_velocity.unwrap_or((moved, moved.y));
            controls.water.wet =
                eq_client_core::movement::water::WetVelocity::from_units_per_second(
                    [across.x, across.z],
                    up,
                );
        }
        frame::WetCarry::Leaves => {
            // The origin left the water: the program's next step is ordinary
            // falling, carrying the wet velocity on with no input (read R33).
            let ([x, z], y) = controls.water.wet.units_per_second();
            if let Some(airborne) = controls.vertical.airborne.as_mut() {
                airborne.carry_from_water(y, Vec3::new(x, 0.0, z), landing.y);
            }
            controls.water.wet = eq_client_core::movement::water::WetVelocity::default();
        }
        frame::WetCarry::Keeps => {}
    }
}

/// Keeps the sample's travel and stamp, and tells the surface clock of a
/// plan that was sent or tracked.
fn surface(controls: &mut Controls, found: &Found, sent: &Sent, surface_plan: Option<SurfacePlan>) {
    let Entered { session_id, .. } = *found.before.entered;
    let Ready { now, .. } = *found.before.settled;
    let Placed {
        body,
        carry: Carry { origin, .. },
        ..
    } = *found.before.placed;
    let Step {
        delta,
        surface_selected,
        position,
        ..
    } = sent.step;
    let Built { position_sent, .. } = sent.built;
    let Sent { created, .. } = *sent;
    controls.sample.recent.record(now, delta, position - origin);
    // The host's movement session budgets each sample from the previous
    // request's stamp to this one's, so the next span runs from the stamp.
    controls.sample.last_sent = Some(created);
    if let Some(mut plan) = surface_plan {
        // Passive whole-wet tracking must match the untouched ordinary API
        // state exactly; its command and follow-up remain the old path.
        if (surface_selected || plan.clock.ordinary_velocity(controls.water.wet))
            && let Some(id) = session_id
        {
            controls.water.surface.sent(
                id,
                created,
                position_sent,
                body.feet_offset,
                plan,
                surface_selected,
            );
        } else {
            debug!(
                target: "eq_client_render::motion::swim",
                "Surface clock declined: the ordinary wet velocity left its passive track"
            );
            controls
                .water
                .surface
                .declined(eq_client_core::movement::SurfaceDecline::Context);
        }
    }
}

/// Keeps the sample's span, poses, carriers and the yaw it sent.
fn remember(controls: &mut Controls, found: &Found, sent: &Sent, mut poses: pose::Path) {
    let Ready {
        heading_snapshots,
        mouse_aim,
        ..
    } = *found.before.settled;
    let Placed {
        placement_blocked,
        carry: Carry { origin, .. },
        ..
    } = *found.before.placed;
    let Aim {
        span,
        mouse_step,
        mouse_snapshot,
        ..
    } = *found.before.aimed;
    let Led { follow_heading, .. } = *found.led;
    let MotionInput {
        turn,
        preserve_facing,
        ..
    } = found.swum.moved;
    let Launched { direction, .. } = *found.launched;
    let Step { mode, position, .. } = sent.step;
    let Built {
        position_sent,
        under,
        boat_under,
        boat_sample,
        sample,
        dry_pose,
        ..
    } = sent.built;
    let Sent { created, .. } = *sent;
    controls.sample.sent_span = span;
    // On a lift or a deck only the velocities are left of the path.
    let carried = sample.boat || sample.lift;
    poses.moved_by(
        found.swum.moved.forward(),
        (position - origin) / span.max(f32::EPSILON),
    );
    controls.display.sample_pose =
        (dry_pose || carried || controls.stride.is_some()).then_some(poses);
    controls.carrier.riding = under.map(|door| (door, created, position.y));
    if controls.stride.is_none() {
        controls.carrier.boat_pending = Some((
            created,
            boat_under.map(|(sample, pose)| boats::Riding {
                sample,
                pose,
                position: position_sent,
            }),
        ));
    }
    debug!(target: "eq_client_render::motion::boats", support = ?boat_sample, linked = ?controls.carrier.boat, "Carrier floor sweep");
    controls.turn.sent_yaw = frame::sent_yaw(frame::SentYawFacts {
        mouse_snapshot: mouse_snapshot.is_some(),
        mouse_aim: mouse_aim.is_some(),
        following: follow_heading.is_some(),
        heading_snapshots,
        diagonal: matches!(mode, MovementMode::GroundedDiagonal(_)),
        in_place: Vec2::new(direction.x, direction.z) == Vec2::ZERO || preserve_facing,
        turning: turn != 0.0 || controls.turn.released_turn != 0.0,
    });
    controls.turn.mouse_turn -= mouse_step;
    controls.turn.released_turn = 0.0;
    controls.sample.held = placement_blocked.then_some(Held::PlacementBlocked);
}

/// Reports the landing of a fall the sample ended.
fn fall(reads: &InputReads, writes: &mut InputWrites, found: &Found, sent: &Sent) {
    let Entered { client, .. } = *found.before.entered;
    let Placed {
        body,
        placement_blocked,
        ..
    } = *found.before.placed;
    let world = found.launched.world(found.before.placed);
    let InputReads { online, qol, .. } = reads;
    let InputWrites {
        outbox,
        controls,
        said,
        ..
    } = writes;
    let Step { position, .. } = sent.step;
    // A landing's damage follows the sample that lands.
    if !placement_blocked
        && let Some(fall) = controls
            .vertical
            .airborne
            .as_mut()
            .and_then(AirborneController::take_landing)
    {
        if controls.stride.is_some() {
            super::stride::land(controls, fall);
            return;
        }
        controls.vertical.unreported = observe_landing(
            fall,
            client,
            world,
            position - Vec3::Y * body.feet_offset,
            online.world(),
            *outbox,
            qol,
            said,
        );
    }
}

/// Keeps whether the sample moves and the facing still owed, waits on
/// the session's answer, and shows the step at once where it may.
fn preview(
    reads: &InputReads,
    controls: &mut Controls,
    found: &Found,
    sent: &Sent,
    first_sample: bool,
) {
    let Entered { session_id, .. } = *found.before.entered;
    let Placed {
        drawn,
        carry: Carry { origin, .. },
        ..
    } = *found.before.placed;
    let Aim {
        current_heading,
        mouse_snapshot,
        ..
    } = *found.before.aimed;
    let Led { follow_heading, .. } = *found.led;
    let InputReads { keys, .. } = reads;
    let Step {
        mode,
        position,
        facing,
        heading,
        ..
    } = sent.step;
    let Built {
        position_sent,
        sample,
        ..
    } = sent.built;
    let Sent { created, .. } = *sent;
    let moved = frame::sample_moves(
        position.distance_squared(origin) > 0.000_001,
        mouse_snapshot.is_some(),
        (heading - current_heading).abs() > f32::EPSILON,
    );
    // Until the heading sent reaches the facing, the model shows the facing.
    controls.turn.facing = (arc(heading, facing).abs() > 0.01).then_some(facing);
    if controls.stride.is_some() {
        stride(reads, controls, found, sent, moved);
        return;
    }
    controls.sample.moving = moved;
    controls.wait_for(session_id, created, PendingKind::Move);
    // The session measures the sample after one it refused from further back,
    // so that one is told at no speed.
    if controls.sample.refused.is_none() {
        // It measures from stamp to stamp, and this one's may be made well
        // after its frame began.
        let late = created.saturating_duration_since(found.before.settled.now);
        let interval = found.before.aimed.since_sent + late;
        // Only the session knows when it started counting the first step.
        // Bound the speed passed to ground frames by its longest interval.
        // Never speed up a step after a longer wait at rest.
        let seconds = if first_sample {
            interval.max(super::MAX_CYCLE_DURATION)
        } else {
            interval
        }
        .as_secs_f32();
        let name = super::stride::Name::of(mode, found.launched.speed, found.swum.moved.diagonal);
        controls.sample.pace = ((position - origin).with_y(0.0) / seconds.max(f32::EPSILON))
            .clamp_length_max(name.fastest());
    }
    // First-frame feedback uses the same resolved endpoint as the queued
    // request. Keep special transport/support frames on their existing
    // accepted-only path; none of their custody or physics is predicted here.
    let grounded = matches!(
        mode,
        MovementMode::Forward
            | MovementMode::Backward
            | MovementMode::Walk
            | MovementMode::Strafe(_)
            | MovementMode::GroundedDiagonal(_)
    );
    let preview_eligible = frame::previews(frame::PreviewFacts {
        sample,
        boating: controls.carrier.visual_boat.is_some() || controls.carrier.boat.is_some(),
        riding: controls.carrier.riding.is_some(),
        grounded,
        // A fall waits for no answer either, so a jump's way down is drawn
        // on the same clock as its rise.
        falling: mode == MovementMode::Fall,
    });
    controls.sample.release_sample = frame::own_ground_step(
        preview_eligible && grounded,
        follow_heading.is_some(),
        keys.script_routing(),
    );
    if preview_eligible {
        controls.preview_sample(session_id, created, *drawn, position_sent);
    }
}

/// Hands a stride the step it took.
fn stride(reads: &InputReads, controls: &mut Controls, found: &Found, sent: &Sent, moved: bool) {
    let Placed {
        drawn,
        carry: Carry { origin, .. },
        ..
    } = *found.before.placed;
    let Step {
        mode,
        jumped,
        entering,
        ..
    } = sent.step;
    let Built {
        position_sent,
        support,
        boat_under,
        boat_sample,
        vertical_speed,
        ..
    } = sent.built;
    if controls
        .turn
        .mouse_heading
        .is_some_and(|heading| arc(heading, position_sent.heading) == 0.0)
    {
        controls.turn.mouse_heading = None;
    }
    // A step ends where it meets a zone line, and the crossing is asked for
    // from the place the session has: the player waits there, or a thin line
    // would be behind them before the session heard of it.
    let in_line = |at| reads.online.regions.zone_line_at(at).is_some();
    let met_line =
        !in_line(origin.to_array()) && in_line(eq_client_core::render_position(position_sent));
    super::stride::take(
        controls,
        *drawn,
        (found.before.settled.now, reads.delta),
        &super::stride::Taken {
            name: super::stride::Name::of(mode, found.launched.speed, found.swum.moved.diagonal),
            from: origin,
            to: position_sent,
            heading: found.launched.heading_update(mode, found.led),
            asked: found.swum.moved.direction != Vec3::ZERO,
            moved,
            support,
            boat_sample,
            boat: boat_under.map(|(sample, pose)| boats::Riding {
                sample,
                pose,
                position: position_sent,
            }),
            vertical_speed,
            jumped,
            entered: entering || met_line,
        },
    );
}
