//! Slash commands of the Titanium program that players run in socials and
//! hotbuttons and that the client answers with a line of its own (reads R45,
//! R45b and R46): `/yell`, `/stopcast` and a plain `/assist`; and `/duel`, a
//! challenge to the player targeted (checklist 6.492b), which on Titanium
//! sends the target as it stands and the session words as the program does
//! (read R49-6h), and on the Mac era likewise for a plain `/duel` (TAKP
//! read 11g), elsewhere keeping this client's checks and lines; `/decline`,
//! the Mac era's refusal of a waiting challenge (TAKP read 11h, 6.622),
//! whose lines the session gives; and `/lfg`, looking for a group (checklist 6.515), whose forms and lines are
//! this client's until its handler is read (pending R49-6i). Each line is the
//! installed client's string where it has one; this client's words stand
//! in otherwise. On a server that offers none of the sends, each keeps
//! today's answer.
use super::chat::{ChatState, Said};
use super::hud::messages::Messages;
use crate::chat::commands::{Handled, Line};
use crate::outbox::{self, Outbox};
use bevy::prelude::*;
use eq_client_core::CastCommand;
use eq_client_core::confirmations::DuelCommand;
use eq_client_core::settings::SettingCommand;
use eq_client_core::socials::SocialCommand;
use eq_client_core::{Capability, ClientCommand, world::ClientWorld};
use eq_client_state::{ask, asks::Asks};

/// `/yell`'s line, said as the yell goes (0x46791a).
const YELLED: u32 = 0x331f;
/// `/stopcast`'s refusal without the player's spawn or on a mount (0x46a75a).
const CANNOT_STOP: u32 = 0xde6;
/// `/lfg on`'s line (read R49-6i).
const LFG_ON: u32 = 0x334e;
/// `/lfg off`'s line.
const LFG_OFF: u32 = 0x334f;
/// `/lfg`'s usage line, for any other word or none, where the program
/// would open its LFG window if it had one.
const LFG_USAGE: u32 = 0x3350;
/// The summon-mount effect. A buff with it stands in for the program's own
/// mount test, which is unread (recording checklist 6.487).
const SUMMON_MOUNT: u32 = 113;
/// A plain `/assist` with no target: two lines, and nothing sent (0x46abc4,
/// read R46 section 5).
const UNASSISTED: [(u32, &str); 2] = [
    (0x33d1, "You have no target to assist."),
    (0x33d2, "Target someone, then use /assist."),
];

/// This client's own answer to `/assist` with no target, kept where the
/// installed client has no R46 lines or the server takes no assist.
pub(crate) const NO_TARGET: &str = "Target someone to assist first.";

/// Which the player asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// `/yell`: a call for help to the players near.
    Yell,
    /// `/stopcast`: ending the player's own cast.
    StopCast,
    /// `/assist` with no word: taking the target's target.
    Assist,
    /// `/duel`: a challenge to the player targeted; `named` when words
    /// followed it.
    Duel {
        /// Whether words followed the command.
        named: bool,
    },
    /// `/decline`: refusing the waiting duel challenge, on the Mac era.
    Decline,
    /// `/lfg`: looking for a group, as its words ask.
    Lfg(LfgWords),
}

/// What followed `/lfg`. Only `on` and `off` are taken, as this client's
/// own forms: the program's are not read (checklist 6.515, pending
/// R49-6i).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LfgWords {
    /// Nothing: turn it over.
    None,
    /// `on`.
    On,
    /// `off`.
    Off,
    /// Anything else, which sends nothing.
    Other,
}

/// What goes to the session for what the player asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sent {
    /// A yell for help.
    Yell,
    /// The cast's end.
    StopCast,
    /// The target's target.
    Assist,
    /// A challenge to this player.
    Duel {
        /// The player challenged.
        target: u16,
    },
    /// The refusal of the waiting challenge.
    Decline,
    /// Looking for a group: set, or turned over for None.
    Looking(Option<bool>),
}

impl Asked {
    /// What a typed line asks, spelled out, if it is one of these. Words
    /// after `/yell` or `/stopcast` are ignored, as the handlers read none;
    /// words after `/duel` are noted.
    pub(crate) fn typed(input: &str) -> Option<Self> {
        let command = input.strip_prefix('/')?;
        let mut words = command.split_whitespace();
        let name = words.next().unwrap_or_default();
        if name.eq_ignore_ascii_case("yell") {
            Some(Self::Yell)
        } else if name.eq_ignore_ascii_case("stopcast") {
            Some(Self::StopCast)
        } else if name.eq_ignore_ascii_case("assist") && command.split_whitespace().nth(1).is_none()
        {
            // A word after it is an option, a main-assist form or a name,
            // which the chat's own `/assist` answers.
            Some(Self::Assist)
        } else if name.eq_ignore_ascii_case("duel") {
            Some(Self::Duel {
                named: words.next().is_some(),
            })
        } else if name.eq_ignore_ascii_case("decline") {
            // Words after it are unread, and ignored.
            Some(Self::Decline)
        } else if name.eq_ignore_ascii_case("lfg") {
            let first = words.next();
            Some(Self::Lfg(match (first, words.next()) {
                (None, _) => LfgWords::None,
                (Some(word), None) if word.eq_ignore_ascii_case("on") => LfgWords::On,
                (Some(word), None) if word.eq_ignore_ascii_case("off") => LfgWords::Off,
                _ => LfgWords::Other,
            }))
        } else {
            None
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Yell => "yell",
            Self::StopCast => "stopcast",
            Self::Assist => "assist",
            Self::Duel { .. } => "duel",
            Self::Decline => "decline",
            Self::Lfg(_) => "lfg",
        }
    }

    const fn capability(self) -> Capability {
        match self {
            Self::Yell => Capability::Yelling,
            Self::StopCast => Capability::StoppingCasts,
            Self::Assist => Capability::Assisting,
            Self::Duel { .. } => Capability::Dueling,
            Self::Decline => Capability::DecliningDuels,
            Self::Lfg(_) => Capability::LookingForGroup,
        }
    }
}

/// Whether a buff the player holds summons a mount, or has effects the
/// spell data can't name, which counts as one (the stricter side).
fn mounted(world: &ClientWorld, spells: Option<&dyn eq_client_core::world::SpellCatalog>) -> bool {
    world.buffs().spells().any(|spell| {
        spells
            .and_then(|spells| spells.effect_ids(spell))
            .is_none_or(|effects| effects.contains(&SUMMON_MOUNT))
    })
}

/// The player targeted, if it is another player in the zone: the rule the
/// session applies before it sends a challenge, so this line never
/// contradicts its refusal.
fn challenged(world: &ClientWorld) -> Option<u16> {
    let id = world.target().selected?;
    if world.is_player(id) {
        return None;
    }
    world
        .spawn(id)
        .filter(|spawn| spawn.state.kind == eq_client_core::SpawnKind::Player)
        .map(|_| id)
}

/// Whether a generation's `/duel` is its program's as read: Titanium's
/// takes the target whatever words follow (read R49-6h, 0x472a67), and the
/// Mac era's plain form takes it too (TAKP read 11g, 0x4fca55), whose words
/// are unread. The session words every outcome as the program's line.
const fn duel_read(dialect: eq_client_core::GameDialect, named: bool) -> bool {
    let rules = crate::generations::dialect(dialect);
    rules.duel_target_read && (rules.duel_words_read || !named)
}

/// Whether a generation's `/duel`, `/lfg`, `/motd` and `/charinfo` are the
/// Titanium program's as read R49-6 (h, i, j and m) found them. The others
/// are unread and keep this client's checks and lines.
pub(crate) const fn reads_r49_6(dialect: eq_client_core::GameDialect) -> bool {
    crate::generations::dialect(dialect).social_commands_read
}

/// The lines and the command for what the player asked.
fn answer(
    asked: Asked,
    world: &ClientWorld,
    spells: Option<&dyn eq_client_core::world::SpellCatalog>,
    messages: &Messages,
) -> Result<(Option<Said>, Option<Sent>), Said> {
    if !outbox::offered(world, asked.capability()) {
        return Err(Said::own(format!(
            "This client does not take /{} that way yet.",
            asked.name()
        )));
    }
    Ok(match asked {
        Asked::Yell => (
            Some(messages.said_text(YELLED, "You yell for help.")),
            Some(Sent::Yell),
        ),
        Asked::StopCast => {
            if world.player().is_none() || mounted(world, spells) {
                return Err(messages.said_text(CANNOT_STOP, "You can't stop casting now."));
            }
            (None, Some(Sent::StopCast))
        }
        Asked::Assist => (None, Some(Sent::Assist)),
        // The session says the program's line for each state (0x33bd,
        // 0x33be, 0x33bf) and sends the refusal where a challenge waits.
        Asked::Decline => (None, Some(Sent::Decline)),
        // The program takes the target, whoever it is ([`duel_read`]): its
        // session words every outcome as the program's line.
        Asked::Duel { named } if duel_read(world.generation(), named) => (
            None,
            Some(Sent::Duel {
                target: world.target().selected.unwrap_or(0),
            }),
        ),
        // Elsewhere the handler is unread: words after `/duel` send nothing
        // rather than challenge whoever is targeted.
        Asked::Duel { named: true } => {
            return Err(Said::own(
                "This client does not take a name after /duel yet; target the player and type /duel.",
            ));
        }
        // The Titanium program says on or off as it sends, and anything
        // else is its usage line, as this client has no LFG window to open
        // (read R49-6i, 0x468694), all in colour 0x111.
        Asked::Lfg(words) if reads_r49_6(world.generation()) => {
            let line = |id, fallback| Some(messages.said_text(id, fallback).typed(0x111));
            match words {
                LfgWords::On => (
                    line(LFG_ON, "You are now looking for a group."),
                    Some(Sent::Looking(Some(true))),
                ),
                LfgWords::Off => (
                    line(LFG_OFF, "You are no longer looking for a group."),
                    Some(Sent::Looking(Some(false))),
                ),
                LfgWords::None | LfgWords::Other => {
                    (line(LFG_USAGE, "Usage: /lfg on or /lfg off"), None)
                }
            }
        }
        // Elsewhere the session tells the change, and says nothing for a
        // state the player is in already.
        Asked::Lfg(words) => match words {
            LfgWords::None => (None, Some(Sent::Looking(None))),
            LfgWords::On => (None, Some(Sent::Looking(Some(true)))),
            LfgWords::Off => (None, Some(Sent::Looking(Some(false)))),
            LfgWords::Other => {
                return Err(Said::own(
                    "This client takes /lfg alone, /lfg on or /lfg off.",
                ));
            }
        },
        // No line on sending: whether the program says one is unread, and
        // the session may still refuse (one challenge at a time, paced).
        Asked::Duel { named: false } => match challenged(world) {
            Some(target) => (None, Some(Sent::Duel { target })),
            None => {
                return Err(Said::own(
                    "You must first target another player to challenge to a duel.",
                ));
            }
        },
    })
}

/// A plain `/assist`'s refusal with no target: the two installed lines on
/// a client that runs R46's forms, else this client's earlier answer.
fn unassisted(client: eq_client_assets::ui::InstalledClient, messages: &Messages) -> Vec<Said> {
    if client.runs_r46_forms() {
        UNASSISTED
            .into_iter()
            .map(|(id, ours)| messages.said_text(id, ours))
            .collect()
    } else {
        vec![Said::own(NO_TARGET)]
    }
}

/// Answers a `/yell`, `/stopcast`, plain `/assist` or `/duel` the chat
/// noted: the line, then the send.
pub(super) fn answers(
    (mut chat, mut asks): (ResMut<ChatState>, ResMut<Asks>),
    online: Res<super::online::OnlineState>,
    outbox: ResMut<Outbox>,
    messages: Option<Res<Messages>>,
    (names, settings): (
        Option<Res<super::spellbook::SpellNames>>,
        Option<Res<crate::ViewerSettings>>,
    ),
) {
    let Some(asked) = asks.take::<Asked>() else {
        return;
    };
    let empty = Messages::default();
    let messages = messages.as_deref().unwrap_or(&empty);
    let target = online.world().target().selected;
    // A server that takes no assist keeps the answer it had before R46's
    // lines: this client's no-target line, else the outbox's refusal.
    if asked == Asked::Assist && !outbox::offered(online.world(), asked.capability()) {
        chat.refuse(Said::own(if target.is_none() {
            NO_TARGET
        } else {
            outbox::UNAVAILABLE
        }));
        return;
    }
    if asked == Asked::Assist && target.is_none() {
        let client = settings.map_or_else(Default::default, |settings| settings.0.installed_client);
        for line in unassisted(client, messages) {
            chat.refuse(line);
        }
        return;
    }
    let spells = names
        .as_deref()
        .map(|names| names as &dyn eq_client_core::world::SpellCatalog);
    let world = online.world();
    match answer(asked, world, spells, messages) {
        Ok((line, send)) => {
            if let Some(line) = line {
                chat.history.push(super::chat::system_line(line));
            }
            if let Some(send) = send {
                let _ = outbox.post(world, |stamp| match send {
                    Sent::Yell => ClientCommand::Social(stamp.on(SocialCommand::YellForHelp)),
                    Sent::StopCast => ClientCommand::Casting(stamp.on(CastCommand::Stop)),
                    // The plain form's own test of a self target is unread
                    // (checklist 6.490): it goes as the target is.
                    Sent::Assist => ClientCommand::Social(stamp.on(SocialCommand::Assist {
                        spawn_id: target.unwrap_or_default(),
                    })),
                    Sent::Duel { target } => {
                        ClientCommand::Duel(stamp.on(DuelCommand::Challenge { target }))
                    }
                    Sent::Decline => ClientCommand::Duel(stamp.on(DuelCommand::Decline)),
                    Sent::Looking(on) => {
                        ClientCommand::Setting(stamp.on(SettingCommand::LookForGroup { on }))
                    }
                });
            }
        }
        Err(refusal) => chat.refuse(refusal),
    }
}

/// `/assist on` and `/assist off`'s lines: the option's state after the
/// word (read R46 section 5). Which of the two is on is inferred from their
/// order (checklist 6.490).
const ATTACK_ON_ASSIST_LINES: [(u32, &str); 2] = [
    (0x33cf, "Attack on assist is on."),
    (0x33d0, "Attack on assist is off."),
];
/// The main-assist words (0x2252, 0x2253, 0x223d): the group and raid roles
/// are not decoded, so these keep this client's answer.
const MAIN_ASSIST_WORDS: [u32; 3] = [0x2252, 0x2253, 0x223d];
/// `/assist` naming the player: the line, in its colour, and nothing sent
/// (0x46ae21, read R49-8 c).
const ASSIST_SELF: (u32, &str) = (0x57b, "You cannot assist yourself.");
const ASSIST_SELF_COLOUR: u32 = 0x111;
/// This client's answer to a form it doesn't take yet.
const ASSIST_NOT_YET: &str = "This client does not take /assist that way yet.";

/// What an `/assist` with words comes to, on a client that runs R46's
/// forms (0x46ae21, read R49-8 c).
#[derive(Debug, PartialEq, Eq)]
enum AssistWords {
    /// The option word for on or off ([`crate::sharing::words`]), as
    /// `/autosplit` compares them (inferred, checklist 6.490).
    Option(bool),
    /// A main-assist word.
    MainAssist,
    /// A name: the spawn it picks, as 0x47981d picks one, if any.
    Named(Option<u16>),
}

fn assist_words(words: &str, world: &ClientWorld, messages: &Messages) -> AssistWords {
    let typed = words.split_whitespace().next().unwrap_or_default();
    if crate::sharing::names(typed, crate::sharing::words::ON, messages) {
        return AssistWords::Option(true);
    }
    if crate::sharing::names(typed, crate::sharing::words::OFF, messages) {
        return AssistWords::Option(false);
    }
    if MAIN_ASSIST_WORDS
        .into_iter()
        .filter_map(|id| messages.formatted(id, &[]))
        .any(|main| main.eq_ignore_ascii_case(typed))
    {
        return AssistWords::MainAssist;
    }
    AssistWords::Named(crate::emotes::named_spawn(world, typed))
}

/// Answers an `/assist` with words the chat noted. On a client that runs
/// R46's forms (read R49-8 c):
/// - the option words set Attack On Assist and say its state;
/// - a main-assist word keeps this client's answer;
/// - any other word names a spawn by 0x47981d's prefix lookup, and the
///   assist goes for it without changing the target; no match is silent,
///   and the player's own name says 0x57b and sends nothing.
///
/// The program's token expansion of the word (0x492f68) is not modelled
/// (checklist 6.490). Elsewhere, the word names a player in the zone, as
/// this client took it before.
pub(super) fn assist_named(
    (mut chat, mut asks): (ResMut<ChatState>, ResMut<Asks>),
    online: Res<super::online::OnlineState>,
    outbox: ResMut<Outbox>,
    messages: Option<Res<Messages>>,
    (settings, options): (
        Option<Res<crate::ViewerSettings>>,
        Option<ResMut<crate::options::OptionsState>>,
    ),
) {
    let Some(Assist(words)) = asks.take() else {
        return;
    };
    let empty = Messages::default();
    let messages = messages.as_deref().unwrap_or(&empty);
    let world = online.world();
    let client = settings.map_or_else(Default::default, |settings| settings.0.installed_client);
    let assist = |spawn_id| {
        let _ = outbox.post(world, |stamp| {
            ClientCommand::Social(stamp.on(SocialCommand::Assist { spawn_id }))
        });
    };
    if !client.runs_r46_forms() {
        match crate::game_commands::assisted(&words, &online) {
            Ok(spawn_id) => assist(spawn_id),
            Err(refusal) => chat.refuse(Said::own(refusal)),
        }
        return;
    }
    match assist_words(&words, world, messages) {
        AssistWords::Option(on) => {
            if let Some(mut options) = options {
                options.options.attack_on_assist = on;
            }
            let (id, ours) = ATTACK_ON_ASSIST_LINES[usize::from(!on)];
            chat.history
                .push(super::chat::system_line(messages.said_text(id, ours)));
        }
        AssistWords::MainAssist => chat.refuse(Said::own(ASSIST_NOT_YET)),
        AssistWords::Named(_) if !outbox::offered(world, Capability::Assisting) => {
            chat.refuse(Said::own(outbox::UNAVAILABLE));
        }
        AssistWords::Named(Some(spawn_id))
            if world
                .player()
                .is_some_and(|player| player.spawn_id == spawn_id) =>
        {
            let (id, ours) = ASSIST_SELF;
            chat.history.push(super::chat::system_line(
                messages.said_text(id, ours).typed(ASSIST_SELF_COLOUR),
            ));
        }
        AssistWords::Named(Some(spawn_id)) => assist(spawn_id),
        AssistWords::Named(None) => (),
    }
}

ask!(Asked, Replaces, SessionEnds, AnyWorld);

/// `/yell`, `/stopcast`, a plain `/assist`, `/duel`, `/decline` and `/lfg`.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    let asked = Asked::typed(line.text)?;
    Some(line.ask(asked))
}

/// An `/assist` with words after it, waiting for [`assist_named`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Assist(pub(crate) String);
ask!(Assist, Replaces, SessionEnds, AnyWorld);

/// `/assist` with words after it.
pub(crate) fn assist_line(line: &mut Line) -> Option<Handled> {
    let words = line.words("assist")?.trim();
    (!words.is_empty()).then(|| line.ask(Assist(words.to_owned())))
}

/// Registers the answers to `/yell`, `/stopcast`, `/duel` and `/assist`, plain
/// or with a name.
pub(crate) struct SlashPlugin;

impl Plugin for SlashPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (answers, assist_named).in_set(crate::Slot::Answers));
    }
}

#[cfg(test)]
mod tests;
