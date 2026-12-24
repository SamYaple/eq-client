//! Tabbed chat, with mobile palette colors and independent scroll positions.
use crate::changes::SetField;
use crate::controls_base::{Button, Interaction};
use crate::keys::Holder;
use crate::{
    online::OnlineState,
    profile_files::CharacterProfile,
    theme::{self, Size},
    windows::WindowId,
};
use bevy::{
    input::keyboard::{Key, KeyboardInput},
    prelude::*,
};
use eq_client_core::{
    GameDialect, ItemLink,
    chat::{Arrival, ChannelName, ChatHistory, ChatLine, ChatTab, Message, Source, channel_rgb},
    qol::{Fix, Settings},
};
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

pub(crate) mod boxes;
pub(crate) mod commands;
mod draft;
mod drag;
#[cfg(test)]
mod input_tests;
pub(super) mod links;
pub(crate) mod loot_links;
mod outbound;
mod palette;
mod paste;
mod recall;
pub(crate) mod refusals;
pub(crate) mod slash_buttons;
mod words;

use commands::Unsent;

use crate::windows::groups;
pub(crate) use crate::windows::{CloseGroup, Groups};
pub(super) use drag::{TabDrag, drag_tabs, paint as paint_drag};
pub(crate) use eq_client_state::Said;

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

impl crate::windows::HoldsGroups for ChatState {
    fn groups(&self) -> &Groups {
        &self.groups
    }

    fn set_groups(&mut self, groups: Groups) {
        self.groups = groups;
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
    /// When the session's chat pace last held a line, and its words
    /// (6.523): a running script that sent chat before then fails.
    pub(crate) paced: Option<(std::time::Instant, String)>,
    /// The line to print once the session says the typed report went
    /// (read R49-23): the program's echo.
    pub(crate) report_echo: super::reports::ReportEchoes,
    /// A `/safelock` password, while set ([`super::safe_lock`]).
    pub(crate) safe_lock: Option<super::safe_lock::Lock>,
    /// The friends, ignore and reply lists, and what was asked of them.
    pub(crate) contacts: super::contacts::Book,
    /// The guild's message of the day as last received, shown or not.
    guild_motd: Option<String>,
    /// The server's message of the day as it came on this connection
    /// (`OP_MOTD`), for `/motd` to say again (checklist 6.520); a new
    /// connection, to this server or another, never says the old one.
    server_motd: Option<(u64, ChatLine)>,
    /// Words a key command puts in the chat line, which it opens with them
    /// before the next frame's keys ([`super::key_commands`]).
    pub(crate) prefill: Option<String>,
    draft: draft::Draft,
    /// Whose words the draft holds.
    words: words::Words,
    /// The lines this character sent, for recalling into the draft. Memory
    /// only: never saved, reported or logged.
    recall: recall::Recall,
    refusals: Refusals,
    /// Each chat window's spoken language, for the session (read R49-4).
    pub(crate) languages: super::languages::Spoken,
    /// Tells heard while away, waiting for the away reply.
    pub(crate) away_tells: Vec<super::languages::AwayTell>,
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
            "other_text_input_active": typing.any(crate::keys::Holders::REPORTED_AS_OTHER_INPUT) || typing.spell_search_claimed,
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

    /// Shift+Up or Shift+Down in the line (read R34 (d), (g)).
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

    /// The line Shift+Up brings back.
    #[cfg(test)]
    pub(crate) fn recalled(&mut self) -> &str {
        self.step_recall(true);
        self.draft()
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

    /// The tab a typed line goes to.
    pub(crate) fn active_tab(&self) -> ChatTab {
        self.groups.active(self.groups.owner()).unwrap_or_default()
    }

    /// The chat window lines are typed in, whose language they speak.
    pub(crate) const fn active_window(&self) -> super::windows::WindowId {
        self.groups.owner()
    }

    /// Forgets what the ended session left here to act on, so none of it acts
    /// in the next login or on another character (6.535). The features' asks
    /// end with it too ([`eq_client_state::asks::Until`]).
    pub(super) fn forget_admission(&mut self) {
        // A held line was the ended session's.
        self.paced = None;
        self.prefill = None;
        self.contacts.asked = None;
        self.away_tells.clear();
        self.report_echo.clear();
        self.safe_lock = None;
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
        if !crate::generations::dialect(generation).owned_item_links {
            return Err("Inventory item links are unavailable on this server".into());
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
pub(super) struct InGroup(pub(super) WindowId);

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
pub(super) struct Send(pub(crate) WindowId);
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
            entity.get_mut::<super::windows::Frame>().unwrap().sizing(
                Some(u64::MAX),
                Vec2::new(420.0, 202.0),
                Vec2::ZERO,
            );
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
    let framed = skin.is_some();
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
            column_gap: px(if framed { 0 } else { 3 }),
            row_gap: px(if framed { 2 } else { 3 }),
            min_height: px(20),
            flex_shrink: 0.0,
            ..default()
        },
    ));
}

/// Creates the tabs with the strip's skin and visual order after a move.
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
    theme::EDGE_LIGHT.with_alpha(0.8)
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
    clippy::type_complexity,
    clippy::too_many_lines
)]
pub(super) fn input(
    (mut state, mut asks, commands): (
        ResMut<ChatState>,
        ResMut<eq_client_state::asks::Asks>,
        Res<commands::SlashCommands>,
    ),
    mut online: ResMut<super::online::OnlineState>,
    (outbox, options): (
        ResMut<crate::outbox::Outbox>,
        Option<Res<crate::options::OptionsState>>,
    ),
    mut typing: ResMut<crate::keys::Typing>,
    (mut keyboard, mouse): (MessageReader<KeyboardInput>, Res<ButtonInput<MouseButton>>),
    keys: Option<Res<ButtonInput<Key>>>,
    mut clipboard: Option<ResMut<bevy::clipboard::Clipboard>>,
    mut paste: Local<paste::Paste>,
    (pointer, ui): (
        super::windows::pointer::Pointer,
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
    typing.route_escape(drag.as_ref().is_some_and(|drag| drag.escaped));
    typing.chat_events.clear();
    let scripted = outbox.scripted();
    let players_line = typing.players_line(scripted);
    let was_open = typing.composing;
    // Something other than a key opened the line since the last frame.
    let stays_open = std::mem::replace(&mut typing.opening.was_open, was_open);
    let mut opened = (was_open && !stays_open).then_some(0);
    typing.opening.let_go = None;
    if typing.has(Holder::Script) || typing.has(Holder::Inspect) || typing.has(Holder::Raid) {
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
    let cursor = pointer.point().map(|point| point.at);
    let top = cursor.and_then(|cursor| ui.top_at(cursor));
    let pointed_group = top.and_then(|hit| {
        panels
            .iter()
            .find(|(panel, _)| ui.descends_from(hit, *panel))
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
    // EQMac inferred, recording checklist 6.243). A script's click leaves
    // the line the player is typing in open.
    if typing.composing
        && super::windows::pointer::yields(!players_line, scripted)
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
                ui.descends_from(top, *entity)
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
        typing.set(Holder::Quantity, false);
    }
    let send = send
        .iter()
        .next()
        .is_some_and(|Send(id)| state.groups.focus(*id));
    state.sync_draft_owner();
    // Words the player left in the closed line, before a script opens it.
    let left = (scripted && !was_open).then(|| state.set_aside()).flatten();
    // Local text fields keep their keys out of chat.
    if typing.any(crate::keys::Holders::KEEP_KEYS_FROM_CHAT) || typing.spell_search_claimed {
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
                || typing.escape_taken() && event.logical_key == Key::Escape)
        })
        .map(|(event, id)| (event.clone(), id))
        .unzip();
    let session = online.world().session_id();
    let qol = options
        .as_ref()
        .map_or_else(Settings::default, |options| options.options.qol);
    state.withhold(
        messages
            .as_deref()
            .and_then(|messages| messages.argument_free(WITHHELD_FROM_RECALL)),
    );
    let mut submit = |state: &mut ChatState, typing: &mut crate::keys::Typing| {
        if scripted && (players_line || !typing.composing && !state.scripts_words()) {
            // The words in the line are the player's to send.
        } else if state.draft.text().trim().is_empty() {
            // Enter on an empty line closes the input, as in the official client.
            typing.composing = false;
        } else {
            // The program keeps the line as the box submits it, before
            // any command handling, so a refused line is kept too
            // (read R34 (c)); the installed password command is not
            // (eqstr 14193). Its window's recall keeps it (read R34 (b)).
            state.remember(&state.draft.clone());
            if scripted && super::socials::Request::parse(state.draft.text().trim()).is_some() {
                state.refuse("Use a named social step in a script.");
            } else {
                submit_draft(
                    typing,
                    &mut commands::Runner {
                        chat: state,
                        asks: &mut asks,
                        commands: &commands,
                        online: &mut online,
                        outbox: &outbox,
                        qol: &qol,
                    },
                );
            }
        }
    };
    let empty = ButtonInput::default();
    let mut claimed = Vec::new();
    if typing.composing && !was_open {
        opened = Some(0);
    }
    let by_key = compose(
        &mut state,
        (&mut typing, &mut claimed),
        &events,
        keys.as_deref().unwrap_or(&empty),
        (clipboard.as_deref_mut(), &mut paste),
        session,
        &mut submit,
    );
    typing.opening.let_go = by_key
        .or(opened)
        .map(|from| crate::keys::carry::let_go(&events[from..]));
    if send {
        paste.clear();
        submit(&mut state, &mut typing);
    }
    // A line closed with words in it brings them back when it opens. A script
    // that opens it starts an empty one, and the player's words go where
    // Shift+Up finds them.
    if let Some(left) = left {
        state.settle(left, typing.composing);
    }
    // Words the player adds to a line a script opened make it the player's.
    if typing.composing && !typing.player_composes() {
        if scripted {
            state.note_scripts_words();
        } else if !state.scripts_words() {
            typing.player_takes_line();
        }
    }
    typing
        .chat_events
        .extend(claimed.into_iter().map(|index| ids[index]));
    typing.opening.was_open = typing.composing;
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
/// decide whether the line or game owns them. Notes each press the line took,
/// and says where in the batch a key last opened the line.
fn compose(
    state: &mut ChatState,
    (typing, claimed): (&mut crate::keys::Typing, &mut Vec<usize>),
    events: &[KeyboardInput],
    keys: &ButtonInput<Key>,
    (mut clipboard, paste): (Option<&mut bevy::clipboard::Clipboard>, &mut paste::Paste),
    session: Option<u64>,
    mut submit: impl FnMut(&mut ChatState, &mut crate::keys::Typing),
) -> Option<usize> {
    let mut opened = None;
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
        let recalls =
            held[1] && !event.repeat && matches!(&event.logical_key, Key::ArrowUp | Key::ArrowDown);
        let opens = matches!(&event.logical_key, Key::Enter) && !event.repeat
            || matches!(&event.logical_key, Key::Character(value) if value.as_str() == "/")
            || recalls;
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
        if opens && !typing.composing {
            opened = Some(index);
        }
        match &event.logical_key {
            Key::Enter => {
                // Holding Enter must not submit a newly opened line or
                // reopen one that this same held key just submitted.
                if !event.repeat {
                    if typing.composing {
                        paste.clear();
                        submit(state, typing);
                    } else {
                        typing.composing = true;
                    }
                }
            }
            Key::Escape if typing.composing => {
                typing.composing = false;
                typing.take_escape();
            }
            Key::Backspace if typing.composing => state.draft.backspace(),
            Key::Delete if typing.composing => state.draft.delete(),
            // Shift+Up and Shift+Down step through the window's sent lines,
            // once per press (read R34 (g); a held key's repeats do not
            // step, inferred, checklist 6.476). A shut line opens first, so
            // Up brings the last line sent and Down an empty one (0x462c83,
            // 0x462cc5). Plain Up and Down stay as they were.
            Key::ArrowUp if recalls => {
                typing.composing = true;
                state.step_recall(true);
            }
            Key::ArrowDown if recalls => {
                typing.composing = true;
                state.step_recall(false);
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
    opened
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
pub(crate) const fn consider_rgb(kind: u16) -> Option<[u8; 3]> {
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
        background.set_if_neq(BackgroundColor(theme::button(true, active, *interaction)));
        border.set_if_neq(BorderColor::all(if active {
            theme::EDGE_HOVER
        } else {
            theme::EDGE
        }));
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
        border.set_if_neq(BorderColor::all(
            if typing.composing && state.groups.owner() == group(marker) {
                theme::FOCUS
            } else {
                theme::EDGE
            },
        ));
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

/// The installed client's password command, which the program keeps out of
/// a chat window's recall by its first four characters (read R34 (b)).
const WITHHELD_FROM_RECALL: u32 = 14193;

fn submit_draft(typing: &mut crate::keys::Typing, runner: &mut commands::Runner) {
    let result = (|| -> Result<(), Unsent> {
        if runner.chat.draft.has_links() {
            active_link_admission(runner.online.world()).map_err(str::to_owned)?;
            runner.chat.admit_links(runner.online);
        }
        let state = &*runner.chat;
        let active = state.active_tab();
        if state.draft.has_links() {
            let wire = state.editor_line(&state.draft.encoded());
            return runner.linked(wire.trim(), active);
        }
        let line = state.editor_line(state.draft.text().trim());
        runner.run(&line, active)
    })();
    let state = &mut *runner.chat;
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
        Err(Unsent::Refused(_)) => (),
    }
}

/// What [`scroll`] scrolls.
type Views<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut ComputedNode,
        &'static mut ScrollPosition,
        Option<&'static InGroup>,
    ),
    With<Viewport>,
>;

/// Applies following or the saved tab offset after layout knows wrapped text
/// heights, in the frame that lays them out.
pub(super) fn scroll(
    state: Res<ChatState>,
    mut query: Views,
    children: Query<&Children>,
    mut laid: Query<&mut UiGlobalTransform>,
) {
    for (entity, mut node, mut scroll, marker) in &mut query {
        let view = state
            .groups
            .active(group(marker))
            .map(|tab| state.view(group(marker), tab))
            .unwrap_or_default();
        let maximum =
            ((node.content_size().y - node.size().y) * node.inverse_scale_factor()).max(0.0);
        let to = if view.follow {
            maximum
        } else {
            view.offset.min(maximum)
        };
        scroll.set_field(|scroll| &mut scroll.y, to);
        super::windows::draw_scrolled(entity, (&mut node, scroll.y), &children, &mut laid);
    }
}

#[cfg(test)]
mod tests;
