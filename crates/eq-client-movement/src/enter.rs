//! The input system's first phase: the gates a frame passes before any key
//! is read.

use super::{
    Fix, Held, InputReads, InputWrites, InstalledClient, TapBuffer, Vec3, follow, frame, melee,
    observe_landing, trace,
};

/// What a frame knows once the entry gates let it run.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy)]
pub(crate) struct Entered {
    /// The melee positioning option is on, so its trace lines are written.
    pub trace_melee: bool,
    pub client: InstalledClient,
    /// The camera flies free of the player.
    pub detached: bool,
    pub session_id: Option<u64>,
    pub flying: bool,
    pub stunned: bool,
}

/// Runs the gates in the order the system always had them: following ends
/// or starts, the world's entry verdict (unconscious, withdrawn, a pad),
/// a pad's landing, the movement settings still being applied, and a
/// session that has granted no movement. None means the frame ends here,
/// with `Controls::sample.held` saying why.
pub(crate) fn enter(reads: &InputReads, writes: &mut InputWrites) -> Option<Entered> {
    let trace_melee = trace_entry(reads, writes);
    let client = reads.client;
    keep_following(reads, writes);
    admit(reads, writes, trace_melee)?;
    land_from_pad(reads, writes, client);
    let InputReads {
        online, viewing, ..
    } = reads;
    let InputWrites { controls, .. } = writes;
    let detached = viewing.is_some_and(|viewing| viewing.detached);
    let session_id = online.world().session_id();
    controls.sample.pending = controls
        .sample
        .pending
        .filter(|pending| Some(pending.session_id) == session_id);
    settle_movement(reads, writes, trace_melee, session_id)?;
    let InputReads { online, .. } = reads;
    let InputWrites { controls, .. } = writes;
    let flying = controls.choices.movement_options.fly;
    let stunned = controls.observe_stun(online.world());
    if detached {
        controls.choices.end_autorun();
        controls.sample.taps = TapBuffer::default();
        controls.vertical.jump = None;
        controls.turn.facing = None;
    }
    if controls.granted.speed.is_none() && controls.vertical.airborne.is_none() {
        if trace_melee {
            melee::held("movement_grant_unavailable");
        }
        controls.turn.restore_key_facing |= controls.turn.key_facing.take().is_some();
        controls.turn.mouse_heading = None;
        controls.sample.held = Some(Held::Withdrawn);
        return None;
    }
    Some(Entered {
        trace_melee,
        client,
        detached,
        session_id,
        flying,
        stunned,
    })
}

/// Starts the frame for melee positioning and writes its entry trace line.
/// Returns whether the option is on.
fn trace_entry(reads: &InputReads, writes: &mut InputWrites) -> bool {
    let InputReads {
        keys, qol, attack, ..
    } = reads;
    let InputWrites {
        input_trace,
        controls,
        ..
    } = writes;
    let trace_melee = qol.on(Fix::MeleePositioning);
    controls.melee.begin_frame();
    let (sequence, elapsed, gap) = input_trace.entered(controls.now());
    trace!(target: "eq_client_render::motion::melee", input_sequence = sequence,
        input_elapsed_seconds = elapsed, input_gap_seconds = ?gap,
        option_enabled = trace_melee,
        attack_requested = attack.is_some_and(|attack| attack.requested),
        input_owned = keys.focused(), pending_sample = controls.sample.pending.is_some(),
        ground_active = controls.ground.active(), script_active = keys.script_active(),
        "Melee positioning input entry");
    trace_melee
}

/// Ends following where a root stops the player, starts it where `/follow`
/// asked, and drops a followed member who is no longer here.
fn keep_following(reads: &InputReads, writes: &mut InputWrites) {
    let InputReads { online, rooted, .. } = reads;
    let InputWrites {
        controls,
        said,
        follow_asked,
        ..
    } = writes;
    // The program's speed-modifier routine ends following once a root
    // stops the player (R6, 0x411076); a server's move does not.
    if let Some(following) = controls.following.as_ref()
        && *rooted
    {
        said.push(follow::ended(follow::End::Stopped, following.name()));
        controls.following = None;
    }
    if follow_asked.take().is_some() {
        let can_move = controls.granted.speed.is_some_and(|speed| speed > 0.0);
        match follow::start(online.world(), can_move) {
            Ok(following) => {
                follow::started(&following, said);
                controls.choices.end_autorun();
                controls.following = Some(following);
            }
            Err(Some(notice)) => said.push(notice),
            Err(None) => (),
        }
    }
    if controls
        .following
        .as_ref()
        .is_some_and(|following| !following.here(online.world()))
    {
        controls.following = None;
    }
}

/// Acts on the world's entry verdict. None where it ends the frame: the
/// player is unconscious, the world or an arrival is not ready, or a pad
/// moves the player.
fn admit(reads: &InputReads, writes: &mut InputWrites, trace_melee: bool) -> Option<()> {
    let InputReads {
        online,
        collision,
        spawned,
        ..
    } = reads;
    let InputWrites {
        outbox,
        told_wait,
        controls,
        said,
        ..
    } = writes;
    match frame::entry(frame::EntryFacts::of(
        online.world(),
        online.enabled,
        controls.pad.is_some(),
    )) {
        // HP control skips the whole movement/report pass (0x4ac9xx), even
        // swimming, turning or passive reports; stun/feign departures do not
        // bypass it. Keep the received calibration for ordinary wake recovery.
        frame::Entry::Unconscious => {
            controls.following = None;
            controls.reset(None);
            if let Some(grant) = online.world().motion() {
                controls.grant(grant, online.world().generation().root());
            }
            controls.sample.held = Some(Held::Gate);
            None
        }
        // An arrival aboard holds the player until the session places them
        // (read R36 §3): no frames run in the program meanwhile.
        frame::Entry::Withdrawn => {
            if trace_melee {
                melee::held("world_or_arrival_unavailable");
            }
            controls.following = None;
            **told_wait = None;
            controls.reset(None);
            controls.sample.held = Some(Held::Withdrawn);
            None
        }
        // The pad floor step precedes ordinary input/cadence gates and uses
        // the unmodified collision world, even with no voluntary input.
        frame::Entry::Pad => {
            if trace_melee {
                melee::held("pad_motion");
            }
            if let (Some(world), Some((body, _))) = (*collision, spawned.as_ref()) {
                controls.prepare_pad(world, body.feet_offset);
                controls.submit_pad(*outbox, online.world());
            }
            if let Some(notice) = controls.take_pad_notice() {
                said.push(notice.into());
            }
            controls.sample.held = Some(Held::Waiting);
            None
        }
        frame::Entry::Open => Some(()),
    }
}

/// Tells the landing a pad's fall ended in, once the player is placed.
fn land_from_pad(reads: &InputReads, writes: &mut InputWrites, client: InstalledClient) {
    let InputReads {
        online,
        collision,
        qol,
        spawned,
        ..
    } = reads;
    let InputWrites {
        outbox,
        controls,
        said,
        ..
    } = writes;
    if let Some(fall) = controls.pad_landing.take()
        && let (Some(world), Some((body, _)), Some(player)) =
            (*collision, spawned.as_ref(), online.world().player())
    {
        let feet = Vec3::from_array(eq_client_core::render_position(player.position))
            - Vec3::Y * body.feet_offset;
        controls.vertical.unreported = observe_landing(
            fall,
            client,
            world,
            feet,
            online.world(),
            *outbox,
            qol,
            said,
        );
    }
}

/// Takes up the movement options the session has agreed. None while they
/// are still being applied: the frame waits, and says so once.
fn settle_movement(
    reads: &InputReads,
    writes: &mut InputWrites,
    trace_melee: bool,
    session_id: Option<u64>,
) -> Option<()> {
    let InputReads { movement, .. } = reads;
    let InputWrites {
        told_wait,
        controls,
        said,
        ..
    } = writes;
    let Some(movement) = *movement else {
        if trace_melee {
            melee::held("movement_policy_pending");
        }
        // Say why once for this wait, including when the queue keeps retrying.
        if **told_wait != session_id {
            said.push("Movement paused while your movement settings are applied.".into());
            **told_wait = session_id;
        }
        controls.pause_prediction();
        controls.turn.mouse_heading = None;
        controls.sample.held = Some(Held::Gate);
        return None;
    };
    **told_wait = None;
    controls.choose_movement(movement);
    Some(())
}
