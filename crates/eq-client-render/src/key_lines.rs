//! Titanium key commands that run a slash command's own handler (the key
//! dispatcher 0x4619cd, read eq-cmr): Ctrl+W is a plain `/who`, Ctrl+I
//! invites the target or accepts the invitation that waits, Ctrl+D
//! disbands, Ctrl+X camps, Ctrl+T targets whoever last sent a tell and
//! Shift+S stops casting. Each runs its line exactly as the chat line runs a
//! typed one, so it meets the same rules and prints the same lines.
use crate::chat::ChatState;
use crate::chat::commands::{Runner, SlashCommands};
use crate::keys::{Act, KeyLine, Keys};
use crate::online::OnlineState;
use crate::options::OptionsState;
use crate::outbox::Outbox;
use bevy::prelude::*;
use eq_client_state::asks::Asks;

/// Runs the line of each key command pressed this frame.
pub(crate) fn run(
    keys: Keys,
    (mut chat, mut asks): (ResMut<ChatState>, ResMut<Asks>),
    commands: Res<SlashCommands>,
    mut online: ResMut<OnlineState>,
    outbox: ResMut<Outbox>,
    options: Res<OptionsState>,
) {
    for line in KeyLine::ALL {
        if !keys.pressed(Act::Line(line)) {
            continue;
        }
        if let Err(error) = (Runner {
            chat: &mut chat,
            asks: &mut asks,
            commands: &commands,
            online: &mut online,
            outbox: &outbox,
            qol: &options.options.qol,
        })
        .typed(line.line())
        {
            chat.refuse(error);
        }
    }
}

/// Registers the key commands that run a slash command.
pub(crate) struct KeyLinesPlugin;

impl Plugin for KeyLinesPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, run.in_set(crate::Slot::Answers));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_key_command_runs_the_line_whose_handler_it_shares() {
        let lines: Vec<_> = KeyLine::ALL.iter().map(|line| line.line()).collect();
        assert_eq!(
            lines,
            [
                "/who",
                "/invite",
                "/disband",
                "/camp",
                "/rtarget",
                "/stopcast"
            ]
        );
    }
}
