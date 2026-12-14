//! Opening the EQ menu before a step that needs an entry on it.
use super::*;

/// A semantic menu entry's local opener lifecycle. The release is a local
/// input fact; only a later observation of `Menu::open` establishes opening.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MenuOpening {
    /// The guarded opener click is waiting, gliding or pressed.
    Clicking(ClickTarget),
    /// The opener's local button was released; its handler still runs later.
    Released {
        target: ClickTarget,
        since: Duration,
    },
}

/// What a step does about the EQ menu before it runs.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum MenuWait {
    /// The step runs as it is.
    Go,
    /// The step names an entry of the closed menu: the menu's button is
    /// clicked first.
    OpenFirst,
    /// The opener is in progress, or released but the menu has not opened yet.
    Opening,
}

/// How long an entry waits for the EQ menu to open after its button was
/// released before the script ends.
pub(super) const MENU_OPEN_WAIT: Duration = Duration::from_secs(1);

/// Whether a click step's target is an entry of the EQ menu that a pointer
/// cannot reach while the menu is closed (`click window <key>`, `click
/// actions`), so the menu's own button is clicked first. The opener's own
/// pointer/focus/coverage rules still apply. Its queued time is not response
/// time: the menu opens a frame or more after the button's release, so the
/// matching entry waits from that local release up to
/// [`MENU_OPEN_WAIT`] and the script ends only when the menu stays closed.
pub(super) fn opens_menu_first(
    step: &Step,
    menu_open: bool,
    opening: Option<MenuOpening>,
    now: Duration,
) -> Result<MenuWait, String> {
    let Some(target) = entry_target(step) else {
        return Ok(MenuWait::Go);
    };
    if menu_open {
        return Ok(MenuWait::Go);
    }
    match opening {
        Some(MenuOpening::Clicking(for_entry)) if for_entry == target => Ok(MenuWait::Opening),
        Some(MenuOpening::Released {
            target: for_entry,
            since,
        }) if for_entry == target => {
            if now.saturating_sub(since) < MENU_OPEN_WAIT {
                Ok(MenuWait::Opening)
            } else {
                Err("the EQ menu did not open for the click".into())
            }
        }
        _ => Ok(MenuWait::OpenFirst),
    }
}

/// The EQ menu entry a click step names, if any.
pub(super) fn entry_target(step: &Step) -> Option<ClickTarget> {
    match step {
        Step::Click(target)
        | Step::RightClick(target)
        | Step::ClickWith { target, .. }
        | Step::HoldClick(target, _)
            if matches!(target, ClickTarget::Toggle(_) | ClickTarget::ActionsWindow) =>
        {
            Some(*target)
        }
        _ => None,
    }
}
