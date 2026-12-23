//! Opening the EQ menu before a step that needs an entry on it.
use super::*;

/// A semantic menu entry's local opener lifecycle. The release is a local
/// input fact; only a later observation of `Menu::open` establishes opening.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MenuOpening {
    /// The guarded opener click is waiting, gliding or pressed.
    Clicking {
        target: ClickTarget,
        opener: &'static str,
    },
    /// The opener's local button was released; its handler still runs later.
    Released {
        target: ClickTarget,
        opener: &'static str,
        since: Duration,
    },
}

/// What a step does about the EQ menu before it runs.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum MenuWait {
    /// The step runs as it is.
    Go,
    /// The step names an entry of the closed menu, or of a submenu that does
    /// not show: this button, which shows it, is clicked first.
    OpenFirst(&'static str),
    /// The opener is in progress, or released but the menu has not opened yet.
    Opening,
}

/// How long an entry waits for the EQ menu to open after its button was
/// released before the script ends.
pub(super) const MENU_OPEN_WAIT: Duration = Duration::from_secs(1);

/// Whether a click step's target is an entry of the EQ menu that a pointer
/// cannot reach yet (`click window <key>`, `click actions`), so what shows it
/// is clicked first: the menu's own button, then the row of its submenu
/// (`opener`, the next of them; None once the entry shows). The opener's own
/// pointer/focus/coverage rules still apply. Its queued time is not response
/// time: the menu opens a frame or more after the button's release, so the
/// matching entry waits from that local release up to
/// [`MENU_OPEN_WAIT`] and the script ends only when the menu stays closed.
pub(super) fn opens_menu_first(
    step: &Step,
    opener: Option<&'static str>,
    opening: Option<MenuOpening>,
    now: Duration,
) -> Result<MenuWait, String> {
    let (Some((target, _)), Some(opener)) = (entry_target(step), opener) else {
        return Ok(MenuWait::Go);
    };
    match opening {
        Some(MenuOpening::Clicking {
            target: for_entry,
            opener: by,
        }) if (for_entry, by) == (target, opener) => Ok(MenuWait::Opening),
        Some(MenuOpening::Released {
            target: for_entry,
            opener: by,
            since,
        }) if (for_entry, by) == (target, opener) => {
            if now.saturating_sub(since) < MENU_OPEN_WAIT {
                Ok(MenuWait::Opening)
            } else {
                Err("the EQ menu did not open for the click".into())
            }
        }
        _ => Ok(MenuWait::OpenFirst(opener)),
    }
}

/// The EQ menu entry a click step names, if any, and its window.
pub(super) fn entry_target(step: &Step) -> Option<(ClickTarget, crate::windows::WindowId)> {
    use crate::windows::WindowId;
    let (Step::Click(target)
    | Step::RightClick(target)
    | Step::ClickWith { target, .. }
    | Step::HoldClick(target, _)) = step
    else {
        return None;
    };
    let window = match target {
        ClickTarget::Toggle(key) => WindowId::named(key)?,
        ClickTarget::ActionsWindow => WindowId::ActionsWindow,
        ClickTarget::Button("selector", id) => crate::windows::selector::Gate::shown_by(id)?,
        _ => return None,
    };
    Some((*target, window))
}
