//! What the server has told the client: the world model, and the session
//! state presenting it needs besides. The renderer applies the session's
//! news to it (its `online::receive`); everything else reads it.
pub mod movement_reports;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

use bevy::prelude::*;
use eq_client_core::movement::MotionCommand;
use eq_client_core::stamp::Stamp;
use eq_client_core::{
    WorldEvent, WorldUpdate,
    world::{Changes, ClientWorld, MelodyStep, PressedGem, SongBreakItem, SpellCatalog},
};
use eq_client_movement::Placements;
pub use eq_client_movement::{PlacementSource, ServerPlacement};
use std::{sync::LazyLock, time::Instant};

/// What the server has told the client, and what presenting it needs besides.
#[derive(Resource)]
pub struct OnlineState<Scene: Send + Sync + 'static> {
    /// What the server has told the client. Only news changes it (the
    /// session's, through `receive`, or the preview's), and the player's
    /// own requests, which the world then waits on; everything else reads it.
    pub world: ClientWorld,
    /// The character choice in progress, from the world's character list.
    pub selection: Option<crate::character_select::Selection>,
    /// The character deletion in progress.
    pub deletion: crate::character_delete::State,
    /// The current zone's regions, from its assets.
    pub regions: eq_client_assets::regions::ZoneRegions,
    /// Whether a session may run at all (false offline).
    pub enabled: bool,
    /// The file check's progress: files checked, files in all, and its admission.
    pub checking_files: Option<(usize, usize, u64)>,
    /// Changes when a new worker replaces the current connection.
    pub connection_revision: u64,
    placements: Placements,
    /// The admitted zone's scene, prepared off the frame thread.
    pub loading: crate::background::Background<Result<Scene, String>>,
    /// Hands the admitted zone's load the numbers of the zone lines the
    /// server lists, once they are here.
    pub zone_lines: Option<std::sync::mpsc::Sender<Vec<u32>>>,
    /// A new zone's admission and the news after it, held back while the
    /// loading screen waits for the player's casting gesture over the zone
    /// they are leaving.
    pub held: Vec<WorldUpdate>,
    /// Movement report requests awaiting the session's answer.
    pub movement_reports: movement_reports::Reports,
    /// The connection's round trip times from the session's latest status,
    /// for `/netstats`; 0s until the first.
    pub ping: eq_client_core::PingTimes,
}

impl<Scene: Send + Sync + 'static> OnlineState<Scene> {
    /// Capture one script report's counter on demand, without advancing movement.
    pub fn report_movement(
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
    #[must_use]
    pub fn server_placement(&self) -> Option<ServerPlacement> {
        self.placements.last(&self.world)
    }

    /// A placement or reset breaks continuity for local hazards.
    #[must_use]
    pub const fn placement_revision(&self) -> u64 {
        self.placements.revision()
    }

    /// Records a server placement or reset among the world's changes.
    pub fn observe_server_placement(&mut self, changes: &Changes) {
        self.placements.observe(&self.world, changes);
    }

    /// Whether the admitted zone's scene is still loading in the background.
    /// A zone whose files fail to load is not: its spawns still show.
    #[must_use]
    pub fn scene_loading(&self) -> bool {
        self.loading.pending(self.world.session_id())
    }

    /// Tells the server the spellbook options, when the world has a change to send.
    pub fn tell_book_options(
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
    pub fn casting_options_request(
        &mut self,
        enabled: bool,
        now: std::time::Instant,
    ) -> Option<eq_client_core::CastCommand> {
        self.world.casting_options_request(enabled, now)
    }

    /// The casting options request was queued.
    pub fn casting_options_submitted(
        &mut self,
        command: &eq_client_core::CastCommand,
        now: std::time::Instant,
    ) {
        self.world.casting_options_submitted(command, now);
    }

    /// Whether the screen shows the world, rather than the login screens or
    /// a list of characters: a session is in a zone, or nothing logs in.
    #[must_use]
    pub fn shows_world(&self) -> bool {
        self.world.session_id().is_some() || (!self.enabled && self.selection.is_none())
    }

    /// What the server has told the client.
    #[must_use]
    pub fn world(&self) -> &ClientWorld {
        &self.world
    }

    /// The form and normal script input share this admission-stamped sender.
    ///
    /// # Errors
    ///
    /// Names why the search was not sent.
    pub fn submit_bazaar(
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
    ///
    /// # Errors
    ///
    /// Names why no deletion can be prepared now.
    pub fn prepare_character_deletion(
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
    ///
    /// # Errors
    ///
    /// Names why the deletion was not sent.
    pub fn submit_character_deletion(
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
    ///
    /// # Errors
    ///
    /// Names why the deletion was not prepared or sent.
    pub fn script_character_deletion(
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
    ///
    /// # Errors
    ///
    /// Passes on the world's refusal or the outbox's.
    pub fn queue_inventory_move(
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
    pub fn spend_endurance(&mut self, cost: u32) {
        self.world.spend_endurance(cost);
    }

    /// The player asked to camp, ending there.
    pub fn camp_to(&mut self, to: eq_client_core::camp::CampTo) {
        self.world.camp_to(to);
    }

    /// News for the world, as a session would tell it; only the offline
    /// preview's own settled moves come this way besides `receive`'s.
    pub fn tell(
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
    pub fn restart(&mut self) {
        self.movement_reports.reset();
        // A session that measures nothing (EQMac's) shows 0s, not the last one's.
        self.ping = eq_client_core::PingTimes::default();
        self.connection_revision = self.connection_revision.wrapping_add(1);
        self.deletion.ended();
        self.checking_files = None;
        self.world.restart();
        self.selection = None;
        self.loading.clear();
        self.zone_lines = None;
        self.held.clear();
    }

    /// The player asked to play on a world of the login server's list.
    pub fn ask_server(&mut self, index: usize) {
        self.world.ask_server(index);
    }

    /// Runs the world's clocks.
    pub fn tick(&mut self, now: std::time::Instant, spells: &dyn SpellCatalog) {
        self.world.tick(now, spells);
    }

    /// The character choice in progress, with the world it is made in.
    pub fn choosing(
        &mut self,
    ) -> (
        Option<&mut crate::character_select::Selection>,
        &ClientWorld,
    ) {
        (self.selection.as_mut(), &self.world)
    }

    /// Starts a Bard's melody and gives its first gem (read R49-33 c).
    pub fn start_melody(&mut self, gems: Vec<u8>) -> Option<u8> {
        self.world.start_melody(gems)
    }

    /// Clears the melody list.
    pub fn clear_melody(&mut self) {
        self.world.clear_melody();
    }

    /// The press the melody owes, taken once.
    pub fn take_melody_step(&mut self, now: Instant) -> Option<MelodyStep> {
        self.world.take_melody_step(now)
    }

    /// Owes the melody's next gem in place of a song that couldn't be sung
    /// again after an item.
    pub fn pass_over_broken_song(&mut self) {
        self.world.pass_over_broken_song();
    }

    /// Notes a gem press sent, other than a forget.
    pub fn pressed_gem(&mut self, press: PressedGem) {
        self.world.pressed_gem(press);
    }

    /// Breaks off the song sung now for an item.
    pub fn break_song(&mut self, item: SongBreakItem, now: Instant) {
        self.world.break_song(item, now);
    }

    /// The item a song was broken off for, once the song has stopped.
    pub fn take_song_break_item(&mut self, now: Instant) -> Option<SongBreakItem> {
        self.world.take_song_break_item(now)
    }

    /// The target the server's answer to an assist names, taken once.
    pub fn take_assisted(&mut self) -> Option<u16> {
        self.world.take_assisted()
    }

    /// The player chose a target, or none; the world waits for the server.
    pub fn select_target(&mut self, spawn: Option<u16>) {
        self.world.select_target(spawn);
    }

    /// A request of the player's left for the session.
    pub fn asked(
        &mut self,
        stamp: eq_client_core::stamp::Stamp,
        request: eq_client_core::world::Request,
    ) {
        self.world.asked(stamp, request);
    }

    /// The player asked to loot this corpse.
    pub fn open_loot(&mut self, corpse_id: u16) {
        self.world.open_loot(corpse_id);
    }

    /// The player closed the loot window.
    pub fn close_loot(&mut self) {
        self.world.close_loot();
    }

    /// Takes the oldest guild invitation not yet answered or asked about.
    pub fn take_guild_invitation(&mut self) -> Option<eq_client_core::world::GuildInvitation> {
        self.world.take_guild_invitation()
    }

    /// The front end queued an answer to this exact offer.
    pub fn dismiss_consent(&mut self, id: eq_client_core::confirmations::ConsentId) {
        self.world.dismiss_consent(id);
    }

    /// The player answered or closed this task offer.
    pub fn close_task_offer(&mut self, generation: u64) {
        self.world.close_task_offer(generation);
    }

    /// The player closed the book or note they were reading.
    pub fn close_reading(&mut self) {
        self.world.close_reading();
    }

    /// The player closed the inspect window.
    pub fn close_player_inspection(&mut self) {
        self.world.close_player_inspection();
    }

    /// The track window closed, by its button or `/stoptracking`.
    pub fn close_track_window(&mut self) {
        self.world.close_track_window();
    }

    /// The player chose an entry of the track window, or none.
    pub fn select_tracked(&mut self, spawn_id: Option<u16>) {
        self.world.select_tracked(spawn_id);
    }

    /// The player asked to open a world container.
    pub fn ask_container(&mut self, drop_id: u32) {
        self.world.ask_container(drop_id);
    }

    /// The player closed the world container open for them.
    pub fn close_container(&mut self) {
        self.world.close_container();
    }

    /// The player closed the merchant window.
    pub fn close_shop(&mut self) {
        self.world.close_shop();
    }

    /// The player asked a character to trade.
    pub fn offer_trade(&mut self, with: u16) {
        self.world.offer_trade(with);
    }

    /// The player clicked Give.
    pub fn give(&mut self) {
        self.world.give();
    }

    /// Either side changed the trade, so neither has accepted it.
    pub fn reset_trade_acceptance(&mut self) {
        self.world.reset_trade_acceptance();
    }

    /// Plays a motion the client starts itself on a spawn in view, at
    /// normal speed.
    pub fn play_motion(&mut self, spawn_id: u16, action: u16) {
        self.world.play_motion(spawn_id, action, 1.0);
    }

    /// The player closed the give window.
    pub fn close_trade(&mut self) {
        self.world.close_trade();
    }

    /// The world a script started now would be for. A transfer withdraws it at
    /// once, even before a new admission.
    pub fn script_world(&self) -> Option<eq_client_script::ExpectedWorld> {
        let world = self.world();
        let admission_id = world
            .session_id()
            .filter(|_| self.enabled && world.connected() && world.pending_transfer().is_none())?;
        Some(eq_client_script::ExpectedWorld {
            admission_id,
            zone: world.zone().to_owned(),
        })
    }

    /// Whether an admitted character can act now: connected, alive and not zoning.
    #[must_use]
    pub fn in_world(&self) -> bool {
        self.world.in_world()
    }

    /// An empty state, with sessions allowed or not.
    #[must_use]
    pub fn new(enabled: bool) -> Self {
        Self {
            world: ClientWorld::default(),
            selection: None,
            deletion: default(),
            regions: eq_client_assets::regions::ZoneRegions::default(),
            enabled,
            checking_files: None,
            connection_revision: 0,
            placements: Placements::default(),
            loading: default(),
            zone_lines: None,
            held: Vec::new(),
            movement_reports: default(),
            ping: default(),
        }
    }
}

impl<Scene: Send + Sync + 'static> OnlineState<Scene> {
    /// The news to apply this frame: any held back, then `batch`. The
    /// player's casting gesture, as Gate's, plays to its end over the zone
    /// they are leaving before the loading screen is drawn, even once the
    /// next zone has admitted them (inferred, 6.230): while the screen is
    /// `waiting` for it, the admission and what follows it are held back,
    /// unapplied. Only the screen waits; the session takes the new zone as it
    /// always does.
    pub fn news(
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
#[must_use]
pub fn world<Scene: Send + Sync + 'static>(online: Option<&OnlineState<Scene>>) -> &ClientWorld {
    static OFFLINE: LazyLock<ClientWorld> = LazyLock::new(ClientWorld::default);
    online.map_or(&OFFLINE, |online| &online.world)
}

/// Whether an update admits the player to a zone.
#[must_use]
pub const fn admits(update: &WorldUpdate) -> bool {
    matches!(update, WorldUpdate::Game(WorldEvent::Entered { .. }))
}
