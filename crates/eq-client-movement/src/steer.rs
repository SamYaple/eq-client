//! The input system's third phase: the keys are read, the turn's owner is
//! chosen and the facing turned, and a release is told to the drawn body.

use super::enter::Entered;
use super::ready::Ready;
use super::{
    Act, ActSet, Capability, Crouch, Drawn, Duration, InputReads, InputWrites, Instant, Keyboard,
    MotionInput, Notice, TOO_TIRED_TO_JUMP, Vec3, arc, boats, debug, frame, key_turn, melee,
    swim_stroke, too_tired_to_jump, turn_cap,
};

/// What a frame knows once its keys are read and its facing is turned.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
pub(crate) struct Steered {
    /// The shoreline holds the player this frame.
    pub shoreline_active: bool,
    /// The keys as the frame sampled them, a script's walk included.
    pub keyboard: Keyboard,
    /// The most steps the turn ramp takes for the player's race.
    pub cap: f32,
    /// The keys that move the player, with jump and duck while flying.
    pub movement_keys: ActSet,
    /// The keys with the taps since the last frame, not yet taken.
    pub ownership_keys: Keyboard,
    /// The side the keys ask melee positioning to orbit to.
    pub orbit_side: f32,
    /// The player's own input owns the move.
    pub manual: bool,
    /// Melee positioning's side keys are held back from the ordinary move.
    pub orbit_input_paused: bool,
    /// Melee positioning is about to move the player.
    pub melee_waiting: bool,
}

/// Reads the keys and turns the player, in the order the system always had
/// it: the jump and its wind-up, the key sample, whose the move is, melee
/// positioning's yield, the guided or keyed turn, the shoreline's stroke,
/// and the release.
pub(crate) fn steer(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
) -> Steered {
    let shoreline_active = writes.controls.water.shoreline.active();
    jump(reads, writes, entered, settled, shoreline_active);
    let Sampled {
        keyboard,
        cap,
        movement_keys,
        ownership_keys,
    } = sample(reads, writes, entered, settled);
    // A fresh turn press ends follow even when a seat holds the facing
    // or the last movement step still needs an answer. Keep the ordinary
    // turn ramp and the pending step intact.
    if settled.focused
        && writes.controls.following.is_some()
        && keyboard
            .fresh(ActSet::of(&[Act::TurnLeft, Act::TurnRight]))
            .next()
            .is_some()
    {
        super::follow::finish(
            writes.controls,
            &mut writes.said,
            super::follow::End::Stopped,
        );
    }
    let own = own(reads, writes, settled, &ownership_keys);
    let Yielded {
        orbit_input_paused,
        context_holds,
        melee_waiting,
    } = yield_melee(reads, writes, entered, settled, own, &keyboard);
    let guidance = guidance(reads, writes, settled, own, context_holds);
    face(reads, writes, settled, guidance.as_ref(), &keyboard, cap);
    shoreline(reads, writes, settled, shoreline_active, &keyboard);
    release(reads, writes, entered, settled, shoreline_active, &keyboard);
    Steered {
        shoreline_active,
        keyboard,
        cap,
        movement_keys,
        ownership_keys,
        orbit_side: own.orbit_side,
        manual: own.manual,
        orbit_input_paused,
        melee_waiting,
    }
}

/// The key sample.
struct Sampled {
    keyboard: Keyboard,
    cap: f32,
    movement_keys: ActSet,
    ownership_keys: Keyboard,
}

/// Whose the move is.
#[derive(Clone, Copy)]
struct Own {
    orbit_side: f32,
    orbit_active: bool,
    manual: bool,
}

/// What melee positioning's yield left.
#[derive(Clone, Copy)]
struct Yielded {
    orbit_input_paused: bool,
    context_holds: bool,
    melee_waiting: bool,
}

/// Whose facing a turn changes, and when.
#[derive(Clone, Copy)]
struct Turning<'a> {
    now: Instant,
    cap: f32,
    /// A route's guidance is faced at once.
    snaps: bool,
    player: &'a eq_client_core::PlayerState,
    drawn: &'a Drawn,
}

/// Takes a jump the keys ask for, where the frame may jump, and hands a
/// finished wind-up crouch to the launch. Swimming and the shoreline drop
/// both.
fn jump(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
    shoreline_active: bool,
) {
    let Entered {
        detached, flying, ..
    } = *entered;
    let Ready {
        focused,
        posture,
        lying,
        now,
        swimming,
        ..
    } = *settled;
    let InputReads {
        keys,
        online,
        resources,
        ..
    } = reads;
    let InputWrites { controls, said, .. } = writes;
    if swimming || shoreline_active {
        controls.vertical.jump = None;
        controls.vertical.crouch = None;
    }
    // Held until the next sample; jumps rise and fall like falls, so only
    // where the session takes both, and no sooner after the last than the
    // generation's program allows. A rooted player's jump is refused where the
    // generation's program refuses it (read R22 c): the press is dropped.
    // Nor does a seated player or a looter jump, and nothing stands them for
    // it: the jump waits on the can-move flag, which only standing and
    // ducking pass (read R19 c; the Mac-era client inferred, 6.600).
    let gate = online.world().generation().jump_gate();
    match frame::jump(frame::JumpFacts {
        focused,
        pressed: keys.pressed(Act::Jump) || keys.script_jumps(),
        flying,
        swimming,
        shoreline: shoreline_active,
        stunned: online.world().is_stunned(),
        lying,
        posture,
        only_standing_or_ducking: gate.only_standing_or_ducking,
        rooted: controls.granted.speed == Some(0.0),
        root_jumps: online.world().generation().root().jumps,
        airborne: controls.vertical.airborne.is_some(),
        crouching: controls.vertical.crouch.is_some(),
        offered: online.world().can(Capability::Jumping),
        too_soon: gate.too_soon(controls.vertical.last_jump, now),
        too_tired: too_tired_to_jump(
            online.world().vitals().endurance,
            resources.map(|(_, endurance)| endurance),
        ),
    }) {
        frame::Jump::None => {}
        frame::Jump::TooSoon => {
            debug!(target: "eq_client_render::motion::steer", "Jump refused: too soon after the last");
        }
        // A script holds it, and would be told in every frame.
        frame::Jump::TooTired if !keys.pressed(Act::Jump) => {}
        frame::Jump::TooTired => said.push(Notice::TextOr {
            id: TOO_TIRED_TO_JUMP,
            fallback: "You are too tired to jump.".into(),
        }),
        frame::Jump::Launch => controls.vertical.jump = Some(now),
    }
    // A completed wind-up hands the jump to the normal launch path. That
    // path makes one tested stand decision; a refused stand does not cancel
    // the jump or cause a second posture attempt.
    if let Some(Crouch::Until(due)) = controls.vertical.crouch.filter(|crouch| match crouch {
        Crouch::Until(due) => now >= *due,
        Crouch::Over => false,
    }) {
        controls.vertical.crouch = None;
        controls.vertical.jump = (!detached).then_some(due);
        controls.vertical.crouch = Some(Crouch::Over);
    }
}

/// Samples the keys: the turn keys' ramp, and the movement keys' taps since
/// the last frame.
fn sample(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
) -> Sampled {
    let Entered { flying, .. } = *entered;
    let Ready {
        native_focused,
        focused,
        reads_keys,
        lying,
        seat_holds_facing,
        now,
        locked_camera,
        ..
    } = *settled;
    let InputReads {
        keys, online, look, ..
    } = reads;
    let InputWrites { controls, .. } = writes;
    let scripted = keys.scripted();
    let mut keyboard = keys.board.clone();
    if !native_focused {
        keyboard.reset_all();
    }
    // What the autorun latch carries on reads as held keys from here on,
    // whoever has the keyboard. Its forward is autorun, which has its own way.
    if reads_keys {
        keyboard.carry(controls.choices.carried);
    }
    // The turn keys ramp up from the frame one is first held, and start
    // over when the way changes or both are let go.
    // A locked orbit can read an authored turn while a text field has the
    // keyboard. The physical keys have already been cleared then.
    let authored_orbit =
        locked_camera && settled.melee_available && !keys.script_orbit_keys.is_empty();
    let turn_keys = frame::turn_keys(frame::TurnKeysFacts {
        focused: reads_keys || authored_orbit,
        lying: lying || seat_holds_facing,
        camera_locked: locked_camera,
        look_held: look.is_some_and(|look| look.held),
    });
    let turning = if turn_keys.read {
        let held = |act| {
            ((focused || authored_orbit) && scripted.contains(act))
                || keyboard.held(act)
                || (authored_orbit && keys.script_orbit_keys.contains(act))
        };
        f32::from(held(Act::TurnLeft)) - f32::from(held(Act::TurnRight))
    } else {
        0.0
    };
    let cap = turn_cap(online.world().player().map_or(0, |player| player.race));
    controls.observe_turn(turning, now, cap, turn_keys.turns);
    // Poll actual held input before the worker/sample gates. Position remains
    // on its ordinary path; facing consumes only frames with a held turn.
    let mut movement_keys = Act::MOVING;
    if flying {
        movement_keys = movement_keys.with(ActSet::of(&[Act::Jump, Act::Duck]));
    }
    controls
        .sample
        .taps
        .observe(&keyboard, movement_keys, focused, now);
    // Decide ownership before native ground can retain an idle frame. Observe
    // buffered taps without consuming them or giving them a physical duration.
    let ownership_keys = controls.sample.taps.sample(&keyboard);
    Sampled {
        keyboard,
        cap,
        movement_keys,
        ownership_keys,
    }
}

/// Whose the move is: the player's own keys and mouse, or melee
/// positioning's. Forward, back or a mouse run release melee's hold.
fn own(
    reads: &InputReads,
    writes: &mut InputWrites,
    settled: &Ready,
    ownership_keys: &Keyboard,
) -> Own {
    let Ready {
        focused,
        melee_available,
        scripted_facing,
        mouse_aim,
        locked_camera,
        ..
    } = *settled;
    let InputReads {
        keys, online, look, ..
    } = reads;
    let InputWrites { controls, .. } = writes;
    let scripted = keys.scripted();
    // The side keys melee positioning orbits by count wherever it may move
    // the player.
    let orbit_side = if melee_available {
        melee::side(ownership_keys, keys.orbit_input())
    } else {
        0.
    };
    let break_lock = frame::breaks_hold(
        controls.choices.latched().intersects(Act::RUNNING),
        focused,
        melee::breaks(ownership_keys, scripted)
            || look.as_ref().is_some_and(|look| look.held && look.left),
    );
    if break_lock {
        controls.melee.release("forward_or_back");
    }
    let orbit_active = controls.melee.active();
    let look_held = look.as_ref().is_some_and(|look| look.held);
    let manual = frame::manual(frame::ManualFacts {
        broke_hold: break_lock,
        script_steers: keys.script_steers(),
        script_orbit_keys: !keys.script_orbit_keys.is_empty(),
        orbiting: orbit_active,
        focused,
        requested: (!locked_camera && look_held) || ownership_keys.holding(scripted).requested(),
        stance_key: [Act::Jump, Act::Duck]
            .into_iter()
            .any(|act| ownership_keys.holding(scripted).held(act)),
        free_camera: !locked_camera,
        look_held,
        aiming: mouse_aim.is_some_and(|yaw| yaw != 0.),
        mouse_turning: controls.turn.mouse_turn != 0.,
        heading_off: controls.turn.mouse_heading.is_some_and(|heading| {
            online
                .world()
                .player()
                .is_some_and(|player| arc(controls.stands(player.position).heading, heading) != 0.)
        }),
        released_turn: controls.turn.released_turn != 0.,
        walk_pressed: keys.pressed(Act::Walk),
        script_faces: scripted_facing.is_some(),
    });
    Own {
        orbit_side,
        orbit_active,
        manual,
    }
}

/// Lets melee positioning yield to the player's own input, hold for what
/// the player is doing, or go on, and observes the side keys it orbits by.
fn yield_melee(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
    own: Own,
    keyboard: &Keyboard,
) -> Yielded {
    let Own {
        orbit_side,
        orbit_active,
        manual,
    } = own;
    let Entered {
        flying, stunned, ..
    } = *entered;
    let Ready {
        melee_available,
        melee_enabled,
        standing,
        now,
        swimming,
        ..
    } = *settled;
    let InputReads {
        keys,
        online,
        question,
        ..
    } = reads;
    let InputWrites { controls, .. } = writes;
    let casting_holds = online.world().casting().holds_actions();
    let question_open = *question;
    // While orbit owns lateral input, a paused cast or modal question must not
    // replay that same input as manual strafe through the ordinary controller.
    let orbit_input_paused =
        frame::orbit_input_paused(orbit_active, manual, casting_holds || question_open);
    let melee_context = frame::MeleeContextFacts {
        enabled: melee_enabled,
        rooted: controls.granted.speed == Some(0.),
        state: frame::MeleeStateFacts {
            standing,
            stunned,
            flying,
            swimming,
            camping: online.world().camp().is_some(),
            casting: casting_holds,
            asked: question_open,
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
    };
    let context_holds = frame::melee_context_holds(melee_context);
    let melee_turn = frame::melee_turn(
        manual,
        melee_available,
        controls.following.is_some(),
        melee_context,
    );
    match melee_turn {
        frame::MeleeTurn::Yields => {
            controls.melee.yield_input(now);
            controls.melee.suspend("input_owner");
        }
        frame::MeleeTurn::Held => controls.melee.suspend("context"),
        frame::MeleeTurn::Free => controls.melee.resume(now),
    }
    let melee_free = melee_turn == frame::MeleeTurn::Free;
    let orbit_eligible = orbit_active && melee_free && controls.melee.ready(now);
    let observed_side = if melee_available {
        melee::side(keyboard, keys.orbit_input())
    } else {
        0.
    };
    controls
        .melee
        .observe_orbit(observed_side, now, orbit_eligible);
    let melee_waiting = orbit_active
        && melee_free
        && controls.melee.ready(now)
        && !controls.melee.native_idle(online.world(), orbit_side, now);
    Yielded {
        orbit_input_paused,
        context_holds,
        melee_waiting,
    }
}

/// The heading something other than the keys asks the player to face, and
/// who asks: a script's guidance, else melee positioning's facing goal.
fn guidance(
    reads: &InputReads,
    writes: &InputWrites,
    settled: &Ready,
    own: Own,
    context_holds: bool,
) -> Option<(f32, key_turn::Source)> {
    let Own {
        orbit_side, manual, ..
    } = own;
    let Ready {
        melee_available,
        now,
        ..
    } = *settled;
    let Ready {
        script_guidance, ..
    } = settled;
    let InputReads {
        online,
        attack,
        spawned,
        ..
    } = reads;
    let InputWrites { controls, .. } = writes;
    script_guidance
        .as_ref()
        .map(|(goal, run)| (*goal, key_turn::Source::Script(run.clone())))
        .or_else(|| {
            if manual || context_holds || !melee_available || controls.following.is_some() {
                return None;
            }
            let player = online.world().player()?;
            let (body, _) = spawned.as_ref()?;
            let goal_body = melee::Body {
                position: controls.stands(player.position),
                height: body.height,
                offset: body.feet_offset,
                seconds: controls.next_span(now),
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
            let goal = controls.melee.facing_goal(
                online.world(),
                &goal_body,
                controls.melee_input(orbit_side),
                now,
            )?;
            Some((
                goal,
                key_turn::Source::Melee {
                    admission: online.world().session_id()?,
                    attack: attack.map_or(0, |attack| attack.intent),
                    choice: online.world().next_target_request(),
                },
            ))
        })
}

/// Turns the held facing: by guidance where it owns the turn, by the turn
/// keys where they do, and otherwise yields it.
fn face(
    reads: &InputReads,
    writes: &mut InputWrites,
    settled: &Ready,
    guidance: Option<&(f32, key_turn::Source)>,
    keyboard: &Keyboard,
    cap: f32,
) {
    let Ready {
        focused,
        reads_keys,
        lying,
        seat_holds_facing,
        now,
        ..
    } = *settled;
    let Ready { own_world, .. } = settled;
    let InputReads {
        keys,
        delta,
        online,
        collision,
        spawned,
        viewing,
        look,
        ..
    } = reads;
    let InputWrites { controls, .. } = writes;
    let scripted = settled.scripted(keys);
    let moving_world = own_world.as_ref().or(*collision);
    let frame_turns =
        crate::generations::dialect(online.world().generation()).frame_turns && delta.is_some();
    #[cfg(any(test, feature = "testing"))]
    let frame_turns = frame_turns && !controls.test.suppress_key_facing;
    if let (true, Some(player), Some((_, drawn)), Some(camera)) = (
        frame_turns || guidance.is_some(),
        online.world().player(),
        spawned.as_ref(),
        *viewing,
    ) {
        let mut physical = keyboard.clone();
        physical.clear();
        let intent = controls.intent(
            &physical,
            scripted,
            reads_keys,
            (camera.yaw, controls.stands(player.position).heading),
            look.as_ref(),
        );
        let owner = frame::TurnOwnerFacts {
            focused: reads_keys,
            stunned: controls.choices.stun_active,
            placed: moving_world.is_some(),
            following: controls.following.is_some(),
            mouse_heads: controls.turn.mouse_heading.is_some(),
        };
        let own = frame::owns_key_turn(frame::KeyTurnFacts {
            owner,
            lying: lying || seat_holds_facing,
            melee_faces: controls.melee.owns_facing(),
            free: intent.preserve_facing || intent.direction == Vec3::ZERO,
        });
        let turning = Turning {
            now,
            cap,
            snaps: settled.route_snaps,
            player,
            drawn,
        };
        if let Some(guidance) = guidance.filter(|(_, source)| {
            frame::follows_guidance(frame::TurnOwnerFacts {
                focused: match source {
                    key_turn::Source::Melee { .. } => settled.melee_available,
                    key_turn::Source::Script(_) => focused,
                },
                ..owner
            })
        }) {
            guide(reads, writes, &turning, guidance);
        } else if own {
            turn_by_keys(reads, writes, &turning, &intent);
        } else {
            controls.yield_key_facing(*drawn);
        }
    }
}

/// Turns the held facing toward what guidance asks, taking the facing up
/// first where another source held it.
fn guide(
    reads: &InputReads,
    writes: &mut InputWrites,
    turning: &Turning,
    guidance: &(f32, key_turn::Source),
) {
    let Turning {
        now,
        cap,
        snaps,
        player,
        drawn,
    } = *turning;
    let (goal, source) = guidance;
    let InputReads { delta, online, .. } = reads;
    let InputWrites { controls, .. } = writes;
    let carrier = controls.carrier.visual_boat.and_then(|frame| {
        online
            .world()
            .carriers()
            .latest(frame.sample.spawn_id)
            .filter(|report| report.sample().incarnation == frame.sample.incarnation)
            .map(|report| boats::DisplayFrame {
                sample: report.sample(),
                pose: report.pose(now),
            })
    });
    let restoring = controls.turn.restore_key_facing;
    if controls
        .turn
        .key_facing
        .as_ref()
        .is_none_or(|facing| facing.source.as_ref() != Some(source))
    {
        controls.yield_key_facing(*drawn);
        let forward = drawn.rotation * Vec3::Z;
        let heading = if std::mem::take(&mut controls.turn.restore_key_facing) {
            controls
                .carrier
                .boat
                .and_then(|riding| riding.carried(online.world().carriers(), now))
                .map_or(controls.stands(player.position).heading, |riding| {
                    riding.position.heading
                })
        } else {
            eq_client_core::world_heading(forward.x.atan2(forward.z))
        };
        controls.turn.key_facing = Some(key_turn::Facing::new(heading, now, carrier));
    }
    let facing = controls
        .turn
        .key_facing
        .as_mut()
        .expect("guidance facing owner");
    facing.source = Some(source.clone());
    facing.carry(carrier);
    if snaps && matches!(source, key_turn::Source::Script(_)) {
        facing.snap(now, *goal);
    } else {
        facing.guide(
            now,
            if restoring {
                Duration::ZERO
            } else {
                delta.unwrap_or(Duration::ZERO)
            },
            *goal,
            cap,
        );
    }
    controls.turn.facing = None;
    controls.turn.released_turn = 0.;
}

/// Turns the held facing by the turn keys, and keeps what the turn had
/// left when they are let go.
fn turn_by_keys(
    reads: &InputReads,
    writes: &mut InputWrites,
    turning: &Turning,
    intent: &MotionInput,
) {
    let Turning {
        now,
        cap,
        player,
        drawn,
        ..
    } = *turning;
    let InputReads { delta, online, .. } = reads;
    let InputWrites { controls, .. } = writes;
    if controls
        .turn
        .key_facing
        .as_ref()
        .is_some_and(|facing| facing.source.is_some())
    {
        controls.yield_key_facing(*drawn);
        controls.turn.released_turn = 0.;
    }
    let carrier = controls.carrier.visual_boat.and_then(|frame| {
        online
            .world()
            .carriers()
            .latest(frame.sample.spawn_id)
            .filter(|report| report.sample().incarnation == frame.sample.incarnation)
            .map(|report| boats::DisplayFrame {
                sample: report.sample(),
                pose: report.pose(now),
            })
    });
    let accepted_heading = controls
        .carrier
        .boat
        .and_then(|riding| riding.carried(online.world().carriers(), now))
        .map_or(controls.stands(player.position).heading, |riding| {
            riding.position.heading
        });
    if controls.turn.key_facing.is_none() && intent.turn != 0. {
        let forward = drawn.rotation * Vec3::Z;
        let heading = if std::mem::take(&mut controls.turn.restore_key_facing) {
            accepted_heading
        } else {
            eq_client_core::world_heading(forward.x.atan2(forward.z))
        };
        controls.turn.key_facing = Some(key_turn::Facing::new(heading, now, carrier));
    }
    let turn = controls
        .turn
        .turn_held
        .filter(|_| intent.turn != 0.)
        .map(|(_, since)| (intent.turn, since));
    let remaining = if let Some(facing) = controls.turn.key_facing.as_mut() {
        facing.carry(carrier);
        facing.observe(now, delta.unwrap_or(Duration::ZERO), turn, cap);
        if turn.is_none() {
            // A final ordinary sample reports the actual held-facing
            // remainder, excluding the key-up frame's old inclusive step.
            Some(arc(accepted_heading, facing.heading))
        } else {
            None
        }
    } else {
        None
    };
    if let Some(remaining) = remaining {
        controls.turn.released_turn = remaining;
    }
}

/// Lets the shoreline see the stroke the keys ask for while the player
/// swims or it holds them.
fn shoreline(
    reads: &InputReads,
    writes: &mut InputWrites,
    settled: &Ready,
    shoreline_active: bool,
    keyboard: &Keyboard,
) {
    let Ready {
        reads_keys,
        scripted_facing,
        now,
        swimming,
        ..
    } = *settled;
    let InputReads {
        keys,
        online,
        viewing,
        look,
        ..
    } = reads;
    let InputWrites { controls, .. } = writes;
    let scripted = settled.scripted(keys);
    if reads_keys
        && !controls.choices.stun_active
        && (swimming || shoreline_active)
        && let (Some(player), Some(camera)) = (online.world().player(), *viewing)
    {
        let heading = controls
            .turn
            .mouse_heading
            .or(scripted_facing)
            .or(controls.turn.facing)
            .unwrap_or(player.position.heading);
        let yaw = if controls.turn.mouse_heading.is_some() {
            super::behind(eq_client_core::render_heading(heading))
        } else {
            camera.yaw
        };
        let intent = controls.intent(
            keyboard,
            scripted,
            reads_keys,
            (yaw, heading),
            look.as_ref(),
        );
        let (stroke, forward_up) = swim_stroke(
            intent.direction,
            intent.mode,
            (keyboard, scripted),
            (camera, look.as_ref()),
            controls.choices.autorun,
        );
        controls.water.shoreline.observe(now, stroke, forward_up);
    }
}

/// Tells the drawn body whether the keys were let go this frame with
/// nothing else moving the player, so it may glide on its own clock.
fn release(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
    shoreline_active: bool,
    keyboard: &Keyboard,
) {
    let Entered { flying, .. } = *entered;
    let Ready {
        reads_keys,
        free,
        standing,
        scripted_facing,
        mouse_aim,
        swimming,
        ..
    } = *settled;
    let Ready { own_world, .. } = settled;
    let InputReads {
        keys,
        online,
        collision,
        spawned,
        viewing,
        look,
        aim,
        ..
    } = reads;
    let InputWrites { controls, .. } = writes;
    let scripted = settled.scripted(keys);
    let moving_world = own_world.as_ref().or(*collision);
    // Read held intent before the pending/sample gates. This only selects a
    // display clock: it does not consume taps, end `moving`, or send a stop.
    controls.prepare_translation_restore(online.world());
    let release_safe = frame::release_safe(frame::ReleaseFacts {
        drawn: controls.display.visual.is_some(),
        own_step: controls.sample.release_sample,
        free,
        stunned: controls.choices.stun_active,
        standing,
        flying,
        swimming,
        shoreline: shoreline_active,
        following: controls.following.is_some(),
        melee_driving: controls.melee.driving(),
        script_routing: keys.script_routing(),
        riding: controls.carrier.riding.is_some(),
        boating: controls.carrier.boat.is_some() || controls.carrier.visual_boat.is_some(),
        jumping: controls.vertical.jump.is_some(),
        crouching: controls.vertical.crouch.is_some(),
        script_faces: scripted_facing.is_some(),
        mouse_turns: mouse_aim.is_some_and(|yaw| yaw != 0.0),
        aim_acquired: aim.as_ref().is_some_and(|aim| aim.acquired),
        airborne: controls
            .vertical
            .airborne
            .as_ref()
            .is_some_and(|airborne| airborne.velocity() != 0.0 || airborne.peak().is_some()),
    });
    #[cfg(any(test, feature = "testing"))]
    let release_safe = release_safe && !controls.test.suppress_release_catchup;
    let released = frame::released(frame::ReleasedFacts {
        safe: release_safe,
        turning: controls.turn.mouse_turn != 0.0 || controls.turn.released_turn != 0.0,
        idle: online
            .world()
            .player()
            .zip(*viewing)
            .is_some_and(|(player, camera)| {
                let intent = controls.intent(
                    keyboard,
                    scripted,
                    reads_keys,
                    (camera.yaw, controls.stands(player.position).heading),
                    look.as_ref(),
                );
                intent.direction == Vec3::ZERO && intent.turn == 0.0
            }),
        ordinary_ground: moving_world
            .zip(spawned.as_ref())
            .zip(online.world().player())
            .is_some_and(|((world, (body, _)), player)| {
                let feet = Vec3::from_array(eq_client_core::render_position(player.position))
                    - Vec3::Y * body.feet_offset;
                frame::ordinary_ground(world.liquid_contact(feet, body.height))
            }),
    });
    if let Some(visual) = controls.display.visual.as_mut() {
        visual.release_translation(released);
    }
}
