//! Session events enter presentation here; this module never decodes wire
//! packets. The world model in `eq_client_core::world` applies each update;
//! this module shows what it changed.
mod damage_trace;
pub(crate) use eq_client_state::event_log;

use super::{ViewerSettings, hud};
use bevy::prelude::*;
use eq_client_core::PostureCommand;
use eq_client_core::alternate_advancement::AdvancementAnswer;
use eq_client_core::control::VitalsCommand;
use eq_client_core::{SpellbookCommand, stamp::Stamp};
use eq_client_core::{
    WorldEvent, WorldUpdate,
    world::{Changes, ClientWorld, Moved, NoSpells, Reply, Reset, SpellCatalog},
};
use eq_client_core::{stamp::Admitted, targets::TargetAnswer};
use eq_client_state::asks::{Asks, Moment};
pub(super) use eq_client_state::online::{PlacementSource, ServerPlacement};
use std::sync::{Mutex, mpsc::Receiver};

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

pub(super) use eq_client_state::online::world;
/// What the server has told the client, with the zone scene it loads
/// ([`eq_client_state::online::OnlineState`]).
pub(crate) use eq_client_world::online::OnlineState;

/// What leaving a session does to what is drawn.
pub(crate) trait OnlinePresentation {
    /// Clears a session the player cancelled. An ended link tells the
    /// script runner to release its input, without implying logout success.
    fn disconnect(
        &mut self,
        panels: &mut Panels,
        scene: &mut super::zone::Scene,
        commands: &mut Commands,
        now: std::time::Instant,
    );

    /// Forgets what was drawn for the session a reset ended.
    fn reset_presentation(
        &mut self,
        reset: (Reset, Option<super::spellbook::sets::AdmissionGems>),
        panels: &mut Panels,
        scene: &mut super::zone::Scene,
        commands: &mut Commands,
    );
}

impl OnlinePresentation for OnlineState {
    /// Clears a session the player cancelled. An ended link tells the
    /// script runner to release its input, without implying logout success.
    fn disconnect(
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
    log: Option<ResMut<'w, crate::logs::ChatLog>>,
    lines: ResMut<'w, super::notices::Lines>,
    find_pc: Option<ResMut<'w, crate::raid::find_pc::Inbox>>,
    motion: ResMut<'w, super::motion::Controls>,
    movement_sync: Option<ResMut<'w, super::options::MovementSync>>,
    inventory: ResMut<'w, super::inventory::InventoryState>,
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
    fn visual_effects(
        &mut self,
        changes: &Changes,
        world: &ClientWorld,
        messages: Option<&hud::messages::Messages>,
        now: std::time::Instant,
    ) {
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
        // The program also shows a task's step or end over the scene.
        if let Some(banners) = self.marquee.as_mut() {
            for notice in &changes.notices {
                if let eq_client_core::world::Notice::TaskEnded {
                    title,
                    outcome,
                    stage,
                } = notice
                {
                    let said = super::notices::task_ended(title, *outcome, *stage, messages);
                    banners.receive(&super::marquee::brief(said), now);
                }
            }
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
    fn merchant_news(&mut self, update: &WorldUpdate, changes: &mut Changes) {
        if !changes.ignored()
            && let Some(notice) = self.trade.merchant_news(update, changes.merchant_trade)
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
        self.visual_effects(changes, state.world(), wording.0, now);
        self.trade.killed(state.world(), &changes.kills, now);
        if let Some(text) = self.combat_text.as_mut() {
            text.hear(state.world(), &changes.damage, true);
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
                Reply::LootRefused { request, reason } => {
                    if matches!(request, eq_client_core::loot::LootRequest::Item { .. }) {
                        self.trade.stop_looting_all();
                    }
                    // The wait it was refused for already shows.
                    if reason != eq_client_core::abilities::PENDING_ASK_REASON {
                        chat.refuse(reason.clone());
                    }
                }
                Reply::LootTaken { accepted, .. } => {
                    if !accepted {
                        self.trade.stop_looting_all();
                    }
                }
                Reply::LootReceived { .. } => self.trade.stop_looting_all(),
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
            self.tell(notice, messages, chat, now, &changes.damage);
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
        damage: &[eq_client_core::combat::Damage],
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
                    let before = chat.history.revision();
                    chat.history.push(line);
                    if chat.history.revision() != before
                        && let Some(log) = self.log.as_deref_mut()
                    {
                        log.remember(&chat.history, notice, damage);
                    }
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
            *self.items = super::items::ItemState::default();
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

/// Tells the world which generation's program is played while no server has
/// said its own: the installed client's.
pub(super) fn carry_as(settings: Res<ViewerSettings>, mut state: ResMut<OnlineState>) {
    if (settings.is_changed() || state.is_added()) && state.world.rules().is_none() {
        state
            .world
            .carry_as(crate::generations::speaks(settings.0.installed_client));
    }
}

/// What the dialog says when the server warns about the player's game files.
/// Names could overrun its box, so [`outdated_files`] gives them in chat.
const FILES_OUTDATED: &str = "Some of your game files are not the ones the server expects. \
     You can play, but it may turn you away later. The chat names the files.";

/// What the chat says of the game files the server warns about: the first few
/// names; the log has them all.
fn outdated_files(files: &[String]) -> String {
    const NAMED: usize = 8;
    let first = files
        .iter()
        .take(NAMED)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    let names = match files.len().saturating_sub(NAMED) {
        0 => first,
        more => format!("{first} and {more} more"),
    };
    format!(
        "You can play, but these game files are not the ones the server expects: {names}. \
         Update them, or the server may turn you away later."
    )
}

/// What [`receive`] reads its news by: the viewer's settings, the spell
/// names, the messages and the options.
type Definitions<'w> = (
    Res<'w, ViewerSettings>,
    Option<ResMut<'w, super::spellbook::SpellNames>>,
    Option<Res<'w, hud::messages::Messages>>,
    Option<Res<'w, super::options::OptionsState>>,
);

/// Only the latest unresolved destination merits a speculative archive read.
/// The server's admission and zone lines still choose what actually loads.
#[derive(Default)]
pub(super) struct ZoneHint {
    last: Option<(u64, u32)>,
}

impl ZoneHint {
    fn destination(state: &OnlineState) -> Option<u32> {
        let world = state.world();
        if !state.enabled || world.ended() {
            return None;
        }
        if world.session_id().is_some() {
            // Zero means the server will resolve the bind destination.
            let zone = world.pending_transfer()?.zone_id;
            return (zone != 0).then_some(u32::from(zone));
        }
        // Enter World can be asked for before the preview starts, or even
        // without a listed model. A highlight alone belongs to the preview.
        let selection = state.selection.as_ref()?;
        if !selection.entering() || selection.scope() != world.characters()?.scope() {
            return None;
        }
        selection.entry(selection.chosen()?)?.zone_id
    }

    fn take(&mut self, state: &OnlineState, ended: bool) -> Option<&'static str> {
        let next = if ended {
            None
        } else {
            Self::destination(state).map(|zone| (state.connection_revision, zone))
        };
        if self.last == next {
            return None;
        }
        self.last = next;
        eq_client_core::zones::short_name(next?.1)
    }
}

/// Session input, the viewer-local ordinal used to trace its application and
/// the interface recording that notes when it came.
type ReceiveContext<'w, 's> = (
    Res<'w, Updates>,
    Option<Res<'w, super::login::FrontEnd>>,
    Option<ResMut<'w, super::outbox::Outbox>>,
    Local<'s, u64>,
    Local<'s, ZoneHint>,
    Option<ResMut<'w, super::ui_replay::Tape>>,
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
    (updates, front, outbox, mut damage_trace_ordinal, mut hint, mut tape): ReceiveContext<'_, '_>,
    definitions: Definitions<'_>,
    mut state: ResMut<OnlineState>,
    mut panels: Panels,
    (mut chat, mut asks, mut asked): (
        ResMut<super::chat::ChatState>,
        ResMut<Asks>,
        Option<ResMut<super::confirm::Asked>>,
    ),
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
        .inspect(|update| {
            taken += 1;
            if let Some(tape) = tape.as_deref_mut() {
                tape.news(update);
            }
        })
        // Provider facts precede the admission/loading gate. The producer binding
        // is retained verbatim, including for old queued Connecting notifications.
        .filter(|update| {
            if let WorldUpdate::CheckingFiles(progress) = update {
                state.checking_files = *progress;
                return false;
            }
            if let WorldUpdate::FilesOutdated(files) = update {
                let words = outdated_files(files);
                chat.history.push(super::chat::system_line(words));
                if let Some(asked) = asked.as_deref_mut() {
                    asked.notify(FILES_OUTDATED.into());
                }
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
            panels.merchant_news(&update, &mut changes);
            if let Some(reason) = changes.reset {
                state.movement_reports.reset();
                asks.forget(Moment::WorldReset);
                match reason {
                    Reset::Entered => {
                        chat.report_echo.clear();
                        asks.forget(Moment::ZoneEntered);
                        chat.admit_links(&state);
                    }
                    Reset::Camped | Reset::Lost { ended: true, .. } => {
                        chat.end_session();
                        asks.forget(Moment::SessionEnded);
                    }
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
                let own = own_options(state.world(), options.as_deref());
                start_entry(
                    &mut state,
                    (&settings.0, own),
                    directory,
                    (
                        scene.stage(),
                        scene.archives(),
                        scene.texture_cache(),
                        scene.warmup().and_then(eq_client_world::zone::Warmup::take),
                    ),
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
                panels.motion.display.view_carried |=
                    scene.relocate(&mut commands, super::zone::placement(position));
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
                panels.motion.display.view_carried |=
                    scene.relocate(&mut commands, super::zone::placement(landing));
            }
            if let Some(pad) = changes.local_pad {
                info!(entry = ?pad.entry, landing = ?pad.landing, "Crossed a local WLD pad");
                panels.motion.begin_pad(pad);
                if let Some(sets) = panels.spell_sets.as_mut() {
                    sets.interrupt("The character crossed a pad.");
                }
                panels.motion.display.view_carried |=
                    scene.relocate(&mut commands, super::zone::placement(pad.landing));
            }
            if let Some((revision, reason)) = changes.local_pad_refused.as_ref() {
                panels.motion.pad_refused(*revision, reason);
            }
            if let Some(completed) = changes.local_pad_completed {
                panels.motion.complete_pad(completed);
                // The crossing turned them; this only settles their height.
                scene.place(
                    &mut commands,
                    super::zone::placement(completed.position),
                    None,
                );
            }
            if let WorldUpdate::Game(WorldEvent::ZoningAnswer(answer)) = &update
                && let eq_client_core::ZoningAnswer::LineZones { zones, .. } = &answer.event
                && state.world.session_id() == Some(answer.session_id)
                && let Some(lines) = state.zone_lines.take()
            {
                // A load that needed no numbers has dropped the other end.
                let _ = lines.send(zones.keys().copied().collect());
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
    // A later update in this batch may have withdrawn or superseded the
    // offer. Use only the current in-memory layout as a hint here. The
    // admitted load checks the character's actual options and server lines.
    if let Some(zone) = hint.take(&state, ended)
        && let Some(directory) = settings.0.eq_directory.as_deref()
    {
        let cache = scene.texture_cache();
        let layout = options.as_deref().map_or_else(Default::default, |active| {
            super::zone::layout(&active.options.qol)
        });
        if let Some(warmup) = scene.warmup() {
            warmup.prefetch(directory, zone, layout, &settings.0.graphics_packs, cache);
        }
    }
    let admission = state.world.session_id();
    if let Some(result) = state.loading.poll(admission) {
        match result {
            Ok(mut entry) => {
                if let Some(player) = state.world.player() {
                    entry.place(player.position);
                }
                settings.0.zone_layout.set(entry.layout);
                scene.enter(&mut commands, entry, &mut state.regions);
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
    let event_before = event_log::before(world, update);
    let changes = world.apply(update, now, spells);
    event_log::applied(world, update, &changes, &event_before);
    // News the world dropped or does not show yet counts in the session's gaps.
    if let Some((name, kind)) = world.left(update, &changes) {
        eq_client_core::gaps::client(name, kind);
    }
    if let Some(outbox) = outbox
        && !changes.ignored()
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

/// The options of the character just admitted: their own, which load only
/// later in the frame ([`super::options::persist`]).
fn own_options(
    world: &eq_client_core::world::ClientWorld,
    options: Option<&super::options::OptionsState>,
) -> eq_client_core::options::Options {
    options.map_or_else(Default::default, |options| {
        options.of(super::profile_files::playing(world).as_ref())
    })
}

/// The Luclin models that character chose.
pub(super) fn own_luclin_models(
    world: &eq_client_core::world::ClientWorld,
    options: Option<&super::options::OptionsState>,
) -> eq_client_core::player_models::LuclinModels {
    own_options(world, options).luclin_models
}

/// How long a zone's load waits for the server's zone lines, which the
/// session gives right after the admission, before it takes the classic zone.
const ZONE_LINES_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// Starts loading the zone the world just admitted the player to, off the
/// frame thread, or says why there is nothing to load.
fn start_entry(
    state: &mut OnlineState,
    (settings, own): (&crate::ViewerConfig, eq_client_core::options::Options),
    directory: &std::path::Path,
    (staged, archives, texture_cache, read_ahead): (
        eq_client_world::staged::Staged,
        eq_client_assets::characters::CharacterArchives,
        Option<eq_client_world::gpu_assets::ZoneCache>,
        Option<eq_client_world::zone::ReadAhead>,
    ),
    chat: &mut super::chat::ChatState,
) {
    if let (Some(id), Some(player)) = (state.world.session_id(), state.world.player().cloned()) {
        let zone = state.world.zone().to_owned();
        let directory = directory.to_path_buf();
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
            own.luclin_models,
            eq_client_core::player_models::offered(state.world.expansions()),
        );
        let preparing = super::zone::Preparing {
            navmesh: settings.navmesh,
            titanium_swimming: eq_client_movement::water_read(drawn_by.0)
                && state.world.can(eq_client_core::Capability::Swimming),
            terrain_only: settings.terrain_only,
        };
        let packs = settings.graphics_packs.clone();
        let asked = super::zone::layout(&own.qol);
        // The server's zone lines follow the admission in the session's news.
        let (lines, told) = std::sync::mpsc::channel();
        state.zone_lines = Some(lines);
        state.loading.start(id, move || {
            let loading = std::time::Instant::now();
            let choice = eq_client_assets::layout_on_server(&directory, &zone, asked, || {
                told.recv_timeout(ZONE_LINES_WAIT).ok()
            });
            let layout = choice.layout;
            if let Some(lines) = choice.compared {
                info!(
                    zone,
                    listed = ?lines.listed,
                    classic = ?lines.classic,
                    revamped = ?lines.revamped,
                    ?asked,
                    ?layout,
                    "Chose the zone's version by the zone lines the server lists"
                );
            }
            let source = eq_client_world::zone::SceneSource {
                texture_cache: texture_cache.as_ref(),
                read_ahead: read_ahead.as_ref(),
                directory: &directory,
                packs: &packs,
                layout,
                archives: &archives,
            };
            let entry =
                super::zone::Entry::admission(&zone, &player, drawn_by, source, generation, id)
                    .map(|entry| entry.prepare(preparing, staged));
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
            debug!(target: "eq_spawn_effect", phase = "reduced", ?effect, dialect = ?world.generation(), admission = ?world.session_id(), connected = world.connected(), accepted = changes.spawn_effect.is_some(), ignored = changes.ignored());
        }
        WorldEvent::AdvancementAnswer(Admitted {
            session_id,
            event: AdvancementAnswer::Updated { updates },
        }) if !changes.ignored() => {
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
        }) if !changes.ignored() => {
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
        WorldEvent::Buff(update) if !changes.ignored() => debug!(
            spell_id = update.spell_id,
            slot = update.slot,
            removed = update.buff.is_none(),
            "Own buff slot update"
        ),
        WorldEvent::SpellEffect(effect) if !changes.ignored() => trace_spell_effect(effect),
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
pub(crate) use eq_client_state::online::testing;

#[cfg(test)]
mod tests;
