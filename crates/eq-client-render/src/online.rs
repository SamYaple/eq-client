//! Session events enter presentation here; this module never decodes wire
//! packets. The world model in `eq_client_core::world` applies each update;
//! this module shows what it changed.
mod damage_trace;
mod movement_reports;

use super::motion::Placements;
pub(super) use super::motion::{PlacementSource, ServerPlacement};
use super::{ViewerSettings, hud};
use bevy::prelude::*;
use eq_client_core::PostureCommand;
use eq_client_core::alternate_advancement::AdvancementAnswer;
use eq_client_core::control::VitalsCommand;
use eq_client_core::movement::MotionCommand;
use eq_client_core::{SpellbookCommand, stamp::Stamp};
use eq_client_core::{
    WorldEvent, WorldUpdate,
    world::{Changes, ClientWorld, Moved, NoSpells, Reply, Reset, SpellCatalog},
};
use eq_client_core::{stamp::Admitted, targets::TargetAnswer};
use std::sync::{LazyLock, Mutex, mpsc::Receiver};

/// How many of the session's updates the window takes at a time.
const BATCH: usize = 256;

/// How long the window keeps taking batches of a backlog in one frame,
/// outside the loading screen, before it leaves the rest for the next.
const CATCH_UP: std::time::Duration = std::time::Duration::from_millis(8);

/// The same while the loading screen is up, or the new zone's admission
/// waits for the player's casting gesture, when nothing on screen moves.
const LOADING_CATCH_UP: std::time::Duration = std::time::Duration::from_millis(100);

const SPELL_DATA_UNAVAILABLE_NOTICE: &str =
    "Spell data unavailable; spell-dependent actions are paused.";

#[derive(Resource)]
pub(super) struct Updates(pub Mutex<Option<Receiver<WorldUpdate>>>);

/// What the server has told the client, and what presenting it needs besides.
#[derive(Resource)]
pub(super) struct OnlineState {
    /// What the server has told the client. Only news changes it (the
    /// session's, through `receive`, or the preview's), and the player's
    /// own requests, which the world then waits on; everything else reads it.
    world: ClientWorld,
    /// The character choice in progress, from the world's character list.
    pub selection: Option<super::character_select::Selection>,
    pub deletion: super::character_delete::State,
    /// The current zone's regions, from its assets.
    pub regions: eq_client_assets::regions::ZoneRegions,
    pub enabled: bool,
    pub(super) checking_files: Option<(usize, usize, u64)>,
    /// Established backend policy for the currently attached producer.
    pub(super) chat_link_expansion: Option<eq_client_core::chat::LinkExpansion>,
    /// Changes when a new worker replaces the current connection.
    pub(super) connection_revision: u64,
    placements: Placements,
    loading: super::background::Background<Result<super::zone::PreparedEntry, String>>,
    /// A new zone's admission and the news after it, held back while the
    /// loading screen waits for the player's casting gesture over the zone
    /// they are leaving.
    held: Vec<WorldUpdate>,
    movement_reports: movement_reports::Reports,
    /// The connection's round trip times from the session's latest status,
    /// for `/netstats`; 0s until the first.
    pub(super) ping: eq_client_core::PingTimes,
}

impl OnlineState {
    /// Capture one script report's counter on demand, without advancing movement.
    pub(crate) fn report_movement(
        &mut self,
        label: &str,
        state: serde_json::Value,
        outbox: &crate::outbox::Outbox,
        now: std::time::Instant,
    ) {
        let Some(session_id) = self.world.session_id().filter(|_| self.world.connected()) else {
            movement_reports::unavailable(label, state, "no_admission").log();
            return;
        };
        let request_id = match self.movement_reports.request(session_id, label, state, now) {
            Ok(id) => id,
            Err(report) => {
                report.log();
                return;
            }
        };
        if outbox
            .send(
                &self.world,
                eq_client_core::ClientCommand::Motion(
                    Stamp::now(session_id).on(MotionCommand::PacketSnapshot { request_id }),
                ),
            )
            .is_err()
            && let Some(report) = self.movement_reports.failed(request_id)
        {
            report.log();
        }
    }

    /// The last server placement remains separate from local motion submissions.
    pub(super) fn server_placement(&self) -> Option<ServerPlacement> {
        self.placements.last(&self.world)
    }

    /// A placement or reset breaks continuity for local hazards.
    pub(super) const fn placement_revision(&self) -> u64 {
        self.placements.revision()
    }

    fn observe_server_placement(&mut self, changes: &Changes) {
        self.placements.observe(&self.world, changes);
    }

    /// Whether the admitted zone's scene is still loading in the background.
    /// A zone whose files fail to load is not: its spawns still show.
    pub(crate) fn scene_loading(&self) -> bool {
        self.loading.pending(self.world.session_id())
    }

    pub(super) fn tell_book_options(
        &mut self,
        outbox: &crate::outbox::Outbox,
        no_sit: bool,
        now: std::time::Instant,
    ) {
        let Some(session_id) = self.world.session_id() else {
            return;
        };
        let Some(command) = self.world.book_options_request(no_sit, now) else {
            return;
        };
        if outbox.tell(
            &self.world,
            eq_client_core::ClientCommand::Spellbook(
                Stamp {
                    session_id,
                    created: now,
                }
                .on(command.clone()),
            ),
        ) {
            self.world.book_options_submitted(&command, now);
        }
    }

    /// Propose the current casting choice without changing applied permission.
    pub(super) fn casting_options_request(
        &mut self,
        enabled: bool,
        now: std::time::Instant,
    ) -> Option<eq_client_core::CastCommand> {
        self.world.casting_options_request(enabled, now)
    }

    pub(super) fn casting_options_submitted(
        &mut self,
        command: &eq_client_core::CastCommand,
        now: std::time::Instant,
    ) {
        self.world.casting_options_submitted(command, now);
    }

    /// What the server has told the client.
    pub(super) fn world(&self) -> &ClientWorld {
        &self.world
    }

    /// The form and normal script input share this admission-stamped sender.
    pub(crate) fn submit_bazaar(
        &mut self,
        command: eq_client_core::bazaar::BazaarCommand,
        outbox: &crate::outbox::Outbox,
    ) -> Result<(), String> {
        let stamp = outbox
            .stamp(&self.world)
            .map_err(|error| error.to_string())?;
        self.world
            .submit_bazaar(stamp, command, |world, command| {
                outbox
                    .for_request(stamp)
                    .send(world, command)
                    .map_err(anyhow::Error::msg)
            })
            .map_err(|error| error.to_string())
    }

    /// Captures the exact currently selected identity for the ordinary dialog.
    pub(crate) fn prepare_character_deletion(
        &mut self,
    ) -> Result<eq_client_core::deletion::Request, String> {
        let selection = self
            .selection
            .as_ref()
            .ok_or("Character selection is unavailable")?;
        if selection.entering() {
            return Err("Character entry is already in progress".into());
        }
        let name = selection
            .entry(selection.chosen().ok_or("Select a character first")?)
            .ok_or("Character is not listed")?
            .name
            .clone();
        let list = self
            .world
            .characters()
            .filter(|list| list.scope() == selection.scope())
            .ok_or("Character list is no longer current")?;
        self.deletion.prepare(list, &name)
    }

    /// Shared sender for the ordinary Yes answer and the explicit script step.
    pub(crate) fn submit_character_deletion(
        &mut self,
        request: &eq_client_core::deletion::Request,
        confirmation: &str,
        outbox: &crate::outbox::Outbox,
    ) -> Result<(), String> {
        let selection = self
            .selection
            .as_ref()
            .filter(|selection| !selection.entering())
            .ok_or("Character selection is unavailable")?;
        let list = self
            .world
            .characters()
            .filter(|list| list.scope() == selection.scope())
            .ok_or("Character list is no longer current")?;
        let selected = selection
            .chosen()
            .and_then(|slot| selection.entry(slot))
            .map(|entry| entry.name.as_str());
        self.deletion
            .submit(request, confirmation, list, selected, |request| {
                outbox
                    .send(
                        &self.world,
                        eq_client_core::ClientCommand::DeleteCharacter(request),
                    )
                    .map_err(|error| error.to_string())
            })
    }

    /// An explicitly named script intent chooses by exact identity, then uses
    /// the same confirmation and sender as the ordinary selection screen.
    pub(crate) fn script_character_deletion(
        &mut self,
        name: &str,
        confirmation: &str,
        outbox: &crate::outbox::Outbox,
    ) -> Result<eq_client_core::deletion::Request, String> {
        if self.deletion.blocked() {
            return Err("Character deletion is already awaiting attention".into());
        }
        if name != confirmation {
            return Err("Deletion confirmation must repeat the exact name".into());
        }
        if !self
            .selection
            .as_mut()
            .is_some_and(|selection| selection.choose_exact(name))
        {
            return Err("Deletion requires an exact listed character name".into());
        }
        let request = self.prepare_character_deletion()?;
        self.submit_character_deletion(&request, confirmation, outbox)?;
        Ok(request)
    }

    /// Queues and projects a move through the world's single inventory owner.
    pub(crate) fn queue_inventory_move(
        &mut self,
        request: eq_client_core::stamp::Stamped<eq_client_core::inventory::InventoryMove>,
        actor: eq_client_core::inventory::InventoryActor,
        sender: &crate::outbox::Outbox,
    ) -> anyhow::Result<()> {
        self.world
            .queue_inventory_move(request, actor, |world, request| {
                Ok(sender.send(
                    world,
                    eq_client_core::ClientCommand::Inventory(
                        request
                            .clone()
                            .map(eq_client_core::inventory::InventoryCommand::Move),
                    ),
                )?)
            })
    }

    /// The player took off in a jump that costs this much endurance, shown
    /// at once ([`eq_client_core::world::ClientWorld::spend_endurance`]).
    pub(super) fn spend_endurance(&mut self, cost: u32) {
        self.world.spend_endurance(cost);
    }

    /// The player asked to camp, ending there.
    pub(super) fn camp_to(&mut self, to: eq_client_core::camp::CampTo) {
        self.world.camp_to(to);
    }

    /// News for the world, as a session would tell it; only the offline
    /// preview's own settled moves come this way besides `receive`'s.
    pub(super) fn tell(
        &mut self,
        update: &WorldUpdate,
        now: std::time::Instant,
        spells: &dyn SpellCatalog,
    ) -> eq_client_core::world::Changes {
        self.world.apply(update, now, spells)
    }

    /// Starts over for a new session: the world forgets what the servers
    /// said, keeping the player's own choices, and no character choice is
    /// in progress.
    pub(super) fn restart(&mut self) {
        self.movement_reports.reset();
        // A session that measures nothing (EQMac's) shows 0s, not the last one's.
        self.ping = eq_client_core::PingTimes::default();
        self.connection_revision = self.connection_revision.wrapping_add(1);
        self.deletion.ended();
        self.chat_link_expansion = None;
        self.checking_files = None;
        self.world.restart();
        self.selection = None;
        self.loading.clear();
        self.held.clear();
    }

    /// Clears a session the player cancelled. An ended link tells the
    /// script runner to release its input, without implying logout success.
    pub(super) fn disconnect(
        &mut self,
        panels: &mut Panels,
        scene: &mut super::zone::Scene,
        commands: &mut Commands,
        now: std::time::Instant,
    ) {
        let old_gems = super::spellbook::sets::snapshot(&self.world);
        self.restart();
        let changes = self.tell(
            &WorldUpdate::Connection(eq_client_core::world::Link::Ended),
            now,
            &NoSpells,
        );
        if let Some(reason) = changes.reset {
            self.reset_presentation((reason, old_gems), panels, scene, commands);
        }
        scene.leave(commands, &mut self.regions);
    }

    fn reset_presentation(
        &mut self,
        (reason, old_gems): (Reset, Option<super::spellbook::sets::AdmissionGems>),
        panels: &mut Panels,
        scene: &mut super::zone::Scene,
        commands: &mut Commands,
    ) {
        self.loading.clear();
        if let Some(sets) = panels.spell_sets.as_mut() {
            sets.reset(reason, old_gems);
        }
        panels.forget(reason, self);
        scene.forget(reason, commands);
    }

    /// Bind NPC consider presentation to the selected worker's policy.
    pub(super) const fn consider_npcs_by_level(&mut self, enabled: bool) {
        self.world.consider_npcs_by_level(enabled);
    }

    /// Bind host planning to the selected worker's placement policy.
    pub(super) fn plan_inventory_as(
        &mut self,
        rules: Option<eq_client_core::inventory::MoveRules>,
    ) {
        self.world.plan_inventory_as(rules);
    }

    /// The player asked to play on a world of the login server's list.
    pub(super) fn ask_server(&mut self, index: usize) {
        self.world.ask_server(index);
    }

    /// Runs the world's clocks.
    pub(super) fn tick(&mut self, now: std::time::Instant, spells: &dyn SpellCatalog) {
        self.world.tick(now, spells);
    }

    /// The character choice in progress, with the world it is made in.
    pub(super) fn choosing(
        &mut self,
    ) -> (
        Option<&mut super::character_select::Selection>,
        &ClientWorld,
    ) {
        (self.selection.as_mut(), &self.world)
    }

    /// Starts a Bard's melody and gives its first gem (read R49-33 c).
    pub(super) fn start_melody(&mut self, gems: Vec<u8>) -> Option<u8> {
        self.world.start_melody(gems)
    }

    /// Keeps manual actions behind a gem cast until the worker responds.
    pub(super) fn queued_gem(&mut self, spell: u32, now: std::time::Instant) {
        self.world.queued_gem(spell, now);
    }

    /// Clears the melody list.
    pub(super) fn clear_melody(&mut self) {
        self.world.clear_melody();
    }

    /// The gem the owed melody step presses, taken once.
    pub(super) fn take_melody_step(&mut self) -> Option<u8> {
        self.world.take_melody_step()
    }

    /// The target the server's answer to an assist names, taken once.
    pub(super) fn take_assisted(&mut self) -> Option<u16> {
        self.world.take_assisted()
    }

    /// The player chose a target, or none; the world waits for the server.
    pub(super) fn select_target(&mut self, spawn: Option<u16>) {
        self.world.select_target(spawn);
    }

    /// The player asked to loot this corpse.
    pub(super) fn open_loot(&mut self, corpse_id: u16) {
        self.world.open_loot(corpse_id);
    }

    /// The player closed the loot window.
    pub(super) fn close_loot(&mut self) {
        self.world.close_loot();
    }

    /// Takes the oldest guild invitation not yet answered or asked about.
    pub(super) fn take_guild_invitation(
        &mut self,
    ) -> Option<eq_client_core::world::GuildInvitation> {
        self.world.take_guild_invitation()
    }

    /// The front end queued an answer to this exact offer.
    pub(super) fn dismiss_consent(&mut self, id: eq_client_core::confirmations::ConsentId) {
        self.world.dismiss_consent(id);
    }

    /// The player closed the book or note they were reading.
    pub(super) fn close_reading(&mut self) {
        self.world.close_reading();
    }

    pub(super) fn close_player_inspection(&mut self) {
        self.world.close_player_inspection();
    }

    /// The track window closed, by its button or `/stoptracking`.
    pub(super) fn close_track_window(&mut self) {
        self.world.close_track_window();
    }

    /// The player chose an entry of the track window, or none.
    pub(super) fn select_tracked(&mut self, spawn_id: Option<u16>) {
        self.world.select_tracked(spawn_id);
    }

    /// The player asked to open a world container.
    pub(super) fn ask_container(&mut self, drop_id: u32) {
        self.world.ask_container(drop_id);
    }

    /// The player closed the world container open for them.
    pub(super) fn close_container(&mut self) {
        self.world.close_container();
    }

    /// The player closed the merchant window.
    pub(super) fn close_shop(&mut self) {
        self.world.close_shop();
    }

    /// The player asked a character to trade.
    pub(super) fn offer_trade(&mut self, with: u16) {
        self.world.offer_trade(with);
    }

    /// The player clicked Give.
    pub(super) fn give(&mut self) {
        self.world.give();
    }

    pub(super) fn reset_trade_acceptance(&mut self) {
        self.world.reset_trade_acceptance();
    }

    /// The player closed the give window.
    /// Plays a motion the client starts itself on a spawn in view, at
    /// normal speed.
    pub(super) fn play_motion(&mut self, spawn_id: u16, action: u16) {
        self.world.play_motion(spawn_id, action, 1.0);
    }

    pub(super) fn close_trade(&mut self) {
        self.world.close_trade();
    }

    /// Whether an admitted character can act now: connected, alive and not zoning.
    pub fn in_world(&self) -> bool {
        self.world.in_world()
    }

    pub fn new(enabled: bool) -> Self {
        Self {
            world: ClientWorld::default(),
            selection: None,
            deletion: default(),
            regions: eq_client_assets::regions::ZoneRegions::default(),
            enabled,
            checking_files: None,
            chat_link_expansion: None,
            connection_revision: 0,
            placements: Placements::default(),
            loading: default(),
            held: Vec::new(),
            movement_reports: default(),
            ping: default(),
        }
    }
}

impl OnlineState {
    /// The news to apply this frame: any held back, then `batch`. The
    /// player's casting gesture, as Gate's, plays to its end over the zone
    /// they are leaving before the loading screen is drawn, even once the
    /// next zone has admitted them (inferred, 6.230): while the screen is
    /// `waiting` for it, the admission and what follows it are held back,
    /// unapplied. Only the screen waits; the session takes the new zone as it
    /// always does.
    fn news(
        &mut self,
        batch: impl IntoIterator<Item = WorldUpdate>,
        waiting: bool,
    ) -> Vec<WorldUpdate> {
        let mut news = std::mem::take(&mut self.held);
        news.extend(batch);
        if waiting && let Some(admission) = news.iter().position(admits) {
            self.held = news.split_off(admission);
        }
        news
    }
}

/// The world the session reports, or an empty one where no session runs.
pub(super) fn world(online: Option<&OnlineState>) -> &ClientWorld {
    static OFFLINE: LazyLock<ClientWorld> = LazyLock::new(ClientWorld::default);
    online.map_or(&OFFLINE, |online| &online.world)
}

/// Runs the world's clocks each frame: doors the server leaves open swing
/// shut, and refreshed gems start their timers.
pub(super) fn tick(
    mut state: ResMut<OnlineState>,
    names: Option<Res<super::spellbook::SpellNames>>,
    real: crate::real_clock::RealClock,
) {
    let spells: &dyn SpellCatalog = match names.as_deref() {
        Some(names) => names,
        None => &NoSpells,
    };
    state.tick(real.now(), spells);
}

/// Headless, script and drawn clients use the same update opportunity. No
/// messages leave while there is no active worker-owned memorization.
pub(super) fn poll_memorization(
    world: &ClientWorld,
    outbox: &crate::outbox::Outbox,
    now: std::time::Instant,
) {
    if world.in_world()
        && world.memorization_progress().is_some()
        && matches!(
            world.book_action_status(),
            Some(eq_client_core::BookActionStatus::Preparing)
        )
        && let Some(session_id) = world.session_id()
    {
        outbox.tell(
            world,
            eq_client_core::ClientCommand::Spellbook(
                Stamp {
                    session_id,
                    created: now,
                }
                .on(SpellbookCommand::Poll),
            ),
        );
    }
}

/// The panels the session's news reaches besides the world, and the one
/// place a reset of the world reaches them: no panel watches the admission
/// to reset itself.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Panels<'w> {
    lines: ResMut<'w, super::notices::Lines>,
    find_pc: Option<ResMut<'w, crate::raid::find_pc::Inbox>>,
    motion: ResMut<'w, super::motion::Controls>,
    movement_sync: Option<ResMut<'w, super::options::MovementSync>>,
    inventory: ResMut<'w, super::inventory::InventoryState>,
    combat: ResMut<'w, super::combat::CombatState>,
    trade: ResMut<'w, super::trade::TradeState>,
    items: ResMut<'w, super::items::ItemState>,
    book: Option<ResMut<'w, super::spellbook::BookSelection>>,
    book_view: Option<ResMut<'w, super::spellbook::BookView>>,
    spell_sets: Option<ResMut<'w, super::spellbook::sets::Sets>>,
    sounds: ResMut<'w, super::sounds::Sounds>,
    marquee: Option<ResMut<'w, super::marquee::Banners>>,
    shake: Option<ResMut<'w, crate::camera::shake::Shake>>,
    combat_text: Option<ResMut<'w, super::combat_text::CombatText>>,
    weather: Option<ResMut<'w, super::weather::Field>>,
    projectiles: Option<ResMut<'w, super::projectiles::Flights>>,
    spell_particles: Option<ResMut<'w, super::spell_effects::SpellParticles>>,
    level_particles: Option<ResMut<'w, super::spell_effects::level::LevelParticles>>,
    socials: Option<ResMut<'w, super::socials::State>>,
}

/// The installed lines and the playing character's filters, by which the
/// panels word notices and keep some back.
type Wording<'a> = (
    Option<&'a hud::messages::Messages>,
    Option<eq_client_core::chat_filters::ChatFilters>,
);

impl Panels<'_> {
    fn visual_effects(&mut self, changes: &Changes, world: &ClientWorld, now: std::time::Instant) {
        use eq_client_core::effects::Effect;
        if let Some((shake, (duration, intensity))) = self.shake.as_mut().zip(changes.camera_shake)
        {
            shake.receive(duration, intensity, now);
        }
        if let Some((flights, flight)) = self.projectiles.as_mut().zip(changes.projectile.as_ref())
        {
            flights.receive(world, flight, now);
        }
        if let Some((banners, marquee)) = self.marquee.as_mut().zip(changes.marquee.as_ref()) {
            banners.receive(marquee, now);
        }
        match changes.spawn_effect.as_ref() {
            Some(effect @ Effect::Nimbus { .. }) => {
                debug!(target: "eq_spawn_effect", phase = "dispatch", kind = "nimbus", resource = self.spell_particles.is_some());
                if let Some(particles) = self.spell_particles.as_mut() {
                    particles.nimbuses.receive(world, effect, now);
                }
            }
            Some(Effect::Particles { spawn_id, effects }) => {
                debug!(target: "eq_spawn_effect", phase = "dispatch", kind = "level", spawn_id, resource = self.level_particles.is_some());
                if let Some(particles) = self.level_particles.as_mut() {
                    particles.receive(world, *spawn_id, effects, now);
                }
            }
            _ => (),
        }
    }

    /// Reconcile merchant intent only with admitted worker updates.
    fn merchant_news(&mut self, update: &WorldUpdate, changes: &mut Changes, world: &ClientWorld) {
        if !changes.ignored
            && let Some(notice) = self.trade.merchant_news(update, world)
        {
            changes.notices.push(notice);
        }
    }

    /// Shows what the world's changes mean for the panels: the inventory, the
    /// notices, motion, the trade windows and the answers to the panels' own
    /// requests; and plays the sounds the server names.
    fn show(
        &mut self,
        changes: &Changes,
        state: &mut OnlineState,
        wording: Wording<'_>,
        chat: &mut super::chat::ChatState,
        now: std::time::Instant,
    ) {
        // Capture received facts here; action/draw systems apply the current
        // character's options after its profile has loaded for this frame.
        self.visual_effects(changes, state.world(), now);
        self.trade.killed(state.world(), &changes.kills, now);
        if let Some(text) = self.combat_text.as_mut() {
            text.hear(state.world(), &changes.damage, true);
        }
        if changes.attack_ended {
            self.combat.end_quietly();
        }
        if changes.inventory {
            self.inventory.refresh(state.world.inventory().stale());
        }
        self.tell_shown(changes, state.world().generation(), wording, chat, now);
        if state.world.in_world() {
            for cue in &changes.sounds {
                self.sounds.play_cue(cue);
            }
        }
        if changes.characters {
            if let Some(list) = state.world.characters() {
                state.deletion.listed(list);
            }
            state.selection = state.world.characters().map(|list| {
                super::character_select::Selection::from_list(
                    list,
                    state.selection.as_ref(),
                    state.world.creation(),
                )
            });
        }
        if let Some(selection) = state.selection.as_mut() {
            for notice in &changes.notices {
                selection.hear(notice, wording.0, now);
            }
        }
        if changes.motion
            && let Some(grant) = state.world.motion()
        {
            log_grant(grant);
            self.motion.grant(grant, state.world.generation().root());
        }
        if changes.trade {
            self.trade.changed();
        }
        for reply in &changes.replies {
            match reply {
                Reply::CharacterDeletion(update) => {
                    state.deletion.hear(update, state.world.characters());
                }
                Reply::ItemUse {
                    session_id,
                    request_id,
                    error,
                    present_error,
                } => self.inventory.item_use_result(
                    *session_id,
                    *request_id,
                    error.clone(),
                    *present_error,
                ),
                Reply::InventoryMove {
                    session_id,
                    revision,
                    error,
                    present_error,
                } => self.inventory.action_result(
                    *session_id,
                    *revision,
                    error.clone(),
                    *present_error,
                    state.world.inventory(),
                ),
                Reply::LootRequest {
                    session_id,
                    created,
                    request,
                    status,
                } => {
                    if let Some(reason) =
                        self.trade
                            .loot_result(state, *session_id, *created, *request, status)
                    {
                        chat.refuse(reason);
                    }
                }
                Reply::LootTaken { place, accepted } => self.trade.taken(*place, *accepted),
                Reply::LootReceived { place } => self.trade.received(*place),
                // A crossing without a transfer releases the movement hold.
                Reply::ZoneLineRefused => self.motion.crossing_resolved(),
                Reply::UnderworldRefused => self.motion.underworld_refused(),
                Reply::MotionRefused { created, reason } => {
                    self.motion.refuse_move(state.world(), *created, reason);
                }
            }
        }
    }

    /// The worker's local result for the player's move.
    fn moved(
        &mut self,
        admission_id: Option<u64>,
        moved: &Moved,
        drawn: Option<Transform>,
        carriers: &eq_client_core::movement::Carriers,
    ) {
        debug!(
            admission_id = ?admission_id,
            position = ?moved.position,
            outcome = if moved.refused.is_some() { "local_refused" } else { "local_accepted" },
            refused = ?moved.refused,
            "Current-admission movement worker result; no server acknowledgment implied"
        );

        self.motion.answered(
            admission_id,
            moved,
            drawn.as_ref().map(crate::motion::drawn_of),
            carriers,
        );
    }

    /// Tells each notice but those the generation's program hides by the
    /// player's filters (read R49-2 d, recording checklist 6.494).
    fn tell_shown(
        &mut self,
        changes: &Changes,
        generation: eq_client_core::GameDialect,
        (messages, filters): Wording<'_>,
        chat: &mut super::chat::ChatState,
        now: std::time::Instant,
    ) {
        for notice in changes.notices.iter().filter(|notice| {
            super::notices::ours_shown(notice, generation)
                && !filters.is_some_and(|filters| {
                    eq_client_core::chat_filters::hidden_locally(&filters, generation, notice)
                })
        }) {
            self.tell(notice, messages, chat, now);
        }
    }

    /// Shows what a notice says where it belongs. A line the generation's
    /// program hides by the player's filters never reaches here (read
    /// R49-2 d, recording checklist 6.494).
    fn tell(
        &mut self,
        notice: &eq_client_core::world::Notice,
        messages: Option<&hud::messages::Messages>,
        chat: &mut super::chat::ChatState,
        now: std::time::Instant,
    ) {
        use super::notices::Place;
        // A running script whose chat the pace held fails (6.523).
        if let eq_client_core::world::Notice::ChatRefused { reason } = notice {
            chat.paced = Some((now, reason.clone()));
        }
        if echoed(notice, messages, chat) {
            return;
        }
        for (place, said) in super::notices::wording(notice, messages) {
            match place {
                Place::Chat => {
                    // The line takes the colour of the type the server gave
                    // it, else the one its own words take.
                    let mut line = super::chat::system_line(said);
                    line.message_type = notice.message_type().or(line.message_type);
                    chat.history.push(line);
                }
                Place::Status => self.lines.status.set(said.words.text),
            }
        }
    }

    /// Forgets what the world's reset made stale on screen and in the panels.
    fn forget(&mut self, reason: Reset, state: &mut OnlineState) {
        // A death keeps the zone, so the killing blow's sound and any banner
        // already queued in this batch still play.
        if !matches!(reason, Reset::Died) {
            self.sounds.reset();
            if let Some(shake) = self.shake.as_mut() {
                shake.clear();
            }
            if let Some(banners) = self.marquee.as_mut() {
                banners.clear();
            }
        }
        if let Some(sync) = &mut self.movement_sync {
            // The world clears the receipt here, even when a refused
            // transfer reconnects the same admission in this receive batch.
            sync.invalidate();
        }
        if let Some(flights) = self.projectiles.as_mut() {
            flights.reset(reason);
        }
        if let Some(socials) = self.socials.as_mut() {
            socials.reset();
        }
        if !matches!(reason, Reset::Died)
            && let Some(weather) = self.weather.as_mut()
        {
            // A rejected transfer can restore the same admission in this batch.
            **weather = super::weather::Field::default();
        }
        if matches!(
            reason,
            Reset::Entered | Reset::Camped | Reset::Lost { ended: true, .. }
        ) {
            state.deletion.ended();
            // Requests and choices made in the old admission are void.
            self.combat.reset();
            *self.items = super::items::ItemState::default();
            self.trade.reset_opening_shop();
            if let Some(book) = self.book.as_mut() {
                **book = super::spellbook::BookSelection::default();
            }
            if let Some(view) = self.book_view.as_mut() {
                **view = super::spellbook::BookView::default();
            }
        }
        match reason {
            Reset::Lost { ended, .. } => {
                self.inventory.cancel_actions();
                self.motion.reset(None);
                if ended {
                    state.selection = None;
                    self.inventory.forget();
                }
            }
            Reset::Entered => {
                self.motion.reset(None);
                state.selection = None;
                self.inventory.forget();
            }
            Reset::Zoning { to_bind } => {
                self.inventory.cancel_actions();
                self.motion.reset(None);
                self.lines.status.set(if to_bind {
                    "Respawning at bind"
                } else {
                    "Zoning"
                });
            }
            Reset::Died => {
                self.motion.reset(None);
                self.inventory.cancel_actions();
                self.lines
                    .status
                    .set("Dead - awaiting server bind destination");
            }
            Reset::Camped => {
                // Leave the zone; the world server sends a fresh character list.
                self.inventory.forget();
                self.motion.reset(None);
                self.lines.status.set("Camped - choose a character");
            }
        }
    }
}

/// Tells the session the player bled out once the world says so: the
/// server's report, with what the player's items add, is at the threshold of
/// a server type that leaves such a death to the client. The session checks
/// it again; until it takes the report, the world asks again on the
/// server's next one.
pub(super) fn report_bleed_out(
    mut state: ResMut<OnlineState>,
    outbox: ResMut<super::outbox::Outbox>,
) {
    if state.world.bled_out().is_none() {
        return;
    }
    let Some(stamp) = outbox.peek(&state.world) else {
        return;
    };
    let command = eq_client_core::ClientCommand::Vitals(stamp.on(VitalsCommand::BledOut));
    if outbox.tell(&state.world, command) {
        let hp = state.world.take_bled_out();
        debug!(?hp, "Reported that the player bled out");
    }
}

/// Whether news that stopped without an end came from a session that
/// vanished, rather than one that closed it itself, whose last word did not
/// fit in the queue and whose own reason says why it ended.
fn vanished(front: Option<&super::login::FrontEnd>) -> bool {
    !front.is_some_and(super::login::FrontEnd::session_closed)
}

/// Tells the world which generation's program carries spawns on between
/// reports: the installed client's.
pub(super) fn carry_as(settings: Res<ViewerSettings>, mut state: ResMut<OnlineState>) {
    if settings.is_changed() || state.is_added() {
        state
            .world
            .carry_as(crate::generations::speaks(settings.0.installed_client));
    }
}

/// What [`receive`] reads its news by: the viewer's settings, the spell
/// names, the messages and the options.
type Definitions<'w> = (
    Res<'w, ViewerSettings>,
    Option<ResMut<'w, super::spellbook::SpellNames>>,
    Option<Res<'w, hud::messages::Messages>>,
    Option<Res<'w, super::options::OptionsState>>,
);

/// Session input and the viewer-local ordinal used to trace its application.
type ReceiveContext<'w, 's> = (
    Res<'w, Updates>,
    Option<Res<'w, super::login::FrontEnd>>,
    Option<ResMut<'w, super::outbox::Outbox>>,
    Local<'s, u64>,
);

/// Applies the session's news to the world and shows what it changed. The
/// world decides what each update means; this only hands its changes to the
/// panels, the chat and the scene.
#[allow(
    clippy::too_many_lines,
    reason = "keep ordered world reduction, panel resets and zone loading together"
)]
pub(super) fn receive(
    mut commands: Commands,
    (updates, front, outbox, mut damage_trace_ordinal): ReceiveContext<'_, '_>,
    definitions: Definitions<'_>,
    mut state: ResMut<OnlineState>,
    mut panels: Panels,
    mut chat: ResMut<super::chat::ChatState>,
    (mut scene, loading, real): (
        super::zone::Scene,
        Option<Res<super::loading::Loading>>,
        crate::real_clock::RealClock,
    ),
) {
    let (settings, mut spell_names, messages, options) = definitions;
    let receiver = eq_client_core::locks::lock(&updates.0);
    let Some(receiver) = receiver.as_ref() else {
        return;
    };
    let mut ended = false;
    // The window takes batches until it has spent its share of the frame,
    // so it catches up after any stall without one frame taking too long.
    // While the loading screen is up nothing on screen moves, so the share
    // is larger: a busy zone's arrival is taken as it comes.
    let waiting = loading.as_ref().is_some_and(|loading| loading.waiting());
    let covered = loading
        .as_ref()
        .is_some_and(|loading| loading.waiting() || loading.covered());
    let share = if covered { LOADING_CATCH_UP } else { CATCH_UP };
    let started = std::time::Instant::now();
    loop {
        let mut taken = 0;
        let batch: Vec<_> = std::iter::from_fn(|| match receiver.try_recv() {
            Ok(update) => Some(update),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                ended = true;
                None
            }
        })
        .take(BATCH)
        .inspect(|_| taken += 1)
        // Provider facts precede the admission/loading gate. The producer binding
        // is retained verbatim, including for old queued Connecting notifications.
        .filter(|update| {
            if let WorldUpdate::CheckingFiles(progress) = update {
                state.checking_files = *progress;
                return false;
            }
            if let WorldUpdate::SpellTable(fact) = update {
                if spell_names
                    .as_deref_mut()
                    .is_some_and(|spells| spells.receive(fact))
                {
                    chat.history
                        .push(super::chat::system_line(SPELL_DATA_UNAVAILABLE_NOTICE));
                }
                false
            } else {
                true
            }
        })
        .collect();
        if let Some(outbox) = outbox.as_deref() {
            outbox.set_spell_ready(
                spell_names
                    .as_deref()
                    .is_none_or(super::spellbook::SpellNames::ready),
            );
        }
        // The installed client's spell data, when there is one.
        let spells: &dyn SpellCatalog = match spell_names.as_deref() {
            Some(names) => names,
            None => &NoSpells,
        };
        // A worker that stopped without saying so (for example after a panic) ends
        // the session here, instead of leaving it looking connected; once any
        // held news has applied, so it is said once.
        let lost = (ended && !state.world.ended() && state.held.is_empty())
            .then_some(WorldUpdate::Connection(eq_client_core::world::Link::Ended));
        if lost.is_some() && vanished(front.as_deref()) {
            warn!("The session stopped without saying why");
        }
        let news = state.news(batch.into_iter().chain(lost), waiting);
        for update in news {
            if let WorldUpdate::PingTimes(ping) = update {
                state.ping = ping;
                continue;
            }
            if let WorldUpdate::MovementPacketSnapshot(snapshot) = update {
                let admission = state
                    .world
                    .connected()
                    .then(|| state.world.session_id())
                    .flatten();
                if let Some(report) = state.movement_reports.answer(admission, snapshot) {
                    report.log();
                }
                continue;
            }
            let damage_receipt = damage_trace::begin(
                &mut damage_trace_ordinal,
                &update,
                state.world.session_id(),
                &chat.history,
            );
            let now = real.now();
            let death_voice = super::sounds::Sounds::death_voice(&state.world, &update, now);
            let (mut changes, before, old_gems) =
                apply(&mut state.world, &update, now, spells, outbox.as_deref());
            if let (Some(inbox), Some(reply)) =
                (panels.find_pc.as_deref_mut(), changes.find_geometry.take())
            {
                inbox.received(reply);
            }
            state.observe_server_placement(&changes);
            trace(&update, &changes, &state.world);
            panels
                .sounds
                .combat_news(&state.world, &update, &changes, death_voice, now);
            panels.sounds.door_news(&state.world, &update, now);
            panels.merchant_news(&update, &mut changes, &state.world);
            if let Some(reason) = changes.reset {
                state.movement_reports.reset();
                chat.socials = super::socials::Inbox::default();
                match reason {
                    Reset::Entered => {
                        chat.report_echo.clear();
                        chat.petition_window.clear();
                        chat.admit_links(&state);
                    }
                    Reset::Camped | Reset::Lost { ended: true, .. } => chat.end_session(),
                    _ => (),
                }
                state.reset_presentation(
                    (reason, old_gems),
                    &mut panels,
                    &mut scene,
                    &mut commands,
                );
            }
            // The playing character's filters, from their options once loaded.
            let filters = options.as_deref().map(|options| {
                options
                    .of(super::profile_files::playing(&state.world).as_ref())
                    .chat_filters
            });
            panels.show(
                &changes,
                &mut state,
                (messages.as_deref(), filters),
                &mut chat,
                now,
            );
            if let Some(moved) = &changes.moved {
                panels.moved(
                    state.world.session_id(),
                    moved,
                    scene.player(),
                    state.world.carriers(),
                );
            }
            // Offline, the zone on screen is the viewer's own, and the preview
            // admits its player into it.
            if changes.entered
                && state.enabled
                && let Some(directory) = &settings.0.eq_directory
            {
                // The session is this zone's even if its assets fail to load, so
                // nothing of the previous zone stays on screen either.
                scene.leave(&mut commands, &mut state.regions);
                let luclin_models = own_luclin_models(state.world(), options.as_deref());
                start_entry(
                    &mut state,
                    (&settings.0, luclin_models),
                    directory,
                    &mut chat,
                );
            }
            if let Some(position) = changes.placed {
                let at = |p: eq_client_core::WorldPosition| [p.x, p.y, p.z];
                info!(from = ?before.map(at), to = ?at(position), "Server corrected the player");
                if changes.same_zone_relocation {
                    panels.motion.same_zone_landed();
                } else {
                    panels.motion.rebase();
                }
                if let Some(sets) = panels.spell_sets.as_mut() {
                    sets.interrupt("The server moved the character.");
                }
                panels.motion.display.server_chase_placed |=
                    scene.place_server(&mut commands, super::zone::placement(position));
            }
            if (changes.entered || changes.placed.is_some())
                && let (Some(session), Some(player)) =
                    (state.world.session_id(), state.world.player())
            {
                panels.motion.swim_reset_observed(session, player.position);
            }
            if let Some((position, created, basis)) = changes.swim
                && let Some(session) = state.world.session_id()
            {
                panels
                    .motion
                    .swim_receipt(session, position, created, basis);
            }
            if let Some(landing) = changes.underworld_return {
                panels.motion.underworld_landed(landing);
                scene.place(&mut commands, super::zone::placement(landing), None);
            }
            if let Some(pad) = changes.local_pad {
                info!(entry = ?pad.entry, landing = ?pad.landing, "Crossed a local WLD pad");
                panels.motion.begin_pad(pad);
                if let Some(sets) = panels.spell_sets.as_mut() {
                    sets.interrupt("The character crossed a pad.");
                }
                scene.place(&mut commands, super::zone::placement(pad.landing), None);
            }
            if let Some((revision, reason)) = changes.local_pad_refused.as_ref() {
                panels.motion.pad_refused(*revision, reason);
            }
            if let Some(completed) = changes.local_pad_completed {
                panels.motion.complete_pad(completed);
                scene.place(
                    &mut commands,
                    super::zone::placement(completed.position),
                    None,
                );
            }
            if let WorldUpdate::Chat(line) = update {
                chat.receive(line, &state);
            }
            if let Some(receipt) = damage_receipt {
                receipt.finish(&changes, &chat.history);
            }
        }
        if ended || taken < BATCH || started.elapsed() >= share {
            break;
        }
    }
    let admission = state.world.session_id();
    if let Some(result) = state.loading.poll(admission) {
        match result {
            Ok(mut entry) => {
                if let Some(player) = state.world.player() {
                    entry.place(player.position);
                }
                scene.enter(
                    &mut commands,
                    entry,
                    settings.0.terrain_only,
                    &mut state.regions,
                );
            }
            Err(text) => {
                error!("{text}");
                chat.history.push(super::chat::system_line(text));
            }
        }
    }
}

/// Ends the program once the player camped to the desktop, as the
/// character list's Quit does where there is no login screen, so what is
/// saved on any exit is saved.
pub(super) fn leave(mut state: ResMut<OnlineState>, mut exit: MessageWriter<AppExit>) {
    // Read before written, so the state is marked changed only then.
    if state.world.leaving() && state.world.take_leaving() {
        info!("Camped to the desktop");
        exit.write(AppExit::Success);
    }
}

/// Applies one update, settles any local book request it answers, and
/// preserves the old position and gems for corrections and resets.
fn apply(
    world: &mut ClientWorld,
    update: &WorldUpdate,
    now: std::time::Instant,
    spells: &dyn SpellCatalog,
    outbox: Option<&super::outbox::Outbox>,
) -> (
    Changes,
    Option<eq_client_core::WorldPosition>,
    Option<super::spellbook::sets::AdmissionGems>,
) {
    let before = world.player().map(|player| player.position);
    let old_gems = super::spellbook::sets::snapshot(world);
    let changes = world.apply(update, now, spells);
    // News the world does not show yet still counts in the session's gaps.
    if let Some(kind) = changes.unshown {
        eq_client_core::gaps::unshown(kind);
    }
    if let Some(outbox) = outbox
        && !changes.ignored
    {
        match changes.reset {
            Some(Reset::Entered | Reset::Camped | Reset::Lost { ended: true, .. }) => {
                outbox.reset_book();
            }
            Some(Reset::Lost { ended: false, .. }) => outbox.interrupt_book(world.session_id()),
            _ => {}
        }
        if let WorldUpdate::Game(event) = update {
            outbox.book_news(event, world.session_id());
        }
        // The program lies the player down for a feign spell's landing
        // (read R21); the session holds no spell data, so it is told. The
        // outbox shows why it did not go.
        if changes.feign_landed
            && let Some(spawn_id) = world.player().map(|player| player.spawn_id)
        {
            let _ = outbox.post(world, |stamp| {
                eq_client_core::ClientCommand::Posture(
                    stamp.on(PostureCommand::FeignLanded { spawn_id }),
                )
            });
        }
    }
    (changes, before, old_gems)
}

/// Logs the session's word on how the player may move: a withdrawal (no
/// speed, as after a server correction until it grants again) or a grant.
fn log_grant(grant: eq_client_core::world::MotionGrant) {
    let eq_client_core::world::MotionGrant {
        units_per_second,
        backward_units_per_second,
        walk_units_per_second,
        strafe_units_per_second,
        strafe_walk_units_per_second,
        swim_backward_units_per_second,
        swim,
        diagonal,
        falls,
        jump_factor,
    } = grant;
    if units_per_second.is_none() {
        info!(falls, "Movement withdrawn");
    } else if units_per_second == Some(0.0) {
        info!(falls, "Movement rooted");
    } else {
        info!(
            ?units_per_second,
            ?backward_units_per_second,
            ?walk_units_per_second,
            ?strafe_units_per_second,
            ?strafe_walk_units_per_second,
            ?swim_backward_units_per_second,
            ?swim,
            ?diagonal,
            falls,
            jump_factor,
            "Movement granted"
        );
    }
}

/// The Luclin models the character just admitted chose: from their own
/// options, which load only later in the frame ([`super::options::persist`]).
pub(super) fn own_luclin_models(
    world: &eq_client_core::world::ClientWorld,
    options: Option<&super::options::OptionsState>,
) -> eq_client_core::player_models::LuclinModels {
    options.map_or_else(Default::default, |options| {
        options
            .of(super::profile_files::playing(world).as_ref())
            .luclin_models
    })
}

/// Whether the news is a new admission, which brings its zone.
const fn admits(update: &WorldUpdate) -> bool {
    matches!(update, WorldUpdate::Game(WorldEvent::Entered { .. }))
}

/// Logs what diagnosing a session needs from its news.
/// Starts loading the zone the world just admitted the player to, off the
/// frame thread, or says why there is nothing to load.
fn start_entry(
    state: &mut OnlineState,
    (settings, luclin_models): (
        &crate::ViewerConfig,
        eq_client_core::player_models::LuclinModels,
    ),
    directory: &std::path::Path,
    chat: &mut super::chat::ChatState,
) {
    if let (Some(id), Some(player)) = (state.world.session_id(), state.world.player().cloned()) {
        let zone = state.world.zone().to_owned();
        let (directory, navmesh) = (directory.to_path_buf(), settings.navmesh);
        let drawn_by = (
            settings.installed_client,
            state.world.classic_model_scale_flag(),
        );
        // The player's own look, by the same choice as other players'
        // ([`super::entities`]).
        let generation = eq_client_core::player_models::generation(
            (
                player.race,
                player.gender,
                eq_client_core::SpawnKind::Player,
            ),
            luclin_models,
            eq_client_core::player_models::offered(state.world.expansions()),
        );
        let titanium_swimming = crate::generations::installed(drawn_by.0).water_read
            && state.world.can(eq_client_core::Capability::Swimming);
        state.loading.start(id, move || {
            let loading = std::time::Instant::now();
            let entry =
                super::zone::Entry::admission(&zone, &player, drawn_by, &directory, generation, id)
                    .map(|entry| entry.prepare(navmesh, titanium_swimming));
            if entry.is_ok() {
                // Read and prepared off the frame thread, behind the
                // loading screen.
                info!(
                    zone = zone.as_str(),
                    milliseconds = loading.elapsed().as_millis(),
                    "Zone loaded"
                );
            }
            entry
        });
    } else {
        // Nothing to show the zone around, said as it was before the
        // load moved off the frame.
        let text = "No admitted player".to_owned();
        error!("{text}");
        chat.history.push(super::chat::system_line(text));
    }
}

fn trace_spell_effect(effect: &eq_client_core::SpellEffect) {
    debug!(
        caster_id = effect.caster_id,
        target_id = effect.target_id,
        spell_id = effect.spell_id,
        caster_level = effect.caster_level,
        effect_flag = effect.effect_flag,
        "Own spell effect"
    );
}

fn trace(update: &WorldUpdate, changes: &eq_client_core::world::Changes, world: &ClientWorld) {
    let event = match update {
        WorldUpdate::Game(event) => event,
        // Every change of connection is logged, so a session that ends
        // leaves its reason behind.
        WorldUpdate::Connection(link) => {
            info!(?link, dead = world.ended(), "Session connection changed");
            return;
        }
        _ => return,
    };
    match event {
        WorldEvent::Effect(
            effect @ (eq_client_core::effects::Effect::Nimbus { .. }
            | eq_client_core::effects::Effect::Particles { .. }),
        ) => {
            debug!(target: "eq_spawn_effect", phase = "reduced", ?effect, dialect = ?world.generation(), admission = ?world.session_id(), connected = world.connected(), accepted = changes.spawn_effect.is_some(), ignored = changes.ignored);
        }
        WorldEvent::AdvancementAnswer(Admitted {
            session_id,
            event: AdvancementAnswer::Updated { updates },
        }) if !changes.ignored => {
            debug!(
                session_id,
                count = updates.len(),
                ?updates,
                "AA environmental input received"
            );
        }
        WorldEvent::Guild(update) => debug!(?update, "Guild update received"),
        WorldEvent::ItemDetails(item) => debug!("Item definition received: ID {}", item.id),
        WorldEvent::TargetAnswer(Admitted {
            event: TargetAnswer::Sent { state, .. },
            ..
        }) if !changes.ignored => {
            debug!("Target packet sent: {:?}", state.spawn_id);
        }
        WorldEvent::HealthPercent { spawn_id, percent }
            if world.target().selected == Some(*spawn_id) =>
        {
            debug!("Target health received: spawn {spawn_id}, {percent}%");
        }
        WorldEvent::Posture { spawn_id, posture } if world.is_player(*spawn_id) => {
            debug!(?posture, "Own posture update");
        }
        WorldEvent::Spell(eq_client_core::SpellUpdate::Began {
            caster_id,
            spell_id,
            duration_ms,
        }) if world.is_player(*caster_id) => {
            debug!(spell_id, duration_ms, "Own cast began");
        }
        WorldEvent::Spell(eq_client_core::SpellUpdate::Interrupted {
            caster_id,
            message_id,
            ..
        }) if world
            .player()
            .is_some_and(|player| u32::from(player.spawn_id) == *caster_id) =>
        {
            debug!(message_id, "Own cast interrupted");
        }
        WorldEvent::Buff(update) if !changes.ignored => debug!(
            spell_id = update.spell_id,
            slot = update.slot,
            removed = update.buff.is_none(),
            "Own buff slot update"
        ),
        WorldEvent::SpellEffect(effect) if !changes.ignored => trace_spell_effect(effect),
        // Hunger and thirst, and each bite the session takes for them.
        WorldEvent::Nourishment(nourishment) => debug!(
            food = nourishment.food,
            water = nourishment.water,
            "Stamina report"
        ),
        WorldEvent::NothingToEat { food, water } => debug!(?food, ?water, "Nothing to eat"),
        // A zone header, at entry or sent again: its sky, read just before,
        // and its clip, with the far clip the world now draws to.
        WorldEvent::ZoneDescription(description) => {
            let sky = world.sky();
            debug!(
                sky = sky.map(|sky| sky.sky),
                fog_color = ?sky.map(|sky| sky.fog[0].color),
                fog_near = sky.map(|sky| sky.fog[0].near),
                fog_far = sky.map(|sky| sky.fog[0].far),
                min_clip = description.min_clip,
                max_clip = description.max_clip,
                far_clip = world.far_clip(),
                classic_model_scale_flag = description.classic_model_scale_flag,
                "Zone header decoded"
            );
        }
        WorldEvent::Inventory(eq_client_core::inventory::InventoryUpdate::Deduct {
            slot,
            quantity,
        }) => {
            debug!(slot = slot.0, quantity, "Inventory deduction");
        }
        _ => (),
    }
}

/// Puts the world in the state a test needs by sending what the session would.
/// Prints a typed report's echo in place of this client's own line, where
/// the program has one (read R49-23), and says whether it did; a refusal
/// drops the echo.
fn echoed(
    notice: &eq_client_core::world::Notice,
    messages: Option<&hud::messages::Messages>,
    chat: &mut super::chat::ChatState,
) -> bool {
    match notice {
        eq_client_core::world::Notice::ReportSent(report) => {
            chat.report_echo.take(*report).is_some_and(|echo| {
                chat.history
                    .push(super::chat::system_line(echo.said(messages)));
                true
            })
        }
        eq_client_core::world::Notice::ReportRefused { report, .. } => {
            let _ = chat.report_echo.take(*report);
            false
        }
        _ => false,
    }
}

#[cfg(test)]
pub(crate) mod testing;

#[cfg(test)]
mod tests;
