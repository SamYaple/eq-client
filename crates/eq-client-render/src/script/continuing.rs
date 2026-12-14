//! Carrying on the step in progress: whether it is done this frame.
use super::*;

mod click;
mod wait;
mod walk;

/// Carries the current step on; whether it finished, so the next may start.
/// False also when the step stopped the run or must wait.
pub(super) fn finished(mut frame: Frame<'_, '_, '_>, step: &Step, since: Duration) -> bool {
    let elapsed = frame.now.saturating_sub(since);
    {
        let Frame {
            script,
            keys,
            mouse,
            online,
            ..
        } = frame.again();
        // Scribing and combining start server operations that may consume items.
        // The worker's preceding local moves must be submitted first;
        // successive slot/store/split clicks use the world's local projection.
        if matches!(
            step,
            Step::Click(ClickTarget::Scribe | ClickTarget::Combine(_))
        ) && online.world().inventory_moves_pending()
            && script.clicked.is_none()
        {
            if elapsed > MAX_WAIT {
                script.stop(&mut *keys, &mut *mouse, "queued item move did not finish");
            }
            return false;
        }
    }
    let done = match step {
        Step::Walk(..) | Step::WalkObject { .. } | Step::WalkPlace { .. } => {
            walk::carried(frame.again(), step, elapsed)
        }
        Step::Click(_)
        | Step::RightClick(_)
        | Step::ClickWith { .. }
        | Step::HoldClick(..)
        | Step::Hover(_) => click::carried(frame.again(), step, elapsed),
        _ => wait::carried(frame.again(), step, elapsed),
    };
    let Frame {
        script,
        keys,
        mouse,
        native_busy,
        ..
    } = frame;
    if !done {
        return false;
    }
    script.release_step(&mut *keys, &mut *mouse);
    script.current = None;
    if native_busy {
        script.owns_input = false;
    }
    script.route = None;
    script.walk_scope = None;
    script.walk_generation = None;
    script.walk_waiting = None;
    script.walk_camera_pause = None;
    script.place = None;
    script.place_lookup = None;
    script.glide = None;
    script.scrolling = None;
    script.following = None;
    script.quiet = None;
    script.awaited = None;
    script.approached = None;
    script.deleting = None;
    if let Some(crossing) = &mut script.crossing {
        crossing.waiting = true;
        return false;
    }
    if entry_target(step).is_some() {
        // A held menu entry also closes the menu after this release.
        return false;
    }
    true
}
