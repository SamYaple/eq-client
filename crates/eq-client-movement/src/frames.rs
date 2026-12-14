//! The input system's fourth phase: the producers of completed frames,
//! swimming and walking, which take the frame where they own it.

use super::enter::Entered;
use super::ready::Ready;
use super::steer::Steered;
use super::{
    Act, Controls, Duration, InputReads, InputWrites, Keyboard, MotionInput, Vec3, Viewing,
    carrier_walking_world, frame, frame_swim, ground, melee, physics, raised_walk, stroke_pitch,
    walking,
};

/// Runs the completed-frame producers in the order the system always had
/// them: the surface keys, the swim frame, then the ground frame. None
/// means one of them took the frame, or the swim frame waits on its world.
/// Otherwise returns whether the keys keep a surface run going.
pub(crate) fn frames(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
    steered: &Steered,
) -> Option<bool> {
    let surface_input = surface(reads, writes, settled, steered);
    swim(reads, writes, entered, settled, steered)?;
    ground(reads, writes, entered, settled, steered)?;
    Some(surface_input)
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

/// Whether the keys keep a surface run going; pauses it where they do not.
fn surface(
    reads: &InputReads,
    writes: &mut InputWrites,
    settled: &Ready,
    steered: &Steered,
) -> bool {
    let Ready {
        focused,
        standing,
        water_enabled,
        ..
    } = *settled;
    let Steered { keyboard, .. } = steered;
    let InputReads { keys, look, .. } = reads;
    let InputWrites { controls, .. } = writes;
    let scripted = keys.scripted();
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
    if !frame::surface_continues(frame::SurfaceRunFacts {
        water: water_enabled,
        focused,
        standing,
        stunned: controls.choices.stun_active,
        input: surface_input,
    }) {
        controls.water.surface.pause();
    }
    surface_input
}

/// Runs the swim frame. None where it took the frame, or where it waits on
/// a world or body that is gone.
fn swim(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
    steered: &Steered,
) -> Option<()> {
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
    let scripted = keys.scripted();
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
        let eligible = swim_eligible(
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
        );
        #[cfg(any(test, feature = "testing"))]
        let eligible = eligible && !controls.test.suppress_floor_swim;
        if frame_swim::input(
            controls,
            frame_swim::Context {
                world,
                online: *online,
                outbox: *outbox,
                now,
                delta,
                height: body.height,
                offset: body.feet_offset,
                eligible,
                facing,
                pitch,
                body_pitch: camera.look_pitch(),
            },
            intent,
        ) {
            return None;
        }
    } else if controls.water.floor_swim.active() || controls.water.floor_swim.pending() {
        controls.water.floor_swim.unavailable(now);
        if controls.water.floor_swim.pending() {
            return None;
        }
    }
    Some(())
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
    let scripted = keys.scripted();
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

/// Whether the swim frame may take this frame, a tap between frames and a
/// passive body counted.
fn swim_eligible(
    reads: &InputReads,
    controls: &Controls,
    entered: &Entered,
    settled: &Ready,
    steered: &Steered,
    stroke: &Stroke,
) -> bool {
    let Stroke {
        intent,
        facing,
        pitch,
        held,
        at_line,
        placement_blocked,
    } = *stroke;
    let Entered {
        detached,
        flying,
        stunned,
        ..
    } = *entered;
    let Ready {
        focused,
        standing,
        scripted_facing,
        swimming,
        ..
    } = *settled;
    let Steered {
        shoreline_active,
        guided_script_turn,
        ..
    } = *steered;
    let Steered {
        keyboard,
        movement_keys,
        ..
    } = steered;
    let InputReads { keys, online, .. } = reads;
    let between_frame_tap = keyboard.tapped(*movement_keys);
    // Losing keyboard ownership stops new input. The established wet
    // controller still observes idle frames and the body's passive sink.
    let passive = frame::passive_swim(frame::PassiveSwimFacts {
        detached,
        stunned,
        granted: controls.granted.speed.is_some(),
        active: controls.water.floor_swim.active(),
        idle: intent.direction == Vec3::ZERO && intent.turn == 0.,
    });
    frame::swim_frame(frame::SwimFrameFacts {
        read: crate::generations::dialect(online.world().generation()).swim_frames_read,
        focused,
        passive,
        tapped_between: between_frame_tap,
        at_line,
        jumping: controls.vertical.jump.is_some(),
        crouching: controls.vertical.crouch.is_some(),
        supported: frame_swim::supports(controls, &intent, facing, pitch),
        standing,
        swimming,
        flying,
        placement_blocked,
        pad: controls.pad.is_some(),
        riding: controls.carrier.riding.is_some(),
        boating: controls.carrier.boat.is_some() || controls.carrier.visual_boat.is_some(),
        stunned: controls.choices.stun_active,
        shoreline: shoreline_active,
        straddling: controls
            .granted
            .straddle
            .is_some_and(|(_, latest)| controls.speeds() != latest),
        following: controls.following.is_some(),
        script_routing: keys.script_routing(),
        // A scripted face uses the achieved, rate-limited heading above.
        // Keep replaying those frames from the established wet state.
        script_faces: scripted_facing.is_some()
            && !(controls.water.floor_swim.active() && guided_script_turn),
        jump_key: held.held(Act::Jump),
        duck_key: held.held(Act::Duck),
        water_jump: controls.water.water_jump.is_some(),
        surface_hop: controls.water.surface_hop_applied.is_some(),
        ground_frame: controls.ground.current.is_some(),
        fly_option: controls.choices.movement_options.fly,
    })
}

/// Runs the ground frame. None where it took the frame.
fn ground(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
    steered: &Steered,
) -> Option<()> {
    let Entered {
        trace_melee,
        client,
        ..
    } = *entered;
    let Ready { posture, now, .. } = *settled;
    let Ready { own_world, .. } = settled;
    let Steered {
        manual,
        melee_waiting,
        ..
    } = *steered;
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
        let eligible = ground_eligible(reads, controls, entered, settled, steered);
        #[cfg(any(test, feature = "testing"))]
        let eligible = eligible && !controls.test.suppress_ground;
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
        let walking_world = carrier_walking_world(world, client, body.feet_offset, false, false);
        if ground::input(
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
                eligible,
                mouse_heading,
                headroom: ground::Headroom::new(client, online.world(), body, *mounted, raised),
            },
            intent,
        ) {
            if trace_melee {
                melee::held(if melee_waiting {
                    "native_ground_handoff"
                } else if manual {
                    "native_ground_manual"
                } else {
                    "native_ground"
                });
            }
            controls.water.swim_owner.invalidate_reset("ground_owner");
            controls.water.floor_swim.invalidate_reset();
            return None;
        }
    }
    Some(())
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
    controls.intent(
        &physical,
        scripted,
        focused && !orbit_input_paused,
        (yaw, heading),
        look.as_ref(),
    )
}

/// Whether the ground frame may take this frame.
fn ground_eligible(
    reads: &InputReads,
    controls: &Controls,
    entered: &Entered,
    settled: &Ready,
    steered: &Steered,
) -> bool {
    let Entered { client, flying, .. } = *entered;
    let Ready {
        focused,
        standing,
        lying,
        scripted_facing,
        swimming,
        ..
    } = *settled;
    let Steered {
        shoreline_active,
        melee_waiting,
        ..
    } = *steered;
    let InputReads {
        keys,
        delta,
        online,
        ..
    } = reads;
    let scripted = keys.scripted();
    frame::ground_frame(frame::GroundFrameFacts {
        melee_waiting,
        timed: delta.is_some(),
        read: !reads.levitating
            && client.owns_ground_frames()
            && crate::generations::dialect(online.world().generation()).ground_frames_read,
        focused,
        standing,
        lying,
        flying,
        swimming,
        shoreline: shoreline_active,
        stunned: controls.choices.stun_active,
        straddling: controls.granted.straddle.is_some(),
        following: controls.following.is_some(),
        script_routing: keys.script_routing(),
        script_keys: !scripted.is_empty(),
        script_faces: scripted_facing.is_some(),
        unreported: controls.vertical.unreported.is_some(),
        jumping: controls.vertical.jump.is_some(),
        crouching: controls.vertical.crouch.is_some(),
        pad: controls.pad.is_some(),
        riding: controls.carrier.riding.is_some(),
        boating: controls.carrier.boat.is_some()
            || controls.carrier.boat_pending.is_some()
            || controls.carrier.visual_boat.is_some(),
        airborne: controls
            .vertical
            .airborne
            .as_ref()
            .is_some_and(|airborne| airborne.velocity() != 0. || airborne.peak().is_some()),
        normal_speed: controls.choices.movement_options.run_speed_multiplier
            == eq_client_core::movement::RunSpeedMultiplier::NORMAL,
    })
}
