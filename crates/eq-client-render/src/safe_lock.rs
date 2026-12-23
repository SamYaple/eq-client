//! `/safelock`, as the Titanium program has it (eqgame.exe 0x46beae, read):
//! a password kept in memory only, at most 31 characters, never saved. While
//! it is set the program's able-to-act byte is clear, so the key commands
//! that check it do nothing (the key dispatcher 0x4619cd: 128 Toggle Target,
//! 130 to 133 the Actions window's pages, 134 to 137 the who, invite,
//! disband and camp keys, 143 the screenshot, 200 clearing the target and
//! 204 to 211 the combat ability slots) silently, as the dispatcher skips
//! them without a line; a `;` channel line is refused, and `/quit` and
//! `/exit` stay, each with line 12095. The lock ends at the next zone
//! entry. Every line takes colour 0x111.
//!
//! The key commands this client's older key handlers run (moving, casting,
//! the hotbar) are not gated: whether the program's own handlers check the
//! byte is unread.
//!
//! The typed line stays in the chat line's recall, as every line but the
//! installed password command does (read R34 (b), [`crate::chat`]), so
//! Shift+Up brings `/safelock <password>` back, in the program as here.
//! The line itself is written to no log: not the chat log, whose lines are
//! what the chat window shows, nor a debug log (a script's `slash` step is
//! logged as the step it is, password included, since the script holds it
//! already).

use crate::chat::ChatState;
use crate::chat::commands::{Handled, Line, Ran};
use crate::reports::ReportLine;
use bevy::prelude::*;

/// The colour of every `/safelock` line.
const COLOUR: u32 = 0x111;
/// The longest password the program keeps.
const LONGEST: usize = 31;

/// Said for anything refused while locked, and for `/safelock` alone then.
const LOCKED: ReportLine = ReportLine::new(
    12095,
    COLOUR,
    "You are safe locked. Type /safelock and your password to unlock.",
);
const USAGE: ReportLine = ReportLine::new(13287, COLOUR, "Usage: /safelock <password>");
const USAGE_MORE: ReportLine = ReportLine::new(
    13288,
    COLOUR,
    "Locks your key commands until the same password is typed again.",
);
const UNLOCKED: ReportLine = ReportLine::new(13289, COLOUR, "You are no longer safe locked.");
const WRONG: ReportLine = ReportLine::new(13290, COLOUR, "That is not your safe lock password.");
const SET: ReportLine = ReportLine::new(
    13291,
    COLOUR,
    "You are now safe locked. Type /safelock and your password to unlock.",
);
const TOO_LONG: ReportLine = ReportLine::new(
    13292,
    COLOUR,
    "A safe lock password is at most 31 characters long.",
);

/// A set lock: its password and the zone entry it was set in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Lock {
    password: String,
    admission: Option<u64>,
}

/// Whether the safe lock holds now, for the keys ([`crate::keys::Keys`]).
#[derive(Resource, Default)]
pub(crate) struct SafeLocked(pub(crate) bool);

/// The password a typed `/safelock` names, empty for none: the rest of the
/// line, its spaces trimmed (whether the program takes one word is unread).
/// None for any other line.
fn typed(command: &str) -> Option<&str> {
    let rest = command.strip_prefix('/')?;
    let (word, words) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    word.eq_ignore_ascii_case("safelock").then(|| words.trim())
}

/// Whether the lock in `chat` holds in this zone entry.
fn locked(chat: &ChatState, admission: Option<u64>) -> bool {
    chat.safe_lock
        .as_ref()
        .is_some_and(|lock| lock.admission == admission)
}

/// Runs a typed `/safelock` (0x46beae): the lines it says.
fn run(password: &str, chat: &mut ChatState, admission: Option<u64>) -> Vec<ReportLine> {
    if locked(chat, admission) {
        match chat.safe_lock.as_ref() {
            _ if password.is_empty() => vec![LOCKED],
            Some(lock) if lock.password == password => {
                chat.safe_lock = None;
                vec![UNLOCKED]
            }
            _ => vec![WRONG],
        }
    } else if password.is_empty() {
        vec![USAGE, USAGE_MORE]
    } else if password.chars().count() > LONGEST {
        vec![TOO_LONG]
    } else {
        chat.safe_lock = Some(Lock {
            password: password.to_owned(),
            admission,
        });
        vec![SET]
    }
}

/// `/safelock`.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    let password = typed(line.text)?;
    let admission = line.online.world().session_id();
    for said in run(password, line.chat, admission) {
        line.asks.ask(said);
    }
    Some(Ok(Ran::Done))
}

/// While the lock holds, a `;` line and a bare `/quit` or `/exit` wait for it
/// to go.
pub(crate) fn hold_line(line: &mut Line) -> Option<Handled> {
    (locked(line.chat, line.online.world().session_id())
        && (line.text.trim_start().starts_with(';')
            || matches!(crate::login::typed_departure(line.text), Some(Ok(_)))))
    .then(|| line.ask(LOCKED))
}

/// Keeps [`SafeLocked`] in step with the chat's lock, and lets a lock from
/// an earlier zone entry go.
pub(crate) fn mirror(
    mut chat: ResMut<ChatState>,
    online: Res<crate::online::OnlineState>,
    mut locked_now: ResMut<SafeLocked>,
) {
    let admission = online.world().session_id();
    if chat.safe_lock.is_some() && !locked(&chat, admission) {
        chat.safe_lock = None;
    }
    let held = chat.safe_lock.is_some();
    if locked_now.0 != held {
        locked_now.0 = held;
    }
}

/// Registers the lock's mirror for the keys.
pub(crate) struct SafeLockPlugin;

impl Plugin for SafeLockPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SafeLocked>().add_systems(
            Update,
            mirror
                .in_set(crate::Stage::Route)
                .before(crate::socials::prepare),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(password: &str, chat: &mut ChatState) -> Vec<u32> {
        run(password, chat, Some(1))
            .iter()
            .map(ReportLine::id)
            .collect()
    }

    #[test]
    fn only_the_whole_word_is_the_command() {
        assert_eq!(typed("/safelock"), Some(""));
        assert_eq!(typed("/SafeLock  secret word "), Some("secret word"));
        assert_eq!(typed("/safelocks"), None);
        assert_eq!(typed("safelock x"), None);
    }

    #[test]
    fn a_lock_is_set_kept_and_released_by_its_password_only() {
        let mut chat = ChatState::default();
        assert_eq!(said("", &mut chat), [13287, 13288]);
        assert_eq!(said(&"x".repeat(32), &mut chat), [13292]);
        assert!(!locked(&chat, Some(1)));
        assert_eq!(said(&"x".repeat(31), &mut chat), [13291]);
        assert!(locked(&chat, Some(1)));
        assert_eq!(said("", &mut chat), [12095]);
        assert_eq!(said("y", &mut chat), [13290]);
        assert!(locked(&chat, Some(1)));
        assert_eq!(said(&"x".repeat(31), &mut chat), [13289]);
        assert!(!locked(&chat, Some(1)));
    }

    #[test]
    fn a_lock_ends_with_its_zone_entry() {
        let mut chat = ChatState::default();
        assert_eq!(run("pw", &mut chat, Some(1)), [SET]);
        assert!(locked(&chat, Some(1)));
        assert!(!locked(&chat, Some(2)));
        assert_eq!(run("", &mut chat, Some(2)), [USAGE, USAGE_MORE]);
    }
}
