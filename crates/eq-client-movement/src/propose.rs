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
    TURN_RATE, Vec2, Vec3, frame, headroom, melee, stop_at_zone_line, trace, trace_contact,
    trace_proposal, turn_cap, turn_toward, world_position,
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
        carry: Carry {
            origin, feet, boat, ..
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
    let still = keeps_still(controls, before, launched, mode, delta);
    // The program's keys neither move nor turn a seated player (eqgame.exe
    // 0x4a1e42, 0x4a1e50), so off a boat a seated sample is a turn.
    let turn = still && boat.is_none() && seated(reads) && controls.seat_turns();
    let position = if still { origin } else { position };
    let (facing, heading) = face(reads, controls, before, led, swum, launched, mode);
    let (position, taken) = within(
        controls,
        before,
        led,
        swum,
        launched,
        &End {
            mode,
            position,
            heading,
            jumped,
        },
    );
    // A fall the session has no room for yet has not begun.
    if !taken {
        mode = MovementMode::Forward;
    }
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

/// Whether the step leaves the body where it is. A body at rest before the
/// step and after it, asked to go nowhere and carried by no lift, keeps the
/// point it has. Resting it again would only move it by the floor query's own
/// rounding, a millimetre or two on a slope, and each such move owes a stop
/// that makes the next. On a boat that point is where the boat has carried it,
/// so the sample reports the boat's travel and nothing of the body's own.
fn keeps_still(
    controls: &Controls,
    before: &Before,
    launched: &Launched,
    mode: MovementMode,
    delta: Vec3,
) -> bool {
    delta == Vec3::ZERO
        && mode == MovementMode::Forward
        && before.placed.carry.ride.carried.is_none()
        && !launched.moving.airborne
        && controls
            .vertical
            .airborne
            .as_ref()
            .is_none_or(|body| body.velocity() == 0.0 && body.peak().is_none())
}

/// Where a step would end.
struct End {
    mode: MovementMode,
    position: Vec3,
    heading: f32,
    jumped: bool,
}

/// The part of a stride's step the session takes with what it has not been
/// told yet, and whether it takes any: all of it, but where the player
/// climbed or came farther since than any movement does.
fn within(
    controls: &mut Controls,
    before: &Before,
    led: &Led,
    swum: &Swum,
    launched: &Launched,
    end: &End,
) -> (Vec3, bool) {
    let End {
        mode,
        position,
        heading,
        jumped,
    } = *end;
    let origin = before.placed.carry.origin;
    let run = controls.granted.speed.unwrap_or(0.0);
    let rises = controls
        .vertical
        .airborne
        .as_ref()
        .is_some_and(|airborne| airborne.velocity() > 0.0)
        || before.placed.carry.ride.carried.is_some();
    let Some(stride) = controls.stride.as_mut() else {
        return (position, true);
    };
    let share = stride.share(
        &super::stride::Asked {
            name: super::stride::Name::of(mode, launched.speed, swum.moved.diagonal),
            from: origin,
            to: world_position(position.to_array(), heading),
            run,
            climb: (!rises).then(|| launched.moving.physics.reach()),
            heading: launched.heading_update(mode, led),
            jumps: jumped,
        },
        before.settled.now,
    );
    let taken = share > 0.0 || rises;
    if !taken {
        controls
            .vertical
            .airborne
            .clone_from(&launched.previous_airborne);
    }
    let position = if share < 1.0 {
        let cut = origin.lerp(position, share);
        // Only the way across is cut: a jump keeps its rise.
        if rises { cut.with_y(position.y) } else { cut }
    } else {
        position
    };
    (position, taken)
}

/// Whether the player sits.
fn seated(reads: &InputReads) -> bool {
    let world = reads.online.world();
    world
        .player()
        .and_then(|player| world.posture(player.spawn_id))
        == Some(eq_client_core::PostureState::Sitting)
}

/// Whether a walk along a route that comes from `feet` to `landing` gets on
/// ducked. What hangs lower than the body itself stops it before its headroom
/// is asked. A route knows that the way goes on there, and ducks where that gets
/// the walker further by most of a step `across`, or up a ladder from under what
/// stopped it there. One that falls has no way to go on along.
fn ducks_on(
    world: &eq_client_core::movement::CollisionWorld,
    height: f32,
    body: Option<&eq_client_core::movement::AirborneController>,
    [feet, landing, across]: [Vec3; 3],
    ducked: impl FnOnce() -> Option<Vec3>,
) -> bool {
    /// The least share of a push that is a step: the steepest ladder that
    /// slides anybody up makes this much of it.
    const STILL: f32 = 0.01;
    const UP: f32 = 0.1;
    if body.is_some_and(|body| body.peak().is_some()) {
        return false;
    }
    if body.is_some_and(eq_client_core::movement::AirborneController::on_ladder) {
        let still = STILL * across.length();
        return landing.distance(feet) < still
            && ducked().is_some_and(|ducked| ducked.y > still)
            && world
                .body_segment(feet, Vec3::Y * UP, height)
                .is_some_and(|end| end.y - feet.y < UP / 2.0);
    }
    let gained = (landing - feet).dot(across) + across.length_squared() / 2.0;
    gained < across.length_squared() && ducked().is_some_and(|ducked| ducked.dot(across) > gained)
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
        landing,
        ref shore,
        ..
    } = *landed;
    let Entered { client, .. } = *before.entered;
    let Ready {
        posture,
        swimming,
        now,
        ..
    } = *before.settled;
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
    let airborne = launched.previous_airborne.as_ref();
    let world = launched.world(before.placed);
    let InputReads {
        online,
        auto_duck,
        auto_stand,
        mounted,
        ..
    } = reads;
    let tests_duck_step = crate::generations::installed(client).tests_duck;
    // A walk along a route has nobody at the keys to duck for it.
    let ducks = *auto_duck || reads.keys.script_routing();
    // Titanium reads AllowAutoDuck here. AllowAutoStand belongs to
    // starting movement from a sitting posture.
    let posture_option = if crate::generations::installed(client).duck_reads_auto_duck {
        ducks
    } else {
        *auto_stand
    };
    let ducking = posture == Some(eq_client_core::PostureState::Ducking);
    let across = delta.with_y(0.0);
    let ducked_step = || {
        headroom::ducked_step(
            client,
            online.world(),
            world,
            body,
            feet,
            delta,
            span,
            airborne,
            *mounted,
        )
    };
    let step = [feet, landing, across];
    let hung = || {
        reads.keys.script_routing()
            && refused.is_none()
            && !swimming
            && shore.is_none()
            && !jumped
            && !ducking
            && across != Vec3::ZERO
            && ducks_on(world, body.height, airborne, step, ducked_step)
    };
    if frame::arms_auto_duck(
        frame::AutoDuckFacts {
            allowed: ducks,
            refused: refused.is_some(),
            jumped,
            moves: across != Vec3::ZERO,
            tests_step: tests_duck_step,
            ducking,
        },
        || ducked_step().is_some_and(|ducked| ducked.dot(across) > 0.0),
    ) || hung()
    {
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
            let rate = standing_rate(reads, controls, speed);
            controls.vertical.headroom.remember_standing_rate(rate);
        }
    }
}

/// The fastest the player goes standing. The current grant is still standing
/// here. Its observed rate envelope is kept before Duck replaces it with
/// half-walk rates. This extends posture queries only; the worker remains the
/// sole authority for every subsequent movement speed and sample.
fn standing_rate(reads: &InputReads, controls: &Controls, speed: f32) -> f32 {
    let factor = controls
        .choices
        .movement_options
        .run_speed_multiplier
        .factor();
    let grant = reads
        .online
        .world()
        .motion()
        .unwrap_or_else(|| controls.speeds());
    [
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
    .fold(0.0_f32, f32::max)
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
    } else if let Some((heading, _)) =
        diagonal_heading.filter(|_| matches!(mode, MovementMode::GroundedDiagonal(_)))
    {
        // The sample goes by this heading, so it ends at it.
        return (heading, heading);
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
    } else if mouse_steering {
        steered_heading
    } else if Vec2::new(direction.x, direction.z) == Vec2::ZERO || preserve_facing {
        let cap = turn_cap(online.world().player().map_or(0, |player| player.race));
        controls
            .turn
            .sampled_heading(now, shown + controls.turn.released_turn, turn, span, cap)
    } else {
        eq_client_core::world_heading(direction.x.atan2(direction.z))
    };
    let held = controls.turn.key_facing.as_ref();
    let guided = match held.and_then(|facing| facing.source.as_ref()) {
        None => frame::Guided::Not,
        Some(crate::key_turn::Source::Script(_)) if before.settled.route_snaps => {
            frame::Guided::Snapping
        }
        Some(_) => frame::Guided::Turning,
    };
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

#[cfg(test)]
mod tests {
    use super::{Vec3, ducks_on};
    use eq_client_core::movement::{
        AirborneController, CollisionWorld, MotionStep, PROVISIONAL_PHYSICS,
    };

    #[test]
    fn a_body_that_falls_is_asked_for_no_duck_where_its_way_along_is_shut() {
        let ground = [[-50.0, 0.0, -50.0], [0.0, 0.0, 90.0], [50.0, 0.0, -50.0]];
        let world = CollisionWorld::new([ground]).unwrap();
        let feet = Vec3::Y * 40.0;
        let along = Vec3::X * 0.5;
        // A way that only a ducked body has.
        let asks = |body: Option<&AirborneController>| {
            ducks_on(&world, 6.0, body, [feet, feet, along], || Some(along))
        };
        let mut body = AirborneController::default();
        assert!(asks(None) && asks(Some(&body)));
        let step = MotionStep {
            horizontal: Vec3::ZERO,
            jump: false,
            seconds: 0.05,
            height: 6.0,
        };
        body.step(&world, feet, PROVISIONAL_PHYSICS, step);
        assert!(body.peak().is_some());
        assert!(!asks(Some(&body)));
    }
}
