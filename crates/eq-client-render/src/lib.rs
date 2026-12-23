#![doc = "Bevy presentation, gameplay input and UI for the native EQ client and offline previews."]
#![allow(
    clippy::needless_pass_by_value,
    reason = "Bevy systems take their parameters by value; one crate-wide allowance replaces one per system"
)]

use std::path::{Path, PathBuf};

mod camera;
mod capture_request;
mod carriers;
mod cast_loot;
pub(crate) use eq_client_world::gpu_assets;
#[cfg(test)]
mod object_material_tests;
mod offline_walk;
mod scene_collision;
mod start_scene;
mod status_box;
mod systems;

use camera::{OrbitCamera, behind, orbit_camera, start_behind};
#[cfg(test)]
use camera::{camera_relative_direction, spawn_camera};
pub use eq_client_state::SightProvider;
pub use eq_client_state::profile_files::packs;
use eq_client_world::scene::{Player, SceneEntity, SceneInfo};
pub use eq_client_world::scene_collision::{
    SpotVerdict, check_select_spot, propose_select_spot, select_spot_main_island, select_spot_mesh,
    zone_collision,
};
#[cfg(test)]
use gpu_assets::create_texture_images;
use gpu_assets::{create_material, create_render_primitives};
use motion::PlayerBody;
#[cfg(test)]
use scene_collision::object_transform;
use scene_collision::{Collision, TerrainSurface, collision_triangles, collision_world};
pub(crate) use systems::{InputPhase, Slot, Stage};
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
mod actions_window;
mod alarm;
mod arrival;
pub(crate) use eq_client_world::asset_loads;
mod attention;
pub(crate) use eq_client_state::background;
#[cfg(test)]
mod assembly_tests;
mod bazaar;
pub mod bench;
mod book_delete;
mod breath;
mod buffs;
mod changes;
mod character;
mod character_create;
mod character_delete;
mod character_select;
mod chat;
mod chat_channels;
mod clicks;
#[cfg(test)]
mod closing_frame_tests;
mod coins;
mod combat;
mod combat_abilities;
mod combat_text;
mod commands;
mod compass;
mod confirm;
mod contacts;
mod controls_base;
mod corpses;
mod counters;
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
mod escape_route;
mod exit_log;
mod face_pick;
mod fastdrop;
mod figures;
mod file_window;
pub use eq_client_world::find_path;
mod frame_limit;
mod frame_trace;
pub(crate) use eq_client_state::generations;
mod game_commands;
mod give;
pub(crate) use eq_client_world::ground;
mod group;
mod guild;
mod hud;
mod interact;
mod inventory;
mod invisibility;
pub(crate) use eq_client_world::item_models;
mod item_slots;
mod items;
mod key_commands;
mod key_lines;
mod keys;
mod languages;
pub(crate) use eq_client_world::lighting;
#[cfg(test)]
mod lighting_probe;
mod list_cells;
mod load_skin;
mod loading;
mod local_settings;
mod login;
mod login_scene;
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
mod options_windows;
#[cfg(test)]
mod order_tests;
mod output_file;
mod player_notes;
mod programs;
mod purchases;
pub(crate) use eq_client_state::real_clock;
pub(crate) use eq_client_state::told;
mod tips;
pub use eq_client_state::options::initial_player_trade;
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
pub(crate) use eq_client_world::projectiles;
mod raid;
mod reading;
mod readouts;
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
mod shader_compiler;
#[cfg(test)]
mod shader_tests;
mod sharing;
mod sheets;
mod shield;
mod skills;
mod skin;
mod skinned;
mod slash;
mod slash_commands;
mod socials;
mod sounds;
mod speed;
mod spell_effects;
mod spell_gems;
mod spell_icons;
mod spell_info;
mod spellbook;
mod sprites;
mod story;
mod surname;
mod target;
mod targeted;
mod task_journal;
mod task_offer;
mod task_words;
mod theme;
mod tooltip;
mod tracking;
mod trade;
mod tradeskills;
mod training;
mod translocate;
mod ui_replay;
mod unconscious;
mod view_words;
mod viewport;
pub(crate) use eq_client_world::water;
mod weather;
mod whereabouts;
mod who;
mod window_icon;
mod window_mode;
mod window_size;
mod window_skins;
mod window_title;
mod windows;
mod zone;
mod zone_audio;
mod zone_ways;
pub(crate) use eq_client_world::zone_navmesh;

use bevy::app::PluginGroupBuilder;
use bevy::prelude::*;
use eq_client_assets::ZoneAsset;
use eq_client_assets::characters::CharacterAsset;
use eq_client_core::world_position;

use eq_client_state::ViewerSettings;
pub use eq_client_state::{PackedCompiler, ProjectionStyle, ViewerConfig};
pub use login::{Availability, Connection, LoginServer, Logins, Session, Worker};
pub use preview::{Preview, SelectionCapture, SelectionPreview, TradePreview, WeatherPreview};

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
            (Toggle::TargetClickHelp, official.target_click_help),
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
        option_defaults.player_trade =
            eq_client_state::options::native_trade_default(official.player_trade);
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
pub fn run(
    zone: ZoneAsset,
    character: Option<CharacterAsset>,
    config: ViewerConfig,
    source: Source,
) -> i32 {
    profile_files::save_in_background();
    let choice = shader_compiler::Choice::start(&config);
    let mut compiler = None;
    match assemble(zone, character, config, source, |platform| {
        let (renderer, note) = choice.finish();
        compiler = note;
        platform.set(renderer)
    }) {
        Ok((mut app, final_status)) => {
            if let Some(compiler) = compiler {
                info!("{compiler}");
            }
            exit_status(&app.run(), final_status)
        }
        Err(error) => {
            error!(%error, "Cannot create script control directory; use a new directory");
            2
        }
    }
}

/// Builds the whole viewer without running it. `platform` may replace what
/// needs a screen or a graphics card; everything else is what the player's
/// run has. Beside the app is the receiver that says a controlled
/// script's last status was written.
///
/// # Errors
/// Says why the script control directory could not be made.
#[allow(
    clippy::too_many_lines,
    reason = "keep startup resource, plugin and system installation order visible"
)]
fn assemble(
    zone: ZoneAsset,
    character: Option<CharacterAsset>,
    mut config: ViewerConfig,
    source: Source,
    platform: impl FnOnce(PluginGroupBuilder) -> PluginGroupBuilder,
) -> std::io::Result<(App, Option<std::sync::mpsc::Receiver<()>>)> {
    config.no_sound = holds_no_sound(config.eq_directory.as_deref());
    if config.no_sound {
        info!("Sound is off: the installation holds nosound.txt");
    }
    let screenshot = config.screenshot.clone();
    let steps = config.script.clone();
    let follow = config.script_follow.clone();
    let installed_client = config.installed_client;
    let navmesh = config.navmesh;
    let mut option_defaults = config.option_defaults;
    let forced_qol = config.forced_qol.clone();
    let settings_directory = config.settings_directory.clone();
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
        !(config.script_start_unfocused || config.bench.is_some()),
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
    let spell_binding = match &source {
        Source::Online {
            session: Some(session),
            ..
        } => Some(session.spell_provider),
        _ => None,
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
    let online_state = online::OnlineState::new(online);
    outbox.set_spell_ready(spells.ready());
    app.insert_resource(spells);
    if let Some(caps) = config
        .eq_directory
        .as_deref()
        .and_then(eq_client_assets::skills::SkillCaps::read)
    {
        app.insert_resource(skills::Caps(caps));
    }
    app.insert_resource(purchases::Titles::load(
        config.eq_directory.as_deref(),
        config.installed_client,
    ));
    app.insert_resource(hud::messages::Messages::load(
        config.eq_directory.as_deref(),
        config.installed_client,
    ));
    app.insert_resource(start_scene::PendingZone {
        zone: Some(zone),
        character,
    })
    .insert_resource(ViewerSettings(config))
    .insert_resource(online_state)
    .insert_resource(online::Updates(std::sync::Mutex::new(updates)))
    .insert_resource(outbox);
    init_presentation(&mut app);
    app.insert_resource(
        options::OptionsState::new(&option_defaults)
            .kept_in(settings_directory.as_deref())
            .forcing(&forced_qol),
    );
    app.add_plugins(platform(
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
            })
            // Bevy's audio stays with the device it opened at the start.
            .disable::<bevy::audio::AudioPlugin>()
            .add(sounds::output::OutputPlugin),
    ));
    if let Some(build) = app.world().resource::<ViewerSettings>().0.build_identity {
        info!(build, "Client build identity");
    }
    theme::install_font(&mut app, installed_client);
    theme::install_font_options(&mut app);
    app.add_systems(
        Startup,
        (
            start_scene::setup_scene,
            navmesh_prebuild::offer,
            gpu_assets::note_compressed_support,
        ),
    )
    .add_systems(Update, exit_log::close_requests)
    // The crash watchdog counts the window stuck when frames stop.
    .add_systems(Last, eq_client_crash::frame_drawn);
    schedule(&mut app);
    if let Err(error) = eq_client_world::transforms::install(&mut app) {
        warn!(%error, "Bevy's own transform system stays");
    }
    features(&mut app);
    scene(&mut app);
    navigation::install(&mut app);
    zone_navmesh::install(&mut app, navmesh);
    counters::install(&mut app);
    programs::install(&mut app);
    frame_trace::install(&mut app);
    ui_replay::install(&mut app);
    frame_limit::install(&mut app);
    display_options::install(&mut app);
    app.add_systems(Last, display_report::update);
    attention::install(&mut app);
    window_icon::install(&mut app);
    if let Some(size) = window_size {
        window_size::install(&mut app, size);
    }
    loading::install(&mut app);
    device_pixels::install(&mut app);
    install_overlays(&mut app);
    install_script(&mut app, (steps, follow), online);
    script::pointer::install(&mut app);
    let final_status = script::control::install(&mut app)?;
    script_workbench::install(&mut app);
    if let Some(path) = screenshot {
        app.insert_resource(capture_request::CaptureRequest {
            path,
            settle_timer: Timer::from_seconds(screenshot_after, TimerMode::Once),
        });
    }
    Ok((app, final_status))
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

    /// How many entities have their `T` marked as changed by one more frame.
    /// For an interface at rest that is none: Bevy lays out and draws each of
    /// them again.
    pub(crate) fn touched<T: Component>(app: &mut App) -> usize {
        let before = app.world_mut().change_tick();
        app.update();
        let world = app.world_mut();
        let now = world.change_tick();
        world
            .query::<Ref<T>>()
            .iter(world)
            .filter(|part| part.last_changed().is_newer_than(before, now))
            .count()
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
                for focused in [false, true] {
                    let window =
                        primary_window(online, visible, Some((20, 30)), Some((800, 600)), focused);
                    assert_eq!(window.focused, focused);
                    assert_eq!(window.visible, visible);
                    assert_eq!(window.position, WindowPosition::At(IVec2::new(20, 30)));
                    assert_eq!(window.resolution.physical_width(), 800);
                }
            }
        }
        assert!(!ViewerConfig::default().script_start_unfocused);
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
fn exit_status(exit: &AppExit, final_status: Option<std::sync::mpsc::Receiver<()>>) -> i32 {
    match exit {
        // The native runner has dropped the app. Never wait a second time.
        AppExit::Success if final_status.is_some_and(|status| status.try_recv().is_err()) => 1,
        AppExit::Success => 0,
        AppExit::Error(code) => i32::from(code.get()),
    }
}

/// Drives a script after UI focus, optionally following its file.
/// The pointer art is shared by scripts and the unfocused game window.
fn install_script(
    app: &mut App,
    (program, follow): (Option<script::Program>, Option<(PathBuf, usize)>),
    online: bool,
) {
    script::install_input(app);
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
            script::drive.in_set(InputPhase::Script),
            script::lease_scene
                .in_set(InputPhase::Presses)
                .before(clicks::track),
        ),
    )
    .add_systems(
        Update,
        (
            (
                chat::commands::withdraw_stale,
                script::guard_scope.after(dialogs::note::sync),
            )
                .chain()
                .in_set(Stage::Settings),
            script::observe.in_set(Stage::Receive),
            script::pointer::draw.in_set(Stage::Begin),
            script::world_input
                .before(windows::pointer::wheel)
                .before(keys::Keyboard::Claims(keys::Holder::CharacterCreate))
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
    focused: bool,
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
        focused,
        position: position.map_or(WindowPosition::Automatic, |(x, y)| {
            WindowPosition::At(IVec2::new(x, y))
        }),
        resolution: size.map(window_size::resolution).unwrap_or_default(),
        ..default()
    }
}

#[cfg(test)]
mod tests;
