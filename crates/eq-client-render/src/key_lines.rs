//! Titanium key commands that run a slash command's own handler (the key
//! dispatcher 0x4619cd, read eq-cmr): Ctrl+W is a plain `/who`, Ctrl+I
//! invites the target or accepts the invitation that waits, Ctrl+D
//! disbands, Ctrl+X camps, Ctrl+T targets whoever last sent a tell and
//! Shift+S stops casting. Each runs its line exactly as the chat line runs a
//! typed one, so it meets the same rules and prints the same lines.
use crate::chat::ChatState;
use crate::chat::commands::{Runner, SlashCommands};
use crate::keys::{Act, Keys};
use crate::online::OnlineState;
use crate::options::OptionsState;
use crate::outbox::Outbox;
use bevy::prelude::*;
use eq_client_state::asks::Asks;

/// A key command that runs a slash command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum KeyLine {
    /// 134 `WHO`: 0x49c800 with no words.
    Who,
    /// 135 `INVITE_FOLLOW`: invites the target (0x49d3cc) unless an
    /// invitation waits, which it accepts (0x49d7b6), as `/invite` does here.
    InviteFollow,
    /// 136 `DISBAND`: 0x49d8bd.
    Disband,
    /// 137 `CAMP`: 0x49dda6.
    Camp,
    /// 166 `RTARGET`: the program writes `/rtarget` and the last sender into
    /// the chat line and runs it (eqstr 14202); with no tells it prints
    /// eqstr 12365, as `/rtarget` does here.
    ReplyTarget,
    /// 217 `CMD_STOP_CAST`: the `/stopcast` handler 0x46a75a. The program
    /// runs it on the key's release too; a second stop does nothing, so
    /// this client runs it on the press only.
    StopCast,
}

impl KeyLine {
    /// Every one, in the program's order.
    pub(crate) const ALL: [Self; 6] = [
        Self::Who,
        Self::InviteFollow,
        Self::Disband,
        Self::Camp,
        Self::ReplyTarget,
        Self::StopCast,
    ];

    /// The line it runs.
    pub(crate) const fn line(self) -> &'static str {
        match self {
            Self::Who => "/who",
            Self::InviteFollow => "/invite",
            Self::Disband => "/disband",
            Self::Camp => "/camp",
            Self::ReplyTarget => "/rtarget",
            Self::StopCast => "/stopcast",
        }
    }

    /// What the Options window's key list calls it. The program's own
    /// names for these rows are unread; these are this client's words.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Who => "Who",
            Self::InviteFollow => "Invite or Follow",
            Self::Disband => "Disband",
            Self::Camp => "Camp",
            Self::ReplyTarget => "Target Last Tell",
            Self::StopCast => "Stop Casting",
        }
    }
}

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
