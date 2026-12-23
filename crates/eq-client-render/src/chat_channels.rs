//! The Titanium program's chat server channel commands (recording checklist
//! 6.509, read R49-12, 6.616): `/join`, `/leave`, `/leaveall`, `/list`,
//! `/announce`, `/1` to `/10`, `/chat` and `/autojoin`, on a server whose
//! session offers chat channels; the server judges them.
//!
//! - `/join`, `/leave`, `/leaveall` and `/list` go as typed, slash and all,
//!   as 0x491438 sends them (R49-12 e); `/leave` alone goes as `/leave`.
//! - `/N message` goes as `;N message` (0x46cb65). The program first runs
//!   its stage-1 garble at skill 100, which leaves only its bad-word mask;
//!   this client has no such mask for any chat (see [`eq_client_core::tongues`]),
//!   so the words go as typed.
//! - The program checks nothing else before it sends: the chat server
//!   enforces channel counts, names and lengths.
//! - `/join` with no channel and `/N` with no message send nothing and say
//!   how to use them. The program's usage lines are plain text in it, not
//!   its string table, so these are this client's own words, in colour
//!   0x111 as the program prints its own.
//! - `/autojoin list` keeps the channels to join at each login, in this
//!   client's own per-character options (reviewer H2), and sends nothing
//!   now. At each login to the chat server the list is this client's,
//!   else the character's `[ChatManager]` `ChannelAutoJoin`, else
//!   `eqclient.ini`'s `[Defaults]` one, else `NONE`; any list but `NONE`
//!   is said (colour 0x122) and sent as `/join list` (R49-12 c).
//! - `/announce` goes as typed, `/announce` and its words [I]: its handler
//!   (0x46cb10) is unread, and this is the form the server takes.
//! - `/chat` takes only the channel words ([`CHANNEL_WORDS`]): the chat
//!   server's same handler also sends mail and keeps friends and ignore
//!   lists, which this client does not reach. What the program sends for
//!   `/chat` is read only in part (R49-12 e: its text through the same
//!   sender, with a `;` case at the start), so the words go after a `/` [I],
//!   the form the server takes: it skips a command's first byte.
//! - With no chat server link the program drops every command silently
//!   (R49-12 d). This client says "You are not connected to the chat
//!   server." instead (labelled departure `chat-link-down-said`): it only adds
//!   what the player would otherwise have to guess (reviewer Q3).
use super::chat::{ChatState, Said};
use crate::chat::commands::{By, Handled, Line, Ran};
use eq_client_core::chat::ChatCommand;
use eq_client_state::{ask, asks::Asks};
pub(super) mod general;
use crate::outbox::{self, Outbox};
use bevy::prelude::*;
use eq_client_core::{Capability, ClientCommand};

/// The most chat server channels a character is on, and so the highest
/// `/N`.
const SLOTS: u8 = 10;

/// The chat server's channel words `/chat` passes on, compared whole and
/// regardless of case as `EQEmu`'s chat server compares them
/// (`ucs/clientlist.h`): joining, leaving and listing, and the owner's and
/// moderator's words, passed unchecked. Left out are its mail words
/// (`mailto`, `getheaders`, `getbody`, `setmessagestatus`, `selectmailbox`,
/// `setmailforwarding`), its friends and ignore lists (`buddy`,
/// `ignoreplayer`), `set`, which saves the channels joined at login, and
/// `afk` and `uptime`.
pub(crate) const CHANNEL_WORDS: [&str; 15] = [
    "join",
    "leave",
    "leaveall",
    "list",
    "listall",
    "announce",
    "setowner",
    "oplist",
    "invite",
    "grant",
    "moderate",
    "voice",
    "kick",
    "password",
    "toggleinvites",
];

/// What a chat channel command asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// These words go to the chat server.
    Send(String),
    /// `/autojoin`: keep this list for the logins to come.
    AutoJoin(String),
}

/// The colour the program prints its own channel lines in, the usage and
/// `/autojoin`'s confirmation (R49-12 c, e).
pub(crate) const PLAIN_COLOUR: u32 = 0x111;
/// The colour of the program's autojoining line at login (R49-12 c).
const AUTOJOINING_COLOUR: u32 = 0x122;

/// What a typed line, spelled out, asks for: its words, or this client's
/// refusal. None for a line that is none of these commands.
pub(crate) fn typed(input: &str) -> Option<Result<Asked, String>> {
    let command = input.strip_prefix('/')?;
    let (name, rest) = command.split_once(' ').unwrap_or((command, ""));
    let rest = rest.trim();
    let name = name.to_ascii_lowercase();
    let needs = |words: String, usage: &str| {
        if rest.is_empty() {
            Err(usage.to_owned())
        } else {
            Ok(Asked::Send(format!("{words} {rest}")))
        }
    };
    let maybe = |words: &str| {
        Ok(Asked::Send(if rest.is_empty() {
            words.to_owned()
        } else {
            format!("{words} {rest}")
        }))
    };
    Some(match name.as_str() {
        "join" => needs(
            "/join".into(),
            "Use /join channel, /join channel:password, or several of them with commas between.",
        ),
        "leave" => maybe("/leave"),
        "leaveall" => Ok(Asked::Send("/leaveall".to_owned())),
        "list" => maybe("/list"),
        // [I] Its handler (0x46cb10) is unread: the form the server takes.
        "announce" => maybe("/announce"),
        "chat" if rest.is_empty() => Err("Use /chat followed by the chat server's command".into()),
        "chat" => {
            let word = rest.split_whitespace().next().unwrap_or_default();
            if CHANNEL_WORDS
                .iter()
                .any(|channel| channel.eq_ignore_ascii_case(word))
            {
                // [I] The sent form is partly read (R49-12 e): after a `/`,
                // which the server skips.
                Ok(Asked::Send(format!("/{rest}")))
            } else {
                Err(format!("/chat does not send {word} to the chat server."))
            }
        }
        "autojoin" if rest.is_empty() => Err(
            "Use /autojoin channel, /autojoin channel:password, or several of them with commas between, to join them each time you log in."
                .into(),
        ),
        "autojoin" => Ok(Asked::AutoJoin(rest.to_owned())),
        slot => {
            let slot = slot
                .parse::<u8>()
                .ok()
                .filter(|n| (1..=SLOTS).contains(n))?;
            needs(format!(";{slot}"), "Type a message after the channel command.")
        }
    })
}

ask!(Asked, Waits, SessionEnds, AnyWorld);

/// The chat server's channel commands, typed or on a button (checklist
/// 6.509).
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    Some(match (typed(line.text)?, line.by) {
        (Ok(asked), _) => line.ask(asked),
        (Err(usage), By::Typing) => Err(usage.into()),
        // This client's usage words, in the program's colour for its own
        // (R49-12 e).
        (Err(usage), By::Button) => {
            line.chat.refuse(Said::own(usage).typed(PLAIN_COLOUR));
            Ok(Ran::Done)
        }
    })
}

/// Sends the chat channel commands the chat noted, or says why not, and
/// keeps an `/autojoin` list.
pub(super) fn answers(
    (mut chat, mut asks): (ResMut<ChatState>, ResMut<Asks>),
    online: Res<super::online::OnlineState>,
    outbox: ResMut<Outbox>,
    mut options: Option<ResMut<crate::options::OptionsState>>,
) {
    let world = online.world();
    for asked in asks.take_all::<Asked>() {
        let text = match asked {
            Asked::Send(text) => text,
            Asked::AutoJoin(list) => {
                // Kept for the logins to come; nothing is sent now (R49-12 c).
                match eq_client_core::options::AutoJoin::new(&list) {
                    Some(kept) => {
                        if let Some(options) = options.as_mut() {
                            options.options.channel_autojoin = Some(kept);
                        }
                        let line = if kept.as_str().trim().eq_ignore_ascii_case("NONE") {
                            "You will join no channels when you log in.".to_owned()
                        } else {
                            format!(
                                "You will join {} each time you log in.",
                                shown(kept.as_str())
                            )
                        };
                        chat.history.push(super::chat::system_line(
                            Said::own(line).typed(PLAIN_COLOUR),
                        ));
                    }
                    None => chat.refuse(Said::own("That autojoin list is too long to keep.")),
                }
                continue;
            }
        };
        if !outbox::offered(world, Capability::ChatChannels) || !world.chat_link_up() {
            // With no link up, the program drops it silently (R49-12 d);
            // saying so is labelled departure `chat-link-down-said`.
            chat.refuse(Said::own("You are not connected to the chat server."));
            continue;
        }
        let _ = outbox.post(world, |stamp| {
            ClientCommand::Chat(stamp.on(ChatCommand::Channel { text }))
        });
    }
}

/// An autojoin list as this client's lines show it: each `channel:password`
/// entry keeps its channel, and its password is never printed. Whether the
/// program's own lines show it is unread; ours keep it off the screen, the
/// log and scripts' chat.
fn shown(list: &str) -> String {
    list.split(',')
        .map(|entry| {
            entry
                .split_once(':')
                .map_or(entry, |(channel, _)| channel)
                .trim()
        })
        .filter(|channel| !channel.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The channels to join at a login to the chat server (R49-12 c): this
/// client's own list, else the character's in the installation, else the
/// installation's default, as given; none when the list found is `NONE`
/// (the program's default, compared regardless of case, inferred) or empty.
fn autojoin_list(
    ours: Option<&str>,
    character: Option<String>,
    defaults: Option<String>,
) -> Option<String> {
    let list = ours
        .map(str::to_owned)
        .or(character)
        .or(defaults)?
        .trim()
        .to_owned();
    (!list.is_empty() && !list.eq_ignore_ascii_case("NONE")).then_some(list)
}

/// Joins the autojoin channels once each time a chat server link takes the
/// login: the program's "autojoining" line, then `/join list` (R49-12 c).
/// Titanium only: only its installation's files are read, and only its
/// session opens a link.
pub(super) fn autojoin(
    mut chat: ResMut<ChatState>,
    online: Res<super::online::OnlineState>,
    outbox: ResMut<Outbox>,
    (settings, options): (
        Option<Res<crate::ViewerSettings>>,
        Option<Res<crate::options::OptionsState>>,
    ),
    mut seen: Local<u64>,
) {
    let world = online.world();
    let ups = world.chat_links_up();
    if ups == *seen {
        return;
    }
    // The link can take the login while the character is still entering
    // the world; the autojoin waits for the admission, whose character it
    // reads.
    if world.session_id().is_none() || !world.can(Capability::ChatChannels) {
        return;
    }
    *seen = ups;
    if ups == 0 || !world.chat_link_up() {
        return;
    }
    let Some(list) = saved_autojoin(world, settings.as_deref(), options.as_deref()) else {
        return;
    };
    chat.history.push(super::chat::system_line(
        // The program prints a plain line here whose words aren't read; these
        // are this client's, in its colour (R49-12 c).
        Said::own(format!("Autojoining channels: {}", shown(&list))).typed(AUTOJOINING_COLOUR),
    ));
    let _ = outbox.post(world, |stamp| {
        ClientCommand::Chat(stamp.on(ChatCommand::Channel {
            text: format!("/join {list}"),
        }))
    });
}

fn saved_autojoin(
    world: &eq_client_core::world::ClientWorld,
    settings: Option<&crate::ViewerSettings>,
    options: Option<&crate::options::OptionsState>,
) -> Option<String> {
    let playing = crate::profile_files::playing(world);
    let official = settings.and_then(|settings| settings.0.official_settings());
    let character = official.as_ref().and_then(|official| {
        let playing = playing.as_ref()?;
        official.channel_autojoin(&playing.character, &playing.world)
    });
    let defaults = official.and_then(|official| official.options().channel_autojoin);
    let ours = options.and_then(|options| options.of(playing.as_ref()).channel_autojoin);
    autojoin_list(
        ours.as_ref().map(eq_client_core::options::AutoJoin::as_str),
        character,
        defaults,
    )
}

/// Registers the chat channels: their commands, the `/autojoin` list and the
/// automatic General channel, in that order.
pub(crate) struct ChatChannelsPlugin;

impl Plugin for ChatChannelsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (answers, autojoin, general::reconcile)
                .chain()
                .in_set(crate::Slot::Answers),
        );
    }
}

#[cfg(test)]
mod tests;
