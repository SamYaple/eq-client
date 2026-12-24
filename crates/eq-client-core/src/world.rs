//! The client's picture of the game: what the server has said about the
//! connection, the admission, the player, their belongings and the zone
//! around them.
//!
//! News from the session writes it, applied by [`ClientWorld::apply`], and so
//! do the player's own acts: what they asked for that still waits
//! ([`Requests`]), their auto attack ([`AutoAttack`]) and the windows they
//! close. Each reset has one reason, which decides what is forgotten. Nothing
//! here draws, so any front end can host the world and its rules are tested
//! without one.

mod abilities;
mod admission;
mod answers;
mod assist;
mod attack;
mod bazaar;
mod belongings;
mod buying;
mod camping;
mod cast_begin;
mod cast_target;
mod casting;
mod changes;
mod channels;
mod character;
mod consents;
mod control;
mod corpse_consent;
mod dying;
mod gems;
mod group;
mod guild;
mod inventory_moves;
mod item_choice;
mod items;
mod landings;
mod link;
mod local_notices;
mod login;
mod melody;
mod merchant_limits;
mod motions;
mod moving;
mod notice;
mod pet_buffs;
mod phase;
mod place;
mod pools;
mod popup;
mod raid;
mod read;
mod requests;
mod ruleset;
mod spell_impact;
mod spellbook;
mod spells;
mod target;
mod tracking;
mod trade;
mod transfers;
mod vitals;
mod waits;
mod who;
mod zone;

pub use attack::AutoAttack;
pub use bazaar::{BazaarRequest, BazaarSearch, BazaarStatus};
pub use buying::{Purchase, PurchaseEnd};
pub use cast_begin::{BeginSpell, OtherCastBegin};
pub use cast_target::{SpellAim, TargetMove, TargetRefusal};
pub use casting::{CastNews, Casting, NoSpells, SpellCatalog, SpellTiming};
pub use changes::{Changes, Ignored, Moved, Reply, Reset};
pub use group::{Group, GroupNotice};
pub use guild::GuildInvitation;
pub use item_choice::ItemChoice;
pub use items::ItemCache;
pub use landings::Landing;
pub use link::Link;
pub use melody::{Melody, MelodyStep, PressedGem, SongBreakItem, melody_gems};
pub use merchant_limits::{TradeRefused, holds_items};
pub use motions::{CastDone, Motion};
pub use notice::{
    ChannelLine, DuelNotice, InterruptPrint, ListingNotice, Notice, OtherCaster, Party, YellBearing,
};
pub use raid::{Raid, RaidNotice, RaidRank};
pub use requests::{Asked, Request, Requests, Stage, TradeNews, Waiting};
pub use spell_impact::{SpellImpact, SpellImpactFilter, SpellImpactLine};
pub use target::Target;
pub use tracking::{TrackWindow, track_color};
pub use trade::{
    Asker, Exchange, Goods, Loot, LootContinuation, Merchant, uses_titanium_trade_rules,
};
pub use vitals::{HpGauge, ReportedHp, Vitals};
pub use who::{GuildStatus, ZonePlayer};

use crate::{
    CharacterChoice, Death, PlayerState, PostureState, SpawnState, WorldEvent, WorldUpdate,
    buffs::BuffTracker,
    confirmations::{ConsentClosure, ConsentId, ConsentKind},
    inventory::Inventory,
};
use std::{collections::BTreeMap, time::Instant};

/// The characters the world server offered to play.
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterList {
    /// Process-monotonic world-connection generation supplied by the session.
    pub connection_id: u64,
    /// Names this offer, which a choice must repeat.
    pub selection_id: u64,
    /// The characters, in their server slots.
    pub characters: Vec<CharacterChoice>,
    /// Creation policy supplied by the session with this list.
    pub creation: Option<crate::creation::Rules>,
    /// Native deletion capability, scoped to this list and connection.
    pub deletion: Option<crate::deletion::Rules>,
}

impl CharacterList {
    /// Exact scope required by a named deletion confirmation.
    #[must_use]
    pub const fn scope(&self) -> crate::deletion::Scope {
        crate::deletion::Scope {
            connection_id: self.connection_id,
            selection_id: self.selection_id,
        }
    }
}

/// The world's last answer to a character the player asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Creation {
    /// Counts the answers, so that two alike still differ.
    pub count: u64,
    /// The name asked for.
    pub name: String,
    /// How the world took it.
    pub outcome: crate::creation::CreationOutcome,
}

/// A generation request's answer, scoped to its character list and editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameSuggestion {
    /// Character list identity.
    pub selection_id: u64,
    /// Frontend request identity.
    pub request_id: u64,
    /// Valid suggestion, or no suggestion on failure.
    pub name: Option<String>,
}

/// The worlds the login server listed for the player to choose from.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerList {
    /// Names this list, which a choice must repeat.
    pub selection_id: u64,
    /// The worlds, in the login server's order.
    pub servers: Vec<crate::servers::ServerChoice>,
    /// The world the player asked to play on, by its place in the list,
    /// until the login server answers.
    pub asked: Option<usize>,
    /// Why the login server refused the world last asked for; the player
    /// may choose again.
    pub refused: Option<crate::servers::ServerRefusal>,
}

/// One spawn in the zone and what is known about it.
#[derive(Clone, Debug)]
pub struct Spawn {
    /// The spawn as the server last described it.
    pub state: SpawnState,
    /// Its health in percent, once reported.
    pub health: Option<u8>,
    /// Its posture, once reported.
    pub posture: Option<PostureState>,
    /// Changes whenever the spawn must be drawn again: it appeared, was
    /// replaced or became a corpse.
    pub revision: u64,
    /// Local identity assigned on appearance, retained when this same actor
    /// becomes a corpse. A replacement using its ID gets a new identity.
    pub incarnation: u64,
    /// When the server last said where the spawn is, from which the client
    /// carries it on.
    pub reported: Instant,
    /// Whether its head was last built with its helm shown. A flag that
    /// changes on its own (appearance kind 43) doesn't rebuild the head in
    /// the Titanium program (read R49-13 a); the next head wear change does
    /// (inferred), and so do a new model and becoming a corpse.
    pub helm: bool,
}

impl Spawn {
    /// Builds the spawn's head anew, with its helm as its flag now says.
    const fn build_head(&mut self) {
        self.helm = self.state.appearance.show_helm;
    }

    /// Where the client generation has the spawn at `now`: carried on from
    /// its latest report as its program carries it
    /// ([`crate::entities::carried`]), from when that report came, however
    /// late the spawn is drawn.
    #[must_use]
    pub fn carried(&self, dialect: crate::GameDialect, now: Instant) -> crate::WorldPosition {
        crate::entities::carried(
            dialect,
            &self.state,
            now.saturating_duration_since(self.reported),
        )
    }
}

/// Camping under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Camp {
    /// When the player began camping.
    pub since: Instant,
    /// Whether the logout itself has begun.
    pub logging_out: bool,
    /// Where it ends.
    pub to: crate::camp::CampTo,
}

/// How the session lets the player move: calibrated speeds, or none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionGrant {
    /// World units per second running forward, when moving is allowed.
    pub units_per_second: Option<f32>,
    /// Backing up, when it is allowed.
    pub backward_units_per_second: Option<f32>,
    /// Walking, when calibrated apart from running.
    pub walk_units_per_second: Option<f32>,
    /// Moving sideways, when calibrated apart; the rate running where
    /// [`Self::strafe_walk_units_per_second`] gives the walking one.
    pub strafe_units_per_second: Option<f32>,
    /// Moving sideways with walking selected, where it is slower: Titanium
    /// strafes on the selected base speed.
    pub strafe_walk_units_per_second: Option<f32>,
    /// Backing up in water, in the land's units per second before the
    /// water's share applies; 0 backs up not at all. None backs up in water
    /// as any swim stroke.
    pub swim_backward_units_per_second: Option<f32>,
    /// Swimming as the generation's program moves it: the swimmer's inputs
    /// and the zone's water set, where the session reads them (Titanium).
    pub swim: Option<crate::movement::SwimCalibration>,
    /// Lateral rates when holding longitudinal input in the calibrated ground mode.
    pub diagonal: crate::DiagonalRates,
    /// Whether the session sends falling samples.
    pub falls: bool,
    /// The share of the jump speed a jump starts with: the health and
    /// weight factor that also slows running, 1 when nothing takes from it.
    pub jump_factor: f32,
}

#[derive(Default)]
struct LiquidHazardInputs {
    revision: Option<u64>,
    /// A received own model change can invalidate the admitted head basis.
    own_model_changed: bool,
}

/// What the server has told the client, kept by one writer. Its fields go
/// in order of how long they last: the connection's, the admission's, the
/// character's, and the zone's, which leaving the zone forgets in one step.
#[derive(Default)]
pub struct ClientWorld {
    /// What the player turned on of what a session may leave to them, as
    /// their options say; it outlasts every connection.
    chosen: Vec<crate::Capability>,
    /// The generation of the client program played: the installed client's
    /// offline, and the server's own once the player is in its world. It
    /// outlasts every connection.
    generation: crate::GameDialect,
    /// How many times the player's reported posture has changed, wrapping;
    /// it outlasts every zone, so a reader sees each change even when
    /// several come between two looks.
    player_posture_changes: u32,
    /// How many drowning records aimed at the player the server sent,
    /// wrapping: the program empties the air counter for each while the
    /// player's head is under (read R49-3b), which the breath sampler does.
    drowning_records: u32,

    // The connection to the servers.
    connected: bool,
    ended: bool,
    world_name: Option<String>,
    /// The rules of the server the player's character is on, from its first
    /// admission until the connection ends.
    server_rules: Option<&'static crate::server_rules::ServerRules>,
    /// The time in Norrath the server last gave, and when it came.
    time: Option<(crate::clock::GameTime, Instant)>,
    /// The world's guilds, and the player's own guild's members and
    /// invitations.
    guild: guild::Guild,
    /// Whether looted coins are shared with the group, once known.
    auto_split: Option<bool>,
    /// Corpse auto-consent: the server profile's settings, and what the
    /// player asked for since.
    auto_consent: corpse_consent::AutoConsent,
    /// `/played`'s fields from the latest Titanium profile, and when it
    /// came (checklist 6.490b).
    played: Option<(crate::played::PlayedTime, Instant)>,
    /// The primary bind point's zone, as this admission's profile said it
    /// (checklist 6.524).
    bound_in: Option<u16>,
    /// The login server's worlds, the world server's characters, and its
    /// answers to a character or a name the player asked for.
    login: login::Login,
    /// The world's own rules, which stay with it across admissions.
    rules: ruleset::Ruleset,
    /// The last revision given to a spawn, which never repeats.
    revision: u64,
    /// How many changes the facts may have had, which never goes back.
    facts: u64,
    /// The last count given to a spawn's motion, which never repeats.
    motion_count: u64,
    /// Revisions of independently projected lists, retained across restarts.
    skills_revision: u64,
    training_revision: u64,
    merchant_revision: u64,

    // The admission: from entering a zone until the next admission.
    session_id: Option<u64>,
    liquid_hazards: LiquidHazardInputs,
    alternate_advancement: crate::alternate_advancement::State,
    point_purchases: crate::purchases::State,
    bazaar: BazaarSearch,
    /// The player's own stun and unconsciousness, as the session and the
    /// posture owner said them.
    control: control::Control,
    /// What the admission lets the player do.
    capabilities: Vec<crate::Capability>,
    /// What the admission leaves to the player, which they may do once they
    /// turn it on.
    choices: Vec<crate::Capability>,
    /// The admission's zone, and what its header said.
    place: place::Place,
    /// What the player asked for that waits for its answer.
    requests: requests::Requests,
    /// The player's own death, the HP at which the server takes them as
    /// dead, and a bleed-out not yet reported.
    dying: dying::Dying,
    /// The transfer the server offered, its last placement in the same
    /// zone, and the pads the client crossed by itself.
    transfers: transfers::Transfers,
    /// The questions that wait for the player's consent, and the session's
    /// last word on them.
    consents: consents::Consents,
    /// The server's dialog that is open, and the last one's serial.
    popup: popup::Popup,
    player_inspection: Option<crate::inspection::PlayerInspection>,
    /// The chat server's channels the character is on, and its link.
    channels: channels::Channels,
    /// The book or note open to read.
    reading: Option<crate::books::BookText>,
    /// The tasks an NPC offers, until the player answers.
    task_offer: Option<crate::tasks::TaskOffer>,
    /// The tasks and quests the player holds and has finished.
    task_journal: crate::tasks::TaskJournal,
    /// The player's bandolier sets.
    bandolier: crate::bandolier::Bandolier,
    /// The tradeskill container whose combine waits for the server.
    combining: Option<crate::inventory::InventorySlot>,
    /// How the requests stand that the session waits for an answer to.
    waits: waits::Waits,
    /// The player's group, its invitation and a join on the way.
    groups: group::Groups,
    /// The target the server's answer to an assist names, until the player
    /// takes it, and the count of such answers: a front end that starts
    /// auto attack on an answer (`AttackOnAssist`, read R49-8 d) sees each
    /// once.
    assist: assist::Assist,
    /// The player's auto attack, as this client asked for it.
    attack: AutoAttack,
    /// The player's raid, its invitation and the raid news on the way.
    raids: raid::Raids,
    /// Item definitions the server sent for inspection.
    items: ItemCache,
    // Until any reset: the target, the motion granted and camping.
    target: Target,
    /// Host choices never reuse a correlation ID after a local reset.
    target_sequence: u64,
    /// How the session lets the player move: its grant, the speed inputs
    /// it asked for and took, and the movement worker's last word.
    moving: moving::Moving,
    /// The camp under way, where the next one ends and how the last ended.
    camping: camping::Camping,

    // The character: from admission until camping.
    player: Option<PlayerState>,
    /// `EQMac`'s own spawn level, separate from the character level used by gates.
    displayed_level: Option<u8>,
    vitals: Vitals,
    inventory: Inventory,
    inventory_moves: inventory_moves::Moves,
    /// When each inventory slot last changed, for what the player chose there.
    touches: item_choice::Touches,
    /// Where the player's coins are, as the session keeps and tells them.
    wallet: crate::money::Wallet,
    /// Cursor receipt is independent of the bank balance, which is not carried.
    known_cursor_coins: Option<crate::Coins>,
    /// The server's word that the player is berserk, for this admission.
    berserk: bool,
    /// How fed and watered the player is, as the server last said.
    nourishment: Option<crate::food::Nourishment>,
    casting: Casting,
    buffs: BuffTracker,
    /// The spellbook, the change in flight and the memorization gauge.
    spellbook: spellbook::Spellbook,
    /// The ability timers the session started, which servers keep across
    /// zones, and the abilities the server type offers.
    abilities: abilities::Abilities,

    // The zone's contents, the corpse and merchant among them.
    zone: zone::Zone,
}

impl ClientWorld {
    /// This admission's received AA facts, for display and the
    /// environmental effects; nothing in them sends.
    pub const fn alternate_advancement(&self) -> &crate::alternate_advancement::State {
        &self.alternate_advancement
    }

    /// Received adventure and leadership points, offers, ranks and results.
    #[must_use]
    pub const fn point_purchases(&self) -> &crate::purchases::State {
        &self.point_purchases
    }

    /// What tells one state of the player's facts from the next: it differs
    /// after every update but a movement and after an item move the player
    /// queues, so a sum over gear, buffs, skills and the like holds while it
    /// stays the same.
    #[must_use]
    pub const fn facts_revision(&self) -> (u64, u64) {
        (self.facts, self.buffs.revision())
    }

    /// Applies one update from the session and says what a front end must redo.
    /// The installed client's spell data tells lasting effects from instant ones.
    pub fn apply(
        &mut self,
        update: &WorldUpdate,
        now: Instant,
        spells: &dyn SpellCatalog,
    ) -> Changes {
        let before = self.shown_pools();
        if !matches!(update, WorldUpdate::Game(WorldEvent::Position { .. })) {
            self.facts = self.facts.wrapping_add(1);
        }
        let changes = self.take_update(update, now, spells);
        self.log_update(before, update);
        changes
    }

    fn take_update(
        &mut self,
        update: &WorldUpdate,
        now: Instant,
        spells: &dyn SpellCatalog,
    ) -> Changes {
        let mut changes = match update {
            WorldUpdate::Connection(link) => {
                let mut changes = self.connection(link.connected(), link.ended());
                changes.notices.push(Notice::Connection {
                    link: *link,
                    dead: self.dying.dead(),
                });
                changes
            }
            WorldUpdate::Game(event) => {
                let mut changes = self.event(event, now, spells);
                self.check_hide_movement(&mut changes);
                changes
            }
            WorldUpdate::ServerMessage {
                string_id,
                arguments,
                message_type,
            } => {
                // A failure releases Hide. A success may arrive after movement
                // already broke it, so only using Hide can start a new attempt.
                if *string_id == 345 && self.in_world() && self.displays_stealth() {
                    self.abilities.hide_origin = None;
                }
                Changes {
                    notices: vec![Notice::ServerString {
                        id: *string_id,
                        arguments: arguments.clone(),
                        message_type: *message_type,
                    }],
                    ..Changes::default()
                }
            }
            WorldUpdate::Chat(_)
            | WorldUpdate::SpellTable(_)
            | WorldUpdate::CheckingFiles(_)
            | WorldUpdate::FilesOutdated(_)
            | WorldUpdate::MovementPacketSnapshot(_)
            | WorldUpdate::PingTimes(_) => Changes::default(),
        };
        if !changes.ignored() {
            changes.merchant_trade = self.follow_trade(update);
        }
        self.void_requests();
        self.settle_looted_item(now);
        self.attack.news(changes.reset, changes.attack_ended);
        changes
    }

    /// Runs the world's clocks: doors the server leaves open swing shut,
    /// refreshed gems start their timers once the spells' timing is known,
    /// and casts that nothing ended run out.
    pub fn tick(&mut self, now: Instant, spells: &dyn SpellCatalog) {
        self.buffs.end_receive_frame();
        self.zone.doors.close_due(now);
        self.zone.pet_buffs.expire_early(now);
        self.bazaar.tick(now);
        self.casting.gems.resolve(spells);
        self.expire_casts(now);
        self.settle_looted_item(now);
    }

    /// The player's choice, from their options, of what a session may leave
    /// to them to turn on.
    pub fn choose(&mut self, chosen: Vec<crate::Capability>) {
        self.chosen = chosen;
    }

    /// The generation of the program played before any server says its own.
    pub const fn carry_as(&mut self, generation: crate::GameDialect) {
        self.generation = generation;
    }

    /// The generation of the client program played.
    #[must_use]
    pub const fn generation(&self) -> crate::GameDialect {
        self.generation
    }

    /// The rules of the server the player's character is on. None before a
    /// character enters the world, where nothing depends on them.
    #[must_use]
    pub const fn rules(&self) -> Option<&'static crate::server_rules::ServerRules> {
        self.server_rules
    }

    /// Plays by a server's rules from here on. Inventory moves planned under
    /// others are forgotten, and their results still drain.
    pub fn play_by(&mut self, rules: &'static crate::server_rules::ServerRules) {
        if self.server_rules != Some(rules) {
            self.inventory_moves.interrupt();
            self.follow_slots(&item_choice::Named::Nothing);
            self.server_rules = Some(rules);
        }
        self.generation = rules.server.dialect();
    }

    /// The player asked to play on a world of the login server's list, by
    /// its place; the list waits for the login server's answer.
    pub fn ask_server(&mut self, index: usize) {
        self.login.ask_server(index);
    }

    /// Forgets everything the servers said, for a new session: only the
    /// player's own choices stay, and the revisions go on from where they
    /// were, so nothing drawn for the old session matches the new one's.
    pub fn restart(&mut self) {
        *self = Self {
            chosen: std::mem::take(&mut self.chosen),
            generation: self.generation,
            revision: self.revision,
            facts: self.facts.wrapping_add(1),
            motion_count: self.motion_count,
            spellbook: self.spellbook.restarted(),
            skills_revision: self.skills_revision.wrapping_add(1),
            training_revision: self.training_revision.wrapping_add(1),
            merchant_revision: self.merchant_revision.wrapping_add(1),
            touches: self.touches.restarted(),
            attack: std::mem::take(&mut self.attack),
            ..Self::default()
        };
    }

    /// The player asked the session to camp, ending there. The camp the
    /// session then says began ends there; one already under way keeps
    /// its own end.
    pub fn camp_to(&mut self, to: crate::camp::CampTo) {
        self.camping.ask(to);
    }

    /// The player took off in a jump that costs `cost` endurance. The
    /// program takes the cost off the endurance it shows at take-off
    /// (Titanium 0x4acb38), ahead of the server; the server's next report
    /// replaces what is left. Without a report there is nothing to take it
    /// from.
    pub fn spend_endurance(&mut self, cost: u32) {
        let before = self.shown_pools();
        if let Some(endurance) = self.vitals.endurance.as_mut() {
            *endurance = endurance.saturating_sub(cost);
        }
        self.log_pools(before, pools::Cause::Own("Jump"));
    }

    /// Whether the player camped to the desktop, once: a front end ends the
    /// program when it is.
    pub fn take_leaving(&mut self) -> bool {
        self.camping.take_leaving()
    }

    /// Whether the player camped to the desktop and the program is to end.
    #[must_use]
    pub fn leaving(&self) -> bool {
        self.camping.leaving()
    }

    /// The last completed camp's scope and evidence, until the next camp or
    /// admission. A local deadline does not confirm server logout or cleanup.
    #[must_use]
    pub fn camp_completion(&self) -> Option<crate::camp::Completion> {
        self.camping.completion()
    }

    /// The player's own choice of target, which the client tells the session
    /// separately; what the session makes of it arrives as news.
    pub fn select_target(&mut self, spawn: Option<u16>) {
        self.target_sequence = self.next_target_request();
        self.replace_target(Target {
            selected: spawn,
            sent: false,
            revision: spawn
                .and_then(|id| self.zone.spawns.get(&id))
                .map(|spawn| spawn.revision),
            server_selected: false,
            request_id: self.target_sequence,
            reported_request: self.target.reported_request,
            authority: self.target.authority,
            accepts_updates: self.target.accepts_updates,
        });
    }

    /// The reported victim belongs to this selection. A new target can
    /// arrive without the server ever sending a clear for the previous one.
    fn replace_target(&mut self, next: Target) {
        if self.target.selected != next.selected || self.target.revision != next.revision {
            self.zone.target_of_target = None;
        }
        self.target = next;
    }

    /// The player opened a corpse; the server's word on it arrives as news.
    pub fn open_loot(&mut self, corpse_id: u16) {
        // Opening even the same corpse again starts over: what was asked of
        // it before is void.
        self.requests.end(Asked::Corpse);
        self.requests.end(Asked::Loot);
        let name = self
            .spawn(corpse_id)
            .map(|spawn| crate::entities::display_name(&spawn.state.name))
            .unwrap_or_default();
        self.zone.trade.loot = Some(Loot {
            corpse_id,
            name,
            granted: false,
            items: BTreeMap::new(),
            listed: false,
        });
    }

    /// The player is done looting.
    pub fn close_loot(&mut self) {
        self.zone.trade.loot = None;
        self.void_requests();
    }

    /// The target the server's answer to the player's assist names, taken
    /// once: a front end targets it as the player would.
    pub fn take_assisted(&mut self) -> Option<u16> {
        self.assist.take()
    }

    /// How many assist answers have named a target, wrapping, and the
    /// target the last one named. Unlike [`Self::take_assisted`], reading
    /// it takes nothing.
    #[must_use]
    pub const fn assist_answer(&self) -> (u32, Option<u16>) {
        self.assist.answer()
    }

    /// The player's HP, with what their items add, when the server's last
    /// report said they bled out, taken once: a front end reports it to the
    /// session (`eq_client_core::control::VitalsCommand::BledOut`).
    pub fn take_bled_out(&mut self) -> Option<i64> {
        self.dying.take_bled_out()
    }

    /// Dismisses the exact prompt whose answer the front end queued.
    /// The worker's disposition and the server's result arrive separately.
    pub fn dismiss_consent(&mut self, id: ConsentId) {
        self.consents.dismiss(id);
    }

    /// The titles and suffixes the player may choose from, as the latest
    /// list in this zone named them; none until the server sends one. No
    /// window asks for it yet: the title window is read (R49-14) but waits,
    /// as titles are outside Project 1999 and Quarm (Adam, 11-23).
    #[must_use]
    pub fn titles(&self) -> Option<&[eq_network_game::names::TitleChoice]> {
        self.zone.titles.as_deref()
    }

    /// The player answered or closed this task offer; a later offer stays.
    pub fn close_task_offer(&mut self, generation: u64) {
        let _ = self
            .task_offer
            .take_if(|offer| offer.generation == generation);
    }

    /// The player closed the book or note they were reading.
    pub fn close_reading(&mut self) {
        self.reading = None;
    }

    /// The chat server channels the character is on, in slot order: the
    /// first is `/1`.
    pub fn chat_channels(&self) -> &[String] {
        self.channels.joined()
    }

    /// How many times a chat server link has taken the login: a change says
    /// a link has just come up.
    #[must_use]
    pub const fn chat_links_up(&self) -> u64 {
        self.channels.logins()
    }

    /// Whether a chat server link is up: it has taken the login and not
    /// ended since.
    #[must_use]
    pub const fn chat_link_up(&self) -> bool {
        self.channels.up()
    }

    /// Puts away the received equipment report.
    pub fn close_player_inspection(&mut self) {
        self.player_inspection = None;
    }

    fn clear_inspected_spawn(&mut self, id: u16) {
        if self
            .player_inspection
            .as_ref()
            .is_some_and(|view| view.report.player_id == id)
        {
            self.close_player_inspection();
        }
    }

    /// The player asked to open a world container; the server's answer opens
    /// it.
    pub fn ask_container(&mut self, drop_id: u32) {
        let item = self
            .zone
            .objects
            .entries()
            .get(&drop_id)
            .is_some_and(|object| object.kind() == crate::ground::ObjectKind::Item);
        if item {
            if crate::generations::dialect(self.generation()).solicits_item_container_answers {
                self.remember_object_click(drop_id);
            }
            return;
        }
        self.zone.object_clicks.supersede();
        self.zone.asked_container = Some(waits::AskedContainer::new(drop_id));
    }

    /// The player closed the world container open for them; the server puts
    /// what it still held back in the inventory.
    pub fn close_container(&mut self) {
        let closing = self.zone.container.as_ref().map(|view| view.drop_id);
        self.zone.object_clicks.close(closing);
        self.zone.asked_container = None;
        self.zone.container = None;
    }

    /// The player is done trading.
    pub fn close_shop(&mut self) {
        self.zone.trade.merchant_slots.clear();
        if self.zone.trade.merchant.take().is_some() {
            self.merchant_revision = self.merchant_revision.wrapping_add(1);
        }
        self.void_requests();
    }

    /// The player asked a character to trade, holding something to hand
    /// over; their answer opens the window, the give window for an NPC.
    pub fn offer_trade(&mut self, with: u16) {
        let partner = match self.zone.spawns.get(&with).map(|spawn| spawn.state.kind) {
            Some(crate::SpawnKind::Player) => crate::exchange::Partner::Player,
            _ => crate::exchange::Partner::Npc,
        };
        self.zone.trade.exchange = Some(Exchange::asked(with, partner));
    }

    /// The player clicked Give; the server's word ends the window.
    pub fn give(&mut self) {
        if let Some(exchange) = self.zone.trade.exchange.as_mut() {
            exchange.given = true;
        }
    }

    /// A queued Titanium player-trade content change clears readiness only.
    /// Item and coin custody continue to follow their existing owners.
    pub fn reset_trade_acceptance(&mut self) {
        if uses_titanium_trade_rules(self.generation)
            && let Some(exchange) = self.zone.trade.exchange.as_mut()
            && exchange.partner == crate::exchange::Partner::Player
        {
            exchange.undo_clicks();
        }
    }

    /// The player closed the give window; what it held comes back as news.
    pub fn close_trade(&mut self) {
        self.zone.trade.exchange = None;
    }

    fn connection(&mut self, connected: bool, ended: bool) -> Changes {
        let transferring = self.transfers.pending();
        self.connected = connected;
        self.zone.entry_stage = crate::world::zone::EntryStage::Closed;
        self.ended = ended;
        if connected {
            self.zone.pet_buffs.accepts_staged_entry = false;
            return Changes::default();
        }
        self.reset(Reset::Lost {
            ended,
            transferring,
        })
    }

    /// Hands each kind of news to the part of the world it is about. Every
    /// kind has an arm, so a new kind of news is a compile error here.
    #[allow(
        clippy::too_many_lines,
        reason = "a dispatch table: one arm per kind of news, each a call"
    )]
    fn event(&mut self, event: &WorldEvent, now: Instant, spells: &dyn SpellCatalog) -> Changes {
        self.zone.pet_buffs.expire_early(now);
        let mut changes = Changes::default();
        let news = &mut changes;
        match event {
            WorldEvent::HazardAnswer(answer) => self.hazard_answer(answer, news),
            WorldEvent::SpellbookAnswer(answer) => self.spellbook_answer(answer, news, now),
            WorldEvent::CastAnswer(answer) => self.cast_answer(answer, news, now, spells),
            WorldEvent::PlayedTime(played) => self.played = Some((*played, now)),
            // The connection, the characters on offer and the admission.
            WorldEvent::WorldName { short_name } => {
                if self.world_name.as_deref() != Some(short_name.as_str()) {
                    self.guild.forget();
                }
                self.world_name = Some(short_name.clone());
            }
            // The time of day, and how the zone's sky looks.
            WorldEvent::TimeOfDay(time) => self.time = Some((*time, now)),
            WorldEvent::Sky(sky) => self.zone.sky = Some(*sky),
            WorldEvent::Weather(weather) => {
                // The session forwards this untagged event on its ordered
                // admitted stream. There is no report to carry between zones.
                if self.connected && self.session_id.is_some() && !self.transfers.pending() {
                    self.zone.weather = Some(*weather);
                    self.zone.weather_revision=self.zone.weather_revision.wrapping_add(1);
                } else {
                    news.ignore(self.out_of_phase().unwrap_or(Ignored::Unexpected));
                }
            }
            WorldEvent::ZoneDescription(description) => self.described(description),
            WorldEvent::ServerSelection {
                selection_id,
                servers,
            } => self.servers_offered(*selection_id, servers, news),
            WorldEvent::ServerRefused {
                selection_id,
                refusal,
            } => self.server_refused(*selection_id, refusal, news),
            WorldEvent::CharacterSelection {
                connection_id,
                selection_id,
                characters,
                creation,
                deletion,
            } => self.offered((*connection_id, *selection_id), characters, (*creation, *deletion), news),
            WorldEvent::CharacterDeletion(update) => news.replies.push(Reply::CharacterDeletion(update.clone())),
            WorldEvent::Entered {
                capabilities,
                choices,
                session_id,
                zone,
                zone_id,
                player,
                far_clip,
                server,
            } => {
                self.play_by(server.rules());
                return self.entered(
                    (capabilities, choices, *session_id),
                    (zone, *zone_id, *far_clip),
                    player,
                    now,
                );
            }
            WorldEvent::MotionAnswer(answer) => self.motion_answer(answer, news),
            WorldEvent::SpeedInputsAccepted(accepted) => {
                if !(self.in_world()
                    && self.session_id == Some(accepted.session_id)
                    && self.moving.speed_inputs_accepted(*accepted))
                {
                    news.ignore(self.out_of_admission(accepted.session_id).unwrap_or(Ignored::ByDesign));
                }
            }
            WorldEvent::ControlAnswer(answer) => self.control_answer(answer, news),
            WorldEvent::Death(death) => {
                if let Ok(id) = u16::try_from(death.spawn_id) {
                    self.clear_inspected_spawn(id);
                }
                return self.died(death, now);
            }
            WorldEvent::ZoningAnswer(answer) => self.zoning_answer(answer, news, now),
            WorldEvent::DeathThreshold(threshold) => self.dying.threshold(*threshold),
            WorldEvent::ZoneTransfer(offer) => return self.transfer(offer),
            WorldEvent::SameZoneRelocated(relocation) => {
                self.same_zone_relocated(*relocation, now, news);
            }
            WorldEvent::LocalPadCrossed(crossing) => {
                self.local_pad_crossed(*crossing, now, news);
            }
            WorldEvent::LocalPadCompleted(completed) => {
                self.local_pad_completed(*completed, now, news);
            }
            WorldEvent::Camp(status) => return self.camp_news(status, now),
            // A sound the server names, for the front end to play.
            WorldEvent::Effect(crate::effects::Effect::Sound(cue)) => news.sounds.push(cue.clone()),
            shake @ WorldEvent::Effect(crate::effects::Effect::CameraShake { duration, intensity }) => {
                if !crate::generations::dialect(self.generation).shows_camera_shake {
                    news.unshown = crate::gaps::variant_name(shake);
                } else if self.in_world() {
                    news.camera_shake = Some((*duration, *intensity));
                } else {
                    news.ignore(self.out_of_phase().unwrap_or(Ignored::Unexpected));
                }
            }

            // The worker sends this untagged update on the ordered zone stream.
            WorldEvent::Marquee(marquee) => {
                if self.in_world() {
                    news.marquee = Some(marquee.clone());
                } else {
                    news.ignore(self.out_of_phase().unwrap_or(Ignored::Unexpected));
                }
            }
            WorldEvent::PopupOpened(offer) => {
                if self.in_world() && self.accepts_reply(offer.session_id) && self.popup.is_new(offer) {
                    self.popup.offer(offer);
                } else {
                    news.ignore(self.out_of_admission(offer.session_id).unwrap_or(Ignored::Unexpected));
                }
            }
            WorldEvent::PopupAnswer(answer) => self.popup_answer(answer, news),
            WorldEvent::InspectionAnswer(answer) => self.inspection_answer(answer, news),
            WorldEvent::PlayerInspection(view) => {
                let id = view.report.player_id;
                let target_matches = if self.is_player(id) {
                    self.player().is_some_and(|player| player.name == view.name)
                } else {
                    self.spawn(id).is_some_and(|spawn| {
                        spawn.state.kind == crate::SpawnKind::Player && spawn.state.name == view.name
                    })
                };
                if self.in_world() && self.accepts_reply(view.session_id) && self.is_player(view.report.recipient_id) && target_matches {
                    self.player_inspection = Some(view.clone());
                } else {
                    news.ignore(self.out_of_admission(view.session_id).unwrap_or(Ignored::Unexpected));
                }
            }

            // Like weather, this untagged update follows the admitted stream.
            WorldEvent::Effect(crate::effects::Effect::Projectile(flight)) => {
                if self.in_world() {
                    news.projectile = Some(flight.clone());
                } else {
                    news.ignore(self.out_of_phase().unwrap_or(Ignored::Unexpected));
                }
            }

            WorldEvent::Effect(effect @ (crate::effects::Effect::Nimbus { .. } | crate::effects::Effect::Particles { .. })) => {
                if !crate::generations::dialect(self.generation).shows_spawn_effects {
                    news.unshown = crate::gaps::variant_name(event);
                } else if let Some(why) = self.out_of_zone_entry() {
                    news.ignore(why);
                } else {
                    news.spawn_effect = Some(effect.clone());
                }
            }

            // The world's answer to a character the player asked for.
            WorldEvent::CharacterCreation { name, outcome } => {
                self.created(name, *outcome, news);
            }

            // The world's own rules stay with it across admissions.
            WorldEvent::Rules(rules) => {
                if self.rules.apply(rules) {
                    self.skills_revision = self.skills_revision.wrapping_add(1);
                }
            }
            WorldEvent::NameSuggestion { selection_id, request_id, name } => {
                self.login.suggested(*selection_id, *request_id, name.clone());
            }
            WorldEvent::ZoneUnavailable { restored_selection, .. } => {
                if let Some((selection_id, slot)) = restored_selection
                    && crate::generations::dialect(self.generation).tells_entry_refused
                {
                    news.notices.push(Notice::EntryRefused {
                        selection_id: *selection_id,
                        slot: *slot,
                    });
                }
            }
            WorldEvent::Expansions(expansions) => self.rules.expansions_reported(*expansions),

            WorldEvent::BindAnswer(answer) if self.shows_bind_and_gm_notices() => self.bind_line(answer, news),
            WorldEvent::Gm(eq_network_game::gm::GmNotice::Kicked { name, .. }) if self.shows_bind_and_gm_notices() => {
                self.gm_line(name, local_notices::GmAction::Kick, news);
            }
            WorldEvent::Gm(eq_network_game::gm::GmNotice::Killed { name, .. }) if self.shows_bind_and_gm_notices() => {
                self.gm_line(name, local_notices::GmAction::Kill, news);
            }

            // The server names the victim, not the target it belongs to.
            // With no current selection the report cannot be saved for later.
            WorldEvent::TargetOfTarget(id) if crate::generations::dialect(self.generation).target_of_target_health => {
                if let Some(why) = self.out_of_phase() {
                    news.ignore(why);
                } else {
                    self.zone.target_of_target = id.filter(|&id| {
                        self.target.selected.is_some() && !self.target_stale()
                            && id != 0 && (self.is_player(id) || self.spawn(id).is_some())
                    });
                }
            }
            // Nothing here shows the world's other rules, its chat server,
            // or the rest of the zone header. Nor does it apply charm or other server
            // control or spin players; raw stun durations
            // are interpreted by the session's OwnStun. The target
            // the server sets, a quest's ding, a
            // sacrifice offer wait for their front ends too; until
            // one answers, an offer goes unanswered, as it did unread. A
            // skill's button ready again is not shown yet either. The official client's
            // sound for a quest's ding is
            // not known, so it stays silent (inferred, item 6.273). A voice
            // macro waits for its front end.
            // Popups and inspections use the worker's scoped events.
            // The guild's members and their changes, and an
            // invitation to join or rise in it, wait for a guild window; until
            // one answers, an invitation goes unanswered. Newly earned titles
            // wait for a window to choose one from. Other GM events and the
            // petition queue still await their front ends.
            // Installed spell providers consume table facts before admission staging.
            unshown @ (WorldEvent::SpellTable(_)
            | WorldEvent::ChatServer(_)
            | WorldEvent::ServerTick(_)
            | WorldEvent::Stun(_)
            | WorldEvent::Controlled(_)
            | WorldEvent::Spun
            | WorldEvent::Target(_)
            | WorldEvent::TargetOfTarget(_)
            | WorldEvent::SkillReset(_)
            | WorldEvent::Popup(_)
            | WorldEvent::VoiceMacro(_)
            | WorldEvent::InspectRequest { .. }
            | WorldEvent::InspectAnswer(_)
            | WorldEvent::NewTitles
            | WorldEvent::Gm(_)
            // Pinned past these before their front ends land (repin 6.561);
            // each waits for the client slice named.
            // RoF2's buff icons, mana and endurance pools: the RoF2 slices
            // (6.527, 6.538).
            | WorldEvent::BuffIcons(_)
            | WorldEvent::ResourcePercent { .. }
            | WorldEvent::ResourcePool { .. }
            // The potion belt waits for its window.
            | WorldEvent::PotionBelt(_)
            // The guild bank as EQEmu tells it: the gap log thread's guild
            // bank slices (6.563).
            | WorldEvent::GuildBank(_)
            // The machine's weekly account left for the world; the session
            // host keeps the date it went (the installed client's own
            // `LastSysInfoDate` stamp). Nothing about the world changed.
            | WorldEvent::SystemInfoReported { .. }
            // Preserve unread generations in the gap file.
            | WorldEvent::BindAnswer(_)) => {
                // Each still counts in the session's gap file, by kind.
                news.unshown = crate::gaps::variant_name(unshown);
            }
            // The zone and what is in it.
            WorldEvent::BoatControl(packet) => {
                if let Some(why) = self.out_of_phase() { news.ignore(why); }
                else { self.zone.boat_notice = Some(*packet); }
            }
            WorldEvent::BoatAnswer(answer) => self.boat_answer(answer, news),
            WorldEvent::Carriers(updates) => { for update in updates { self.zone.carriers.apply(*update); } },
            WorldEvent::Spawns(spawns) => {
                for spawn in spawns {
                    self.clear_inspected_spawn(spawn.spawn_id);
                }
                self.zone.appear(spawns, &mut self.revision, now);
                self.reconcile_pet_buffs();
            }
            WorldEvent::Despawn(id) => {
                if self.target.selected == Some(*id) {
                    // Titanium's DeleteSpawn handler ends attack and clears
                    // exactly the target being removed (0x4581b7, read6.699).
                    self.select_target(None);
                    news.attack_ended = true;
                }
                self.clear_inspected_spawn(*id);
                self.zone.vanish(*id);
                self.reconcile_pet_buffs();
            }
            WorldEvent::Consideration(consideration) => {
                let id = consideration.target_id;
                self.zone.considered.insert(id, consideration.color);
                news.notices.push(Notice::Consideration {
                    consideration: *consideration,
                    name: self.zone.name(id),
                    color: self.consider_color(id),
                });
            }
            WorldEvent::LootAnswer(answer) => self.loot_answer(answer, now, news),
            WorldEvent::TaskAnswer(answer) => self.task_answer(answer, news),
            WorldEvent::Bandoliers(sets) => {
                self.bandolier_told(crate::bandolier::Bandolier::Told(sets.clone()), news);
            }
            WorldEvent::BandoliersUnknown => {
                self.bandolier_told(crate::bandolier::Bandolier::Unknown, news);
            }
            WorldEvent::BandolierAnswer(answer) => self.bandolier_answer(answer, news),
            WorldEvent::CombatAnswer(answer) => self.combat_answer(answer, news),
            WorldEvent::Damage(damage) => self.damage(damage, now, spells, news),
            WorldEvent::Animation(animation) => self.motion_news(*animation, news),
            WorldEvent::TargetAnswer(answer) => self.target_answer(answer, news),
            WorldEvent::Visibility {
                spawn_id,
                state,
            } => self.zone.visibility(*spawn_id, *state),
            WorldEvent::HideAndSneakEnded => {
                if self.displays_stealth() { self.end_stealth(news); }
                else { news.unshown = Some("HideAndSneakEnded"); }
            }
            WorldEvent::SightAnswer(answer) => self.sight_answer(answer, news),
            WorldEvent::Appearance { spawn_id, change } => self.apply_appearance(*spawn_id, change),
            WorldEvent::FaceChanged { spawn_id, features, .. } => {
                self.zone.features(*spawn_id, *features);
                if let Some(player) = self.player.as_mut().filter(|p| Some(p.spawn_id) == *spawn_id) {
                    player.appearance.set_features(*features);
                }
            }
            WorldEvent::Renamed {
                spawn_id, new_name, ..
            } => self.zone.rename(*spawn_id, new_name),
            WorldEvent::CorpseMoved { spawn_id, position } => {
                self.zone.corpse_moved(*spawn_id, *position);
            }
            WorldEvent::BecameCorpse { spawn_id, position } => {
                self.zone.corpse_placed(*spawn_id, *position, now);
            }
            WorldEvent::TitleChanged { spawn_id, change } => self.retitle(*spawn_id, change),
            // How /who lists a player, and the guilds it names.
            WorldEvent::Listing { spawn_id, change } => {
                if let Some(notice) = self.rank_notice(*spawn_id, *change) {
                    news.notices.push(notice);
                }
                if let Some(spawn) = self.zone.spawns.get_mut(spawn_id) {
                    let state = &mut spawn.state;
                    who::relist(*change, &mut state.level, &mut state.listing);
                }
                if self.is_player(*spawn_id)
                    && let Some(player) = self.player.as_mut()
                {
                    let guild = player.listing.guild;
                    who::relist_own(*change, self.generation, player, &mut self.displayed_level);
                    if guild != player.listing.guild {
                        self.guild.forget();
                    }
                }
            }
            WorldEvent::ListingAnswer(answer) => self.listing_answer(answer, news),
            // The Options page shows the character's filters; the session
            // keeping them, or refusing a set this client fitted to the
            // generation first, is not news for the player.
            WorldEvent::ServerFiltersKept { .. } | WorldEvent::ServerFiltersRefused { .. } => {}
            WorldEvent::ReportAnswer(answer) => self.report_answer(answer, news),
            WorldEvent::ChatAnswer(answer) => self.chat_answer(answer, news),
            WorldEvent::GuildNames(names) => self.guild.named(names),
            WorldEvent::Guild(update) => {
                if self.connected && self.session_id.is_some() && !self.transfers.pending() {
                    self.guild.apply(update, self.player.as_ref());
                } else {
                    news.ignore(self.out_of_phase().unwrap_or(Ignored::Unexpected));
                }
            }
            WorldEvent::LastName { name, last_name } => self.last_name(name, last_name),
            // The name tag follows the zone's own last-name update, not this.
            WorldEvent::SurnameAnswer {
                accepted,
                last_name,
            } => match &self.player {
                Some(player) if self.session_id.is_some() => {
                    news.notices.push(Notice::SurnameAnswer {
                        accepted: *accepted,
                        name: player.name.clone(),
                        last_name: last_name.clone(),
                    });
                }
                _ => news.ignore(self.out_of_phase().unwrap_or(Ignored::NotAdmitted)),
            },
            // The titles the player may choose: kept, the latest replacing
            // the one before, only where the session offers them, until the
            // zone changes.
            WorldEvent::TitleList(titles) => {
                if self.in_world() && self.can(crate::Capability::Titling) {
                    self.zone.titles = Some(titles.clone());
                } else {
                    news.ignore(self.out_of_phase().unwrap_or(Ignored::Unsupported));
                }
            }
            WorldEvent::Posture { spawn_id, posture } => {
                let player = self.is_player(*spawn_id);
                // A first standing, as the session reports a player at zone
                // entry, is the posture they enter with (read R24), not a
                // change; any other first posture, and any change of a known
                // one, is. The rule is the same for every generation, so on
                // the Mac-era client, whose entry is unread and whose posture
                // stays unknown after it, a first stand after a zone-in no
                // longer ends autorun as it did before.
                let before = self.zone.player_posture;
                let next = if player { posture.reported_over(before) } else { *posture };
                if player
                    && before != Some(next)
                    && !(before.is_none() && next == PostureState::Standing)
                {
                    self.player_posture_changes = self.player_posture_changes.wrapping_add(1);
                }
                self.zone.posture(*spawn_id, next, player);
            }
            WorldEvent::FeignHeld(held) => self.zone.feign_held = *held,
            WorldEvent::HealthPercent { spawn_id, percent } => {
                self.health_percent(*spawn_id, *percent);
            }
            WorldEvent::Position {
                spawn_id,
                position,
                velocity,
                forward,
                // A carrier's turn reaches its pose through the session's
                // carrier report. [I] Other spawns keep the reported heading.
                turn: _,
            } => self.position(*spawn_id, (*position, *velocity, *forward), now, news),
            WorldEvent::WearChange(change) => self.wear(change),
            WorldEvent::Doors(update) => self.zone.doors.apply_for(update, now, self.generation),
            WorldEvent::DoorAnswer(answer) => self.door_answer(answer, news),
            WorldEvent::Objects(update) => self.objects_news(update, news),
            WorldEvent::ObjectAnswer(answer) => self.object_answer(answer, news),

            // The player character.
            WorldEvent::Level {
                current,
                experience,
                ..
            } => self.level_news(*current, *experience, news),
            WorldEvent::Skill { skill_id, value } => self.skill_news(*skill_id, *value, news),
            WorldEvent::Disciplines(list) => self.disciplines_news(list, news),
            WorldEvent::ProfileTypeInvalidated(answer) => self.profile_type_invalidated(answer, news),
            WorldEvent::AdvancementAnswer(answer) => self.advancement_answer(answer, news),
            WorldEvent::DisciplineReuse(reuse) => self.casting.discipline_timers.set(*reuse, now),
            WorldEvent::LinkedReuse(reuse) => self.casting.linked_timers.set(*reuse, now),
            WorldEvent::Discipline(discipline) => {
                use crate::disciplines::Active;
                self.casting.active_discipline = discipline.map_or(Active::Inactive, Active::EqMac);
            }
            WorldEvent::DisciplineAnswer(answer) => self.discipline_answer(answer, news),
            WorldEvent::Mana(mana) => self.vitals.mana = Some(*mana),
            WorldEvent::Resources { mana, endurance } => {
                self.vitals.mana = Some(*mana);
                self.vitals.endurance = Some(*endurance);
            }
            WorldEvent::Experience(value) => self.vitals.experience = Some(*value),
            WorldEvent::HitPoints {
                spawn_id,
                current,
                maximum,
                items,
            } => self.hp_news(
                *spawn_id,
                ReportedHp {
                    current: *current,
                    maximum: *maximum,
                    items: *items,
                },
                news,
            ),

            // What the player owns and trades.
            WorldEvent::Inventory(update) => {
                self.object_click_inventory(update);
                let before = self.offering();
                self.inventory_news(update, news);
                self.reconsider(&before);
            }
            WorldEvent::InventoryAnswer(answer) => self.inventory_answer(answer, news),
            WorldEvent::ItemDetails(item) => self.items.insert(item.as_ref().clone()),
            // The session keeps the coins and says where they are.
            WorldEvent::Coins(coins) => {
                self.wallet.purse = Some(*coins);
                news.trade = true;
            }
            WorldEvent::CoinAnswer(answer) => self.coin_answer(answer, news),
            WorldEvent::CoinsElsewhere {
                cursor,
                bank,
                given,
                offered,
            } => {
                self.known_cursor_coins = Some(*cursor);
                let before = self.offering();
                self.wallet.cursor = *cursor;
                self.wallet.bank = Some(*bank);
                self.wallet.given = *given;
                self.wallet.offered = *offered;
                self.reconsider(&before);
                news.trade = true;
            }
            // Whether looted coins are shared: the profile's, and the player's
            // change of it, which the official client always answers with a
            // line (R8).
            WorldEvent::AutoSplit(on) => self.auto_split = Some(*on),
            WorldEvent::PurchaseAnswer(answer) => self.purchase_answer(answer, news),
            WorldEvent::CorpseAutoConsent(reported) => {
                self.auto_consent.report(*reported);
            }
            WorldEvent::CorpseAnswer(answer) => self.corpse_answer(answer, news),
            // The bind point's zone, as each zone-in's profile says it: the
            // server sends no change when a bind lands (inferred, 6.524).
            WorldEvent::BoundIn { zone_id } => self.bound_in = Some(*zone_id),
            // A banker's change: the purse and the bank as they now stand.
            WorldEvent::CoinsChanged(banker) => {
                self.wallet.purse = Some(banker.purse);
                self.wallet.bank = Some(banker.bank);
                news.trade = true;
            }
            WorldEvent::Loot(update) => self.loot_news(update, now, news),
            WorldEvent::Bazaar(event) => self.bazaar_event(event, now, news),
            WorldEvent::BazaarAnswer(answer) => self.bazaar_answer(answer, news),
            WorldEvent::Merchant(update) => self.merchant_news(update, news),
            WorldEvent::MerchantAnswer(answer) => self.merchant_answer(answer, news),
            WorldEvent::Exchange(update) => self.exchange_news(update, news),
            WorldEvent::TradeAnswer(answer) => self.trade_answer(answer, news),

            // The player's abilities.
            WorldEvent::AbilitiesOffered(offered) => self.abilities.offer(offered),
            WorldEvent::Berserk(berserk) => self.berserk = *berserk,
            WorldEvent::SkillReady(skill) => self.skill_ready(*skill),
            WorldEvent::KnightAnswer(answer) => self.knight_answer(answer, news, now),
            WorldEvent::AbilityAnswer(answer) => self.ability_answer(answer, now, news),
            WorldEvent::AskAnswered(answer) => Self::ask_answered(answer, news),
            WorldEvent::Tracking(update) => self.tracking_news(update, news),
            WorldEvent::BindWound(update) => Self::bind_wound(update, news),
            WorldEvent::WhoList(list) => news.notices.push(Notice::WhoList(list.clone())),
            // News of raids, and a raid request the session would not send.
            WorldEvent::Raid(update) => {
                let notice = self.raids.apply(update, self.player.as_ref());
                news.notices.extend(notice.map(Notice::Raid));
            }
            WorldEvent::FindGeometry(geometry) => {
                if self.accepts_reply(geometry.session_id) {
                    news.find_geometry = Some(geometry.clone());
                } else {
                    news.ignore(self.out_of_reply(geometry.session_id).unwrap_or(Ignored::Unexpected));
                }
            }
            WorldEvent::RaidRefused(refused) => self.raid_refused(refused, news),
            // Dice nearby, the server's answer to an assist, and a roll,
            // emote or assist the session would not send.
            WorldEvent::Roll(roll) => news.notices.push(Notice::Roll(roll.clone())),
            WorldEvent::Assisted(answer) => self.assist.apply(answer.target),
            // The chat server's channels (recording checklist 6.509).
            WorldEvent::Channel(event) => {
                news.notices
                    .extend(self.channels.apply(event).map(Notice::Channel));
            }
            WorldEvent::ChannelLink(link) => {
                news.notices
                    .extend(self.channels.link(*link).map(Notice::Channel));
            }
            WorldEvent::SocialAnswer(answer) => self.social_answer(answer, news),

            // Food and drink: the session eats and drinks for the player.
            WorldEvent::Nourishment(nourishment) => self.nourishment = Some(*nourishment),
            WorldEvent::NothingToEat { food, water } => news.notices.push(Notice::NothingToEat {
                food: *food,
                water: *water,
            }),
            // Players' corpses: the server's word on consents, and what the
            // session would not send.
            WorldEvent::Consent(consent) => {
                let own = self
                    .player
                    .as_ref()
                    .is_some_and(|player| player.name.eq_ignore_ascii_case(&consent.owner));
                news.notices.push(Notice::Consent {
                    consent: consent.clone(),
                    own,
                });
            }
            // The player's pet: whose pet a spawn is, its buffs, and the
            // commands the session would not send.
            WorldEvent::PetOwner { spawn_id, owner } => {
                let player = self.player.as_ref().map(|player| player.spawn_id);
                self.zone.pet_owner(*spawn_id, *owner, player);
                self.reconcile_pet_buffs();
            }
            WorldEvent::Charm(charm) => {
                let player = self.player.as_ref().map(|player| player.spawn_id);
                self.zone.pet_charm(*charm, player);
                self.reconcile_pet_buffs();
            }
            WorldEvent::PetAnswer(answer) => self.pet_answer(answer, news),
            WorldEvent::PetBuffs(buffs) => self.receive_pet_buffs(buffs, now, news),
            WorldEvent::FoodAnswer(answer) => self.food_answer(answer, news),
            WorldEvent::PoisoningAnswer(answer) => self.poisoning_answer(answer, news),
            // The server's own inventory record takes the poison out.
            WorldEvent::PoisonAnswered(answer) => {
                if self.in_world() {
                    news.notices.push(Notice::PoisonAnswered {
                        applied: answer.applied,
                    });
                } else {
                    news.ignore(self.out_of_phase().unwrap_or(Ignored::Unexpected));
                }
            }
            // A book or note to read, and a request the session would not send.
            WorldEvent::BookText(text) => {
                if self.in_world() && text.window(self.generation).is_some() {
                    self.reading = Some(text.clone());
                } else {
                    news.ignore(self.out_of_phase().unwrap_or(Ignored::Unsupported));
                }
            }
            WorldEvent::ReadAnswer(answer) => self.read_answer(answer, news),
            // A combine under way or judged, and one the session would not send.
            WorldEvent::Combine(update) => {
                self.combining = match update {
                    crate::tradeskills::CombineUpdate::Started(container) => Some(*container),
                    crate::tradeskills::CombineUpdate::Answered => None,
                };
            }
            WorldEvent::CombineAnswer(answer) => self.combine_answer(answer, news),
            WorldEvent::RequestWait(wait) => {
                if self.session_id == Some(wait.session_id) {
                    self.wait_news(wait.event);
                } else {
                    news.ignore(Ignored::Earlier);
                }
            }
            // News of groups, and a group request the session would not send.
            WorldEvent::Group(update) => {
                let notice = self.groups.apply(update, self.player.as_ref());
                news.notices.extend(notice.map(Notice::Group));
            }
            WorldEvent::GroupAnswer(answer) => self.group_answer(answer, news),
            WorldEvent::GuildAnswer(answer) => self.guild_answer(answer, news),
            WorldEvent::Resurrection(offer) => {
                if self.in_world() && self.session_id == Some(offer.id.session_id) {
                    self.consents.offer_resurrection(offer);
                } else {
                    news.ignore(self.out_of_admission(offer.id.session_id).unwrap_or(Ignored::Unexpected));
                }
            }
            WorldEvent::TranslocateOffer(offer) => {
                if self.in_world() && self.session_id == Some(offer.id.session_id) {
                    self.consents.offer_translocate(offer);
                } else {
                    news.ignore(self.out_of_admission(offer.id.session_id).unwrap_or(Ignored::Unexpected));
                }
            }
            // Nothing is lost: the session's own question follows where it
            // asks one. Raw decoder observations never authorize a prompt (including
            // protocols whose session policy holds Sacrifice).
            WorldEvent::SacrificeOffer(_) => news.ignore(Ignored::ByDesign),
            WorldEvent::SacrificeQuestion(offer) => {
                if self.in_world() && self.session_id == Some(offer.id.session_id)
                    && offer.id.kind == ConsentKind::Sacrifice
                {
                    let caster = self.spawn(offer.offer.caster_id).map(|spawn| spawn.state.name.clone());
                    self.consents.offer_sacrifice(offer, caster);
                } else {
                    news.ignore(self.out_of_admission(offer.id.session_id).unwrap_or(Ignored::Unexpected));
                }
            }
            WorldEvent::DuelOffer(question) => {
                if self.in_world() && self.session_id == Some(question.id.session_id) {
                    self.consents.challenge(*question);
                } else {
                    news.ignore(self.out_of_admission(question.id.session_id).unwrap_or(Ignored::Unexpected));
                }
            }
            WorldEvent::OfferAnswer(answer) => {
                if !self.offer_answer(answer, news) {
                    news.unshown = crate::gaps::variant_name(event);
                }
            }
            WorldEvent::Duel(update) => self.duel_news(*update, news),
            WorldEvent::DuelNews(told) => self.duel_told(*told, news),
            WorldEvent::YellForHelp { spawn_id } => {
                // A spawn the player cannot name says nothing.
                match self.party(u32::from(*spawn_id)) {
                    Party::Named(name) if self.in_world() => {
                        let bearing = self.yell_bearing(*spawn_id);
                        news.notices.push(Notice::YellForHelp { name, bearing });
                    }
                    _ => news.ignore(self.out_of_phase().unwrap_or(Ignored::ByDesign)),
                }
            }
            // The program adds the player's own rise to the base stat with
            // no line, which this client does not keep apart from the
            // profile yet (a follow-up to read R49-6f); another spawn's is
            // told with a line that names no one.
            WorldEvent::StatsChanged(change) => match u16::try_from(change.spawn_id) {
                Ok(id) if self.in_world() && !self.is_player(id) => {
                    news.notices.push(Notice::OthersStatChanged {
                        lowered: change.amount < 0,
                    });
                }
                Ok(id) if self.in_world() && self.is_player(id) => {}
                _ => news.ignore(self.out_of_phase().unwrap_or(Ignored::Unexpected)),
            },
            // The Titanium program says each coin with the giver's name and
            // always plays sound 0x8d (read R49-6g); elsewhere only the coins
            // are told. The items and the experience come with the server's
            // own lines, and the session adds the coins to the purse.
            WorldEvent::Reward(reward) if self.in_world() && prints_r49_6_lines(self.generation) => {
                let giver = reward
                    .giver_id
                    .map(|id| match self.party(u32::from(id)) {
                        Party::Named(name) => name,
                        Party::Player | Party::Unseen => String::new(),
                    })
                    .unwrap_or_default();
                if reward.coins != crate::Coins::default() {
                    news.notices.push(Notice::QuestReward {
                        coins: reward.coins,
                        giver,
                    });
                }
                news.sounds.push(crate::effects::Cue::Number(QUEST_REWARD_SOUND));
            }
            WorldEvent::Reward(reward) => {
                let coins = reward.coins;
                if let Some(why) = self.out_of_phase() {
                    news.ignore(why);
                } else if coins != crate::Coins::default() {
                    news.notices.push(Notice::Reward(coins));
                }
            }
            // `EQEmu`'s fixed sound record is a quest reward of nothing to the
            // Titanium program, which plays its sound (read R49-6g).
            WorldEvent::Ding => {
                if let Some(why) = self.out_of_phase() {
                    news.ignore(why);
                } else if prints_r49_6_lines(self.generation) {
                    news.sounds.push(crate::effects::Cue::Number(QUEST_REWARD_SOUND));
                }
            }
            WorldEvent::ConsentClosed { id, closure } => {
                if self.session_id == Some(id.session_id) {
                    self.consents.closed(*id, *closure);
                    // A duel's question has no prompt yet (the duel slice), so
                    // its end says nothing, as before the repin (6.561).
                    let prompted = match id.kind {
                        ConsentKind::Resurrection | ConsentKind::Translocate | ConsentKind::Sacrifice => true,
                        ConsentKind::Duel => false,
                    };
                    if *closure == ConsentClosure::Expired && prompted {
                        news.notices.push(Notice::ConsentExpired(id.kind));
                    }
                } else {
                    news.ignore(self.out_of_admission(id.session_id).unwrap_or(Ignored::Unexpected));
                }
            }
            // Training at a guildmaster, and the practice points it spends.
            WorldEvent::Training(update) => self.training_news(update, news),
            WorldEvent::TrainingAnswer(answer) => self.training_answer(answer, news),
            WorldEvent::PracticePoints(points) => {
                if let Some(player) = self.player.as_mut() {
                    player.practice_points = Some(*points);
                    self.zone.training_points_uncertain = false;
                    news.trade = true;
                } else {
                    news.ignore(Ignored::NotAdmitted);
                }
            }

            // The player's spells.
            WorldEvent::Spell(update) => {
                if let crate::SpellUpdate::Began { caster_id, spell_id, .. } = update
                    && let Some(line) = self.other_cast_begin(*caster_id, *spell_id, spells) {
                    news.notices.push(line);
                }
                self.spell(update, now, news);
            }
            WorldEvent::BuffSnapshot(buffs) => self.buff_snapshot(buffs, now, news),
            WorldEvent::Buff(update) => {
                if crate::generations::dialect(self.generation).tracks_active_discipline && let Some(player) = self.player.as_ref()
                {
                    self.casting.active_discipline.observe_titanium(player.spawn_id, update);
                }
                self.buff(update, now, news);
            }
            WorldEvent::BuffCancellation(update) => {
                if self.accepts_reply(update.session_id) && !self.dying.dead() {
                    self.buffs.cancellation_news(update.clone());
                    news.notices.push(Notice::BuffCancellation(update.clone()));
                } else { news.ignore(self.out_of_admission(update.session_id).unwrap_or(Ignored::Unexpected)); }
            }
            WorldEvent::SpellEffect(effect) => self.spell_effect(effect, (now, spells), news),
            WorldEvent::SpellBook(book) => self.spellbook.received(book),
            WorldEvent::BookAction(status) => self.book_action_news(status),
        }
        changes
    }

    /// A death: a spawn becomes a corpse, and the player's own death holds
    /// them until the server offers to return them home.
    fn died(&mut self, death: &Death, now: Instant) -> Changes {
        let target_died = self.target.selected.map(u32::from) == Some(death.spawn_id);
        if target_died {
            // The received death, not its chat line or later corpse rename,
            // ends this target's attack (0x4a8cd5, read6.699).
            self.select_target(None);
        }
        let killed = u16::try_from(death.spawn_id).ok().filter(|id| {
            self.player
                .as_ref()
                .is_some_and(|player| u32::from(player.spawn_id) == death.killer_id)
                && self
                    .zone
                    .spawns
                    .get(id)
                    .is_some_and(|spawn| spawn.state.kind == crate::SpawnKind::Npc)
        });
        let own = self
            .player
            .as_ref()
            .is_some_and(|player| u32::from(player.spawn_id) == death.spawn_id);
        let already_dead = own && self.dying.dead();
        // Who died and who killed them, named before the corpse takes its
        // name; a death of no one the player knows says nothing.
        let slain = if already_dead {
            None
        } else {
            match self.party(death.spawn_id) {
                Party::Unseen => None,
                victim => Some(Notice::Slain {
                    victim,
                    killer: self.party(death.killer_id),
                }),
            }
        };
        if let Ok(id) = u16::try_from(death.spawn_id) {
            self.zone.corpse(
                id,
                death.corpse_name.as_deref(),
                (self.generation, now),
                &mut self.revision,
            );
            self.zone.casts.remove(&id);
            self.reconcile_pet_buffs();
        }
        let mut changes = if self
            .player
            .as_ref()
            .is_none_or(|player| u32::from(player.spawn_id) != death.spawn_id)
        {
            Changes::default()
        } else {
            self.own_health(0);
            self.dying.reported(death, now);
            // The server closes a window the player dies with.
            self.zone.trade.exchange = None;
            if already_dead {
                Changes::default()
            } else {
                self.reset(Reset::Died)
            }
        };
        changes.notices.splice(0..0, slain);
        changes.kills.extend(killed);
        changes.attack_ended |= target_died;
        changes
    }

    /// News of a duel: a challenge with no question to answer, a duel the
    /// player is part of beginning, or a TAKP client turning the player's
    /// down. A challenge the session asks about comes as its question
    /// instead.
    fn duel_news(&mut self, update: crate::socials::DuelUpdate, news: &mut Changes) {
        use crate::socials::DuelUpdate;
        if !self.in_world() {
            news.ignore(self.out_of_phase().unwrap_or(Ignored::Unexpected));
            return;
        }
        let name = |world: &Self, id: u16| match world.party(u32::from(id)) {
            Party::Named(name) => name,
            Party::Player | Party::Unseen => "Someone".to_owned(),
        };
        let own = |world: &Self, id: u16| world.is_player(id);
        let notice = match update {
            // The question asks it, where the session offers one; the
            // player's own record is a server passing an acceptance back.
            DuelUpdate::Challenge { from }
                if !own(self, from)
                    && !self.capabilities().contains(&crate::Capability::Dueling) =>
            {
                DuelNotice::Challenged(name(self, from))
            }
            // A Titanium session tells what the program makes of its own
            // refusal ([`WorldEvent::DuelNews`]).
            DuelUpdate::Challenge { .. } | DuelUpdate::AutoDeclined { .. } => return,
            // The Titanium program has no case for an incoming 0x1b09 (read
            // R49-6); its session tells the duel's start.
            DuelUpdate::Accepted { .. } if !tells_duel_accepted(self.generation) => return,
            DuelUpdate::Accepted {
                challenger,
                accepter,
            } => {
                if own(self, challenger) && !own(self, accepter) {
                    DuelNotice::Begun(name(self, accepter))
                } else if own(self, accepter) && !own(self, challenger) {
                    DuelNotice::Begun(name(self, challenger))
                } else {
                    news.ignore(Ignored::ByDesign);
                    return;
                }
            }
            DuelUpdate::Refused { from, reason } => DuelNotice::Refused {
                from: name(self, from),
                reason,
            },
        };
        news.notices.push(Notice::Duel(notice));
    }

    /// What a Titanium duel means to the player, as its session tells it
    /// (read R49-6): each the program's line, with the names it takes.
    fn duel_told(&self, told: crate::socials::DuelNews, news: &mut Changes) {
        use crate::socials::DuelNews;
        if !self.in_world() {
            news.ignore(self.out_of_phase().unwrap_or(Ignored::Unexpected));
            return;
        }
        let name = |id: u16| match self.party(u32::from(id)) {
            Party::Named(name) => name,
            Party::Player | Party::Unseen => "Someone".to_owned(),
        };
        let own = || {
            self.player
                .as_ref()
                .map(|player| crate::entities::display_name(&player.name))
                .unwrap_or_default()
        };
        let notice = match told {
            DuelNews::Challenged { by } => DuelNotice::Challenged(name(by)),
            DuelNews::Begun { with } => DuelNotice::Begun(name(with)),
            DuelNews::Challenging { target } => DuelNotice::Challenging(name(target)),
            DuelNews::Accepting { challenger } => DuelNotice::Accepting(name(challenger)),
            DuelNews::NoPlayerTarget => DuelNotice::NoPlayerTarget,
            DuelNews::NotYourself => DuelNotice::NotYourself,
            DuelNews::AlreadyDueling { at_opponent } => DuelNotice::AlreadyDueling { at_opponent },
            DuelNews::ConsideringAnother => DuelNotice::ConsideringAnother,
            DuelNews::Won { over } => DuelNotice::Won {
                own: own(),
                over: name(over),
            },
            DuelNews::Ended { opponent } => DuelNotice::Ended(name(opponent)),
            DuelNews::TurnedDown { by, reason } => DuelNotice::TurnedDown {
                by: name(by),
                reason,
            },
            DuelNews::Lapsed { target } => DuelNotice::Lapsed(name(target)),
            DuelNews::Forfeited { opponent } => DuelNotice::Forfeited {
                own: own(),
                opponent: name(opponent),
            },
            // The Mac era's `/decline` answers (6.622). This client offers
            // no `/decline` yet, so these come only once it does; the
            // program's lines, in our words where the installation lacks
            // them.
            DuelNews::Declining { challenger } => {
                let challenger = name(challenger);
                news.notices.push(Notice::ProgramLine {
                    string_id: 0x33be,
                    said: format!("You decline {challenger}'s challenge."),
                    arguments: vec![challenger],
                    lines: Vec::new(),
                });
                return;
            }
            DuelNews::NothingToDecline => {
                news.notices.push(Notice::ProgramLine {
                    string_id: 0x33bf,
                    said: "You have no challenge to decline.".to_owned(),
                    arguments: Vec::new(),
                    lines: Vec::new(),
                });
                return;
            }
            DuelNews::DecliningWhileDueling => {
                news.notices.push(Notice::ProgramLine {
                    string_id: 0x33bd,
                    said: "You can't decline while dueling.".to_owned(),
                    arguments: Vec::new(),
                    lines: Vec::new(),
                });
                return;
            }
        };
        news.notices.push(Notice::Duel(notice));
    }

    /// Where a yeller stands from the player, as the Titanium program
    /// picks its line (read R49-6d, 0x452dc6): the angle between the
    /// player's heading and the bearing to the yeller, folded to half a
    /// turn. No range is tested. None off Titanium, or without both
    /// places.
    fn yell_bearing(&self, spawn_id: u16) -> Option<YellBearing> {
        if !prints_r49_6_lines(self.generation) {
            return None;
        }
        let own = self.player.as_ref()?.position;
        let yeller = self.zone.spawns.get(&spawn_id)?.state.position;
        Some(YellBearing::between(own, yeller))
    }

    /// Who a spawn ID names in a death: the player, a spawn by the name
    /// players see, or no one the player can name.
    fn party(&self, spawn_id: u32) -> Party {
        if self
            .player
            .as_ref()
            .is_some_and(|player| u32::from(player.spawn_id) == spawn_id)
        {
            return Party::Player;
        }
        u16::try_from(spawn_id)
            .ok()
            .filter(|id| *id != 0)
            .and_then(|id| self.zone.name(id))
            .map_or(Party::Unseen, |name| {
                Party::Named(crate::entities::display_name(&name))
            })
    }

    /// Forgets what the reason makes stale, and says so.
    fn reset(&mut self, reason: Reset) -> Changes {
        self.bazaar.clear();
        self.zone.entry_stage = crate::world::zone::EntryStage::Closed;
        self.zone.boat_control = crate::boats::ControlState::Unknown;
        self.zone.boat_notice = None;
        self.zone.arrival = None;
        self.zone.pet_buffs.suspend();
        if matches!(
            reason,
            Reset::Entered | Reset::Camped | Reset::Lost { ended: true, .. }
        ) {
            self.inventory_moves.clear();
        } else {
            self.inventory_moves.interrupt();
        }
        // A refused transfer resumes this same admission. Retain its revision
        // while suspended so later input changes can still be reported.
        let resumable = matches!(
            reason,
            Reset::Zoning { .. }
                | Reset::Lost {
                    ended: false,
                    transferring: true
                }
        );
        self.moving.suspend(resumable);
        // Reset invalidates projections even when it retains part of the old world.
        self.skills_revision = self.skills_revision.wrapping_add(1);
        self.training_revision = self.training_revision.wrapping_add(1);
        self.merchant_revision = self.merchant_revision.wrapping_add(1);
        // Whatever the reason, the player can no longer act on their target
        // or move until the session says so again, and only a death leaves
        // camping under way.
        self.replace_target(Target::default());
        self.reading = None;
        self.task_offer = None;
        // The session lists the whole journal only at an admission.
        if !resumable {
            self.task_journal = crate::tasks::TaskJournal::default();
        }
        self.consents.withdraw();
        self.popup.withdraw();
        self.player_inspection = None;
        self.reset_guild(reason);
        if reason != Reset::Died {
            self.camping.interrupt();
        }
        if matches!(reason, Reset::Lost { .. } | Reset::Zoning { .. }) {
            self.casting.suspend_options();
        }
        match reason {
            Reset::Entered => {
                self.camping.forget_completion();
                self.forget_admission();
                self.wallet = crate::money::Wallet::default();
                self.known_cursor_coins = None;
                self.berserk = false;
                self.nourishment = None;
                // The server sends the inventory again after each admission.
                self.inventory = Inventory::default();
                self.spellbook.forget_book();
                self.spellbook.drop_action();
                self.buffs.clear();
                self.casting = Casting::default();
            }
            Reset::Camped => {
                // Local camp completion invalidates the character projection;
                // its reply/deadline evidence is retained separately.
                self.forget_admission();
                self.spellbook.drop_action();
                self.casting = Casting::default();
                self.vitals = Vitals::default();
                self.inventory = Inventory::default();
                self.wallet = crate::money::Wallet::default();
                self.known_cursor_coins = None;
                self.berserk = false;
                self.abilities.forget();
                self.nourishment = None;
                self.spellbook.forget_book();
                self.buffs.clear();
                self.session_id = None;
                self.capabilities.clear();
                self.choices.clear();
                self.player = None;
                self.connected = false;
                // A camp ends the chat server link.
                self.channels.ended();
            }
            Reset::Lost {
                ended,
                transferring,
            } => self.reset_after_loss(ended, transferring),
            Reset::Zoning { .. } => {
                self.zone.weather = None;
                self.drop_actions();
            }
            Reset::Died => self.reset_after_death(),
        }
        self.follow_slots(&item_choice::Named::Nothing);
        Changes {
            reset: Some(reason),
            ..Changes::default()
        }
    }

    /// Withdraws connection-dependent state, retaining a pending transfer's facts.
    fn reset_after_loss(&mut self, ended: bool, transferring: bool) {
        self.zone.weather = None;
        self.drop_actions();
        if self.inventory.ground_drop_projected() {
            // Delivery is uncertain across a lost link. Preserve the local
            // absence, but never resume this estimate as current custody.
            self.inventory
                .apply(crate::inventory::InventoryUpdate::Invalidated);
        }
        if ended || !transferring {
            self.casting.reset_cooldowns();
            self.buffs.clear();
        }
        if ended {
            self.alternate_advancement = crate::alternate_advancement::State::default();
            self.point_purchases = crate::purchases::State::default();
            self.bandolier = crate::bandolier::Bandolier::default();
            self.spellbook.forget_book();
            self.login.forget_lists();
            self.transfers.withdraw_offer();
            self.inventory = Inventory::default();
            self.channels.ended();
            self.forget_zone();
        }
    }

    /// Clears the local pet and spell state that cannot survive death.
    fn reset_after_death(&mut self) {
        self.zone.own_pet = None;
        self.zone.pet_buffs.clear_current();
        self.buffs.clear_cancellation();
        self.casting.cast = None;
        self.casting.interrupted = None;
        self.casting.reset_cooldowns();
        self.spellbook.drop_action();
    }

    /// Drops the actions in flight: a cast, its request and interruption, and
    /// a spellbook change.
    fn drop_actions(&mut self) {
        self.buffs.clear_cancellation();
        self.casting.drop_actions();
        self.spellbook.drop_action();
    }

    /// Forgets the admission and its zone.
    fn forget_admission(&mut self) {
        self.displayed_level = None;
        self.alternate_advancement = crate::alternate_advancement::State::default();
        self.point_purchases = crate::purchases::State::default();
        self.bandolier = crate::bandolier::Bandolier::default();
        self.liquid_hazards = LiquidHazardInputs::default();
        self.login.forget_characters();
        self.consents.forget_refusal();
        self.items = ItemCache::default();
        self.transfers.forget();
        self.reading = None;
        self.popup.forget_serial();
        self.combining = None;
        self.waits.forget();
        self.groups.forget();
        self.guild.forget();
        self.auto_split = None;
        self.auto_consent.forget();
        self.played = None;
        self.bound_in = None;
        self.assist.withdraw();
        self.raids.forget();
        self.dying.forget();
        self.control.forget();
        self.forget_zone();
    }

    /// Forgets the zone's contents: its spawns, doors and objects, and the
    /// corpse and merchant, which were the zone's.
    fn forget_zone(&mut self) {
        self.abilities.hide_origin = None;
        self.zone = zone::Zone::default();
    }
}

#[cfg(test)]
mod tests;

/// The colour the Titanium program prints a stun save's line in (0x1679,
/// 0x2375; read R49-50).
const STUN_SAVED_COLOUR: u32 = 10;

/// Whether a generation's program tells an incoming duel acceptance. The
/// Titanium program has no case for 0x1b09 (read R49-6); the others are
/// unread and keep this client's line.
const fn tells_duel_accepted(dialect: crate::GameDialect) -> bool {
    crate::generations::dialect(dialect).tells_duel_accepted
}

/// The sound the Titanium program plays at a quest reward, by the sound
/// object's number (read R49-6g); that it is the numbers file's is
/// inferred.
const QUEST_REWARD_SOUND: u16 = 0x8d;

impl ClientWorld {
    /// What Titanium says of a guild rank appearance (0x452750), before the
    /// change is kept: for the player, a rank 0 to 2 other than theirs
    /// (12883 to 12885); for another spawn in the player's guild, a rank 0
    /// to 2 other than that spawn's (12886 to 12888, with its name).
    fn rank_notice(&self, spawn_id: u16, change: crate::listing::ListingChange) -> Option<Notice> {
        use crate::listing::GuildRank;
        let crate::listing::ListingChange::GuildRank(rank) = change else {
            return None;
        };
        if !prints_r49_6_lines(self.generation)
            || !matches!(
                rank,
                GuildRank::Member | GuildRank::Officer | GuildRank::Leader
            )
        {
            return None;
        }
        let player = self.player.as_ref()?;
        if self.is_player(spawn_id) {
            return (player.listing.guild_rank != Some(rank))
                .then_some(Notice::GuildRank { member: None, rank });
        }
        let spawn = &self.zone.spawns.get(&spawn_id)?.state;
        (player.listing.guild.is_some()
            && spawn.listing.guild == player.listing.guild
            && spawn.listing.guild_rank != Some(rank))
        .then(|| Notice::GuildRank {
            member: Some(spawn.name.clone()),
            rank,
        })
    }
}

/// Whether a generation's program says the lines read R49-6 found for
/// rewards, yells and levels: the Titanium program's. The others are unread
/// and keep this client's.
pub(crate) const fn prints_r49_6_lines(dialect: crate::GameDialect) -> bool {
    crate::generations::dialect(dialect).prints_reward_lines
}
