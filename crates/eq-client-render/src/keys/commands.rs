//! The Titanium key commands that run or start a line ([`crate::key_lines`],
//! [`crate::key_commands`]).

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
