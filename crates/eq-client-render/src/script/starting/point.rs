//! Starting a click or a hover.
use crate::script::*;

/// Starts the step; false when it stopped the run or could not start.
pub(super) fn started(frame: Frame<'_, '_, '_>, step: &Step) -> bool {
    let Frame {
        script,
        keys,
        mouse,
        buttons,
        layout,
        ..
    } = frame;
    match step {
        Step::Drag(..)
        | Step::Resize(..)
        | Step::Click(_)
        | Step::RightClick(_)
        | Step::ClickWith { .. }
        | Step::HoldClick(..) => {
            // The script pointer leaves the control a hover rested on.
            script.pointed = script.hovering.take().or(script.pointed);
        }
        Step::Hover(target) => {
            if find(*target, &*buttons, layout).is_none() {
                script.stop(&mut *keys, &mut *mouse, "hover target is not visible");
                return false;
            }
            // The script pointer glides there first, leaving the control
            // the last hover rested on.
            script.pointed = script.hovering.take().or(script.pointed);
        }
        _ => unreachable!("only point steps are sent here"),
    }
    true
}
