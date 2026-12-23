//! What an Escape press does, once its owner is chosen
//! ([`crate::escape_route`]).
use super::windows::WindowId;
use bevy::prelude::*;

/// Escape's owner is chosen.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Routed;

/// What this frame's Escape press does, if anything.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Resource)]
pub(crate) enum Escape {
    /// No Escape this frame, or nothing it applies to.
    #[default]
    Unused,
    /// Cancels a pending hotbar hold or carried shortcut, without an item action.
    Hotbar,
    /// Cancels the inventory action under way, such as a split.
    Inventory,
    /// Dismisses the window context menu.
    ContextMenu,
    /// Closes this window.
    Close(WindowId),
    /// Drops the target.
    Target,
    /// Goes back one screen before the world: from character select or the
    /// login server's list of worlds to the login screen, or from a login
    /// under way to the login screen as it was. It never leaves the game.
    /// That the Mac-era client goes back the same way is inferred (recording
    /// checklist 6.326).
    Back,
    /// Leaves the game from the login screen with nothing logging in, as the
    /// official client's Escape does there (Adam 11-23, recording checklist
    /// 6.601; the Mac-era client's the same, inferred). Only once nothing
    /// else on the screen takes the press: an open window closes first and a
    /// login under way stops first. Its own decision, never `Back`, so the
    /// press that brought character select back to the login screen can't
    /// also quit.
    Quit,
}

/// Whether this routed press also permits target clearing after an ordinary
/// window close. The target consumer retains its independent safety guards.
#[derive(Resource, Default)]
pub(crate) struct TargetClear(pub(crate) bool);
