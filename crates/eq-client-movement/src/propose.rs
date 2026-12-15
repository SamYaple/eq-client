//! The input system's thirteenth phase: the sample a step proposes. The
//! auto-duck is armed, the origin stops at a zone line, the facing and
//! the heading sent are chosen, and melee positioning's step is held back
//! from a crossing.

use super::aim::Aim;
use super::enter::Entered;
use super::land::Landed;
use super::launch::Launched;
use super::lead::Led;
use super::place::{Carry, Placed};
use super::ready::Ready;
use super::wet::Swum;
use super::{
    Before, Controls, Held, InputReads, InputWrites, JumpPosture, MotionInput, MovementMode,
    TURN_RATE, TURN_STEPS_PER_SECOND, Vec2, Vec3, frame, headroom, melee, ramped_turn,
    stop_at_zone_line, trace, trace_contact, trace_proposal, turn_cap, turn_toward,
};

/// The sample a step proposes.
pub(crate) struct Proposed {
    /// The step, with a shoreline plan the zone line clipped finished.
    pub landed: Landed,
    /// The origin the sample proposes.
    pub position: Vec3,
    /// The step takes a dry body into water it can swim in.
    pub entering: bool,
    /// The heading the body faces.
    pub facing: f32,
    /// The heading the sample sends.
    pub heading: f32,
    /// The sample only faces its heading at the point the player has: a
    /// seated player's turn, which is sent with no point.
    pub turn: bool,
}

/// Arms the auto-duck, stops the origin at a zone line, chooses the
/// facing and the heading, and holds melee positioning's step back from a
/// crossing, in the order the system always had it. None means the frame
/// ends here, with `Controls::sample.held` saying why.
pub(crate) fn propose(
    reads: &InputReads,
    writes: &mut InputWrites,
    before: &Before,
    led: &Led,
    swum: &Swum,
    launched: &Launched,
    landed: Landed,
) -> Option<Proposed> {
    let InputWrites { controls, .. } = writes;
    duck(reads, controls, before, launched, &landed);
    let Landed {
        delta,
        mut shore,
        poses,
        landing,
        mut mode,
        jumped,
        surface_plan,
        surface_selected,
        refused,
    } = landed;
    let Ready {
        water_enabled,
        swimming,
        ..
    } = *before.settled;
    let Placed {
        body,
        placement_blocked,
        carry:
            Carry {
                origin,
                feet,
                boat,
                ride,
                ..
            },
        ..
    } = *before.placed;
    let Aim {
        since_sent, span, ..
    } = *before.aimed;
    let Led { melee_step, .. } = *led;
    let Launched { speed, .. } = *launched;
    let world = launched.world(before.placed);
    let InputReads { online, .. } = reads;
    let position = if placement_blocked {
        origin
    } else {
        stop_at_zone_line(online.regions, origin, landing + Vec3::Y * body.feet_offset)
    };
    // The program's keys neither move nor turn a seated player (eqgame.exe
    // 0x4a1e42, 0x4a1e50): the body is not rested again. A seated player
    // asked to go nowhere, whom no lift carries and who stood before the
    // step and stands after it, keeps the point it has: on a boat that is
    // where the boat has carried them, so the sample reports the boat's
    // travel and nothing of their own. Off a boat the sample is a turn. One
    // who falls is in the air before the step or after it, and goes on.
    let still = delta == Vec3::ZERO
        && mode == MovementMode::Forward
        && ride.carried.is_none()
        && !ride.sinking
        && stands(launched.previous_airborne.as_ref())
        && stands(controls.vertical.airborne.as_ref())
        && seated(reads);
    let turn = still && boat.is_none() && controls.seat_turns();
    let position = if still { origin } else { position };
    if let Some(plan) = shore.as_mut()
        && position.distance_squared(landing + Vec3::Y * body.feet_offset) > 1e-8
    {
        plan.finish();
        mode = MovementMode::Shoreline(plan.trace);
    }
    let entering = !placement_blocked
        && !surface_selected
        && water_enabled
        && !swimming
        && world.in_swimmable_water(position - Vec3::Y * body.feet_offset, body.height);
    let (facing, heading) = face(reads, controls, before, led, swum, launched, mode);
    trace_proposal(mode, delta, position - origin, heading, facing);
    crossing(reads, controls, before, led, launched, position)?;
    if melee_step.is_some() {
        #[cfg(any(test, feature = "testing"))]
        {
            controls.test.melee.proposals += 1;
        }
        trace!(target: "eq_client_render::motion::melee", sample_seconds = span,
            elapsed_since_send = since_sent.as_secs_f64(), granted_run_speed = ?controls.granted.speed,
            selected_speed = speed, requested_horizontal = delta.with_y(0.0).length(),
            resolved_horizontal = (position - origin).with_y(0.0).length(), "Melee positioning proposal");
    }
    trace_contact(world, feet, delta, position - origin, body.height);
    Some(Proposed {
        landed: Landed {
            delta,
            shore,
            poses,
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
        turn,
    })
}

/// Whether a body stands on its floor. A body that can fall keeps its
/// controller while it stands: it is in the air only while the controller
/// has a peak since the feet left the ground, or a speed up or down. The
/// speed along the ground is no sign of it: the controller keeps that of
/// the last step while the feet are down, so a body that has just run
/// stands as surely as one that never moved.
fn stands(airborne: Option<&eq_client_core::movement::AirborneController>) -> bool {
    airborne.is_none_or(|airborne| airborne.peak().is_none() && airborne.velocity() == 0.0)
}

/// Whether the player sits.
fn seated(reads: &InputReads) -> bool {
    let world = reads.online.world();
    world
        .player()
        .and_then(|player| world.posture(player.spawn_id))
        == Some(eq_client_core::PostureState::Sitting)
}

/// Arms the auto-duck where a step under a low ceiling was refused or
/// would not pass, and keeps the standing rate for it.
fn duck(
    reads: &InputReads,
    controls: &mut Controls,
    before: &Before,
    launched: &Launched,
    landed: &Landed,
) {
    let Landed {
        delta,
        jumped,
        refused,
        ..
    } = *landed;
    let Entered { client, .. } = *before.entered;
    let Ready { posture, now, .. } = *before.settled;
    let Placed {
        body,
        carry: Carry { feet, .. },
        ..
    } = *before.placed;
    let Aim { span, .. } = *before.aimed;
    let Launched {
        speed,
        jump_posture,
        ..
    } = *launched;
    let previous_airborne = &launched.previous_airborne;
    let world = launched.world(before.placed);
    let InputReads {
        online,
        auto_duck,
        auto_stand,
        mounted,
        ..
    } = reads;
    let tests_duck_step = crate::generations::installed(client).tests_duck;
    // Titanium reads AllowAutoDuck here. AllowAutoStand belongs to
    // starting movement from a sitting posture.
    let posture_option = if crate::generations::installed(client).duck_reads_auto_duck {
        *auto_duck
    } else {
        *auto_stand
    };
    if frame::arms_auto_duck(
        frame::AutoDuckFacts {
            allowed: *auto_duck,
            refused: refused.is_some(),
            jumped,
            moves: Vec3::new(delta.x, 0.0, delta.z) != Vec3::ZERO,
            tests_step: tests_duck_step,
            ducking: posture == Some(eq_client_core::PostureState::Ducking),
        },
        || {
            headroom::duck_step_passes(
                client,
                online.world(),
                world,
                body,
                feet,
                delta,
                span,
                previous_airborne.as_ref(),
                *mounted,
            )
        },
    ) {
        let effective_posture = if jump_posture == JumpPosture::StandIfDucked {
            Some(eq_client_core::PostureState::Standing)
        } else {
            posture
        };
        controls.vertical.headroom_retry = controls.vertical.headroom.refused(
            client,
            online.world(),
            effective_posture,
            posture_option,
            now,
        );
        if controls.vertical.headroom_retry {
            // The current grant is still standing here. Retain its observed
            // rate envelope before Duck replaces it with half-walk rates.
            // This extends posture queries only; the worker remains the sole
            // authority for every subsequent movement speed and sample.
            let factor = controls
                .choices
                .movement_options
                .run_speed_multiplier
                .factor();
            let grant = online.world().motion().unwrap_or_else(|| controls.speeds());
            let rate = [
                grant.units_per_second.map(|rate| rate * factor),
                grant.walk_units_per_second.map(|rate| rate * factor),
                grant.backward_units_per_second,
                grant.strafe_units_per_second,
                grant.strafe_walk_units_per_second,
                Some(speed),
            ]
            .into_iter()
            .flatten()
            .filter(|rate| rate.is_finite() && *rate >= 0.0)
            .fold(0.0_f32, f32::max);
            controls.vertical.headroom.remember_standing_rate(rate);
        }
    }
}

/// The heading the body faces and the heading the sample sends: the turn
/// keys turn at their own rate, movement faces its direction unless the
/// mouse steers, and the sent heading follows the facing within the
/// sample's budget.
fn face(
    reads: &InputReads,
    controls: &Controls,
    before: &Before,
    led: &Led,
    swum: &Swum,
    launched: &Launched,
    mode: MovementMode,
) -> (f32, f32) {
    let Ready { now, .. } = *before.settled;
    let Aim {
        current_heading,
        span,
        mouse_steering,
        steered_heading,
        shown,
        ..
    } = *before.aimed;
    let Led { follow_heading, .. } = *led;
    let MotionInput {
        turn,
        preserve_facing,
        ..
    } = swum.moved;
    let Launched {
        direction,
        diagonal_heading,
        ..
    } = *launched;
    let melee_orbit = led
        .steering
        .as_ref()
        .and_then(|steering| steering.orbit.as_ref());
    let InputReads { online, .. } = reads;
    // The turn keys turn at their own rate. Camera-relative movement faces
    // its direction unless mouse-look is steering the body. The sent heading
    // follows the facing within the same sample budget as the position.
    let facing = if let Some(orbit) = melee_orbit {
        // Use the bearing of the actual bounded chord. The look-ahead can
        // already face beyond it when the held strafe interval was shorter.
        orbit.heading
    } else if let Some(facing) = controls
        .turn
        .key_facing
        .as_ref()
        .filter(|facing| facing.source.is_some() && !mouse_steering)
    {
        facing.heading
    } else if let Some(heading) = follow_heading {
        heading
    } else if let Some(facing) = controls
        .turn
        .key_facing
        .as_ref()
        .filter(|_| !mouse_steering)
    {
        facing.heading
    } else if matches!(mode, MovementMode::GroundedDiagonal(_)) {
        diagonal_heading
    } else if mouse_steering {
        steered_heading
    } else if Vec2::new(direction.x, direction.z) == Vec2::ZERO || preserve_facing {
        let cap = turn_cap(online.world().player().map_or(0, |player| player.race));
        // The frame a key goes down already turns at the first step.
        let held = controls.turn.turn_held.map_or(0.0, |(_, since)| {
            now.saturating_duration_since(since).as_secs_f32() + 1.0 / TURN_STEPS_PER_SECOND
        });
        (shown + controls.turn.released_turn + turn * ramped_turn(held - span, held, cap))
            .rem_euclid(512.0)
    } else {
        eq_client_core::world_heading(direction.x.atan2(direction.z))
    };
    let guided = controls
        .turn
        .key_facing
        .as_ref()
        .is_some_and(|facing| facing.source.is_some());
    let heading = if frame::heading_snaps(mouse_steering, follow_heading.is_some(), guided) {
        facing
    } else {
        turn_toward(current_heading, facing, TURN_RATE * span)
    };
    (facing, heading)
}

/// Holds melee positioning's step back from a zone line or a carrier it
/// would cross. None there: nothing was sent, and the frame ends.
fn crossing(
    reads: &InputReads,
    controls: &mut Controls,
    before: &Before,
    led: &Led,
    launched: &Launched,
    position: Vec3,
) -> Option<()> {
    let Placed {
        body,
        carry: Carry { origin, .. },
        ..
    } = *before.placed;
    let Led { melee_step, .. } = *led;
    let previous_airborne = &launched.previous_airborne;
    let world = launched.world(before.placed);
    let InputReads { online, .. } = reads;
    if melee_step.is_some()
        && let Some(reason) = melee::transition_reason(
            world,
            online.regions,
            origin,
            position,
            body.height,
            body.feet_offset,
        )
    {
        // This disposable assist proposal sent nothing. Keep ordinary manual
        // crossing, boarding and authoritative corrections on their own path.
        controls.vertical.airborne.clone_from(previous_airborne);
        controls.melee.suspend(reason);
        melee::held(reason);
        controls.sample.held = Some(Held::NoSpeed);
        return None;
    }
    Some(())
}
