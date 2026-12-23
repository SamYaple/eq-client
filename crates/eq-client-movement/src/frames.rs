//! The input system's fourth phase: the producers of completed frames,
//! swimming and walking, which take the frame where they own it.

use super::choice::{Choice, Why};
use super::enter::Entered;
use super::ready::Ready;
use super::steer::Steered;
use super::{
    Act, CollisionWorld, Controls, Duration, InputReads, InputWrites, InstalledClient, Instant,
    Keyboard, MotionInput, Vec3, Viewing, carrier_walking_world, debug, frame, frame_swim, ground,
    headroom, melee, physics, raised_walk, stride, stroke_pitch, walking,
};
use eq_client_core::{
    PostureState,
    movement::physics::{Physics, State, States},
};

/// Runs the completed-frame producers in the order the system always had
/// them: the surface keys, the swim frame, then the ground frame. None
/// means one of them took the frame, or the swim frame waits on its world.
/// Otherwise returns why each of them passed it on.
pub(crate) fn frames(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
    steered: &Steered,
) -> Option<Passed> {
    if !strides(reads, writes, entered, settled, steered) {
        return None;
    }
    let surface_input = surface(reads, writes, entered, settled, steered);
    let swim = swim(reads, writes, entered, settled, steered)?;
    let ground = ground(reads, writes, entered, settled, steered)?;
    Some(Passed {
        surface_input,
        swim,
        ground,
    })
}

/// A frame no completed-frame producer took.
#[derive(Clone, Copy)]
pub(crate) struct Passed {
    /// Whether the held input is one a surface run follows.
    pub surface_input: bool,
    /// Why the swim frame did not take it.
    pub swim: Why,
    /// Why the ground frame did not take it.
    pub ground: Why,
}

/// The states of what holds the player still.
pub(crate) fn held(controls: &Controls, entered: &Entered, settled: &Ready) -> States {
    States::default()
        .with(State::Detached, entered.detached)
        .with(State::Stunned, entered.stunned)
        .with(State::NoGrant, controls.granted.speed.is_none())
        .with(State::StunnedWalker, controls.choices.stun_active)
        .with(
            State::NotStanding,
            !settled.standing && !settled.moves_ducked,
        )
        .with(State::Ducked, settled.moves_ducked)
}

/// The states of what moves or carries the player besides their own steps.
pub(crate) fn owned(reads: &InputReads, controls: &Controls, entered: &Entered) -> States {
    let choices = &controls.choices;
    States::default()
        .with(State::Flying, entered.flying)
        .with(State::Following, controls.following.is_some())
        .with(State::ScriptRoute, reads.keys.script_routing())
        .with(State::OnLift, controls.carrier.riding.is_some())
        .with(
            State::OnBoat,
            controls.carrier.boat.is_some() || controls.carrier.visual_boat.is_some(),
        )
        .with(State::Jumping, controls.vertical.jump.is_some())
        .with(State::Crouching, controls.vertical.crouch.is_some())
        .with(
            State::OtherSpeed,
            choices.movement_options.run_speed_multiplier
                != eq_client_core::movement::RunSpeedMultiplier::NORMAL,
        )
}

/// Where a swim frame's stroke points.
struct Aimed {
    physical: Keyboard,
    facing: f32,
    intent: MotionInput,
    pitch: f32,
}

/// The stroke a swim frame would take, and what stands in its way.
#[derive(Clone, Copy)]
struct Stroke<'a> {
    intent: MotionInput,
    facing: f32,
    pitch: f32,
    held: eq_client_core::movement::keys::Holding<'a>,
    at_line: bool,
    placement_blocked: bool,
}

/// Whether a stride goes on, or there is none to end first.
fn strides(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
    steered: &Steered,
) -> bool {
    let InputWrites { controls, .. } = writes;
    let may = on_foot(reads, controls, entered, settled, steered)
        .against(Physics::Stride)
        .is_none();
    stride::goes_on(controls, entered.session_id, settled.now, may)
}

/// Whether the keys keep a surface run going; pauses it where they do not.
fn surface(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
    steered: &Steered,
) -> bool {
    let Steered { keyboard, .. } = steered;
    let InputReads { keys, look, .. } = reads;
    let InputWrites { controls, .. } = writes;
    let scripted = settled.scripted(keys);
    let held_surface = keyboard.holding(scripted);
    let surface_input = frame::surface_input(frame::SurfaceKeysFacts {
        autorun: controls.choices.autorun,
        mouse_run: look.as_ref().is_some_and(|look| look.held && look.left),
        travel: [
            Act::Forward,
            Act::Back,
            Act::StrafeLeft,
            Act::StrafeRight,
            Act::CameraForward,
            Act::CameraBack,
            Act::CameraLeft,
            Act::CameraRight,
        ]
        .into_iter()
        .any(|act| held_surface.held(act)),
        jump: held_surface.held(Act::Jump),
        duck: held_surface.held(Act::Duck),
    });
    let states = held(controls, entered, settled)
        .with(State::WaterOff, !settled.water_enabled)
        .with(State::SurfaceIdle, !surface_input);
    if states.against(Physics::SurfaceRun).is_some() {
        controls.water.surface.pause();
    }
    surface_input
}

/// Runs the swim frame, and says why where it did not take the frame. None
/// where it did, or where it waits on a world or body that is gone.
fn swim(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
    steered: &Steered,
) -> Option<Why> {
    let Ready { now, swimming, .. } = *settled;
    let Ready { own_world, .. } = settled;
    let InputReads {
        keys,
        delta,
        online,
        collision,
        spawned,
        viewing,
        ..
    } = reads;
    let InputWrites {
        outbox,
        controls,
        said,
        ..
    } = writes;
    let scripted = settled.scripted(keys);
    let moving_world = own_world.as_ref().or(*collision);
    if let (Some(delta), Some(world), Some(player), Some((body, _)), Some(camera)) = (
        *delta,
        moving_world,
        online.world().player(),
        spawned.as_ref(),
        *viewing,
    ) {
        let feet = Vec3::from_array(eq_client_core::render_position(player.position))
            - Vec3::Y * body.feet_offset;
        if frame::out_of_swim(world.liquid_contact(feet, body.height)) {
            controls.water.floor_swim.invalidate_reset();
        }
        let Aimed {
            physical,
            facing,
            intent,
            pitch,
        } = swim_aim(reads, controls, settled, steered, player, camera);
        let held = physical.holding(scripted);
        let placement_blocked = super::placement::uses_hold(entered.client)
            && controls.sample.placement.holds(
                online.server_placement(),
                player.position,
                world,
                body,
                said,
                now,
            );
        let at_line = online
            .regions
            .zone_line_at(eq_client_core::render_position(player.position))
            .is_some();
        if swimming && !at_line {
            controls.sample.boundary.observe(None);
        }
        let against = swim_states(
            reads,
            controls,
            entered,
            settled,
            steered,
            &Stroke {
                intent,
                facing,
                pitch,
                held,
                at_line,
                placement_blocked,
            },
        )
        .against(Physics::Swim);
        let taken = frame_swim::input(
            controls,
            frame_swim::Context {
                world,
                online: *online,
                outbox: *outbox,
                now,
                delta,
                height: body.height,
                offset: body.feet_offset,
                against,
                facing,
                pitch,
                body_pitch: camera.look_pitch(),
            },
            intent,
        );
        if taken.is_ok() {
            controls.physics.observe(Choice::taken(Physics::Swim), now);
        }
        return taken.err();
    }
    if controls.water.floor_swim.active() || controls.water.floor_swim.pending() {
        controls.water.floor_swim.unavailable(now);
        if controls.water.floor_swim.pending() {
            return None;
        }
    }
    Some(Why::State(State::NotReady))
}

/// Where the held keys point a swim frame's stroke, with no taps counted.
fn swim_aim(
    reads: &InputReads,
    controls: &Controls,
    settled: &Ready,
    steered: &Steered,
    player: &eq_client_core::PlayerState,
    camera: Viewing,
) -> Aimed {
    let Ready { focused, .. } = *settled;
    let Steered { keyboard, .. } = steered;
    let InputReads { keys, look, .. } = reads;
    let scripted = settled.scripted(keys);
    let mut physical = keyboard.clone();
    physical.clear();
    let facing = controls
        .turn
        .mouse_heading
        .or(controls.turn.key_facing.as_ref().map(|f| f.heading))
        .or(controls.turn.facing)
        .or(controls.water.floor_swim.heading())
        .unwrap_or(player.position.heading);
    let yaw = controls.turn.mouse_heading.map_or(camera.yaw, |heading| {
        super::behind(eq_client_core::render_heading(heading))
    });
    let intent = controls.intent(&physical, scripted, focused, (yaw, facing), look.as_ref());
    let pitch = stroke_pitch(
        intent.direction,
        intent.mode,
        (&physical, scripted),
        (camera, look.as_ref()),
        controls.choices.autorun,
    )
    .map_or(0.0, |(pitch, _)| pitch);
    Aimed {
        physical,
        facing,
        intent,
        pitch,
    }
}

/// The states a swim frame meets, a tap between frames counted.
fn swim_states(
    reads: &InputReads,
    controls: &Controls,
    entered: &Entered,
    settled: &Ready,
    steered: &Steered,
    stroke: &Stroke,
) -> States {
    let Stroke {
        intent,
        facing,
        pitch,
        held: keys_held,
        at_line,
        placement_blocked,
    } = *stroke;
    let water = &controls.water;
    let states = held(controls, entered, settled)
        .and(owned(reads, controls, entered))
        .with(State::PlacementHeld, placement_blocked)
        .with(State::Dry, !settled.swimming)
        .with(State::Shoreline, steered.shoreline_active)
        .with(State::WaterJump, water.water_jump.is_some())
        .with(State::SurfaceHop, water.surface_hop_applied.is_some())
        .with(State::GroundFrame, controls.ground.current.is_some())
        .with(State::AtZoneLine, at_line)
        .with(
            State::SwimUnread,
            !crate::generations::dialect(reads.online.world().generation()).swim_frames_read,
        )
        .with(
            State::GrantUnapplied,
            controls
                .granted
                .straddle
                .is_some_and(|(_, latest)| controls.speeds() != latest),
        )
        .with(
            State::TappedBetween,
            steered.keyboard.tapped(steered.movement_keys),
        )
        .with(State::JumpHeld, keys_held.held(Act::Jump))
        .with(State::DuckHeld, keys_held.held(Act::Duck))
        .with(
            State::StrokeUnread,
            !frame_swim::supports(controls, &intent, facing, pitch),
        );
    #[cfg(any(test, feature = "testing"))]
    let states = states.with(State::SwimUnread, controls.test.suppress_floor_swim);
    states
}

/// Runs the ground frame, and says why where it did not take the frame. None
/// where it did.
fn ground(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
    steered: &Steered,
) -> Option<Why> {
    let Entered {
        trace_melee,
        client,
        ..
    } = *entered;
    let Ready { posture, now, .. } = *settled;
    let Ready { own_world, .. } = settled;
    let InputReads {
        delta,
        online,
        collision,
        spawned,
        viewing,
        mounted,
        ..
    } = reads;
    let InputWrites {
        outbox, controls, ..
    } = writes;
    let moving_world = own_world.as_ref().or(*collision);
    // A completed-frame producer runs before the legacy future-endpoint gates.
    // Its input sample deliberately excludes the tap buffer and press-only
    // edges: no duration is invented for a tap absent from an observed frame.
    if let (Some((body, drawn)), Some(camera), Some(world), Some(player)) = (
        spawned.as_ref(),
        *viewing,
        moving_world,
        online.world().player(),
    ) {
        let intent = ground_intent(reads, controls, settled, steered, player, camera);
        let states = on_foot(reads, controls, entered, settled, steered);
        let against = states.against(Physics::Ground);
        let strides = states.against(Physics::Stride).is_none();
        let first_span = delta
            .unwrap_or(Duration::ZERO)
            .min(now.saturating_duration_since(controls.sample.last_accepted));
        let mouse_heading = controls.turn.mouse_heading;
        let feet = controls
            .ground
            .current
            .map_or(drawn.translation - Vec3::Y * body.feet_offset, |frame| {
                frame.motion.feet()
            });
        let raised = raised_walk(world, feet, body.height, posture);
        let physics = walking(
            physics(client, online.world().zone_gravity()),
            client,
            body,
            player.race,
            (raised, false),
        );
        let ducked_world =
            super::stance::ducked_world(world, client, online.world(), body, posture);
        let world = ducked_world.as_ref().unwrap_or(world);
        let walking_world = carrier_walking_world(world, client, body.feet_offset, false, false);
        let from = controls.ground.current.map(|frame| frame.motion.feet());
        let taken = ground::input(
            controls,
            ground::Context {
                client,
                online: *online,
                world: walking_world.as_ref().unwrap_or(world),
                body,
                drawn,
                outbox: *outbox,
                now,
                first_span,
                physics,
                against,
                strides,
                mouse_heading,
                headroom: ground::Headroom::new(
                    client,
                    online.world(),
                    body,
                    posture,
                    (*mounted, raised),
                ),
            },
            intent,
        );
        if let Err(why) = taken {
            return Some(why);
        }
        if settled.moves_ducked {
            stand_again(reads, controls, *outbox, now, client, (world, from));
        }
        controls
            .physics
            .observe(Choice::taken(Physics::Ground), now);
        if trace_melee {
            melee::held(melee_line(steered));
        }
        controls.water.swim_owner.invalidate_reset("ground_owner");
        controls.water.floor_swim.invalidate_reset();
        return None;
    }
    Some(Why::State(State::NotReady))
}

/// What the melee positioning's trace calls a ground frame.
const fn melee_line(steered: &Steered) -> &'static str {
    if steered.melee_waiting {
        "native_ground_handoff"
    } else if steered.manual {
        "native_ground_manual"
    } else {
        "native_ground"
    }
}

/// Stands a player up again whom the client ducked itself, where the ground
/// frame that just went from here left them room. The program tests that on
/// each move that went (0x48bd31..0x48be35).
fn stand_again(
    reads: &InputReads,
    controls: &mut Controls,
    outbox: &dyn eq_client_core::outbox::Sender,
    now: Instant,
    client: InstalledClient,
    (world, from): (&CollisionWorld, Option<Vec3>),
) {
    let (Some((body, _)), Some(frame)) = (reads.spawned.as_ref(), controls.ground.current) else {
        return;
    };
    let online = reads.online.world();
    let feet = frame.motion.feet();
    let raised = raised_walk(world, feet, body.height, Some(PostureState::Standing));
    let path = headroom::StandingPath {
        displacement: feet - from.unwrap_or(feet),
        seconds: reads.delta.unwrap_or(Duration::ZERO).as_secs_f32(),
        diagonal: frame.diagonal(),
        lift: headroom::walking_lift(client, online, body, raised),
    };
    if let Err(reason) = controls.vertical.headroom.drive(
        client,
        online,
        world,
        body,
        reads.mounted,
        outbox,
        now,
        Some(feet + Vec3::Y * body.feet_offset),
        Some(path),
    ) {
        // The frame stands, and a later one asks again.
        debug!(target: "eq_client_render::motion::send", ?reason, "Automatic return could not be queued");
    }
}

/// What the held keys ask of a ground frame, with no taps counted.
fn ground_intent(
    reads: &InputReads,
    controls: &Controls,
    settled: &Ready,
    steered: &Steered,
    player: &eq_client_core::PlayerState,
    camera: Viewing,
) -> MotionInput {
    let Ready { focused, .. } = *settled;
    let Steered {
        orbit_input_paused, ..
    } = *steered;
    let Steered { keyboard, .. } = steered;
    let InputReads { keys, look, .. } = reads;
    let scripted = keys.scripted();
    let mut physical = keyboard.clone();
    physical.clear();
    let heading = controls
        .ground
        .current
        .map_or(player.position.heading, |frame| frame.facing);
    let heading = controls
        .turn
        .mouse_heading
        .or_else(|| {
            controls
                .turn
                .key_facing
                .as_ref()
                .map(|facing| facing.heading)
        })
        .or(controls.turn.facing)
        .unwrap_or(heading);
    let yaw = controls.turn.mouse_heading.map_or(camera.yaw, |heading| {
        super::behind(eq_client_core::render_heading(heading))
    });
    // A frame is over at once, so a new speed counts from the next one.
    controls.intent_at(
        &controls.granted.latest(),
        &physical,
        scripted,
        focused && !orbit_input_paused,
        (yaw, heading),
        look.as_ref(),
    )
}

/// The states a player on foot meets, whatever way they go.
fn on_foot(
    reads: &InputReads,
    controls: &Controls,
    entered: &Entered,
    settled: &Ready,
    steered: &Steered,
) -> States {
    let InputReads { delta, online, .. } = reads;
    let states = held(controls, entered, settled)
        .and(owned(reads, controls, entered))
        .with(State::NotReady, delta.is_none())
        .with(State::MeleeWaiting, steered.melee_waiting)
        .with(State::BoatPending, controls.carrier.boat_pending.is_some())
        .with(
            State::Airborne,
            controls
                .vertical
                .airborne
                .as_ref()
                .is_some_and(|airborne| airborne.velocity() != 0. || airborne.peak().is_some()),
        )
        .with(State::LandingUntold, controls.vertical.unreported.is_some())
        .with(State::Swimming, settled.swimming)
        .with(State::Shoreline, steered.shoreline_active)
        .with(
            State::GroundUnread,
            reads.levitating
                || !entered.client.owns_ground_frames()
                || !crate::generations::dialect(online.world().generation()).ground_frames_read,
        );
    #[cfg(any(test, feature = "testing"))]
    let states = states.with(State::GroundUnread, controls.test.suppress_ground);
    states
}
