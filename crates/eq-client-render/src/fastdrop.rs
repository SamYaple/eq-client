//! The original Titanium `/fastdrop on|off|never` preference.
use crate::chat::commands::{Handled, Line};
use crate::chat::{ChatState, Said};
use bevy::prelude::*;
use eq_client_core::options::NoSafeDrop;
use eq_client_state::{ask, asks::Asks};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Asked(Option<NoSafeDrop>);

impl Asked {
    pub(crate) fn typed(input: &str) -> Option<Self> {
        let mut words = input.strip_prefix('/')?.split_whitespace();
        if !words.next()?.eq_ignore_ascii_case("fastdrop") {
            return None;
        }
        let mode = match words.next().map(str::to_ascii_lowercase).as_deref() {
            Some("on") => Some(NoSafeDrop::Fast),
            Some("off") => Some(NoSafeDrop::Ask),
            Some("never") => Some(NoSafeDrop::Never),
            // [I] Bare and unknown forms leave the choice unchanged and
            // show usage; the Titanium read only names on/off/never.
            _ => None,
        };
        Some(Self(mode))
    }
}

fn response(mode: Option<NoSafeDrop>) -> (u32, &'static str) {
    match mode {
        Some(NoSafeDrop::Fast) => (0x333c, "Items will drop without asking."),
        Some(NoSafeDrop::Ask) => (0x333d, "Items will ask before dropping."),
        Some(NoSafeDrop::Never) => (0x333e, "Items will never drop."),
        // [I] The usage line ID is not established by the Titanium read,
        // which names only the three mode lines 0x333c/0x333d/0x333e.
        None => (0x333f, "Usage /fastdrop on|off|never"),
    }
}

pub(super) fn answers(
    (mut chat, mut asks): (ResMut<ChatState>, ResMut<Asks>),
    mut options: ResMut<crate::options::OptionsState>,
    messages: Option<Res<crate::hud::messages::Messages>>,
) {
    let Some(Asked(mode)) = asks.take::<Asked>() else {
        return;
    };
    if let Some(mode) = mode {
        options.options.no_safe_drop = mode;
    }
    let (id, fallback) = response(mode);
    let said = messages.as_ref().map_or_else(
        || Said::own(fallback),
        |messages| messages.said_text(id, fallback),
    );
    chat.history
        .push(crate::chat::system_line(said.typed(0x111)));
}

ask!(Asked, Replaces, SessionEnds, AnyWorld);

/// `/fastdrop`.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    let asked = Asked::typed(line.text)?;
    Some(line.ask(asked))
}

/// Registers the answer to `/fastdrop`, ahead of the ground drop it rules.
pub(crate) struct FastdropPlugin;

impl Plugin for FastdropPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            answers
                .in_set(crate::Slot::Answers)
                .before(crate::inventory::ground_drop::input),
        );
    }
}

#[cfg(test)]
mod tests;
