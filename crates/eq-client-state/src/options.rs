//! The player's options: loaded for whoever is playing, saved as they
//! change, and told to the session where it acts on them.
use crate::profile_files::{CharacterProfile, Store};
use bevy::prelude::*;
use eq_client_core::food::FoodCommand;
use eq_client_core::options::{Options, Toggle};
use eq_client_core::settings::SettingCommand;
use eq_client_core::{exchange::PlayerTrade, food::AutoEat};
use eq_client_core::{exchange::TradeCommand, stamp::Stamp};
use std::time::Instant;

/// The file a character with none of their own starts from.
pub const SHARED: &str = "options.txt";

/// The options in effect, and where they are kept.
#[derive(Resource)]
pub struct OptionsState {
    /// The options in effect.
    pub options: Options,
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
    pub track_filter: eq_client_core::track_options::TrackFilter,
    /// Quality-of-life settings this run keeps on for every character,
    /// whatever their saved choice (`--force-qol`, for test runs).
    forced_qol: Vec<eq_client_core::qol::Fix>,
    /// Saved choices beneath this run's overrides, for the current profile.
    forced_base: eq_client_core::qol::Settings,
}

impl AsMut<crate::profile_files::Store> for OptionsState {
    fn as_mut(&mut self) -> &mut crate::profile_files::Store {
        &mut self.store
    }
}

impl Default for OptionsState {
    fn default() -> Self {
        Self::new(&Options::default())
    }
}

impl OptionsState {
    /// Options that start from these defaults until a character's own load.
    pub fn new(defaults: &Options) -> Self {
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
    #[must_use]
    pub fn forcing(mut self, fixes: &[eq_client_core::qol::Fix]) -> Self {
        let unforced = self.persisted_options();
        self.forced_qol = fixes.to_vec();
        self.forced_base = unforced.qol;
        self.options = self.with_forced(unforced);
        self
    }

    /// Options read from a character's saved `text` over the defaults, with
    /// the run's forced settings on.
    /// The options `text` gives, over the defaults, with forced fixes on.
    pub fn read(&self, text: &str) -> Options {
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
    #[cfg(any(test, feature = "testing"))]
    pub fn following(&mut self, profile: Option<CharacterProfile>) {
        self.store.loaded = true;
        self.store.profile = profile;
    }

    /// For a test: the automatic eating last told to an admission.
    #[cfg(any(test, feature = "testing"))]
    pub const fn told(&self) -> Option<(u64, AutoEat)> {
        self.told
    }

    /// Whether `fix` is kept on for every character, whatever their saved
    /// choice.
    pub fn forced(&self, fix: eq_client_core::qol::Fix) -> bool {
        self.forced_qol.contains(&fix)
    }

    /// Whether the toggle is on.
    pub const fn on(&self, toggle: Toggle) -> bool {
        self.options.get(toggle)
    }

    /// The options `profile` plays with: those in effect where they are
    /// already that character's, else what [`persist`] will load for them
    /// (their own file, else the shared one, over the defaults). An
    /// admission is read before the options follow it in the frame, so what
    /// is built for it then asks here.
    pub fn of(&self, profile: Option<&CharacterProfile>) -> Options {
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
    pub fn choose_filters(&mut self, chosen: Option<eq_client_core::filters::ServerFilters>) {
        self.filters = None;
        self.chosen = chosen;
    }

    /// A character's saved server filters for the generation, read from
    /// their options file, or the shared one where they have none, before
    /// they play: what the character list gives the session for them.
    pub fn saved_options(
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

/// The incoming trade policy the official client's saved setting means.
pub const fn native_trade_default(saved: Option<u8>) -> PlayerTrade {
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

/// Loads the options of whoever is playing, and saves a change to their file.
pub fn persist(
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
pub fn file_name(profile: Option<&CharacterProfile>) -> String {
    crate::profile_files::name("options", SHARED, profile)
}

/// Tells each admission what the session may eat and drink on its own, and
/// tells it again when the player changes that.
pub fn tell_admission(
    world: &eq_client_core::world::ClientWorld,
    outbox: &crate::outbox::Outbox,
    state: &mut ResMut<OptionsState>,
) {
    let Some(session_id) = outbox.peek(world).map(|stamp| stamp.session_id) else {
        return;
    };
    tell_helm(world, outbox, state, session_id);
    let trade = state.options.player_trade;
    if state.told_trade != Some((session_id, trade))
        && crate::outbox::offered(world, eq_client_core::Capability::Giving)
        && outbox.tell(
            world,
            eq_client_core::ClientCommand::Trade(
                Stamp::now(session_id).on(TradeCommand::SetPolicy { policy: trade }),
            ),
        )
    {
        state.bypass_change_detection().told_trade = Some((session_id, trade));
    }
    tell_filters(world, outbox, state, session_id);
    if !crate::outbox::offered(world, eq_client_core::Capability::Meals) {
        return;
    }
    let auto_eat = state.options.auto_eat();
    if state.told == Some((session_id, auto_eat)) {
        return;
    }
    let command = eq_client_core::ClientCommand::Food(
        Stamp::now(session_id).on(FoodCommand::AutoEat { auto_eat }),
    );
    if outbox.tell(world, command) {
        state.told = Some((session_id, auto_eat));
    }
}

/// Tells the session each change of Show My Helm while the player is in a
/// zone, where it sends the option on (the Titanium program sends it on
/// every change, sitting 8f). An admission starts from the option as it
/// is, as the server keeps it in the profile; a session that doesn't send
/// it changes only how the player sees themselves.
fn tell_helm(
    world: &eq_client_core::world::ClientWorld,
    outbox: &crate::outbox::Outbox,
    state: &mut ResMut<OptionsState>,
    session_id: u64,
) {
    let show = state.on(Toggle::ShowHelm);
    let told = match state.helm {
        Some((seen, before)) if seen == session_id && before != show => {
            !crate::outbox::offered(world, eq_client_core::Capability::ShowingHelm)
                || outbox.tell(
                    world,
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
    world: &eq_client_core::world::ClientWorld,
    outbox: &crate::outbox::Outbox,
    state: &mut ResMut<OptionsState>,
    session_id: u64,
) {
    let wanted = state.options.chat_filters.for_session(world.generation());
    // A zone crossing keeps the set the session already had.
    let held = match &state.filters {
        Some((_, held)) => held.clone(),
        None => state.chosen.clone().unwrap_or_default(),
    };
    let told = held == wanted
        || outbox.tell(
            world,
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
