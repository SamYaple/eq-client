#![doc = "Bevy presentation, gameplay input and UI for the native EQ client and offline previews."]
#![allow(
    clippy::needless_pass_by_value,
    reason = "Bevy systems take their parameters by value; one crate-wide allowance replaces one per system"
)]

use std::path::{Path, PathBuf};
use theme::Size;

mod camera;
mod carriers;
mod cast_loot;
mod gpu_assets;
#[cfg(test)]
mod object_material_tests;
mod scene_collision;
mod spell_provider;
mod static_batch;
mod systems;

use camera::{
    OrbitCamera, behind, camera_relative_direction, orbit_camera, spawn_camera, start_behind,
};
use gpu_assets::{create_material, create_render_primitives, create_texture_images};
use motion::PlayerBody;
pub use scene_collision::{
    SpotVerdict, check_select_spot, propose_select_spot, select_spot_main_island, select_spot_mesh,
    zone_collision,
};
use scene_collision::{TerrainSurface, collision_triangles, collision_world, object_transform};
pub use spell_provider::SightProvider;
pub(crate) use systems::{Slot, Stage};
use systems::{features, init_presentation, install_overlays, scene, schedule};

#[cfg(test)]
use bevy::input::mouse::MouseMotion;
#[cfg(test)]
use camera::{CHASE_PITCH, HEAD_LINE, eased_distance, orbit_transform, unobstructed_orbit};
#[cfg(test)]
use gpu_assets::{bevy_texture_coordinates, create_image, generate_mip_chain};
#[cfg(test)]
use scene_collision::{ZoneLiquids, build_collision, triangle_height_at};

mod abilities;
mod alarm;
mod arrival;
mod asset_loads;
mod attention;
mod background;
mod bazaar;
pub mod bench;
mod book_delete;
mod breath;
mod buffs;
mod character;
mod character_create;
mod character_delete;
mod character_select;
mod chat;
mod chat_channels;
mod clicks;
mod coins;
mod combat;
mod combat_abilities;
mod combat_text;
mod commands;
mod compass;
mod confirm;
mod contacts;
mod corpses;
mod creation_preview;
mod daylight;
mod device_pixels;
mod dialogs;
mod disciplines;
mod display_options;
mod display_report;
mod doors;
mod duel;
mod emotes;
mod entities;
mod escape;
mod exit_log;
mod face_pick;
mod fastdrop;
mod file_window;
pub mod find_path;
mod frame_limit;
mod generations;
mod give;
mod ground;
mod group;
mod guild;
mod hud;
mod interact;
mod inventory;
mod invisibility;
mod item_models;
mod items;
mod key_commands;
mod key_lines;
mod keys;
mod languages;
mod lighting;
mod list_cells;
mod loading;
mod local_settings;
mod login;
mod logs;
mod map;
mod marquee;
mod motd;
mod motion;
mod mouse;
mod music_player;
mod names;
mod navigation;
mod navmesh_prebuild;
mod net_stats;
mod notices;
mod online;
mod options;
mod output_file;
mod player_notes;
mod purchases;
mod real_clock;
mod tips;
pub use options::initial_player_trade;
mod button_trace;
mod help;
mod outbox;
mod outfit;
mod paperdoll;
mod pet;
mod piloting;
mod poison_wait;
mod posture;
mod preview;
#[cfg(test)]
mod probes;
mod profile_files;
mod projectiles;
mod raid;
mod reading;
mod report_windows;
mod reports;
mod resources;
mod resurrection;
mod rich_light;
mod sacrifice;
mod safe_lock;
mod screenshot_key;
pub mod script;
mod script_workbench;
mod select_preview;
mod sharing;
mod sheets;
mod shield;
mod skills;
mod skin;
mod skinned;
mod slash;
mod socials;
mod sounds;
mod speed;
mod spell_effects;
mod spell_icons;
mod spell_info;
mod spellbook;
mod story;
mod surname;
mod target;
mod targeted;
mod theme;
mod tooltip;
mod tracking;
mod trade;
mod tradeskills;
mod training;
mod translocate;
mod unconscious;
mod underwater;
mod view_words;
mod viewport;
mod water;
mod weather;
mod whereabouts;
mod who;
mod window_mode;
mod window_size;
mod window_title;
mod windows;
mod zone;
mod zone_audio;
mod zone_light;
mod zone_navmesh;

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Captured, Screenshot, save_to_disk};
use eq_client_assets::characters::CharacterAsset;
use eq_client_assets::{MaterialMode, ZoneAsset};
use eq_client_core::{WorldPosition, render_position, world_position};

/// The projection used by the top-down camera.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ProjectionStyle {
    /// A RuneScape-like perspective view.
    #[default]
    Perspective,
    /// A fixed-scale Diablo-like view.
    Orthographic,
}

/// Explicit one-shot validation using the normal typed command path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ValidationAction {
    /// Select the nearest visible rendered player.
    TargetNearestPlayer,
    /// Inspect the first genuine item link received in chat.
    InspectFirstItem,
}

pub use login::{Availability, Connection, LoginServer, Logins, Session, Worker};
pub use preview::{Preview, SelectionCapture, SelectionPreview};

/// Where the viewer's world comes from.
pub enum Source {
    /// Servers: the login screen and the sessions it starts, beginning with
    /// the session the launch began, if any.
    Online {
        /// The login servers the login screen offers, and how to log in.
        logins: Box<dyn Logins>,
        /// The session the launch began, which skips the login screen.
        session: Option<Session>,
    },
    /// No server. The offline preview, if it shows anything, stands in for one.
    Offline(Preview),
}

/// Settings for a viewer window.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools)] // Independent display switches.
pub struct ViewerConfig {
    /// Application-supplied compile-time provenance for the startup log.
    pub build_identity: Option<&'static str>,
    /// Permit explicitly labeled pre-SoF resource estimates for the Titanium session.
    pub estimate_titanium_resources: bool,
    /// Initial camera projection.
    pub projection: ProjectionStyle,
    /// Optional PNG destination captured after the scene has settled.
    pub screenshot: Option<PathBuf>,
    /// Seconds to wait after the scene is ready before capturing.
    pub screenshot_after: Option<f32>,
    /// Optional initial position in EQ world coordinates.
    pub start_position: Option<WorldPosition>,
    /// Whether the start position's height was given; the viewer then stands
    /// on the floor below it rather than on the highest surface.
    pub start_height_known: bool,
    /// Optional initial camera distance from the character.
    pub camera_distance: Option<f32>,
    /// Whether to omit placed static objects for terrain inspection.
    pub terrain_only: bool,
    /// User-owned installation used to load server-selected zones and models.
    pub eq_directory: Option<PathBuf>,
    /// Which official client that installation holds, which decides how its
    /// own settings files are read.
    pub installed_client: eq_client_assets::ui::InstalledClient,
    /// How far spawns are drawn at most, in EQ units, where nearer than the
    /// scene's far plane; None draws them to the far plane.
    pub entity_distance: Option<f32>,
    /// Optional read-only live validation action.
    pub validation: Option<ValidationAction>,
    /// Optional attended key script driven through the normal input paths.
    pub script: Option<script::Program>,
    /// Open the script workbench at launch without starting a scenario.
    pub script_editor: bool,
    /// The script source's path, also offered in the workbench.
    pub script_path: Option<PathBuf>,
    /// Script file and byte offset to keep reading appended steps from.
    pub script_follow: Option<(PathBuf, usize)>,
    /// Explicit input ownership for CLI scripts and later opt-in recovery runs.
    /// Background mode requests an initially non-activating window.
    pub script_input_mode: script::InputMode,
    /// Ask for a window that does not take focus as it opens
    /// (`--script-background`).
    pub script_start_unfocused: bool,
    /// How long the player lets each script run go (`--script-run-length`);
    /// the workbench's selector starts from it.
    pub script_run_length: script::RunLength,
    /// Opt-in local script request/status bridge and Runbook checklist.
    /// The path must be a new directory.
    pub script_control: Option<PathBuf>,
    /// Leave the script pointer's arrow undrawn while a script runs; it is
    /// drawn by default, so a recording shows where each click lands.
    pub hide_script_pointer: bool,
    /// The network session refuses servers outside this machine's network (a local
    /// `EQEmu` test server), so scripts may send `gm` steps and run unwatched.
    pub local_session: bool,
    /// UI skin to use instead of the one the character chose in the official client.
    pub ui_skin: Option<String>,
    /// Measure frame times over a fixed offline scene and end
    /// (`--bench`); None runs the viewer as usual.
    pub bench: Option<bench::BenchConfig>,
    /// What a character with no options of their own starts with, the
    /// frame rate cap among them.
    pub option_defaults: eq_client_core::options::Options,
    /// Quality-of-life settings kept on for every character this run,
    /// whatever their saved choice (test runs).
    pub forced_qol: Vec<eq_client_core::qol::Fix>,
    /// The frame rate cap the command line sets, which wins over
    /// `eqclient.ini`'s for a character with no choice of their own.
    pub max_fps: Option<u16>,
    /// Where this client keeps its own settings; None keeps nothing between runs.
    pub settings_directory: Option<PathBuf>,
    /// Optional top-left window corner in physical desktop pixels.
    pub window_position: Option<(i32, i32)>,
    /// Optional desktop window title template.
    pub window_title: Option<String>,
    /// Optional size of the window's drawing area in physical pixels.
    pub window_size: Option<(u32, u32)>,
    /// Add the developer's readings to the status box: the zone's short
    /// name, coordinates, the movement mode with its keys, and the count of
    /// nearby entities.
    pub debug_overlay: bool,
    /// Read or build each zone's navigation mesh at entry, for script walks
    /// and probes. The launcher turns it on unless `--no-navmesh` is given;
    /// walks fall back to grid search, with a warning, without a ready mesh.
    pub navmesh: bool,
    /// Where the window keeps what it knows of the display and adapter,
    /// for the sessions' machine report.
    pub display: eq_client_core::machine::DisplaySnapshot,
    /// The sound font the zones' music plays on; None leaves music silent.
    /// The program's own instruments are not used (a stated departure,
    /// item 6.503).
    pub music_soundfont: Option<PathBuf>,
    /// Whether the installation holds a `nosound.txt`, which turns the
    /// official client's sound off (read R49-7 c). Set at start; this client
    /// then plays no sound, emitter or music either [I: that it silences
    /// music too].
    pub no_sound: bool,
}

/// Whether an installation's folder holds `nosound.txt`, by any case.
fn holds_no_sound(directory: Option<&Path>) -> bool {
    directory.is_some_and(|directory| {
        std::fs::read_dir(directory).is_ok_and(|entries| {
            entries.filter_map(Result::ok).any(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.eq_ignore_ascii_case("nosound.txt"))
            })
        })
    })
}

#[cfg(test)]
mod no_sound_tests {
    #[test]
    fn a_nosound_file_by_any_case_turns_sound_off() {
        let directory = std::env::temp_dir().join(format!("no-sound-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        assert!(!super::holds_no_sound(Some(&directory)));
        assert!(!super::holds_no_sound(None));
        std::fs::write(directory.join("NoSound.TXT"), "").unwrap();
        assert!(super::holds_no_sound(Some(&directory)));
        std::fs::remove_dir_all(&directory).unwrap();
    }
}

impl ViewerConfig {
    /// The installed official client's own settings, read by the rules of its
    /// generation; None without an installation.
    fn official_settings(&self) -> Option<Box<dyn eq_client_assets::ui::OfficialSettings + '_>> {
        self.eq_directory
            .as_deref()
            .map(|directory| self.installed_client.settings(directory))
    }
}

#[derive(Resource)]
struct PendingZone {
    zone: Option<ZoneAsset>,
    character: Option<CharacterAsset>,
}

#[derive(Resource, Default)]
struct ViewerSettings(ViewerConfig);

#[derive(Resource)]
struct CaptureRequest {
    path: PathBuf,
    settle_timer: Timer,
}

#[derive(Resource)]
struct SceneInfo {
    zone_name: String,
}

#[derive(Resource)]
struct Collision(Option<eq_client_core::movement::CollisionWorld>);

#[derive(Component)]
struct Player;

#[derive(Component)]
struct SceneEntity;

#[derive(Component)]
struct HudText;

/// Seeds `option_defaults` from the official client's own settings, for characters
/// with no choice of their own here; the client's defaults stay where it
/// says nothing.
fn seed_official_options(
    config: &ViewerConfig,
    option_defaults: &mut eq_client_core::options::Options,
) {
    if let Some(settings) = config.official_settings() {
        use eq_client_core::options::Toggle;
        let official = settings.options();
        for (toggle, setting) in [
            (Toggle::Log, official.log),
            (Toggle::AutoStand, official.allow_auto_stand),
            (Toggle::AutoDuck, official.allow_auto_duck),
            (Toggle::Sound, official.sound),
            (Toggle::EnvironmentSounds, official.env_sounds),
            (Toggle::CombatMusic, official.combat_music),
            (Toggle::InspectOthers, official.inspect_others),
            (Toggle::ShowAlarmWindow, official.show_alarm_window),
            (Toggle::ShowTipOfTheDay, official.show_tip_of_the_day),
            (Toggle::ReceiveGuildInvites, official.guild_invites),
            (Toggle::JoinGeneralChannels, official.autojoin_help),
            // A music volume of 0 is silent; another value leaves music on,
            // its scale unread [I].
            (
                Toggle::Music,
                official.music.filter(|volume| *volume == 0).map(|_| false),
            ),
            (Toggle::SpellEffects, official.spell_effects),
            (Toggle::PcNames, official.pc_names),
            (Toggle::NpcNames, official.npc_names),
            (Toggle::LookSpring, official.look_spring),
            (Toggle::RightHandedMouse, official.mouse_right_handed),
        ] {
            if let Some(on) = setting {
                option_defaults.set(toggle, on);
            }
        }
        option_defaults.player_trade = options::native_trade_default(official.player_trade);
        // Only a race and gender the file names is seeded; one it lacks
        // stays unset, so the server's mask decides it (read R49-44 a).
        for (&(_, race, gender), said) in eq_client_assets::ui::LUCLIN_MODEL_KEYS
            .iter()
            .zip(official.luclin_models)
        {
            if said.is_some() {
                option_defaults.luclin_models.set(race, gender, said);
            }
        }
        if let Some(off) = official.all_luclin_models_off {
            option_defaults.luclin_models.all_off = off;
        }
        if let Some(level) = official
            .show_names_level
            .and_then(eq_client_core::names::ShowNames::from_level)
        {
            option_defaults.show_names = level;
        }
        if let Some(level) = official.loot_no_drop {
            option_defaults.loot_no_drop = eq_client_core::no_drop::LootNoDrop::from_level(level);
        }
        if let Some(on) = official.attack_on_assist {
            option_defaults.attack_on_assist = on;
        }
        if let Some(value) = official.no_safe_drop {
            option_defaults.no_safe_drop = eq_client_core::options::NoSafeDrop::from_saved(value);
        }
        if let Some(sort) = official
            .track_sort
            .and_then(eq_client_core::track_options::TrackSort::saved)
        {
            option_defaults.track_sort = sort;
        }
        if let Some(mask) = official.track_filter {
            option_defaults.track_filter = eq_client_core::track_options::TrackFilter(mask);
        }
        if let Some(first) = official.track_players {
            option_defaults.track_players =
                eq_client_core::track_options::TrackPlayers::saved(&first.to_string());
        }
        seed_levels(option_defaults, &official);
    }
}

/// Opens a window and renders a loaded zone until the user closes it.
#[allow(
    clippy::too_many_lines,
    reason = "keep startup resource, plugin and system installation order visible"
)]
pub fn run(
    zone: ZoneAsset,
    character: Option<CharacterAsset>,
    mut config: ViewerConfig,
    source: Source,
) -> i32 {
    config.no_sound = holds_no_sound(config.eq_directory.as_deref());
    if config.no_sound {
        info!("Sound is off: the installation holds nosound.txt");
    }
    let screenshot = config.screenshot.clone();
    let steps = config.script.clone();
    let follow = config.script_follow.clone();
    let script_input_mode = config.script_input_mode;
    let installed_client = config.installed_client;
    let navmesh = config.navmesh;
    let mut option_defaults = config.option_defaults;
    let forced_qol = config.forced_qol.clone();
    seed_official_options(&config, &mut option_defaults);
    if let Some(cap) = config.max_fps {
        option_defaults.max_fps = cap;
    }
    let online = matches!(source, Source::Online { .. });
    let screenshot_after = config.screenshot_after.unwrap_or(2.0).max(0.1);
    let window_size = config.window_size;
    let mut window = primary_window(
        online,
        screenshot.is_none(),
        config.window_position,
        window_size,
        if config.script_start_unfocused || config.bench.is_some() {
            script::InputMode::Background
        } else {
            script::InputMode::Attended
        },
    );
    let mut app = App::new();
    if online || config.window_title.is_some() {
        window_title::install(&mut app, &mut window, config.window_title.as_deref());
    }
    if let Some(bench) = config.bench.clone() {
        bench::install(&mut app, bench, &mut window);
    }
    let spell_definitions = match &source {
        Source::Online { logins, .. } => logins.installed_spell_definitions(),
        Source::Offline(_) => None,
    };
    let (spell_binding, inventory_move_rules, classic_npc_consider, chat_link_expansion) =
        match &source {
            Source::Online {
                session: Some(session),
                ..
            } => (
                Some(session.spell_provider),
                session.inventory_move_rules,
                session.classic_npc_consider,
                session.chat_link_expansion,
            ),
            _ => (None, None, false, None),
        };
    let (front, updates, commands) = match source {
        Source::Online { logins, session } => login::FrontEnd::launched(logins, session),
        Source::Offline(preview) => (
            login::FrontEnd::default(),
            preview::install(&mut app, preview),
            None,
        ),
    };
    app.insert_resource(front);
    app.insert_resource(login::LoginStrings::load(config.eq_directory.as_deref()));
    let mut spells = spell_definitions.map_or_else(
        || spellbook::SpellNames::load(&config),
        spellbook::SpellNames::from_definitions,
    );
    if let Some(binding) = spell_binding {
        spells.bind(binding);
    }
    let outbox = outbox::Outbox::new(commands);
    let mut online_state = online::OnlineState::new(online);
    online_state.consider_npcs_by_level(classic_npc_consider);
    online_state.chat_link_expansion = chat_link_expansion;
    online_state.plan_inventory_as(inventory_move_rules);
    outbox.set_spell_ready(spells.ready());
    app.insert_resource(spells);
    app.insert_resource(purchases::Titles::load(
        config.eq_directory.as_deref(),
        config.installed_client,
    ));
    app.insert_resource(hud::messages::Messages::load(
        config.eq_directory.as_deref(),
        config.installed_client,
    ));
    app.insert_resource(PendingZone {
        zone: Some(zone),
        character,
    })
    .insert_resource(ViewerSettings(config))
    .insert_resource(online_state)
    .insert_resource(online::Updates(std::sync::Mutex::new(updates)))
    .insert_resource(outbox);
    init_presentation(&mut app);
    app.insert_resource(options::OptionsState::new(&option_defaults).forcing(&forced_qol));
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(window),
                ..default()
            })
            // What the client logs also goes to a file in the settings
            // folder, so an ending leaves its reason behind, and its last
            // half minute is kept for crash and hang reports.
            .set(bevy::log::LogPlugin {
                custom_layer: |app| Some(exit_log::log_layers(app)),
                ..default()
            }),
    );
    // The zones' music plays through a synthesizer on the player's SoundFont.
    {
        use bevy::audio::AddAudioSource as _;
        app.add_audio_source::<zone_audio::MidiMusic>()
            .add_audio_source::<sounds::realism::SpatialSound>();
    }
    if let Some(build) = app.world().resource::<ViewerSettings>().0.build_identity {
        info!(build, "Client build identity");
    }
    theme::install_font(&mut app, installed_client);
    theme::install_font_options(&mut app);
    app.add_systems(
        Startup,
        (
            setup_scene,
            navmesh_prebuild::offer,
            gpu_assets::note_compressed_support,
        ),
    )
    .add_systems(Update, exit_log::close_requests)
    // The crash watchdog counts the window stuck when frames stop.
    .add_systems(Last, eq_client_crash::frame_drawn);
    schedule(&mut app);
    features(&mut app);
    scene(&mut app);
    navigation::install(&mut app);
    zone_navmesh::install(&mut app, navmesh);
    frame_limit::install(&mut app);
    display_options::install(&mut app);
    app.add_systems(Last, display_report::update);
    attention::install(&mut app);
    if let Some(size) = window_size {
        window_size::install(&mut app, size);
    }
    loading::install(&mut app);
    device_pixels::install(&mut app);
    install_overlays(&mut app);
    install_script(&mut app, (steps, follow), online, script_input_mode);
    script::pointer::install(&mut app);
    if let Err(error) = script::control::install(&mut app) {
        error!(%error, "Cannot create script control directory; use a new directory");
        return 2;
    }
    script_workbench::install(&mut app);
    if let Some(path) = screenshot {
        app.insert_resource(CaptureRequest {
            path,
            settle_timer: Timer::from_seconds(screenshot_after, TimerMode::Once),
        });
    }
    exit_status(&app.run())
}

/// What the tests of the windows start from.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// An adapter-backed probe without a visible window, input or audio output.
    pub(crate) fn hidden_graphics_probe(title: &str, resolution: (u32, u32)) -> App {
        let mut app = App::new();
        app.add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: title.into(),
                        resolution: resolution.into(),
                        visible: false,
                        focused: false,
                        ..default()
                    }),
                    ..default()
                })
                .set(bevy::winit::WinitPlugin {
                    run_on_any_thread: true,
                })
                .disable::<bevy::audio::AudioPlugin>(),
        )
        .insert_resource(bevy::winit::WinitSettings::continuous());
        let deadline = std::time::Instant::now()
            + std::time::Duration::from_secs(
                std::env::var("EQ_PROBE_DEADLINE")
                    .map_or(20, |seconds| seconds.parse().unwrap_or(20)),
            );
        app.add_systems(Update, move |mut exit: MessageWriter<AppExit>| {
            if std::time::Instant::now() >= deadline {
                error!("Hidden graphics probe timed out");
                exit.write(AppExit::error());
            }
        });
        app
    }

    /// An app with every presentation resource the viewer starts with, empty
    /// and offline, plus input, the click rule and a focused primary window:
    /// a test adds the systems it exercises, and a system that comes to need
    /// another presentation resource breaks no test's setup.
    pub(crate) fn app() -> App {
        let mut app = App::new();
        init_presentation(&mut app);
        app.init_resource::<ViewerSettings>()
            .init_resource::<spellbook::SpellNames>()
            .init_resource::<hud::messages::Messages>()
            .init_resource::<Assets<Image>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<bevy::input::keyboard::Key>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<Time>()
            .init_resource::<Time<Real>>()
            .insert_resource(online::OnlineState::new(false))
            .insert_resource(outbox::Outbox::new(None))
            .init_resource::<login::FrontEnd>()
            .add_systems(PreUpdate, clicks::track);
        app.world_mut().spawn((
            Window {
                focused: true,
                ..default()
            },
            bevy::window::PrimaryWindow,
        ));
        app
    }
}

#[cfg(test)]
mod script_window_tests {
    use super::*;

    #[test]
    fn only_explicit_background_creation_requests_an_inactive_window() {
        for online in [false, true] {
            for visible in [false, true] {
                for mode in [script::InputMode::Attended, script::InputMode::Background] {
                    let window =
                        primary_window(online, visible, Some((20, 30)), Some((800, 600)), mode);
                    assert_eq!(window.focused, mode == script::InputMode::Attended);
                    assert_eq!(window.visible, visible);
                    assert_eq!(window.position, WindowPosition::At(IVec2::new(20, 30)));
                    assert_eq!(window.resolution.physical_width(), 800);
                }
            }
        }
        assert_eq!(
            ViewerConfig::default().script_input_mode,
            script::InputMode::Attended
        );
    }
}

/// The sliders' settings from `eqclient.ini`, on the scales assumed until a
/// recording of the official client says otherwise: `ClipPlane` 0 to 20 and
/// `MouseSensitivity` as the program's sensitivity 1 to 8, `MaxFPS` in frames.
fn seed_levels(
    options: &mut eq_client_core::options::Options,
    official: &eq_client_assets::ui::OfficialOptions,
) {
    use eq_client_core::options::Level;
    let groups = [
        [
            Level::SpellParticleOpacity,
            Level::SpellParticleDensity,
            Level::SpellParticleNearClip,
        ],
        [
            Level::EnvironmentParticleOpacity,
            Level::EnvironmentParticleDensity,
            Level::EnvironmentParticleNearClip,
        ],
        [
            Level::ActorParticleOpacity,
            Level::ActorParticleDensity,
            Level::ActorParticleNearClip,
        ],
    ];
    for (levels, prefs) in groups.into_iter().zip(official.particles) {
        for (level, value) in
            levels
                .into_iter()
                .zip([prefs.opacity, prefs.density, prefs.near_clip])
        {
            if let Some(value) = value {
                options.set_level(level, value);
            }
        }
    }
    for (level, filter) in [
        (Level::SpellParticleFilter, official.particles[0].filter),
        (Level::ActorParticleFilter, official.particles[2].filter),
    ] {
        if let Some(value) = filter {
            options.set_level(level, value);
        }
    }
    let share = |value: u32, top: u32| u16::try_from(value.min(top) * 100 / top).unwrap_or(100);
    if let Some(clip) = official.clip_plane {
        options.set_level(Level::ClipPlane, share(clip, 20));
    }
    if let Some(realism) = official.sound_realism {
        options.set_level(Level::SoundRealism, share(realism, 20));
    }
    if let Some(fps) = official.max_fps {
        options.set_level(Level::MaxFps, u16::try_from(fps.min(1000)).unwrap_or(1000));
    }
    // The ini's value taken as the program's sensitivity 1 to 8, which the
    // setting spans (inferred, 6.418).
    if let Some(sensitivity) = official.mouse_sensitivity {
        options.set_level(
            Level::MouseSensitivity,
            share(sensitivity.clamp(1, 8) - 1, 7),
        );
    }
}

/// The process exit status for how the viewer ended.
fn exit_status(exit: &AppExit) -> i32 {
    match exit {
        AppExit::Success => 0,
        AppExit::Error(code) => i32::from(code.get()),
    }
}

/// Drives a script after UI focus, optionally following its file; it is
/// attended unless background mode, a local session or an offline preview
/// explicitly permits unfocused input.
/// The pointer art is shared by scripts and the unfocused game window.
fn install_script(
    app: &mut App,
    (program, follow): (Option<script::Program>, Option<(PathBuf, usize)>),
    online: bool,
    input_mode: script::InputMode,
) {
    script::install_input(app, input_mode);
    if let Some(program) = program {
        let mut script = script::Script::for_viewer(
            program,
            &app.world().resource::<ViewerSettings>().0,
            online,
        );
        if let Some((path, offset)) = follow {
            script = script.with_follow(path, offset);
        }
        app.insert_resource(script);
    }
    app.init_resource::<script::RunStatus>()
        .init_resource::<script::RunControl>();
    app.add_systems(
        PreUpdate,
        (
            script::drive
                .after(bevy::ui::UiSystems::Focus)
                .after(items::link_input)
                .before(clicks::track),
            script::lease_scene.after(script::drive),
        ),
    )
    .add_systems(
        Update,
        (
            (chat::guard_script_requests, script::guard_scope)
                .chain()
                .after(Stage::Receive)
                .before(Stage::Scene),
            script::observe.in_set(Stage::Receive),
            script::pointer::draw,
            // A scripted notch of the wheel replaces the real wheel's
            // turn, read just before, and reaches the lists as one does.
            script::pointer::turn
                .after(windows::pointer::wheel)
                .after(skinned::scrollbar::scroll)
                .in_set(Stage::Typing),
            script::world_input
                .after(script::pointer::turn)
                .in_set(Stage::Typing),
        ),
    );
}

/// Configures the live or offline window, hiding one-shot screenshot previews.
/// The window carries the program's name, so the title bar says what the
/// player is running.
fn primary_window(
    online: bool,
    visible: bool,
    position: Option<(i32, i32)>,
    size: Option<(u32, u32)>,
    input_mode: script::InputMode,
) -> Window {
    Window {
        title: if online {
            "Marginal Advantage"
        } else {
            "Marginal Advantage offline viewer"
        }
        .to_owned(),
        visible,
        // Winit uses this initial value for WindowAttributes::with_active.
        // It is a creation request, never a mutation of a running window.
        focused: input_mode != script::InputMode::Background,
        position: position.map_or(WindowPosition::Automatic, |(x, y)| {
            WindowPosition::At(IVec2::new(x, y))
        }),
        resolution: size.map(window_size::resolution).unwrap_or_default(),
        ..default()
    }
}

fn setup_scene(
    mut commands: Commands,
    mut ambient_light: ResMut<GlobalAmbientLight>,
    mut pending: ResMut<PendingZone>,
    settings: Res<ViewerSettings>,
    mut online: ResMut<online::OnlineState>,
    mut scene: zone::Scene,
) {
    let zone = pending
        .zone
        .take()
        .expect("startup only consumes the zone once");
    let (bounds_min, bounds_max) = zone.bounds().unwrap_or(([-100.0; 3], [100.0; 3]));
    let min = Vec3::from_array(bounds_min);
    let max = Vec3::from_array(bounds_max);
    let zone_center = (min + max) * 0.5;
    let terrain_surface = TerrainSurface::from_primitives(&zone.primitives);
    let requested_position = settings
        .0
        .start_position
        .map(render_position)
        .map_or(Vec3::ZERO, Vec3::from_array);
    let start_x = requested_position.x.clamp(min.x, max.x);
    let start_z = requested_position.z.clamp(min.z, max.z);
    // A given height finds the floor under it, so a start inside a building
    // is not put on its roof; without one, the highest surface is the guess.
    let start_y = settings
        .0
        .start_height_known
        .then(|| terrain_surface.height_below(start_x, start_z, requested_position.y + 5.0))
        .flatten()
        .or_else(|| terrain_surface.height_at(start_x, start_z))
        .unwrap_or(zone_center.y);
    let character = pending.character.take();
    let height = character.as_ref().map_or(6.0, CharacterAsset::height);
    let body = PlayerBody {
        feet_offset: height * 0.5,
        height,
        size: 6.0,
    };
    let player_position = Vec3::new(start_x, start_y + body.feet_offset, start_z);
    let default_radius = 120.0;
    let radius = settings
        .0
        .camera_distance
        .unwrap_or(default_radius)
        .clamp(20.0, 20_000.0);
    // The viewer faces the given heading (`--start-heading`), north if none.
    let heading = settings.0.start_position.map_or(0.0, |start| start.heading);
    let placed = Transform::from_translation(player_position).with_rotation(Quat::from_rotation_y(
        eq_client_core::render_heading(heading),
    ));
    // Where the viewer stood, as /loc says it, so an offline view can be
    // found again with `--start-x`, `--start-y` and `--start-z`.
    let feet = world_position([start_x, start_y, start_z], heading);
    info!(x = feet.x, y = feet.y, z = feet.z, heading, "Offline start");
    scene.enter(
        &mut commands,
        zone::Entry {
            zone,
            character,
            placed,
            body,
            native_head: None,
            native_body: None,
            // The offline viewer stands its model at the mesh's own size,
            // with no spawn to size it by.
            scale: 1.0,
            zone_scale: eq_client_assets::scale::ZoneScale::default(),
        }
        .prepare(settings.0.navmesh, false),
        settings.0.terrain_only,
        &mut online.regions,
    );
    spawn_lighting(&mut commands, &mut ambient_light);
    spawn_camera(&mut commands, placed, radius, settings.0.projection);
}

#[allow(clippy::too_many_lines)] // Keep the terrain and object material registration together.
fn spawn_static_zone(
    commands: &mut Commands,
    zone: ZoneAsset,
    terrain_only: bool,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    // Only the textures a masked or additive terrain or object draw shows
    // need a masked image of their own.
    let terrain_draws = zone
        .primitives
        .iter()
        .enumerate()
        .map(|(index, primitive)| {
            let animation = zone
                .terrain_materials
                .get(index)
                .and_then(|m| m.animation.as_ref());
            (primitive, animation)
        });
    let object_draws = zone.models.iter().flat_map(|model| {
        model
            .primitives
            .iter()
            .enumerate()
            .map(|(index, primitive)| {
                let animation = model
                    .materials
                    .get(index)
                    .and_then(|m| m.animation.as_ref());
                (primitive, animation)
            })
    });
    let masked_use =
        gpu_assets::masked_texture_use(zone.textures.len(), terrain_draws.chain(object_draws));
    let texture_images =
        gpu_assets::create_texture_images_masking(zone.textures, Some(&masked_use), images);
    // Which drawn terrain is the top of water or lava, for Better Water.
    let solid = water::solid_centroids(&zone.collision);
    let liquids = water::surface_liquids(&zone.primitives, &zone.regions, &solid);
    // A water or lava surface merges only with surfaces of its own liquid,
    // which Better Water dresses alike.
    let mut kinds = vec![0_u8; zone.primitives.len()];
    let surfaces: Vec<_> = zone
        .primitives
        .iter()
        .enumerate()
        .filter(|(_, primitive)| gpu_assets::drawn(primitive))
        .map(|(index, primitive)| {
            liquids[index].map(|liquid| {
                kinds[index] = water::merge_kind(liquid);
                let (frames, frame_millis) = gpu_assets::opaque_frames(
                    primitive.texture,
                    zone.terrain_materials.get(index),
                    &texture_images,
                );
                water::WaterSurface::new(liquid, frames, frame_millis)
            })
        })
        .collect();
    let mut lights = lighting::SceneLights::new(
        zone.short_name,
        zone.point_lights,
        zone.day_ambient.as_ref(),
    );
    // Each drawn terrain primitive's vertices and baked light, in the order
    // the draws come back.
    let lit_terrain: Vec<_> = zone
        .primitives
        .iter()
        .filter(|primitive| gpu_assets::drawn(primitive))
        .map(|primitive| {
            let count = primitive.positions.len();
            let light = if primitive.light.len() == count {
                primitive.light.clone()
            } else {
                vec![static_batch::NO_LIGHT; count]
            };
            (
                light,
                primitive.positions.clone(),
                primitive.normals.clone(),
                primitive.material_mode == MaterialMode::Additive,
            )
        })
        .collect();
    let terrain = gpu_assets::create_merged_terrain(
        zone.primitives,
        &zone.terrain_materials,
        (&kinds, Some(gpu_assets::TERRAIN_CELL)),
        &texture_images,
        (meshes, materials),
    );
    for ((draw, (light, positions, normals, additive)), surface) in
        terrain.into_iter().zip(lit_terrain).zip(surfaces)
    {
        let placed_at = (normals.len() == positions.len()).then_some((positions, normals));
        // Each surface keeps its own light, written into its part of a
        // merged mesh.
        lights.meshes.push(lighting::LitMesh {
            mesh: draw.mesh.clone(),
            offset: draw.offset,
            light,
            placed_at,
            additive,
        });
        if !draw.spawn {
            continue;
        }
        let mut entity = commands.spawn((
            SceneEntity,
            Mesh3d(draw.mesh),
            MeshMaterial3d(draw.material),
        ));
        if let Some(animation) = draw.animation {
            entity.insert(animation);
        }
        if let Some(surface) = surface {
            entity.insert(surface);
        }
    }

    if terrain_only {
        commands.insert_resource(lights);
        commands.insert_resource(doors::Models::default());
        return;
    }

    let mut door_models = doors::Models::default();
    let mut drawn_models = Vec::with_capacity(zone.models.len());
    let mut object_animations = Vec::new();
    let models: Vec<_> = zone
        .models
        .into_iter()
        .map(|model| {
            let drawn: Vec<_> = model
                .primitives
                .iter()
                .filter(|primitive| gpu_assets::drawn(primitive))
                .cloned()
                .collect();
            let pick = doors::PickMesh::from_model(&model);
            let object_render = gpu_assets::create_zone_object_primitives(
                model.primitives,
                &model.materials,
                &texture_images,
                meshes,
                materials,
            );
            let primitives = object_render.primitives;
            object_animations.extend(object_render.animations);
            // A model's meshes are shared by its doors and the placements
            // drawn apart without a light of their own: the base pass alone.
            for ((mesh, _), source) in primitives.iter().zip(&drawn) {
                lights.meshes.push(lighting::LitMesh {
                    offset: 0,
                    mesh: mesh.clone(),
                    light: if source.light.len() == source.positions.len() {
                        source.light.clone()
                    } else {
                        vec![static_batch::NO_LIGHT; source.positions.len()]
                    },
                    placed_at: None,
                    additive: source.material_mode == MaterialMode::Additive,
                });
            }
            door_models.0.insert(doors::model_key(&model.name), {
                let collision = doors::collision(model.collision, model.no_hit_collision);
                doors::Model {
                    radius: doors::model_radius(model.radius, &collision),
                    primitives: primitives.clone(),
                    collision,
                    pick,
                }
            });
            drawn_models.push(drawn);
            primitives
        })
        .collect();
    commands.insert_resource(door_models);
    let batched = static_batch::batch(&drawn_models, &zone.objects, static_batch::CELL);
    commands.spawn_batch(
        batched
            .batches
            .into_iter()
            .map(|batch| {
                let material = models[batch.model][batch.primitive].1.clone();
                let lit = (
                    batch.geometry.light.clone(),
                    batch.geometry.positions.clone(),
                    batch.geometry.normals.clone(),
                );
                let mesh = meshes.add(gpu_assets::create_mesh(
                    batch.geometry,
                    RenderAssetUsages::default(),
                ));
                let (light, positions, normals) = lit;
                let placed_at = (normals.len() == positions.len()
                    && light.len() == positions.len())
                .then_some((positions, normals));
                if placed_at.is_some() {
                    lights.meshes.push(lighting::LitMesh {
                        offset: 0,
                        mesh: mesh.clone(),
                        light,
                        placed_at,
                        additive: false,
                    });
                } else {
                    lights.plain.push(mesh.id());
                }
                (SceneEntity, Mesh3d(mesh), MeshMaterial3d(material))
            })
            .collect::<Vec<_>>(),
    );
    let mut mirrored_materials = std::collections::HashMap::new();
    commands.spawn_batch(
        batched
            .apart
            .into_iter()
            .map(|(object, primitive)| {
                let object = &zone.objects[object];
                let (mut mesh, material) = models[object.model][primitive].clone();
                let transform = object_transform(object);
                // A placement with a light of its own gets its own mesh, so
                // its colours are its own.
                let source = &drawn_models[object.model][primitive];
                if object
                    .light
                    .as_ref()
                    .is_some_and(|light| light.len() == source.positions.len())
                {
                    let matrix = transform.to_matrix();
                    let positions = source
                        .positions
                        .iter()
                        .map(|point| matrix.transform_point3(Vec3::from_array(*point)).to_array())
                        .collect();
                    let normals = source
                        .normals
                        .iter()
                        .map(|normal| {
                            (transform.rotation * Vec3::from_array(*normal))
                                .normalize_or_zero()
                                .to_array()
                        })
                        .collect::<Vec<_>>();
                    mesh = meshes.add(gpu_assets::create_mesh(
                        source.clone(),
                        RenderAssetUsages::default(),
                    ));
                    lights.meshes.push(lighting::LitMesh {
                        offset: 0,
                        mesh: mesh.clone(),
                        light: static_batch::placement_light(object, source),
                        placed_at: (normals.len() == source.positions.len())
                            .then_some((positions, normals)),
                        additive: source.material_mode == MaterialMode::Additive,
                    });
                }
                let material = if transform.to_matrix().determinant() < 0.0 {
                    gpu_assets::mirrored_material(&material, materials, &mut mirrored_materials)
                } else {
                    material
                };
                (
                    SceneEntity,
                    transform,
                    Mesh3d(mesh),
                    MeshMaterial3d(material),
                )
            })
            .collect::<Vec<_>>(),
    );
    for mut animation in object_animations {
        animation.include_mirrored(&mirrored_materials);
        commands.spawn((SceneEntity, animation));
    }
    commands.insert_resource(lights);
}

fn spawn_player_and_hud(
    commands: &mut Commands,
    player_position: Vec3,
    placeholder: bool,
    body: PlayerBody,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> Entity {
    let player_material = materials.add(StandardMaterial {
        base_color: Color::srgb(0.1, 0.45, 0.95),
        metallic: 0.15,
        perceptual_roughness: 0.7,
        ..default()
    });
    let player = commands
        .spawn((
            Player,
            body,
            SceneEntity,
            Transform::from_translation(player_position),
            Visibility::Inherited,
        ))
        .id();
    if placeholder {
        commands.entity(player).insert((
            Mesh3d(meshes.add(Capsule3d::new(0.5, body.height - 1.0))),
            MeshMaterial3d(player_material),
            names::Overhead(body.height / 2.0),
        ));
    }

    let status_panel = commands
        .spawn((
            HudText,
            Text::new(""),
            theme::font(Size::Label),
            TextColor(theme::INK),
            windows::placed(
                windows::WindowId::Status,
                Node {
                    padding: UiRect::all(px(10)),
                    ..default()
                },
            ),
            BackgroundColor(theme::SCRIM),
        ))
        .id();
    windows::passive(commands, status_panel);
    windows::identify(commands, status_panel, windows::WindowId::Status);
    hud::spawn(commands);
    player
}

fn spawn_lighting(commands: &mut Commands, ambient_light: &mut GlobalAmbientLight) {
    // The day's light; online, the time of day changes it.
    commands.spawn((
        DirectionalLight {
            illuminance: daylight::DAY_SUN,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_rotation(Quat::from_euler(EulerRot::XYZ, -1.0, -0.8, 0.0)),
        daylight::Sun,
    ));
    *ambient_light = daylight::launch_ambient();
}

#[allow(clippy::too_many_arguments)] // Bevy system parameters are value wrappers.
fn schedule_screenshot(
    mut commands: Commands,
    time: Res<Time>,
    request: Option<ResMut<CaptureRequest>>,
    (online, front): (Res<online::OnlineState>, Res<login::FrontEnd>),
    loading: Option<Res<loading::Loading>>,
    offline: Option<Res<preview::Switches>>,
    selection: Res<select_preview::Preview>,
    audit: Option<Res<select_preview::AuditCaptures>>,
    scene: Res<SceneInfo>,
    players: Query<(&Transform, &PlayerBody), With<Player>>,
    cameras: Query<(&OrbitCamera, &Transform), Without<Player>>,
) {
    let covered = loading.is_some_and(|loading| loading.covered());
    let auditing = offline
        .as_ref()
        .is_some_and(|switches| switches.0.selection.is_some());
    // Character selection counts down from when its character stands in
    // view, not from launch, so the picture doesn't depend on load time.
    let selecting = auditing
        || offline
            .as_ref()
            .is_some_and(|switches| switches.0.character_select);
    if (selecting && !selection.showing()) || !screenshot_ready(&front, &online, covered) {
        return;
    }
    let Some(mut request) = request else {
        return;
    };
    if !request.settle_timer.tick(time.delta()).just_finished() {
        return;
    }

    let path = request.path.clone();
    if let Some(offline) = offline
        .as_ref()
        .and_then(|switches| switches.0.selection.as_ref())
        && let Ok((player, body)) = players.single()
        && let Ok((camera, transform)) = cameras.single()
    {
        let orbit = audit.as_ref().map_or(offline.orbit, |audit| audit.orbit());
        let feet = player.translation - Vec3::Y * body.feet_offset;
        let metadata = format!(
            "zone={}\norbit_radians={orbit:.8}\nfeet={feet:.6}\ncamera={:.6}\nfocus={:.6}\nyaw={:.8}\npitch={:.8}\nradius={:.6}\n",
            scene.zone_name,
            transform.translation,
            camera.focus,
            camera.yaw,
            camera.pitch,
            camera.radius,
        );
        if let Err(error) = std::fs::write(path.with_extension("pose.txt"), metadata) {
            warn!("Selection capture pose metadata could not be saved: {error}");
        }
    }
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path));
    commands.remove_resource::<CaptureRequest>();
}

/// Whether a screenshot may count down: offline at once; online once a
/// login screen, the list of worlds or the character list has settled, or
/// once the player is in a zone with the loading screen lifted, as a
/// script's wait for the zone has it. The screen stays up while the zone's
/// scene loads, so the picture is the zone, not the cover.
fn screenshot_ready(front: &login::FrontEnd, online: &online::OnlineState, covered: bool) -> bool {
    !online.enabled || (front.settled(online) && !covered)
}

fn exit_after_screenshot(
    captured: RemovedComponents<Captured>,
    mut app_exit: MessageWriter<AppExit>,
    online: Res<online::OnlineState>,
    settings: Res<ViewerSettings>,
    audit: Option<Res<select_preview::AuditCaptures>>,
) {
    if online.world().ended() && settings.0.screenshot.is_some() {
        info!("The session ended before the screenshot, so the client is ending");
        app_exit.write(AppExit::error());
    }
    // Scripted screenshots keep the session running; only `--screenshot` is one-shot.
    if !captured.is_empty() && settings.0.screenshot.is_some() && audit.is_none() {
        info!("The screenshot is taken, so the client is ending");
        app_exit.write(AppExit::Success);
    }
}

fn move_player(
    keys: keys::Keys,
    online: Res<online::OnlineState>,
    time: Res<Time>,
    collision: scene_collision::PlayerCollision,
    mut airborne: Local<eq_client_core::movement::AirborneController>,
    mut players: Query<(&mut Transform, &PlayerBody), With<Player>>,
    mut cameras: Query<(&mut OrbitCamera, Has<camera::FreeCamera>)>,
) {
    // A selection preview is placed by its spot, including on passable
    // drawn surfaces. The offline free viewer must not walk or drop it.
    if online.enabled || online.selection.is_some() {
        airborne.reset();
        return;
    }
    let Ok((mut player, body)) = players.single_mut() else {
        return;
    };
    let Ok((mut camera, free)) = cameras.single_mut() else {
        return;
    };
    let accepts_input = keys.focused() && !free;
    let (horizontal, vertical) = if accepts_input {
        (
            keys.map
                .axis(&keys.input, keys::Act::CameraLeft, keys::Act::CameraRight),
            keys.map
                .axis(&keys.input, keys::Act::CameraBack, keys::Act::CameraForward),
        )
    } else {
        (0.0, 0.0)
    };
    let direction = camera_relative_direction(horizontal, vertical, camera.yaw);
    if direction != Vec3::ZERO {
        player.rotation = Quat::from_rotation_y(direction.x.atan2(direction.z));
    }
    let view = collision.view(&online);
    let Some(world) = view.as_deref() else {
        return;
    };
    let feet = player.translation - Vec3::Y * body.feet_offset;
    let delta = eq_client_core::movement::displacement(direction, 6.0, time.delta_secs());
    // Preview tuning only: not a claim about EQ gravity, jump impulse or wire velocity.
    let physics = eq_client_core::movement::VerticalPhysics {
        gravity: 32.0,
        terminal_speed: 40.0,
        jump_speed: 10.0,
        air_factor: 1.0,
        frames_per_step: 1,
        ground_tolerance: eq_client_core::movement::MAX_GROUNDED_STEP,
        climb: eq_client_core::movement::MAX_GROUNDED_STEP,
        edge_climb: None,
        airborne_clear: 0.0,
        steers_in_air: true,
    };
    player.translation = airborne.step(
        world,
        feet,
        physics,
        eq_client_core::movement::MotionStep {
            horizontal: delta,
            jump: accepts_input && keys.pressed(keys::Act::Jump),
            seconds: time.delta_secs(),
            height: body.height,
        },
    ) + Vec3::Y * body.feet_offset;
    if let Some(landing) = airborne.take_landing() {
        debug!(
            fall_distance = landing.fall_distance,
            impact_speed = landing.impact_speed,
            damage =
                world.landing_damage(player.translation - Vec3::Y * body.feet_offset, landing, 0),
            "Offline landing; nothing is sent"
        );
    }
    camera.focus = player.translation;
}

/// Shows the status line and what the player can use here, and the
/// developer's readings (the zone's short name among them) only when the
/// debug overlay is on. With nothing to show, the box hides.
fn update_hud(
    (motion, real): (Res<motion::Controls>, real_clock::RealClock),
    (scene, settings, notices, map): (
        Res<SceneInfo>,
        Res<ViewerSettings>,
        Res<notices::Lines>,
        Res<keys::KeyMap>,
    ),
    nearby: Res<entities::NearbyEntities>,
    online: Res<online::OnlineState>,
    players: Query<&Transform, With<Player>>,
    mut labels: Query<(&mut Text, &mut Visibility), With<HudText>>,
    (free, options): (
        Query<(), With<camera::FreeCamera>>,
        Option<Res<options::OptionsState>>,
    ),
) {
    let (Ok(player), Ok((mut label, mut visibility))) = (players.single(), labels.single_mut())
    else {
        return;
    };
    let mut lines = vec![notices.hud_status().to_owned()];
    if !free.is_empty() {
        lines.push(map.named(keys::Act::FreeCamera, "Free camera - return to character"));
    }
    let nearest = interact::nearest(&online, real.now());
    // Where the key casts the centre ray, the nearest thing is not what it
    // uses, so it is not offered (the program shows no such hint).
    let by_ray = interact::by_ray(&online, &interact::qol(options.as_deref()));
    lines.push(match nearest.as_ref().filter(|_| !by_ray) {
        Some(interact::Use::Door(..)) => map.help(&[(keys::Act::Use, "use the door")]),
        Some(interact::Use::Object(_)) => {
            map.help(&[(keys::Act::Use, "pick up or open what is here")])
        }
        None => String::new(),
    });
    if settings.0.debug_overlay {
        lines.push(scene.zone_name.clone());
        let position = world_position(player.translation.to_array(), 0.0);
        lines.push(format!(
            "{:.0}, {:.0}, {:.0}",
            position.x, position.y, position.z
        ));
        lines.push(movement_help(&online, &motion, &map));
        lines.push(format!("Nearby entities: {}", nearby.rendered.len()));
        if let Some(interact::Use::Door(id, model)) = nearest {
            lines.push(format!("Door {id} ({model})"));
        }
    }
    let text = lines
        .into_iter()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    // The official client has no such box, so it shows only while it has
    // something to say.
    let wanted = if text.is_empty() {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    if *visibility != wanted {
        *visibility = wanted;
    }
    if label.0 != text {
        label.0 = text;
    }
}

/// The movement mode and its keys, for the debug overlay.
fn movement_help(
    online: &online::OnlineState,
    motion: &motion::Controls,
    map: &keys::KeyMap,
) -> String {
    use keys::Act;
    let moving = !online.enabled || motion.granted.speed.is_some();
    let mode = if !online.enabled {
        "Offline"
    } else if motion.granted.speed.is_none() {
        // Zoning, dead or rooted: the session grants movement again once
        // it is over.
        "Movement paused"
    } else if motion.choices.walking {
        "Walking"
    } else {
        "Running"
    };
    let mut acts = Vec::new();
    if moving {
        acts.push((Act::Jump, "jump"));
    }
    if online.enabled && motion.granted.walk_speed.is_some() {
        acts.push((
            Act::Walk,
            if motion.choices.walking {
                "run"
            } else {
                "walk"
            },
        ));
    }
    let keys = map.help(&acts);
    [mode, &keys, "Right-drag: orbit", "Wheel: zoom"]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" | ")
}

#[cfg(test)]
mod tests;
