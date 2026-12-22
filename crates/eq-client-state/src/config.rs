//! How the viewer was launched: the settings every part of the client reads.
use bevy::prelude::*;
use eq_client_core::WorldPosition;
use std::path::PathBuf;
use std::time::Duration;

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
    /// The layout of the zone on screen, which the session's own zone reads
    /// follow.
    pub zone_layout: eq_client_assets::LayoutInForce,
    /// Ordered read-only map pack IDs. An empty list keeps conventional maps.
    pub map_packs: Vec<String>,
    /// Read-only texture packs, lowest priority first. Empty uses installed textures.
    pub graphics_packs: Vec<String>,
    /// Which official client that installation holds, which decides how its
    /// own settings files are read.
    pub installed_client: eq_client_assets::ui::InstalledClient,
    /// How far spawns are drawn at most, in EQ units, where nearer than the
    /// scene's far plane; None draws them to the far plane.
    pub entity_distance: Option<f32>,
    /// Optional read-only live validation action.
    pub validation: Option<ValidationAction>,
    /// Optional attended key script driven through the normal input paths.
    pub script: Option<eq_client_script::Program>,
    /// Open the script workbench at launch without starting a scenario.
    pub script_editor: bool,
    /// The script source's path, also offered in the workbench.
    pub script_path: Option<PathBuf>,
    /// Script file and byte offset to keep reading appended steps from.
    pub script_follow: Option<(PathBuf, usize)>,
    /// Explicit input ownership for CLI scripts and later opt-in recovery runs.
    /// Background mode requests an initially non-activating window.
    pub script_input_mode: InputMode,
    /// Ask for a window that does not take focus as it opens
    /// (`--script-background`).
    pub script_start_unfocused: bool,
    /// How long the player lets each script run go (`--script-run-length`);
    /// the workbench's selector starts from it.
    pub script_run_length: eq_client_script::RunLength,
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
    pub bench: Option<BenchConfig>,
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
    /// The program's own instruments are not used (labelled departure
    /// `music-sound-font`, item 6.503).
    pub music_soundfont: Option<PathBuf>,
    /// Whether the installation holds a `nosound.txt`, which turns the
    /// official client's sound off (read R49-7 c). Set at start; this client
    /// then plays no sound, emitter or music either [I: that it silences
    /// music too].
    pub no_sound: bool,
}

impl ViewerConfig {
    /// The installed official client's own settings, read by the rules of its
    /// generation; None without an installation.
    pub fn official_settings(
        &self,
    ) -> Option<Box<dyn eq_client_assets::ui::OfficialSettings + '_>> {
        self.eq_directory
            .as_deref()
            .map(|directory| self.installed_client.settings(directory))
    }
}

/// The viewer's settings, as a resource every system can read.
#[derive(Resource, Default)]
pub struct ViewerSettings(pub ViewerConfig);

/// What a bench run measures and where it writes the result.
#[derive(Clone, Debug, PartialEq)]
pub struct BenchConfig {
    /// The JSON file the figures are written to.
    pub output: PathBuf,
    /// Seconds to wait after the scene is ready before measuring, so
    /// textures and first-use pipelines are in place.
    pub warmup: Duration,
    /// Seconds to measure; the camera makes one whole turn in this time.
    pub measure: Duration,
}

/// How a script shares the primary window with genuine user input.
///
/// This resource also records the launch policy between runs. Creating a new
/// the renderer's `Script` still requires explicitly applying it with `input_mode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Resource)]
pub enum InputMode {
    /// Require focus on public servers; retain offline/local test behavior.
    #[default]
    Attended,
    /// Yield to genuine keyboard, button or wheel input, and end when the
    /// player's own movement keys take the character. Passive window focus
    /// and pointer presence do not interrupt a background run.
    Background,
}
