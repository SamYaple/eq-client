//! The input system's seventh phase: the time a sample covers, the mouse's
//! part of its heading, and what the keys ask of it.

use super::place::{Carry, Placed};
use super::ready::Ready;
use super::steer::Steered;
use super::{
    Duration, HeadingUpdate, InputReads, InputWrites, Keyboard, MOUSE_WIRE_RATE, MotionInput, arc,
};

fn mouse_facing(current: f32, step: f32, snapshot: Option<f32>) -> f32 {
    snapshot.unwrap_or_else(|| {
        if step == 0.0 {
            current
        } else {
            super::key_turn::wrapped_heading(current + step)
        }
    })
}

#[test]
fn mouse_facing_across_north_keeps_snapshot_priority() {
    let step = -0.000_01;
    assert_eq!(
        mouse_facing(0., step, Some(42.)).to_bits(),
        42_f32.to_bits()
    );
    assert_eq!(mouse_facing(0., step, None).to_bits(), 0_f32.to_bits());
}

/// What a sample is asked for before following or melee positioning
/// change it.
pub(crate) struct Aim {
    /// The heading the session has the player at, or the boat carried
    /// them to.
    pub current_heading: f32,
    /// The time since the last sample was sent, never less than the time
    /// since one was accepted.
    pub since_sent: Duration,
    /// The seconds this sample covers.
    pub span: f32,
    /// The mouse's turn this sample takes.
    pub mouse_step: f32,
    /// The heading the mouse holds, where it differs from the player's.
    pub mouse_snapshot: Option<f32>,
    /// The mouse steers this sample.
    pub mouse_steering: bool,
    /// The mouse is turning the player now.
    pub active_mouse_yaw: bool,
    pub heading_update: HeadingUpdate,
    /// The heading with the mouse's part taken.
    pub steered_heading: f32,
    /// The heading the player is shown at.
    pub shown: f32,
    /// The keys with the taps since the last sample, taken.
    pub sampled: Keyboard,
    pub intent: MotionInput,
}

/// Works out the sample's span and heading and reads its keys, in the
/// order the system always had it.
pub(crate) fn aim(
    reads: &InputReads,
    writes: &mut InputWrites,
    settled: &Ready,
    steered: &Steered,
    placed: &Placed,
    elapsed: Duration,
) -> Aim {
    let Turned {
        current_heading,
        since_sent,
        span,
        mouse_step,
        mouse_snapshot,
        mouse_steering,
        active_mouse_yaw,
        heading_update,
        steered_heading,
        shown,
        yaw,
    } = turn(writes, settled, placed, elapsed);
    let Ready { reads_keys, .. } = *settled;
    let Steered {
        orbit_input_paused, ..
    } = *steered;
    let Steered { keyboard, .. } = steered;
    let InputReads { keys, look, .. } = reads;
    let InputWrites { controls, .. } = writes;
    let scripted = settled.scripted(keys);
    let sampled = controls.sample.taps.take(keyboard);
    let intent = controls.intent(
        &sampled,
        scripted,
        reads_keys && !orbit_input_paused,
        (yaw, shown),
        look.as_ref(),
    );
    Aim {
        current_heading,
        since_sent,
        span,
        mouse_step,
        mouse_snapshot,
        mouse_steering,
        active_mouse_yaw,
        heading_update,
        steered_heading,
        shown,
        sampled,
        intent,
    }
}

/// The span and the heading.
#[derive(Clone, Copy)]
struct Turned {
    current_heading: f32,
    since_sent: Duration,
    span: f32,
    mouse_step: f32,
    mouse_snapshot: Option<f32>,
    mouse_steering: bool,
    active_mouse_yaw: bool,
    heading_update: HeadingUpdate,
    steered_heading: f32,
    shown: f32,
    yaw: f32,
}

/// The time the sample covers and the heading it starts from: the swim
/// owner sees the accepted state, the mouse's turn is cut to the span, and
/// a heading the mouse holds replaces the keys'.
fn turn(writes: &mut InputWrites, settled: &Ready, placed: &Placed, elapsed: Duration) -> Turned {
    let Ready {
        heading_snapshots,
        mouse_aim,
        now,
        swimming,
        ..
    } = *settled;
    let Placed {
        camera,
        accepted,
        carry: Carry {
            carried_position, ..
        },
        ..
    } = *placed;
    let InputWrites { controls, .. } = writes;
    let current_heading = carried_position.heading;
    let wet = controls.water.wet;
    controls
        .water
        .swim_owner
        .observe_state(accepted.position, wet);
    controls.water.swim_owner.physical_frame(swimming);
    // The clock runs from the previous sample's request stamp (which is
    // never after its answer came), so each sample covers the time since
    // the last one, its round trip included, and never more than the time
    // between the two stamps; a fresh start covers at most a tenth of a
    // second.
    let since_sent = controls.sample.last_sent.map_or(elapsed, |sent| {
        now.saturating_duration_since(sent).max(elapsed)
    });
    let span = if swimming {
        controls
            .water
            .swim_owner
            .span(now, controls.span(since_sent))
    } else {
        controls.span(since_sent)
    };
    let mouse_limit = MOUSE_WIRE_RATE * span;
    let mouse_step = controls.turn.mouse_turn.clamp(-mouse_limit, mouse_limit);
    let mouse_snapshot = controls
        .turn
        .mouse_heading
        .filter(|heading| arc(current_heading, *heading) != 0.0);
    let mouse_steering = mouse_aim.is_some() || mouse_snapshot.is_some();
    // The ground integrator suppresses new lateral acceleration during
    // active yaw. A completed turn may still await its position sample.
    let active_mouse_yaw =
        mouse_step != 0.0 || heading_snapshots && mouse_aim.is_some_and(|yaw| yaw != 0.0);
    let heading_update = if mouse_snapshot.is_some() {
        HeadingUpdate::Snapshot
    } else {
        HeadingUpdate::Rate
    };
    let steered_heading = mouse_facing(current_heading, mouse_step, mouse_snapshot);
    if mouse_snapshot.is_none() {
        controls.turn.mouse_heading = None;
    }
    // Guidance already advanced the normal per-frame turn owner. Sampling
    // consumes its achieved facing, never the desired waypoint heading.
    if mouse_steering {
        controls.turn.facing = None;
    }
    let shown = controls
        .turn
        .key_facing
        .as_ref()
        .map(|facing| facing.heading)
        .or(controls.turn.facing)
        .unwrap_or(steered_heading);
    let yaw = if mouse_steering {
        super::behind(eq_client_core::render_heading(steered_heading))
    } else {
        camera.yaw
    };
    Turned {
        current_heading,
        since_sent,
        span,
        mouse_step,
        mouse_snapshot,
        mouse_steering,
        active_mouse_yaw,
        heading_update,
        steered_heading,
        shown,
        yaw,
    }
}
