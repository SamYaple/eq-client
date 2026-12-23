//! Sharing coins with the group, typed as the Titanium client takes it
//! (program reads R6 and R8): `/split` reads platinum, gold, silver and
//! copper in that order, each read as a C `atoi` reads it, so a word that is
//! not a number, or a number below one, shares none of that kind; the
//! session refuses outside a group, a split of nothing and more than the
//! purse holds, in the official client's lines. `/autosplit` takes the
//! installed client's words for off and on, compared over their first three
//! and two letters, and anything else, or nothing, turns it the other way;
//! the session then says where it was left. Whether the official compare
//! minds letter case was not read; this one does not (recording checklist
//! 6.412).
use crate::chat::commands::{Handled, Line};
use crate::chat::{ChatState, Said, system_line};
use crate::contacts::abbreviates;
use crate::hud::messages::Messages;
use crate::online::OnlineState;
use crate::outbox::Outbox;
use bevy::prelude::*;
use eq_client_core::money::CoinCommand;
use eq_client_core::{ClientCommand, Coins};
use eq_client_state::{ask, asks::Asks};

/// The installed client's words that turn `/autosplit` off and on.
pub(crate) mod words {
    /// Off, compared over three letters.
    pub(crate) const OFF: (u32, &str, usize) = (0x3292, "off", 3);
    /// On, compared over two letters.
    pub(crate) const ON: (u32, &str, usize) = (0x3293, "on", 2);
}

/// A sharing command typed in the chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    /// `/split p g s c`.
    Split(Coins),
    /// `/autosplit [off|on]`, with the word typed.
    AutoSplit(String),
}

/// A number as C's `atoi` reads it, kept at zero or more: leading spaces,
/// a sign, then digits up to the first that is not one.
fn atoi(word: &str) -> u32 {
    let word = word.trim_start();
    let (negative, digits) = match word.as_bytes().first() {
        Some(b'-') => (true, &word[1..]),
        Some(b'+') => (false, &word[1..]),
        _ => (false, word),
    };
    let value = digits
        .bytes()
        .take_while(u8::is_ascii_digit)
        .fold(0_u32, |value, digit| {
            value
                .saturating_mul(10)
                .saturating_add(u32::from(digit - b'0'))
                .min(i32::MAX.unsigned_abs())
        });
    if negative { 0 } else { value }
}

impl Command {
    /// The sharing command a typed line is, by the official parser's
    /// prefix rule; None for any other line.
    pub(crate) fn typed(input: &str) -> Option<Self> {
        let command = input.strip_prefix('/')?.trim();
        let (name, words) = command
            .split_once(char::is_whitespace)
            .unwrap_or((command, ""));
        if abbreviates(name, "split", 2) {
            let mut amounts = words.split_whitespace().map(atoi);
            let mut next = || amounts.next().unwrap_or(0);
            Some(Self::Split(Coins {
                platinum: next(),
                gold: next(),
                silver: next(),
                copper: next(),
            }))
        } else if abbreviates(name, "autosplit", 2) {
            Some(Self::AutoSplit(words.trim().to_owned()))
        } else {
            None
        }
    }
}

/// Whether the word typed is the installed client's word, over its first
/// letters.
pub(crate) fn names(
    typed: &str,
    (id, fallback, length): (u32, &str, usize),
    messages: &Messages,
) -> bool {
    let word = messages
        .formatted(id, &[])
        .unwrap_or_else(|| fallback.to_owned());
    let start = |text: &str| text.chars().take(length).collect::<String>();
    !typed.is_empty() && start(typed).eq_ignore_ascii_case(&start(&word))
}

/// Where `/autosplit` with this word leaves sharing, from where it is.
fn auto_split(typed: &str, now: Option<bool>, messages: &Messages) -> Option<bool> {
    if names(typed, words::OFF, messages) {
        Some(false)
    } else if names(typed, words::ON, messages) {
        Some(true)
    } else {
        now.map(|on| !on)
    }
}

/// Runs the sharing command the chat noted.
pub(crate) fn commands(
    online: Res<OnlineState>,
    outbox: ResMut<Outbox>,
    (mut chat, mut asks): (ResMut<ChatState>, ResMut<Asks>),
    messages: Option<Res<Messages>>,
) {
    let Some(asked) = asks.take::<Command>() else {
        return;
    };
    let empty = Messages::default();
    let messages = messages.as_deref().unwrap_or(&empty);
    let world = online.world();
    // The outbox and the session say a refusal themselves.
    match asked {
        Command::Split(_) if world.ability_reply_pending() => {}
        Command::Split(coins) => {
            let _ = outbox.post(world, |stamp| {
                ClientCommand::Coins(stamp.on(CoinCommand::Split { coins }))
            });
        }
        Command::AutoSplit(typed) => match auto_split(&typed, world.auto_split(), messages) {
            Some(on) => {
                let _ = outbox.post(world, |stamp| {
                    ClientCommand::Coins(stamp.on(CoinCommand::SetAutoSplit { on }))
                });
            }
            None => chat
                .history
                .push(system_line(Said::own("Your character is not ready yet."))),
        },
    }
}

ask!(Command, Replaces, SessionEnds, TheirWorld);

/// `/split` and `/autosplit`.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    let sharing = Command::typed(line.text)?;
    Some(line.ask(sharing))
}

/// `/autosplit` alone, for a button.
pub(crate) fn autosplit_line(line: &mut Line) -> Option<Handled> {
    let sharing = Command::typed(line.text)?;
    matches!(sharing, Command::AutoSplit(_)).then(|| line.ask(sharing))
}

/// Registers the sharing commands the chat notes.
pub(crate) struct SharingPlugin;

impl Plugin for SharingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, commands.in_set(crate::Slot::Answers));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls_base::Interaction;

    #[test]
    fn split_reads_four_amounts_as_atoi_does() {
        let split = |line| match Command::typed(line) {
            Some(Command::Split(coins)) => {
                Some((coins.platinum, coins.gold, coins.silver, coins.copper))
            }
            _ => None,
        };
        assert_eq!(split("/split 1 2 3 4"), Some((1, 2, 3, 4)));
        assert_eq!(split("/sp 0 5"), Some((0, 5, 0, 0)));
        assert_eq!(split("/spl -3 x 7c +2"), Some((0, 0, 7, 2)));
        assert_eq!(
            split("/split 99999999999"),
            Some((i32::MAX.unsigned_abs(), 0, 0, 0))
        );
        assert_eq!(split("/s 1"), None);
        assert_eq!(split("/splitter 1"), None);
    }

    #[test]
    fn autosplit_button_release_toggles_the_received_setting_once() {
        use crate::clicks::testing::{install, press, release};
        use crate::online::testing::{admit, generation, news, player};
        use eq_client_core::{GameDialect, WorldEvent};

        let mut online = OnlineState::new(true);
        generation(&mut online, GameDialect::Titanium);
        admit(&mut online, 7, player(19));
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        let mut app = App::new();
        install(&mut app);
        app.insert_resource(online)
            .insert_resource(Outbox::new(Some(tx)))
            .init_resource::<ChatState>()
            .init_resource::<eq_client_state::asks::Asks>()
            .insert_resource(crate::slash_commands::all())
            .add_systems(
                Update,
                (crate::chat::slash_buttons::press, commands).chain(),
            );
        let button = app
            .world_mut()
            .spawn((Interaction::None, crate::skinned::SlashButton("/autosplit")))
            .id();

        for current in [false, true] {
            news(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                [WorldEvent::AutoSplit(current)],
            );
            press(&mut app, Some(button));
            assert!(rx.try_recv().is_err());
            release(&mut app, Some(button));
            let ClientCommand::Coins(asked) =
                rx.try_recv().expect("one sharing command on release")
            else {
                panic!("expected a coin command")
            };
            assert_eq!(asked.stamp.session_id, 7);
            assert!(matches!(asked.command, CoinCommand::SetAutoSplit { on } if on != current));
            app.update();
            assert!(rx.try_recv().is_err());
            assert_eq!(
                app.world().resource::<OnlineState>().world().auto_split(),
                Some(current)
            );
        }
    }

    #[test]
    fn autosplit_button_rejects_a_stale_script_before_dispatch() {
        let mut online = OnlineState::new(true);
        crate::online::testing::admit(&mut online, 7, crate::online::testing::player(19));
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let mut asks = Asks::default();
        crate::chat::commands::testing::button(
            "/autosplit on",
            (&mut ChatState::default(), &mut asks),
            &mut online,
            &Outbox::new(Some(tx)).for_script(Some(6)),
            &eq_client_core::qol::Settings::default(),
        );
        assert!(asks.waiting::<crate::sharing::Command>().is_none());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn pending_asks_split_is_silent_and_autosplit_remains_available() {
        let mut online = OnlineState::new(true);
        crate::online::testing::generation(&mut online, eq_client_core::GameDialect::Titanium);
        crate::online::testing::admit(&mut online, 7, crate::online::testing::player(19));
        crate::online::testing::pending_asks(&mut online, 7, 1);
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        let mut app = App::new();
        app.insert_resource(online)
            .insert_resource(Outbox::new(Some(tx)))
            .init_resource::<ChatState>()
            .init_resource::<eq_client_state::asks::Asks>()
            .insert_resource(crate::slash_commands::all())
            .add_systems(Update, commands);
        let ask = |app: &mut App, text| {
            crate::chat::commands::testing::ask(app, Command::typed(text).unwrap());
            app.update();
        };
        ask(&mut app, "/split 1");
        assert!(rx.try_recv().is_err());
        ask(&mut app, "/autosplit on");
        assert!(matches!(
            rx.try_recv(),
            Ok(ClientCommand::Coins(eq_client_core::stamp::Stamped {
                command: CoinCommand::SetAutoSplit { on: true },
                ..
            }))
        ));
        crate::online::testing::pending_asks(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            7,
            0,
        );
        ask(&mut app, "/split 1");
        assert!(matches!(
            rx.try_recv(),
            Ok(ClientCommand::Coins(eq_client_core::stamp::Stamped {
                command: CoinCommand::Split { .. },
                ..
            }))
        ));
    }

    #[test]
    fn autosplit_takes_off_and_on_over_their_first_letters_or_toggles() {
        let messages = Messages::default();
        assert_eq!(
            Command::typed("/au"),
            Some(Command::AutoSplit(String::new()))
        );
        assert_eq!(
            Command::typed("/autosplit Off"),
            Some(Command::AutoSplit("Off".into()))
        );
        assert_eq!(auto_split("off", Some(false), &messages), Some(false));
        assert_eq!(auto_split("offer", Some(true), &messages), Some(false));
        assert_eq!(auto_split("of", Some(false), &messages), Some(true));
        assert_eq!(auto_split("on", Some(true), &messages), Some(true));
        assert_eq!(auto_split("once", None, &messages), Some(true));
        assert_eq!(auto_split("", Some(true), &messages), Some(false));
        assert_eq!(auto_split("yes", Some(false), &messages), Some(true));
        assert_eq!(auto_split("", None, &messages), None);
    }
}
