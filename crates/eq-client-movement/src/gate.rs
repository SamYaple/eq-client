//! The input system's fifth phase: the gates a sample passes before the
//! frame builds one.

use super::enter::Entered;
use super::frames::Passed;
use super::ready::Ready;
use super::{
    Duration, Held, InputReads, InputWrites, JUMP_CYCLE_DURATION, LiquidBasis, MAX_CYCLE_DURATION,
    START_CYCLE_DURATION, melee, report_fall,
};

/// Runs the sample gates in the order the system always had them: a sample
/// still unanswered, the cycle's shortest span, and a landing's damage that
/// has to go first. None means the frame ends here, with
/// `Controls::sample.held` saying why. Otherwise returns the time since
/// the last accepted sample.
pub(crate) fn gate(
    reads: &InputReads,
    writes: &mut InputWrites,
    entered: &Entered,
    settled: &Ready,
    passed: &Passed,
) -> Option<Duration> {
    let Entered {
        trace_melee,
        session_id,
        ..
    } = *entered;
    let Ready { now, .. } = *settled;
    let InputWrites { controls, .. } = writes;
    if controls.stride.is_some() {
        return super::stride::gate(controls, session_id, now);
    }
    if controls.sample.pending.is_some() {
        if trace_melee {
            melee::held("pending_sample");
        }
        if controls.liquid_basis(session_id, now) == LiquidBasis::Unconfirmed {
            controls.pause_prediction();
        }
        controls.sample.held = Some(Held::Waiting);
        return None;
    }
    let elapsed = now.duration_since(controls.sample.last_accepted);
    // A jump goes as soon as the session takes a sample, a program step
    // after the last, not at the next ordinary sample: the program launches
    // on the frame it takes the press and its update is due at once
    // (0x4ac9f3..0x4acb3d, 0x4aca7f).
    let least = if controls.vertical.jump.is_some() {
        JUMP_CYCLE_DURATION
    } else {
        START_CYCLE_DURATION
    };
    if elapsed < least {
        if trace_melee {
            melee::held("sample_gate");
        }
        controls.sample.held = Some(Held::Gate);
        return None;
    }
    // The ground frames take the player on once the last sample is drawn,
    // which is no longer than the session counts between two samples.
    if passed.ground == super::ground::STILL_DRAWN
        && controls.sample.moving
        && elapsed < MAX_CYCLE_DURATION
    {
        controls.sample.held = Some(Held::Waiting);
        return None;
    }
    if !settle_fall(reads, writes) {
        if trace_melee {
            melee::held("fall_report_pending");
        }
        return None;
    }
    Some(elapsed)
}

/// Tells a landing's cost still owed: it goes before the next sample. False
/// where the queue had no room for it; it has none for the sample either.
pub(crate) fn settle_fall(reads: &InputReads, writes: &mut InputWrites) -> bool {
    let InputReads { online, qol, .. } = reads;
    let InputWrites {
        outbox, controls, ..
    } = writes;
    let Some(cost) = controls.vertical.unreported.take() else {
        return true;
    };
    controls.vertical.unreported = report_fall(*outbox, online.world(), qol, cost);
    if controls.vertical.unreported.is_some() {
        controls.pause_prediction();
        controls.sample.held = Some(Held::Gate);
        return false;
    }
    true
}
