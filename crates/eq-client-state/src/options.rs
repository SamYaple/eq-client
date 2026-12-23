//! The player's options: loaded for whoever is playing, saved as they
//! change, and told to the session where it acts on them.
use crate::{
    profile_files::{CharacterProfile, FileKind, Found, Store},
    told::Told,
};
use bevy::prelude::*;
use eq_client_core::food::FoodCommand;
use eq_client_core::options::{Options, Toggle};
use eq_client_core::settings::SettingCommand;
use eq_client_core::{exchange::PlayerTrade, food::AutoEat};
use eq_client_core::{exchange::TradeCommand, stamp::Stamp};

/// The options' files. A character with none starts from the shared one.
pub const FILES: FileKind = FileKind::new("options")
    .sanitized()
    .shared("options.txt")
    .versioned(eq_client_core::options::HEADER);

/// The options in effect, and where they are kept.
#[derive(Resource)]
pub struct OptionsState {
    /// The options in effect.
    pub options: Options,
    /// What a character with no options of their own starts with.
    defaults: Options,
    store: Store,
    /// What the session was told it may eat and drink on its own.
    auto_eat: Told<AutoEat>,
    /// Show My Helm, as the session last knew it.
    helm: Told<bool>,
    /// The trade policy the session was told.
    trade: Told<PlayerTrade>,
    /// The server filters the session keeps, as far as this client told it;
    /// none once a character list is back.
    filters: Told<eq_client_core::filters::ServerFilters>,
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
            auto_eat: Told::default(),
            helm: Told::default(),
            trade: Told::default(),
            filters: Told::default(),
            chosen: None,
            track_filter: defaults.track_filter,
            forced_qol: Vec::new(),
            forced_base: defaults.qol,
        }
    }

    /// These options, whose files are in the settings `directory`, where the
    /// user has one. [`Self::of`] reads a character's file there before any
    /// options load: a session the launch began can admit the character
    /// before the first frame.
    #[must_use]
    pub fn kept_in(mut self, directory: Option<&std::path::Path>) -> Self {
        self.store.directory = directory.map(std::path::Path::to_path_buf);
        self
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
        persisted(self.options, &self.forced_qol, &self.forced_base)
    }

    /// For a test: the options in effect are `profile`'s, as after their
    /// load.
    #[cfg(any(test, feature = "testing"))]
    pub fn following(&mut self, profile: Option<CharacterProfile>) {
        self.store.loaded = true;
        self.store.profile = profile;
    }

    /// For a test: the automatic eating the session was last told.
    #[cfg(any(test, feature = "testing"))]
    pub fn told_auto_eat(&self) -> Option<AutoEat> {
        self.auto_eat.last().copied()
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
    /// is built for it then asks here, as the character list does for a
    /// character who does not play yet.
    pub fn of(&self, profile: Option<&CharacterProfile>) -> Options {
        if self.store.loaded && self.store.profile.as_ref() == profile {
            return self.options;
        }
        let (options, _) = start_from(self.store.peek(&FILES, profile), &self.defaults);
        self.with_forced(options)
    }

    /// Notes the server filters given at the character list for the
    /// character entering, or none where none were given: the session then
    /// keeps its configured set.
    pub fn choose_filters(&mut self, chosen: Option<eq_client_core::filters::ServerFilters>) {
        self.filters = Told::default();
        self.chosen = chosen;
    }
}

/// The options a character starts from, and the lines of their file it does
/// not know. A character with no file of their own takes over the shared
/// one's, but none of its Dangerous choices nor a line that could be one.
fn start_from(found: Found, defaults: &Options) -> (Options, Vec<String>) {
    let shared = matches!(found, Found::Shared(_));
    let (mut options, mut unknown) =
        Options::read_keeping(&found.text().unwrap_or_default(), *defaults);
    if shared {
        options.qol = options.qol.without_dangerous();
        unknown.clear();
    }
    (options, unknown)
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
        .kept_in(directory.map(std::path::PathBuf::as_path))
        .of(profile.as_ref())
        .player_trade
}

/// First-run sizing (labelled departure `initial-interface-scale`). Bevy's
/// logical window size already accounts for desktop scaling. Enlarge by
/// whole slider stops only while a 1280 by 960 canvas still fits.
fn initial_interface_scale(window: &Window) -> u16 {
    let available = window.size();
    (105..=200)
        .step_by(5)
        .rfind(|&percent| {
            let needed = Vec2::new(1280.0, 960.0) * (f32::from(percent) / 100.0);
            available.is_finite() && available.cmpge(needed).all()
        })
        .unwrap_or(100)
}

/// Loads the options of whoever is playing, and saves a change to their file.
pub fn persist(
    settings: Res<crate::ViewerSettings>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    profile: Res<crate::profile_files::Profile>,
    mut state: ResMut<OptionsState>,
    real: crate::real_clock::RealClock,
) {
    let changed = state.is_changed();
    let OptionsState {
        options,
        store,
        forced_qol,
        forced_base,
        ..
    } = state.bypass_change_detection();
    let found = store.follow(
        &FILES,
        (settings.0.settings_directory.as_ref(), profile.key_ref()),
        real.now(),
        changed,
        || Some(persisted(*options, forced_qol, forced_base).text()),
    );
    let Some(found) = found else {
        return;
    };
    let state = &mut *state;
    let missing = found == Found::Missing;
    let (mut saved, unknown) = start_from(found, &state.defaults);
    if missing
        && saved.ui_scale == 100
        && let Ok(window) = windows.single()
    {
        saved.ui_scale = initial_interface_scale(window);
    }
    state.forced_base = saved.qol;
    state.options = state.with_forced(saved);
    state.track_filter = state.options.track_filter;
    let text = state.persisted_options().text();
    state.store.loaded_text(text);
    state.store.keep_lines(unknown);
}

/// `options` as the player saved them, beneath this run's forced settings.
fn persisted(
    mut options: Options,
    forced: &[eq_client_core::qol::Fix],
    base: &eq_client_core::qol::Settings,
) -> Options {
    for fix in forced {
        options.qol.set(*fix, base.on(*fix));
    }
    options
}

/// Tells each admission the choices the session acts on: what it may eat and
/// drink on its own, the trade policy, Show My Helm and the server filters.
/// Each is told again when the player changes it.
pub fn tell_admission(
    world: &eq_client_core::world::ClientWorld,
    outbox: &crate::outbox::Outbox,
    state: &mut ResMut<OptionsState>,
) {
    let Some(session_id) = outbox.peek(world).map(|stamp| stamp.session_id) else {
        return;
    };
    // What the session was told is no change of the options to save.
    let state = state.bypass_change_detection();
    tell_helm(world, outbox, state, session_id);
    if crate::outbox::offered(world, eq_client_core::Capability::Giving) {
        let policy = state.options.player_trade;
        state.trade.tell(session_id, &policy, || {
            outbox.tell(
                world,
                eq_client_core::ClientCommand::Trade(
                    Stamp::now(session_id).on(TradeCommand::SetPolicy { policy }),
                ),
            )
        });
    }
    tell_filters(world, outbox, state, session_id);
    if crate::outbox::offered(world, eq_client_core::Capability::Meals) {
        let auto_eat = state.options.auto_eat();
        state.auto_eat.tell(session_id, &auto_eat, || {
            outbox.tell(
                world,
                eq_client_core::ClientCommand::Food(
                    Stamp::now(session_id).on(FoodCommand::AutoEat { auto_eat }),
                ),
            )
        });
    }
}

/// Tells the session each change of Show My Helm while the player is in a
/// zone, where it sends the option on (the Titanium program sends it on
/// every change, sitting 8f). There the server keeps the choice, and the
/// option follows it at each admission, as the program's does: it takes the
/// choice from the profile and its own spawn, and sends nothing at zone-in
/// (program read of 0x53b846 and 0x4816d7). A session that doesn't send it
/// changes only how the player sees themselves.
fn tell_helm(
    world: &eq_client_core::world::ClientWorld,
    outbox: &crate::outbox::Outbox,
    state: &mut OptionsState,
    session_id: u64,
) {
    if !state.helm.told(session_id) {
        if let Some(player) = world.player()
            && world.can(eq_client_core::Capability::ShowingHelm)
        {
            let kept = player.appearance.show_helm;
            state.options.set(Toggle::ShowHelm, kept);
        }
        let show = state.on(Toggle::ShowHelm);
        state.helm.starts_with(session_id, show);
    }
    let show = state.on(Toggle::ShowHelm);
    state.helm.tell(session_id, &show, || {
        !crate::outbox::offered(world, eq_client_core::Capability::ShowingHelm)
            || outbox.tell(
                world,
                eq_client_core::ClientCommand::Setting(
                    Stamp::now(session_id).on(SettingCommand::ShowHelm { show }),
                ),
            )
    });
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
    state: &mut OptionsState,
    session_id: u64,
) {
    if !state.filters.told(session_id) {
        // A zone crossing keeps the set the session already had.
        let kept = state.filters.last().cloned();
        let kept = kept.unwrap_or_else(|| state.chosen.clone().unwrap_or_default());
        state.filters.starts_with(session_id, kept);
    }
    let wanted = state.options.chat_filters.for_session(world.generation());
    state.filters.tell(session_id, &wanted, || {
        outbox.tell(
            world,
            eq_client_core::ClientCommand::Setting(Stamp::now(session_id).on(
                SettingCommand::ServerFilters {
                    filters: wanted.clone(),
                },
            )),
        )
    });
}
