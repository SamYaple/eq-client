//! The input system's second phase: what a frame settles before it reads
//! the keys for a move.

use super::enter::Entered;
use super::{
    Act, ActSet, Capability, CollisionWorld, Held, InputReads, InputWrites, InstalledClient,
    Instant, KeyFacts, MAX_CYCLE, MOUSE_WIRE_RATE, Vec3, frame,
};

/// What a frame has settled when it comes to read the keys for a move.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
pub(crate) struct Ready {
    /// The game has the keyboard: no text field owns it.
    pub native_focused: bool,
    /// The movement keys are the player's, or a script's walk's.
    pub focused: bool,
    /// The player may move at all, whoever has the keyboard
    /// ([`frame::Keys::free`]).
    pub free: bool,
    /// The movement keys are read: they are the player's, or some go on by
    /// themselves by the autorun latch.
    pub reads_keys: bool,
    /// Automatic melee positioning may move the player.
    pub melee_available: bool,
    /// Melee positioning is on, asked for, and the session allows it.
    pub melee_enabled: bool,
    pub posture: Option<eq_client_core::PostureState>,
    pub standing: bool,
    pub lying: bool,
    /// The player sits, and the seat holds the body's facing.
    pub seat_holds_facing: bool,
    /// The posture is a duck the generation moves in.
    pub moves_ducked: bool,
    /// The facing a script holds, where it steers.
    pub scripted_facing: Option<f32>,
    /// The heading a script's guidance asks for, with its run.
    pub script_guidance: Option<(f32, std::sync::Arc<()>)>,
    /// A script's walk faces its route's ways at once.
    pub route_snaps: bool,
    /// The generation sends the mouse's heading as snapshots.
    pub heading_snapshots: bool,
    /// The mouse's turn this frame, where the mouse may steer.
    pub mouse_aim: Option<f32>,
    /// The frame's time.
    pub now: Instant,
    /// Melee positioning holds the camera.
    pub locked_camera: bool,
    /// The water's rules apply this frame.
    pub water_enabled: bool,
    /// The collision world the player's own moves meet, where it differs
    /// from the zone's: lava is liquid in it.
    pub own_world: Option<CollisionWorld>,
    pub swimming: bool,
}

/// Settles the frame in the order the system always had it: whose the keys
/// are, the posture and who steers, the mouse's turn, the walk and autorun
/// latches, what the last sample left, the water, and a headroom change in
/// hand. None means the frame ends here, waiting on that change or refused.
pub(crate) fn ready(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
) -> Option<Ready> {
    let Hold {
        native_focused,
        focused,
        free,
        melee_available,
        melee_enabled,
    } = hold(reads, writes, entered);
    let stance = stance(reads, writes, focused);
    let (heading_snapshots, mouse_aim) = mouse(reads, writes, stance.steering);
    latch(reads, writes, (focused, free), &stance);
    let (now, locked_camera) = settle(reads, writes, entered);
    let Water {
        enabled: water_enabled,
        own_world,
        swimming,
    } = water(reads, writes, entered, free);
    headroom(reads, writes, entered.client, swimming, now)?;
    let Stance {
        posture,
        standing,
        lying,
        seat_holds_facing,
        moves_ducked,
        scripted_facing,
        script_guidance,
        ..
    } = stance;
    Some(Ready {
        native_focused,
        focused,
        free,
        reads_keys: focused || free && !writes.controls.choices.carried.is_empty(),
        melee_available,
        melee_enabled,
        posture,
        standing,
        lying,
        seat_holds_facing,
        moves_ducked,
        scripted_facing,
        script_guidance,
        route_snaps: reads.keys.script_stride.snaps && heading_snapshots,
        heading_snapshots,
        mouse_aim,
        now,
        locked_camera,
        water_enabled,
        own_world,
        swimming,
    })
}

impl Ready {
    /// The acts a script holds, where its keys are read at all.
    pub(crate) fn scripted(&self, keys: &KeyFacts) -> ActSet {
        if self.focused {
            keys.scripted()
        } else {
            ActSet::NONE
        }
    }
}

/// Whose the keys are.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy)]
struct Hold {
    native_focused: bool,
    focused: bool,
    free: bool,
    melee_available: bool,
    melee_enabled: bool,
}

/// The posture and the steering.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
struct Stance {
    posture_facts: frame::PostureFacts,
    posture: Option<eq_client_core::PostureState>,
    standing: bool,
    lying: bool,
    seat_holds_facing: bool,
    moves_ducked: bool,
    posture_changed: bool,
    may_latch: bool,
    steering: frame::Steering,
    scripted_facing: Option<f32>,
    script_guidance: Option<(f32, std::sync::Arc<()>)>,
}

/// The water.
struct Water {
    enabled: bool,
    own_world: Option<CollisionWorld>,
    swimming: bool,
}

/// Whose the movement keys are this frame, and whether melee positioning
/// may move the player.
fn hold(reads: &InputReads, writes: &mut InputWrites, entered: &Entered) -> Hold {
    let Entered {
        trace_melee,
        detached,
        stunned,
        ..
    } = *entered;
    let InputReads {
        keys,
        online,
        attack,
        ..
    } = reads;
    let InputWrites { controls, .. } = writes;
    let native_focused = keys.focused();
    let frame::Keys {
        focused,
        free,
        melee: melee_available,
    } = frame::keys(frame::KeysFacts {
        native: native_focused,
        script_walk: keys.script_walk_available(),
        detached,
        stunned,
        granted: controls.granted.speed.is_some(),
    });
    let melee_requested = trace_melee && attack.is_some_and(|attack| attack.requested);
    let melee_enabled = melee_requested
        && [
            Capability::GameplayDepartures,
            Capability::Moving,
            Capability::Combat,
        ]
        .into_iter()
        .all(|capability| online.world().can(capability));
    Hold {
        native_focused,
        focused,
        free,
        melee_available,
        melee_enabled,
    }
}

/// The posture the frame runs in and who steers it. A lying player's
/// facing in hand is dropped.
fn stance(reads: &InputReads, writes: &mut InputWrites, focused: bool) -> Stance {
    let InputReads {
        keys,
        online,
        viewing,
        look,
        aim,
        ..
    } = reads;
    let InputWrites { controls, .. } = writes;
    // Where the program holds a lying player still (read R19 c), the keys
    // neither move nor turn them, nor jump; mouse look turns them in the
    // chase views only.
    let posture_facts = frame::PostureFacts::of(
        online.world(),
        controls.choices.posture,
        controls.choices.posture_changes,
    );
    let posture = posture_facts.posture;
    let frame::Posture {
        standing,
        lying,
        ducked: moves_ducked,
        changed: posture_changed,
        may_latch,
    } = frame::posture(posture_facts);
    let first_person = viewing.is_some_and(|camera| camera.is_first_person());
    // A seat holds the player's facing against the turn keys, the mouse
    // and a follow; the camera stays free.
    let seat_holds_facing = online.world().seat_holds_facing();
    if lying || seat_holds_facing {
        controls.turn.facing = None;
    }
    let scripted = keys.scripted();
    let offered_facing = keys.scripted_facing();
    let offered_guidance = focused.then(|| keys.scripted_guidance()).flatten();
    // Following owns the heading, so a mouse turn meanwhile is not kept for
    // the sample after it ends.
    let steering = frame::steering(frame::SteeringFacts {
        focused,
        lying,
        first_person,
        script_faces: offered_facing.is_some(),
        script_guides: offered_guidance.is_some(),
        script_turns: scripted.contains(Act::TurnLeft) || scripted.contains(Act::TurnRight),
        look_held: look.as_ref().is_some_and(|look| look.held),
        following: controls.following.is_some(),
        aim_interrupted: aim.as_ref().is_some_and(|aim| aim.interrupted),
        seated: seat_holds_facing,
    });
    let scripted_facing = offered_facing.filter(|_| steering.script_facing);
    let script_guidance = offered_guidance.filter(|_| steering.script_guidance);
    Stance {
        posture_facts,
        posture,
        standing,
        lying,
        seat_holds_facing,
        moves_ducked,
        posture_changed,
        may_latch,
        steering,
        scripted_facing,
        script_guidance,
    }
}

/// Takes up the mouse's turn: the heading it holds where the generation
/// sends snapshots, or the turn it adds. Returns whether it sends snapshots
/// and the mouse's aim, where the mouse may steer.
fn mouse(
    reads: &InputReads,
    writes: &mut InputWrites,
    steering: frame::Steering,
) -> (bool, Option<f32>) {
    let InputReads { online, aim, .. } = reads;
    let InputWrites { controls, .. } = writes;
    let mouse_allowed = steering.mouse;
    let heading_snapshots = online.world().generation().supports_heading_snapshots();
    let mouse_aim = aim
        .as_ref()
        .and_then(|aim| aim.horizontal)
        .filter(|_| mouse_allowed);
    controls.turn.mouse_heading = frame::mouse_heading(frame::MouseHeadingFacts {
        snapshots: heading_snapshots,
        allowed: mouse_allowed,
        aim: aim.as_ref().and_then(|aim| aim.heading),
        kept: controls.turn.mouse_heading,
        player: online
            .world()
            .player()
            .map(|player| controls.stands(player.position).heading),
    });
    controls.turn.mouse_turn = frame::mouse_turn(
        controls.turn.mouse_turn,
        mouse_aim.filter(|_| !heading_snapshots),
        MOUSE_WIRE_RATE * MAX_CYCLE,
    );
    (heading_snapshots, mouse_aim)
}

/// The walk toggle, the posture as now seen, and the autorun latch.
fn latch(
    reads: &InputReads,
    writes: &mut InputWrites,
    (focused, free): (bool, bool),
    stance: &Stance,
) {
    let Stance {
        posture_facts,
        posture,
        posture_changed,
        may_latch,
        ..
    } = *stance;
    let InputReads { keys, .. } = reads;
    let InputWrites { controls, .. } = writes;
    if focused && keys.pressed(Act::Walk) && controls.granted.walk_speed.is_some() {
        controls.choices.walking = !controls.choices.walking;
    }
    // Every change of the player's posture, theirs or the server's, turns
    // autorun off (read R19, 0x483556). Autorun pressed while sitting never
    // stands them (read R19c): the latch is dropped the same frame, so
    // nothing runs then or after they stand. A lying player's latch may stay
    // set and moves nothing while they lie (read R19 c); the stand clears it.
    // Titanium moves a ducking player ducked (read R23): its can-move test
    // passes them and its autorun key is gated only on can-act (reads R19 c,
    // R19c), so autorun pressed while ducked runs them ducked, and the duck
    // itself, a posture change, still ends it. Mac also moves ducked
    // (0x53f337, read 2026-11-24); neither generation stands here.
    // A lone standing the session reports at zone entry is the posture the
    // player enters with, not a change (read R24): the world counts only a
    // known posture changing, or a first one other than standing. Where the
    // program's entry stand changes the posture, the session reports the
    // posture before it and then the stand, so the count moves even when
    // both land between two frames, and autorun ends as the program's latch
    // clear does (R19).
    // A zone change resets the controls, and autorun with them
    // ([`Controls::reset`]): every admission and every zoning goes through
    // the online reset. Titanium's zone setup clears the latch on every
    // zone-in, whatever the posture (read R26), which that reset matches.
    // The Mac-era program is unread, and the same reset applies there as
    // before. Whether a movement key still held sets its bit again after the
    // clear is unread; held keys go on as before (inferred, 6.460). A known
    // posture becoming unknown also counts as a change here.
    controls.choices.posture_changes = posture_facts.changes;
    controls.choices.posture = posture;
    let latched = frame::autorun(
        controls.choices.latched(),
        frame::AutorunFacts {
            focused,
            toggled: keys.pressed(Act::Autorun),
            pressed: keys.pressed,
            // Opening the line while the player may not move leaves the latch.
            taken: if free { keys.taken } else { ActSet::NONE },
            looking: reads.look.as_ref().is_some_and(|look| look.held),
            scripted: keys.script_walk_available() || !keys.scripted().is_empty(),
            posture_changed,
            may_latch,
        },
    );
    controls.choices.latch(latched);
}

/// Settles what the last sample left, and lets melee positioning observe
/// the fight. Returns the frame's time and whether melee locks the camera.
fn settle(reads: &InputReads, writes: &mut InputWrites, entered: &Entered) -> (Instant, bool) {
    let Entered { trace_melee, .. } = *entered;
    let InputReads {
        online,
        attack,
        look,
        ..
    } = reads;
    let InputWrites { controls, .. } = writes;
    let now = controls.now();
    controls.restore_surface_trial();
    controls.settle(now);
    controls.melee.observe(
        online.world(),
        trace_melee,
        attack
            .filter(|attack| attack.requested)
            .map(|attack| attack.intent),
        now,
    );
    let locked_camera = controls.melee.camera_locked(online.world(), now);
    if locked_camera && !look.as_ref().is_some_and(|look| look.held && look.left) {
        controls.turn.mouse_heading = None;
        controls.turn.mouse_turn = 0.;
    }
    (now, locked_camera)
}

/// The water the frame runs in: whether its rules apply, the world the
/// player's own moves meet (lava and all), and whether they swim.
fn water(reads: &InputReads, writes: &mut InputWrites, entered: &Entered, free: bool) -> Water {
    let Entered { client, flying, .. } = *entered;
    let InputReads {
        keys,
        online,
        collision,
        spawned,
        ..
    } = reads;
    let InputWrites { controls, .. } = writes;
    let frame::Water {
        enabled: water_enabled,
        keeps_shoreline,
    } = frame::water(frame::WaterFacts {
        read: crate::generations::installed(client).water_read,
        flying,
        offered: online.world().can(Capability::Swimming),
        free,
        stunned: controls.choices.stun_active,
    });
    if !keeps_shoreline {
        controls.water.shoreline.reset();
    }
    // The player's own moves meet lava as the Titanium program's do and
    // swim it (R49-26; Adam's "always enter lava, as original"): held keys,
    // a script's held keys and strokes, autorun, and the falls they make.
    // Following and a script's route keep this client's guard against it,
    // a labelled safety, not the program's rule (review K1).
    // A body already in lava keeps swimming it whatever moves it, so a
    // follow or route started there carries it out instead of dropping it
    // through the lava onto its floor; the guard only keeps them from going
    // in (review L2). The view shares the world's geometry and obstacles,
    // so taking it costs a few reference counts (review L1).
    let in_lava = collision
        .zip(online.world().player())
        .is_some_and(|(world, player)| {
            // The origin, where the program reads deep liquid (R40).
            let origin = Vec3::from_array(eq_client_core::render_position(player.position));
            world.liquid_at(origin) == Some(eq_client_core::movement::Liquid::Lava)
        });
    let own_world = frame::own_moves(in_lava, controls.following.is_some(), keys.script_routing())
        .then(|| collision.and_then(CollisionWorld::own_moves))
        .flatten();
    let moving_world = own_world.as_ref().or(*collision);
    let swimming = water_enabled
        && moving_world
            .zip(spawned.as_ref())
            .zip(online.world().player())
            .is_some_and(|((world, (body, _)), player)| {
                let origin = Vec3::from_array(eq_client_core::render_position(player.position));
                world.in_swimmable_water(origin - Vec3::Y * body.feet_offset, body.height)
            });
    Water {
        enabled: water_enabled,
        own_world,
        swimming,
    }
}

/// Drives a headroom change in hand (a duck or a stand the walk waits on).
/// None where it ends the frame: the change is still on its way, or its
/// send was refused.
fn headroom(
    reads: &InputReads,
    writes: &mut InputWrites,
    client: InstalledClient,
    swimming: bool,
    now: Instant,
) -> Option<()> {
    let InputReads {
        online,
        collision,
        spawned,
        mounted,
        ..
    } = reads;
    let InputWrites {
        outbox, controls, ..
    } = writes;
    if controls
        .vertical
        .headroom
        .observe(online.world(), online.placement_revision(), swimming)
    {
        controls.vertical.headroom_retry = false;
        controls.vertical.headroom_refused = false;
    }
    if let (Some(world), Some((body, _))) = (*collision, spawned.as_ref()) {
        match controls.vertical.headroom.drive(
            client,
            online.world(),
            world,
            body,
            *mounted,
            *outbox,
            now,
            None,
            None,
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
            Ok(false) => {
                controls.vertical.headroom_retry &=
                    controls.vertical.headroom.recovering(online.world());
            }
        }
    } else {
        controls.vertical.headroom.clear();
    }
    Some(())
}
