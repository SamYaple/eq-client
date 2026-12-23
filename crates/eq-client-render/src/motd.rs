//! `/motd`, which says the server's message of the day again (checklist
//! 6.520). The Titanium program reads no words and sends nothing: it says
//! the message it kept in line 0x32a5, colour 15, empty when none came
//! (read R49-6j, 0x46f698). Elsewhere the handler is unread, so the
//! message is said again as it came, and without one the line is this
//! client's.
use super::chat::{ChatState, Said};
use crate::chat::commands::{Handled, Line};
use bevy::prelude::*;
use eq_client_state::{ask, asks::Asks};

/// The Titanium program's `/motd` line, with the kept message (read
/// R49-6j).
const MOTD_AGAIN: u32 = 0x32a5;

/// A `/motd` typed, waiting for [`answers`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Asked;

ask!(Asked, Replaces, SessionEnds, AnyWorld);

/// `/motd`; words after it are not read.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    line.words("motd").map(|_| line.ask(Asked))
}

/// Answers a `/motd` the chat noted: the message as it came, or this
/// client's line when none came on this connection.
pub(super) fn answers(
    (mut chat, mut asks): (ResMut<ChatState>, ResMut<Asks>),
    online: Res<super::online::OnlineState>,
    messages: Option<Res<super::hud::messages::Messages>>,
) {
    if asks.take::<Asked>().is_none() {
        return;
    }
    if super::slash::reads_r49_6(online.world().generation()) {
        let kept = chat.kept_motd(&online).unwrap_or_default();
        let fallback = format!("Message of the day: {kept}");
        let line = messages.as_deref().map_or_else(
            || Said::own(fallback.clone()),
            |messages| messages.said_or(MOTD_AGAIN, std::slice::from_ref(&kept), &fallback),
        );
        chat.history.push(super::chat::system_line(line.typed(15)));
        return;
    }
    if !chat.say_motd_again(&online) {
        chat.history.push(super::chat::system_line(Said::own(
            "There is no message of the day.",
        )));
    }
}

/// Registers the answer to `/motd`.
pub(crate) struct MotdPlugin;

impl Plugin for MotdPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, answers.in_set(crate::Slot::Answers));
    }
}

#[cfg(test)]
mod tests;
