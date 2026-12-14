//! Tabbed chat, with mobile palette colors and independent scroll positions.
use super::targeted::{Targeted, targeted};
use crate::{
    online::OnlineState,
    profile_files::CharacterProfile,
    theme::{self, Size},
    windows::WindowId,
};
use bevy::{
    input::keyboard::{Key, KeyboardInput},
    prelude::*,
    window::PrimaryWindow,
};
use eq_client_core::CastCommand;
use eq_client_core::LeaveCommand;
use eq_client_core::PostureCommand;
use eq_client_core::corpses::CorpseCommand;
use eq_client_core::listing::ListingCommand;
use eq_client_core::pets::PetRequest;
use eq_client_core::socials::SocialCommand;
use eq_client_core::who::WhoCommand;
use eq_client_core::{
    Capability, ClientCommand, GameDialect, ItemLink, OutboundChat,
    chat::{Arrival, ChannelName, ChatHistory, ChatLine, ChatTab, Message, Source, channel_rgb},
    qol::{Fix, Settings},
    raid::RaidCommand,
};
use eq_client_core::{abilities::SkillCommand, stamp::Stamped};
use eq_client_core::{group::GroupCommand, stamp::Stamp};
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

mod draft;
mod drag;
mod groups;
#[cfg(test)]
mod input_tests;
pub(super) mod links;
pub(crate) mod loot_links;
mod palette;
mod paste;
mod recall;

pub(super) use drag::{TabDrag, drag_tabs, paint as paint_drag};
pub(crate) use groups::Groups;

/// Words the client says in the chat, and whose they are: the official
/// client's, read from its string table, or this client's own, which the
/// official client's log never takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Said {
    pub words: eq_client_core::chat::RichText,
    pub source: Source,
    /// The message type the official client gives this line, by which the
    /// chat colours it, where a read names one for the line itself.
    pub message_type: Option<u32>,
}

impl Said {
    /// The official client's words.
    pub(crate) fn official(text: impl Into<String>) -> Self {
        Self {
            words: text.into().into(),
            source: Source::Official,
            message_type: None,
        }
    }

    /// This client's own words.
    pub(crate) fn own(text: impl Into<String>) -> Self {
        Self {
            words: text.into().into(),
            source: Source::Client,
            message_type: None,
        }
    }

    /// The same words, in the colour of message type `kind`.
    pub(crate) const fn typed(mut self, kind: u32) -> Self {
        self.message_type = Some(kind);
        self
    }
}

/// Words with nothing said of whose they are are this client's own.
impl From<String> for Said {
    fn from(text: String) -> Self {
        Self::own(text)
    }
}

impl From<&str> for Said {
    fn from(text: &str) -> Self {
        Self::own(text)
    }
}

/// A `/filter` asking for the Filters page ([`ChatState::filter_page`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FilterPage;

/// Whether a typed line is the named command, with any words after it.
fn typed_command(input: &str, command: &str) -> bool {
    input
        .split_whitespace()
        .next()
        .is_some_and(|name| name.eq_ignore_ascii_case(command))
}

/// A locally produced line in the System channel.
pub(super) fn system_line(said: impl Into<Said>) -> ChatLine {
    let Said {
        words,
        source,
        message_type,
    } = said.into();
    ChatLine {
        channel: ChannelName::System,
        message_type,
        sender: None,
        target: None,
        message: Message {
            message: None,
            message_hex: None,
            text: words.text,
            item_links: words.item_links,
        },
        source,
        tongue: None,
    }
}

#[derive(Clone, Copy)]
struct TabView {
    offset: f32,
    follow: bool,
    seen: u64,
    /// The newest line `/clearchat` cleared from this tab's view: it shows
    /// only later lines. The history keeps every line for scripts and the
    /// log.
    cleared: u64,
}
fn tell_peer(line: &ChatLine) -> Option<&str> {
    match line.channel {
        ChannelName::Tell => line.sender.as_deref(),
        ChannelName::TellEcho => line.target.as_deref(),
        _ => None,
    }
}

impl ChatState {
    fn editor_line(&self, text: &str) -> String {
        match self.groups.conversation(self.groups.owner()) {
            Some((peer, _)) if !text.trim_start().starts_with('/') && !text.trim().is_empty() => {
                format!("/tell {peer} {text}")
            }
            _ => text.to_owned(),
        }
    }

    fn sync_draft_owner(&mut self) {
        let owner = self.groups.owner();
        let peer = self.groups.is_conversation(owner).then_some(owner);
        if peer != self.tells.draft_peer {
            let next = self.tells.drafts.remove(&peer).unwrap_or_default();
            let previous = std::mem::replace(&mut self.draft, next);
            if !previous.text().is_empty() {
                self.tells.drafts.insert(self.tells.draft_peer, previous);
            }
            self.tells.draft_peer = peer;
        }
    }

    fn close_group(&mut self, id: WindowId) {
        if self.groups.owner() == id && self.groups.conversation(id).is_some() {
            self.draft.clear();
        }
        self.groups.close(id);
        self.sync_draft_owner();
        self.tells.drafts.remove(&Some(id));
        self.tells.views.remove(&id);
        self.recall.retain(|window| window != id);
    }

    fn close_tells(&mut self) {
        if self.groups.conversation(self.groups.owner()).is_some() {
            self.draft.clear();
        }
        self.groups.close_tells();
        self.sync_draft_owner();
        self.tells.drafts.clear();
        self.tells.views.clear();
        self.recall.retain(|id| self.groups.contains(id));
    }

    fn view_mut(&mut self, id: WindowId, tab: ChatTab) -> &mut TabView {
        if self.groups.conversation(id).is_some() {
            self.tells.views.entry(id).or_default()
        } else {
            self.views.entry(tab).or_default()
        }
    }

    fn view(&self, id: WindowId, tab: ChatTab) -> TabView {
        if self.groups.conversation(id).is_some() {
            self.tells.views.get(&id)
        } else {
            self.views.get(&tab)
        }
        .copied()
        .unwrap_or_default()
    }

    /// Clears the tab's view, as `/clearchat` clears the active chat window
    /// (read R49-22c, 0x46b082); the history keeps its lines.
    pub(super) fn clear_view(&mut self, tab: ChatTab) {
        let newest = self.history.lines(tab).last().map_or(0, |(id, _)| *id);
        self.view_mut(self.groups.owner(), tab).cleared = newest;
    }

    /// The newest line `/clearchat` hid from the tab, for tests.
    #[cfg(test)]
    pub(super) fn cleared_before(&self, tab: ChatTab) -> u64 {
        self.views.get(&tab).map_or(0, |view| view.cleared)
    }
}

impl Default for TabView {
    fn default() -> Self {
        Self {
            offset: 0.0,
            follow: true,
            seen: 0,
            cleared: 0,
        }
    }
}
#[derive(Default)]
struct TellWindows {
    enabled: bool,
    views: BTreeMap<WindowId, TabView>,
    // Ordinary tabs share the main draft. A conversation owns its own draft.
    draft_peer: Option<WindowId>,
    drafts: BTreeMap<Option<WindowId>, draft::Draft>,
}
#[derive(Resource, Default)]
pub(super) struct ChatState {
    script_requests: ScriptRequests,
    pub history: ChatHistory,
    link_scope: Option<LinkScope>,
    /// Retained server arrivals whose links belong to this scope.
    received_links: BTreeSet<u64>,
    /// The smaller admission-scoped index exposed in script reports.
    script_link_messages: VecDeque<(u64, u64)>,
    pub(crate) groups: Groups,
    tells: TellWindows,
    views: BTreeMap<ChatTab, TabView>,
    pub hovered: bool,
    /// A `/target Name` request waiting for target selection to resolve it.
    pub requested_target: Option<String>,
    /// The exact local /find command before stock GM command resolution.
    pub(crate) find_asked: Option<super::map::find::Request>,
    /// A plain `/who`, waiting to list the zone's players.
    pub zone_who: Option<eq_client_core::who::WhoFilter>,
    /// When the session's chat pace last held a line, and its words
    /// (6.523): a running script that sent chat before then fails.
    pub(crate) paced: Option<(std::time::Instant, String)>,
    /// The line to print once the session says the typed report went
    /// (read R49-23): the program's echo.
    pub(crate) report_echo: super::reports::ReportEchoes,
    /// Lines a report command prints at once, for [`super::reports::say`].
    pub(crate) report_lines: Vec<super::reports::ReportLine>,
    /// The report window a typed command asked to open, for
    /// [`super::report_windows::open`].
    pub(crate) report_window: Option<super::report_windows::Report>,
    /// Native view/delete requests for the existing Ticket/Help window.
    pub(crate) petition_window: Vec<crate::help::PetitionAction>,
    /// Local slash-help requests, in input order until the answer stage.
    pub(crate) help_asked: Vec<String>,
    /// A `/safelock` password, while set ([`super::safe_lock`]).
    pub(crate) safe_lock: Option<super::safe_lock::Lock>,
    /// A `/loc` or `/time`, waiting to be answered.
    pub asked: Option<super::whereabouts::Asked>,
    /// A `/yell` or `/stopcast` waiting for its line and send.
    pub(crate) slash: Option<super::slash::Asked>,
    /// Explicit attack requests retain the admission and time they were made.
    pub(crate) attack_asked: Vec<(crate::outbox::Stamp, bool)>,
    /// Argument-free Consider requests retain their admission, time and target.
    pub(crate) consider_asked: Vec<(crate::outbox::Stamp, Option<u16>)>,
    pub(crate) cast_loot: Vec<crate::cast_loot::Asked>,
    /// A `/hidecorpses`'s words, waiting for its answer.
    pub(crate) hide_corpses: Option<String>,
    /// An `/assist` with words after it, waiting for its answer.
    pub(crate) assist_words: Option<String>,
    /// A `/shield`'s words, none or a name, waiting for its answer.
    pub(crate) shield_words: Option<String>,
    /// An `/autoinventory` waiting to put the cursor item away.
    pub(crate) autoinventory: Option<crate::inventory::auto::Asked>,
    /// Chat server channel commands waiting to be sent, and `/autojoin`
    /// lists waiting to be kept (checklists 6.509, 6.616).
    pub(crate) channel_asked: Vec<super::chat_channels::Asked>,
    /// A `/doability`'s words, waiting for the Actions window's buttons.
    pub(crate) doability: Option<String>,
    /// A `/memspellset`'s words, waiting for the spell sets.
    pub(crate) spell_set_asked: Option<String>,
    /// A `/melody`'s words, waiting for the gem press path (read R49-33 c).
    pub(crate) melody_asked: Option<String>,
    /// A `/lootnodrop`'s words, waiting to set or list the choices.
    pub(crate) loot_no_drop: Option<String>,
    /// Social emotes, by case number, with the words after the command,
    /// waiting in order to be said.
    pub(crate) emotes: Vec<(u8, String)>,
    /// Disciplines asked for, by `/discipline` or by a button or hotkey,
    /// waiting in order to be used.
    pub(crate) disciplines: Vec<super::disciplines::Asked>,
    /// A `/log`, waiting to turn the chat log on or off.
    pub log_toggle: bool,
    /// A `/shownames`, waiting to set how much of players' names shows.
    pub show_names: Option<eq_client_core::names::ShowNames>,
    /// A `/shownames` the client could not read, answered with the usage
    /// line.
    pub show_names_usage: bool,
    /// A `/uiscale`, waiting to set the interface scale.
    pub ui_scale: Option<u16>,
    /// A window a slash command opens or closes, as `/raidwindow` does the
    /// Raid window, waiting for the toggle.
    pub toggled: Option<super::windows::WindowId>,
    /// Native slash open and its current generation gate, separate from toggling.
    pub(crate) bazaar: crate::bazaar::Opening,
    /// A `/filter`, waiting to show the Options window on its Filters page
    /// ([`crate::skinned::open_filters`]).
    pub filter_page: Option<FilterPage>,
    /// An explicit disconnect to handle before other gameplay input.
    pub departure: Option<super::login::Departure>,
    pub(super) socials: super::socials::Inbox,
    /// The friends, ignore and reply lists, and what was asked of them.
    pub(crate) contacts: super::contacts::Book,
    /// The guild's message of the day as last received, shown or not.
    guild_motd: Option<String>,
    /// The server's message of the day as it came on this connection
    /// (`OP_MOTD`), for `/motd` to say again (checklist 6.520); a new
    /// connection, to this server or another, never says the old one.
    server_motd: Option<(u64, ChatLine)>,
    /// A `/motd`, waiting for [`super::motd::answers`].
    pub(crate) motd_asked: Option<super::motd::Asked>,
    /// A `/fastdrop`, waiting for [`super::fastdrop::answers`].
    pub(crate) fastdrop_asked: Option<super::fastdrop::Asked>,
    /// An `/outputfile`, waiting for [`super::output_file::answers`].
    pub(crate) output_file_asked: Option<super::output_file::Asked>,
    /// A `/note`, waiting for [`super::player_notes`].
    pub(crate) note_asked: Option<super::player_notes::Asked>,
    /// An `/mp3`, waiting for [`super::music_player`].
    pub(crate) mp3_asked: Option<String>,
    /// A `/viewport`'s words, waiting for [`super::view_words::answer`].
    pub(crate) viewport_asked: Vec<String>,
    /// A `/facepick`, waiting for [`super::face_pick`].
    pub(crate) face_pick_asked: Option<super::face_pick::Asked>,
    /// Words a key command puts in the chat line, which it opens with them
    /// before the next frame's keys ([`super::key_commands`]).
    pub(crate) prefill: Option<String>,
    /// A guild command typed, for [`super::guild::commands`] to run.
    pub(crate) guild_asked: Option<super::guild::Command>,
    /// Native raid loot commands, resolved against the Raid-window selection.
    pub(crate) raid_asked: Option<super::raid::details::Asked>,
    /// A sharing command typed, for [`super::sharing::commands`] to run.
    pub(crate) sharing_asked: Option<super::sharing::Command>,
    /// Deferred boat acquire/release, resolved against current floor support.
    pub(crate) boat_asked: Option<eq_client_core::boats::Intent>,
    /// A boat the player interacted with, for [`super::piloting::update`] to
    /// take or let go if the player stands on it (read R35).
    pub(crate) boat_interacted: Option<u16>,
    /// `/follow` typed or pressed, for [`super::motion::input`] to start.
    pub(crate) follow_asked: Option<super::motion::FollowAsked>,
    /// The words of a `/surname` typed or run, for [`super::surname::command`].
    pub(crate) surname_asked: Option<String>,
    /// A Ranger's tracking option typed by another class, for
    /// [`super::tracking::answer_option`] to answer.
    pub(crate) track_option: Option<super::tracking::TrackOption>,
    /// A `/loadskin` typed, for [`super::skin`] to load and answer.
    pub(crate) load_skin: Option<super::skin::LoadSkin>,
    /// A `/pet target`'s outcome, for [`super::pet::say_pet_target`] to say.
    pub(crate) pet_targeted: Option<super::pet::PetTargeted>,
    /// A `/ttell`'s program line, for [`super::targeted::say`] to say.
    pub(crate) targeted_line: Option<super::targeted::Line>,
    /// A local-settings command typed, with the chat tab it was typed in,
    /// for [`super::local_settings::apply`] to run and answer.
    pub(crate) local_setting: Option<(super::local_settings::LocalSetting, ChatTab)>,
    draft: draft::Draft,
    /// The lines this character sent, for recalling into the draft. Memory
    /// only: never saved, reported or logged.
    recall: recall::Recall,
    refusals: Refusals,
    /// Each chat window's spoken language, for the session (read R49-4).
    pub(crate) languages: super::languages::Spoken,
    /// A `/language`'s words, waiting to be answered.
    pub(crate) language_asked: Option<String>,
    /// Tells heard while away, waiting for the away reply.
    pub(crate) away_tells: Vec<super::languages::AwayTell>,
}

/// Only deferred gameplay intents need a script world stamp. Each ordinary
/// setter clears the corresponding stamp, so native replacement stays native.
#[derive(Default)]
struct ScriptRequests {
    target: Option<crate::script::ExpectedWorld>,
    guild: Option<crate::script::ExpectedWorld>,
    raid: Option<crate::script::ExpectedWorld>,
    sharing: Option<crate::script::ExpectedWorld>,
    follow: Option<crate::script::ExpectedWorld>,
    boat: Option<crate::script::ExpectedWorld>,
    surname: Option<crate::script::ExpectedWorld>,
}

#[allow(clippy::needless_pass_by_value)]
pub(crate) fn guard_script_requests(
    mut chat: ResMut<ChatState>,
    online: Res<super::online::OnlineState>,
) {
    fn withdraw(
        scope: &mut Option<crate::script::ExpectedWorld>,
        online: &super::online::OnlineState,
    ) -> Option<String> {
        let reason = crate::script::world_refusal(scope.as_ref()?, online)?;
        *scope = None;
        Some(reason)
    }
    let chat = &mut *chat;
    let mut refusal = None;
    if let Some(reason) = withdraw(&mut chat.script_requests.target, &online)
        && chat.requested_target.take().is_some()
    {
        refusal = Some(reason);
    }
    if let Some(reason) = withdraw(&mut chat.script_requests.raid, &online)
        && chat.raid_asked.take().is_some()
    {
        refusal = Some(reason);
    }
    if let Some(reason) = withdraw(&mut chat.script_requests.guild, &online)
        && chat.guild_asked.take().is_some()
    {
        refusal = Some(reason);
    }
    if let Some(reason) = withdraw(&mut chat.script_requests.sharing, &online)
        && chat.sharing_asked.take().is_some()
    {
        refusal = Some(reason);
    }
    if let Some(reason) = withdraw(&mut chat.script_requests.follow, &online)
        && chat.follow_asked.take().is_some()
    {
        refusal = Some(reason);
    }
    if let Some(reason) = withdraw(&mut chat.script_requests.surname, &online)
        && chat.surname_asked.take().is_some()
    {
        refusal = Some(reason);
    }
    if let Some(reason) = withdraw(&mut chat.script_requests.boat, &online)
        && (chat.boat_asked.take().is_some() | chat.boat_interacted.take().is_some())
    {
        refusal = Some(reason);
    }
    if let Some(reason) = refusal {
        chat.refuse(reason);
    }
}

struct LinkScope {
    connection: u64,
    dialect: GameDialect,
    profile: Option<CharacterProfile>,
    admission: u64,
}

/// The refusals said, so the same one again, as a held key repeats it each
/// frame, is not said too soon.
#[derive(Default)]
struct Refusals {
    /// The last refusal said and when.
    last: Option<(String, std::time::Instant)>,
    /// Whether the same refusal is said again however soon, as it is unless
    /// the quality-of-life fix keeps repeats quiet ([`Fix::QuietRepeats`]);
    /// kept in step with the options.
    says_repeats: bool,
}

/// How soon the same refusal again goes unsaid.
const REPEATED: std::time::Duration = std::time::Duration::from_secs(3);
const SCRIPT_LINK_MESSAGES: usize = 16;

impl ChatState {
    /// Current local composition ownership, without the draft or typed keys.
    pub(super) fn input_report(&self, typing: Option<&crate::keys::Typing>) -> serde_json::Value {
        let Some(typing) = typing else {
            return serde_json::Value::Null;
        };
        let owner = self.groups.owner();
        let owner_window = if self.groups.active(owner).is_some() {
            match owner {
                WindowId::Chat => serde_json::json!({ "kind": "main" }),
                WindowId::ChatGroup(slot) => {
                    serde_json::json!({ "kind": "detached", "slot": slot })
                }
                _ => serde_json::Value::Null,
            }
        } else {
            serde_json::Value::Null
        };
        serde_json::json!({
            "composing": typing.composing,
            "composition_window": typing.composing.then_some(&owner_window),
            "owner_window": owner_window,
            "tell_recipient": self.groups.conversation(owner).map(|(peer, _)| peer),
            "other_text_input_active": typing.color_hex || typing.counting || typing.logging_in || typing.map_search || typing.reporting || typing.editing_social || typing.map_label || typing.alarm || typing.notes || typing.contacts
                || typing.spell_search || typing.spell_search_claimed || typing.spell_set_name
                || typing.rebinding || typing.editing_script || typing.editing_inspect || typing.editing_raid || typing.creating_character,
        })
    }

    pub(super) fn receive(&mut self, line: ChatLine, online: &OnlineState) {
        // The guild's message of the day shows only when its text is new
        // and not empty; the copy kept changes either way (R11, 0x40a7fd).
        // The one `/getguildmotd` asked for always shows, and is then the
        // one shown last.
        if line.channel == ChannelName::GuildMotd {
            let text = &line.message.text;
            let repeated = self.guild_motd.as_deref() == Some(text.as_str());
            self.guild_motd = Some(text.clone());
            if repeated || text.is_empty() {
                return;
            }
        } else if line.channel == ChannelName::GuildMotdReply {
            self.guild_motd = Some(line.message.text.clone());
        } else if line.channel == ChannelName::Motd && line.source == Source::Server {
            self.server_motd = Some((online.connection_revision, line.clone()));
        }
        self.deliver(line, online);
    }

    /// The server's message of the day as it came on this connection, if
    /// one came.
    pub(super) fn kept_motd(&self, online: &OnlineState) -> Option<String> {
        self.server_motd
            .as_ref()
            .filter(|(connection, _)| *connection == online.connection_revision)
            .map(|(_, line)| line.message.text.clone())
    }

    /// Says the server's message of the day again, as it came on this
    /// connection, the way it was said then; false when none came. The
    /// line said again is not kept as a new one.
    pub(super) fn say_motd_again(&mut self, online: &OnlineState) -> bool {
        let Some((_, line)) = self
            .server_motd
            .as_ref()
            .filter(|(connection, _)| *connection == online.connection_revision)
        else {
            return false;
        };
        let line = line.clone();
        self.deliver(line, online);
        true
    }

    /// Puts a received line in the chat: the ignore list's say, the reply
    /// list, and its item links.
    fn deliver(&mut self, mut line: ChatLine, online: &OnlineState) {
        if line.source == Source::Server
            && let Some(sender) = line.sender.as_deref().filter(|sender| !sender.is_empty())
        {
            let world = online.world();
            let ignoring = self.contacts.lists.ignored.names().len();
            let silenced = self.contacts.lists.silences(
                line.channel,
                sender,
                world.game_master_in_zone(sender),
            );
            self.contacts.changed |= self.contacts.lists.ignored.names().len() != ignoring;
            if silenced {
                return;
            }
            // A tell names the one to reply to as its sender (R6, R8). The
            // program stores channel 14's sender the same way, but what a
            // server puts there for the echo of the player's own tell is not
            // captured yet; this client's echoes name the player, who is no
            // one to reply to, so channel 14 adds nothing until a capture
            // shows otherwise (recording checklist 6.412).
            if line.channel == ChannelName::Tell {
                self.contacts.lists.replies.heard(sender);
            }
            // A line in a tongue, once the filters let it through, is
            // tagged and garbled as it arrives, so the chat and the log show
            // the same words; a tell heard while away owes the away reply
            // (read R49-4 (b), (c)). An ignored sender gets none.
            if line.tongue.is_some() || line.channel == ChannelName::Tell {
                let sender = sender.to_owned();
                self.hear_tongue(&mut line, world, &sender);
            }
        }
        if self.tells.enabled
            && let Some(peer) = tell_peer(&line)
        {
            self.groups
                .open_tell(peer, self.history.revision().saturating_add(1));
        }
        let linked = line.source == Source::Server
            && !line.message.text.is_empty()
            && !line.message.item_links.is_empty();
        self.history.push(line);
        if linked && let Ok(admission) = active_link_admission(online.world()) {
            self.admit_links(online);
            let arrival = self.history.revision();
            self.received_links
                .retain(|id| self.history.line(*id).is_some());
            self.received_links.insert(arrival);
            if self.script_link_messages.len() == SCRIPT_LINK_MESSAGES {
                self.script_link_messages.pop_front();
            }
            self.script_link_messages.push_back((admission, arrival));
        }
    }

    /// Queue an editor or activation command for the current frame. A cancel
    /// can supersede a pending activation, even before it starts.
    pub(super) fn queue_social(
        &mut self,
        request: super::socials::Request,
        owner: Option<std::sync::Arc<()>>,
    ) -> Result<(), String> {
        if self.socials.request.is_some() && !matches!(request, super::socials::Request::Cancel) {
            return Err("A social request is already pending".into());
        }
        self.socials.request = Some(super::socials::Queued { request, owner });
        Ok(())
    }

    pub(super) fn clear_link_scope(&mut self) {
        self.link_scope = None;
        self.received_links.clear();
        self.script_link_messages.clear();
        self.draft.demote_links();
        for draft in self.tells.drafts.values_mut() {
            draft.demote_links();
        }
        self.recall.demote_links();
    }

    /// Notes an interaction with a boat, from a right-click (no script
    /// scope) or a script `interact` step (its scope). It replaces any
    /// pending `/boat` request, so one request and one scope stand.
    pub(crate) fn interact_with_boat(
        &mut self,
        boat: u16,
        scope: Option<crate::script::ExpectedWorld>,
    ) {
        self.script_requests.boat = scope;
        self.boat_asked = None;
        self.boat_interacted = Some(boat);
    }

    /// Keeps a submitted line in its window's recall (read R34 (b), (c)).
    fn remember_submitted(&mut self, withheld: Option<&str>) {
        self.recall
            .remember(self.groups.owner(), &self.draft, withheld);
    }

    /// Shift+Up or Shift+Down in the line (read R34 (d), (g)).
    /// A Cycle Reply key while typing (0x461f9e): a line whose words after
    /// its first character start with `rtarget` or `tell` becomes that
    /// command for the next older (or newer) sender of a tell, replacing
    /// the whole line; any other line stays. With no tells received, both
    /// no-reply lines show and the line stays.
    fn cycle_reply(&mut self, older: bool) {
        let rest: String = self
            .draft
            .text()
            .chars()
            .skip(1)
            .collect::<String>()
            .to_ascii_lowercase();
        let target = rest.starts_with("rtarget");
        if !target && !rest.starts_with("tell") {
            return;
        }
        let replies = &mut self.contacts.lists.replies;
        if replies.latest().is_none() {
            self.contacts.asked = Some(super::contacts::Asked::NoTells);
            return;
        }
        let Some(name) = replies.step(older).map(str::to_owned) else {
            return;
        };
        let line = if target {
            format!("/rtarget {}", name.trim_start_matches([';', '[']))
        } else {
            crate::key_commands::tell_line(&name)
        };
        self.draft.replace(&line);
    }

    fn step_recall(&mut self, older: bool) {
        let window = self.groups.owner();
        let step = if older {
            self.recall.older(window).map(recall::Step::Line)
        } else {
            self.recall.newer(window)
        };
        match step {
            Some(recall::Step::Line(line)) => self.draft.recall(&line),
            Some(recall::Step::Clear) => self.draft.clear(),
            None => (),
        }
    }

    /// Ends character-scoped chat state when camping or losing the session.
    /// Zoning keeps the last MOTD so the same guild notice stays quiet.
    pub(super) fn end_session(&mut self) {
        self.forget_admission();
        self.clear_link_scope();
        self.guild_motd = None;
        self.close_tells();
        self.recall.clear();
        // The windows' languages last the session (read R49-4 (a)).
        self.languages.clear();
    }

    /// The chat window lines are typed in, whose language they speak.
    pub(crate) const fn active_window(&self) -> super::windows::WindowId {
        self.groups.owner()
    }

    pub(crate) fn queue_raid(
        &mut self,
        asked: super::raid::details::Asked,
        scope: Option<crate::script::ExpectedWorld>,
    ) {
        self.script_requests.raid = scope;
        self.raid_asked = Some(asked);
    }

    /// Forgets every ask made in a session and read by a system later, so
    /// none acts after the session ends, in the next login or on another
    /// character (6.535). A typed ask still survives a zone change within the
    /// session, as before. Every field is named, so a new one does not
    /// compile until it is sorted into kept or cleared. Nothing is said for
    /// a cleared ask: what ended the session is said already, and a script
    /// waiting on one ends with the session.
    #[allow(clippy::too_many_lines)] // One name for each field, as above.
    pub(super) fn forget_admission(&mut self) {
        let Self {
            // Cleared: asks made in the session.
            script_requests,
            requested_target,
            find_asked,
            zone_who,
            asked,
            guild_asked,
            raid_asked,
            sharing_asked,
            boat_asked,
            boat_interacted,
            follow_asked,
            track_option,
            surname_asked,
            load_skin,
            pet_targeted,
            targeted_line,
            local_setting,
            contacts,
            language_asked,
            away_tells,
            slash,
            attack_asked,
            consider_asked,
            cast_loot,
            hide_corpses,
            autoinventory,
            channel_asked,
            doability,
            spell_set_asked,
            melody_asked,
            loot_no_drop,
            emotes,
            disciplines,
            motd_asked,
            fastdrop_asked,
            output_file_asked,
            note_asked,
            face_pick_asked,
            mp3_asked,
            viewport_asked,
            help_asked,
            prefill,
            assist_words,
            paced,
            shield_words,
            report_echo,
            report_window,
            petition_window,
            bazaar,
            safe_lock,
            // Cleared elsewhere: the link scope, the message of the day and
            // recall by `end_session`, the social inbox at every reset, and
            // the departure by `login::depart`.
            link_scope: _,
            guild_motd: _,
            recall: _,
            languages: _,
            socials: _,
            departure: _,
            // Kept: the server's message of the day, kept by the
            // connection it came on.
            server_motd: _,
            // Kept: lines a report command printed, which the next frame
            // shows.
            report_lines: _,
            // Kept: the player's own chat setup and what the screen shows.
            history: _,
            received_links: _,
            script_link_messages: _,
            groups: _,
            tells: _,
            views: _,
            hovered: _,
            log_toggle: _,
            show_names: _,
            show_names_usage: _,
            ui_scale: _,
            toggled: _,
            filter_page: _,
            draft: _,
            refusals: _,
        } = self;
        *script_requests = ScriptRequests::default();
        // A held line was the ended session's.
        *paced = None;
        (*requested_target, *find_asked) = (None, None);
        *zone_who = None;
        *asked = None;
        *guild_asked = None;
        *raid_asked = None;
        *sharing_asked = None;
        *boat_asked = None;
        *boat_interacted = None;
        *follow_asked = None;
        *track_option = None;
        *surname_asked = None;
        *load_skin = None;
        *pet_targeted = None;
        *targeted_line = None;
        *local_setting = None;
        contacts.asked = None;
        *language_asked = None;
        away_tells.clear();
        *slash = None;
        attack_asked.clear();
        consider_asked.clear();
        cast_loot.clear();
        *hide_corpses = None;
        *autoinventory = None;
        channel_asked.clear();
        *doability = None;
        *spell_set_asked = None;
        *melody_asked = None;
        *loot_no_drop = None;
        emotes.clear();
        disciplines.clear();
        (*motd_asked, *fastdrop_asked, *output_file_asked, *prefill) = (None, None, None, None);
        (*note_asked, *face_pick_asked, *mp3_asked) = (None, None, None);
        viewport_asked.clear();
        help_asked.clear();
        (*assist_words, *shield_words) = (None, None);
        // An echo waits on the ended session's answer.
        report_echo.clear();
        *report_window = None;
        petition_window.clear();
        *bazaar = crate::bazaar::Opening::default();
        // The lock is the zone entry's, and so the session's.
        *safe_lock = None;
    }

    /// Links can follow a known profile through zoning on the same connection.
    /// Without a known profile, keep them only within the observed admission.
    pub(super) fn admit_links(&mut self, online: &OnlineState) {
        let world = online.world();
        let Some(admission) = world.session_id() else {
            return;
        };
        let profile = world
            .world_name()
            .zip(world.player().map(|player| player.name.as_str()));
        let dialect = world.generation();
        let connection = online.connection_revision;
        if let Some(scope) = &mut self.link_scope
            && scope.connection == connection
            && scope.dialect == dialect
            && match (&scope.profile, profile) {
                (Some(previous), Some((server, character))) => {
                    previous.world == server && previous.character == character
                }
                (None, _) => scope.admission == admission,
                (Some(_), None) => false,
            }
        {
            if scope.admission != admission {
                self.script_link_messages.clear();
                scope.admission = admission;
            }
            if scope.profile.is_none() {
                scope.profile = profile.map(|(server, character)| CharacterProfile {
                    world: server.into(),
                    character: character.into(),
                });
            }
            return;
        }
        self.clear_link_scope();
        self.link_scope = Some(LinkScope {
            connection,
            dialect,
            profile: profile.map(|(server, character)| CharacterProfile {
                world: server.into(),
                character: character.into(),
            }),
            admission,
        });
    }

    /// Insert the exact received item body represented by a clicked label.
    pub(super) fn compose_clicked_link(
        &mut self,
        (arrival, ordinal): (u64, usize),
        online: &OnlineState,
    ) -> Result<(), &'static str> {
        active_link_admission(online.world())?;
        self.admit_links(online);
        let link = self
            .received_links
            .contains(&arrival)
            .then(|| self.history.line(arrival))
            .flatten()
            .and_then(|line| line.message.item_links.get(ordinal))
            .ok_or("This item link is no longer available")?;
        self.draft.insert_link(link, online.world().generation())
    }

    /// Use the slot to select the displayed record. The record supplies the link.
    pub(super) fn compose_owned_link(
        &mut self,
        slot: eq_client_core::inventory::InventorySlot,
        online: &OnlineState,
    ) -> Result<(), String> {
        let world = online.world();
        active_link_admission(world)?;
        let generation = world.generation();
        match generation {
            eq_client_core::GameDialect::Titanium => {}
            eq_client_core::GameDialect::EqMac | eq_client_core::GameDialect::Rof2 => {
                return Err("Inventory item links are unavailable on this server".into());
            }
        }
        let item = world
            .inventory()
            .items()
            .get(&slot)
            .ok_or("That inventory slot is empty")?;
        let link = item.titanium_link().map_err(|error| error.to_string())?;
        self.admit_links(online);
        self.draft
            .insert_link(&link, generation)
            .map_err(str::to_owned)
    }

    /// Resolve the same bounded received-link identities shown by scripts' reports.
    pub(super) fn compose_link(
        &mut self,
        (admission, message, ordinal): (u64, u64, usize),
        online: &OnlineState,
    ) -> Result<(), &'static str> {
        let world = online.world();
        if active_link_admission(world)? != admission {
            return Err("Item link composition needs the current admission");
        }
        self.admit_links(online);
        let (_, _, link) = self
            .script_links(admission)
            .find(|(id, index, _)| *id == message && *index == ordinal)
            .ok_or("Item link is unknown or no longer available")?;
        let link = link.clone();
        self.draft.insert_link(&link, world.generation())
    }

    pub(super) fn script_links(
        &self,
        admission: u64,
    ) -> impl Iterator<Item = (u64, usize, &ItemLink)> {
        self.script_link_messages
            .iter()
            .rev()
            .filter(move |(scope, _)| *scope == admission)
            .filter_map(move |&(_, id)| self.history.line(id).map(|line| (id, line)))
            .flat_map(|(id, line)| {
                line.message
                    .item_links
                    .iter()
                    .enumerate()
                    .map(move |(ordinal, link)| (id, ordinal, link))
            })
            .filter(|(_, _, link)| !link.body.is_empty() && !matches!(link.item_id, 0 | 0xfffff))
    }

    /// Start an unsent tell in the active chat edit field.
    pub(crate) fn contact_draft(&mut self, command: &str, name: &str) {
        self.draft.replace(&format!("{command} {name} "));
    }

    /// The line being typed, for tests outside the chat.
    #[cfg(test)]
    pub(crate) fn draft(&self) -> &str {
        self.draft.text()
    }

    /// Says a refusal in the chat as a system line, where the official client
    /// says its refusals; the same refusal again within [`REPEATED`], as from
    /// a held key, is not said twice.
    pub(super) fn refuse(&mut self, said: impl Into<Said>) {
        self.refuse_at(said.into(), std::time::Instant::now());
    }

    fn refuse_at(&mut self, said: Said, now: std::time::Instant) {
        if said.words.text.is_empty() {
            return;
        }
        let refusals = &mut self.refusals;
        if !refusals.says_repeats
            && refusals.last.as_ref().is_some_and(|(text, at)| {
                *text == said.words.text && now.saturating_duration_since(*at) < REPEATED
            })
        {
            return;
        }
        refusals.last = Some((said.words.text.clone(), now));
        self.history.push(system_line(said));
    }
}

fn active_link_admission(world: &eq_client_core::world::ClientWorld) -> Result<u64, &'static str> {
    world
        .session_id()
        .filter(|_| world.in_world())
        .ok_or("Item link composition needs the current admission")
}

#[cfg(test)]
impl ChatState {
    /// The chat scrolled `offset` logical pixels down its lines, away from
    /// the newest, for tests of its place.
    pub(crate) fn scrolled_for_tests(offset: f32) -> Self {
        let mut state = Self::default();
        let view = state.views.entry(ChatTab::All).or_default();
        view.follow = false;
        view.offset = offset;
        state
    }

    /// The newest line's words, for tests of what the chat says.
    pub(crate) fn newest(&self) -> String {
        self.history
            .lines(ChatTab::All)
            .last()
            .map(|(_, line)| line.message.text.clone())
            .unwrap_or_default()
    }
}
#[derive(Component)]
pub(super) struct Panel;
/// The chat surface a control or text box belongs to.
#[derive(Component, Clone, Copy)]
pub(super) struct InGroup(WindowId);

fn group(marker: Option<&InGroup>) -> WindowId {
    marker.map_or(WindowId::Chat, |group| group.0)
}

#[derive(Component)]
pub(super) struct Viewport;
/// The active tab's lines, kept between redraws.
#[derive(Component, Default)]
pub(super) struct Content {
    /// The tab the lines belong to, once drawn.
    tab: Option<ChatTab>,
    /// The history revision the lines match.
    revision: u64,
    /// Drawn in the skin: an empty tab is an empty box.
    bare: bool,
    /// Whether the lines start with the time they arrived
    /// ([`Fix::ShowTimesInChat`]).
    times: bool,
    /// The tab's `/clearchat` mark the lines were drawn after.
    cleared: u64,
}
/// The history entry a chat line shows.
#[derive(Component)]
pub(super) struct LineId(u64);
/// Stands in for the lines of a tab that has none yet.
#[derive(Component)]
pub(super) struct Placeholder;
#[derive(Component)]
pub(super) struct TabButton(pub(super) ChatTab, WindowId);
#[derive(Component)]
pub(super) struct TabLabel(ChatTab, WindowId);
#[derive(Component)]
pub(super) struct Latest(WindowId);
#[derive(Component)]
#[require(crate::inventory::cursor::TextCursor)]
pub(super) struct InputBox;
#[derive(Component)]
pub(super) struct InputLabel;
#[derive(Component)]
pub(super) struct Send(WindowId);
#[derive(Component)]
pub(crate) struct CloseGroup(pub(crate) WindowId);
/// A part of the chat drawn in the skin: it keeps the skin's look, with no
/// fill, border or words of the client's own.
#[derive(Component)]
pub(super) struct Bare;

/// Creates a clipped scrollback window; changing tabs never destroys stored
/// messages. Where the installed skin has a chat window, it is drawn from
/// the skin instead, with the same tabs, lines and input in its boxes
/// ([`skinned_output`], [`skinned_input`]).
pub(super) fn spawn(commands: &mut Commands) {
    spawn_group(commands, WindowId::Chat);
}

fn spawn_group(commands: &mut Commands, id: WindowId) -> Entity {
    let detached = id != WindowId::Chat;
    let frame = super::windows::frame(
        commands,
        id,
        Node {
            width: px(420),
            max_width: if detached { Val::Auto } else { percent(95) },
            height: px(202),
            max_height: if detached { Val::Auto } else { percent(45) },
            padding: UiRect::all(px(8)),
            flex_direction: FlexDirection::Column,
            row_gap: px(6),
            ..default()
        },
    );
    commands.entity(frame).insert((
        super::hud::HudRoot,
        Panel,
        InGroup(id),
        super::windows::pointer::TakesWheel,
    ));
    if detached {
        // The fallback uses flex layout; the skin will replace the sizing
        // scope with its own when it supplies authored anchors.
        commands.entity(frame).queue(|mut entity: EntityWorldMut| {
            entity
                .get_mut::<super::windows::Frame>()
                .unwrap()
                .sizing(Some(u64::MAX), Vec2::new(420.0, 202.0));
        });
        super::windows::drag_anywhere(commands, frame, id);
    }
    commands.entity(frame).with_children(|root| {
        tab_strip(root, id, false, None);
        lines(root, false, id);
        root.spawn(Node {
            column_gap: px(5),
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            typing_box(
                row,
                id,
                Node {
                    flex_grow: 1.0,
                    min_width: px(0),
                    padding: UiRect::axes(px(7), px(5)),
                    border: UiRect::all(px(1)),
                    ..default()
                },
            );
            theme::button_with(row, Send(id), "Send", Size::Body);
        });
        root.spawn(Node {
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|footer| {
            footer.spawn(theme::text(
                "Wheel: history | Enter: chat",
                Size::Small,
                theme::INK,
            ));
            theme::button_with(footer, Latest(id), "Latest", Size::Small);
        });
    });
    frame
}

/// The close box and Escape both return detached tabs to the main dock.
#[allow(clippy::needless_pass_by_value)]
pub(super) fn close_groups(
    mut state: ResMut<ChatState>,
    buttons: crate::clicks::Clicks<CloseGroup>,
    escape: Res<crate::escape::Escape>,
) {
    for CloseGroup(id) in buttons.iter() {
        state.close_group(*id);
    }
    if let crate::escape::Escape::Close(id @ WindowId::ChatGroup(_)) = *escape {
        state.close_group(id);
    }
}

/// Detached groups exist only while the world HUD is present. Their
/// membership and tab views survive rebuilding it after zoning.
#[allow(clippy::needless_pass_by_value)]
pub(super) fn reconcile(
    mut commands: Commands,
    state: Res<ChatState>,
    frames: Query<(Entity, &WindowId), With<Panel>>,
    mut stack: ResMut<super::windows::Stack>,
) {
    stack.sync_chat_groups(&state.groups);
    if !frames.iter().any(|(_, id)| *id == WindowId::Chat) {
        return;
    }
    for (entity, id) in &frames {
        if !state.groups.contains(*id) {
            commands.entity(entity).despawn();
        }
    }
    for id in state.groups.detached() {
        if !frames.iter().any(|(_, frame)| *frame == id) {
            let frame = spawn_group(&mut commands, id);
            commands.entity(frame).insert(GlobalZIndex(stack.z(id)));
        }
    }
}

/// The skin's output box, filled with the chat's tabs along its top, in
/// the skin's tab frame where it has one, and the active tab's lines below
/// them, which it returns: they scroll.
pub(super) fn skinned_output(
    parent: &mut ChildSpawnerCommands,
    node: Node,
    (art, tab_frame): (
        &mut crate::sheets::Art,
        Option<&eq_client_assets::sidl::FrameLook>,
    ),
    id: WindowId,
) -> Entity {
    let mut viewport = Entity::PLACEHOLDER;
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(3),
            padding: UiRect::all(px(2)),
            ..node
        })
        .with_children(|output| {
            let skin = tab_frame.map(|look| (look.clone(), art.drawing_skin()));
            tab_strip(output, id, true, skin);
            viewport = lines(output, true, id);
        });
    viewport
}

/// A retained tab strip. Only membership changes rebuild its controls.
#[derive(Component)]
pub(super) struct TabStrip {
    id: WindowId,
    painted: Option<Vec<ChatTab>>,
    /// Drawn inside skinned output, which may have no authored tab frame.
    bare: bool,
    skin: Option<(eq_client_assets::sidl::FrameLook, Option<String>)>,
}

fn tab_strip(
    parent: &mut ChildSpawnerCommands,
    id: WindowId,
    bare: bool,
    skin: Option<(eq_client_assets::sidl::FrameLook, Option<String>)>,
) {
    let gap = if skin.is_some() { 2.0 } else { 3.0 };
    parent.spawn((
        TabStrip {
            id,
            painted: None,
            bare,
            skin,
        },
        super::windows::KeepsPress,
        Interaction::None,
        BackgroundColor(Color::NONE),
        Node {
            flex_wrap: FlexWrap::Wrap,
            column_gap: px(gap),
            row_gap: px(gap),
            min_height: px(20),
            flex_shrink: 0.0,
            ..default()
        },
    ));
}

/// Creates the tabs with the strip's skin and visual order after a move.
#[allow(clippy::needless_pass_by_value)]
pub(super) fn sync_tabs(
    mut commands: Commands,
    state: Res<ChatState>,
    mut strips: Query<(Entity, &mut TabStrip)>,
    mut art: crate::sheets::Art,
) {
    for (entity, mut strip) in &mut strips {
        let Some(group) = state.groups.get(strip.id) else {
            continue;
        };
        if strip.painted.as_deref() == Some(group.tabs.as_slice()) {
            continue;
        }
        commands
            .entity(entity)
            .despawn_children()
            .with_children(|parent| {
                if group.tabs.is_empty() && !strip.bare {
                    parent.spawn(theme::text("Drop a chat tab here", Size::Small, theme::INK));
                }
                let art_skin = strip.skin.as_ref().and_then(|(_, skin)| skin.clone());
                art.draw_in(art_skin);
                for &tab in &group.tabs {
                    let mut cell = parent.spawn((Button, TabButton(tab, strip.id)));
                    if let Some((look, _)) = &strip.skin {
                        cell.insert(Bare);
                        super::skinned::frame_tab(
                            &mut cell,
                            &mut art,
                            look,
                            Node {
                                height: px(super::skinned::WORD_TAB_HEIGHT),
                                align_items: AlignItems::Center,
                                flex_shrink: 0.0,
                                ..default()
                            },
                        );
                    } else {
                        cell.insert((
                            Node {
                                padding: UiRect::axes(px(3), px(3)),
                                border: UiRect::bottom(px(2)),
                                ..default()
                            },
                            BackgroundColor(theme::BUTTON),
                            BorderColor::all(theme::EDGE),
                        ));
                    }
                    cell.with_children(|button| {
                        let mut words = button.spawn((
                            TabLabel(tab, strip.id),
                            theme::text(tab.label(), Size::Small, theme::INK),
                        ));
                        if strip.skin.is_some() {
                            words.insert(Bare);
                        }
                    });
                }
                art.draw_in(None);
            });
        strip.painted = Some(group.tabs.clone());
    }
}

/// The colour of the line the client draws between the chat's lines and the
/// input box where the skin's layout has no edge there.
pub(crate) fn divider() -> Color {
    theme::EDGE_LIGHT.with_alpha(0.6)
}

/// The skin's input box. Its top row is left for the divider, which the
/// window draws across its whole width.
pub(super) fn skinned_input(parent: &mut ChildSpawnerCommands, node: Node, id: WindowId) {
    parent
        .spawn((
            Button,
            InputBox,
            InGroup(id),
            Bare,
            Node {
                padding: UiRect {
                    top: px(1),
                    ..UiRect::axes(px(4), px(1))
                },
                align_items: AlignItems::Center,
                overflow: Overflow::clip(),
                ..node
            },
        ))
        .with_children(|input| {
            input.spawn((
                InputLabel,
                InGroup(id),
                Bare,
                Text::new(""),
                theme::font(Size::Body),
                TextColor(theme::INK_BRIGHT),
            ));
        });
}

/// The active tab's lines, which scroll on their own; drawn in the skin
/// (`bare`), an empty tab is an empty box.
fn lines(parent: &mut ChildSpawnerCommands, bare: bool, id: WindowId) -> Entity {
    parent
        .spawn((
            Viewport,
            InGroup(id),
            super::windows::KeepsPress,
            // Hovered only when no window drawn over the chat takes the pointer.
            Interaction::default(),
            ScrollPosition::default(),
            Node {
                overflow: Overflow::scroll_y(),
                flex_grow: 1.0,
                min_height: px(0),
                ..default()
            },
        ))
        .with_children(|viewport| {
            viewport.spawn((
                Content { bare, ..default() },
                InGroup(id),
                Node {
                    width: percent(100),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(4),
                    flex_shrink: 0.0,
                    ..default()
                },
            ));
        })
        .id()
}

/// The line the player types into, which shows the draft.
fn typing_box(parent: &mut ChildSpawnerCommands, id: WindowId, node: Node) {
    parent
        .spawn((
            Button,
            InputBox,
            InGroup(id),
            node,
            BackgroundColor(theme::WELL),
            BorderColor::all(theme::EDGE),
        ))
        .with_children(|input| {
            input.spawn((
                InputLabel,
                InGroup(id),
                Text::new("Press Enter to chat"),
                theme::font(Size::Body),
                TextColor(theme::INK),
            ));
        });
}

/// Routes tab presses and wheel input, reserving the wheel from the camera over chat.
#[allow(
    clippy::too_many_arguments,
    clippy::needless_pass_by_value,
    clippy::type_complexity,
    clippy::too_many_lines
)]
pub(super) fn input(
    mut state: ResMut<ChatState>,
    mut online: ResMut<super::online::OnlineState>,
    (outbox, options): (
        ResMut<crate::outbox::Outbox>,
        Option<Res<crate::options::OptionsState>>,
    ),
    mut typing: ResMut<crate::keys::Typing>,
    (mut keyboard, mouse): (MessageReader<KeyboardInput>, Res<ButtonInput<MouseButton>>),
    (keys, authored, script): (
        Option<Res<ButtonInput<Key>>>,
        Option<Res<crate::script::AuthoredInput>>,
        Option<Res<crate::script::Script>>,
    ),
    mut clipboard: Option<ResMut<bevy::clipboard::Clipboard>>,
    mut paste: Local<paste::Paste>,
    (windows, pointer): (
        Query<&Window, With<PrimaryWindow>>,
        super::windows::pointer::PointerUi,
    ),
    panels: Query<(Entity, Option<&InGroup>), With<Panel>>,
    wheel: Res<super::windows::pointer::Wheel>,
    (tabs, latest): (
        crate::clicks::Clicks<TabButton>,
        crate::clicks::Clicks<Latest>,
    ),
    input_box: Query<
        (
            Entity,
            Ref<Interaction>,
            &InGroup,
            Option<(&ComputedNode, &UiGlobalTransform)>,
            Option<&InheritedVisibility>,
        ),
        With<InputBox>,
    >,
    send: crate::clicks::Clicks<Send>,
    viewports: Query<(&ComputedNode, Option<&InGroup>), With<Viewport>>,
    (drag, messages): (
        Option<Res<TabDrag>>,
        Option<Res<crate::hud::messages::Messages>>,
    ),
) {
    typing.escape_consumed =
        std::mem::take(&mut typing.bazaar_escape) || drag.as_ref().is_some_and(|drag| drag.escaped);
    typing.chat_events.clear();
    if typing.editing_script || typing.editing_inspect || typing.editing_raid {
        paste.clear();
        keyboard.clear();
        typing.composing = false;
        state.hovered = false;
        return;
    }
    // Character selection owns keyboard input until the zone admits the player.
    if online.enabled && online.world().session_id().is_none() {
        paste.clear();
        keyboard.clear();
        typing.composing = false;
        state.hovered = false;
        return;
    }
    let cursor = windows
        .single()
        .ok()
        .and_then(Window::physical_cursor_position);
    let top = cursor.and_then(|cursor| pointer.top_at(cursor));
    let pointed_group = top.and_then(|hit| {
        panels
            .iter()
            .find(|(panel, _)| pointer.descends_from(hit, *panel))
            .map(|(_, marker)| group(marker))
    });
    state.hovered = drag.as_deref().is_some_and(TabDrag::dragging) || pointed_group.is_some();
    if mouse.just_pressed(MouseButton::Left)
        && let Some(id) = pointed_group
    {
        let previous = state.groups.owner();
        state.groups.focus(id);
        trace!(target: "eq_client_render::chat_focus", ?top, ?previous, owner = ?state.groups.owner(), "Chat frame pressed");
    }
    // A click on the game, anywhere outside the chat window, acts as any
    // click does and gives the keyboard back to the game; the line keeps
    // what was typed, which Enter brings back (Titanium per Adam, 10-19;
    // EQMac inferred, recording checklist 6.243).
    if typing.composing
        && !state.hovered
        && mouse.any_just_pressed([MouseButton::Left, MouseButton::Right])
    {
        typing.composing = false;
    }
    for TabButton(tab, id) in tabs.iter() {
        state.groups.select(*id, *tab);
    }
    // A window's recall goes with it (read R34 (h)).
    let ChatState { recall, groups, .. } = &mut *state;
    recall.retain(|window| groups.contains(window));
    // Resolve the physical press against the frontmost visible editor even
    // when both button edges arrive in one frame. Scripted control presses
    // carry Interaction directly and can occur away from the OS pointer.
    let clicked_editor = if let Some(top) = top.filter(|_| mouse.just_pressed(MouseButton::Left)) {
        input_box
            .iter()
            .find(|(entity, _, marker, bounds, visibility)| {
                pointer.descends_from(top, *entity)
                    || (pointed_group == Some(marker.0)
                        && visibility.is_none_or(|value| value.get())
                        && bounds.is_some_and(|(node, transform)| {
                            cursor.is_some_and(|at| node.contains_point(*transform, at))
                        }))
            })
    } else {
        input_box
            .iter()
            .find(|(_, value, ..)| value.is_changed() && **value == Interaction::Pressed)
    };
    if let Some((_, _, marker, ..)) = clicked_editor
        && state.groups.focus(marker.0)
    {
        typing.composing = true;
        typing.counting = false;
    }
    let send = send
        .iter()
        .next()
        .is_some_and(|Send(id)| state.groups.focus(*id));
    state.sync_draft_owner();
    // Local text fields keep their keys out of chat.
    if typing.color_hex
        || typing.counting
        || typing.map_search
        || typing.reporting
        || typing.editing_social
        || typing.map_label
        || typing.alarm
        || typing.notes
        || typing.contacts
        || typing.bazaar
        || typing.spell_search_claimed
    {
        keyboard.clear();
        paste.clear();
    }
    // A key command's words open the line before this frame's keys, which
    // type after them (T's `/tell `, R's reply).
    if let Some(words) = state.prefill.take() {
        typing.composing = true;
        state.draft.replace(&words);
    }
    let (events, ids): (Vec<_>, Vec<_>) = keyboard
        .read_with_id()
        .filter(|(event, id)| {
            !(typing.spell_search_captured(*id)
                || typing.escape_consumed && event.logical_key == Key::Escape)
        })
        .map(|(event, id)| (event.clone(), id))
        .unzip();
    let session = online.world().session_id();
    let qol = options
        .as_ref()
        .map_or_else(Settings::default, |options| options.options.qol);
    let mut submit =
        |state: &mut ChatState, typing: &mut crate::keys::Typing, index: Option<usize>| {
            if state.draft.text().trim().is_empty() {
                // Enter on an empty line closes the input, as in the official client.
                typing.composing = false;
            } else {
                // The program keeps the line as the box submits it, before
                // any command handling, so a refused line is kept too
                // (read R34 (c)); the installed password command is not
                // (eqstr 14193).
                state.remember_submitted(
                    messages
                        .as_deref()
                        .and_then(|messages| messages.argument_free(WITHHELD_FROM_RECALL)),
                );
                let scripted_submit = authored.as_ref().is_some_and(|authored| {
                    index.map_or(authored.left_button, |index| authored.typed(ids[index]))
                });
                if scripted_submit
                    && super::socials::Request::parse(state.draft.text().trim()).is_some()
                {
                    state.refuse("Use a named social step in a script.");
                } else {
                    let admission = if scripted_submit {
                        script.as_ref().and_then(|script| script.chat_admission())
                    } else {
                        None
                    };
                    let dispatch = outbox.for_script(admission);
                    submit_draft(state, typing, &mut online, &dispatch, &qol);
                }
            }
        };
    let empty = ButtonInput::default();
    let mut claimed = Vec::new();
    compose(
        &mut state,
        (&mut typing, &mut claimed),
        &events,
        keys.as_deref().unwrap_or(&empty),
        (clipboard.as_deref_mut(), &mut paste),
        session,
        |state, typing, index| submit(state, typing, Some(index)),
    );
    if send {
        paste.clear();
        submit(&mut state, &mut typing, None);
    }
    typing
        .chat_events
        .extend(claimed.into_iter().map(|index| ids[index]));
    for Latest(id) in latest.iter() {
        if let Some(tab) = state.groups.active(*id) {
            state.view_mut(*id, tab).follow = true;
        }
    }
    if wheel.pixels != 0.0
        && let Some((_, marker)) = wheel.surface.and_then(|surface| panels.get(surface).ok())
        && let Some(active) = state.groups.active(group(marker))
        && let Some((node, _)) = viewports
            .iter()
            .find(|(_, owner)| group(*owner) == group(marker))
        && !node.is_empty()
    {
        let maximum =
            ((node.content_size().y - node.size().y) * node.inverse_scale_factor()).max(0.0);
        let view = state.view_mut(group(marker), active);
        if view.follow {
            view.offset = maximum;
        }
        view.offset = (view.offset.min(maximum) - wheel.pixels).clamp(0.0, maximum);
        view.follow = view.offset >= maximum - 1.0;
    }
}

/// Keeps the keys typed into the chat line out of the game: a press the
/// line took is no fresh press for the bindings, even when Enter closes the
/// line in the same frame, and the key's repeats stay the line's until it is
/// let go or pressed afresh (seen as a digit typed in a /say reaching the
/// hotbar on a local run, 11-09).
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(super) fn capture(
    mut keyboard: MessageReader<KeyboardInput>,
    typing: Res<crate::keys::Typing>,
    mut physical: ResMut<ButtonInput<KeyCode>>,
    mut held: Local<HashSet<KeyCode>>,
) {
    let mut reset = HashSet::new();
    for (event, id) in keyboard.read_with_id() {
        let key = event.key_code;
        if typing.chat_events.contains(&id) {
            held.insert(key);
            reset.insert(key);
        } else if !event.state.is_pressed() {
            held.remove(&key);
        } else if !event.repeat {
            // A fresh press the line did not take is the game's.
            held.remove(&key);
            reset.remove(&key);
        }
    }
    for key in reset.iter().chain(held.iter()) {
        physical.reset(*key);
    }
}

/// Edit one chat draft with ordered modifier snapshots; clipboard input never
/// submits. Enter submits at its position in the batch, before later keys
/// decide whether the line or game owns them. Notes each press the line took.
fn compose(
    state: &mut ChatState,
    (typing, claimed): (&mut crate::keys::Typing, &mut Vec<usize>),
    events: &[KeyboardInput],
    keys: &ButtonInput<Key>,
    (mut clipboard, paste): (Option<&mut bevy::clipboard::Clipboard>, &mut paste::Paste),
    session: Option<u64>,
    mut submit: impl FnMut(&mut ChatState, &mut crate::keys::Typing, usize),
) {
    let modifiers = crate::keys::modifiers::snapshots(events, keys);
    for (index, (event, held)) in events.iter().zip(modifiers).enumerate() {
        if !event.state.is_pressed() {
            continue;
        }
        let chorded = crate::keys::modifiers::chorded(held);
        // A press the Titanium chat edit passes on to the key map stays the
        // game's, and the line does nothing with it.
        let types = event
            .text
            .as_ref()
            .is_some_and(|text| text.chars().any(|character| !character.is_control()));
        if typing.composing
            && crate::keys::passes_while_typing(event.key_code, held[0], held[2], types)
        {
            continue;
        }
        let opens = matches!(&event.logical_key, Key::Enter) && !event.repeat
            || matches!(&event.logical_key, Key::Character(value) if value.as_str() == "/");
        // A held Shift, Ctrl or Alt stays the game's as well.
        let modifier = matches!(
            event.logical_key,
            Key::Shift | Key::Control | Key::Alt | Key::Super | Key::Meta
        );
        if !modifier && (typing.composing || (opens && !chorded)) {
            claimed.push(index);
        }
        if chorded {
            if typing.composing
                && held[0]
                && !held[2]
                && !held[3]
                && matches!(&event.logical_key, Key::Character(key) if key.eq_ignore_ascii_case("v"))
                && let Some(clipboard) = clipboard.as_mut()
            {
                paste.request(clipboard.fetch_text(), session, state.draft.revision());
            }
            continue;
        }
        match &event.logical_key {
            Key::Enter => {
                // Holding Enter must not submit a newly opened line or
                // reopen one that this same held key just submitted.
                if !event.repeat {
                    if typing.composing {
                        paste.clear();
                        submit(state, typing, index);
                    } else {
                        typing.composing = true;
                    }
                }
            }
            Key::Escape if typing.composing => {
                typing.composing = false;
                typing.escape_consumed = true;
            }
            Key::Backspace if typing.composing => state.draft.backspace(),
            Key::Delete if typing.composing => state.draft.delete(),
            // Shift+Up and Shift+Down step through the window's sent lines,
            // once per press (read R34 (g); a held key's repeats do not
            // step, inferred, checklist 6.476). Plain Up and Down stay as
            // they were.
            Key::ArrowUp if typing.composing && held[1] => {
                if !event.repeat {
                    state.step_recall(true);
                }
            }
            Key::ArrowDown if typing.composing && held[1] => {
                if !event.repeat {
                    state.step_recall(false);
                }
            }
            // Tab and Shift+Tab step the line's tell or reply target
            // through the senders of tells received (Titanium's Cycle Reply
            // keys 125 and 126, kept on their defaults).
            Key::Tab if typing.composing => state.cycle_reply(!held[1]),
            Key::ArrowLeft if typing.composing => state.draft.left(),
            Key::ArrowRight if typing.composing => state.draft.right(),
            Key::Home if typing.composing => state.draft.home(),
            Key::End if typing.composing => state.draft.end(),
            // A slash opens the line with only itself typed, so a command is
            // one keystroke away, as in the official client (Titanium checked;
            // EQMac inferred, recording checklist 6.241). A line left with
            // Escape gives way to it, as Enter alone brings that line back.
            Key::Character(value) if !typing.composing && value.as_str() == "/" => {
                typing.composing = true;
                state.draft.replace("/");
            }
            // The line types what the key types, as the window reports it:
            // the space bar is a named key, not a character. Chords are
            // handled above using their event-time modifiers.
            _ if typing.composing => {
                state
                    .draft
                    .insert_text(event.text.as_deref().unwrap_or_default());
            }
            _ => (),
        }
    }
    if paste
        .apply(&mut state.draft, typing.composing, session)
        .is_err()
    {
        state.refuse("Could not read clipboard text.");
    }
}

/// The player's chat color overrides and the font used by the skinned chat.
#[derive(Resource, Default)]
pub(super) struct ChatLook {
    /// Each kind of text's colour, by the kind's number
    /// (`eq_client_core::chat::color_kind`).
    colors: std::collections::BTreeMap<u16, [u8; 3]>,
    /// The main chat window's font, by the client's font number.
    font: Option<u8>,
}

impl ChatLook {
    /// The local colour for a server-supplied message type, where known.
    pub(super) fn message_color(&self, message_type: u32) -> Option<[u8; 3]> {
        let raw = u16::try_from(message_type).ok();
        if let Some(&color) = raw.and_then(|raw| self.colors.get(&raw)) {
            return Some(color);
        }
        if let Some(slot) = palette::user_type(message_type) {
            return self
                .colors
                .get(&slot)
                .copied()
                .or_else(|| palette::rgb(slot));
        }
        raw.and_then(consider_rgb)
    }

    /// A line's colour comes from its type or, where that has no colour,
    /// from its channel. Fixed consider colours also work in bare chat.
    fn color(&self, line: &ChatLine) -> Color {
        let [red, green, blue] = line
            .message_type
            .and_then(|kind| self.message_color(kind))
            .or_else(|| {
                eq_client_core::chat::color_kind(line.channel)
                    .and_then(|kind| self.message_color(u32::from(kind)))
            })
            .unwrap_or_else(|| channel_rgb(line.channel));
        Color::srgb_u8(red, green, blue)
    }
}

/// Display default for an editable chat kind when the installation supplies no color.
pub(crate) fn user_color_fallback(kind: u16) -> [u8; 3] {
    kind.checked_add(255)
        .and_then(palette::rgb)
        .unwrap_or([255; 3])
}

/// Titanium's fixed chat colors for the types used by consider summaries.
/// `eqgame.exe` 0x491e30 converts native NPC categories to chat types.
/// The fixed palette at 0x4f2bbe resolves those types and the gray extension.
const fn consider_rgb(kind: u16) -> Option<[u8; 3]> {
    match kind {
        2 => Some([0, 128, 0]),
        4 => Some([0, 64, 255]),
        6 => Some([128, 128, 128]),
        10 => Some([224, 224, 224]),
        13 => Some([240, 0, 0]),
        15 => Some([240, 240, 0]),
        18 => Some([0, 240, 240]),
        _ => None,
    }
}

/// Keeps whether the same refusal is said again however soon in step with
/// the options ([`Fix::QuietRepeats`]).
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(super) fn follow_options(
    options: Res<super::options::OptionsState>,
    mut state: ResMut<ChatState>,
) {
    if state.tells.enabled != options.options.tell_windows {
        state.tells.enabled = options.options.tell_windows;
        if !state.tells.enabled {
            state.close_tells();
        }
    }
    let says = !options.options.qol.on(Fix::QuietRepeats);
    if state.refusals.says_repeats != says {
        state.refusals.says_repeats = says;
    }
}

/// Reads the chat's colours and font from the official settings again when
/// the character or world changes, and only then.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(super) fn look(
    profile: Res<super::profile_files::Profile>,
    settings: Res<super::ViewerSettings>,
    options: Res<super::options::OptionsState>,
    mut look: ResMut<ChatLook>,
) {
    if !profile.is_changed() && !options.is_changed() {
        return;
    }
    let current = profile.names();
    let official = settings.0.official_settings();
    let mut colors: std::collections::BTreeMap<u16, [u8; 3]> = official
        .as_ref()
        .map(|official| official.text_colors().into_iter().collect())
        .unwrap_or_default();
    // What `/usercolor` and `/chatfontsize` set wins over the
    // installation's (6.525).
    // A kind's number is the installation's `User_<n>`, the chat kind
    // n + 255; kind 0 has no slot (the program writes kind - 1).
    for (kind, color) in options.options.user_colors.iter().enumerate() {
        let slot = u16::try_from(kind)
            .ok()
            .filter(|kind| *kind >= 1)
            .and_then(|kind| kind.checked_add(255));
        if let (Some(slot), Some(color)) = (slot, color) {
            colors.insert(slot, *color);
        }
    }
    let font = options.options.chat_font_size.or_else(|| {
        current
            .zip(official)
            .and_then(|((character, world), official)| official.chat_font(character, world))
    });
    if look.colors != colors || look.font != font {
        look.colors = colors;
        look.font = font;
    }
}

/// Keeps the shown lines in step with the active tab's history.
#[allow(
    clippy::too_many_arguments,
    clippy::needless_pass_by_value,
    clippy::too_many_lines,
    clippy::type_complexity
)] // Bevy keeps disjoint UI queries explicit; one refresh owns the coherent chat view.
pub(super) fn refresh(
    mut commands: Commands,
    mut state: ResMut<ChatState>,
    typing: Res<crate::keys::Typing>,
    mut contents: Query<(
        Entity,
        &mut Content,
        Option<&Children>,
        Option<&InGroup>,
        Option<&ComputedNode>,
    )>,
    rendered: Query<(Option<&LineId>, Has<Placeholder>)>,
    mut labels: Query<(&TabLabel, &mut Text, &mut TextColor, Has<Bare>), Without<InputLabel>>,
    mut buttons: Query<
        (
            &TabButton,
            &Interaction,
            &mut BackgroundColor,
            &mut BorderColor,
        ),
        (Without<InputBox>, Without<Bare>),
    >,
    mut input_labels: Query<
        (&mut Text, Has<Bare>, Option<&InGroup>),
        (With<InputLabel>, Without<TabLabel>),
    >,
    mut input_boxes: Query<
        (&mut BorderColor, Option<&InGroup>),
        (With<InputBox>, Without<TabButton>, Without<Bare>),
    >,
    (look, options): (Option<Res<ChatLook>>, Res<super::options::OptionsState>),
    (online, messages): (
        Res<super::online::OnlineState>,
        Option<Res<crate::hud::messages::Messages>>,
    ),
) {
    let revision = state.history.revision();
    let ChatState {
        groups,
        views,
        tells,
        ..
    } = &mut *state;
    for (_, _, _, marker, node) in &contents {
        if node.is_some_and(ComputedNode::is_empty) {
            continue;
        }
        let id = group(marker);
        if groups.conversation(id).is_some() {
            let view = tells.views.entry(id).or_default();
            if view.follow {
                view.seen = revision;
            }
            continue;
        }
        let Some(group) = groups.get(id) else {
            continue;
        };
        let Some(active) = group.active else { continue };
        if views.entry(active).or_default().follow {
            if active == ChatTab::All {
                for &tab in &group.tabs {
                    views.entry(tab).or_default().seen = revision;
                }
            } else {
                views.entry(active).or_default().seen = revision;
            }
        }
    }
    for (TabLabel(tab, id), mut text, mut color, bare) in &mut labels {
        // A skinned tab has no fill to show it is the one shown: its words
        // are lit instead.
        let wanted = if bare && Some(*tab) == state.groups.active(*id) {
            theme::INK_BRIGHT
        } else {
            theme::INK
        };
        if color.0 != wanted {
            color.0 = wanted;
        }
        if let Some((peer, _)) = state.groups.conversation(*id) {
            if text.0 != peer {
                peer.clone_into(&mut text.0);
            }
            continue;
        }
        let seen = state.views.get(tab).copied().unwrap_or_default().seen;
        let unread = state.history.unread(*tab, seen);
        let label = if unread == 0 {
            tab.label().to_owned()
        } else {
            format!(
                "{} {}",
                tab.label(),
                if unread > 99 {
                    "99+".into()
                } else {
                    unread.to_string()
                }
            )
        };
        if text.0 != label {
            text.0 = label;
        }
    }
    for (TabButton(tab, id), interaction, mut background, mut border) in &mut buttons {
        let active = Some(*tab) == state.groups.active(*id);
        background.0 = theme::button(true, active, *interaction);
        *border = BorderColor::all(if active {
            theme::EDGE_HOVER
        } else {
            theme::EDGE
        });
    }
    for (mut text, bare, marker) in &mut input_labels {
        let id = group(marker);
        let owner = state.groups.owner() == id;
        let wanted = if owner && typing.composing {
            state.draft.marked()
        } else if owner && !state.draft.text().is_empty() {
            state.draft.text().to_owned()
        } else if bare || state.groups.active(id).is_none() {
            String::new()
        } else {
            "Press Enter to chat".into()
        };
        if text.0 != wanted {
            text.0 = wanted;
        }
    }
    for (mut border, marker) in &mut input_boxes {
        *border = BorderColor::all(
            if typing.composing && state.groups.owner() == group(marker) {
                theme::FOCUS
            } else {
                theme::EDGE
            },
        );
    }
    // Each group only lays out its active tab's lines.
    // Color overrides and the skinned font may arrive after the first lines.
    let restyled = look.as_ref().is_some_and(Res::is_changed);
    // Lines drawn with their times, or without, are drawn again once the
    // player turns the times on or off.
    let times = options.options.qol.on(Fix::ShowTimesInChat);
    for (column, mut content, children, marker, _) in &mut contents {
        let Some(active) = state.groups.active(group(marker)) else {
            if content.tab.take().is_some() {
                commands.entity(column).despawn_children();
            }
            continue;
        };
        if restyled {
            content.tab = None;
        }
        if content.times != times {
            content.times = times;
            content.tab = None;
        }
        let id = group(marker);
        let cleared = state.view(id, active).cleared;
        if content.cleared != cleared {
            content.cleared = cleared;
            content.tab = None;
        }
        let children = if content.tab == Some(active) {
            if content.revision == revision {
                continue;
            }
            children
        } else {
            commands.entity(column).despawn_children();
            content.tab = Some(active);
            None
        };
        content.revision = revision;
        let mut lines = state.history.arrivals(active);
        let conversation = state.groups.conversation(id);
        lines.retain(|arrival| {
            arrival.id > cleared
                && conversation.is_none_or(|(peer, first)| {
                    arrival.id >= first
                        && tell_peer(arrival.line)
                            .is_some_and(|name| name.eq_ignore_ascii_case(peer))
                })
        });
        // A line reads in its log's words, which tell the player's own
        // speech from others'.
        let player = online
            .world()
            .player()
            .map_or("", |player| player.name.as_str());
        sync_lines(
            &mut commands,
            (column, content.bare),
            children,
            (&lines, look.as_deref(), times),
            (player, messages.as_deref()),
            &rendered,
        );
    }
}

/// Brings the shown lines up to the history: lines it let go are dropped and new
/// ones appended, so a busy channel never lays its kept lines out again.
fn sync_lines(
    commands: &mut Commands,
    (column, bare): (Entity, bool),
    children: Option<&Children>,
    (lines, look, times): (&[Arrival], Option<&ChatLook>, bool),
    reading: (&str, Option<&crate::hud::messages::Messages>),
    rendered: &Query<(Option<&LineId>, Has<Placeholder>)>,
) {
    let kept: HashSet<u64> = lines.iter().map(|arrival| arrival.id).collect();
    let mut newest = 0;
    let mut placeholder = None;
    for &child in children.into_iter().flatten() {
        match rendered.get(child) {
            Ok((Some(LineId(id)), _)) if kept.contains(id) => newest = newest.max(*id),
            Ok((Some(_), _)) => commands.entity(child).despawn(),
            Ok((None, true)) => placeholder = Some(child),
            _ => (),
        }
    }
    match (placeholder, lines.is_empty()) {
        (Some(placeholder), false) => commands.entity(placeholder).despawn(),
        (None, true) if !bare => {
            commands.entity(column).with_child((
                Placeholder,
                Text::new("No messages in this channel yet."),
                theme::font(Size::Label),
                TextColor(theme::INK),
            ));
        }
        _ => (),
    }
    let size = look
        .filter(|_| bare)
        .and_then(|look| look.font)
        .map_or(Size::Label, |font| super::skinned::font(Some(font)));
    // History ids only grow, so every line newer than the last one shown is new.
    commands.entity(column).with_children(|parent| {
        for arrival in lines.iter().filter(|arrival| arrival.id > newest) {
            spawn_line(parent, arrival, (look, times, size), reading);
        }
    });
}

/// Appends one chat line in the official client's words, as its log
/// writes it without the time (`logs::shown`) unless the player wants the
/// time ([`Fix::ShowTimesInChat`]), with item and web links clickable; in its
/// channel's colour, the player's and in the player's font where the chat
/// has them.
fn spawn_line(
    parent: &mut ChildSpawnerCommands,
    &Arrival { id, at, line }: &Arrival,
    (look, times, size): (Option<&ChatLook>, bool, Size),
    (player, messages): (&str, Option<&crate::hud::messages::Messages>),
) {
    let color = look.map_or_else(|| ChatLook::default().color(line), |look| look.color(line));
    let mut message = crate::logs::shown(line, player, messages);
    if times {
        stamp(&mut message, at);
    }
    if message.item_links.is_empty() && !links::contains_url(&message.text) {
        parent.spawn((
            LineId(id),
            Text::new(message.text),
            theme::font(size),
            TextColor(color),
            Node {
                width: percent(100),
                flex_shrink: 0.0,
                ..default()
            },
        ));
    } else {
        let arrival = (line.source == Source::Server).then_some(id);
        let message = super::items::spawn_message(parent, &message, arrival, color, size);
        parent.commands().entity(message).insert(LineId(id));
    }
}

/// Starts a line's words with the time it arrived, by the computer's clock,
/// as the chat log writes the time of day ([`Fix::ShowTimesInChat`]); its
/// item links move along with the words.
fn stamp(message: &mut Message, at: jiff::civil::DateTime) {
    let time = at.strftime("[%H:%M:%S] ").to_string();
    for link in &mut message.item_links {
        link.text_start += time.len();
        link.text_end += time.len();
    }
    message.text.insert_str(0, &time);
}

/// Why a draft did not go: a mistake in it, or a refusal, which the outbox
/// says itself. The chat says either as a system line.
enum Unsent {
    Mistake(String),
    Refused,
}

impl From<String> for Unsent {
    fn from(mistake: String) -> Self {
        Self::Mistake(mistake)
    }
}

impl From<crate::outbox::Refusal> for Unsent {
    fn from(_: crate::outbox::Refusal) -> Self {
        Self::Refused
    }
}

/// The installed client's password command, which the program keeps out of
/// a chat window's recall by its first four characters (read R34 (b)).
const WITHHELD_FROM_RECALL: u32 = 14193;

fn submit_draft(
    state: &mut ChatState,
    typing: &mut crate::keys::Typing,
    online: &mut super::online::OnlineState,
    outbox: &crate::outbox::Outbox,
    qol: &Settings,
) {
    let result = (|| -> Result<(), Unsent> {
        if state.draft.has_links() {
            active_link_admission(online.world()).map_err(str::to_owned)?;
            state.admit_links(online);
        }
        if state.draft.has_links() {
            let world = online.world();
            let wire = state.editor_line(&state.draft.encoded());
            let active = state
                .groups
                .active(state.groups.owner())
                .unwrap_or_default();
            let Some(mut wire) = crate::commands::spelled(wire.trim()) else {
                say_unknown(wire.trim(), world, state);
                return Ok(());
            };
            match targeted(&wire, world) {
                Some(Targeted::Tell(line)) => wire = line?.into(),
                // A link has no part in `/whotarget`'s listing; it lists
                // as typed without one.
                Some(Targeted::Who(filter)) => {
                    state.zone_who = Some(filter?);
                    return Ok(());
                }
                Some(Targeted::Say(line)) => {
                    state.targeted_line = Some(line);
                    return Ok(());
                }
                Some(Targeted::Nothing) => return Ok(()),
                None => (),
            }
            let message = linked_outbound(
                active,
                &wire,
                world.generation(),
                online.chat_link_expansion,
            )?;
            outbox.send(world, ClientCommand::SendChat(message))?;
            return Ok(());
        }
        let line = state.editor_line(state.draft.text().trim());
        let active = state
            .groups
            .active(state.groups.owner())
            .unwrap_or_default();
        submit_line(&line, active, state, online, outbox, qol)
    })();
    match result {
        Ok(()) => {
            state.draft.clear();
            // Sent lines return the keyboard to the game, and the chat to its
            // newest line; a line sent says nothing more.
            typing.composing = false;
            if let Some(active) = state.groups.active(state.groups.owner()) {
                let owner = state.groups.owner();
                state.view_mut(owner, active).follow = true;
            }
        }
        // The draft stays, to mend and send again. Each line typed is
        // answered, however soon the same one comes again.
        Err(Unsent::Mistake(mistake)) => state.history.push(system_line(mistake)),
        // The draft stays, to send again.
        Err(Unsent::Refused) => (),
    }
}

/// Sends a typed petition, bug report or feedback, or says why not.
fn typed_report(
    asked: &super::reports::Asked,
    online: &super::online::OnlineState,
    outbox: &crate::outbox::Outbox,
    state: &mut ChatState,
) -> Result<(), Unsent> {
    use super::reports::Answer;
    let world = online.world();
    let stamp = outbox.stamp(world)?;
    match super::reports::answer(asked, world, stamp)? {
        Answer::Send(command, echo) => {
            let kind = super::reports::echo_kind(&command);
            outbox.send(world, *command)?;
            state.report_echo.remember(kind, echo);
        }
        Answer::Say(line) => state.report_lines.push(line),
        Answer::Open(report) => state.report_window = Some(report),
        Answer::Ticket(action) => state.petition_window.push(action),
        Answer::Nothing => {}
    }
    Ok(())
}

/// Says the Titanium program's line for a slash word with no command for
/// this player (read R49-33 a, 0x498b78, checklist 6.634), where the
/// program says it.
fn say_unknown(line: &str, world: &eq_client_core::world::ClientWorld, state: &mut ChatState) {
    if crate::commands::unknown(line, world) {
        state.report_lines.push(super::reports::ReportLine::new(
            crate::commands::UNKNOWN_LINE,
            crate::commands::UNKNOWN_COLOUR,
            crate::commands::UNKNOWN_WORDS,
        ));
    }
}

/// Apply an ordinary typed line without changing the chat editor or focus.
fn submit_line(
    line: &str,
    active: ChatTab,
    state: &mut ChatState,
    online: &mut super::online::OnlineState,
    outbox: &crate::outbox::Outbox,
    qol: &Settings,
) -> Result<(), Unsent> {
    if request_find(line, state, online.world(), outbox) {
        return Ok(());
    }
    // A word that resolves to nothing gets the program's line (6.634).
    let Some(command) = crate::commands::spelled(line) else {
        say_unknown(line, online.world(), state);
        return Ok(());
    };
    if crate::commands::help::request(&command, state, online.world()) {
        return Ok(());
    }
    let admission = online.world().session_id();
    if let Some(password) = super::safe_lock::typed(&command) {
        super::safe_lock::run(password, state, admission);
        return Ok(());
    }
    // A `;` line and a bare `/quit` or `/exit` wait for the lock to go.
    if super::safe_lock::locked(state, admission)
        && (command.trim_start().starts_with(';')
            || matches!(departure_request(&command), Some(Ok(_))))
    {
        state.report_lines.push(super::safe_lock::LOCKED);
        return Ok(());
    }
    if super::view_words::run(&command, state) {
        return Ok(());
    }
    if super::net_stats::typed(&command) {
        super::net_stats::run(state, online.ping);
        return Ok(());
    }
    if let Some(result) = super::combat::request(&command, state, online.world(), outbox) {
        return result.map_err(Unsent::Mistake);
    }
    if let Some(result) = crate::cast_loot::request(&command, state, online.world(), outbox) {
        return result.map_err(Unsent::Mistake);
    }
    // A report to the staff goes from a typed line, whoever types it: the
    // keyboard, a social or a script's `slash` step (6.511).
    if let Some(asked) = super::reports::Asked::typed(&command) {
        return typed_report(&asked, online, outbox, state);
    }
    match targeted(&command, online.world()) {
        Some(Targeted::Tell(line)) => {
            return submit_line(&line?, active, state, online, outbox, qol);
        }
        Some(Targeted::Who(filter)) => {
            state.zone_who = Some(filter?);
            return Ok(());
        }
        Some(Targeted::Say(line)) => {
            state.targeted_line = Some(line);
            return Ok(());
        }
        Some(Targeted::Nothing) => return Ok(()),
        None => (),
    }
    if let Some(contacts) = super::contacts::Command::typed(&command) {
        return contacts_command(contacts, active, state, online, outbox, qol);
    }
    if let Some(sharing) = super::sharing::Command::typed(&command) {
        state.script_requests.sharing = outbox.script_world(online.world());
        state.sharing_asked = Some(sharing);
        return Ok(());
    }
    if super::motion::FollowAsked::typed(&command) {
        state.script_requests.follow = outbox.script_world(online.world());
        state.follow_asked = Some(super::motion::FollowAsked);
        return Ok(());
    }
    if let Some(option) = super::tracking::TrackOption::typed(&command) {
        state.track_option = Some(option);
        return Ok(());
    }
    if let Some(request) = departure_request(&command) {
        state.departure = Some(request?);
        state.socials.stop = true;
        return Ok(());
    }
    if let Some(request) =
        client_request_in_scope(&command, state, outbox.script_world(online.world()))
    {
        return Ok(request?);
    }
    if let Some(result) = super::pet::target_command(&command, online, outbox) {
        state.pet_targeted = Some(result?);
        return Ok(());
    }
    if let Some(commands) = game_commands(&command, online, outbox, qol) {
        for command in commands? {
            send_game(online, outbox, command)?;
        }
        if let Some(to) = camp_destination(&command) {
            online.camp_to(to);
            state.socials.stop = true;
        }
        return Ok(());
    }
    let message = outbound(active, &command)?;
    outbox.send(online.world(), ClientCommand::SendChat(message))?;
    Ok(())
}

/// Runs a contacts command: `/reply` as a tell to the latest teller,
/// `/rtarget` as a `/target` of them, the lists' toggles and listings for
/// their answer, and `/who all friends` to the world.
fn contacts_command(
    command: super::contacts::Command,
    active: ChatTab,
    state: &mut ChatState,
    online: &mut super::online::OnlineState,
    outbox: &crate::outbox::Outbox,
    qol: &Settings,
) -> Result<(), Unsent> {
    use super::contacts::{Asked, Command};
    let latest = state.contacts.lists.replies.latest().map(str::to_owned);
    match command {
        Command::Reply(words) => match latest {
            Some(name) => {
                return submit_line(
                    &format!("/tell {name} {words}"),
                    active,
                    state,
                    online,
                    outbox,
                    qol,
                );
            }
            None => state.contacts.asked = Some(Asked::NoReply),
        },
        Command::ReplyTarget => match latest {
            Some(name) => {
                state.script_requests.target = outbox.script_world(online.world());
                state.requested_target = Some(name);
            }
            None => state.contacts.asked = Some(Asked::NoReplyTarget),
        },
        Command::Friends(name) => state.contacts.asked = Some(Asked::Friends(name)),
        Command::Ignore(name) => state.contacts.asked = Some(Asked::Ignore(name)),
        Command::WhoFriends => {
            let session_id = outbox.stamp(online.world())?.session_id;
            // The request cannot carry an empty list, and what the official
            // client says then is not read (recording checklist 6.412).
            if state.contacts.lists.friends.names().is_empty() {
                state
                    .history
                    .push(system_line(Said::own("Your friends list is empty.")));
                return Ok(());
            }
            outbox.send(
                online.world(),
                ClientCommand::Who(Stamp::now(session_id).on(WhoCommand::Friends {
                    names: state.contacts.lists.friends.names().to_vec(),
                })),
            )?;
        }
    }
    Ok(())
}

/// Run one line exactly as the chat line runs a typed one: a social's line
/// or a script's `slash` step, so each meets the same rules (paces, queries,
/// camp and departures) as the keyboard.
pub(super) fn submit_typed_line(
    line: &str,
    chat: &mut ChatState,
    online: &mut super::online::OnlineState,
    outbox: &crate::outbox::Outbox,
    qol: &Settings,
) -> Result<(), String> {
    submit_line(line, ChatTab::All, chat, online, outbox, qol).map_err(|error| match error {
        Unsent::Mistake(reason) => reason,
        Unsent::Refused => "The session refused the command.".into(),
    })
}

/// These local commands never go through chat, the game queue, or camp.
fn departure_request(input: &str) -> Option<Result<super::login::Departure, String>> {
    use super::login::Departure;
    let command = input.strip_prefix('/')?;
    let (name, words) = command
        .split_once(char::is_whitespace)
        .unwrap_or((command, ""));
    let (destination, command) = match name.to_ascii_lowercase().as_str() {
        "ex" | "exi" | "exit" => (Departure::Desktop, "/exit"),
        "q" | "qu" | "qui" | "quit" => (Departure::Login, "/quit"),
        _ => return None,
    };
    Some(if words.trim().is_empty() {
        Ok(destination)
    } else {
        Err(format!("Use {command} without arguments"))
    })
}

/// Sends a game slash command for scripts and buttons; ordinary chat is
/// never sent this way.
pub(super) fn submit_game_command(
    input: &str,
    online: &mut super::online::OnlineState,
    outbox: &crate::outbox::Outbox,
    qol: &Settings,
) -> Result<(), String> {
    let Some(input) = crate::commands::spelled(input) else {
        return Ok(());
    };
    let input = input.as_ref();
    // Scripts and buttons say the line through [`run_game_command`].
    if let Some(result) = super::pet::target_command(input, online, outbox) {
        return result.map(|_| ());
    }
    let commands = game_commands(input, online, outbox, qol)
        .ok_or_else(|| format!("{input} is not a game command"))??;
    for command in commands {
        send_game(online, outbox, command).map_err(|refusal| refusal.text().to_owned())?;
    }
    if let Some(to) = camp_destination(input) {
        online.camp_to(to);
    }
    Ok(())
}

/// Sends a game command. `/stoptracking` also closes the track window as it
/// stops (read R14 section 2).
fn send_game(
    online: &mut super::online::OnlineState,
    outbox: &crate::outbox::Outbox,
    command: ClientCommand,
) -> Result<(), crate::outbox::Refusal> {
    let stops_tracking = matches!(
        command,
        ClientCommand::Skill(Stamped {
            command: SkillCommand::Track {
                action: eq_client_core::tracking::TrackAction::Stop,
                ..
            },
            ..
        })
    );
    outbox.send(online.world(), command)?;
    if stops_tracking {
        online.close_track_window();
    }
    Ok(())
}

/// Runs a button's or a hotbutton's game slash command, as typing it would;
/// a refusal shows in the chat once, though the outbox says it too
/// (`outbox::show`).
pub(super) fn run_game_command(
    command: &str,
    online: &mut super::online::OnlineState,
    outbox: &crate::outbox::Outbox,
    chat: &mut ChatState,
    qol: &Settings,
) {
    if request_find(command, chat, online.world(), outbox) {
        return;
    }
    let Some(command) = crate::commands::spelled(command) else {
        say_unknown(command, online.world(), chat);
        return;
    };
    let command = command.as_ref();
    if let Some(result) = super::combat::request(command, chat, online.world(), outbox) {
        if let Err(reason) = result {
            chat.refuse(reason);
        }
        return;
    }
    if let Some(result) = crate::cast_loot::request(command, chat, online.world(), outbox) {
        if let Err(reason) = result {
            chat.refuse(reason);
        }
        return;
    }
    if let Some(request) = super::piloting::typed(command) {
        chat.script_requests.boat = outbox.script_world(online.world());
        match request {
            Ok(intent) => chat.boat_asked = Some(intent),
            Err(reason) => chat.refuse(reason),
        }
        return;
    }
    if super::motion::FollowAsked::typed(command) {
        chat.script_requests.follow = outbox.script_world(online.world());
        chat.follow_asked = Some(super::motion::FollowAsked);
        return;
    }
    if let Some(option) = super::tracking::TrackOption::typed(command) {
        chat.track_option = Some(option);
        return;
    }
    if let Some(result) = super::pet::target_command(command, online, outbox) {
        match result {
            Ok(targeted) => chat.pet_targeted = Some(targeted),
            Err(reason) => chat.refuse(reason),
        }
        return;
    }
    // A chat channel command on a button goes as typed (checklist 6.509).
    if let Some(asked) = super::chat_channels::typed(command) {
        match asked {
            Ok(words) => chat.channel_asked.push(words),
            // This client's usage words, in the program's colour for its
            // own (R49-12 e).
            Err(reason) => chat.refuse(Said::own(reason).typed(super::chat_channels::PLAIN_COLOUR)),
        }
        return;
    }
    match submit_game_command(command, online, outbox, qol) {
        Ok(()) if camp_destination(command).is_some() => chat.socials.stop = true,
        Ok(()) => (),
        Err(reason) => chat.refuse(reason),
    }
}

/// A slash command the client answers itself, noted for the system that
/// answers it: `/target Name`, a plain `/who`, `/loc`, `/time`, `/log`,
/// `/shownames`, `/uiscale`, `/loadskin`, guild requests, `/follow` or
/// `/raidwindow`. None for any other line.
#[cfg(test)]
pub(super) fn client_request(input: &str, state: &mut ChatState) -> Option<Result<(), String>> {
    client_request_in_scope(input, state, None)
}

/// An ask a system answers later, kept with the words typed after its
/// command; true when the line was one.
fn word_asked(input: &str, state: &mut ChatState) -> bool {
    if let Some(words) = super::shield::typed(input) {
        state.shield_words = Some(words);
        return true;
    }
    if let Some(words) = command_words(input, "doability") {
        state.doability = Some(words.to_owned());
        return true;
    }
    if let Some(words) = command_words(input, "hidecorpses") {
        state.hide_corpses = Some(words.to_owned());
        return true;
    }
    if command_words(input, "autoinventory").is_some() {
        state.autoinventory = Some(crate::inventory::auto::Asked);
        return true;
    }
    if let Some(words) = command_words(input, "memspellset") {
        state.spell_set_asked = Some(words.to_owned());
        return true;
    }
    if let Some(words) = command_words(input, "melody") {
        state.melody_asked = Some(words.to_owned());
        return true;
    }
    if let Some(words) = command_words(input, "lootnodrop") {
        state.loot_no_drop = Some(words.to_owned());
        return true;
    }
    if let Some(words) = command_words(input, "discipline") {
        state
            .disciplines
            .push(super::disciplines::Asked::Typed(words.to_owned()));
        return true;
    }
    if let Some((emote, words)) = emote_words(input) {
        state.emotes.push((emote.case, words.to_owned()));
        return true;
    }
    false
}

/// A typed command that only shows one of this client's own windows or
/// toggles its log, sending nothing; false for any other line.
fn window_asked(input: &str, state: &mut ChatState) -> bool {
    if state.bazaar.titanium && typed_command(input, "/bazaar") {
        state.bazaar.pending = true;
    } else if typed_command(input, "/filter") {
        // `/filter` reads no words and sends nothing: it shows the Options
        // window on its filter page (eqgame.exe 0x46a245, read R49-2a).
        state.filter_page = Some(FilterPage);
    } else if input.eq_ignore_ascii_case("/log") {
        state.log_toggle = true;
    } else {
        return false;
    }
    true
}

/// `/outputfile` and `/note`, which only read and write this client's
/// files, and `/facepick` and `/mp3`, which send nothing: true when the
/// line is one, kept for its answer.
fn local_files(input: &str, state: &mut ChatState) -> bool {
    if super::music_player::is_typed(input) {
        state.mp3_asked = Some(input.to_owned());
        return true;
    }
    if super::face_pick::typed(input) {
        state.face_pick_asked = Some(super::face_pick::Asked);
        return true;
    }
    if let Some(asked) = super::output_file::Asked::typed(input) {
        state.output_file_asked = Some(asked);
        return true;
    }
    if let Some(asked) = super::player_notes::Asked::typed(input) {
        state.note_asked = Some(asked);
        return true;
    }
    false
}

pub(super) fn client_request_in_scope(
    input: &str,
    state: &mut ChatState,
    scope: Option<crate::script::ExpectedWorld>,
) -> Option<Result<(), String>> {
    // They change only this client, so a script's are run as typed.
    if let Some(setting) = super::local_settings::LocalSetting::typed(input) {
        let tab = state
            .groups
            .active(state.groups.owner())
            .unwrap_or(ChatTab::All);
        state.local_setting = Some((setting, tab));
        return Some(Ok(()));
    }
    if let Some(request) = super::socials::Request::parse(input) {
        return Some(request.and_then(|request| state.queue_social(request, None)));
    }
    if let Some(request) = super::piloting::typed(input) {
        state.script_requests.boat = scope;
        return Some(request.map(|intent| state.boat_asked = Some(intent)));
    }
    if let Some(request) = target_request(input) {
        return Some(request.map(|name| {
            state.script_requests.target = scope;
            state.requested_target = Some(name);
        }));
    }
    if let Some(asked) = super::raid::details::Asked::typed(input) {
        state.queue_raid(asked, scope);
        return Some(Ok(()));
    }
    if let Some(guild) = super::guild::Command::typed(input) {
        state.script_requests.guild = scope;
        state.guild_asked = Some(guild);
        return Some(Ok(()));
    }
    if let Some(words) = super::surname::typed(input) {
        state.script_requests.surname = scope;
        state.surname_asked = Some(words);
        return Some(Ok(()));
    }
    if let Some(words) = super::languages::typed(input) {
        state.language_asked = Some(words);
        return Some(Ok(()));
    }
    if super::motion::FollowAsked::typed(input) {
        state.script_requests.follow = scope;
        state.follow_asked = Some(super::motion::FollowAsked);
        return Some(Ok(()));
    }
    if let Some(asked) = super::fastdrop::Asked::typed(input) {
        state.fastdrop_asked = Some(asked);
        return Some(Ok(()));
    }
    if super::motd::typed(input) {
        state.motd_asked = Some(super::motd::Asked);
        return Some(Ok(()));
    }
    if local_files(input, state) {
        return Some(Ok(()));
    }
    if let Some(asked) = super::whereabouts::Asked::typed(input) {
        state.asked = Some(asked);
        return Some(Ok(()));
    }
    if let Some(asked) = super::slash::Asked::typed(input) {
        state.slash = Some(asked);
        return Some(Ok(()));
    }
    if let Some(words) = command_words(input, "assist").filter(|words| !words.trim().is_empty()) {
        state.assist_words = Some(words.trim().to_owned());
        return Some(Ok(()));
    }
    if let Some(asked) = super::chat_channels::typed(input) {
        return Some(asked.map(|words| state.channel_asked.push(words)));
    }
    if word_asked(input, state) {
        return Some(Ok(()));
    }
    if let Some(request) = zone_who_request(input) {
        return Some(request.map(|filter| state.zone_who = Some(filter)));
    }
    if window_asked(input, state) {
        return Some(Ok(()));
    }
    if let Some(request) = super::skin::LoadSkin::typed(input) {
        state.load_skin = Some(request);
        return Some(Ok(()));
    }
    // The Raid window opens or closes whatever words follow; what the
    // official client does with them is unread (checklist 6.413).
    if typed_command(input, "/raidwindow") {
        state.toggled = Some(super::windows::WindowId::Raid);
        return Some(Ok(()));
    }
    if let Some(request) = crate::device_pixels::typed(input) {
        return Some(request.map(|percent| state.ui_scale = Some(percent)));
    }
    let (command, word) = input.split_once(' ').unwrap_or((input, ""));
    if command.eq_ignore_ascii_case("/shownames") {
        use eq_client_core::names::ShowNames;
        match ShowNames::parse(word) {
            Some(level) => state.show_names = Some(level),
            None => state.show_names_usage = true,
        }
        return Some(Ok(()));
    }
    None
}

/// The social emote a line runs, by its command's name as the command
/// table spells it, and the words after it.
fn emote_words(input: &str) -> Option<(&'static eq_client_core::emotes::Emote, &str)> {
    let command = input.strip_prefix('/')?;
    let (typed, words) = command
        .split_once(char::is_whitespace)
        .unwrap_or((command, ""));
    Some((
        eq_client_core::emotes::named(&typed.to_ascii_lowercase())?,
        words,
    ))
}

/// The words after `/NAME` when the line is that command, in any case.
fn command_words<'a>(input: &'a str, name: &str) -> Option<&'a str> {
    let command = input.strip_prefix('/')?;
    let (typed, words) = command
        .split_once(char::is_whitespace)
        .unwrap_or((command, ""));
    typed.eq_ignore_ascii_case(name).then_some(words)
}

fn request_find(
    input: &str,
    chat: &mut ChatState,
    world: &eq_client_core::world::ClientWorld,
    outbox: &crate::outbox::Outbox,
) -> bool {
    let Some(words) = command_words(input, "find") else {
        return false;
    };
    let admission = outbox
        .script_world(world)
        .map_or(world.session_id(), |expected| Some(expected.admission_id));
    chat.find_asked = Some(super::map::find::Request {
        admission,
        words: words.to_owned(),
    });
    true
}

/// The name in a `/target Name` command, empty for none; underscores match
/// spaces as in spawn names.
pub(super) fn target_request(input: &str) -> Option<Result<String, String>> {
    let command = input.strip_prefix('/')?;
    let (name, rest) = command.split_once(' ').unwrap_or((command, ""));
    if !name.eq_ignore_ascii_case("target") {
        return None;
    }
    // An empty name goes on too: the targeting system says the program's
    // line for it (read R49-33 b).
    Some(Ok(rest.trim().replace('_', " ")))
}

/// The name of the player the player targets, themself included; empty
/// when the target is no player.
fn targeted_player(online: &super::online::OnlineState) -> String {
    let world = online.world();
    let Some(id) = world.target().selected else {
        return String::new();
    };
    if world.is_player(id) {
        return world
            .player()
            .map(|player| player.name.clone())
            .unwrap_or_default();
    }
    world
        .spawn(id)
        .filter(|spawn| spawn.state.kind == eq_client_core::SpawnKind::Player)
        .map(|spawn| spawn.state.name.clone())
        .unwrap_or_default()
}

/// A group command by its name: an invitation for the player named, or else
/// the targeted player, which the session refuses when it names no one,
/// unless an invitation waits, which `/invite` alone accepts;
/// or leaving the group, or as its leader removing the target or disbanding it, as the
/// server decides, which with an invitation waiting declines it.
fn group_command(
    name: &str,
    words: &str,
    online: &super::online::OnlineState,
    session_id: u64,
) -> ClientCommand {
    match name {
        // With an invitation waiting, `/invite` alone accepts it, as the
        // program's handler does (0x49d3cc, which joins through 0x49d7b6).
        "invite" if words.trim().is_empty() && online.world().group_invitation().is_some() => {
            super::group::joining(online.world(), session_id)
        }
        "invite" => ClientCommand::Group(
            Stamp::now(session_id).on(GroupCommand::Invite {
                name: words
                    .split_whitespace()
                    .next()
                    .map_or_else(|| targeted_player(online), str::to_owned),
            }),
        ),
        _ => match online.world().group_invitation() {
            Some(inviter) => {
                ClientCommand::Group(Stamp::now(session_id).on(GroupCommand::Decline {
                    inviter: inviter.to_owned(),
                    invitation_id: online.world().group_invitation_id(),
                }))
            }
            None => ClientCommand::Group(Stamp::now(session_id).on(GroupCommand::Disband)),
        },
    }
}

/// The range `/random` rolls in: 0 to 100 without words, 0 to one number,
/// or between two.
fn random_range(words: &str) -> Result<(u32, u32), String> {
    let numbers = words
        .split_whitespace()
        .map(str::parse::<u32>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "Use /random, /random high or /random low high".to_owned())?;
    match numbers[..] {
        [] => Ok((0, 100)),
        [high] => Ok((0, high)),
        [low, high] => Ok((low, high)),
        _ => Err("Use /random, /random high or /random low high".to_owned()),
    }
}

/// Whose target `/assist` takes: the player named, among those in the zone,
/// or else the player's target.
pub(super) fn assisted(words: &str, online: &super::online::OnlineState) -> Result<u16, String> {
    let world = online.world();
    let Some(name) = words.split_whitespace().next() else {
        return world
            .target()
            .selected
            .ok_or_else(|| super::slash::NO_TARGET.to_owned());
    };
    if let Some(player) = world
        .player()
        .filter(|player| player.name.eq_ignore_ascii_case(name))
    {
        return Ok(player.spawn_id);
    }
    world
        .spawns()
        .values()
        .find(|spawn| {
            spawn.state.kind == eq_client_core::SpawnKind::Player
                && spawn.state.name.eq_ignore_ascii_case(name)
        })
        .map(|spawn| spawn.state.spawn_id)
        .ok_or_else(|| format!("No one named {name} is in the zone."))
}

fn supports_own_corpse_pull(generation: eq_client_core::GameDialect) -> bool {
    match generation {
        eq_client_core::GameDialect::Titanium => true,
        eq_client_core::GameDialect::EqMac | eq_client_core::GameDialect::Rof2 => false,
    }
}

/// The targeted corpse; no target means none, including for `/corpsedrop`.
fn targeted_corpse(online: &super::online::OnlineState) -> Result<u16, String> {
    let world = online.world();
    if let Some(id) = world.target().selected.filter(|id| {
        world.spawn(*id).is_some_and(|spawn| {
            spawn.state.kind == eq_client_core::SpawnKind::PlayerCorpse
                || (supports_own_corpse_pull(world.generation())
                    && spawn.state.kind == eq_client_core::SpawnKind::NpcCorpse)
        })
    }) {
        return Ok(id);
    }
    Err("You must first target a corpse.".to_owned())
}

/// A single own corpse can be pulled without a target. Several require an
/// explicit choice until the native spawn-list traversal order is represented.
fn corpse_for_pull(online: &super::online::OnlineState) -> Result<u16, String> {
    if let Ok(id) = targeted_corpse(online) {
        return Ok(id);
    }
    let world = online.world();
    if supports_own_corpse_pull(world.generation())
        && let Some(player) = world.player()
    {
        let mut own = world
            .spawns()
            .values()
            .filter(|spawn| eq_client_core::entities::owns_corpse(&player.name, &spawn.state));
        if let Some(corpse) = own.next()
            && own.next().is_none()
        {
            return Ok(corpse.state.spawn_id);
        }
    }
    Err("You must first target a corpse.".to_owned())
}

#[cfg(test)]
#[path = "chat_corpse_tests.rs"]
mod corpse_tests;

/// The words of a plain `/who`, which lists the zone's players; None for
/// anything else, `/who all` among it.
pub(super) fn zone_who_request(
    input: &str,
) -> Option<Result<eq_client_core::who::WhoFilter, String>> {
    let command = input.strip_prefix('/')?.trim();
    let (name, words) = command
        .split_once(char::is_whitespace)
        .unwrap_or((command, ""));
    if !name.eq_ignore_ascii_case("who") {
        return None;
    }
    match eq_client_core::who::parse(words) {
        Ok(request) if request.everywhere => None,
        Ok(request) => Some(Ok(request.filter)),
        Err(error) => Some(Err(error)),
    }
}

/// Slash commands about the player and those around them: how `/who`
/// lists the player, dice, emotes, assisting and groups. None for any other
/// line.
fn social_commands(
    name: &str,
    words: &str,
    online: &super::online::OnlineState,
    stamp: &dyn Fn() -> Result<crate::outbox::Stamp, String>,
) -> Option<Result<Vec<ClientCommand>, String>> {
    Some(match name {
        // How `/who` lists the player: away, anonymous or roleplaying.
        "afk" => {
            stamp().map(|stamp| vec![ClientCommand::Listing(stamp.on(ListingCommand::ToggleAway))])
        }
        "anonymous" | "roleplay" if words.is_empty() => stamp().map(|stamp| {
            vec![if name == "roleplay" {
                ClientCommand::Listing(stamp.on(ListingCommand::ToggleRoleplay))
            } else {
                ClientCommand::Listing(stamp.on(ListingCommand::ToggleAnonymous))
            }]
        }),
        // Titanium's `/sheathe` (eqgame.exe 0x465dea) and `/aggressive`
        // (0x465e51) flip one bit of the player's state word and tell the
        // server; they print nothing.
        "sheathe" | "aggressive" if online.world().can(Capability::WeaponStances) => {
            stamp().map(|stamp| {
                use eq_client_core::appearance::Stance;
                let stance = if name == "sheathe" {
                    Stance::Sheathed
                } else {
                    Stance::Aggressive
                };
                vec![ClientCommand::Social(
                    stamp.on(SocialCommand::ToggleStance { stance }),
                )]
            })
        }
        // Titanium's `/rewind` (0x469609) sends an empty message and prints
        // nothing; the server answers and moves the player.
        "rewind" if online.world().can(Capability::Rewinding) => {
            stamp().map(|stamp| vec![ClientCommand::Social(stamp.on(SocialCommand::Rewind))])
        }
        // Titanium's `/movelog` (0x46a18a) and `/webupdate` (0x465a7e) send
        // their messages and print nothing; where the session offers
        // neither (P99 before an attended look, the Mac servers) they do
        // nothing at all, which looks the same.
        "movelog" | "webupdate" => {
            if !online.world().can(Capability::ServerReports) {
                return Some(Ok(Vec::new()));
            }
            let command = if name == "movelog" {
                SocialCommand::MoveLog
            } else {
                SocialCommand::WebUpdate
            };
            stamp().map(|stamp| vec![ClientCommand::Social(stamp.on(command))])
        }
        "spellscribe" if online.world().spell_scribe_eligibility() == Some(false) => Ok(Vec::new()),
        "spellscribe"
            if online.world().spell_scribe_eligibility() == Some(true)
                && online.world().can(Capability::SpellScribeUtility) =>
        {
            stamp().map(|stamp| vec![ClientCommand::Social(stamp.on(SocialCommand::SpellScribe))])
        }
        // A die from 0 to 100, from 0 to the number given, or between the
        // two given; the server orders them.
        "random" => random_range(words).and_then(|(low, high)| {
            Ok(vec![ClientCommand::Social(
                stamp()?.on(SocialCommand::Random { low, high }),
            )])
        }),
        // An emote, in the player's words after their name.
        "emote" if !words.is_empty() => stamp().map(|stamp| {
            vec![ClientCommand::Social(stamp.on(SocialCommand::Emote {
                text: words.to_owned(),
            }))]
        }),
        // The target of the player named, or else of the player's target.
        "assist" => assisted(words, online).and_then(|spawn_id| {
            Ok(vec![ClientCommand::Social(
                stamp()?.on(SocialCommand::Assist { spawn_id }),
            )])
        }),
        // Groups: an invitation takes a name, the rest no words.
        // Raids: an invitation takes a name or the targeted player, the rest
        // no words.
        "raidinvite" => stamp().map(|stamp| {
            vec![ClientCommand::Raid(
                stamp.on(RaidCommand::Invite {
                    name: words
                        .split_whitespace()
                        .next()
                        .map_or_else(|| targeted_player(online), str::to_owned),
                }),
            )]
        }),
        // The lead, handed to the player named or else to the target.
        "makeraidleader" => stamp().map(|stamp| {
            vec![ClientCommand::Raid(
                stamp.on(RaidCommand::MakeLeader {
                    name: words
                        .split_whitespace()
                        .next()
                        .map_or_else(|| targeted_player(online), str::to_owned),
                }),
            )]
        }),
        "raidaccept" | "raiddecline" | "raiddisband" if words.is_empty() => stamp().map(|stamp| {
            vec![ClientCommand::Raid(stamp.on(match name {
                "raidaccept" => RaidCommand::Accept,
                "raiddecline" => RaidCommand::Decline,
                _ => RaidCommand::Leave,
            }))]
        }),
        "invite" | "disband" if name == "invite" || words.is_empty() => {
            stamp().map(|stamp| vec![group_command(name, words, online, stamp.session_id)])
        }
        _ => return None,
    })
}

/// Where a typed `/camp` ends, for a line that is one and whose words
/// [`game_commands`] took; None for any other line.
fn camp_destination(input: &str) -> Option<eq_client_core::camp::CampTo> {
    let command = input.strip_prefix('/')?.trim();
    let (name, words) = command
        .split_once(char::is_whitespace)
        .unwrap_or((command, ""));
    name.eq_ignore_ascii_case("camp")
        .then(|| eq_client_core::camp::destination(words).ok())
        .flatten()
}

/// Builds the Bard's explicit song stop after checking the input and admission.
fn stop_song_command(
    words: &str,
    world: &eq_client_core::world::ClientWorld,
    stamp: impl FnOnce() -> Result<crate::outbox::Stamp, String>,
) -> Result<ClientCommand, String> {
    if !words.trim().is_empty() {
        return Err("Use /stopsong without arguments".into());
    }
    let player = world.player().ok_or("Enter the world first")?;
    if player.class != Some(8) {
        return Err("Only Bards can stop a song".into());
    }
    let stamp = stamp()?;
    Ok(ClientCommand::Casting(stamp.on(CastCommand::StopSong)))
}

/// Builds a pet order from the current ownership and selected target.
fn pet_order(
    words: &str,
    world: &eq_client_core::world::ClientWorld,
    stamp: impl FnOnce() -> Result<crate::outbox::Stamp, String>,
) -> Result<ClientCommand, String> {
    let command = eq_client_core::pet::command(words)
        .ok_or_else(|| format!("Unknown pet command: {words}"))?;
    let stamp = stamp()?;
    Ok(ClientCommand::Pet(stamp.on(PetRequest::Order {
        command,
        pet: world.pet_intent(),
        target: world.target_intent().filter(|_| command.names_target()),
    })))
}
/// The posture `/sit` asks for. Where the generation's sit toggle stands a
/// player lying or looting (`SitToggle`; Titanium's `/sit` runs it,
/// 0x46a445, read R19), so does this; otherwise it sits, as before. The
/// toggle's refusal under a mesmerize is not modelled here (recording
/// checklist 6.455).
fn sit_command(world: &eq_client_core::world::ClientWorld) -> eq_client_core::Posture {
    let posture = world
        .player()
        .and_then(|player| world.posture(player.spawn_id));
    if matches!(
        posture,
        Some(eq_client_core::PostureState::Lying | eq_client_core::PostureState::Looting)
    ) && world.generation().sit_toggle().stands_lying_and_looting
    {
        eq_client_core::Posture::Standing
    } else {
        eq_client_core::Posture::Sitting
    }
}

/// Slash commands that are game actions rather than chat; None means ordinary chat.
fn game_commands(
    input: &str,
    online: &super::online::OnlineState,
    outbox: &crate::outbox::Outbox,
    qol: &Settings,
) -> Option<Result<Vec<ClientCommand>, String>> {
    let command = input.strip_prefix('/')?.trim();
    let (name, words) = command
        .split_once(char::is_whitespace)
        .unwrap_or((command, ""));
    let name = name.to_ascii_lowercase();
    let stamp = || {
        outbox
            .stamp(online.world())
            .map_err(|refusal| refusal.text().to_owned())
    };
    let posture = |posture| {
        let stamp = stamp()?;
        let player = online.world().player().ok_or("Enter the world first")?;
        Ok(ClientCommand::Posture(stamp.on(PostureCommand::Set {
            spawn_id: player.spawn_id,
            posture,
        })))
    };
    if let Some(commands) = social_commands(&name, words, online, &stamp) {
        return Some(commands);
    }
    if let Some(command) = class_command(&name, words, online.world(), &stamp) {
        return Some(command.map(|command| command.into_iter().collect()));
    }
    Some(match name.as_str() {
        "stopsong" => stop_song_command(words, online.world(), stamp).map(|command| vec![command]),
        "who" => eq_client_core::who::parse(words).and_then(|request| {
            if !request.everywhere {
                return Err("The zone's /who is listed by chat, not sent".into());
            }
            Ok(vec![ClientCommand::Who(stamp()?.on(WhoCommand::All {
                filter: request.filter,
            }))])
        }),
        // Who may drag the player's corpses; the session refuses no name.
        "consent" | "deny" => stamp().map(|stamp| {
            vec![ClientCommand::Corpse(stamp.on(CorpseCommand::Consent {
                name: words.to_owned(),
                given: name == "consent",
            }))]
        }),
        // A command to the player's pet, aimed at the target where it takes one.
        // A word that names no order sends nothing and says nothing, as the
        // program's sender skips it (0x49975b, read R49-22a).
        "pet" if eq_client_core::pet::command(words).is_none() => Ok(Vec::new()),
        "pet" => pet_order(words, online.world(), stamp).map(|command| vec![command]),
        // The ordinary camp sits and prepares first. Immediate exit is an
        // explicit opt-in, still completed by the session's logout reply.
        "camp" => eq_client_core::camp::destination(words).and_then(|_| {
            if qol.on(Fix::ExitAtOnce) {
                let stamp = stamp()?;
                return Ok(vec![ClientCommand::Leave(stamp.on(LeaveCommand::AtOnce))]);
            }
            let sit = posture(eq_client_core::Posture::Sitting)?;
            let stamp = stamp()?;
            let camp = if qol.on(Fix::KeepCampingWhenHit)
                && online.world().can(Capability::GameplayDepartures)
            {
                LeaveCommand::CampKeepingSeat
            } else {
                LeaveCommand::Camp
            };
            Ok(vec![sit, ClientCommand::Leave(stamp.on(camp))])
        }),
        // The rest take no words; with words, they are chat.
        _ if !words.is_empty() => return None,
        // A player's corpse the player targets, pulled close or dragged.
        "corpse" | "corpsedrag" => corpse_for_pull(online).and_then(|spawn_id| {
            let stamp = stamp()?;
            Ok(vec![if name == "corpse" {
                ClientCommand::Corpse(stamp.on(CorpseCommand::Summon { spawn_id }))
            } else {
                ClientCommand::Corpse(stamp.on(CorpseCommand::Drag { spawn_id }))
            }])
        }),
        // The targeted corpse, or every corpse when none is targeted.
        "corpsedrop" => stamp().map(|stamp| {
            vec![ClientCommand::Corpse(stamp.on(CorpseCommand::Drop {
                spawn_id: targeted_corpse(online).ok(),
            }))]
        }),
        "sit" => posture(sit_command(online.world())).map(|command| vec![command]),
        "stand" => posture(eq_client_core::Posture::Standing).map(|command| vec![command]),
        "ranged" => {
            if words.trim().is_empty() {
                stamp().and_then(|stamp| {
                    super::combat::ranged_command(online.world(), stamp)
                        .map(|command| vec![command])
                })
            } else {
                Err("Use /ranged without arguments".into())
            }
        }
        _ => return None,
    })
}

fn class_command(
    name: &str,
    words: &str,
    world: &eq_client_core::world::ClientWorld,
    stamp: &dyn Fn() -> Result<crate::outbox::Stamp, String>,
) -> Option<Result<Option<ClientCommand>, String>> {
    Some(match name {
        "harmtouch" | "layonhands" => {
            let ability = eq_client_core::knights::KnightAbility::named(name)?;
            if words.is_empty() {
                stamp().and_then(|stamp| super::abilities::knight_command(ability, world, stamp))
            } else {
                Err(format!("Use /{name} without arguments"))
            }
        }
        "stoptracking" if words.is_empty() => stamp().map(|stamp| {
            Some(ClientCommand::Skill(stamp.on(SkillCommand::Track {
                action: eq_client_core::tracking::TrackAction::Stop,
            })))
        }),
        _ => return None,
    })
}

/// Validate the routed payload before the editor can relinquish its draft.
fn linked_outbound(
    tab: ChatTab,
    input: &str,
    dialect: eq_client_core::GameDialect,
    expansion: Option<eq_client_core::chat::LinkExpansion>,
) -> Result<OutboundChat, String> {
    let outbound = outbound(tab, input)?;
    let body = match &outbound {
        OutboundChat::Tell { recipient, message } => {
            if recipient.len() >= 64 {
                return Err("The tell recipient exceeds the server's name field".into());
            }
            message
        }
        OutboundChat::Guild(body)
        | OutboundChat::Group(body)
        | OutboundChat::Shout(body)
        | OutboundChat::Auction(body)
        | OutboundChat::Ooc(body)
        | OutboundChat::Say(body)
        | OutboundChat::Raid(body) => body,
        _ => return Err("This chat channel cannot send item links".into()),
    };
    let wire_len = eq_client_core::chat::outbound_text_len(dialect, body);
    if wire_len > eq_client_core::chat::outbound_text_limit(dialect) {
        return Err("This draft exceeds the chat limit with its item links".into());
    }
    if let Some(expansion) = expansion {
        // The server policy says how its chat handler grows each link.
        let links = body.matches('\x12').count() / 2;
        if !expansion.fits(wire_len, links) {
            return Err(
                "This draft exceeds the server's chat limit after item-link expansion".into(),
            );
        }
    }
    Ok(outbound)
}

fn outbound(tab: ChatTab, input: &str) -> Result<OutboundChat, String> {
    if input.is_empty() {
        return Err("Type a message first".into());
    }
    if let Some(command) = input.strip_prefix('/') {
        let (name, rest) = command.split_once(' ').unwrap_or((command, ""));
        if name.contains('\x12') {
            return Err("Item links belong in the chat message".into());
        }
        let rest = rest.trim();
        if name.eq_ignore_ascii_case("tell") {
            let (recipient, message) = rest
                .split_once(' ')
                .ok_or_else(|| "Use /tell Name message".to_owned())?;
            if message.trim().is_empty() || recipient.contains('\x12') {
                return Err("Use /tell Name message".into());
            }
            return Ok(OutboundChat::Tell {
                recipient: recipient.into(),
                message: message.trim().into(),
            });
        }
        let channel: fn(String) -> OutboundChat = match name.to_ascii_lowercase().as_str() {
            "say" => OutboundChat::Say,
            "auction" => OutboundChat::Auction,
            "ooc" => OutboundChat::Ooc,
            "guildsay" => OutboundChat::Guild,
            "gsay" => OutboundChat::Group,
            "shout" => OutboundChat::Shout,
            "rsay" => OutboundChat::Raid,
            _ => return Err(format!("This client does not take /{name} that way yet.")),
        };
        if rest.is_empty() {
            return Err("Type a message after the channel command".into());
        }
        return Ok(channel(rest.into()));
    }
    match tab {
        ChatTab::Guild => Ok(OutboundChat::Guild(input.into())),
        ChatTab::Group => Ok(OutboundChat::Group(input.into())),
        ChatTab::Auction => Ok(OutboundChat::Auction(input.into())),
        ChatTab::Ooc => Ok(OutboundChat::Ooc(input.into())),
        ChatTab::Raid => Ok(OutboundChat::Raid(input.into())),
        ChatTab::Shout => Ok(OutboundChat::Shout(input.into())),
        ChatTab::Tell => Err("Use /tell Name message".into()),
        _ => Ok(OutboundChat::Say(input.into())),
    }
}

/// Applies following or the saved tab offset after layout knows wrapped text heights.
#[allow(clippy::needless_pass_by_value)]
pub(super) fn scroll(
    state: Res<ChatState>,
    mut query: Query<(&ComputedNode, &mut ScrollPosition, Option<&InGroup>), With<Viewport>>,
) {
    for (node, mut scroll, marker) in &mut query {
        let view = state
            .groups
            .active(group(marker))
            .map(|tab| state.view(group(marker), tab))
            .unwrap_or_default();
        let maximum =
            ((node.content_size().y - node.size().y) * node.inverse_scale_factor()).max(0.0);
        scroll.y = if view.follow {
            maximum
        } else {
            view.offset.min(maximum)
        };
    }
}

#[cfg(test)]
mod tests;
