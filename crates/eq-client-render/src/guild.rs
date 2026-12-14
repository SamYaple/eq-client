//! The player's guild in the chat and the confirmation dialog, as the
//! Titanium client has it (program read R11): an invitation asks on the
//! dialog or is answered at once, and the guild's slash commands check
//! what the official client checks before they send.
//!
//! An invitation to a player in no guild, or to a higher rank in their own,
//! asks Yes or No; Yes takes the rank offered and No declines. Answered at
//! once and only said in the chat: an offer from another guild while the
//! player is in one, and any offer while another invitation is asked about.
//! An offer of the rank held is answered without a word, and of a member's
//! rank to one above it with a line. The official client's dialog closes by
//! itself after ten seconds; what it answers then is not read, so this one
//! withdraws the question and sends nothing (recording checklist 6.412).
//! Receive Guild Invites off declines offers from another guild. An
//! invitation that arrives while the dialog asks something of this
//! client's own is answered as busy, the answer the official client gives
//! while its own invitation dialog is open; what it does then is not read
//! (6.412). `/guildremove` and `/guildleader` name a member of the list
//! the server sent, spelled as the list spells them, before they say their
//! line, the rule the session applies before it sends (6.411).
use crate::chat::{ChatState, Said, system_line};
use crate::confirm::{Asked as Dialog, Question};
use crate::contacts::abbreviates;
use crate::hud::messages::Messages;
use crate::online::OnlineState;
use crate::outbox::Outbox;
use bevy::prelude::*;
use eq_client_core::{
    ClientCommand,
    guild::InviteAnswer,
    listing::GuildRank,
    world::{ClientWorld, GuildInvitation},
};
use eq_client_core::{guild::GuildCommand, stamp::Stamp};
use std::time::{Duration, Instant};

pub(crate) mod management;
pub(crate) mod notes;
pub(crate) mod roster;

/// How long the official client's invitation dialog waits: 10000 ms from
/// 0x548460 (read R49-33 d). Its result 0x499e28 answers 5 for anything but
/// Yes, so the wait running out declines (inferred that the timeout
/// reaches it; checklist 6.633).
const DIALOG_WAIT: Duration = Duration::from_secs(10);
/// How long `/guilddelete`'s question waits: 20000 ms (0x49c472); No or
/// the wait running out sends nothing.
const DISBAND_WAIT: Duration = Duration::from_secs(20);
/// `/guilddelete`'s question to the leader, by `eqstr_us.txt` number.
pub(crate) const DISBAND_QUESTION: u32 = 0x2364;

/// The official client's lines for its guild, by `eqstr_us.txt` number.
mod lines {
    /// An invitation into a guild as a member, an officer or its leader.
    pub(super) const INVITED: [u32; 3] = [0x216, 0x217, 0x218];
    /// An invitation to an officer's or the leader's rank in the guild.
    pub(super) const PROMOTED: [u32; 2] = [0x224, 0x225];
    /// An offer of a member's rank to one who holds more.
    pub(super) const DEMOTED: u32 = 0x223;
    /// Automatically declined invitations from another guild (Titanium 0x4551dd).
    pub(super) const AUTO_DECLINED: [u32; 3] = [543, 544, 545];
    /// Not in a guild.
    pub(super) const NO_GUILD: u32 = 0x2fd2;
    /// `/getguildmotd` and `/guildmotd` outside a guild.
    pub(super) const NO_GUILD_MOTD: u32 = 0x32a6;
    /// A member may not invite.
    pub(super) const MEMBER_INVITES: u32 = 0x2fd3;
    /// Only the leader offers an officer's rank.
    pub(super) const OFFICER_OFFER: u32 = 0x2fd7;
    /// No one named and no player targeted.
    pub(super) const INVITE_WHOM: u32 = 0x2fd8;
    /// The one named is not a player in the zone.
    pub(super) const NOT_HERE: u32 = 0x2fd9;
    /// An invitation sent, to a member's or an officer's rank.
    pub(super) const INVITE_SENT: [u32; 2] = [0x2fd5, 0x2fd6];
    /// The leader cannot remove themself.
    pub(super) const LEADER_LEAVES: u32 = 0x2fdb;
    /// A member may remove only themself.
    pub(super) const MEMBER_REMOVES: u32 = 0x2fdd;
    /// No one named and no player targeted for removal.
    pub(super) const REMOVE_WHOM: u32 = 0x2fdf;
    /// Leaving the guild, and removing another.
    pub(super) const REMOVED: [u32; 2] = [0x2fdc, 0x2fde];
    /// Only the leader hands on the lead.
    pub(super) const NOT_LEADER: u32 = 0x2fe5;
    /// The lead handed on.
    pub(super) const LEADER_SENT: u32 = 0x2fe6;
    /// War declared, by the leader: the other leader and the days.
    pub(super) const WAR_SENT: u32 = 0x2ff4;
    /// Peace offered, by the leader: the other leader.
    pub(super) const PEACE_SENT: u32 = 0x2ff5;
    /// Peace asked for by anyone but the leader; nothing goes.
    pub(super) const PEACE_NOT_LEADER: u32 = 0x2ff6;
    /// `/guilddelete` by anyone but the leader; nothing is asked.
    pub(super) const DISBAND_NOT_LEADER: u32 = 0x2363;
    /// Said as the disband goes, by the program itself.
    pub(super) const DISBANDED: u32 = 0x2365;
}

/// The invitation the dialog asks about, since when, and its words.
#[derive(Resource, Default)]
pub(crate) struct Invitations {
    asking: Option<(GuildInvitation, Instant, Said)>,
}

impl Invitations {
    /// What the dialog asks.
    pub(crate) fn question(&self) -> String {
        self.asking
            .as_ref()
            .map(|(_, _, said)| said.words.text.clone())
            .unwrap_or_default()
    }
}

/// A rank's number as the official client compares ranks.
const fn rank_number(rank: GuildRank) -> u32 {
    match rank {
        GuildRank::Member => 0,
        GuildRank::Officer => 1,
        GuildRank::Leader => 2,
        GuildRank::Other(value) => value,
    }
}

/// What to do with an invitation as it comes.
#[derive(Debug, PartialEq, Eq)]
enum Handling {
    /// Ask on the dialog, in these words.
    Ask(Said),
    /// Answer at once, saying this first where there is a line.
    Answer(InviteAnswer, Option<Said>),
}

/// How the official client handles an invitation (R11, R49-33 d; 0x455134).
fn handling(
    invitation: &GuildInvitation,
    world: &ClientWorld,
    (busy, receive): (bool, bool),
    messages: &Messages,
) -> Handling {
    let listing = world.player().map(|player| player.listing);
    let guild = listing.and_then(|listing| listing.guild);
    let held = listing
        .and_then(|listing| listing.guild_rank)
        .map_or(0, rank_number);
    let offered = rank_number(invitation.rank);
    let inviter = invitation.inviter.clone();
    if guild == Some(invitation.guild_id) {
        return match offered.cmp(&held) {
            std::cmp::Ordering::Equal => Handling::Answer(InviteAnswer::AlreadyHeld, None),
            // A lower rank is taken at once, with no dialog: the answer is
            // the rank offered. Only a member's rank has a line (R49-33 d).
            std::cmp::Ordering::Less => Handling::Answer(
                InviteAnswer::Accept,
                (offered == 0).then(|| {
                    messages.said_or(
                        lines::DEMOTED,
                        std::slice::from_ref(&inviter),
                        &format!("{inviter} makes you a member of your guild."),
                    )
                }),
            ),
            std::cmp::Ordering::Greater => {
                let id = lines::PROMOTED[usize::from(offered >= 2)];
                Handling::Ask(messages.said_or(
                    id,
                    std::slice::from_ref(&inviter),
                    &format!("{inviter} offers you a higher rank in your guild. Accept?"),
                ))
            }
        };
    }
    let name = world
        .guild_name(invitation.guild_id)
        .map_or_else(|| "their guild".to_owned(), str::to_owned);
    let rank = usize::try_from(offered.min(2)).unwrap_or(0);
    if !receive {
        return Handling::Answer(
            InviteAnswer::Decline,
            Some(messages.said_or(
                lines::AUTO_DECLINED[rank],
                &[inviter.clone(), name.clone()],
                &format!("You automatically declined {inviter}'s invitation to join {name}."),
            )),
        );
    }
    let id = lines::INVITED[rank];
    let said = messages.said_or(
        id,
        &[inviter.clone(), name.clone()],
        &format!("{inviter} invites you to join {name}. Accept?"),
    );
    if busy {
        Handling::Answer(InviteAnswer::Busy, Some(said))
    } else if guild.is_some() {
        Handling::Answer(InviteAnswer::InAnotherGuild, Some(said))
    } else {
        Handling::Ask(said)
    }
}

/// Sends an answer to an invitation; the outbox says a refusal itself.
fn send(online: &OnlineState, outbox: &Outbox, inviter: &str, answer: InviteAnswer) {
    let _ = outbox.post(online.world(), |stamp| {
        ClientCommand::Guild(stamp.on(GuildCommand::AnswerInvite {
            inviter: inviter.to_owned(),
            answer,
        }))
    });
}

/// Asks about each guild invitation as it comes, or answers it at once,
/// and sends the dialog's answer.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn invitations(
    (mut online, outbox): (ResMut<OnlineState>, ResMut<Outbox>),
    (mut dialog, mut pending): (ResMut<Dialog>, ResMut<Invitations>),
    mut chat: ResMut<ChatState>,
    messages: Option<Res<Messages>>,
    options: Option<Res<crate::options::OptionsState>>,
    real: crate::real_clock::RealClock,
) {
    let empty = Messages::default();
    let messages = messages.as_deref().unwrap_or(&empty);
    if let Some((invitation, since, _)) = &pending.asking {
        if let Some(yes) = dialog.answer(Question::GuildInvite) {
            let answer = if yes {
                InviteAnswer::Accept
            } else {
                InviteAnswer::Decline
            };
            send(&online, &outbox, &invitation.inviter, answer);
            pending.asking = None;
        } else if real.now().saturating_duration_since(*since) >= DIALOG_WAIT {
            // The wait running out answers as No does ([`DIALOG_WAIT`]).
            if dialog.question() == Some(Question::GuildInvite) {
                dialog.withdraw();
            }
            send(&online, &outbox, &invitation.inviter, InviteAnswer::Decline);
            pending.asking = None;
        }
    }
    while let Some(invitation) = online.take_guild_invitation() {
        let world = online.world();
        let receive = options.as_ref().is_none_or(|options| {
            let playing = crate::profile_files::playing(world);
            options.of(playing.as_ref()).receive_guild_invites
        });
        let busy = pending.asking.is_some();
        match handling(&invitation, online.world(), (busy, receive), messages) {
            Handling::Ask(said) => {
                if dialog.ask(Question::GuildInvite) {
                    pending.asking = Some((invitation, real.now(), said));
                } else {
                    // The dialog asks something of the client's own: busy,
                    // as while another invitation is asked about (6.412).
                    chat.history.push(system_line(said));
                    send(&online, &outbox, &invitation.inviter, InviteAnswer::Busy);
                }
            }
            Handling::Answer(answer, said) => {
                if let Some(said) = said {
                    chat.history.push(system_line(said));
                }
                send(&online, &outbox, &invitation.inviter, answer);
            }
        }
    }
}

/// A guild slash command the chat runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    /// `/guildinvite [Name] [o]`.
    Invite(String),
    /// `/guildremove [Name]`.
    Remove(String),
    /// `/guildmotd [text]`.
    SetMotd(String),
    /// `/guildleader [Name]`.
    Leader(String),
    /// `/getguildmotd`.
    GetMotd,
    /// `/guildwar [Name] [days]`.
    War(String),
    /// `/guildpeace [Name]`.
    Peace(String),
    /// `/guilddelete`.
    Disband,
}

impl Command {
    /// The guild command a typed line is, by the official parser's prefix
    /// rule; None for any other line.
    pub(crate) fn typed(input: &str) -> Option<Self> {
        let command = input.strip_prefix('/')?.trim();
        let (name, words) = command
            .split_once(char::is_whitespace)
            .unwrap_or((command, ""));
        let words = words.trim().to_owned();
        if abbreviates(name, "guildinvite", 6) {
            Some(Self::Invite(words))
        } else if abbreviates(name, "guildremove", 6) {
            Some(Self::Remove(words))
        } else if abbreviates(name, "guildmotd", 6) {
            Some(Self::SetMotd(words))
        } else if abbreviates(name, "guildleader", 6) {
            Some(Self::Leader(words))
        } else if abbreviates(name, "getguildmotd", 3) {
            Some(Self::GetMotd)
        } else if abbreviates(name, "guildwar", 6) {
            Some(Self::War(words))
        } else if abbreviates(name, "guildpeace", 6) {
            Some(Self::Peace(words))
        } else if name.eq_ignore_ascii_case("guilddelete") {
            // Only the whole word: the program's shortest form for it is
            // unread, and "guildd" is no command of its.
            Some(Self::Disband)
        } else {
            None
        }
    }
}

/// The player targeted, other than the player themself.
fn targeted_other(world: &ClientWorld) -> Option<String> {
    let id = world.target().selected?;
    if world.is_player(id) {
        return None;
    }
    world
        .spawn(id)
        .filter(|spawn| spawn.state.kind == eq_client_core::SpawnKind::Player)
        .map(|spawn| spawn.state.name.clone())
}

/// The guild member a command names, spelled as the server's list spells
/// them: the rule the session applies before it sends (recording checklist
/// 6.411), so the line said on sending never contradicts its refusal.
fn listed_member(world: &ClientWorld, name: &str) -> Result<String, Said> {
    let Some(members) = world.guild_members() else {
        return Err(Said::own("Wait for your guild's member list."));
    };
    members
        .iter()
        .find(|member| member.name.eq_ignore_ascii_case(name))
        .map(|member| member.name.clone())
        .ok_or_else(|| Said::own("No member of your guild has that name."))
}

/// What a guild command sends, and the line said when it goes; or the line
/// that refuses it. None in the second place says nothing.
fn command(
    command: &Command,
    world: &ClientWorld,
    messages: &Messages,
) -> Result<(ClientCommand, Option<Said>), Option<Said>> {
    let player = world
        .player()
        .ok_or_else(|| Some(Said::own("Enter the world first")))?;
    let session_id = world.session_id().unwrap_or_default();
    let refused = |id, fallback: &str| Err(Some(messages.said_text(id, fallback)));
    let guild = player.listing.guild;
    let rank = player.listing.guild_rank.map_or(0, rank_number);
    let own = player.name.clone();
    if guild.is_none() {
        return match command {
            Command::GetMotd | Command::SetMotd(_) => {
                refused(lines::NO_GUILD_MOTD, "You are not in a guild.")
            }
            _ => refused(lines::NO_GUILD, "You are not in a guild."),
        };
    }
    Ok(match command {
        Command::GetMotd => (
            ClientCommand::Guild(Stamp::now(session_id).on(GuildCommand::RequestMotd)),
            None,
        ),
        Command::SetMotd(motd) => (
            ClientCommand::Guild(
                Stamp::now(session_id).on(GuildCommand::SetMotd { motd: motd.clone() }),
            ),
            None,
        ),
        Command::Invite(words) => return invite(words, world, messages, (session_id, rank, &own)),
        Command::War(words) | Command::Peace(words) => {
            return war_or_peace(command, words, world, messages, (session_id, rank));
        }
        // Asked on the dialog first ([`disband`]).
        Command::Disband => return Err(None),
        Command::Remove(words) => {
            let name = match words.split_whitespace().next() {
                Some(name) => name.to_owned(),
                None => targeted_other(world).ok_or_else(|| {
                    Some(messages.said_text(lines::REMOVE_WHOM, "Name or target a member."))
                })?,
            };
            // The program compares the player's own name case-sensitively.
            let leaving = name == own;
            if leaving && rank >= 2 {
                return refused(lines::LEADER_LEAVES, "The leader cannot leave the guild.");
            }
            if !leaving && rank == 0 {
                return refused(lines::MEMBER_REMOVES, "Members cannot remove others.");
            }
            let name = if leaving {
                name
            } else {
                listed_member(world, &name).map_err(Some)?
            };
            let said = messages.said_or(
                lines::REMOVED[usize::from(!leaving)],
                std::slice::from_ref(&name),
                &if leaving {
                    "You leave your guild.".to_owned()
                } else {
                    format!("You remove {name} from your guild.")
                },
            );
            (
                ClientCommand::Guild(Stamp::now(session_id).on(GuildCommand::Remove { name })),
                Some(said),
            )
        }
        Command::Leader(words) => {
            if rank < 2 {
                return refused(lines::NOT_LEADER, "Only the leader can hand on the lead.");
            }
            let name = words
                .split_whitespace()
                .next()
                .map(str::to_owned)
                .or_else(|| targeted_other(world))
                .ok_or_else(|| Some(Said::own("Name or target a member.")))?;
            let name = listed_member(world, &name).map_err(Some)?;
            let said = messages.said_or(
                lines::LEADER_SENT,
                std::slice::from_ref(&name),
                &format!("You make {name} the leader of your guild."),
            );
            (
                ClientCommand::Guild(Stamp::now(session_id).on(GuildCommand::MakeLeader { name })),
                Some(said),
            )
        }
    })
}

/// The most days a war is declared for, and the days for none, or for a
/// count outside 1 to it (0x49db44).
const WAR_DAYS: u32 = 14;

/// `/guildwar` and `/guildpeace`, after the guild check (0x49db44,
/// 0x49dc19): the other guild's leader named or targeted. A war goes at any
/// rank and only the leader hears its line; peace goes only from the leader.
fn war_or_peace(
    asked: &Command,
    words: &str,
    world: &ClientWorld,
    messages: &Messages,
    (session_id, rank): (u64, u32),
) -> Result<(ClientCommand, Option<Said>), Option<Said>> {
    let war = matches!(asked, Command::War(_));
    if !war && rank < 2 {
        return Err(Some(messages.said_text(
            lines::PEACE_NOT_LEADER,
            "Only your guild's leader can offer peace.",
        )));
    }
    let mut words = words.split_whitespace();
    let name = words
        .next()
        .map(str::to_owned)
        .or_else(|| targeted_other(world))
        .ok_or_else(|| Some(Said::own("Name or target the other guild's leader.")))?;
    if !war {
        let said = messages.said_or(
            lines::PEACE_SENT,
            std::slice::from_ref(&name),
            &format!("You offer peace to the guild of {name}."),
        );
        return Ok((
            ClientCommand::Guild(Stamp::now(session_id).on(GuildCommand::MakePeace { name })),
            Some(said),
        ));
    }
    let days = words
        .next()
        .and_then(|days| days.parse::<i64>().ok())
        .and_then(|days| u32::try_from(days).ok())
        .filter(|days| (1..=WAR_DAYS).contains(days))
        .unwrap_or(WAR_DAYS);
    let said = (rank >= 2).then(|| {
        messages.said_or(
            lines::WAR_SENT,
            &[name.clone(), days.to_string()],
            &format!("You declare war on the guild of {name} for {days} days."),
        )
    });
    Ok((
        ClientCommand::Guild(Stamp::now(session_id).on(GuildCommand::DeclareWar { name, days })),
        said,
    ))
}

/// `/guildinvite`, after the guild check: what it sends and says, or the
/// line that refuses it (R11, 0x49bf15).
fn invite(
    words: &str,
    world: &ClientWorld,
    messages: &Messages,
    (session_id, rank, own): (u64, u32, &str),
) -> Result<(ClientCommand, Option<Said>), Option<Said>> {
    if rank == 0 {
        return Err(Some(
            messages.said_text(lines::MEMBER_INVITES, "Members cannot invite."),
        ));
    }
    let mut words = words.split_whitespace();
    let first = words.next();
    let (named, officer) = match first {
        None => (None, false),
        Some(flag) if flag == "o" || flag == "l" => (None, flag == "o"),
        Some(name) => (Some(name.to_owned()), words.next() == Some("o")),
    };
    let name = match named {
        Some(name) => name,
        None => targeted_other(world).ok_or_else(|| {
            Some(messages.said_text(lines::INVITE_WHOM, "Name or target a player."))
        })?,
    };
    if name.eq_ignore_ascii_case(own) {
        return Err(None);
    }
    if officer && rank < 2 {
        return Err(Some(messages.said_text(
            lines::OFFICER_OFFER,
            "Only the leader offers an officer's rank.",
        )));
    }
    if !world.player_in_zone(&name) {
        return Err(Some(
            messages.said_text(lines::NOT_HERE, "That player is not here."),
        ));
    }
    let said = messages.said_or(
        lines::INVITE_SENT[usize::from(officer)],
        std::slice::from_ref(&name),
        &format!("You invite {name} into your guild."),
    );
    Ok((
        ClientCommand::Guild(Stamp::now(session_id).on(GuildCommand::Invite { name, officer })),
        Some(said),
    ))
}

/// `/guilddelete`'s question while it waits: the admission it was asked
/// in, and since when.
#[derive(Resource, Default)]
pub(crate) struct Disbanding {
    asking: Option<(u64, Instant)>,
}

/// `/guilddelete` as the program runs it (0x49c472, Yes 0x499a49): anyone
/// but the guild's leader hears 9059 and nothing is asked; the leader is
/// asked 9060 for 20 seconds, and Yes sends the disband and says 9061 at
/// once, before the server answers. No, the wait running out or the
/// admission ending sends nothing.
fn disband(
    (online, outbox, chat): (&OnlineState, &Outbox, &mut ChatState),
    (dialog, pending): (&mut Dialog, &mut Disbanding),
    messages: &Messages,
    (asked, now): (bool, Instant),
) {
    let world = online.world();
    if let Some((session_id, since)) = pending.asking {
        // The wait is checked first, so a Yes given on the frame it runs out
        // comes too late, like one given after.
        if now.saturating_duration_since(since) >= DISBAND_WAIT
            || world.session_id() != Some(session_id)
        {
            dialog.answer(Question::GuildDisband);
            if dialog.question() == Some(Question::GuildDisband) {
                dialog.withdraw();
            }
            pending.asking = None;
        } else if let Some(yes) = dialog.answer(Question::GuildDisband) {
            pending.asking = None;
            if yes
                && outbox
                    .send(
                        world,
                        ClientCommand::Guild(Stamp::now(session_id).on(GuildCommand::Disband)),
                    )
                    .is_ok()
            {
                chat.history.push(system_line(messages.said_text(
                    lines::DISBANDED,
                    "Your guild has been disbanded!  All members will be removed.",
                )));
            }
        }
    }
    if !asked {
        return;
    }
    let Some(player) = world.player() else {
        chat.history
            .push(system_line(Said::own("Enter the world first")));
        return;
    };
    if player.listing.guild_rank.map_or(0, rank_number) < 2 {
        chat.history.push(system_line(messages.said_text(
            lines::DISBAND_NOT_LEADER,
            "Only your guild's leader can disband it.",
        )));
        return;
    }
    if pending.asking.is_some() {
        return;
    }
    if dialog.ask(Question::GuildDisband) {
        pending.asking = Some((world.session_id().unwrap_or_default(), now));
    } else {
        chat.history.push(system_line(Said::own(
            "Answer the question that is open first.",
        )));
    }
}

/// Runs the guild commands the chat noted.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn commands(
    online: Res<OnlineState>,
    outbox: ResMut<Outbox>,
    mut chat: ResMut<ChatState>,
    messages: Option<Res<Messages>>,
    (mut dialog, mut disbanding): (ResMut<Dialog>, ResMut<Disbanding>),
    real: crate::real_clock::RealClock,
) {
    let empty = Messages::default();
    let messages = messages.as_deref().unwrap_or(&empty);
    let asked = chat.guild_asked.take();
    disband(
        (&online, &outbox, &mut chat),
        (&mut dialog, &mut disbanding),
        messages,
        (asked == Some(Command::Disband), real.now()),
    );
    let Some(asked) = asked else {
        return;
    };
    match command(&asked, online.world(), messages) {
        Ok((command, said)) => {
            if outbox.send(online.world(), command).is_ok()
                && let Some(said) = said
            {
                chat.history.push(system_line(said));
            }
        }
        Err(Some(said)) => chat.history.push(system_line(said)),
        Err(None) => (),
    }
}

/// The guild's state, without its systems.
pub(crate) fn state(app: &mut App) {
    app.init_resource::<Invitations>()
        .init_resource::<Disbanding>()
        .init_resource::<management::State>()
        .init_resource::<notes::State>();
}

/// Registers the guild: invitations, the chat's guild commands, and the roster
/// window with its management buttons.
pub(crate) struct GuildPlugin;

impl Plugin for GuildPlugin {
    fn build(&self, app: &mut App) {
        state(app);
        app.add_systems(
            Update,
            (
                (
                    invitations,
                    commands,
                    (management::input, notes::update).chain(),
                )
                    .in_set(crate::Slot::Answers),
                roster::window.in_set(crate::Slot::Frames),
                (roster::fill, management::present, notes::present).in_set(crate::Slot::Fill),
            ),
        );
    }
}

#[cfg(test)]
#[path = "guild/disband_tests.rs"]
mod disband_tests;

/// How the guild window binds its skin: the member list.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    /// Retain the authored frame and list while offering only received
    /// roster fields: unimplemented management widgets and sample labels
    /// are omitted.
    fn adapt(&self, screen: &mut eq_client_assets::sidl::Screen) -> bool {
        roster::adapt(screen)
    }

    fn frame_extras(
        &self,
        window: &mut ChildSpawnerCommands<'_>,
        _frame: Entity,
        screen: &eq_client_assets::sidl::Screen,
    ) {
        roster::labels(window, screen.area.width, screen.area.height);
    }

    fn list(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Listing> {
        (id == "MemberList").then_some(crate::skinned::Listing::Guild)
    }
}

#[cfg(test)]
mod tests {
    use super::{command as command_for, *};
    use eq_client_core::stamp::Stamped;

    #[test]
    fn guild_commands_follow_the_official_prefix_rule() {
        assert_eq!(
            Command::typed("/guildi Friend o"),
            Some(Command::Invite("Friend o".into()))
        );
        assert_eq!(
            Command::typed("/guildr"),
            Some(Command::Remove(String::new()))
        );
        assert_eq!(
            Command::typed("/guildmotd Raid at 8"),
            Some(Command::SetMotd("Raid at 8".into()))
        );
        assert_eq!(
            Command::typed("/guildl Second"),
            Some(Command::Leader("Second".into()))
        );
        assert_eq!(Command::typed("/get"), Some(Command::GetMotd));
        for other in [
            "/guild hello",
            "/guildd",
            "/guild",
            "/guildsay hi",
            "/ge",
            "/gu hi",
        ] {
            assert_eq!(Command::typed(other), None, "{other}");
        }
    }

    #[test]
    fn invitations_ask_or_answer_as_the_official_client_does() {
        let messages = Messages::default();
        let world = ClientWorld::default();
        let invitation = |rank| GuildInvitation {
            inviter: "Inviter".into(),
            guild_id: 3,
            rank,
        };
        // No player yet: the player is in no guild, so the dialog asks.
        assert!(matches!(
            handling(
                &invitation(GuildRank::Member),
                &world,
                (false, true),
                &messages
            ),
            Handling::Ask(_)
        ));
        assert!(matches!(
            handling(
                &invitation(GuildRank::Member),
                &world,
                (true, true),
                &messages
            ),
            Handling::Answer(InviteAnswer::Busy, Some(_))
        ));
        for rank in [GuildRank::Member, GuildRank::Officer, GuildRank::Leader] {
            assert!(matches!(
                handling(&invitation(rank), &world, (false, false), &messages),
                Handling::Answer(InviteAnswer::Decline, Some(_))
            ));
        }
        assert_eq!(rank_number(GuildRank::Leader), 2);
        assert_eq!(InviteAnswer::AlreadyHeld.wire(GuildRank::Officer), 11);
    }

    #[test]
    fn a_lower_rank_in_your_own_guild_is_taken_at_once_and_only_a_members_says_so() {
        // Read R49-33 d: the answer is the rank offered, with no dialog.
        use crate::online::testing;
        let messages = Messages::default();
        let mut online = OnlineState::new(true);
        let mut player = testing::player(7);
        player.listing.guild = Some(3);
        player.listing.guild_rank = Some(GuildRank::Leader);
        testing::admit(&mut online, 1, player);
        let offer = |rank| GuildInvitation {
            inviter: "Inviter".into(),
            guild_id: 3,
            rank,
        };
        assert_eq!(
            handling(
                &offer(GuildRank::Officer),
                online.world(),
                (false, true),
                &messages
            ),
            Handling::Answer(InviteAnswer::Accept, None)
        );
        assert_eq!(
            handling(
                &offer(GuildRank::Officer),
                online.world(),
                (false, false),
                &messages
            ),
            Handling::Answer(InviteAnswer::Accept, None)
        );
        assert_eq!(InviteAnswer::Accept.wire(GuildRank::Officer), 1);
        assert!(matches!(
            handling(
                &offer(GuildRank::Member),
                online.world(),
                (false, true),
                &messages
            ),
            Handling::Answer(InviteAnswer::Accept, Some(_))
        ));
        assert_eq!(
            handling(
                &offer(GuildRank::Leader),
                online.world(),
                (false, true),
                &messages
            ),
            Handling::Answer(InviteAnswer::AlreadyHeld, None)
        );
    }

    #[test]
    fn an_invitation_left_unanswered_declines_when_the_dialog_gives_up() {
        use crate::online::testing;
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        let mut app = App::new();
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        app.insert_resource(online)
            .insert_resource(Outbox::new(Some(tx)))
            .init_resource::<Dialog>()
            .init_resource::<ChatState>()
            .insert_resource(Invitations {
                asking: Some((
                    GuildInvitation {
                        inviter: "Inviter".into(),
                        guild_id: 3,
                        rank: GuildRank::Member,
                    },
                    Instant::now().checked_sub(DIALOG_WAIT).unwrap(),
                    Said::own("asked"),
                )),
            })
            .add_systems(Update, invitations);
        app.update();
        let sent: Vec<_> = rx.try_iter().collect();
        assert!(
            matches!(
                sent.as_slice(),
                [ClientCommand::Guild(Stamped {
                    command: GuildCommand::AnswerInvite {
                        answer: InviteAnswer::Decline,
                        ..
                    },
                    ..
                })]
            ),
            "{sent:?}"
        );
        assert!(app.world().resource::<Invitations>().asking.is_none());
        app.update();
        assert!(rx.try_recv().is_err(), "once only");
    }

    #[test]
    fn war_goes_at_any_rank_with_its_days_and_peace_only_from_the_leader() {
        use crate::online::testing;
        let messages = Messages::default();
        assert_eq!(
            Command::typed("/guildw Other 3"),
            Some(Command::War("Other 3".into()))
        );
        assert_eq!(
            Command::typed("/guildpeace Other"),
            Some(Command::Peace("Other".into()))
        );
        let admitted = |rank| {
            let mut online = OnlineState::new(true);
            let mut player = testing::player(7);
            player.listing.guild = Some(3);
            player.listing.guild_rank = Some(rank);
            testing::admit(&mut online, 1, player);
            online
        };
        let war = |online: &OnlineState, words: &str| {
            let (sent, said) =
                command_for(&Command::War(words.into()), online.world(), &messages).unwrap();
            let ClientCommand::Guild(Stamped {
                command: GuildCommand::DeclareWar { name, days },
                ..
            }) = sent
            else {
                panic!("expected a war: {sent:?}");
            };
            (name, days, said.is_some())
        };
        // A member's war goes, silently; 0, past 14 or none sends 14.
        let member = admitted(GuildRank::Member);
        assert_eq!(war(&member, "Other 3"), ("Other".into(), 3, false));
        for words in ["Other", "Other 0", "Other 15", "Other -2", "Other soon"] {
            assert_eq!(war(&member, words).1, WAR_DAYS, "{words}");
        }
        assert_eq!(
            command_for(&Command::War(String::new()), member.world(), &messages).unwrap_err(),
            Some(Said::own("Name or target the other guild's leader."))
        );
        // Peace from anyone but the leader prints its line and sends nothing.
        assert_eq!(
            command_for(&Command::Peace("Other".into()), member.world(), &messages).unwrap_err(),
            Some(Said::own("Only your guild's leader can offer peace."))
        );
        let leader = admitted(GuildRank::Leader);
        assert_eq!(war(&leader, "Other 7"), ("Other".into(), 7, true));
        let (sent, said) =
            command_for(&Command::Peace("Other".into()), leader.world(), &messages).unwrap();
        assert!(matches!(
            sent,
            ClientCommand::Guild(Stamped {
                command: GuildCommand::MakePeace { ref name },
                ..
            }) if name == "Other"
        ));
        assert!(said.is_some());
    }

    #[test]
    fn removal_and_the_lead_name_members_as_the_list_spells_them() {
        use crate::online::testing;
        use eq_client_core::WorldEvent;
        use eq_client_core::guild::{GuildMember, GuildTribute, GuildUpdate};
        let messages = Messages::default();
        let mut online = OnlineState::new(true);
        let mut player = testing::player(7);
        player.listing.guild = Some(3);
        player.listing.guild_rank = Some(GuildRank::Leader);
        testing::admit(&mut online, 1, player);
        let refusal = |command: &Command, online: &OnlineState| {
            command_for(command, online.world(), &messages)
                .unwrap_err()
                .expect("a line refuses it")
        };
        let remove = Command::Remove("member".into());
        // Before the list came, the name cannot be checked.
        assert_eq!(
            refusal(&remove, &online),
            Said::own("Wait for your guild's member list.")
        );
        let member = GuildMember {
            name: "Member".into(),
            level: 5,
            class: 1,
            rank: GuildRank::Member,
            banker: false,
            alt: false,
            last_on: 0,
            tribute: GuildTribute {
                on: false,
                total: 0,
                last: 0,
            },
            note: String::new(),
            zone_id: None,
        };
        testing::news(
            &mut online,
            [WorldEvent::Guild(GuildUpdate::Members(vec![member]))],
        );
        // Named as typed, sent as the list spells it, with its line.
        let (sent, said) = command_for(&remove, online.world(), &messages).unwrap();
        assert!(
            matches!(&sent, ClientCommand::Guild(Stamped { command: GuildCommand::Remove { name, .. }, .. }) if name == "Member"),
            "{sent:?}"
        );
        assert!(said.is_some());
        assert_eq!(
            refusal(&Command::Remove("Nobody".into()), &online),
            Said::own("No member of your guild has that name.")
        );
        // The lead needs a name or a target, and then a listed member.
        assert_eq!(
            refusal(&Command::Leader(String::new()), &online),
            Said::own("Name or target a member.")
        );
        let (sent, _) =
            command_for(&Command::Leader("MEMBER".into()), online.world(), &messages).unwrap();
        assert!(
            matches!(&sent, ClientCommand::Guild(Stamped { command: GuildCommand::MakeLeader { name, .. }, .. }) if name == "Member"),
            "{sent:?}"
        );
    }
}
