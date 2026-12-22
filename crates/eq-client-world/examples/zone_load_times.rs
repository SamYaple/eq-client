//! Times each step of loading a zone from a local installation, without a
//! window, a GPU or a server.
//!
//! ```text
//! cargo run --release -p eq-client-world --example zone_load_times -- \
//!     <installation> <repeats> <zone>[:<model>,<model>...] ...
//! ```
//!
//! Every zone is loaded `repeats` times over, the whole list in turn each
//! time, as a player walking a circuit would meet them. The output is one JSON
//! line for each zone and pass, in milliseconds, with the sizes that explain
//! them. The models named after a zone are read one after another as the
//! renderer reads its nearby spawns, sharing one zone's donor archives.
//!
//! Steps marked `frame_` run on the frame thread in the client, so they are a
//! freeze; the others run behind the loading screen.
use bevy::{
    ecs::system::RunSystemOnce,
    image::{CompressedImageFormatSupport, CompressedImageFormats},
    mesh::skinning::SkinnedMeshInverseBindposes,
    prelude::*,
};
use eq_client_assets::{ZoneAsset, characters::DonorArchives};
use eq_client_movement::PlayerBody;
use eq_client_world::{
    gpu_assets, water,
    zone::{Entry, SceneSource},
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

/// The stores the client uploads a zone's assets into.
#[derive(Default)]
struct Stores {
    images: Assets<Image>,
    meshes: Assets<Mesh>,
    materials: Assets<StandardMaterial>,
    bindposes: Assets<SkinnedMeshInverseBindposes>,
}

/// The parts of showing the zone the renderer does in one frame.
fn show(mut zone: ZoneAsset, stores: &mut Stores) -> Value {
    let ((_bindings, textures), textures_ms) =
        timed(|| gpu_assets::ZoneTextures::upload(&mut zone, &mut stores.images));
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
            (&mut stores.meshes, &mut stores.materials),
        )
    });
    let models = zone.models.len();
    let ((), models_ms) = timed(|| {
        for model in zone.models {
            gpu_assets::create_zone_object_primitives(
                model.primitives,
                &model.materials,
                &textures,
                &mut stores.meshes,
                &mut stores.materials,
            );
        }
    });
    json!({
        "frame_textures_ms": textures_ms,
        "frame_liquids_ms": liquids_ms,
        "frame_terrain_ms": terrain_ms,
        "frame_object_models_ms": models_ms,
        "terrain_draws": draws.len(),
        "object_models": models,
    })
}

/// Reads each model as the renderer reads the spawns near the player.
fn spawns(source: SceneSource<'_>, zone: &str, models: &[String], stores: &mut Stores) -> Value {
    let donors = DonorArchives::default();
    let rows: Vec<_> = models
        .iter()
        .map(|model| {
            let (asset, read_ms) = timed(|| source.character(zone, model, &donors));
            match asset {
                Ok(asset) => {
                    let textures = asset.textures.len();
                    let (_, frame_ms) = timed(|| {
                        eq_client_world::character::prepare(
                            asset,
                            (
                                &mut stores.images,
                                &mut stores.meshes,
                                &mut stores.materials,
                                &mut stores.bindposes,
                            ),
                        )
                    });
                    json!({
                        "model": model,
                        "read_ms": read_ms,
                        "frame_prepare_ms": frame_ms,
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

fn measure(
    directory: &Path,
    (zone, models): (&str, &[String]),
) -> Result<serde_json::Map<String, Value>, Box<dyn Error>> {
    let source = SceneSource {
        directory,
        packs: &[],
        layout: eq_client_assets::ZoneLayout::default(),
    };
    // Whatever the installation, the zone itself is read first, so the first
    // pass is the one that finds the files outside the system's cache.
    let (asset, load_ms) = timed(|| eq_client_assets::load_zone(directory, zone));
    let asset = asset?;
    let (solids, solids_ms) = timed(|| eq_client_assets::load_zone_collision(directory, zone));
    drop(solids?);
    let (character, character_ms) =
        timed(|| source.character(zone, PLAYER, &DonorArchives::default()));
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
    let (prepared, prepare_ms) = timed(|| entry.prepare(true, true));
    let mut stores = Stores::default();
    let shown = show(prepared.entry.zone, &mut stores);
    let spawns = spawns(source, zone, models, &mut stores);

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
    row.insert("shown".into(), shown);
    row.insert("spawn_models".into(), spawns);
    row.insert("sizes".into(), sizes);
    row.insert("archives".into(), Value::Object(archives));
    Ok(row)
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let usage = "supply an EQ install directory, a number of repeats and zones";
    let directory = PathBuf::from(args.next().ok_or(usage)?);
    let repeats: usize = args.next().ok_or(usage)?.parse()?;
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
        for (zone, models) in &zones {
            let mut row = measure(&directory, (zone, models))?;
            row.insert("zone".into(), json!(zone));
            row.insert("pass".into(), json!(pass));
            println!("{}", Value::Object(row));
        }
    }
    Ok(())
}
