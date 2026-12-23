//! The scene list: what each scene shows, how the client is launched to draw
//! it, and how closely a new picture must match its baseline.
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::{collections::BTreeSet, path::Path};

/// The whole scene file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneFile {
    /// Settings every scene starts from.
    pub defaults: Defaults,
    /// The scenes, in run order.
    pub scenes: Vec<Scene>,
}

/// Settings shared by every scene unless the scene sets its own.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Defaults {
    /// Client area, `WIDTHxHEIGHT`.
    pub window_size: String,
    /// Seconds to wait after the scene is ready before the capture.
    pub settle_seconds: f32,
    /// Quality-of-life looks forced on for every scene (`--force-qol`).
    #[serde(default)]
    pub force_qol: Vec<String>,
    /// Longest a single capture may take before it is stopped.
    pub timeout_seconds: u64,
    /// How closely a picture must match its baseline.
    pub tolerance: Tolerance,
}

/// How far a new picture may drift from its baseline and still pass.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Tolerance {
    /// A pixel counts as changed when any colour channel moves more than this
    /// (0 to 255).
    pub channel: u8,
    /// The share of all unmasked pixels that may change (0 to 1).
    pub changed_fraction: f64,
    /// Side of the square tiles checked one by one, in pixels.
    pub tile: u32,
    /// The share of one tile's unmasked pixels that may change (0 to 1).
    /// Catches small local breaks that a whole-picture share hides.
    pub tile_fraction: f64,
    /// How far the picture's mean brightness may move (0 to 255). Catches a
    /// scene drawn uniformly darker or lighter, where no single pixel moves
    /// past `channel`.
    pub mean_luma: f64,
}

/// Partial tolerance a scene may set; unset fields keep the defaults.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToleranceOverride {
    channel: Option<u8>,
    changed_fraction: Option<f64>,
    tile: Option<u32>,
    tile_fraction: Option<f64>,
    mean_luma: Option<f64>,
}

impl Tolerance {
    fn with(self, changes: ToleranceOverride) -> Self {
        Self {
            channel: changes.channel.unwrap_or(self.channel),
            changed_fraction: changes.changed_fraction.unwrap_or(self.changed_fraction),
            tile: changes.tile.unwrap_or(self.tile),
            tile_fraction: changes.tile_fraction.unwrap_or(self.tile_fraction),
            mean_luma: changes.mean_luma.unwrap_or(self.mean_luma),
        }
    }
}

/// An offline preview the client can draw without a server.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Demo {
    /// A synthetic player and nothing else.
    Player,
    /// Synthetic moving players and creatures.
    Entities,
    /// Synthetic inventory.
    Inventory,
    /// Bank storage; needs `inventory`.
    Bank,
    /// Synthetic spellbook.
    Spellbook,
    /// Character selection.
    CharacterSelect,
    /// A corpse's loot.
    Loot,
    /// A merchant's goods.
    Merchant,
    /// A trade with another player.
    Trade,
}

impl Demo {
    /// The client's arguments for the preview.
    const fn arguments(self) -> &'static [&'static str] {
        match self {
            Self::Player => &["--demo-player"],
            Self::Entities => &["--demo-entities"],
            Self::Inventory => &["--demo-inventory"],
            Self::Bank => &["--demo-bank"],
            Self::Spellbook => &["--demo-spellbook"],
            Self::CharacterSelect => &["--demo-character-select"],
            Self::Loot => &["--demo-trade", "loot"],
            Self::Merchant => &["--demo-trade", "merchant"],
            Self::Trade => &["--demo-trade", "trade"],
        }
    }

    /// Whether the preview opens one of the windows `--demo-trade` picks from.
    const fn picks_trade_window(self) -> bool {
        matches!(self, Self::Loot | Self::Merchant | Self::Trade)
    }
}

/// The sky and fog a zone's server sends for it.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sky {
    /// The sky the zone shows; zero for none.
    kind: u8,
    /// Which light a zone without a sky takes.
    time_type: u8,
    /// Red, green and blue.
    fog: [u8; 3],
    /// Where the fog begins and where it hides everything.
    fog_range: [f32; 2],
    /// The zone's least and greatest clip distance. The original's fog ends
    /// between them, by the Far Clip Plane setting.
    #[serde(default)]
    clip: Option<[f32; 2]>,
}

impl Sky {
    fn argument(self) -> String {
        let Self {
            kind,
            time_type,
            fog: [red, green, blue],
            fog_range: [near, far],
            clip,
        } = self;
        let clip = clip.map_or_else(String::new, |[min, max]| format!(",{min},{max}"));
        format!("{kind},{time_type},{red},{green},{blue},{near},{far}{clip}")
    }
}

/// Synthetic weather held steady for the whole capture. A scene without one
/// has none: offline zones get no weather report.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Weather {
    /// Light rain.
    LightRain,
    /// Heavy rain.
    HeavyRain,
    /// Snow.
    Snow,
}

impl Weather {
    const fn kind(self) -> &'static str {
        match self {
            Self::LightRain => "light-rain",
            Self::HeavyRain => "heavy-rain",
            Self::Snow => "snow",
        }
    }
}

/// A rectangle left out of the comparison, in pixels of the captured
/// picture: `[x, y, width, height]`.
pub type Mask = [u32; 4];

/// One picture to capture and compare.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    /// File name stem; letters, digits and dashes.
    pub name: String,
    /// What a reviewer should look at in this picture.
    pub guards: String,
    /// Zone short name.
    pub zone: String,
    /// Start spot as EQ `[x, y]` or `[x, y, z]`; the zone's own start when unset.
    #[serde(default)]
    pub start: Option<Vec<f32>>,
    /// Start heading, 0 to 512 with 0 north; needs `start`.
    #[serde(default)]
    pub heading: Option<f32>,
    /// Camera distance from the character.
    #[serde(default)]
    pub camera_distance: Option<f32>,
    /// Offline previews to show.
    #[serde(default)]
    pub demo: Vec<Demo>,
    /// The zone's sky and fog; needs the `player` preview.
    #[serde(default)]
    pub sky: Option<Sky>,
    /// Weather to hold steady; none when unset.
    #[serde(default)]
    pub weather: Option<Weather>,
    /// Classic model code for the offline character, such as `HUM` or `ELF`.
    #[serde(default)]
    pub character_model: Option<String>,
    /// Seconds after readiness before the capture; the default when unset.
    #[serde(default)]
    pub settle_seconds: Option<f32>,
    /// Looks forced on in addition to the defaults.
    #[serde(default)]
    pub force_qol: Vec<String>,
    /// Draw no placed objects (`--terrain-only`).
    #[serde(default)]
    pub terrain_only: bool,
    /// Regions that move on their own between identical runs.
    #[serde(default)]
    pub masks: Vec<Mask>,
    /// Tolerance changes for this scene only.
    #[serde(default)]
    pub tolerance: ToleranceOverride,
}

impl SceneFile {
    /// Reads and checks a scene file.
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading scene file {}", path.display()))?;
        let file: Self = serde_json::from_str(&text)
            .with_context(|| format!("parsing scene file {}", path.display()))?;
        file.check()?;
        Ok(file)
    }

    fn check(&self) -> Result<()> {
        let mut names = BTreeSet::new();
        for scene in &self.scenes {
            if scene.name.is_empty()
                || !scene
                    .name
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || character == '-')
            {
                bail!(
                    "scene name {:?}: use letters, digits and dashes",
                    scene.name
                );
            }
            if !names.insert(scene.name.as_str()) {
                bail!("scene {} is listed twice", scene.name);
            }
            if let Some(start) = &scene.start
                && !(2..=3).contains(&start.len())
            {
                bail!("scene {}: start is [x, y] or [x, y, z]", scene.name);
            }
            if scene.heading.is_some() && scene.start.is_none() {
                bail!("scene {}: heading needs a start spot", scene.name);
            }
            if scene.demo.contains(&Demo::Bank) && !scene.demo.contains(&Demo::Inventory) {
                bail!(
                    "scene {}: the bank preview needs the inventory preview",
                    scene.name
                );
            }
            if scene.sky.is_some() && !scene.demo.contains(&Demo::Player) {
                bail!("scene {}: a sky needs the player preview", scene.name);
            }
            if scene
                .demo
                .iter()
                .filter(|demo| demo.picks_trade_window())
                .count()
                > 1
            {
                bail!("scene {}: use one of loot, merchant and trade", scene.name);
            }
            let tolerance = self.tolerance(scene);
            if tolerance.tile == 0 {
                bail!("scene {}: tile size must be above zero", scene.name);
            }
        }
        Ok(())
    }

    /// The scene's tolerance with its own changes applied.
    pub fn tolerance(&self, scene: &Scene) -> Tolerance {
        self.defaults.tolerance.with(scene.tolerance)
    }

    /// The scenes whose names start with one of `only`, or every scene.
    pub fn selected<'a>(&'a self, only: &'a [String]) -> impl Iterator<Item = &'a Scene> + 'a {
        self.scenes.iter().filter(move |scene| {
            only.is_empty()
                || only
                    .iter()
                    .any(|prefix| scene.name.starts_with(prefix.as_str()))
        })
    }

    /// The client's arguments for one scene, without the install, settings
    /// folder and output path.
    pub fn arguments(&self, scene: &Scene) -> Vec<String> {
        let mut arguments = vec![
            "--offline".to_owned(),
            "--zone".to_owned(),
            scene.zone.clone(),
            "--window-size".to_owned(),
            self.defaults.window_size.clone(),
            "--screenshot-after".to_owned(),
            scene
                .settle_seconds
                .unwrap_or(self.defaults.settle_seconds)
                .to_string(),
        ];
        for key in self.defaults.force_qol.iter().chain(&scene.force_qol) {
            arguments.extend(["--force-qol".to_owned(), key.clone()]);
        }
        if let Some(start) = &scene.start {
            let names = ["--start-x", "--start-y", "--start-z"];
            for (name, value) in names.iter().zip(start) {
                arguments.extend([(*name).to_owned(), value.to_string()]);
            }
        }
        if let Some(heading) = scene.heading {
            arguments.extend(["--start-heading".to_owned(), heading.to_string()]);
        }
        if let Some(distance) = scene.camera_distance {
            arguments.extend(["--camera-distance".to_owned(), distance.to_string()]);
        }
        if let Some(model) = &scene.character_model {
            arguments.extend(["--character-model".to_owned(), model.clone()]);
        }
        if scene.terrain_only {
            arguments.push("--terrain-only".to_owned());
        }
        arguments.extend(
            scene
                .demo
                .iter()
                .flat_map(|demo| demo.arguments())
                .map(|&argument| argument.to_owned()),
        );
        if let Some(sky) = scene.sky {
            arguments.extend(["--demo-sky".to_owned(), sky.argument()]);
        }
        if let Some(weather) = scene.weather {
            arguments.extend(["--demo-weather".to_owned(), weather.kind().to_owned()]);
        }
        arguments
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(scenes: &str) -> Result<SceneFile> {
        let text = format!(
            r#"{{"defaults": {{"window_size": "1600x900", "settle_seconds": 3,
                "force_qol": ["better_water"], "timeout_seconds": 90,
                "tolerance": {{"channel": 20, "changed_fraction": 0.003, "tile": 32,
                               "tile_fraction": 0.1, "mean_luma": 3}}}},
                "scenes": [{scenes}]}}"#
        );
        let file: SceneFile = serde_json::from_str(&text)?;
        file.check()?;
        Ok(file)
    }

    #[test]
    fn a_scene_becomes_the_client_arguments_in_order() {
        let file = file(
            r#"{"name": "docks", "guards": "water", "zone": "freporte",
                "start": [10, -20.5], "heading": 128, "camera_distance": 40,
                "demo": ["inventory", "bank"], "force_qol": ["rich_lighting"],
                "settle_seconds": 5}"#,
        )
        .unwrap();
        let arguments = file.arguments(&file.scenes[0]);
        assert_eq!(
            arguments.join(" "),
            "--offline --zone freporte --window-size 1600x900 --screenshot-after 5 \
             --force-qol better_water --force-qol rich_lighting --start-x 10 --start-y -20.5 \
             --start-heading 128 --camera-distance 40 --demo-inventory --demo-bank"
        );
    }

    #[test]
    fn only_a_scene_that_names_weather_gets_any() {
        let scenes = file(
            r#"{"name": "field", "guards": "grass", "zone": "ecommons"},
               {"name": "snow", "guards": "flakes", "zone": "ecommons", "weather": "snow"}"#,
        )
        .unwrap();
        assert!(
            !scenes
                .arguments(&scenes.scenes[0])
                .iter()
                .any(|argument| argument.contains("weather"))
        );
        assert!(
            scenes
                .arguments(&scenes.scenes[1])
                .join(" ")
                .ends_with("--demo-weather snow")
        );
        assert!(file(r#"{"name": "a", "guards": "", "zone": "z", "demo": ["weather"]}"#).is_err());
    }

    #[test]
    fn a_scene_lights_its_player_by_the_zones_sky() {
        let sky = r#""sky": {"kind": 0, "time_type": 4, "fog": [0, 0, 30], "fog_range": [10, 800], "clip": [50, 900]}"#;
        let scene = |demo: &str| {
            file(&format!(
                r#"{{"name": "a", "guards": "", "zone": "z", "demo": [{demo}], {sky}}}"#
            ))
        };
        let scenes = scene(r#""player""#).unwrap();
        assert!(
            scenes
                .arguments(&scenes.scenes[0])
                .join(" ")
                .ends_with(" --demo-player --demo-sky 0,4,0,0,30,10,800,50,900")
        );
        assert!(scene("").is_err());
    }

    #[test]
    fn a_scene_opens_one_trade_window_at_a_time() {
        let scenes = file(
            r#"{"name": "a", "guards": "", "zone": "z", "demo": ["player"]},
               {"name": "b", "guards": "", "zone": "z", "demo": ["merchant"]}"#,
        )
        .unwrap();
        let ends = |scene: usize, with: &str| {
            scenes
                .arguments(&scenes.scenes[scene])
                .join(" ")
                .ends_with(with)
        };
        assert!(ends(0, " --demo-player"));
        assert!(ends(1, " --demo-trade merchant"));
        assert!(
            file(r#"{"name": "a", "guards": "", "zone": "z", "demo": ["loot", "trade"]}"#).is_err()
        );
    }

    #[test]
    fn a_scene_tolerance_changes_only_what_it_names() {
        let file = file(
            r#"{"name": "sky", "guards": "sky", "zone": "ecommons",
                "tolerance": {"channel": 40}}"#,
        )
        .unwrap();
        let tolerance = file.tolerance(&file.scenes[0]);
        assert_eq!(tolerance.channel, 40);
        assert!((tolerance.changed_fraction - 0.003).abs() < f64::EPSILON);
        assert_eq!(tolerance.tile, 32);
    }

    #[test]
    fn bad_scenes_are_refused() {
        let twice =
            r#"{"name": "a", "guards": "", "zone": "z"}, {"name": "a", "guards": "", "zone": "z"}"#;
        assert!(file(twice).is_err());
        assert!(file(r#"{"name": "a b", "guards": "", "zone": "z"}"#).is_err());
        assert!(file(r#"{"name": "a", "guards": "", "zone": "z", "heading": 3}"#).is_err());
        assert!(file(r#"{"name": "a", "guards": "", "zone": "z", "demo": ["bank"]}"#).is_err());
        assert!(file(r#"{"name": "a", "guards": "", "zone": "z", "start": [1]}"#).is_err());
        assert!(file(r#"{"name": "a", "guards": "", "zone": "z", "colour": 1}"#).is_err());
    }

    #[test]
    fn only_selects_by_name_prefix() {
        let file = file(
            r#"{"name": "zone-a", "guards": "", "zone": "z"},
               {"name": "ui-b", "guards": "", "zone": "z"}"#,
        )
        .unwrap();
        let only = vec!["ui".to_owned()];
        let names: Vec<_> = file
            .selected(&only)
            .map(|scene| scene.name.as_str())
            .collect();
        assert_eq!(names, ["ui-b"]);
        assert_eq!(file.selected(&[]).count(), 2);
    }
}
