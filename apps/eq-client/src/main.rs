#![doc = "Native EQ client entry point: login, online play and offline asset previews."]

#[cfg(windows)]
mod console;
mod gaps;
mod generations;
mod logins;
mod presets;
mod session;
mod start_failure;

const BUILD_IDENTITY: &str = env!("EQ_CLIENT_BUILD_IDENTITY");
/// Microsoft's shader compiler, gzipped, when the build was given one
/// (contrib/fetch-shader-compiler.ps1).
const SHADER_COMPILER: Option<&[u8]> = include!(concat!(env!("OUT_DIR"), "/shader_compiler.rs"));

#[cfg(test)]
#[path = "../build_identity.rs"]
mod build_identity;

use std::path::{Path, PathBuf};

use clap::{CommandFactory, FromArgMatches, Parser, ValueEnum, parser::ValueSource};
use eq_client_assets::{ZoneAsset, ui::InstalledClient};
use eq_client_core::{
    WorldPosition,
    character_creation::Draft,
    clock::{Fog, ZoneSky},
    creation::Rules,
    machine::DisplaySnapshot,
};
use eq_client_render::{
    Preview, ProjectionStyle, Source, TradePreview, ViewerConfig, WeatherPreview,
    script::{Program, Step},
};
use eq_network::client::ServerProtocol;

#[derive(Clone, Copy, Debug, ValueEnum)]
enum CameraStyle {
    Perspective,
    Orthographic,
}

#[derive(Debug, Parser)]
#[command(version = BUILD_IDENTITY, about)]
#[command(group(clap::ArgGroup::new("script_execution").args(["script", "script_control"]).multiple(true)))]
#[allow(clippy::struct_excessive_bools)] // Independent CLI switches, with clap enforcing incompatible modes.
struct Arguments {
    /// The `EverQuest` folder to use instead of the one the client starts in.
    #[arg(long, env = "EQ_CLIENT_DIR")]
    eq_dir: Option<PathBuf>,

    /// Zone short name; Bazaar also supports a bounded local EQGZ1 scene.
    #[arg(long, default_value = "ecommons")]
    zone: String,

    /// Camera projection used by the client.
    #[arg(long, value_enum, default_value_t = CameraStyle::Perspective)]
    camera: CameraStyle,

    /// Validate and summarize the zone without opening a window.
    #[arg(long)]
    inspect_only: bool,

    /// Save a rendered frame to this PNG path, then exit.
    #[arg(long)]
    screenshot: Option<PathBuf>,

    /// Wait this many seconds after readiness before capturing a screenshot.
    #[arg(long, requires = "screenshot", value_parser = seconds)]
    screenshot_after: Option<f32>,

    /// Initial EQ X coordinate; must be paired with `--start-y`.
    #[arg(long, requires = "start_y", allow_negative_numbers = true, value_parser = finite)]
    start_x: Option<f32>,

    /// Initial EQ Y coordinate; must be paired with `--start-x`.
    #[arg(long, requires = "start_x", allow_negative_numbers = true, value_parser = finite)]
    start_y: Option<f32>,

    /// Initial EQ Z coordinate, as `/loc` reports it: the viewer stands on the
    /// floor below it instead of on the highest surface at X and Y.
    #[arg(long, requires = "start_x", allow_negative_numbers = true, value_parser = finite)]
    start_z: Option<f32>,

    /// Initial EQ heading (0 to 512, 0 north) for the offline viewer's
    /// character and camera; north by default.
    #[arg(long, requires = "start_x", value_parser = finite)]
    start_heading: Option<f32>,

    /// Initial camera distance from the character.
    #[arg(long, value_parser = distance)]
    camera_distance: Option<f32>,

    /// Draw players and creatures no farther than this, in EQ units. Without
    /// it they are drawn as far as the scene is, as the official client
    /// draws them.
    #[arg(long, value_parser = distance)]
    entity_distance: Option<f32>,

    /// Hide your own character's helm, as the official client's Show My Helm
    /// option does; other characters always show theirs. A character's own
    /// choice in the Options window's Display page wins over this.
    #[arg(long)]
    hide_own_helm: bool,

    /// The most frames a second the client draws; 0 leaves it to vsync, which
    /// is the monitor's refresh rate. Wins over `eqclient.ini`'s `MaxFPS`;
    /// the Options window's Max FPS wins over both once the character sets
    /// it. Without either, 60.
    #[arg(long)]
    max_fps: Option<u32>,

    /// Add the zone's short name, coordinates, the movement mode and the
    /// nearby-entity count to the status box, for development and live
    /// checks.
    #[arg(long)]
    debug_overlay: bool,

    /// Turn off zone navigation meshes. They are built and cached in
    /// background work by default, and script walks plan over a ready mesh
    /// for the character's size. Without one, walks fall back to grid search
    /// and say so in the log and the script's events.
    #[arg(long, env = "EQ_CLIENT_NO_NAVMESH")]
    no_navmesh: bool,

    /// Accepted for older launch lines; navigation meshes are on by default.
    #[arg(long = "navmesh", hide = true, conflicts_with = "no_navmesh")]
    _navmesh: bool,

    /// Put a synthetic player in the offline zone, so the compass and the
    /// player's windows show.
    #[arg(long, conflicts_with = "online")]
    demo_player: bool,
    /// Light the `--demo-player` zone by the sky, time type and fog its server
    /// would send, so a zone below ground isn't lit like noon outdoors. The fog
    /// ends as far away as the Far Clip Plane setting puts it between
    /// `MIN_CLIP` and `MAX_CLIP`, the zone's clip distances.
    #[arg(
        long,
        value_name = "SKY,TIME_TYPE,RED,GREEN,BLUE,NEAR,FAR[,MIN_CLIP,MAX_CLIP]",
        requires = "demo_player",
        value_parser = zone_sky
    )]
    demo_sky: Option<(ZoneSky, Option<[f32; 2]>)>,
    /// Show synthetic moving entities offline, without connecting to a server.
    #[arg(long, conflicts_with = "online")]
    demo_entities: bool,
    /// Open a synthetic inventory preview without connecting to a server.
    #[arg(long, conflicts_with = "online")]
    demo_inventory: bool,
    /// Include personal bank storage in the offline inventory preview.
    #[arg(long, requires = "demo_inventory", conflicts_with = "online")]
    demo_bank: bool,
    /// Open a synthetic spellbook preview without connecting to a server.
    #[arg(long, conflicts_with = "online")]
    demo_spellbook: bool,
    /// Preview character selection with synthetic names and no network connection.
    #[arg(long, conflicts_with = "online")]
    demo_character_select: bool,
    /// Open an offline classic creation draft with a human male face (0 to 7, default 0).
    #[arg(
        long,
        value_name = "FACE",
        num_args = 0..=1,
        default_missing_value = "0",
        value_parser = creation_draft,
        conflicts_with_all = [
            "online", "demo_character_select", "demo_player", "demo_entities", "demo_inventory",
            "demo_spellbook", "demo_trade", "demo_weather", "inspect_only", "bench"
        ]
    )]
    demo_character_creation: Option<Draft>,
    /// Preview loot, merchant and trade windows with synthetic items and no
    /// network connection: one of them, or with no value all three at once.
    #[arg(
        long,
        value_enum,
        value_name = "KIND",
        num_args = 0..=1,
        default_missing_value = "all",
        conflicts_with = "online"
    )]
    demo_trade: Option<DemoTrade>,
    /// Preview synthetic weather offline: one kind held steady, or with no
    /// value light rain, heavy rain, snow and clearing in sequence.
    #[arg(
        long,
        value_enum,
        value_name = "KIND",
        num_args = 0..=1,
        default_missing_value = "sequence",
        conflicts_with = "online"
    )]
    demo_weather: Option<DemoWeather>,
    /// Show the login screen with its live scene in a run that takes a
    /// screenshot or plays a script, which otherwise keeps the still picture.
    /// Nothing connects until someone logs in. A number shows that one of the
    /// scene's spots; without one the scene picks its own.
    #[arg(
        long,
        value_name = "SPOT",
        num_args = 0..=1,
        default_missing_value = "0",
        value_parser = login_spot,
        conflicts_with_all = [
            "online", "offline", "inspect_only", "bench", "demo_player", "demo_entities",
            "demo_inventory", "demo_spellbook", "demo_character_select",
            "demo_character_creation", "demo_trade", "demo_weather"
        ]
    )]
    demo_login_scene: Option<u8>,

    /// Classic character model code for the offline preview (for example HUM or HUF).
    #[arg(long, default_value = "HUM")]
    character_model: String,

    /// Log in at once with `EQ_ACCOUNT` and `EQ_PASSWORD`, skipping the login
    /// screen, on the launch's login server: `--preset`, or else the first
    /// preset of the `EQ_PROTOCOL` type (P99 by default), at `EQ_LOGIN_HOST`
    /// and `EQ_LOGIN_PORT` where set.
    #[arg(long)]
    online: bool,

    /// Open the offline zone viewer instead of the login screen.
    #[arg(long, conflicts_with = "online")]
    offline: bool,

    /// The login server to start on, by its preset's name in
    /// `login-servers.txt` in the settings directory; without it, the one
    /// last played.
    #[arg(long, env = "EQ_PRESET")]
    preset: Option<String>,

    /// The world to play on, skipping the login server's list, for sessions
    /// on the launch's login server.
    #[arg(long, env = "EQ_SERVER")]
    server: Option<String>,

    /// The character to enter, skipping the world's list, for sessions on
    /// the launch's login server.
    #[arg(long, env = "EQ_CHARACTER")]
    character: Option<String>,

    /// End each network session after this many seconds (including admission).
    #[arg(long)]
    session_seconds: Option<u64>,

    /// When hungry or thirsty, eat and drink whatever comes first, as the
    /// official client does. By default food and drink with modifiers are
    /// left to eat or drink by hand. A character's own choice on the Options
    /// window's quality-of-life page wins over this.
    #[arg(long)]
    auto_eat_anything: bool,

    /// Start with Better Water on (the Options window's quality-of-life
    /// page): water and lava drawn with flowing motion, reflections and
    /// depth. A character's own choice there wins over this.
    #[arg(long)]
    better_water: bool,

    /// Keep a quality-of-life setting on for every character this run,
    /// whatever their own choice: its key, such as `better_water` or
    /// `rich_lighting`. Repeat it for more. Meant for test runs. The forced
    /// value becomes the character's option for the run, so a save during it
    /// (any change on the Options window) writes it into their options file.
    #[arg(long = "force-qol", value_name = "KEY", value_parser = parse_forced_fix)]
    force_qol: Vec<eq_client_core::qol::Fix>,

    /// Hide placed objects to inspect terrain and material transitions.
    #[arg(long)]
    terrain_only: bool,

    /// Start a scenario file through the same executor as the in-game Scripts
    /// workbench. Runs whether or not the client window is focused, and
    /// ends early only when the player's own movement keys take the character.
    /// Screenshots are saved beside it.
    #[arg(long, conflicts_with = "screenshot")]
    script: Option<PathBuf>,

    /// Parse the complete script and exit before session, asset or graphics setup.
    #[arg(long, requires = "script", conflicts_with = "script_follow")]
    check_script: bool,

    /// Print a Markdown report of the server messages past sessions
    /// dropped or could not read, from these gap files or folders, or from
    /// the settings directory's `gaps` folder when none are named, then
    /// exit.
    #[arg(long, num_args = 0.., value_name = "PATH")]
    gap_report: Option<Vec<PathBuf>>,

    /// Include body samples in `--gap-report`. They may hold what other
    /// players said or their names: keep such a report to yourself.
    #[arg(long, requires = "gap_report")]
    samples: bool,

    /// Open the in-client script editor; opening it never starts a script.
    #[arg(long)]
    script_editor: bool,

    /// Constrain an online stock EQEmu/TAKP session to the local network,
    /// allowing local-only workbench commands without a CLI script.
    #[arg(long, requires = "online")]
    local_test: bool,

    /// Keep running steps appended to the script file until it quits or reaches
    /// the runtime limit.
    #[arg(long, requires = "script")]
    script_follow: bool,

    /// Open the window without taking focus at launch. Requires --script or
    /// --script-control.
    #[arg(long, requires = "script_execution")]
    script_background: bool,

    /// How long each script run may go: `default` (15 minutes, 5,000
    /// statements, 500 actions, loops of 100), a number of minutes from 1 to
    /// 1440 with no counts, or `none` for no limit. Paces, waits and Stop
    /// stay the same. The workbench's length selector starts here.
    #[arg(long, default_value = "default", value_parser = eq_client_render::script::RunLength::parse)]
    script_run_length: eq_client_render::script::RunLength,
    /// Enable a local script request/status inbox in a new directory.
    /// Explicit new runs can be submitted after the previous run ends.
    #[arg(long, conflicts_with = "screenshot")]
    script_control: Option<PathBuf>,

    /// Leave the script pointer undrawn: the arrow that shows, while a
    /// script runs, where its clicks and hovers point.
    #[arg(long, requires = "script")]
    hide_script_pointer: bool,

    /// UI skin under the installation's `uifiles` whose window layouts to use,
    /// instead of the one the character last chose in the official client.
    #[arg(long)]
    ui_skin: Option<String>,

    /// Read a named pack in maps/packs/ (repeat in draw order). Save edits under maps/player/.
    #[arg(long, value_name = "ID")]
    map_pack: Vec<String>,

    /// Read textures from graphics/packs/ (repeat in order, last match wins).
    #[arg(long, value_name = "ID")]
    graphics_pack: Vec<String>,

    /// A sound font (`.sf2`) for the zones' music, which the installation
    /// plays as MIDI sequences; without one music is silent. Any `.sf2` the
    /// installation ships is not used: the synthesizer refuses those as they
    /// stand.
    #[arg(long, env = "EQ_CLIENT_SOUNDFONT")]
    soundfont: Option<PathBuf>,

    /// Directory for this client's own settings, such as window positions.
    /// Defaults to `eq-client` in the per-user settings directory.
    #[arg(long, env = "EQ_CLIENT_SETTINGS_DIR")]
    settings_dir: Option<PathBuf>,

    /// Top-left window corner as `X,Y` in physical desktop pixels (either may be
    /// negative on multi-monitor desktops).
    #[arg(long, value_parser = parse_window_position, allow_hyphen_values = true)]
    window_position: Option<(i32, i32)>,

    /// Window title template. %c character, %s server, %z short zone name,
    /// %Z full zone name, %l level,
    /// %k class, %x experience including %, %h current/max HP, %m current/max mana (~ estimated, ? unknown),
    /// %t target name and %% a literal percent. Unknown values display as None.
    #[arg(long, env = "EQ_CLIENT_WINDOW_TITLE")]
    window_title: Option<String>,

    /// Size of the window's drawing area as `WIDTHxHEIGHT` in physical pixels,
    /// such as `1920x1080`. An explicit size or position leaves the saved
    /// window placement alone.
    #[arg(long, value_parser = parse_window_size)]
    window_size: Option<(u32, u32)>,

    /// Measure frame times in the offline viewer and write them to this JSON
    /// file, then exit: after the scene is ready and `--bench-warmup` has
    /// passed, the camera turns once round the character over
    /// `--bench-seconds` while every frame is timed. The run draws without
    /// vsync or a frame cap, at full pace without focus, and opens its window
    /// without taking focus. For the nightly performance run.
    #[arg(
        long,
        value_name = "PATH",
        conflicts_with_all = ["online", "screenshot", "script", "script_control", "inspect_only"]
    )]
    bench: Option<PathBuf>,

    /// Seconds a `--bench` run waits after the scene is ready before it
    /// measures.
    #[arg(long, requires = "bench", default_value = "5", value_parser = seconds)]
    bench_warmup: f32,

    /// Seconds a `--bench` run measures; the camera turns once in this time.
    #[arg(long, requires = "bench", default_value = "20", value_parser = seconds)]
    bench_seconds: f32,

    /// Fail on purpose once the window has drawn for ten seconds, to check
    /// that crash and hang reports are written: `panic`, `hang` (a frame is
    /// held up for 25 seconds) or `abort` (the process ends at once, reported
    /// by the next launch).
    #[arg(long, hide = true, value_enum)]
    crash_test: Option<CrashTest>,
}

/// The item windows `--demo-trade` offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum DemoTrade {
    All,
    Loot,
    Merchant,
    Trade,
}

impl From<DemoTrade> for TradePreview {
    fn from(trade: DemoTrade) -> Self {
        match trade {
            DemoTrade::All => Self::All,
            DemoTrade::Loot => Self::Loot,
            DemoTrade::Merchant => Self::Merchant,
            DemoTrade::Trade => Self::Trade,
        }
    }
}

/// The synthetic weather `--demo-weather` offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum DemoWeather {
    Sequence,
    LightRain,
    HeavyRain,
    Snow,
}

impl From<DemoWeather> for WeatherPreview {
    fn from(weather: DemoWeather) -> Self {
        match weather {
            DemoWeather::Sequence => Self::Sequence,
            DemoWeather::LightRain => Self::LightRain,
            DemoWeather::HeavyRain => Self::HeavyRain,
            DemoWeather::Snow => Self::Snow,
        }
    }
}

/// The deliberate failures `--crash-test` offers.
#[derive(Clone, Copy, Debug, ValueEnum)]
enum CrashTest {
    Panic,
    Hang,
    Abort,
}

impl From<CrashTest> for eq_client_crash::Test {
    fn from(test: CrashTest) -> Self {
        match test {
            CrashTest::Panic => Self::Panic,
            CrashTest::Hang => Self::Hang,
            CrashTest::Abort => Self::Abort,
        }
    }
}

/// A finite number, such as a coordinate.
fn finite(value: &str) -> Result<f32, String> {
    value
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| "expected a finite number".into())
}

/// A finite positive distance.
fn distance(value: &str) -> Result<f32, String> {
    let distance = finite(value)?;
    if distance > 0.0 {
        Ok(distance)
    } else {
        Err("expected a positive distance".into())
    }
}

/// A delay of at most a day, in seconds.
fn seconds(value: &str) -> Result<f32, String> {
    let seconds = finite(value)?;
    if (0.0..=86_400.0).contains(&seconds) {
        Ok(seconds)
    } else {
        Err("expected 0 to 86400 seconds".into())
    }
}

fn parse_window_position(value: &str) -> Result<(i32, i32), String> {
    let (x, y) = value
        .split_once(',')
        .ok_or_else(|| "expected X,Y".to_owned())?;
    let coordinate = |text: &str| {
        text.trim()
            .parse::<i32>()
            .map_err(|error| format!("{text:?}: {error}"))
    };
    Ok((coordinate(x)?, coordinate(y)?))
}

fn parse_window_size(value: &str) -> Result<(u32, u32), String> {
    let (width, height) = value
        .split_once(['x', 'X'])
        .ok_or_else(|| "expected WIDTHxHEIGHT".to_owned())?;
    let side = |text: &str| {
        text.trim()
            .parse::<u32>()
            .ok()
            .filter(|&pixels| pixels > 0)
            .ok_or_else(|| format!("{text:?}: expected a positive number of pixels"))
    };
    Ok((side(width)?, side(height)?))
}

/// How a run starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// The offline zone viewer.
    Offline,
    /// The login screen.
    Login,
    /// A session at once, with the environment's account and password.
    Online,
}

/// How a run starts: offline when asked, for a demo, or for a script or
/// screenshot that does not log in or show the login scene; logged in
/// at once with `--online`; at the login screen otherwise, a script's
/// `login` step included.
fn mode(arguments: &Arguments, script: Option<&Program>) -> Result<Mode, &'static str> {
    let logs_in = script.is_some_and(|program| {
        program
            .instructions()
            .iter()
            .any(|instruction| matches!(instruction.step(), Step::Login))
    });
    let demo = arguments.demo_player
        || arguments.demo_entities
        || arguments.demo_inventory
        || arguments.demo_spellbook
        || arguments.demo_character_select
        || arguments.demo_character_creation.is_some()
        || arguments.demo_trade.is_some()
        || arguments.demo_weather.is_some();
    if arguments.offline || arguments.inspect_only || arguments.bench.is_some() || demo {
        return if logs_in {
            Err("a script's login step needs the login screen, which this run leaves out")
        } else {
            Ok(Mode::Offline)
        };
    }
    if arguments.online {
        return if logs_in {
            Err("a script's login step types into the login screen, which --online skips")
        } else {
            Ok(Mode::Online)
        };
    }
    if !logs_in
        && arguments.demo_login_scene.is_none()
        && (script.is_some() || arguments.screenshot.is_some())
    {
        return Ok(Mode::Offline);
    }
    Ok(Mode::Login)
}

/// The preset a run begins on: the one named, else the first of the type
/// the environment names (P99 for `--online`, as before presets), else the
/// one last played, else the first of P99's, where a new player starts, else
/// the first.
fn launch_preset(
    presets: &mut presets::Presets,
    name: Option<&str>,
    environment: &presets::Endpoint,
    online: bool,
) -> Result<usize, String> {
    if let Some(name) = name {
        return presets.find(name).ok_or_else(|| {
            format!("--preset {name:?}: login-servers.txt has no login server of that name")
        });
    }
    let protocol = environment
        .protocol
        .or(online.then_some(ServerProtocol::Project1999));
    if let Some(protocol) = protocol {
        if let Some(index) = presets
            .list
            .iter()
            .position(|preset| preset.protocol == protocol)
        {
            return Ok(index);
        }
        let name = presets::seed_name(protocol).ok_or_else(|| {
            "EQ_PROTOCOL names a server type this client offers no login server of yet".to_owned()
        })?;
        presets.list.push(presets::Preset::new(name, protocol));
        return Ok(presets.list.len() - 1);
    }
    Ok(presets
        .last
        .as_deref()
        .and_then(|last| presets.find(last))
        .or_else(|| {
            presets
                .list
                .iter()
                .position(|preset| presets::is_default(preset.protocol))
        })
        .unwrap_or(0))
}

/// A script on a stock server (`EQEmu` or TAKP) is a local test run: its
/// session refuses every server outside this machine's network, and only then
/// may a `gm` step's fixture helpers run.
fn local_session(script: bool, protocol: Option<ServerProtocol>) -> bool {
    script && protocol.is_some_and(ServerProtocol::is_stock)
}

/// Establish the network constraint before either CLI or workbench actions run.
fn script_session(
    script: Option<&Program>,
    local_test: bool,
    protocol: Option<ServerProtocol>,
) -> Result<bool, String> {
    let local = local_session(script.is_some() || local_test, protocol);
    if local_test && !local {
        return Err("--local-test requires an EQEmu or TAKP server preset".into());
    }
    // A `gm` line may run on any server, as the user may type it (6.584);
    // only its local fixture form needs this session.
    Ok(local)
}

/// The command line, and the installation it names itself, which a launch
/// naming its preset names for it; `EQ_CLIENT_DIR`, which launchers set on
/// every run, names none (see [`start_point`]).
fn parse_arguments() -> (Arguments, Option<PathBuf>) {
    let refuse = |error: clap::Error| -> ! {
        // Help and the version go through here too, and are no failure.
        if error.use_stderr() {
            start_failure::show(&error.to_string());
        }
        error.exit()
    };
    let matches = Arguments::command()
        .try_get_matches()
        .unwrap_or_else(|error| refuse(error));
    let arguments = Arguments::from_arg_matches(&matches).unwrap_or_else(|error| refuse(error));
    let typed = (matches.value_source("eq_dir") == Some(ValueSource::CommandLine))
        .then(|| arguments.eq_dir.clone())
        .flatten();
    (arguments, typed)
}

/// Why a run with no installation to read ends, for a player who has only the
/// client's file. `current` is the folder it started in.
fn no_installation(current: Option<&Path>) -> String {
    let here = current.map_or_else(
        || "the folder it was started in".to_owned(),
        |folder| folder.display().to_string(),
    );
    format!(
        "found no EverQuest installation in {here}. Put the client in your EverQuest folder, the \
         one that holds eqgame.exe, and start it from there."
    )
}

/// The installation a run uses, and whether it is the folder the run started
/// in: `named` by `--eq-dir` or `EQ_CLIENT_DIR` as it stands, else the
/// `current` folder, else the one `saved` for the launch's preset. The last
/// two only if they hold an installation, and `current` not for a run whose
/// `needed` client it clearly isn't.
fn choose_installation(
    named: Option<PathBuf>,
    current: Option<&Path>,
    saved: Option<&Path>,
    needed: Option<InstalledClient>,
) -> Option<(PathBuf, bool)> {
    if let Some(folder) = named {
        return Some((folder, false));
    }
    let holds_one = |folder: &&Path| InstalledClient::installed(folder);
    let fits =
        |folder: &&Path| needed.is_none_or(|it| logins::installation_check(folder, it).is_ok());
    if let Some(folder) = current.filter(holds_one).filter(fits) {
        return Some((folder.to_owned(), true));
    }
    let folder = saved.filter(holds_one)?;
    Some((folder.to_owned(), false))
}

/// The run's installation ([`choose_installation`]), with its map and graphics
/// packs; a run without one ends here. `--online` logs in on the launch's
/// preset at once, so its installation has to be that preset's client's.
fn eq_directory(
    arguments: &mut Arguments,
    settings: Option<&Path>,
    start: Option<&(presets::Presets, logins::Launch)>,
    mode: Mode,
) -> (PathBuf, bool) {
    let preset = start.map(|(presets, launch)| &presets.list[launch.preset]);
    let current = std::env::current_dir().ok();
    let (directory, started_in) = choose_installation(
        arguments.eq_dir.take(),
        current.as_deref(),
        preset.and_then(|preset| preset.installation.as_deref()),
        preset
            .filter(|_| mode == Mode::Online)
            .map(|preset| logins::installed_client(preset.protocol)),
    )
    .unwrap_or_else(|| start_failure::end(2, no_installation(current.as_deref())));
    if let Err(error) = eq_client_assets::maps::validate_map_packs(&directory, &arguments.map_pack)
    {
        start_failure::end(2, format_args!("cannot select map packs: {error}"))
    }
    restore_packs(arguments, &directory, settings);
    (directory, started_in)
}

/// Startup problems print to stderr before the viewer exists; once it
/// runs, the session logs through `tracing` like the viewer.
/// Stops a session whose installation is clearly another client
/// generation's than its server needs, since it would read the wrong files;
/// one it can't tell gets a warning and runs. A viewer with no server only
/// warns.
fn check_installation(eq_directory: &Path, client: InstalledClient, mode: Mode) {
    match logins::installation_check(eq_directory, client) {
        Err(reason) if mode == Mode::Online => start_failure::end(2, reason),
        Err(warning) | Ok(Some(warning)) => eprintln!("warning: {warning}"),
        Ok(None) => (),
    }
}

/// Prints `--gap-report` over `paths`, or exits with its error.
fn gap_report(paths: &[PathBuf], arguments: &Arguments) {
    let settings = arguments
        .settings_dir
        .clone()
        .or_else(default_settings_directory);
    match gaps::report(paths, settings.as_deref(), arguments.samples) {
        Ok(report) => print!("{report}"),
        Err(error) => start_failure::end(2, error),
    }
}

/// A panic reaches the log, and with it the log file, a crash report once
/// the settings folder is known, and the standard error stream.
fn report_panics() {
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        tracing::error!("The client panicked: {panic}");
        eq_client_crash::report_panic(panic);
        report(panic);
    }));
}

// Startup runs before the viewer installs its tracing subscriber.
fn texture_warning(error: &std::io::Error) {
    eprintln!("warning: could not read graphics pack, using installed textures: {error}");
}

/// The zone the window opens on and the layout it was read in, which the
/// session and the viewer then share. A run that logs in opens on none, since
/// the login screens cover it. A zone that can't be read ends the run, and so
/// does a folder without it, which holds no installation to log in with.
fn first_zone(
    eq_directory: &Path,
    arguments: &Arguments,
    mode: Mode,
) -> (ZoneAsset, eq_client_assets::LayoutInForce) {
    let layout = eq_client_assets::LayoutInForce::default();
    if arguments
        .force_qol
        .contains(&eq_client_core::qol::Fix::RevampedZones)
    {
        layout.set(eq_client_assets::ZoneLayout::Revamped);
    }
    if mode != Mode::Offline {
        return match zone_installed(eq_directory, &arguments.zone, layout.get()) {
            Ok(()) => (ZoneAsset::default(), layout),
            Err(error) => start_failure::end(1, error),
        };
    }
    let read = eq_client_assets::graphics_packs::read_textures(
        &arguments.graphics_pack,
        |ids| {
            eq_client_assets::load_zone_with_graphics(
                eq_directory,
                &arguments.zone,
                layout.get(),
                ids,
            )
        },
        texture_warning,
    );
    match read {
        Ok(zone) => (zone, layout),
        Err(error) => start_failure::end(1, error),
    }
}

/// Whether the installation holds a zone, by its archive alone.
fn zone_installed(
    eq_directory: &Path,
    zone: &str,
    layout: eq_client_assets::ZoneLayout,
) -> Result<(), eq_client_assets::LoadError> {
    let path = eq_client_assets::zone_source(eq_directory, zone, layout)?
        .path()
        .to_owned();
    match std::fs::File::open(&path) {
        Ok(_) => Ok(()),
        Err(source) => Err(eq_client_assets::LoadError::OpenArchive { path, source }),
    }
}

fn preview_character(
    eq_directory: &Path,
    arguments: &Arguments,
    graphics: &eq_client_assets::graphics_packs::GraphicsPacks,
) -> Option<eq_client_assets::characters::CharacterAsset> {
    let archive = eq_directory.join("global_chr.s3d");
    eq_client_assets::graphics_packs::read_textures(
        &arguments.graphics_pack,
        |ids| {
            if ids.is_empty() {
                eq_client_assets::characters::load_character(&archive, &arguments.character_model)
            } else {
                eq_client_assets::characters::load_character_with_graphics(
                    &archive,
                    &arguments.character_model,
                    graphics,
                )
            }
        },
        texture_warning,
    )
    .inspect_err(|error| eprintln!("Character preview unavailable: {error}"))
    .ok()
}

fn restore_packs(arguments: &mut Arguments, directory: &Path, settings: Option<&Path>) {
    use eq_client_assets::pack_paths::PackKind;
    let Some(settings) = settings else { return };
    for (kind, ids) in [
        (PackKind::Maps, &mut arguments.map_pack),
        (PackKind::Graphics, &mut arguments.graphics_pack),
    ] {
        if let Err(error) = eq_client_render::packs::restore(settings, directory, kind, ids) {
            eprintln!("warning: could not restore {kind:?} packs: {error}");
        }
    }
}

fn main() {
    // Before anything prints or opens a file.
    #[cfg(windows)]
    console::close_own();
    report_panics();
    let (mut arguments, typed_installation) = parse_arguments();
    if let Some(paths) = &arguments.gap_report {
        gap_report(paths, &arguments);
        return;
    }
    if arguments.check_script {
        std::process::exit(script_check_exit(
            arguments.script.as_deref().expect("Clap requires --script"),
        ));
    }
    println!("eq-client {BUILD_IDENTITY}");
    // Validate every local input before the session logs in.
    let (script, script_follow) = script_input(&arguments);
    let mode =
        mode(&arguments, script.as_ref()).unwrap_or_else(|error| start_failure::end(2, error));
    let settings = arguments
        .settings_dir
        .clone()
        .or_else(default_settings_directory);
    crash_reports(settings.as_deref(), arguments.crash_test);
    let start = (mode != Mode::Offline).then(|| {
        start_point(
            &arguments,
            mode,
            settings.as_deref(),
            typed_installation.as_deref(),
        )
        .unwrap_or_else(|error| start_failure::end(2, error))
    });
    let early_warnings = start
        .iter()
        .filter_map(|(presets, _)| presets.unread.clone())
        .collect();
    let protocol = start
        .as_ref()
        .map(|(presets, launch)| presets.list[launch.preset].protocol);
    let local = script_session(script.as_ref(), arguments.local_test, protocol)
        .unwrap_or_else(|error| start_failure::end(2, error));
    let (eq_directory, started_in) =
        eq_directory(&mut arguments, settings.as_deref(), start.as_ref(), mode);
    let client = start
        .as_ref()
        .map(|(presets, launch)| run_client(presets, launch.preset, mode, &eq_directory));
    let graphics = eq_client_assets::graphics_packs::GraphicsPacks::open(
        &eq_directory,
        &arguments.graphics_pack,
    )
    .unwrap_or_else(|error| {
        start_failure::end(2, format_args!("cannot select graphics packs: {error}"))
    });
    let (zone, zone_layout) = first_zone(&eq_directory, &arguments, mode);
    if mode == Mode::Offline {
        print_summary(&zone);
    }
    if arguments.inspect_only {
        return;
    }

    let character = (mode == Mode::Offline)
        .then(|| preview_character(&eq_directory, &arguments, &graphics))
        .flatten();
    // The window's display, kept by the viewer for the session's weekly
    // machine report, which is made off the window's thread.
    let display = DisplaySnapshot::default();
    let source = match start {
        None => offline_source(&arguments),
        Some(start) => online_source(
            start,
            mode,
            logins::Installation {
                directory: eq_directory.clone(),
                client: client.unwrap_or_default(),
                started_in,
            },
            settings.clone(),
            session_options(
                &arguments,
                (&eq_directory, settings.as_deref()),
                &zone_layout,
                local,
                display.clone(),
            ),
        ),
    };
    println!("Controls: WASD moves; right-drag orbits; the wheel zooms.");
    let config = viewer_config(
        arguments,
        client,
        (eq_directory, zone_layout, settings),
        (script, script_follow),
        (local, display),
        early_warnings,
    );
    let exit = run_reported(|| eq_client_render::run(zone, character, config, source));
    tracing::info!("The client ends with status {exit}");
    std::process::exit(exit);
}

/// Runs the window. From here to its end, a run that ends with no word is
/// reported by the next launch, and the watchdog reports a stuck window. A
/// panic has written its report and printed itself already, and ends the
/// client with Rust's own status for one.
fn run_reported(window: impl FnOnce() -> i32) -> i32 {
    let run = eq_client_crash::Run::begin();
    eq_client_crash::start_watchdog();
    let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(window));
    if let Some(run) = run {
        run.end();
    }
    ended.unwrap_or(101)
}

/// Starts writing crash and hang reports into the settings folder, and
/// reports any earlier run that ended without a word, before this run's
/// log replaces that run's.
fn crash_reports(settings_directory: Option<&Path>, test: Option<CrashTest>) {
    let Some(settings_directory) = settings_directory else {
        return;
    };
    eq_client_crash::configure(settings_directory, BUILD_IDENTITY, test.map(Into::into));
    for report in eq_client_crash::report_unclean_ends() {
        eprintln!(
            "warning: an earlier run ended without a word; wrote a crash report to {}",
            report.display()
        );
    }
}

/// The number of one of the live login scene's spots, or 0 for any.
fn login_spot(value: &str) -> Result<u8, String> {
    let spots = eq_client_core::login_chase::SPOTS.len();
    value
        .parse()
        .ok()
        .filter(|spot| usize::from(*spot) <= spots)
        .ok_or_else(|| format!("expected a number from 0 to {spots}"))
}

/// Reject a face the editor would otherwise silently reset to its default.
fn creation_draft(face: &str) -> Result<Draft, &'static str> {
    let invalid = "choose a classic face from 0 to 7";
    let face = face.parse::<u8>().map_err(|_| invalid)?;
    let mut draft = Draft::new(Rules::Classic, None, 0);
    draft.name = "Testhero".into();
    draft.character.face = face;
    draft.reconcile();
    if draft.character.face != face {
        return Err(invalid);
    }
    Ok(draft)
}

/// Reads a zone's sky, time type, fog colour and fog distances, and how far its
/// view reaches where that is given.
fn zone_sky(text: &str) -> Result<(ZoneSky, Option<[f32; 2]>), String> {
    let parts: Vec<_> = text.split(',').map(str::trim).collect();
    let [sky, time_type, red, green, blue, near, far, clip @ ..] = &parts[..] else {
        return Err(
            "expected SKY,TIME_TYPE,RED,GREEN,BLUE,NEAR,FAR[,MIN_CLIP,MAX_CLIP]".to_owned(),
        );
    };
    let byte = |text: &str| {
        text.parse::<u8>()
            .map_err(|_| format!("{text:?}: expected a number from 0 to 255"))
    };
    let distance = |text: &str| {
        text.parse::<f32>()
            .ok()
            .filter(|distance| distance.is_finite() && *distance >= 0.0)
            .ok_or_else(|| format!("{text:?}: expected a distance"))
    };
    let fog = Fog {
        color: [byte(red)?, byte(green)?, byte(blue)?],
        near: distance(near)?,
        far: distance(far)?,
    };
    let sky = ZoneSky {
        sky: byte(sky)?,
        time_type: byte(time_type)?,
        fog: [fog; 4],
    };
    let clip = match clip {
        [] => None,
        [min, max] => Some([distance(min)?, distance(max)?]),
        _ => return Err("expected MIN_CLIP and MAX_CLIP after FAR, or neither".to_owned()),
    };
    if clip.is_some_and(|[min, max]| min > max) {
        return Err("expected a MIN_CLIP no farther than MAX_CLIP".to_owned());
    }
    Ok((sky, clip))
}

/// Configures the synthetic content of an offline run.
fn offline_source(arguments: &Arguments) -> Source {
    Source::Offline(Preview {
        player: arguments.demo_player,
        sky: arguments.demo_sky.map(|(sky, _)| sky),
        clip: arguments.demo_sky.and_then(|(_, clip)| clip),
        entities: arguments.demo_entities,
        inventory: arguments.demo_inventory,
        bank: arguments.demo_bank,
        spellbook: arguments.demo_spellbook,
        character_select: arguments.demo_character_select,
        creation: arguments.demo_character_creation.clone(),
        trade: arguments.demo_trade.map(Into::into),
        weather: arguments.demo_weather.map(Into::into),
        ..Preview::default()
    })
}

/// The login screens, over the presets and the run's installation, and for
/// `--online` a session already logging in on the launch's preset.
fn online_source(
    (presets, launch): (presets::Presets, logins::Launch),
    mode: Mode,
    installation: logins::Installation,
    settings_directory: Option<PathBuf>,
    options: session::SessionOptions,
) -> Source {
    let preset = launch.preset;
    let launcher = logins::Launcher::new(
        presets,
        settings_directory,
        installation,
        options,
        (launch, std::env::args_os().skip(1).collect()),
    );
    let session = (mode == Mode::Online).then(|| launch_session(&launcher, preset));
    Source::Online {
        logins: Box::new(launcher),
        session,
    }
}

/// What every session of the run shares, whichever preset it logs in on:
/// among it, the installation and this client's settings directory, and the
/// window's `display` as the machine's weekly report gives it.
fn session_options(
    arguments: &Arguments,
    (install, settings): (&Path, Option<&Path>),
    zone_layout: &eq_client_assets::LayoutInForce,
    local_only: bool,
    display: DisplaySnapshot,
) -> session::SessionOptions {
    session::SessionOptions {
        install: install.to_path_buf(),
        zone_layout: zone_layout.clone(),
        settings: settings.map(Path::to_path_buf),
        display,
        seconds: arguments.session_seconds,
        local_only,
        auto_eat: if arguments.auto_eat_anything {
            eq_client_core::food::AutoEat::Anything
        } else {
            eq_client_core::food::AutoEat::Plain
        },
    }
}

/// The presets, and the launch's own preset, login server, world and
/// character. A launch naming its preset (`--preset` or `EQ_PRESET`) and,
/// on the command line, its installation (`--eq-dir`) names that
/// installation for the preset, if it names none yet, as a preset needing
/// one says on the login screen.
fn start_point(
    arguments: &Arguments,
    mode: Mode,
    settings_directory: Option<&Path>,
    typed_installation: Option<&Path>,
) -> Result<(presets::Presets, logins::Launch), String> {
    let environment = presets::Endpoint::from_environment()?;
    let mut presets = presets::Presets::load(settings_directory, &environment);
    if presets.list.is_empty() {
        presets.list = presets::Presets::seeded(&environment).list;
    }
    let preset = launch_preset(
        &mut presets,
        arguments.preset.as_deref(),
        &environment,
        mode == Mode::Online,
    )?;
    // EQ_PROTOCOL's type and --online's pick choose what to play but name
    // no installation: launchers set them on every run.
    if arguments.preset.is_some()
        && let Some(directory) = typed_installation
        && presets.name_installation(preset, directory)
    {
        presets.save(settings_directory, preset);
    }
    let given = |value: &Option<String>| value.as_deref().unwrap_or_default().trim().to_owned();
    let launch = logins::Launch {
        preset,
        named: arguments.preset.is_some()
            || environment.protocol.is_some()
            || environment.host.is_some(),
        endpoint: environment,
        server: given(&arguments.server),
        character: given(&arguments.character),
    };
    if mode == Mode::Online && (arguments.script.is_some() || arguments.script_control.is_some()) {
        launch.takes_script(&presets, preset)?;
    }
    Ok((presets, launch))
}

/// The session `--online` begins at launch, with the environment's account
/// and password; a run that cannot begin it ends before the window opens.
fn launch_session(launcher: &logins::Launcher, preset: usize) -> eq_client_render::Session {
    let variable = |name| {
        std::env::var(name).unwrap_or_else(|_| {
            start_failure::end(2, format_args!("--online needs {name} in the environment"))
        })
    };
    let (account, password) = (
        variable("EQ_ACCOUNT"),
        zeroize::Zeroizing::new(variable("EQ_PASSWORD")),
    );
    let login = launcher
        .login(preset, &account, &password)
        .unwrap_or_else(|reason| start_failure::end(2, reason));
    launcher.start(login).unwrap_or_else(|error| {
        eprintln!("Cannot start session: {error:#}");
        std::process::exit(1);
    })
}

/// Viewer settings from the command line and the validated script, for a
/// run reading its installation as `client`'s, none offline.
fn viewer_config(
    arguments: Arguments,
    client: Option<InstalledClient>,
    (eq_directory, zone_layout, settings_directory): (
        PathBuf,
        eq_client_assets::LayoutInForce,
        Option<PathBuf>,
    ),
    (script, script_follow): ScriptInput,
    (local, display): (bool, DisplaySnapshot),
    early_warnings: Vec<String>,
) -> ViewerConfig {
    ViewerConfig {
        build_identity: Some(BUILD_IDENTITY),
        early_warnings,
        shader_compiler: SHADER_COMPILER.map(eq_client_render::PackedCompiler),
        estimate_titanium_resources: crate::generations::installed(client.unwrap_or_default())
            .estimates_resources,
        projection: match arguments.camera {
            CameraStyle::Perspective => ProjectionStyle::Perspective,
            CameraStyle::Orthographic => ProjectionStyle::Orthographic,
        },
        screenshot: arguments.screenshot,
        login_scene: arguments.demo_login_scene,
        screenshot_after: arguments.screenshot_after,
        start_position: arguments
            .start_x
            .zip(arguments.start_y)
            .map(|(x, y)| WorldPosition {
                x,
                y,
                z: arguments.start_z.unwrap_or(0.0),
                heading: arguments.start_heading.unwrap_or(0.0),
            }),
        start_height_known: arguments.start_z.is_some(),
        camera_distance: arguments.camera_distance,
        terrain_only: arguments.terrain_only,
        eq_directory: Some(eq_directory),
        zone_layout,
        installed_client: client.unwrap_or_default(),
        entity_distance: arguments.entity_distance,
        forced_qol: arguments.force_qol.clone(),
        option_defaults: {
            let mut defaults = eq_client_core::options::Options {
                show_helm: !arguments.hide_own_helm,
                ..eq_client_core::options::Options::default()
            };
            defaults.qol.set(
                eq_client_core::qol::Fix::SkipModifiedFood,
                !arguments.auto_eat_anything,
            );
            if arguments.better_water {
                defaults
                    .qol
                    .set(eq_client_core::qol::Fix::BetterWater, true);
            }
            defaults
        },
        max_fps: arguments
            .max_fps
            .map(|cap| u16::try_from(cap.min(1000)).unwrap_or(1000)),
        script,
        script_follow,
        script_start_unfocused: arguments.script_background,
        script_run_length: arguments.script_run_length,
        script_control: arguments.script_control,
        script_editor: arguments.script_editor,
        script_path: arguments.script.clone(),
        hide_script_pointer: arguments.hide_script_pointer,
        local_session: local,
        ui_skin: arguments.ui_skin,
        map_packs: arguments.map_pack,
        graphics_packs: arguments.graphics_pack,
        bench: arguments
            .bench
            .map(|output| eq_client_render::bench::BenchConfig {
                output,
                warmup: std::time::Duration::from_secs_f32(arguments.bench_warmup),
                measure: std::time::Duration::from_secs_f32(arguments.bench_seconds),
            }),
        settings_directory,
        window_position: arguments.window_position,
        window_title: arguments.window_title,
        window_size: arguments.window_size,
        debug_overlay: arguments.debug_overlay,
        navmesh: !arguments.no_navmesh,
        display,
        music_soundfont: arguments.soundfont,
        // Read from the installation as the viewer starts.
        no_sound: false,
    }
}

/// The official client a run's installation holds, whose own settings files
/// the viewer reads by that client's rules. `--online` logs in on the
/// launch's preset at once, so its run holds that preset's, as before
/// presets; at the login screen, it is the one the presets name there (see
/// [`logins::client_at`]). Offline, none: the installation is read as
/// Titanium's. Checked against the installation's own files first
/// ([`check_installation`]).
fn run_client(
    presets: &presets::Presets,
    launch: usize,
    mode: Mode,
    directory: &Path,
) -> InstalledClient {
    let client = if mode == Mode::Online {
        logins::installed_client(presets.list[launch].protocol)
    } else {
        logins::client_at(presets, launch, directory)
    };
    check_installation(directory, client, mode);
    client
}

/// The validated script and, when following, where to keep reading it.
type ScriptInput = (Option<Program>, Option<(PathBuf, usize)>);

fn script_input(arguments: &Arguments) -> ScriptInput {
    let Some(path) = arguments.script.as_deref() else {
        return (None, None);
    };
    let (steps, read) = load_script(path, arguments.script_follow);
    (
        Some(steps),
        arguments.script_follow.then(|| (path.to_path_buf(), read)),
    )
}

/// Reads and validates a key script, exiting on any invalid line;
/// also returns how many bytes were read, where following resumes. A followed
/// script is read only through its last complete line, since its writer may be
/// partway through the next.
fn load_script(path: &Path, follow: bool) -> (Program, usize) {
    eq_client_render::script::read_source(path)
        .map_err(|error| error.to_string())
        .and_then(|text| {
            let read = if follow {
                text.rfind('\n').map_or(0, |end| end + 1)
            } else {
                text.len()
            };
            Program::parse(
                &text[..read],
                path.parent().unwrap_or_else(|| Path::new(".")),
            )
            .map(|steps| (steps, read))
            .map_err(|error| error.to_string())
        })
        .unwrap_or_else(|error| {
            eprintln!("Invalid script: {error}");
            std::process::exit(2);
        })
}

/// Parses the complete source without constructing a session or running a step.
fn check_script(path: &Path) -> Result<usize, String> {
    let text = eq_client_render::script::read_source(path)
        .map_err(|_| "Unable to read script source".to_owned())?;
    Program::parse(&text, path.parent().unwrap_or_else(|| Path::new(".")))
        .map(|program| program.statement_count())
        .map_err(|error| {
            error.line.map_or_else(
                || "Invalid script syntax".to_owned(),
                |line| format!("Invalid script syntax at line {line}"),
            )
        })
}

/// Prints only syntax status/count or an error line, never source text or paths.
fn script_check_exit(path: &Path) -> i32 {
    match check_script(path) {
        Ok(count) => {
            println!("Script syntax valid: {count} statements");
            0
        }
        Err(error) => {
            eprintln!("Script syntax check failed: {error}");
            2
        }
    }
}

/// A `--force-qol` key: a quality-of-life setting the player could turn off.
fn parse_forced_fix(key: &str) -> Result<eq_client_core::qol::Fix, String> {
    eq_client_core::qol::Fix::from_key(key)
        .filter(|fix| fix.is_setting())
        .ok_or_else(|| format!("no quality-of-life setting `{key}`"))
}

/// `eq-client` in the platform's per-user settings directory.
fn default_settings_directory() -> Option<PathBuf> {
    let variable = |name| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let base = if cfg!(windows) {
        variable("APPDATA")
    } else if cfg!(target_os = "macos") {
        variable("HOME").map(|home| home.join("Library").join("Application Support"))
    } else {
        variable("XDG_CONFIG_HOME").or_else(|| variable("HOME").map(|home| home.join(".config")))
    };
    base.map(|base| base.join("eq-client"))
}

fn print_summary(zone: &ZoneAsset) {
    println!("Zone: {}", zone.short_name);
    println!("Primitives: {}", zone.primitives.len());
    println!("Triangles: {}", zone.triangle_count());
    println!("Textures: {}", zone.textures.len());
    println!("Object models: {}", zone.models.len());
    println!("Placed objects: {}", zone.objects.len());
    if let Some((min, max)) = zone.bounds() {
        println!("Bounds: {min:?} to {max:?}");
    }
}

#[cfg(test)]
mod tests;
