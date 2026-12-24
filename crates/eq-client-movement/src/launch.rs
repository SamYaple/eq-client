//! The input system's eleventh phase: the jump and the crouch before it,
//! the shoreline plan, the world a step is tried in, and a script's
//! consent to a drop.

use super::aim::Aim;
use super::enter::Entered;
use super::idle::Moving;
use super::lead::Led;
use super::place::{Carry, Placed};
use super::ready::Ready;
use super::wet::Swum;
use super::{
    AirborneController, Before, CollisionWorld, Controls, Crouch, Held, InputReads, InputWrites,
    JumpPosture, MotionInput, MovementMode, Posture, Vec3, VerticalPhysics, arc,
    carrier_walking_world, debug, frame, post_posture, shoreline,
};
use eq_client_core::HeadingUpdate;

/// What a sample proposes to move by, and what it is tried in.
pub(crate) struct Launched {
    /// The walk's physics, and whether the body is off its floor.
    pub moving: Moving,
    /// The travel the sample asks for, before collision.
    pub delta: Vec3,
    pub direction: Vec3,
    pub speed: f32,
    /// The sample starts a jump.
    pub jump: bool,
    /// How far into the sample's span the jump leaves the ground, in
    /// seconds ([`crate::fall_step_pressed`]).
    pub pressed: f32,
    /// The shoreline's plan for the sample, where it has one.
    pub shore: Option<shoreline::Proposal>,
    /// The fall or jump under way before this sample.
    pub previous_airborne: Option<AirborneController>,
    pub jump_posture: JumpPosture,
    /// The world the step is tried in where it differs from the sample's:
    /// the standing shape of a jump out of a duck, or a carrier's walking
    /// world.
    pub stepping: Option<CollisionWorld>,
    /// A script's policy refuses the drop this sample would take.
    pub script_drop_blocked: bool,
    /// The heading a combined input goes by, and how its sample tells it.
    /// None where the session would not take the sample at that heading.
    pub diagonal_heading: Option<(f32, HeadingUpdate)>,
}

impl Launched {
    /// The world the step is tried in.
    pub(crate) fn world<'a>(&'a self, placed: &'a Placed) -> &'a CollisionWorld {
        self.stepping.as_ref().unwrap_or(placed.world())
    }

    /// How a sample of this mode tells its heading.
    pub(crate) fn heading_update(&self, mode: MovementMode, led: &Led) -> HeadingUpdate {
        self.diagonal_heading
            .filter(|_| matches!(mode, MovementMode::GroundedDiagonal(_)))
            .map_or(led.heading_update, |(_, update)| update)
    }
}

/// The heading a combined input goes by: the one the player is shown at, also
/// while a key or the mouse turns them. The original drops the sidestep of a
/// frame that turns the player (0x4bfe0f); this client keeps it. The session
/// measures a diagonal by one heading, so one the player has only just turned
/// to is told as it is, where the generation takes that.
fn diagonal_heading(
    controls: &Controls,
    before: &Before,
    turn: f32,
) -> Option<(f32, HeadingUpdate)> {
    let Aim {
        current_heading,
        mouse_steering,
        steered_heading,
        shown,
        ..
    } = *before.aimed;
    let heading = if mouse_steering {
        steered_heading
    } else {
        shown
    };
    let told = arc(current_heading, heading) == 0.0
        && controls
            .stride
            .as_ref()
            .is_none_or(|stride| stride.heads(current_heading));
    // Without a facing of their own the keys turn the sample itself, at a rate.
    let turns = turn != 0.0 && !mouse_steering && controls.turn.key_facing.is_none();
    if turns {
        None
    } else if told {
        Some((current_heading, HeadingUpdate::Rate))
    } else {
        before
            .settled
            .heading_snapshots
            .then_some((heading, HeadingUpdate::Snapshot))
    }
}

/// Starts the jump or the crouch before it, plans the shoreline, picks
/// the world the step is tried in and asks a script's consent to a drop,
/// in the order the system always had it. None means the frame ends here,
/// with `Controls::sample.held` saying why.
pub(crate) fn launch(
    reads: &InputReads,
    writes: &mut InputWrites,
    before: &Before,
    swum: &Swum,
    moving: Moving,
) -> Option<Launched> {
    let Moving {
        physics, airborne, ..
    } = moving;
    let MotionInput {
        mut speed,
        mut direction,
        ..
    } = swum.moved;
    let Aim { span, .. } = *before.aimed;
    let Swum { wet_travel, .. } = *swum;
    let mut delta = wet_travel.unwrap_or_else(|| {
        let stride = direction * speed * span;
        // A route's corner is where its walker turns, not somewhere past it.
        match reads.keys.script_stride.end.filter(|_| !airborne) {
            Some(end) => {
                stride.clamp_length_max((end - before.placed.carry.origin).with_y(0.0).length())
            }
            None => stride,
        }
    });
    // A jump leaves the ground at the end of the sample that takes it, so
    // the sample reports the take-off: the program launches on the frame
    // it takes the press and its update goes the next (0x4ac9f3..0x4acb3d,
    // 0x4aca7f), carrying about the take-off speed other clients' pickers
    // read (0x4868ee). Ours reaches the launch only with the first sample
    // after the press; launched at that sample's start, its end already
    // carried a tenth of a second of gravity (live look, 12-08).
    let mut jump = crouch(reads, writes, before, swum, airborne)?;
    let pressed = span;
    let InputWrites { controls, .. } = writes;
    let previous_airborne = controls.vertical.airborne.clone();
    let mut shore = shore(controls, before, physics);
    let (jump_posture, stepping) = stance(reads, writes, before, physics, jump, shore.as_ref());
    let world = stepping.as_ref().unwrap_or(before.placed.world());
    let InputWrites { controls, .. } = writes;
    let pace = consent(
        reads,
        controls,
        before,
        &Trial {
            world,
            physics,
            previous_airborne: &previous_airborne,
            delta,
            jump,
        },
    );
    let script_drop_blocked = pace.is_none();
    if let Some(pace) = pace {
        delta *= pace;
    } else {
        // Keep the ordinary standing sample/authority path, with no authored
        // displacement or alternate shoreline/diagonal proposal this frame.
        delta = Vec3::ZERO;
        direction = Vec3::ZERO;
        speed = 0.0;
        jump = false;
        shore = None;
    }
    let diagonal_heading = diagonal_heading(controls, before, swum.moved.turn);
    Some(Launched {
        moving,
        delta,
        direction,
        speed,
        jump,
        pressed,
        shore,
        previous_airborne,
        jump_posture,
        stepping,
        script_drop_blocked,
        diagonal_heading,
    })
}

/// Takes the jump the keys asked for. A jump from standing still ducks
/// first where the installed client crouches before it: None there, and
/// where its send was refused, and the frame ends.
fn crouch(
    reads: &InputReads,
    writes: &mut InputWrites,
    before: &Before,
    swum: &Swum,
    airborne: bool,
) -> Option<bool> {
    let MotionInput {
        mode,
        direction,
        strafing,
        ..
    } = swum.moved;
    let ahead = direction != Vec3::ZERO && strafing.is_none();
    let Entered { client, .. } = *before.entered;
    let Ready { now, .. } = *before.settled;
    let InputReads { online, .. } = reads;
    let InputWrites {
        outbox, controls, ..
    } = writes;
    if controls
        .stride
        .as_ref()
        .is_some_and(|stride| stride.holds_jump(now))
    {
        return Some(false);
    }
    let jump = controls.vertical.jump.take().is_some();
    let crouched = controls.vertical.crouch == Some(Crouch::Over);
    if crouched {
        controls.vertical.crouch = None;
    }
    if reads.levitating && !before.settled.swimming && !before.entered.flying {
        return Some(false);
    }
    // Where the installed client crouches before a jump from standing still,
    // that jump ducks now and goes once the crouch is over; backing up
    // cancels it. The jump a finished crouch hands on goes as it is. The
    // program asks only for forward input (0x4aca17..0x4acbd3), so a jump
    // out of a strafe alone crouches too.
    let jump = match client.standing_jump_crouch().filter(|_| !crouched) {
        Some(_) if jump && mode == MovementMode::Backward => {
            debug!(target: "eq_client_render::motion::launch", "Jump cancelled: backing up");
            false
        }
        Some(crouch) if jump && !ahead && !airborne => {
            // While a feign is held standing the crouch waits as ever but
            // reports no duck or stand, so the jump keeps the feign (6.600).
            controls.vertical.quiet_crouch = online.world().feign_held();
            if !controls.vertical.quiet_crouch
                && let Err(reason) = post_posture(*outbox, online.world(), Posture::Ducking)
            {
                controls.send_failed(reason);
                controls.sample.held = Some(Held::Refused);
                return None;
            }
            controls.vertical.crouch = Some(Crouch::Until(now + crouch));
            controls.sample.held = Some(Held::NoSpeed);
            return None;
        }
        _ => jump,
    };
    Some(jump)
}

/// The shoreline's plan for the sample.
fn shore(
    controls: &mut Controls,
    before: &Before,
    physics: VerticalPhysics,
) -> Option<shoreline::Proposal> {
    let Ready {
        free,
        water_enabled,
        ..
    } = *before.settled;
    let Placed {
        body,
        placement_blocked,
        carry: Carry { feet, .. },
        ..
    } = *before.placed;
    let Aim {
        current_heading, ..
    } = *before.aimed;
    let world = before.placed.world();
    if !placement_blocked
        && water_enabled
        && free
        && let Some((grant, sampled)) = controls.granted.speed.zip(controls.sample.last_sent)
    {
        let limit = controls.span_limit();
        controls.water.shoreline.plan(
            shoreline::Body {
                world,
                feet,
                height: body.height,
                feet_offset: body.feet_offset,
                heading: current_heading,
                gravity: physics.gravity,
                grant,
            },
            sampled,
            limit,
        )
    } else {
        None
    }
}

/// The posture a launch takes, and the world the step is tried in where
/// it differs from the sample's.
fn stance(
    reads: &InputReads,
    writes: &mut InputWrites,
    before: &Before,
    physics: VerticalPhysics,
    jump: bool,
    shore: Option<&shoreline::Proposal>,
) -> (JumpPosture, Option<CollisionWorld>) {
    let Entered { client, flying, .. } = *before.entered;
    let Ready { swimming, .. } = *before.settled;
    let Placed {
        body,
        placement_blocked,
        carry: Carry { feet, .. },
        ..
    } = *before.placed;
    let world = before.placed.world();
    let InputReads { online, .. } = reads;
    let InputWrites {
        outbox, controls, ..
    } = writes;
    let launch = frame::launches(
        frame::LaunchFacts {
            jump,
            placement_blocked,
            flying,
            swimming,
            shoreline: shore.is_some(),
        },
        controls.vertical.airborne.as_ref(),
        world,
        feet,
        (physics, body.height),
    );
    let jump_posture = if launch {
        super::stance::jump_posture(online.world(), *outbox)
    } else {
        JumpPosture::Keep
    };
    // Only an eligible launch can try the stand. A granted stand uses the
    // standing shape now; a refused stand keeps the ducked shape and jump.
    // Passive motion, including a falling body's ineligible jump press,
    // cannot change the shape through this path.
    let jumping_world = (jump_posture == JumpPosture::StandIfDucked).then(|| {
        world
            .clone()
            .with_body_posture(false)
            .with_collision_height(body.height)
    });
    let world = jumping_world.as_ref().unwrap_or(world);
    let walking_world = carrier_walking_world(world, client, body.feet_offset, flying, swimming);
    (jump_posture, walking_world.or(jumping_world))
}

/// The step a script's consent is asked for.
#[derive(Clone, Copy)]
struct Trial<'a> {
    world: &'a CollisionWorld,
    physics: VerticalPhysics,
    previous_airborne: &'a Option<AirborneController>,
    delta: Vec3,
    jump: bool,
}

/// The shares of its stride a script's walk tries, the longest first. Who runs
/// over the crest of a hill flies on and lands far down it, where a slower one
/// keeps to the ground.
const PACES: [f32; 4] = [1.0, 0.5, 0.25, 0.125];

/// The share of this sample's stride that a script's walk may take. None holds
/// the sample back: at a gap, one that doesn't jump over it, and any whose drop
/// its policy refuses at every pace, with the refusal kept for the script.
fn consent(
    reads: &InputReads,
    controls: &mut Controls,
    before: &Before,
    trial: &Trial,
) -> Option<f32> {
    let Trial {
        world,
        physics,
        previous_airborne,
        delta,
        jump,
    } = *trial;
    let Entered { client, flying, .. } = *before.entered;
    let Ready { now, swimming, .. } = *before.settled;
    let Placed {
        body,
        placement_blocked,
        carry: Carry { feet, .. },
        ..
    } = *before.placed;
    let Aim { span, .. } = *before.aimed;
    let InputReads { keys, online, .. } = reads;
    let moves = delta.with_y(0.0).length_squared() > 1e-12;
    let probe = super::drops::Probe {
        feet,
        delta,
        seconds: span,
        height: body.height,
        jump: jump.then_some(span),
        physics,
    };
    // At a brink the walk looked a moment ago, for a sample that ended then and
    // at the speed the player had. A later one leaves the ground further on,
    // maybe past the brink: it waits for one that gets over.
    let falling = previous_airborne
        .as_ref()
        .is_some_and(|flight| flight.peak().is_some());
    let script_drop_policy = keys.script_drop_policy();
    let harm = script_drop_policy.is_some_and(|(_, allowed)| allowed);
    if let Some(to) = keys.script_stride.over.filter(|_| moves && !falling)
        && !(jump
            && super::drops::lands(
                world,
                online.world(),
                client,
                previous_airborne.as_ref(),
                probe,
                (to, harm),
            ))
    {
        return None;
    }
    // Probe the same pose and walking collision world as the actual step.
    let refusal = |pace: f32| {
        frame::script_drop_refusal(
            frame::ScriptDropFacts {
                flying,
                swimming,
                placement_blocked,
                moves,
            },
            script_drop_policy.map(|(_, allowed)| allowed),
            |allowed| {
                let probe = super::drops::Probe {
                    delta: delta * pace,
                    ..probe
                };
                super::drops::input(
                    world,
                    online.world(),
                    client,
                    previous_airborne.as_ref(),
                    probe,
                    allowed,
                )
                .map(|_| ())
            },
        )
    };
    let Some(reason) = refusal(PACES[0]) else {
        return Some(PACES[0]);
    };
    let slower = PACES[1..].iter().copied();
    if let Some(pace) = slower
        .filter(|_| !jump)
        .find(|&pace| refusal(pace).is_none())
    {
        return Some(pace);
    }
    // One who runs down a slope first comes to stand: a step from there may do.
    if !falling && let Some((identity, _)) = script_drop_policy {
        controls.sample.script_drop_refused = Some((std::sync::Arc::clone(identity), now, reason));
    }
    None
}
