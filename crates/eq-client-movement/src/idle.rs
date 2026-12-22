//! The input system's tenth phase: the walk's physics, the climb the
//! session's guard hears of, and the sample with nothing to move.

use super::aim::Aim;
use super::enter::Entered;
use super::lead::Led;
use super::place::{Carry, Placed};
use super::ready::Ready;
use super::steer::Steered;
use super::wet::Swum;
use super::{
    Before, ClientCommand, Controls, Held, InputReads, InputWrites, MotionCommand, MotionInput,
    MovementMode, MovementRequest, PendingKind, Stamp, StepCommand, Support, Vec2, Vec3,
    VerticalPhysics, arc, boats, frame, headroom, lift_under, physics, raised_walk, walking,
    world_position,
};

/// A sample that has something to move.
#[derive(Clone, Copy)]
pub(crate) struct Moving {
    /// The walk climbs edges: the body is not swept at its origin.
    pub raised: bool,
    /// The walk's physics for this sample.
    pub physics: VerticalPhysics,
    /// A jump or fall is under way, or the body's own step brings it down
    /// onto its floor.
    pub airborne: bool,
}

/// Works out the walk's physics, tells the session's guard the climb, and
/// ends the frame of a sample with nothing to move, in the order the
/// system always had it. None means the frame ends here, with
/// `Controls::sample.held` saying why.
pub(crate) fn idle(
    reads: &InputReads,
    writes: &mut InputWrites,
    before: &Before,
    led: &Led,
    swum: &Swum,
) -> Option<Moving> {
    let Entered { flying, .. } = *before.entered;
    let Ready {
        swimming,
        water_enabled,
        ..
    } = *before.settled;
    let Placed {
        placement_blocked,
        carry: Carry { feet, ride, .. },
        ..
    } = *before.placed;
    let Swum { wet_travel, .. } = *swum;
    let world = before.placed.world();
    let InputWrites { controls, .. } = writes;
    let (raised, physics) = vertical(reads, controls, before);
    let physics = if reads.levitating && !swimming && !flying {
        let origin = feet + Vec3::Y * before.placed.body.feet_offset;
        super::levitation::physics(
            physics,
            reads.online.world(),
            world,
            origin,
            swum.moved.direction != Vec3::ZERO,
        )
    } else {
        physics
    };
    climb(reads, writes, before, physics)?;
    let InputWrites { controls, .. } = writes;
    // A jump or fall keeps going after the keys are released, and a player
    // who may fall starts to where no ground is under them, as the server
    // can leave them after a move it makes (a `#goto` into the air).
    let airborne = frame::airborne(
        frame::AirborneFacts {
            placement_blocked,
            flying,
            swimming,
            sinking: ride.sinking,
        },
        controls.vertical.airborne.as_ref(),
        |body| {
            body.at_rest(
                world,
                feet,
                physics,
                before.placed.body.height,
                water_enabled,
            )
        },
    );
    // So does a heading sent that still turns toward the facing.
    // A wet body drifts and sinks with no input (0x4bfe0f, gravity in
    // water: reads R33 and R41 e), until it rests on the bottom.
    let drifting = wet_travel.is_some_and(|travel| {
        travel.length_squared() > 1e-10
            && (Vec2::new(travel.x, travel.z).length_squared() > 1e-8
                || travel.y > 0.0
                || world.support(feet).is_none())
    });
    if idles(controls, before, led, swum, airborne, drifting) {
        if controls.stride.is_some() {
            super::stride::rest(controls, before.settled.now);
            controls.sample.held = Some(Held::NoSpeed);
            return None;
        }
        headroom(reads, writes, before)?;
        floor(reads, writes, before)?;
        lift(reads, writes, before)?;
        let InputWrites { controls, .. } = writes;
        controls.sample.held = Some(if placement_blocked {
            Held::PlacementBlocked
        } else {
            Held::NoSpeed
        });
        return None;
    }
    Some(Moving {
        raised,
        physics,
        airborne,
    })
}

/// The walk's physics: whether it climbs edges, and the jump a hurt or
/// burdened player gets.
fn vertical(reads: &InputReads, controls: &Controls, before: &Before) -> (bool, VerticalPhysics) {
    let Entered { client, .. } = *before.entered;
    let Ready {
        posture,
        water_enabled,
        ..
    } = *before.settled;
    let Placed {
        body,
        carry: Carry { feet, .. },
        ..
    } = *before.placed;
    let world = before.placed.world();
    let InputReads { online, .. } = reads;
    // A ducking body, or one with its origin in liquid, is swept at its
    // origin (L = 0, 0x489a32), so only the floor sweep's climb holds; else
    // the walk climbs edges (6.482).
    let raised = raised_walk(world, feet, body.height, posture);
    // The origin is out of the water and the soles still in it.
    let leaving_water = raised && water_enabled && world.in_liquid(feet);
    let physics = walking(
        physics(client, online.world().zone_gravity()),
        client,
        body,
        online.world().player().map_or(0, |player| player.race),
        (raised, leaving_water),
    );
    // A hurt or burdened player jumps at the share of the speed the session
    // grants, as the program launches its jumps (0x4193c5).
    let physics = VerticalPhysics {
        jump_speed: physics.jump_speed * controls.granted.jump_factor,
        ..physics
    };
    (raised, physics)
}

/// Tells the session's guard the climb a step may take. None where the
/// send was refused: the frame ends there.
fn climb(
    reads: &InputReads,
    writes: &mut InputWrites,
    before: &Before,
    physics: VerticalPhysics,
) -> Option<()> {
    let Entered { client, .. } = *before.entered;
    let Placed {
        placement_blocked, ..
    } = *before.placed;
    let InputReads { online, .. } = reads;
    let InputWrites {
        outbox, controls, ..
    } = writes;
    // The session's guard counts a grounded climb by the body's own reach a
    // step, where the program's is read; it hears it at each admission and
    // whenever it changes, before any sample that climbs by it.
    if !placement_blocked
        && controls.vertical.airborne.is_some()
        && client.falls().is_some()
        && let Some(session) = online.world().session_id()
        && controls.vertical.climb_sent != Some((session, physics.reach()))
    {
        let per_step = physics.reach();
        if let Err(reason) = outbox.post(online.world(), |stamp| {
            ClientCommand::Motion(stamp.on(MotionCommand::ClimbReach { per_step }))
        }) {
            controls.send_failed(reason);
            controls.sample.held = Some(Held::Refused);
            return None;
        }
        controls.vertical.climb_sent = Some((session, per_step));
    }
    Some(())
}

/// Whether the sample has nothing to move.
fn idles(
    controls: &Controls,
    before: &Before,
    led: &Led,
    swum: &Swum,
    airborne: bool,
    drifting: bool,
) -> bool {
    let MotionInput {
        direction,
        turn,
        diagonal,
        ..
    } = swum.moved;
    let Steered {
        shoreline_active, ..
    } = *before.steered;
    let Aim {
        current_heading,
        mouse_step,
        mouse_snapshot,
        ..
    } = *before.aimed;
    let Led { follow_heading, .. } = *led;
    frame::idles(frame::IdleFacts {
        moves: direction != Vec3::ZERO,
        turns: turn != 0.0,
        release_turns: controls.turn.released_turn != 0.0,
        moving: controls.sample.moving,
        airborne,
        drifting,
        shoreline: shoreline_active,
        jumping: controls.vertical.jump.is_some(),
        facing_pending: controls.turn.facing.is_some(),
        // Reached is the old test as it stood, so a heading that is no
        // number still counts as pending.
        key_facing_pending: !controls.turn.key_facing.as_ref().is_none_or(|facing| {
            facing.source.is_none() || arc(current_heading, facing.heading).abs() <= f32::EPSILON
        }),
        mouse_turns: mouse_step != 0.0 || mouse_snapshot.is_some(),
        diagonal: diagonal.is_some(),
        follow_turning: follow_heading.is_some_and(|heading| arc(current_heading, heading) != 0.0),
    })
}

/// Stands a still player up under a ceiling that allows it. None where
/// the stand waits or its send was refused: the frame ends there.
fn headroom(reads: &InputReads, writes: &mut InputWrites, before: &Before) -> Option<()> {
    let Entered { client, flying, .. } = *before.entered;
    let Ready { now, .. } = *before.settled;
    let Placed {
        body,
        placement_blocked,
        carry: Carry { origin, feet, .. },
        ..
    } = *before.placed;
    let Aim { span, .. } = *before.aimed;
    let world = before.placed.world();
    let InputReads {
        online, mounted, ..
    } = reads;
    let InputWrites {
        outbox, controls, ..
    } = writes;
    // Preserve idle return at its unchanged origin. Native zero-delta
    // call frequency is unread; it is not a reason to remove this host
    // behavior. A move or jump above never takes this idle branch.
    if !placement_blocked && !flying {
        match controls.vertical.headroom.drive(
            client,
            online.world(),
            world,
            body,
            *mounted,
            *outbox,
            now,
            Some(origin),
            Some(headroom::StandingPath {
                displacement: Vec3::ZERO,
                seconds: span,
                diagonal: false,
                lift: headroom::walking_lift(
                    client,
                    online.world(),
                    body,
                    raised_walk(
                        world,
                        feet,
                        body.height,
                        Some(eq_client_core::PostureState::Standing),
                    ),
                ),
            }),
        ) {
            Ok(true) => {
                controls.sample.held = Some(Held::Waiting);
                return None;
            }
            Err(reason) => {
                controls.send_failed(reason);
                controls.sample.held = Some(Held::Refused);
                return None;
            }
            Ok(false) => (),
        }
    }
    Some(())
}

/// Refreshes the floor sweep's carrier link under a still player and sends
/// its world pose. None where it sent, or the send was refused: the frame
/// ends there.
fn floor(reads: &InputReads, writes: &mut InputWrites, before: &Before) -> Option<()> {
    let Entered {
        session_id, flying, ..
    } = *before.entered;
    let Ready { now, swimming, .. } = *before.settled;
    let Placed {
        placement_blocked,
        carry:
            Carry {
                linked,
                origin,
                feet,
                ..
            },
        ..
    } = *before.placed;
    let Aim {
        current_heading,
        span,
        ..
    } = *before.aimed;
    let world = before.placed.world();
    let InputReads { online, .. } = reads;
    let InputWrites {
        outbox, controls, ..
    } = writes;
    // Even without voluntary input, refresh the ordinary floor sweep's
    // carrier link and submit its world pose through the existing gate.
    if !placement_blocked
        && !flying
        && !swimming
        && let Some((sample, pose)) =
            controls.probe_carrier_floor(world, online.world(), feet, linked, now)
    {
        let position = world_position(origin.to_array(), current_heading);
        let sent = outbox.post(online.world(), |stamp| {
            ClientCommand::Step(
                Stamp {
                    session_id: stamp.session_id,
                    created: now,
                }
                .on(StepCommand::Move(
                    MovementRequest::new(MovementMode::Forward, position)
                        .supported_by(Support::Spawn(sample))
                        .unasked(),
                )),
            )
        });
        if let Err(reason) = sent {
            controls.send_failed(reason);
            controls.sample.held = Some(Held::Refused);
            return None;
        }
        controls.sample.last_sent = Some(now);
        controls.sample.sent_span = span;
        controls.carrier.boat_pending = Some((
            now,
            Some(boats::Riding {
                sample,
                pose,
                position,
            }),
        ));
        controls.carrier.riding = None;
        controls.sample.held = None;
        controls.wait_for(session_id, now, PendingKind::Move);
        return None;
    }
    Some(())
}

/// Stands a still player on the new floor of a lift rising under them.
/// None where it sent, or the send was refused: the frame ends there.
fn lift(reads: &InputReads, writes: &mut InputWrites, before: &Before) -> Option<()> {
    let Entered {
        session_id, flying, ..
    } = *before.entered;
    let Ready { now, swimming, .. } = *before.settled;
    let Placed {
        body,
        placement_blocked,
        carry: Carry { feet, ride, .. },
        ..
    } = *before.placed;
    let Aim {
        current_heading,
        span,
        ..
    } = *before.aimed;
    let world = before.placed.world();
    let InputReads { online, lifts, .. } = reads;
    let InputWrites {
        outbox, controls, ..
    } = writes;
    // A lift rising under a still player stands them on its new floor, as
    // the program's forced floor sweep does (0x4368b3, read R1).
    if !placement_blocked
        && !flying
        && !swimming
        && let Some((door, raised)) = ride
            .carried
            .map(|door| (door, feet))
            .or_else(|| lifts.and_then(|lifts| lift_under(world, lifts, feet)))
    {
        let position = world_position(
            (raised + Vec3::Y * body.feet_offset).to_array(),
            current_heading,
        );
        let mut created = now;
        let sent = outbox.post(online.world(), |stamp| {
            created = stamp.created;
            ClientCommand::Step(
                stamp.on(StepCommand::Move(
                    MovementRequest::new(MovementMode::Forward, position)
                        .supported_by(Support::Door(door))
                        .unasked(),
                )),
            )
        });
        if let Err(reason) = sent {
            controls.send_failed(reason);
            controls.sample.held = Some(Held::Refused);
            return None;
        }
        controls.sample.last_sent = Some(created);
        controls.sample.sent_span = span;
        controls.carrier.riding = Some((door, created, raised.y + body.feet_offset));
        controls.sample.held = None;
        controls.wait_for(session_id, created, PendingKind::Move);
        return None;
    }
    Some(())
}
