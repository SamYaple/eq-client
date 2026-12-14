//! The player's options: loaded for whoever is playing, saved as they
//! change, and told to the session where it acts on them.
use crate::profile_files::{CharacterProfile, Store};
use bevy::prelude::*;
use eq_client_core::corpses::CorpseCommand;
use eq_client_core::food::FoodCommand;
use eq_client_core::options::{Options, Toggle};
use eq_client_core::settings::SettingCommand;
use eq_client_core::{exchange::PlayerTrade, food::AutoEat};
use eq_client_core::{exchange::TradeCommand, stamp::Stamp};
use std::time::Instant;

mod session_choices;
pub(crate) use session_choices::MovementSync;
pub(crate) use session_choices::tell as tell_choices;

/// The file a character with none of their own starts from.
const SHARED: &str = "options.txt";

/// The options in effect, and where they are kept.
#[derive(Resource)]
pub(crate) struct OptionsState {
    /// The options in effect.
    pub(crate) options: Options,
    /// What a character with no options of their own starts with.
    defaults: Options,
    store: Store,
    /// The admission and auto-eat options last accepted by the command queue.
    told: Option<(u64, AutoEat)>,
    /// The admission and Show My Helm as the session last knew it.
    helm: Option<(u64, bool)>,
    /// The trade policy last accepted by the worker's command queue.
    told_trade: Option<(u64, PlayerTrade)>,
    /// The admission and the server filters the session keeps, as far as
    /// this client told it; none once a character list is back.
    filters: Option<(u64, eq_client_core::filters::ServerFilters)>,
    /// The server filters given at the character list for the character
    /// entering, which its first admission starts from.
    chosen: Option<eq_client_core::filters::ServerFilters>,
    /// The colours a Ranger's track list hides this session: the
    /// character's saved mask when their options load, then as
    /// `/trackfilter` toggles it, never saved (read R49-30 e).
    pub(crate) track_filter: eq_client_core::track_options::TrackFilter,
    /// Quality-of-life settings this run keeps on for every character,
    /// whatever their saved choice (`--force-qol`, for test runs).
    forced_qol: Vec<eq_client_core::qol::Fix>,
    /// Saved choices beneath this run's overrides, for the current profile.
    forced_base: eq_client_core::qol::Settings,
}

impl Default for OptionsState {
    fn default() -> Self {
        Self::new(&Options::default())
    }
}

impl OptionsState {
    /// Options that start from these defaults until a character's own load.
    pub(crate) fn new(defaults: &Options) -> Self {
        Self {
            options: *defaults,
            defaults: *defaults,
            store: Store::default(),
            told: None,
            helm: None,
            told_trade: None,
            filters: None,
            chosen: None,
            track_filter: defaults.track_filter,
            forced_qol: Vec::new(),
            forced_base: defaults.qol,
        }
    }

    /// These options, with `fixes` kept on for every character whatever
    /// their saved choice.
    pub(crate) fn forcing(mut self, fixes: &[eq_client_core::qol::Fix]) -> Self {
        let unforced = self.persisted_options();
        self.forced_qol = fixes.to_vec();
        self.forced_base = unforced.qol;
        self.options = self.with_forced(unforced);
        self
    }

    /// Options read from a character's saved `text` over the defaults, with
    /// the run's forced settings on.
    fn read(&self, text: &str) -> Options {
        self.with_forced(Options::read(text, self.defaults))
    }

    fn with_forced(&self, mut options: Options) -> Options {
        for fix in &self.forced_qol {
            options.qol.set(*fix, true);
        }
        options
    }

    /// Launch overrides affect presentation/session choices, never the file.
    fn persisted_options(&self) -> Options {
        let mut options = self.options;
        for fix in &self.forced_qol {
            options.qol.set(*fix, self.forced_base.on(*fix));
        }
        options
    }

    /// For a test: the options in effect are `profile`'s, as after their
    /// load.
    #[cfg(test)]
    pub(crate) fn following(&mut self, profile: Option<CharacterProfile>) {
        self.store.loaded = true;
        self.store.profile = profile;
    }

    /// Whether the toggle is on.
    pub(crate) const fn on(&self, toggle: Toggle) -> bool {
        self.options.get(toggle)
    }

    /// The options `profile` plays with: those in effect where they are
    /// already that character's, else what [`persist`] will load for them
    /// (their own file, else the shared one, over the defaults). An
    /// admission is read before the options follow it in the frame, so what
    /// is built for it then asks here.
    pub(crate) fn of(&self, profile: Option<&CharacterProfile>) -> Options {
        if self.store.loaded && self.store.profile.as_ref() == profile {
            return self.options;
        }
        let text = self
            .store
            .read(&file_name(profile))
            .or_else(|| self.store.read(SHARED))
            .unwrap_or_default();
        self.read(&text)
    }

    /// Notes the server filters given at the character list for the
    /// character entering, or none where none were given: the session then
    /// keeps its configured set.
    pub(crate) fn choose_filters(
        &mut self,
        chosen: Option<eq_client_core::filters::ServerFilters>,
    ) {
        self.filters = None;
        self.chosen = chosen;
    }

    /// A character's saved server filters for the generation, read from
    /// their options file, or the shared one where they have none, before
    /// they play: what the character list gives the session for them.
    pub(crate) fn saved_options(
        &self,
        directory: Option<&std::path::PathBuf>,
        profile: Option<&CharacterProfile>,
    ) -> Options {
        // Before the options first load, a store of its own reads the files.
        let mut unopened = Store::default();
        let store = if self.store.loaded {
            &self.store
        } else {
            unopened.directory = directory.cloned();
            &unopened
        };
        let text = store
            .read(&file_name(profile))
            .or_else(|| store.read(SHARED))
            .unwrap_or_default();
        Options::read(&text, self.defaults)
    }
}

pub(super) const fn native_trade_default(saved: Option<u8>) -> PlayerTrade {
    match saved {
        Some(0) => PlayerTrade::NoOne,
        Some(1) => PlayerTrade::PartyOnly,
        _ => PlayerTrade::Everyone,
    }
}

/// Reads the saved incoming trade policy for a configured character before
/// admission. Without a reported world name, reads the shared defaults.
#[must_use]
pub fn initial_player_trade(
    directory: Option<&std::path::PathBuf>,
    native: Option<u8>,
    world: Option<&str>,
    character: &str,
) -> PlayerTrade {
    let defaults = Options {
        player_trade: native_trade_default(native),
        ..Options::default()
    };
    let profile = world.map(|world| CharacterProfile {
        world: world.to_owned(),
        character: character.to_owned(),
    });
    OptionsState::new(&defaults)
        .saved_options(directory, profile.as_ref())
        .player_trade
}

/// An Options window checkbox: a click turns its option the other way.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OptionCheckbox(pub(crate) Toggle);

/// A server-owned corpse auto-consent checkbox.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AutoConsent(pub(crate) eq_client_core::corpses::ConsentAudience);

impl AutoConsent {
    pub(crate) fn checked(self, world: &eq_client_core::world::ClientWorld) -> Option<bool> {
        world
            .requested_auto_consent(self.0)
            .or_else(|| world.corpse_auto_consent(self.0))
    }
}

/// Sends a corpse auto-consent preference through the current visit.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn corpse_auto_consent(
    clicks: crate::clicks::Clicks<AutoConsent>,
    online: Res<crate::online::OnlineState>,
    outbox: ResMut<crate::outbox::Outbox>,
) {
    let world = online.world();
    for &control in clicks.iter() {
        if !crate::outbox::Needs::AutoConsent(control.0).offered(world) {
            continue;
        }
        if let Some(before) = control.checked(world) {
            let _ = outbox.post(world, |stamp| {
                eq_client_core::ClientCommand::Corpse(stamp.on(CorpseCommand::SetAutoConsent {
                    audience: control.0,
                    enabled: !before,
                }))
            });
        }
    }
}

/// A Filters page button: a click steps its kind to the next mode the
/// generation's packet takes for it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FilterButton(pub(crate) eq_client_core::filters::FilterCategory);

/// A Filters page label: it says its kind's mode.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FilterValue(pub(crate) eq_client_core::filters::FilterCategory);

/// The Filters page's note: it says when a change reaches this server.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FilterNote;

/// The Filters page's note, for a session that reads a change at once
/// (`ServerFiltersAtOnce` offered) or one that reads it only at zone-in.
pub(crate) const fn filter_note(at_once: bool) -> &'static str {
    if at_once {
        "A change is sent to this server at once."
    } else {
        "A change reaches this server at the next zone."
    }
}

/// Steps a kind's server filter when its Filters page button is clicked.
/// The session hears the change from [`tell_session`].
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn step_filters(
    clicks: crate::clicks::Clicks<FilterButton>,
    online: Res<crate::online::OnlineState>,
    mut state: ResMut<OptionsState>,
) {
    let dialect = online.world().generation();
    for FilterButton(category) in clicks.iter() {
        if let Some(next) = state.options.chat_filters.next(*category, dialect) {
            state.options.chat_filters.set(*category, next);
        }
    }
}

/// Says each kind's mode on the Filters page, and hides the rows of kinds
/// the playing generation's packet has no word for.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn show_filters(
    online: Res<crate::online::OnlineState>,
    state: Res<OptionsState>,
    mut buttons: Query<(&FilterButton, &mut Visibility)>,
    mut labels: Query<(&FilterValue, &mut Text)>,
    mut notes: Query<&mut Text, (With<FilterNote>, Without<FilterValue>)>,
) {
    let note = filter_note(
        online
            .world()
            .can(eq_client_core::Capability::ServerFiltersAtOnce),
    );
    for mut text in &mut notes {
        if text.0 != note {
            note.clone_into(&mut text.0);
        }
    }
    let dialect = online.world().generation();
    let taken =
        |category: eq_client_core::filters::FilterCategory| !category.modes(dialect).is_empty();
    for (FilterButton(category), mut visibility) in &mut buttons {
        let wanted = if taken(*category) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != wanted {
            *visibility = wanted;
        }
    }
    for (FilterValue(category), mut text) in &mut labels {
        let words = if taken(*category) {
            eq_client_core::chat_filters::mode_words(state.options.chat_filters.get(*category))
        } else {
            ""
        };
        if text.0 != words {
            words.clone_into(&mut text.0);
        }
    }
}

/// Checkbox clicks and bound shortcuts change the same character option.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn toggle(
    clicks: crate::clicks::Clicks<OptionCheckbox>,
    keys: crate::keys::Keys,
    online: Res<crate::online::OnlineState>,
    mut state: ResMut<OptionsState>,
) {
    let mut flip = |toggle| {
        if let Toggle::Qol(fix) = toggle
            && state.forced_qol.contains(&fix)
        {
            return;
        }
        if crate::outbox::Needs::of(toggle).is_none_or(|needs| needs.offered(online.world())) {
            let on = state.on(toggle);
            state.options.set(toggle, !on);
        }
    };
    for OptionCheckbox(toggle) in clicks.iter() {
        flip(*toggle);
    }
    if keys.input.get_just_pressed().next().is_some() {
        for fix in eq_client_core::qol::Fix::settings() {
            if keys.pressed(crate::keys::Act::ToggleQol(fix)) {
                flip(Toggle::Qol(fix));
            }
        }
    }
}

/// Loads the options of whoever is playing, and saves a change to their file.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn persist(
    settings: Res<crate::ViewerSettings>,
    profile: Res<crate::profile_files::Profile>,
    mut state: ResMut<OptionsState>,
    real: crate::real_clock::RealClock,
) {
    let changed = state.is_changed();
    state.bypass_change_detection().store.retry(real.now());
    if state.store.loaded && !profile.is_changed() {
        if changed {
            save(state.bypass_change_detection(), real.now());
        }
        return;
    }
    if state.store.loaded {
        save(&mut state, real.now());
    } else {
        state.store.open(settings.0.settings_directory.as_ref());
    }
    let state = &mut *state;
    state.store.profile = profile.key();
    // A character with no options of their own starts from the shared file.
    let text = state
        .store
        .read(&file_name(state.store.profile.as_ref()))
        .or_else(|| state.store.read(SHARED))
        .unwrap_or_default();
    let saved = Options::read(&text, state.defaults);
    state.forced_base = saved.qol;
    state.options = state.with_forced(saved);
    state.track_filter = state.options.track_filter;
    let text = state.persisted_options().text();
    state.store.loaded_text(text);
}

/// Writes the options to the profile's file when they changed since last time.
fn save(state: &mut OptionsState, now: Instant) {
    let name = file_name(state.store.profile.as_ref());
    let text = state.persisted_options().text();
    state.store.save(name, text, now);
}

/// The shared file, or the profile's own.
fn file_name(profile: Option<&CharacterProfile>) -> String {
    crate::profile_files::name("options", SHARED, profile)
}

/// Tells each admission what the session may eat and drink on its own, and
/// tells it again when the player changes that.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn tell_session(
    online: Res<crate::online::OnlineState>,
    outbox: ResMut<crate::outbox::Outbox>,
    mut state: ResMut<OptionsState>,
) {
    let Some(session_id) = outbox.peek(online.world()).map(|stamp| stamp.session_id) else {
        return;
    };
    tell_helm(&online, &outbox, &mut state, session_id);
    let trade = state.options.player_trade;
    if state.told_trade != Some((session_id, trade))
        && crate::outbox::offered(online.world(), eq_client_core::Capability::Giving)
        && outbox.tell(
            online.world(),
            eq_client_core::ClientCommand::Trade(
                Stamp::now(session_id).on(TradeCommand::SetPolicy { policy: trade }),
            ),
        )
    {
        state.bypass_change_detection().told_trade = Some((session_id, trade));
    }
    tell_filters(&online, &outbox, &mut state, session_id);
    if !crate::outbox::offered(online.world(), eq_client_core::Capability::Meals) {
        return;
    }
    let auto_eat = state.options.auto_eat();
    if state.told == Some((session_id, auto_eat)) {
        return;
    }
    let command = eq_client_core::ClientCommand::Food(
        Stamp::now(session_id).on(FoodCommand::AutoEat { auto_eat }),
    );
    if outbox.tell(online.world(), command) {
        state.told = Some((session_id, auto_eat));
    }
}

/// Tells the session each change of Show My Helm while the player is in a
/// zone, where it sends the option on (the Titanium program sends it on
/// every change, sitting 8f). An admission starts from the option as it
/// is, as the server keeps it in the profile; a session that doesn't send
/// it changes only how the player sees themselves.
fn tell_helm(
    online: &crate::online::OnlineState,
    outbox: &crate::outbox::Outbox,
    state: &mut ResMut<OptionsState>,
    session_id: u64,
) {
    let show = state.on(Toggle::ShowHelm);
    let told = match state.helm {
        Some((seen, before)) if seen == session_id && before != show => {
            !crate::outbox::offered(online.world(), eq_client_core::Capability::ShowingHelm)
                || outbox.tell(
                    online.world(),
                    eq_client_core::ClientCommand::Setting(
                        Stamp::now(session_id).on(SettingCommand::ShowHelm { show }),
                    ),
                )
        }
        Some((seen, _)) if seen == session_id => false,
        _ => true,
    };
    if told {
        state.bypass_change_detection().helm = Some((session_id, show));
    }
}

/// Tells the session the character's server filters when they differ from
/// the set it keeps: at an admission whose set is not the character's (one
/// entered without the character list's choice), and on each change. The
/// session keeps the set across zones and sends it at once only where the
/// server type reads a change mid-zone; elsewhere the next zone-in carries
/// it (recording checklist 6.494c and e).
fn tell_filters(
    online: &crate::online::OnlineState,
    outbox: &crate::outbox::Outbox,
    state: &mut ResMut<OptionsState>,
    session_id: u64,
) {
    let wanted = state
        .options
        .chat_filters
        .for_session(online.world().generation());
    // A zone crossing keeps the set the session already had.
    let held = match &state.filters {
        Some((_, held)) => held.clone(),
        None => state.chosen.clone().unwrap_or_default(),
    };
    let told = held == wanted
        || outbox.tell(
            online.world(),
            eq_client_core::ClientCommand::Setting(Stamp::now(session_id).on(
                SettingCommand::ServerFilters {
                    filters: wanted.clone(),
                },
            )),
        );
    let known = if told { wanted } else { held };
    if state.filters.as_ref() != Some(&(session_id, known.clone())) {
        state.bypass_change_detection().filters = Some((session_id, known));
    }
}

/// A skin's checkbox for an option: a click turns it the other way, and it
/// is greyed where the session does not offer what it is for.
pub(crate) fn skin_checkbox(toggle: Toggle) -> crate::skinned::Bound {
    let bound = crate::skinned::Bound::carries(OptionCheckbox(toggle));
    match crate::outbox::Needs::of(toggle) {
        Some(needs) => bound.and(needs),
        None => bound,
    }
}

#[cfg(test)]
mod tests;
