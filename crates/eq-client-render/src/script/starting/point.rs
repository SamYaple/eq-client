//! Starting a click or a hover.
use crate::script::*;

/// Starts the step; false when it stopped the run or could not start.
pub(super) fn started(frame: Frame<'_, '_, '_>, step: &Step) -> bool {
    let Frame {
        commands,
        script,
        keys,
        mouse,
        buttons,
        layout,
        window,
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
            if !script.background_owns_input()
                && window.is_some_and(|window| window.cursor_position().is_some())
            {
                info!("Scripted click waits until the pointer leaves the client window");
            }
        }
        Step::Hover(target) => {
            let Some(entity) = find(*target, &*buttons, layout) else {
                script.stop(&mut *keys, &mut *mouse, "hover target is not visible");
                return false;
            };
            if !script.background_owns_input()
                && window.is_some_and(|window| window.cursor_position().is_some())
            {
                // With the real pointer over the window there is no script
                // pointer to glide: the hover rests on the control at once,
                // even one just clicked.
                commands
                    .entity(entity)
                    .remove::<crate::tooltip::ScriptPressed>();
                script.hovering = Some(entity);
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
