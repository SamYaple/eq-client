//! Times each step of loading a zone from a local installation, without a
//! window, a GPU or a server.
//!
//! ```text
//! cargo run --release -p eq-client-world --example zone_load_times -- \
//!     <installation> <repeats> <zone>[:<model>,<model>...] ...
//! ```
//!
//! Add `--entries` before the first zone to time ordinary entry, character
//! preview and entry after preview separately, without a GPU or server.
//!
//! Every zone is loaded `repeats` times over, the whole list in turn each
//! time, as a player walking a circuit would meet them. The output is one JSON
//! line for each zone and pass, in milliseconds, with the sizes that explain
//! them. The models named after a zone are read one after another, sharing the
//! zone's archives, for what each costs, and then all again side by side, as
//! the renderer reads its nearby spawns. Each pass ends with a line for a
//! sample of the installed item models.
//!
//! Steps marked `frame_` run on the frame thread in the client, so they are a
//! freeze; the others run behind the loading screen. `scene_steps` are parts
//! of `prepare_ms`, timed on a copy of the zone.
use bevy::{
    ecs::system::RunSystemOnce,
    image::{CompressedImageFormatSupport, CompressedImageFormats},
    mesh::skinning::SkinnedMeshInverseBindposes,
    prelude::*,
};
use eq_client_assets::{ZoneAsset, characters::CharacterArchives, items::ItemModels};
use eq_client_movement::PlayerBody;
use eq_client_world::{
    asset_loads::Loads,
    entities::MODELS_AT_ONCE,
    gpu_assets,
    staged::{Staged, Stages},
    water,
    zone::{Entry, Preparing, SceneSource},
};
use serde_json::{Value, json};
use std::{
    error::Error,
    fs::File,
    path::{Path, PathBuf},
    time::Instant,
};

/// The model the player is given.
const PLAYER: &str = "HUM";
const DDS_HEADER: usize = 128;
/// About how many item models are read in each pass.
const ITEMS: usize = 60;

/// Runs `work`, giving its result and how many milliseconds it took.
fn timed<T>(work: impl FnOnce() -> T) -> (T, f64) {
    let started = Instant::now();
    let result = work();
    (result, started.elapsed().as_secs_f64() * 1000.0)
}

/// What reading an archive alone costs, apart from what is made of it.
#[derive(Default)]
struct Archive {
    /// Reading and inflating its WLD files.
    world_ms: f64,
    /// Parsing them.
    parse_ms: f64,
    /// Reading and inflating every other file.
    files_ms: f64,
    files: usize,
    /// Of those, the DDS files, and the DDS files that hold a whole mip chain.
    dds: usize,
    dds_with_mips: usize,
}

impl Archive {
    fn read(path: &Path) -> Result<Self, Box<dyn Error>> {
        let mut read = Self::default();
        if !path.is_file() {
            return Ok(read);
        }
        let mut archive = libeq::pfs::PfsReader::open(File::open(path)?)?;
        for name in archive.filenames()? {
            let (bytes, ms) = timed(|| archive.get(&name));
            let Some(bytes) = bytes? else { continue };
            if Path::new(&name)
                .extension()
                .is_some_and(|kind| kind.eq_ignore_ascii_case("wld"))
            {
                read.world_ms += ms;
                let (parsed, ms) = timed(|| libeq::wld::parser::WldDoc::parse(&bytes).is_ok());
                read.parse_ms += ms;
                if !parsed {
                    return Err(format!("{name} could not be parsed").into());
                }
                continue;
            }
            read.files_ms += ms;
            read.files += 1;
            if bytes.len() >= DDS_HEADER && bytes.starts_with(b"DDS ") {
                read.dds += 1;
                let word =
                    |at: usize| u32::from_le_bytes([0, 1, 2, 3].map(|offset| bytes[at + offset]));
                let (height, width, levels) = (word(12), word(16), word(28));
                let whole = width.max(height).max(1).ilog2() + 1;
                read.dds_with_mips += usize::from(levels >= whole);
            }
        }
        Ok(read)
    }

    fn json(&self) -> Value {
        json!({
            "world_ms": self.world_ms,
            "parse_ms": self.parse_ms,
            "files_ms": self.files_ms,
            "files": self.files,
            "dds": self.dds,
            "dds_with_mips": self.dds_with_mips,
        })
    }
}

/// The app's stores.
#[derive(Default)]
struct Stores {
    images: Assets<Image>,
    meshes: Assets<Mesh>,
    materials: Assets<StandardMaterial>,
    bindposes: Assets<SkinnedMeshInverseBindposes>,
}

impl Stores {
    fn stage(&self) -> Staged {
        Stages::of(&self.images, &self.meshes, &self.materials, &self.bindposes).stage()
    }

    fn install(&mut self, staged: Staged) {
        staged.install((
            &mut self.images,
            &mut self.meshes,
            &mut self.materials,
            &mut self.bindposes,
        ));
    }
}

/// The steps that build a zone's drawn scene, one at a time.
fn scene_steps(mut zone: ZoneAsset, mut staged: Staged) -> Value {
    let ((_bindings, textures), textures_ms) =
        timed(|| gpu_assets::ZoneTextures::upload(&mut zone, &mut staged.images));
    let (liquids, liquids_ms) = timed(|| {
        let solid = water::solid_centroids(&zone.collision);
        water::surface_liquids(&zone.primitives, &zone.regions, &solid)
    });
    let kinds: Vec<_> = liquids
        .into_iter()
        .map(|liquid| liquid.map_or(0, water::merge_kind))
        .collect();
    let (draws, terrain_ms) = timed(|| {
        gpu_assets::create_merged_terrain(
            zone.primitives,
            &zone.terrain_materials,
            (&kinds, Some(gpu_assets::TERRAIN_CELL)),
            &textures,
            (&mut staged.meshes, &mut staged.materials),
        )
    });
    let models = zone.models.len();
    let ((), models_ms) = timed(|| {
        for model in zone.models {
            gpu_assets::create_zone_object_primitives(
                model.primitives,
                &model.materials,
                &textures,
                &mut staged.meshes,
                &mut staged.materials,
            );
        }
    });
    json!({
        "textures_ms": textures_ms,
        "liquids_ms": liquids_ms,
        "terrain_ms": terrain_ms,
        "object_models_ms": models_ms,
        "terrain_draws": draws.len(),
        "object_models": models,
    })
}

/// Reads and prepares each model in turn.
fn spawns(source: SceneSource<'_>, zone: &str, models: &[String], stores: &mut Stores) -> Value {
    let rows: Vec<_> = models
        .iter()
        .map(|model| {
            let (asset, read_ms) = timed(|| source.character(zone, model));
            match asset {
                Ok(asset) => {
                    let textures = asset.textures.len();
                    let mut staged = stores.stage();
                    let (_model, prepare_ms) =
                        timed(|| eq_client_world::character::prepare(asset, &mut staged));
                    let ((), frame_ms) = timed(|| stores.install(staged));
                    json!({
                        "model": model,
                        "read_ms": read_ms,
                        "prepare_ms": prepare_ms,
                        "frame_store_ms": frame_ms,
                        "textures": textures,
                    })
                }
                Err(error) => json!({
                    "model": model,
                    "read_ms": read_ms,
                    "error": error.to_string(),
                }),
            }
        })
        .collect();
    Value::Array(rows)
}

/// Reads and prepares the models side by side, as the renderer does those of
/// the spawns near the player, with no archive parsed yet: how long until the
/// last can be drawn, without the frames between.
fn spawns_together(directory: &Path, zone: &str, models: &[String], stores: &mut Stores) -> f64 {
    let ((), ms) = timed(|| {
        let archives = CharacterArchives::default();
        let mut loads = Loads::<_, _, MODELS_AT_ONCE>::default();
        for model in models {
            let (directory, zone, archives) =
                (directory.to_owned(), zone.to_owned(), archives.clone());
            let (name, mut staged) = (model.clone(), stores.stage());
            loads.request(model.clone(), move || {
                let source = SceneSource {
                    texture_cache: None,
                    read_ahead: None,
                    directory: &directory,
                    packs: &[],
                    layout: eq_client_assets::ZoneLayout::default(),
                    archives: &archives,
                };
                let asset = source.character(&zone, &name).ok()?;
                let _model = eq_client_world::character::prepare(asset, &mut staged);
                Some(staged)
            });
        }
        while models.iter().any(|model| loads.pending(model)) {
            if let Some((_, staged)) = loads.poll() {
                if let Some(staged) = staged {
                    stores.install(staged);
                }
            } else {
                std::thread::sleep(std::time::Duration::from_micros(100));
            }
        }
    });
    ms
}

/// Building the pictures of held items, spread over the installed ones, which
/// the client does one model at a time during play.
fn items(directory: &Path) -> Result<Value, Box<dyn Error>> {
    let (library, open_ms) = timed(|| ItemModels::open(directory));
    let mut library = library?;
    let mut names: Vec<_> = library.names().map(str::to_owned).collect();
    names.sort_unstable();
    let step = names.len().div_ceil(ITEMS).max(1);
    let (mut read, mut built, mut slowest) = (0.0, 0.0, 0.0_f64);
    let mut count = 0;
    for name in names.iter().step_by(step) {
        let (model, ms) = timed(|| library.model(name));
        read += ms;
        let Ok(Some(model)) = model else { continue };
        let (_textures, ms) =
            timed(|| gpu_assets::BuiltTextures::of(model.textures, "item texture"));
        built += ms;
        slowest = slowest.max(ms);
        count += 1;
    }
    Ok(json!({
        "open_ms": open_ms,
        "items": count,
        "read_ms": read,
        "textures_ms": built,
        "slowest_textures_ms": slowest,
    }))
}

fn measure(
    directory: &Path,
    (zone, models): (&str, &[String]),
) -> Result<serde_json::Map<String, Value>, Box<dyn Error>> {
    let archives = CharacterArchives::default();
    let source = SceneSource {
        texture_cache: None,
        read_ahead: None,
        directory,
        packs: &[],
        layout: eq_client_assets::ZoneLayout::default(),
        archives: &archives,
    };
    // Whatever the installation, the zone itself is read first, so the first
    // pass is the one that finds the files outside the system's cache.
    let (asset, load_ms) = timed(|| eq_client_assets::load_zone(directory, zone));
    let asset = asset?;
    let (solids, solids_ms) = timed(|| eq_client_assets::load_zone_collision(directory, zone));
    drop(solids?);
    let (character, character_ms) = timed(|| source.character(zone, PLAYER));
    let character = character?;

    let decoded: usize = asset
        .textures
        .iter()
        .map(|texture| texture.rgba8.len())
        .sum();
    let sizes = json!({
        "textures": asset.textures.len(),
        "compressed_textures": asset
            .textures
            .iter()
            .filter(|texture| texture.compressed.is_some())
            .count(),
        "decoded_bytes": decoded,
        "primitives": asset.primitives.len(),
        "placements": asset.objects.len(),
    });
    let height = character.height();
    let entry = Entry {
        zone: asset,
        character: Some(character),
        placed: Transform::IDENTITY,
        body: PlayerBody {
            feet_offset: 3.0,
            height,
            size: 6.0,
        },
        native_head: None,
        native_body: None,
        scale: 1.0,
        zone_scale: eq_client_assets::scale::ZoneScale::default(),
    };
    let mut stores = Stores::default();
    let steps = scene_steps(entry.zone.clone(), stores.stage());
    let staged = stores.stage();
    let preparing = Preparing {
        navmesh: true,
        titanium_swimming: true,
        terrain_only: false,
    };
    let (prepared, prepare_ms) = timed(|| entry.prepare(preparing, staged));
    let ((), store_ms) = timed(|| stores.install(prepared.staged));
    let mut world = World::new();
    let ((), spawn_ms) = timed(|| {
        prepared.scene.spawn(&mut world.commands());
        world.flush();
    });
    archives.clear();
    let spawns = spawns(source, zone, models, &mut stores);
    let together_ms = spawns_together(directory, zone, models, &mut stores);

    let mut archives = serde_json::Map::new();
    for stem in [
        zone.to_owned(),
        format!("{zone}_obj"),
        format!("{zone}_chr"),
        "global_chr".to_owned(),
    ] {
        let classic = directory.join(format!("{stem}.s3d"));
        let path = if classic.is_file() {
            classic
        } else {
            directory.join(format!("{stem}.eqg"))
        };
        let archive = Archive::read(&path)?;
        archives.insert(stem, archive.json());
    }

    let mut row = serde_json::Map::new();
    row.insert("load_ms".into(), json!(load_ms));
    row.insert("load_without_textures_ms".into(), json!(solids_ms));
    row.insert("player_model_ms".into(), json!(character_ms));
    row.insert("prepare_ms".into(), json!(prepare_ms));
    row.insert("scene_steps".into(), steps);
    row.insert("frame_store_ms".into(), json!(store_ms));
    row.insert("frame_spawn_ms".into(), json!(spawn_ms));
    row.insert("spawn_models".into(), spawns);
    row.insert("spawn_models_together_ms".into(), json!(together_ms));
    row.insert("sizes".into(), sizes);
    row.insert("archives".into(), Value::Object(archives));
    Ok(row)
}

/// Compare ordinary entry with admission immediately after the same zone's
/// preview. Each scene has independent stores and character archives.
fn entries(directory: &Path, zone: &str) -> Result<Value, Box<dyn Error>> {
    use eq_client_world::zone::Warmup;
    let mut warmup = Warmup::default();
    let player = eq_client_state::testing::player(1);
    let preparing = Preparing {
        navmesh: true,
        titanium_swimming: true,
        terrain_only: false,
    };
    let mut result = json!({});
    for step in ["enter", "preview", "after_preview"] {
        let read = match step {
            "preview" => Some(warmup.preview(
                directory,
                zone,
                eq_client_assets::ZoneLayout::default(),
                &[],
            )),
            "after_preview" => warmup.take(),
            _ => None,
        };
        let source = SceneSource {
            directory,
            packs: &[],
            layout: eq_client_assets::ZoneLayout::default(),
            archives: &CharacterArchives::default(),
            texture_cache: None,
            read_ahead: read.as_ref(),
        };
        let mut stores = Stores::default();
        let (entry, read_ms) = timed(|| {
            if step == "preview" {
                Entry::preview(zone, (1, 0), source)
            } else {
                Entry::admission(
                    zone,
                    &player,
                    (eq_client_assets::ui::InstalledClient::Titanium, None),
                    source,
                    eq_client_core::player_models::Generation::Classic,
                    1,
                )
            }
        });
        let entry = entry?;
        let bytes = gpu_assets::prepared_texture_bytes(&entry.zone);
        let choices = if step == "preview" {
            Preparing::default()
        } else {
            preparing
        };
        let (prepared, prepare_ms) = timed(|| entry.prepare(choices, stores.stage()));
        let ((), store_ms) = timed(|| stores.install(prepared.staged));
        result[step] = json!({
            "read_ms":read_ms, "prepare_ms":prepare_ms,
            "total_ms":read_ms+prepare_ms,"frame_store_ms":store_ms,
            "prepared_bytes":bytes,
        });
    }
    Ok(result)
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let usage = "supply an EQ install directory, a number of repeats and zones";
    let directory = PathBuf::from(args.next().ok_or(usage)?);
    let repeats: usize = args.next().ok_or(usage)?.parse()?;
    let mut args = args.peekable();
    let compare_entries = args.next_if(|arg| arg == "--entries").is_some();
    let zones: Vec<(String, Vec<String>)> = args
        .map(|zone| match zone.split_once(':') {
            Some((zone, models)) => (
                zone.to_owned(),
                models.split(',').map(str::to_owned).collect(),
            ),
            None => (zone, Vec::new()),
        })
        .collect();
    if zones.is_empty() {
        return Err(usage.into());
    }
    // The client keeps block-compressed textures as blocks on any desktop GPU.
    let mut world = World::new();
    world.insert_resource(CompressedImageFormatSupport(CompressedImageFormats::BC));
    world
        .run_system_once(gpu_assets::note_compressed_support)
        .map_err(|error| error.to_string())?;

    for pass in 1..=repeats {
        if compare_entries {
            for (zone, _) in &zones {
                let mut row = entries(&directory, zone)?;
                row["pass"] = json!(pass);
                row["zone"] = json!(zone);
                println!("{row}");
            }
            continue;
        }
        for (zone, models) in &zones {
            let mut row = measure(&directory, (zone, models))?;
            row.insert("zone".into(), json!(zone));
            row.insert("pass".into(), json!(pass));
            println!("{}", Value::Object(row));
        }
        println!(
            "{}",
            json!({ "pass": pass, "item_models": items(&directory)? })
        );
    }
    Ok(())
}
