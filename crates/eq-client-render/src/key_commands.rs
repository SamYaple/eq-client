//! Titanium key commands with no slash command of their own (the key
//! dispatcher 0x4619cd, read eq-cmr):
//!
//! - T (15) and R (124) open the chat line with `/tell ` in it, R with the
//!   last teller's name after it. R with no tells says eqstr 12364 and
//!   leaves the line shut. `'` (148) and Shift+; (149) open it with `'` or
//!   `:` in it, which say or emote the rest ([`crate::commands::spelled`]).
//!   `;` (249) and `/` (250) are left out: a `;` line goes to the chat
//!   server this client doesn't reach, and `/` opens the line already.
//! - Ctrl+A, Ctrl+C, Ctrl+O and Ctrl+M (130-133) show the Actions window on
//!   its Abilities, Combat, Socials or Main tab. They open it if it is shut
//!   and never close it (0x4d22f2).
//! - Ctrl+1 to Ctrl+8 (204-211) use the ability in that Combat Abilities
//!   slot, through the same path as `/discipline` (0x4f8aab to 0x4bb39d).
//!   The program's slots are the window's saved choices, which are unread
//!   here: this client's window lists the known disciplines in the known
//!   list's order, and slot N is its Nth row.
use crate::chat::ChatState;
use crate::keys::{Act, Keys};
use crate::online::OnlineState;
use crate::windows::{Shown, Stack, WindowId};
use bevy::prelude::*;
use eq_client_state::asks::Asks;

/// A key command that opens the chat line with words in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum ChatKey {
    /// 15 `TELL`: `/tell `.
    Tell,
    /// 124 `REPLY`: `/tell <last teller> `.
    Reply,
    /// 148 `CMDMODE_SAY`: `'`.
    Say,
    /// 149 `CMDMODE_EMOTE`: `:`.
    Emote,
    /// 249, past the name table: `;`.
    Channel,
}

impl ChatKey {
    /// Every one, in the program's order.
    pub(crate) const ALL: [Self; 5] = [
        Self::Tell,
        Self::Reply,
        Self::Say,
        Self::Emote,
        Self::Channel,
    ];
}

impl ChatKey {
    /// What the Options window's key list calls it, in this client's words
    /// (the program's display strings are unread).
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Tell => "Tell",
            Self::Reply => "Reply",
            Self::Say => "Say",
            Self::Emote => "Emote",
            Self::Channel => "Channel Chat",
        }
    }
}

/// The line that tells this sender: `/tell <name> `, or for a chat-server
/// name kept with its `;` or `[` in front, that character before `tell`, so
/// the line goes back the way the tell came (0x461f9e).
pub(crate) fn tell_line(name: &str) -> String {
    match name.strip_prefix([';', '[']) {
        Some(rest) => format!("{}tell {rest} ", &name[..1]),
        None => format!("/tell {name} "),
    }
}

/// The words a chat key puts in the line, given the last teller; None for
/// a reply with no one to reply to.
pub(crate) fn chat_words(key: ChatKey, last_teller: Option<&str>) -> Option<String> {
    match key {
        ChatKey::Tell => Some("/tell ".to_owned()),
        ChatKey::Reply => last_teller.map(tell_line),
        ChatKey::Say => Some("'".to_owned()),
        ChatKey::Emote => Some(":".to_owned()),
        ChatKey::Channel => Some(";".to_owned()),
    }
}

/// Runs the key commands pressed this frame.
pub(crate) fn run(
    keys: Keys,
    (mut chat, mut asks): (ResMut<ChatState>, ResMut<Asks>),
    online: Res<OnlineState>,
    (mut shown, mut stack, mut tabs): (ResMut<Shown>, ResMut<Stack>, ResMut<crate::skinned::Tabs>),
    skin_tabs: Query<&crate::skinned::SkinTab>,
) {
    for key in ChatKey::ALL {
        if !keys.pressed(Act::Chat(key)) {
            continue;
        }
        // Reply answers the sender the cycle keys are on: the latest, until
        // they step away from it.
        let last = chat.contacts.lists.replies.current().map(str::to_owned);
        match chat_words(key, last.as_deref()) {
            // The chat line takes the words before the next frame's keys.
            Some(words) => chat.prefill = Some(words),
            None => chat.contacts.asked = Some(crate::contacts::Asked::NoReply),
        }
    }
    for page in 0..4 {
        if !keys.pressed(Act::ActionsPage(page)) {
            continue;
        }
        shown.open(WindowId::ActionsWindow);
        stack.raise(WindowId::ActionsWindow);
        for tab in skin_tabs
            .iter()
            .filter(|tab| tab.window == WindowId::ActionsWindow && tab.depth == 0)
        {
            tabs.choose(tab, usize::from(page));
        }
    }
    for slot in 0..8 {
        if keys.pressed(Act::CombatSlot(slot))
            && let Some(spell) = crate::combat_abilities::listed(online.world())
                .get(usize::from(slot))
                .copied()
        {
            asks.ask(crate::disciplines::Asked::Use(spell));
        }
    }
}

/// Registers the key commands.
pub(crate) struct KeyCommandsPlugin;

impl Plugin for KeyCommandsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, run.in_set(crate::Slot::Answers));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tell_and_reply_open_the_line_with_the_programs_words() {
        assert_eq!(chat_words(ChatKey::Tell, None).as_deref(), Some("/tell "));
        assert_eq!(
            chat_words(ChatKey::Tell, Some("Someone")).as_deref(),
            Some("/tell ")
        );
        assert_eq!(
            chat_words(ChatKey::Reply, Some("Someone")).as_deref(),
            Some("/tell Someone ")
        );
        assert_eq!(chat_words(ChatKey::Reply, None), None);
        assert_eq!(chat_words(ChatKey::Say, None).as_deref(), Some("'"));
        assert_eq!(chat_words(ChatKey::Emote, None).as_deref(), Some(":"));
        assert_eq!(chat_words(ChatKey::Channel, None).as_deref(), Some(";"));
    }
}
