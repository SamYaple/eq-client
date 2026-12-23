//! The input system's eighth phase: what leads a sample in place of the
//! keys, following and melee positioning, and what holds it still.

use super::aim::Aim;
use super::enter::Entered;
use super::place::Placed;
use super::ready::Ready;
use super::steer::Steered;
use super::{
    Act, AirborneController, Capability, HeadingUpdate, InputReads, InputWrites, MotionInput,
    MovementMode, TURN_RATE, TURN_STEP, TURN_STEPS_PER_SECOND, Vec3, arc, follow, frame, key_turn,
    melee, ramped_turn, trace,
};

/// What a sample is asked for once following, melee positioning and the
/// holds have had their say.
pub(crate) struct Led {
    /// Melee positioning's steering this sample, where it steers.
    pub steering: Option<melee::Steering>,
    /// The step melee positioning takes toward its target.
    pub melee_step: Option<follow::Step>,
    /// The step following or melee positioning takes.
    pub follow_step: Option<follow::Step>,
    /// The heading that step turns the player to.
    pub follow_heading: Option<f32>,
    pub intent: MotionInput,
    pub heading_update: HeadingUpdate,
}

/// Lets following and melee positioning take the sample, in the order the
/// system always had it: the follow step, melee positioning's steering,
/// the intent either leaves, and the holds of a placement, a seat, lying
/// and a ducked strafe.
pub(crate) fn lead(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
    steered: &Steered,
    placed: &Placed,
    aimed: &Aim,
) -> Led {
    let followed = follow(reads, writes, entered, settled, placed, aimed);
    let steering = melee(reads, writes, entered, settled, steered, placed, aimed);
    let Applied {
        melee_step,
        follow_step,
        follow_heading,
        intent,
        heading_update,
    } = apply(reads, writes, settled, steering.as_ref(), followed);
    let mut intent = hold(reads, writes, settled, placed.placement_blocked, intent);
    let mut heading_update = heading_update;
    if settled.route_snaps {
        if writes.controls.guided_heading().is_some() {
            heading_update = HeadingUpdate::Snapshot;
        } else {
            // The route's Forward is for the way it faces, not for the one
            // the mouse has turned the player to.
            intent.direction = Vec3::ZERO;
            intent.diagonal = None;
        }
    }
    Led {
        steering,
        melee_step,
        follow_step,
        follow_heading,
        intent,
        heading_update,
    }
}

/// What following left of the sample.
#[derive(Clone, Copy)]
struct Followed {
    follow_step: Option<follow::Step>,
    intent: MotionInput,
    heading_update: HeadingUpdate,
}

/// What following and melee positioning left of the sample.
#[derive(Clone, Copy)]
struct Applied {
    melee_step: Option<follow::Step>,
    follow_step: Option<follow::Step>,
    follow_heading: Option<f32>,
    intent: MotionInput,
    heading_update: HeadingUpdate,
}

/// Takes the follow step: following turns and goes by itself until a
/// movement key ends it.
fn follow(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
    placed: &Placed,
    aimed: &Aim,
) -> Followed {
    let mut intent = aimed.intent;
    let mut heading_update = aimed.heading_update;
    let Entered { stunned, .. } = *entered;
    let Ready {
        focused,
        seat_holds_facing,
        heading_snapshots,
        now,
        ..
    } = *settled;
    let Placed { body, accepted, .. } = *placed;
    let Aim { span, .. } = *aimed;
    let Aim { sampled, .. } = aimed;
    let InputReads { keys, online, .. } = reads;
    let InputWrites { controls, said, .. } = writes;
    let scripted = keys.scripted();
    // Following turns and goes by itself until a movement key moves the
    // player; it then ends, and the keys move them this sample. A stun
    // holds the player where they are, and following goes on after it.
    let follow_turn = match frame::follow_turn(
        controls.following.is_some(),
        stunned,
        focused && follow::moves(sampled, scripted),
    ) {
        // The program neither steers nor drives a seated follower, and
        // sitting ends no follow: it waits until they stand.
        frame::FollowTurn::Steps if seat_holds_facing => frame::FollowTurn::Idle,
        turn => turn,
    };
    let follow_step = if follow_turn == frame::FollowTurn::Idle {
        None
    } else {
        let speeds = (
            controls.granted.speed.unwrap_or(0.0),
            controls
                .granted
                .walk_speed
                .or(controls.granted.speed)
                .unwrap_or(0.0),
        );
        let bodies = follow::Bodies {
            own: accepted.position,
            own_height: body.feet_offset,
            speeds,
        };
        // Only an absolute heading on the wire takes the program's turn; a
        // paced one turns no faster than the turn keys.
        let turn_limit = (!heading_snapshots).then_some(TURN_RATE * span);
        let result = if follow_turn == frame::FollowTurn::Ends {
            Err(follow::End::Stopped)
        } else {
            controls
                .following
                .as_mut()
                .map_or(Err(follow::End::Stopped), |following| {
                    following.step(online.world(), &bodies, (span, turn_limit, now))
                })
        };
        match result {
            Ok(step) => {
                let radians = eq_client_core::render_heading(step.heading);
                let ahead = Vec3::new(radians.sin(), 0.0, radians.cos());
                let (mode, speed) = match (step.run, controls.granted.walk_speed) {
                    (false, Some(walk)) => (MovementMode::Walk, walk),
                    _ => (MovementMode::Forward, controls.granted.speed.unwrap_or(0.0)),
                };
                intent = MotionInput {
                    mode,
                    speed,
                    direction: if step.forward { ahead } else { Vec3::ZERO },
                    turn: 0.0,
                    preserve_facing: true,
                    strafing: None,
                    diagonal: None,
                };
                if heading_snapshots {
                    heading_update = HeadingUpdate::Snapshot;
                }
                Some(step)
            }
            Err(end) => {
                follow::finish(controls, said, end);
                None
            }
        }
    };
    Followed {
        follow_step,
        intent,
        heading_update,
    }
}

/// Decides whether melee positioning steers this sample, says in the
/// trace why it does not, and steers where it does.
fn melee(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
    steered: &Steered,
    placed: &Placed,
    aimed: &Aim,
) -> Option<melee::Steering> {
    let Entered {
        trace_melee,
        detached,
        flying,
        stunned,
        ..
    } = *entered;
    let Ready {
        focused,
        melee_available,
        melee_enabled,
        standing,
        scripted_facing,
        now,
        swimming,
        ..
    } = *settled;
    let Steered { manual, .. } = *steered;
    let Placed {
        placement_blocked, ..
    } = *placed;
    let Aim {
        mouse_snapshot,
        active_mouse_yaw,
        ..
    } = *aimed;
    let Aim { sampled, .. } = aimed;
    let InputReads {
        keys,
        online,
        attack,
        question,
        look,
        ..
    } = reads;
    let InputWrites { controls, .. } = writes;
    let scripted = keys.scripted();
    match frame::melee_steering(frame::MeleeSteeringFacts {
        on: melee_enabled && controls.melee.active(),
        manual,
        available: melee_available,
        following: controls.following.is_some(),
        state: frame::MeleeStateFacts {
            standing,
            stunned,
            flying,
            swimming,
            camping: online.world().camp().is_some(),
            casting: online.world().casting().holds_actions(),
            asked: *question,
            jumping: controls.vertical.jump.is_some(),
            crouching: controls.vertical.crouch.is_some(),
            riding: controls.carrier.riding.is_some(),
            boating: controls.carrier.boat.is_some() || controls.carrier.visual_boat.is_some(),
            airborne: controls
                .vertical
                .airborne
                .as_ref()
                .is_some_and(|airborne| airborne.velocity() != 0. || airborne.peak().is_some()),
        },
        placement_blocked,
        refused: controls.sample.refused.is_some(),
    }) {
        frame::MeleeSteering::Off => {
            if trace_melee {
                trace!(target: "eq_client_render::motion::melee", reason = "attack_or_provider_unavailable", forward = false,
                attack_requested = attack.is_some_and(|attack| attack.requested),
                moving = online.world().can(Capability::Moving), combat = online.world().can(Capability::Combat),
                departures = online.world().can(Capability::GameplayDepartures), "Melee positioning held");
            }
            None
        }
        frame::MeleeSteering::Yields => {
            trace!(target: "eq_client_render::motion::melee", reason = "input_owner", forward = false,
            manual, focused, input_owned = keys.focused(), detached, stunned, following = controls.following.is_some(),
            movement = follow::moves(sampled, scripted), autorun = controls.choices.autorun,
            rmb = look.as_ref().is_some_and(|look| look.held), mouse_snapshot = mouse_snapshot.is_some(),
            mouse_yaw = active_mouse_yaw, released_turn = controls.turn.released_turn,
            scripted_facing = scripted_facing.is_some(), script = keys.script_active(), walk_toggle = keys.pressed(Act::Walk),
            stance_key = [Act::Jump, Act::Duck].into_iter().any(|act| sampled.holding(scripted).held(act)),
            "Melee positioning held");
            controls.melee.yield_input(now);
            None
        }
        frame::MeleeSteering::Held => held(reads, writes, entered, settled, placed),
        frame::MeleeSteering::Steers => steers(reads, writes, settled, steered, placed, aimed),
    }
}

/// Says in the trace what holds melee positioning, and suspends it.
fn held(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
    placed: &Placed,
) -> Option<melee::Steering> {
    let Entered {
        flying, stunned, ..
    } = *entered;
    let Ready {
        standing, swimming, ..
    } = *settled;
    let Placed {
        placement_blocked, ..
    } = *placed;
    let InputReads {
        online, question, ..
    } = reads;
    let InputWrites { controls, .. } = writes;
    trace!(target: "eq_client_render::motion::melee", reason = "context", forward = false,
    standing, stunned, flying, swimming, placement_blocked, refused = controls.sample.refused.is_some(),
    camp = online.world().camp().is_some(), casting = online.world().casting().holds_actions(),
    question = *question,
    rider = controls.carrier.riding.is_some(), boat = controls.carrier.boat.is_some(), display_boat = controls.carrier.visual_boat.is_some(),
    jump = controls.vertical.jump.is_some(), crouch = controls.vertical.crouch.is_some(),
    airborne_velocity = ?controls.vertical.airborne.as_ref().map(AirborneController::velocity),
    airborne_peak = ?controls.vertical.airborne.as_ref().and_then(AirborneController::peak),
    "Melee positioning held");
    controls.melee.suspend("context");
    None
}

/// Melee positioning's steering for this sample: the body, the orbit the
/// side keys ask for, and the turn it may take.
fn steers(
    reads: &InputReads,
    writes: &mut InputWrites,
    settled: &Ready,
    steered: &Steered,
    placed: &Placed,
    aimed: &Aim,
) -> Option<melee::Steering> {
    let Ready { now, .. } = *settled;
    let Steered {
        cap, orbit_side, ..
    } = *steered;
    let Steered { ownership_keys, .. } = steered;
    let Placed { body, accepted, .. } = *placed;
    let Aim { span, .. } = *aimed;
    let world = placed.world();
    let InputReads { keys, online, .. } = reads;
    let InputWrites { controls, .. } = writes;
    let body = melee::Body {
        position: accepted.position,
        height: body.height,
        offset: body.feet_offset,
        seconds: span,
        speeds: (
            controls.granted.speed.unwrap_or(0.),
            controls
                .granted
                .walk_speed
                .or(controls.granted.speed)
                .unwrap_or(0.),
        ),
        walking: controls.choices.walking,
    };
    #[cfg(any(test, feature = "testing"))]
    {
        controls.test.melee.decisions += 1;
    }
    let achieved_turn = controls
        .turn
        .key_facing
        .as_ref()
        .filter(|facing| matches!(facing.source, Some(key_turn::Source::Melee { .. })))
        .map(|facing| arc(accepted.position.heading, facing.heading));
    let orbit_input = melee::OrbitInput {
        observed_seconds: Some(controls.melee.orbit_seconds(now, span)),
        side: if achieved_turn.is_some() {
            orbit_side
        } else {
            0.
        },
        achieved_turn,
        strafe: if controls.choices.walking {
            controls
                .granted
                .strafe_walk_speed
                .or(controls.granted.strafe_speed)
        } else {
            controls.granted.strafe_speed
        }
        .unwrap_or(0.)
        .min(controls.granted.speed.unwrap_or(0.).max(0.)),
        walking: controls.choices.walking,
        turn_budget: Some(
            if [
                Act::StrafeLeft,
                Act::StrafeRight,
                Act::CameraLeft,
                Act::CameraRight,
            ]
            .into_iter()
            .any(|act| ownership_keys.holding(keys.orbit_input()).held(act))
            {
                TURN_RATE.min(cap * TURN_STEP) * span
            } else {
                controls.turn.turn_held.map_or(0., |(_, since)| {
                    let held = now.saturating_duration_since(since).as_secs_f32()
                        + 1. / TURN_STEPS_PER_SECOND;
                    ramped_turn(held - span, held, cap).min(TURN_RATE * span)
                })
            },
        ),
    };
    controls.melee.steer(
        online.world(),
        world,
        online.regions,
        &body,
        orbit_input,
        now,
    )
}

/// Makes the sample's intent the step melee positioning or its orbit asks
/// for, and yields a key facing that following now owns.
fn apply(
    reads: &InputReads,
    writes: &mut InputWrites,
    settled: &Ready,
    steering: Option<&melee::Steering>,
    followed: Followed,
) -> Applied {
    let Followed {
        follow_step,
        mut intent,
        mut heading_update,
    } = followed;
    let Ready {
        heading_snapshots, ..
    } = *settled;
    let InputReads { spawned, .. } = reads;
    let InputWrites { controls, .. } = writes;
    let melee_orbit = steering
        .as_ref()
        .and_then(|steering| steering.orbit.as_ref());
    let melee_step = steering.as_ref().map(|steering| steering.follow);
    if let Some(step) = melee_step {
        let achieved = controls
            .turn
            .key_facing
            .as_ref()
            .filter(|facing| matches!(facing.source, Some(key_turn::Source::Melee { .. })))
            .map_or(step.heading, |facing| facing.heading);
        let radians = eq_client_core::render_heading(achieved);
        intent = MotionInput {
            mode: if !step.run && controls.granted.walk_speed.is_some() {
                MovementMode::Walk
            } else {
                MovementMode::Forward
            },
            speed: if step.run {
                controls.granted.speed
            } else {
                controls.granted.walk_speed.or(controls.granted.speed)
            }
            .unwrap_or(0.),
            direction: if step.forward {
                Vec3::new(radians.sin(), 0., radians.cos())
            } else {
                Vec3::ZERO
            },
            turn: 0.,
            preserve_facing: true,
            strafing: None,
            diagonal: None,
        };
        if heading_snapshots {
            heading_update = HeadingUpdate::Snapshot;
        }
    }
    if let Some(orbit) = melee_orbit {
        intent = MotionInput {
            mode: orbit.motion.mode,
            speed: orbit.motion.speed,
            direction: orbit.motion.direction,
            turn: 0.,
            preserve_facing: true,
            strafing: None,
            diagonal: None,
        };
    }
    let follow_step = follow_step.or(melee_step);
    let follow_heading = follow_step.map(|step| step.heading);
    if follow_heading.is_some()
        && !controls
            .turn
            .key_facing
            .as_ref()
            .is_some_and(|facing| matches!(facing.source, Some(key_turn::Source::Melee { .. })))
        && let Some((_, drawn)) = spawned.as_ref()
    {
        controls.yield_key_facing(*drawn);
    }
    Applied {
        melee_step,
        follow_step,
        follow_heading,
        intent,
        heading_update,
    }
}

/// Holds the sample still where a placement, a seat or lying holds the
/// player, and halves a ducked strafe.
fn hold(
    reads: &InputReads,
    writes: &mut InputWrites,
    settled: &Ready,
    placement_blocked: bool,
    mut intent: MotionInput,
) -> MotionInput {
    let Ready {
        lying,
        seat_holds_facing,
        ..
    } = *settled;
    let InputReads {
        online, auto_stand, ..
    } = reads;
    let InputWrites { controls, .. } = writes;
    if placement_blocked {
        // Keep the turn inputs and ordinary sample timing. Translation,
        // jumps and gravity cannot start from the suspect received XYZ.
        intent.direction = Vec3::ZERO;
        intent.diagonal = None;
        controls.vertical.jump = None;
    }
    // A sitting player stands to move only where Allow Auto-Stand is on; off,
    // the program does not move them (0x4a1d74), so they stay put.
    if !*auto_stand
        && online
            .world()
            .player()
            .and_then(|player| online.world().posture(player.spawn_id))
            == Some(eq_client_core::PostureState::Sitting)
    {
        intent.direction = Vec3::ZERO;
        intent.diagonal = None;
    }
    if lying {
        intent.direction = Vec3::ZERO;
        intent.diagonal = None;
        intent.turn = 0.0;
        controls.vertical.jump = None;
    }
    // A seat holds the facing only: a step still stands them.
    if seat_holds_facing {
        intent.turn = 0.0;
    }
    // Ducking halves a strafe (the Titanium speeds read; the R5 audit's S1).
    // Where the generation moves a ducking player ducked, the session's grant
    // already carries the ducked speeds, the strafe halved on the selected
    // base and a diagonal's sideways rates as standing (reads R23, R28 and
    // R28b),
    // so it isn't halved again here. Elsewhere the session stands them to move,
    // and the step it stands them on is halved as before.
    if matches!(intent.mode, MovementMode::Strafe(_))
        && !online.world().generation().ducking().moves_ducked
        && online
            .world()
            .player()
            .and_then(|player| online.world().posture(player.spawn_id))
            == Some(eq_client_core::PostureState::Ducking)
    {
        intent.speed *= 0.5;
    }
    intent
}
