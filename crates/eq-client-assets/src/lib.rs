#![doc = "Owned, renderer-independent world, character and UI data from a local EQ installation."]

/// Model actors in character archives.
pub mod actors;
mod archive;
use archive::Archive;
pub use archive::ArchiveError;
mod archives;
pub use archives::has_zone;
pub mod body;
pub mod camera;
pub mod characters;
pub mod clock;
pub mod db_strings;
mod dds;
pub mod eqg;
pub mod falls;
pub mod graphics_packs;
pub mod items;
pub mod keys;
pub mod lighting;
pub mod maps;
pub mod merchants;
pub mod names;
pub mod pack_paths;
pub mod path_style;
mod pe;
pub mod precipitation;
pub mod prepared;
pub mod program;
pub mod regions;
pub mod scale;
pub mod sidl;
mod skeleton;
pub mod skills;
mod sky_light;
pub mod sounds;
pub mod spells;
pub mod strings;
#[cfg(test)]
mod terrain_material_tests;
#[cfg(any(test, feature = "testing"))]
mod test_world;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod ui;
pub mod xmi;
pub mod zone_sounds;
mod zone_source;
pub use zone_source::{
    ComparedLines, LayoutChoice, LayoutInForce, ZoneLayout, ZoneSource, layout_on_server,
    zone_source,
};

use graphics_packs::{GraphicsPacks, TextureIndex};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use glam::{EulerRot, Mat3, Mat4, Quat, Vec3};
use image::ImageError;
use libeq::wld::parser::{DrawStyle, MaterialType, RenderMethod, TextureStyle};
use thiserror::Error;

/// A decoded image referenced by a zone material.
#[derive(Clone, Debug)]
pub struct ZoneTexture {
    /// Source filename inside the S3D archive.
    pub name: String,
    /// Texture width in pixels.
    pub width: u32,
    /// Texture height in pixels.
    pub height: u32,
    /// Pixels in row-major RGBA8 format.
    pub rgba8: Vec<u8>,
    /// RGB palette entry treated as transparent by masked classic materials.
    pub color_key: Option<[u8; 3]>,
    /// The file's own block-compressed top level, when it is a DXT1/DXT3/DXT5
    /// DDS whose sides are multiples of four: a renderer can draw these blocks
    /// as they are instead of `rgba8`, which holds the same texels decoded.
    /// Anything that changes `rgba8` must clear it.
    pub compressed: Option<CompressedTexture>,
}

/// A texture's top level as GPU block-compressed data (BC1-BC3, the formats
/// DDS files call DXT1, DXT3 and DXT5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompressedTexture {
    /// The block format.
    pub format: BlockFormat,
    /// The 4x4 blocks, row by row: 8 bytes each for BC1, 16 for BC2 and BC3.
    pub blocks: Vec<u8>,
}

/// GPU block-compression formats a DDS texture can carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockFormat {
    /// DXT1: colour with 1-bit alpha.
    Bc1,
    /// DXT3: colour with explicit 4-bit alpha.
    Bc2,
    /// DXT5: colour with interpolated alpha.
    Bc3,
}

/// One draw call from a classic WLD zone.
#[derive(Clone, Debug)]
pub struct ZonePrimitive {
    /// Vertex positions in the renderer's frame (see `eq_client_axes`).
    pub positions: Vec<[f32; 3]>,
    /// Vertex normals in the same coordinate system as `positions`.
    pub normals: Vec<[f32; 3]>,
    /// Texture coordinates.
    pub texture_coordinates: Vec<[f32; 2]>,
    /// Triangle-list indices, wound counter-clockwise around the normals.
    pub indices: Vec<u32>,
    /// Optional decoded diffuse texture.
    pub texture: Option<usize>,
    /// How the material combines with the scene behind it.
    pub material_mode: MaterialMode,
    /// The light baked into each vertex, as RGBA bytes: the RGB is light the
    /// vertex has of its own and the alpha how much of the zone ambient it
    /// takes. One per position, or empty when the mesh has none. See
    /// `docs/zone-lighting.md`.
    pub light: Vec<[u8; 4]>,
}

/// Renderer-independent material behavior used by classic WLD meshes.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum MaterialMode {
    /// Fully opaque diffuse rendering.
    Opaque,
    /// Binary transparency: the texture's alpha, plus its colour key when it
    /// has one (an 8-bit BMP's palette entry 0).
    Masked,
    /// Conventional alpha blending at the given fixed opacity.
    Blended(BlendOpacity),
    /// Additive transparent rendering.
    Additive,
}

/// How see-through a blended material is, beside its texture's own alpha.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum BlendOpacity {
    /// 25 percent opacity.
    Quarter,
    /// 50 percent opacity.
    Half,
    /// 75 percent opacity.
    ThreeQuarters,
    /// The texture's own alpha alone, as an EQG's `Alpha_` materials blend.
    Texture,
}

/// A reusable static model loaded from `<zone>_obj.s3d`.
#[derive(Clone, Debug)]
pub struct ZoneModel {
    /// Actor definition name referenced by zone object placements.
    pub name: String,
    /// Model geometry grouped by material.
    pub primitives: Vec<ZonePrimitive>,
    /// Authored material properties, in the order of `primitives`.
    pub materials: Vec<ObjectMaterial>,
    /// Solid triangles a walker meets where the zone places this model,
    /// including invisible collision surfaces. A face flagged passable is
    /// left out unless the engine makes its mesh solid throughout (the five
    /// model names of EQGraphicsDX9.dll 0x10193510), and a mesh in the
    /// engine's no-hit case (read R49-49c: trees, plants and grass) is in
    /// [`Self::no_hit_collision`] instead.
    pub collision: Vec<[[f32; 3]; 3]>,
    /// The solid triangles, by the same face rule, of this model's meshes in
    /// the no-hit case, which a walker passes through where the zone places
    /// the model (read R49-49d: a WLD placement always takes the model
    /// test). A door built from the model keeps them: how the engine sets a
    /// door's mode (eqgame.exe 0x1006c2b0) is unread, so doors stay as they
    /// were.
    pub no_hit_collision: Vec<[[f32; 3]; 3]>,
    /// How many vertices the model's one mesh has, which a placement's
    /// colour track must match; None for a model built on a skeleton.
    pub vertex_count: Option<usize>,
    /// The authored bounding radius of the model's WLD sprite: its one
    /// mesh's radius field (fragment 0x36), or its skeleton's bounding
    /// radius (fragment 0x10); None where the archive gives none, as an EQG
    /// model doesn't. The program measures a lift's riders by its door
    /// actor's definition radius (eqgame.exe 0x4368b3, reads R49-28 (b) and
    /// R49-28c); that these fields are that radius is inferred.
    pub radius: Option<f32>,
}

/// Authored properties of a placed-object draw call, independent of its alpha mode.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObjectMaterial {
    /// Whether WLD material fragment 0x30 permits drawing its back face.
    pub double_sided: bool,
    /// The complete authored texture sequence, when its timing is known.
    pub animation: Option<TextureAnimation>,
}

/// One placed instance from `objects.wld`.
#[derive(Clone, Debug)]
pub struct ZoneObject {
    /// Index into [`ZoneAsset::models`].
    pub model: usize,
    /// Translation in the renderer's frame.
    pub translation: [f32; 3],
    /// Rotation in the renderer's frame, as an `(x, y, z, w)` quaternion.
    pub rotation: [f32; 4],
    /// Scale along the X, Y, and Z axes.
    pub scale: [f32; 3],
    /// The placement's own baked vertex light (WLD 0x15 -> 0x33 -> 0x32, an
    /// EQG's list), as in [`ZonePrimitive::light`]: one per vertex of its
    /// model's one mesh, or of the model's primitives one after another.
    pub light: Option<Vec<[u8; 4]>>,
}

/// Renderer-independent geometry and textures for a zone; the default is no
/// zone at all.
#[derive(Clone, Debug, Default)]
pub struct ZoneAsset {
    /// Local boundary volumes; destination routing comes from the server.
    pub regions: regions::ZoneRegions,
    /// Zone short name, such as `ecommons`.
    pub short_name: String,
    /// Geometry grouped by WLD material.
    pub primitives: Vec<ZonePrimitive>,
    /// Authored terrain material properties, in the order of `primitives`.
    pub terrain_materials: Vec<TerrainMaterial>,
    /// Installed WLD point lights in the zone's renderer frame.
    pub point_lights: Vec<lighting::PlacedLight>,
    /// The installed program's day light tables, when it holds them.
    pub day_light: Option<lighting::DayLight>,
    /// The colours of the zone's own sky.
    pub sky_light: Option<lighting::SkyLight>,
    /// The ambient the zone's file holds of its own, which every surface takes
    /// whole (WLD 0x35).
    pub own_ambient: [f32; 3],
    /// Deduplicated diffuse textures used by `primitives`.
    pub textures: Vec<ZoneTexture>,
    /// Ready-to-draw replacements for the decoded images, in the same order.
    pub prepared_textures: prepared::Textures,
    /// Reusable static models referenced by placed objects.
    pub models: Vec<ZoneModel>,
    /// Static object placements in the zone.
    pub objects: Vec<ZoneObject>,
    /// Placements left out because the zone's object archive defines nothing
    /// drawn under their model's name.
    pub objects_unplaced: usize,
    /// Skins of placed objects left out because their vertices aren't each
    /// on one bone of the object's skeleton.
    pub object_skins_skipped: usize,
    /// Placement colour tracks left out because they don't hold one colour
    /// per vertex of a one-mesh model.
    pub object_lights_skipped: usize,
    /// The EQG materials drawn plain because no picture of theirs was found,
    /// each once, with the shader and the pictures it names.
    pub pictureless: Vec<String>,
    /// Which of its two archives this is, for a zone installed both ways; the
    /// default for any other.
    pub layout: ZoneLayout,
    /// Which of the original's effects light its surfaces.
    pub surface_light: SurfaceLight,
    /// Solid terrain triangles independent of material visibility.
    pub collision: Vec<[[f32; 3]; 3]>,
}

/// Which of the original's effects light a zone's surfaces, and so what the
/// light baked into them means.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SurfaceLight {
    /// Those of the classic zones, and of a zone with no light baked into its
    /// ground.
    #[default]
    Classic,
    /// Those of an EQG whose ground has light baked into it.
    Eqg,
}

/// Authored properties of one terrain draw call, independent of its blend mode.
#[derive(Clone, Debug)]
pub struct TerrainMaterial {
    /// Whether material fragment 0x30 permits drawing its back face.
    pub double_sided: bool,
    /// Texture fragment 0x04's complete animation, when its timing is known.
    pub animation: Option<TextureAnimation>,
    /// What an EQG's ground blends with the draw's own texture.
    pub blend: Option<GroundBlend>,
    /// Whether it is an EQG's lava, which shows its glow whatever the light.
    pub glows: bool,
}

/// Ground drawn from two pictures and shaded by a third, as the original
/// draws an EQG's `MaxTerrain` material (`EQGraphicsDX9.dll` 0x10016ab0; its
/// `RegionTerrain` effect): twice the coverage picture times the sum of the
/// two pictures, each by the vertex's share of it. The draw's own texture is
/// the first picture.
#[derive(Clone, Debug)]
pub struct GroundBlend {
    /// The second picture, by the draw's own texture coordinates.
    pub second: usize,
    /// The picture that shades both.
    pub coverage: usize,
    /// What the draw's texture coordinates are multiplied by for `coverage`.
    pub coverage_scale: f32,
    /// Each vertex's share of the first and the second picture.
    pub shares: Vec<[f32; 2]>,
}

/// An ordered WLD texture sequence, indexed in its containing asset's texture list.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextureAnimation {
    /// Every frame in authored order, including repeated bitmap references.
    pub frames: Vec<usize>,
    /// The nonzero interval stored in the texture fragment, in milliseconds.
    pub frame_millis: std::num::NonZeroU32,
    /// Whether the texture permits skipping frames after a delayed update.
    pub skip_frames: bool,
}

impl ZoneAsset {
    /// Returns the number of triangles in all primitives.
    pub fn triangle_count(&self) -> usize {
        self.primitives
            .iter()
            .map(|part| part.indices.len() / 3)
            .sum()
    }

    /// Returns the axis-aligned bounds of all loaded geometry.
    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let mut positions = self.primitives.iter().flat_map(|part| &part.positions);
        let first = *positions.next()?;
        Some(
            positions.fold((first, first), |(mut min, mut max), position| {
                for axis in 0..3 {
                    min[axis] = min[axis].min(position[axis]);
                    max[axis] = max[axis].max(position[axis]);
                }
                (min, max)
            }),
        )
    }
}

/// Failures while locating or decoding locally supplied game assets.
#[derive(Debug, Error)]
pub enum LoadError {
    /// The requested zone name cannot safely name a local file.
    #[error("invalid zone short name: {0}")]
    InvalidZoneName(String),
    /// The zone archive could not be opened.
    #[error("could not open {path}: {source}")]
    OpenArchive {
        /// Archive path.
        path: PathBuf,
        /// Operating-system error.
        source: io::Error,
    },
    /// An S3D or EQG archive, or a file inside it, could not be read.
    #[error("could not read archive {0}")]
    Archive(#[from] ArchiveError),
    /// The expected WLD file is absent from the archive.
    #[error("archive does not contain {0}")]
    MissingWorld(String),
    /// The WLD payload could not be parsed.
    #[error("could not parse WLD data: {0}")]
    ParseWorld(String),
    /// The zone's files stopped a reader part way, on data it cannot read;
    /// its message says where.
    #[error("could not read zone {zone}: the zone reader stopped: {message}")]
    Unreadable {
        /// The zone's short name.
        zone: String,
        /// What the reader said as it stopped.
        message: String,
    },
    /// A selected graphics pack or requested override could not be read.
    #[error("could not load graphics pack: {0}")]
    GraphicsPack(#[source] io::Error),
    /// A texture could not be decoded.
    #[error("could not decode texture {name}: {source}")]
    DecodeTexture {
        /// Source filename inside the archive.
        name: String,
        /// Decoder error.
        source: ImageError,
    },
}

/// A zone's short name, checked before it names a file: the server chooses
/// it, so it may not reach outside the installation.
///
/// # Errors
///
/// Returns [`LoadError::InvalidZoneName`] unless the name is lowercase ASCII
/// letters, digits and underscores.
pub(crate) fn zone_name(short_name: &str) -> Result<&str, LoadError> {
    if short_name.is_empty()
        || !short_name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    {
        return Err(LoadError::InvalidZoneName(short_name.to_owned()));
    }
    Ok(short_name)
}

/// Loads an ordinary zone from an `EverQuest` installation.
///
/// Reads the default [`ZoneLayout`]. Classic S3D zones are unchanged. A zone
/// installed only as an EQG selects a bounded EQGZ1 geometry/region scene with reduced materials and no packed baked light;
/// this is not complete original graphics support. See [`zone_source()`].
///
/// # Errors
///
/// Returns [`LoadError`] when the name is unsafe, files are missing or
/// unreadable, or an archive, world, or texture cannot be decoded.
pub fn load_zone(eq_directory: &Path, short_name: &str) -> Result<ZoneAsset, LoadError> {
    load_zone_with_graphics(eq_directory, short_name, ZoneLayout::default(), &[])
}

/// Loads an ordinary zone with texture packs ordered from lowest to highest priority.
/// Only original materials choose which textures to request. Zone data, models
/// and solids always come from the original zone archives.
///
/// # Errors
/// As for the ordinary zone loader. Invalid selections or unreadable replacements fail the load.
pub fn load_zone_with_graphics(
    eq_directory: &Path,
    short_name: &str,
    layout: ZoneLayout,
    ids: &[String],
) -> Result<ZoneAsset, LoadError> {
    let short_name = zone_name(short_name)?;
    let packs = GraphicsPacks::open(eq_directory, ids).map_err(LoadError::GraphicsPack)?;
    let archive = (short_name, layout);
    read_zone(
        eq_directory,
        archive,
        Textures::Realize,
        &packs,
        prepared::Textures::default(),
    )
}

/// Loads a zone's solids alone: its collision, its regions and its placed
/// objects with their models' collision, the same as [`load_zone`] gives
/// them, but with no drawn geometry and no texture decoded. For building the
/// navigation mesh, where the textures would be most of the time. Reads the
/// default [`ZoneLayout`].
///
/// # Errors
///
/// As [`load_zone`], but for textures, which aren't read.
pub fn load_zone_collision(eq_directory: &Path, short_name: &str) -> Result<ZoneAsset, LoadError> {
    let short_name = zone_name(short_name)?;
    read_zone(
        eq_directory,
        (short_name, ZoneLayout::default()),
        Textures::Skip,
        &GraphicsPacks::default(),
        prepared::Textures::default(),
    )
}

/// Loads the spatial regions from the same archive selected for the scene.
/// A boundary lookup decodes no images. The bounded EQG profile also validates
/// its mandatory geometry, so unsupported scenes cannot expose partial routes.
///
/// # Errors
/// As [`load_zone`], for the terrain archive and WLD regions.
pub fn load_zone_regions(
    eq_directory: &Path,
    short_name: &str,
    layout: ZoneLayout,
) -> Result<regions::ZoneRegions, LoadError> {
    let short_name = zone_name(short_name)?;
    if zone_source(eq_directory, short_name, layout)?.is_eqg() {
        return Ok(eqg::load_ordinary(
            eq_directory,
            short_name,
            Textures::Skip,
            &GraphicsPacks::default(),
        )?
        .regions);
    }
    read_zone_regions(&mut open_zone(eq_directory, short_name)?, short_name)
}

/// The regions of the zone an open archive holds.
fn read_zone_regions(
    archive: &mut Archive<impl io::Read + io::Seek>,
    short_name: &str,
) -> Result<regions::ZoneRegions, LoadError> {
    let (name, bytes) = zone_world(archive, short_name)?;
    let doc = wld_document(&bytes, &name)?;
    regions::ZoneRegions::from_doc(&doc)
}

/// Whether a zone's read decodes its drawn geometry and textures.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Textures {
    Realize,
    Skip,
}

/// Opens a zone's own archive.
fn open_zone(eq_directory: &Path, short_name: &str) -> Result<Archive, LoadError> {
    Archive::open(&archives::path(eq_directory, archives::zone(short_name)))
}

/// Opens the archive of a zone's objects, or None for a zone that has none.
fn open_zone_objects(eq_directory: &Path, short_name: &str) -> Result<Option<Archive>, LoadError> {
    Archive::open_installed(&archives::path(
        eq_directory,
        &archives::zone_objects(short_name),
    ))
}

/// The name and bytes of the world file a zone's archive holds.
fn zone_world(
    archive: &mut Archive<impl io::Read + io::Seek>,
    short_name: &str,
) -> Result<(String, Vec<u8>), LoadError> {
    let world_name = format!("{short_name}.wld");
    let world_bytes = archive
        .get(&world_name)?
        .ok_or_else(|| LoadError::MissingWorld(world_name.clone()))?;
    Ok((world_name, world_bytes))
}

fn read_zone(
    eq_directory: &Path,
    (short_name, layout): (&str, ZoneLayout),
    textures_read: Textures,
    packs: &GraphicsPacks,
    prepared: prepared::Textures,
) -> Result<ZoneAsset, LoadError> {
    let source = zone_source(eq_directory, short_name, layout)?;
    if source.is_eqg() {
        let mut zone = eqg::load_ordinary(eq_directory, short_name, textures_read, packs)?;
        zone.layout = source.layout();
        return Ok(zone);
    }
    let mut archive = open_zone(eq_directory, short_name)?;
    let objects = || open_zone_objects(eq_directory, short_name);
    let mut zone = read_open_zone(
        &mut archive,
        objects,
        short_name,
        textures_read,
        packs,
        prepared,
    )?;
    if textures_read == Textures::Realize {
        zone.day_light = lighting::day_light(eq_directory);
        zone.sky_light = lighting::sky_light(eq_directory, short_name);
    }
    Ok(zone)
}

/// Reads a zone from its open archive. `objects` opens the archive of its
/// objects, once the zone's own files are read. The light of the day and of
/// the sky is not in either archive and is left unset.
fn read_open_zone<O: io::Read + io::Seek>(
    archive: &mut Archive<impl io::Read + io::Seek>,
    objects: impl FnOnce() -> Result<Option<Archive<O>>, LoadError>,
    short_name: &str,
    textures_read: Textures,
    packs: &GraphicsPacks,
    prepared: prepared::Textures,
) -> Result<ZoneAsset, LoadError> {
    let (world_name, world_bytes) = zone_world(archive, short_name)?;
    let world = parse_wld(&world_bytes, &world_name)?;
    let doc = world.doc();
    let regions = regions::ZoneRegions::from_doc(doc)?;
    let point_lights = if textures_read == Textures::Realize {
        let supplemental = archive
            .get("lights.wld")
            .ok()
            .flatten()
            .and_then(|bytes| libeq::wld::parser::WldDoc::parse(&bytes).ok());
        let supplemental_lights = supplemental
            .as_ref()
            .map_or_else(Vec::new, lighting::placed);
        if supplemental_lights.is_empty() {
            lighting::placed(doc)
        } else {
            supplemental_lights
        }
    } else {
        Vec::new()
    };

    let mut textures = Vec::new();
    let mut texture_indices = packs.index(&archives::s3d_name(archives::zone(short_name)))?;
    prepared.terrain(&mut texture_indices);
    let mut primitives = Vec::new();
    let mut terrain_materials = Vec::new();

    if textures_read == Textures::Realize {
        // The view lists the meshes in the file's order, as the document does.
        let raw = doc.fragment_iter::<libeq::wld::parser::DmSpriteDef2>();
        for (mesh, raw) in world.meshes().zip(raw) {
            for staged in stage_mesh(&mesh, &mesh_light(raw), Some((doc, raw)))? {
                terrain_materials.push(authored_material(
                    doc,
                    staged.material.as_deref(),
                    staged.material_reference,
                    archive,
                    &mut textures,
                    &mut texture_indices,
                )?);
                primitives.push(staged.realize(archive, &mut textures, &mut texture_indices)?);
            }
        }
    }

    let collision = world
        .meshes()
        .flat_map(|mesh| mesh_collision(&mesh))
        .collect();
    let placements = load_object_placements(archive)?;
    let objects = objects()?;
    // A replacement must never escape its own archive through a cached name.
    // Keep the loaded images in the shared vector. With no packs, preserve
    // the original single name table for the entire zone.
    if objects.is_some() && packs.selected() {
        texture_indices = packs.index(&archives::s3d_name(&archives::zone_objects(short_name)))?;
    }
    let prepared_textures = prepared.objects(&mut texture_indices, textures.len());
    let (models, objects, report) = load_object_models(
        objects,
        short_name,
        placements,
        textures_read,
        (&mut textures, &mut texture_indices),
    )?;

    Ok(ZoneAsset {
        regions,
        short_name: short_name.to_owned(),
        primitives,
        terrain_materials,
        point_lights,
        day_light: None,
        sky_light: None,
        own_ambient: own_ambient(doc),
        textures,
        prepared_textures,
        models,
        objects,
        objects_unplaced: report.unplaced,
        object_skins_skipped: report.skins_skipped,
        object_lights_skipped: report.lights_skipped,
        pictureless: Vec::new(),
        layout: ZoneLayout::default(),
        surface_light: SurfaceLight::default(),
        collision,
    })
}

/// Reads the material's sidedness and the 0x30 -> 0x05 -> 0x04 -> 0x03
/// texture graph. Never flatten layered bitmap entries into animation frames,
/// invent a delay, or play a partial sequence with missing bitmaps.
fn authored_material(
    doc: &libeq::wld::parser::WldDoc,
    name: Option<&str>,
    reference: Option<i32>,
    archive: &mut Archive<impl io::Read + io::Seek>,
    textures: &mut Vec<ZoneTexture>,
    texture_indices: &mut TextureIndex,
) -> Result<TerrainMaterial, LoadError> {
    let mut result = TerrainMaterial {
        // Keep the previous rendering when the source material cannot be found.
        double_sided: true,
        animation: None,
        blend: None,
        glows: false,
    };
    let Some(material) = material_definition(doc, name, reference) else {
        return Ok(result);
    };
    result.double_sided = material.flags.is_two_sided();
    let Some(texture) = doc
        .get(&material.reference)
        .and_then(|reference| doc.get(&reference.reference))
    else {
        return Ok(result);
    };
    // libeq does not retain an explicitly selected current frame yet. Such a
    // sequence keeps its original still image instead of guessing its start.
    let flags = u32::from(texture.flags);
    if !texture.flags.is_animated() || flags & 0x04 != 0 || texture.flags.has_current_frame() {
        return Ok(result);
    }
    let Some(frame_millis) = texture.sleep.and_then(std::num::NonZeroU32::new) else {
        return Ok(result);
    };
    let names: Option<Vec<String>> = texture
        .frame_references
        .iter()
        .map(|reference| {
            let bitmap = doc.get(reference)?;
            if bitmap.entries.len() != 1 {
                return None;
            }
            Some(bitmap.entries[0].file_name.to_ascii_lowercase())
        })
        .collect();
    let Some(names) = names.filter(|names| names.len() > 1) else {
        return Ok(result);
    };
    let mut frames = Vec::with_capacity(names.len());
    for name in names {
        let Some(index) = load_texture(archive, &name, textures, texture_indices)? else {
            return Ok(result);
        };
        frames.push(index);
    }
    result.animation = Some(TextureAnimation {
        frames,
        frame_millis,
        // The Titanium and EQMac graphics libraries' WLD texture readers
        // pass bit6 to the sprite's skip flag (program read).
        skip_frames: flags & 0x40 != 0,
    });
    Ok(result)
}

/// Terrain and object archives use the same authored WLD material definition.
fn material_definition<'a>(
    doc: &'a libeq::wld::parser::WldDoc,
    name: Option<&str>,
    reference: Option<i32>,
) -> Option<&'a libeq::wld::parser::MaterialDef> {
    if let Some(reference) = reference {
        return doc.get(&libeq::wld::parser::FragmentRef::new(reference));
    }
    let name = name?;
    doc.fragment_iter::<libeq::wld::parser::MaterialDef>()
        .find(|material| {
            doc.get_string(material.name_reference)
                .is_some_and(|source| source.eq_ignore_ascii_case(name))
        })
}

fn material_mode(method: RenderMethod) -> Option<MaterialMode> {
    match method {
        RenderMethod::Standard {
            draw_style: DrawStyle::Transparent,
            ..
        }
        | RenderMethod::UserDefined {
            material_type:
                MaterialType::Boundary
                | MaterialType::InvisibleUnknown
                | MaterialType::InvisibleUnknown2
                | MaterialType::InvisibleUnknown3,
        } => None,
        RenderMethod::Standard {
            texture_style:
                TextureStyle::TransTexture1
                | TextureStyle::TransTexture2
                | TextureStyle::TransTexture4
                | TextureStyle::TransTexture5,
            ..
        }
        | RenderMethod::UserDefined {
            material_type: MaterialType::TransparentMasked | MaterialType::TransparentMaskedPassable,
        } => Some(MaterialMode::Masked),
        RenderMethod::UserDefined {
            material_type: MaterialType::Transparent25,
        } => Some(MaterialMode::Blended(BlendOpacity::Quarter)),
        RenderMethod::UserDefined {
            material_type: MaterialType::Transparent50,
        } => Some(MaterialMode::Blended(BlendOpacity::Half)),
        RenderMethod::UserDefined {
            material_type: MaterialType::Transparent75,
        } => Some(MaterialMode::Blended(BlendOpacity::ThreeQuarters)),
        RenderMethod::UserDefined {
            material_type:
                MaterialType::TransparentAdditive
                | MaterialType::TransparentAdditiveUnlit
                | MaterialType::TransparentAdditiveUnlitSkydome,
        } => Some(MaterialMode::Additive),
        _ => Some(MaterialMode::Opaque),
    }
}

struct ObjectPlacement {
    model_name: String,
    translation: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 3],
    light: Option<Vec<[u8; 4]>>,
}

/// A WLD vertex colour, a D3DCOLOR (0xAARRGGBB), as RGBA bytes.
fn vertex_light(color: u32) -> [u8; 4] {
    let [blue, green, red, alpha] = color.to_le_bytes();
    [red, green, blue, alpha]
}

/// The ambient a zone's file holds of its own, a colour as [`vertex_light`]'s
/// (`EQGraphicsDX9.dll` 0x1001bde0): the one word of its 0x35, where the
/// format has every other fragment name itself.
fn own_ambient(doc: &libeq::wld::parser::WldDoc) -> [f32; 3] {
    doc.fragment_iter::<libeq::wld::parser::GlobalAmbientLightDef>()
        .next()
        .map_or([0.0; 3], |ambient| {
            let [red, green, blue, _] = vertex_light(ambient.name_reference.0.cast_unsigned());
            [red, green, blue].map(|channel| f32::from(channel) / 255.0)
        })
}

/// A terrain mesh's baked vertex light: white at the full weight for a mesh
/// without any (`EQGraphicsDX9.dll` 0x1004d6f0), and none when it doesn't hold
/// one colour per vertex.
fn mesh_light(raw: &libeq::wld::parser::DmSpriteDef2) -> Vec<[u8; 4]> {
    if raw.vertex_colors.len() == raw.positions.len() {
        raw.vertex_colors
            .iter()
            .copied()
            .map(vertex_light)
            .collect()
    } else if raw.vertex_colors.is_empty() {
        vec![[255; 4]; raw.positions.len()]
    } else {
        Vec::new()
    }
}

/// A placement's colour track, 0x15 -> 0x33 -> 0x32.
fn placement_light(
    doc: &libeq::wld::parser::WldDoc,
    actor: &libeq::wld::parser::Actor,
) -> Option<Vec<[u8; 4]>> {
    let track = doc.get(actor.vertex_color_reference.as_ref()?)?;
    let definition = doc.get(&track.reference)?;
    Some(
        definition
            .vertex_colors
            .iter()
            .copied()
            .map(vertex_light)
            .collect(),
    )
}

/// Parses a WLD file once, into libeq's model view, which holds the document
/// it was made from ([`libeq::wld::Wld::doc`]).
fn parse_wld(bytes: &[u8], name: &str) -> Result<libeq::wld::Wld, LoadError> {
    wld_document(bytes, name).map(libeq::wld::Wld::from)
}

impl From<libeq::wld::WldError> for LoadError {
    fn from(error: libeq::wld::WldError) -> Self {
        Self::ParseWorld(error.message().to_owned())
    }
}

fn wld_document(bytes: &[u8], name: &str) -> Result<libeq::wld::parser::WldDoc, LoadError> {
    libeq::wld::parser::WldDoc::parse(bytes).map_err(|errors| {
        // The reader's first reason, in its words.
        let reason = errors
            .first()
            .map_or_else(String::new, |error| format!(": {error}"));
        LoadError::ParseWorld(format!("{name} could not be parsed{reason}"))
    })
}

fn load_object_placements(
    archive: &mut Archive<impl io::Read + io::Seek>,
) -> Result<Vec<ObjectPlacement>, LoadError> {
    let Some(bytes) = archive.get("objects.wld")? else {
        return Ok(Vec::new());
    };
    let world = parse_wld(&bytes, "objects.wld")?;
    let doc = world.doc();

    // The view lists the placements in the file's order, as the document does.
    let actors = doc.fragment_iter::<libeq::wld::parser::Actor>();
    Ok(world
        .objects()
        .zip(actors)
        .filter_map(|(object, actor)| {
            let model_name = object.model_name()?.to_owned();
            let (x, y, z) = object.center();
            let (_, uniform_scale) = object.scale();
            let uniform_scale = nonzero_scale(uniform_scale);
            Some(ObjectPlacement {
                model_name,
                translation: render([x, y, z]),
                rotation: placement_rotation(actor),
                scale: [uniform_scale; 3],
                light: placement_light(doc, actor),
            })
        })
        .collect())
}

/// What a zone's object archive couldn't place.
#[derive(Default)]
struct ObjectReport {
    /// Placements naming no model the archive draws.
    unplaced: usize,
    /// Skins of objects on skeletons left out (see [`PosedHierarchy`]).
    skins_skipped: usize,
    /// Placement colour tracks that don't fit their model.
    lights_skipped: usize,
}

/// The zone's object models and the placements that use them, and what the
/// archive couldn't place. A zone with no archive of objects places none.
fn load_object_models(
    archive: Option<Archive<impl io::Read + io::Seek>>,
    short_name: &str,
    placements: Vec<ObjectPlacement>,
    textures_read: Textures,
    (textures, texture_indices): (&mut Vec<ZoneTexture>, &mut TextureIndex),
) -> Result<(Vec<ZoneModel>, Vec<ZoneObject>, ObjectReport), LoadError> {
    let Some(mut archive) = archive else {
        let report = ObjectReport {
            unplaced: placements.len(),
            ..ObjectReport::default()
        };
        return Ok((Vec::new(), Vec::new(), report));
    };
    let world_name = format!("{short_name}_obj.wld");
    let world_bytes = archive
        .get(&world_name)?
        .ok_or_else(|| LoadError::MissingWorld(world_name.clone()))?;
    let world = parse_wld(&world_bytes, &world_name)?;
    let doc = world.doc();

    let mut models = Vec::new();
    let mut model_indices = HashMap::new();
    let mut report = ObjectReport::default();
    let actors = doc.fragment_iter::<libeq::wld::parser::ActorDef>();
    for (actor, model) in actors.zip(world.models()) {
        let (Some(name), Some(mesh)) = (model.name(), model.mesh()) else {
            continue;
        };
        // Object models carry no light of their own: their placements do.
        let raw = actor_mesh(doc, actor);
        let staged = stage_mesh(&mesh, &[], raw.map(|raw| (doc, raw)))?;
        let vertex_count = mesh.positions().len();
        let Some(realized) = realize_object(
            doc,
            staged,
            textures_read,
            &mut archive,
            textures,
            texture_indices,
        )?
        else {
            continue;
        };
        let (collision, no_hit_collision) = placed_collision(&mesh, raw.is_some_and(no_hit));
        model_indices.insert(name.to_owned(), models.len());
        models.push(ZoneModel {
            name: name.to_owned(),
            primitives: realized.primitives,
            materials: realized.materials,
            collision,
            no_hit_collision,
            vertex_count: Some(vertex_count),
            radius: raw.and_then(|raw| authored_radius(Some(raw.max_distance))),
        });
    }
    // Objects built on a skeleton (trees, torches), stood in their rest
    // pose. The official client animates them; drawing them still is
    // inferred as a first step, item 6.283.
    let meshes = ObjectMeshes::new(&world);
    for actor in doc.fragment_iter::<libeq::wld::parser::ActorDef>() {
        let Some(name) = doc.get_string(actor.name_reference) else {
            continue;
        };
        if model_indices.contains_key(name) {
            continue;
        }
        let Some(posed) = posed_hierarchy(doc, &meshes, actor)? else {
            continue;
        };
        report.skins_skipped += posed.skins_skipped;
        let Some(realized) = realize_object(
            doc,
            posed.staged,
            textures_read,
            &mut archive,
            textures,
            texture_indices,
        )?
        else {
            continue;
        };
        model_indices.insert(name.to_owned(), models.len());
        models.push(ZoneModel {
            name: name.to_owned(),
            primitives: realized.primitives,
            materials: realized.materials,
            collision: posed.collision,
            no_hit_collision: posed.no_hit_collision,
            vertex_count: None,
            radius: posed.radius,
        });
    }

    let objects = place_objects(placements, &models, &model_indices, &mut report);

    Ok((models, objects, report))
}

/// The placements whose model the archive draws, each with its colour
/// track where the track fits the model.
fn place_objects(
    placements: Vec<ObjectPlacement>,
    models: &[ZoneModel],
    model_indices: &HashMap<String, usize>,
    report: &mut ObjectReport,
) -> Vec<ZoneObject> {
    placements
        .into_iter()
        .filter_map(|placement| {
            let Some(&model) = model_indices.get(&placement.model_name) else {
                report.unplaced += 1;
                return None;
            };
            let light = placement.light.filter(|light| {
                let fits = models[model].vertex_count == Some(light.len());
                report.lights_skipped += usize::from(!fits);
                fits
            });
            Some(ZoneObject {
                model,
                translation: placement.translation,
                rotation: placement.rotation,
                scale: placement.scale,
                light,
            })
        })
        .collect()
}

struct RealizedObject {
    primitives: Vec<ZonePrimitive>,
    materials: Vec<ObjectMaterial>,
}

/// An object's primitives and draw flags, or None when it draws nothing, so both reads
/// place the same objects.
fn realize_object(
    doc: &libeq::wld::parser::WldDoc,
    staged: Vec<StagedPrimitive>,
    textures_read: Textures,
    archive: &mut Archive<impl io::Read + io::Seek>,
    textures: &mut Vec<ZoneTexture>,
    texture_indices: &mut TextureIndex,
) -> Result<Option<RealizedObject>, LoadError> {
    if staged.is_empty() {
        return Ok(None);
    }
    let mut result = RealizedObject {
        primitives: Vec::new(),
        materials: Vec::new(),
    };
    if textures_read == Textures::Realize {
        for primitive in staged {
            let authored = authored_material(
                doc,
                primitive.material.as_deref(),
                primitive.material_reference,
                archive,
                textures,
                texture_indices,
            )?;
            result.materials.push(ObjectMaterial {
                double_sided: authored.double_sided,
                animation: authored.animation,
            });
            result
                .primitives
                .push(primitive.realize(archive, textures, texture_indices)?);
        }
    }
    Ok(Some(result))
}

/// A hierarchical object's drawn primitives, one per material, and its solid
/// triangles, in its rest pose.
struct PosedHierarchy {
    staged: Vec<StagedPrimitive>,
    collision: Vec<[[f32; 3]; 3]>,
    /// The solid triangles of its meshes in the [`no_hit`] case.
    no_hit_collision: Vec<[[f32; 3]; 3]>,
    /// Skins left out because their vertices aren't each on one bone of
    /// the skeleton.
    skins_skipped: usize,
    /// The skeleton's authored bounding radius ([`ZoneModel::radius`]).
    radius: Option<f32>,
}

/// An authored radius the program can measure by: a positive number.
fn authored_radius(radius: Option<f32>) -> Option<f32> {
    radius.filter(|radius| radius.is_finite() && *radius > 0.0)
}

/// An object archive's meshes, found by the fragment a sprite names rather
/// than by name: two meshes in one archive can share a name.
struct ObjectMeshes<'a> {
    /// Each mesh fragment's place among the file's meshes.
    order: HashMap<*const libeq::wld::parser::DmSpriteDef2, usize>,
    meshes: Vec<libeq::wld::Mesh<'a>>,
}

impl<'a> ObjectMeshes<'a> {
    /// The meshes of `world`, which lists them in the order its document
    /// holds their fragments.
    fn new(world: &'a libeq::wld::Wld) -> Self {
        Self {
            order: world
                .doc()
                .fragment_iter::<libeq::wld::parser::DmSpriteDef2>()
                .enumerate()
                .map(|(index, raw)| (std::ptr::from_ref(raw), index))
                .collect(),
            meshes: world.meshes().collect(),
        }
    }

    /// The mesh that is this fragment of the world's document.
    fn of(&self, raw: &libeq::wld::parser::DmSpriteDef2) -> Option<&libeq::wld::Mesh<'a>> {
        self.meshes.get(*self.order.get(&std::ptr::from_ref(raw))?)
    }
}

/// One mesh of a hierarchical object in its rest pose.
struct PosedMesh {
    staged: Vec<StagedPrimitive>,
    /// The mesh's vertices, posed, as libeq orders their axes.
    solids: Vec<[f32; 3]>,
    /// The vertices of its solid faces.
    indices: Vec<u32>,
    /// Whether the mesh is in the engine's [`no_hit`] case.
    no_hit: bool,
}

/// Solid triangles, each as its three points.
type Triangles = Vec<[[f32; 3]; 3]>;

/// Posed meshes merged into one primitive per material, with their solid
/// triangles split as (where the zone places them, in the [`no_hit`] case).
fn merge_posed(posed: Vec<PosedMesh>) -> (Vec<StagedPrimitive>, Triangles, Triangles) {
    let mut collision = Vec::new();
    let mut no_hit_collision = Vec::new();
    let mut by_material: Vec<StagedPrimitive> = Vec::new();
    for PosedMesh {
        staged,
        solids,
        indices,
        no_hit,
    } in posed
    {
        let triangles = solid_triangles(&solids, &indices);
        if no_hit {
            no_hit_collision.extend(triangles);
        } else {
            collision.extend(triangles);
        }
        for primitive in staged {
            match by_material.iter_mut().find(|merged| {
                merged.material_reference == primitive.material_reference
                    && merged.material == primitive.material
            }) {
                Some(merged) => merged.append(primitive),
                None => by_material.push(primitive),
            }
        }
    }
    (by_material, collision, no_hit_collision)
}

/// Stands an actor built on a skeleton in its rest pose: each bone's mesh
/// moved by its bone, then each skin's vertices by the bone each belongs to.
/// None when the actor isn't one, its skeleton can't be read, or nothing is
/// drawn. A bone's sprite that isn't a mesh (a flame, a 2D sprite) draws
/// nothing here; the official client draws it, item 6.284.
fn posed_hierarchy(
    doc: &libeq::wld::parser::WldDoc,
    meshes: &ObjectMeshes<'_>,
    actor: &libeq::wld::parser::ActorDef,
) -> Result<Option<PosedHierarchy>, LoadError> {
    use libeq::wld::parser::HierarchicalSprite;
    let definition = actor.fragment_references.first().and_then(|reference| {
        let sprite: &HierarchicalSprite = skeleton::fragment(doc, *reference)?;
        doc.get(&sprite.reference)
    });
    let Some(definition) = definition else {
        return Ok(None);
    };
    let Ok(bones) = skeleton::Skeleton::read(doc, definition) else {
        return Ok(None);
    };
    // Bones act in WLD space; libeq's vectors have Y and Z swapped.
    let swap = Mat4::from_mat3(LIBEQ_AXES);
    let joints: Vec<Mat4> = bones
        .rest_bones()
        .into_iter()
        .map(|bone| swap * bone * swap)
        .collect();
    pose_hierarchy(doc, meshes, definition, &joints).map(Some)
}

/// Poses a skeleton's meshes and skins with these joints, which act on
/// libeq's axes.
fn pose_hierarchy(
    doc: &libeq::wld::parser::WldDoc,
    meshes: &ObjectMeshes<'_>,
    definition: &libeq::wld::parser::HierarchicalSpriteDef,
    joints: &[Mat4],
) -> Result<PosedHierarchy, LoadError> {
    use libeq::wld::parser::DmSprite;
    let mesh_of = |reference: u32| {
        let sprite: &DmSprite = skeleton::fragment(doc, reference)?;
        let raw = doc.get(&sprite.reference)?;
        meshes.of(raw).map(|mesh| (mesh, raw))
    };
    // Each posed mesh's drawn primitives, its vertices and its solid faces.
    let mut posed: Vec<PosedMesh> = Vec::new();
    let mut pose = |mesh: &libeq::wld::Mesh<'_>,
                    raw: &libeq::wld::parser::DmSpriteDef2,
                    joint_of: &dyn Fn(usize) -> Mat4| {
        let mut staged = stage_mesh(mesh, &[], Some((doc, raw)))?;
        for primitive in &mut staged {
            for (index, (position, normal)) in primitive
                .positions
                .iter_mut()
                .zip(primitive.normals.iter_mut())
                .enumerate()
            {
                let joint = joint_of(index);
                *position = joint
                    .transform_point3(Vec3::from_array(*position))
                    .to_array();
                *normal = joint
                    .transform_vector3(Vec3::from_array(*normal))
                    .normalize_or_zero()
                    .to_array();
            }
        }
        let center = mesh.center();
        let solids = mesh
            .positions()
            .into_iter()
            .enumerate()
            .map(|(index, p)| {
                let p = Vec3::new(p[0] + center.0, p[1] + center.1, p[2] + center.2);
                joint_of(index).transform_point3(p).to_array()
            })
            .collect();
        posed.push(PosedMesh {
            staged,
            solids,
            indices: object_solid_faces(mesh),
            no_hit: no_hit(raw),
        });
        Ok::<(), LoadError>(())
    };
    for (index, dag) in definition.dags.iter().enumerate() {
        if dag.mesh_or_sprite_reference == 0 {
            continue;
        }
        if let Some((mesh, raw)) = mesh_of(dag.mesh_or_sprite_reference) {
            let joint = joints[index];
            pose(mesh, raw, &|_| joint)?;
        }
    }
    let mut skipped = 0;
    for &reference in definition.dm_sprites.as_deref().unwrap_or_default() {
        let Some((mesh, raw)) = mesh_of(reference) else {
            continue;
        };
        let owners: Vec<usize> = raw
            .skin_assignment_groups
            .iter()
            .flat_map(|(count, bone)| std::iter::repeat_n(usize::from(*bone), usize::from(*count)))
            .collect();
        // A skin whose vertices aren't all on bones of this skeleton is
        // left out, as the characters refuse it.
        if owners.len() != raw.positions.len()
            || owners.len() != mesh.positions().len()
            || owners.iter().any(|bone| *bone >= joints.len())
        {
            skipped += 1;
            continue;
        }
        pose(mesh, raw, &|vertex| joints[owners[vertex]])?;
    }
    let (by_material, collision, no_hit_collision) = merge_posed(posed);
    let skins_skipped = skipped;
    Ok(PosedHierarchy {
        staged: by_material,
        collision,
        no_hit_collision,
        skins_skipped,
        radius: authored_radius(definition.bounding_radius),
    })
}
/// A drawable mesh primitive whose texture is named but not yet decoded, so
/// geometry can be read up front and textures only when a model is used.
#[derive(Clone, Debug)]
struct StagedPrimitive {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    texture_coordinates: Vec<[f32; 2]>,
    indices: Vec<u32>,
    material_mode: MaterialMode,
    texture: Option<String>,
    /// The material's name in upper case, such as `HUMCH0001_MDF`.
    material: Option<String>,
    /// The exact palette reference in this WLD, retained across posing/merging.
    material_reference: Option<i32>,
    /// One per position, or empty.
    light: Vec<[u8; 4]>,
}

impl StagedPrimitive {
    /// Adds another primitive of the same material after this one's.
    fn append(&mut self, other: Self) {
        let offset = u32::try_from(self.positions.len()).unwrap_or(u32::MAX);
        // The merged primitive keeps baked light only when both halves have it.
        if self.light.len() == self.positions.len() && other.light.len() == other.positions.len() {
            self.light.extend(other.light);
        } else {
            self.light.clear();
        }
        self.positions.extend(other.positions);
        self.normals.extend(other.normals);
        self.texture_coordinates.extend(other.texture_coordinates);
        self.indices
            .extend(other.indices.into_iter().map(|index| index + offset));
    }

    /// Decodes the texture (once per archive and name) and returns the
    /// primitive in the renderer's frame.
    fn realize(
        self,
        archive: &mut Archive<impl io::Read + io::Seek>,
        textures: &mut Vec<ZoneTexture>,
        texture_indices: &mut TextureIndex,
    ) -> Result<ZonePrimitive, LoadError> {
        let texture = self
            .texture
            .map(|name| load_texture(archive, &name, textures, texture_indices))
            .transpose()?
            .flatten();
        Ok(ZonePrimitive {
            positions: self.positions.into_iter().map(render).collect(),
            normals: self.normals.into_iter().map(render).collect(),
            texture_coordinates: self.texture_coordinates,
            indices: self
                .indices
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|&triangle| eq_client_axes::wld_triangle(triangle))
                .collect(),
            texture,
            material_mode: self.material_mode,
            light: self.light,
        })
    }
}

/// libeq hands out WLD vectors with Y and Z swapped, for Y-up viewers; this
/// matrix swaps them back, and is its own inverse.
const LIBEQ_AXES: Mat3 = Mat3::from_cols(Vec3::X, Vec3::Z, Vec3::Y);

/// Converts a libeq vector to WLD coordinates.
fn wld(vector: [f32; 3]) -> Vec3 {
    LIBEQ_AXES * Vec3::from_array(vector)
}

/// Converts a libeq position or normal to the renderer's frame.
fn render(vector: [f32; 3]) -> [f32; 3] {
    eq_client_axes::from_wld(wld(vector)).to_array()
}

/// A placed object's rotation, an `(x, y, z, w)` quaternion in the renderer's
/// frame. The file gives its turn, its pitch and its roll in 512ths of a
/// circle. An object rolls about its own X, pitches about its own Y with a
/// positive angle raising its X, and turns to its heading last, as every actor
/// does (`EQGraphicsDX9.dll` `0x1018fd90`).
fn placement_rotation(actor: &libeq::wld::parser::Actor) -> [f32; 4] {
    let [turn, pitch, roll] = actor.location.as_ref().map_or([0.0; 3], |at| {
        [at.rotate_z, at.rotate_y, at.rotate_x]
            .map(|angle| angle / eq_client_axes::FULL_TURN * std::f32::consts::TAU)
    });
    let rotation = Quat::from_euler(EulerRot::ZYX, turn, -pitch, roll);
    eq_client_axes::wld_rotation(rotation).to_array()
}

/// Reads a mesh's drawable primitives, positioned at the mesh's center.
/// A mesh's primitives, each over all of the mesh's vertices, with `light`
/// (one per vertex, or empty) for each. An error when the mesh names faces
/// or a material its file does not hold.
fn stage_mesh(
    mesh: &libeq::wld::Mesh<'_>,
    light: &[[u8; 4]],
    source: Option<(
        &libeq::wld::parser::WldDoc,
        &libeq::wld::parser::DmSpriteDef2,
    )>,
) -> Result<Vec<StagedPrimitive>, LoadError> {
    let center = mesh.center();
    let mut primitives = Vec::new();
    for primitive in mesh.try_primitives()? {
        let material_reference = source.and_then(|(doc, raw)| {
            let (_, material) = raw.face_material_groups.get(primitive.index())?;
            let palette = doc.get(&raw.material_list_ref)?;
            let reference = palette.fragments.get(usize::from(*material))?;
            Some(i32::from_le_bytes(reference.to_bytes().try_into().ok()?))
        });
        let (material_mode, texture, name) = {
            let material = primitive.try_material()?;
            let Some(material_mode) = material_mode(*material.render_method()) else {
                continue;
            };
            let texture = material
                .base_color_texture()
                .and_then(|value| value.source());
            (
                material_mode,
                texture,
                material.name().map(str::to_ascii_uppercase),
            )
        };
        let positions: Vec<_> = primitive
            .positions()
            .into_iter()
            .map(|position| {
                [
                    position[0] + center.0,
                    position[1] + center.1,
                    position[2] + center.2,
                ]
            })
            .collect();
        if positions.iter().flatten().any(|value| !value.is_finite()) {
            return Err(LoadError::ParseWorld("non-finite mesh position".into()));
        }
        // A missing vertex invalidates its whole face. Keep the remaining
        // triangles in order and the vertex numbers used by skinning intact.
        let mut indices = primitive.indices();
        let count = positions.len();
        if indices.iter().any(|&index| index as usize >= count) {
            indices = indices
                .as_chunks::<3>()
                .0
                .iter()
                .filter(|face| face.iter().all(|&index| (index as usize) < count))
                .flatten()
                .copied()
                .collect();
        }
        // Attribute rows belong to this mesh's vertices, including before posing
        // and material merging. Surplus rows must not shift the next primitive;
        // absent rows retain no authored normal or texture displacement.
        let mut normals = primitive.normals();
        normals.resize(positions.len(), [0.0; 3]);
        let mut texture_coordinates = primitive.texture_coordinates();
        texture_coordinates.resize(positions.len(), [0.0; 2]);
        let light = if light.len() == positions.len() {
            light.to_vec()
        } else {
            Vec::new()
        };
        primitives.push(StagedPrimitive {
            positions,
            normals,
            texture_coordinates,
            indices,
            material_mode,
            texture,
            material: name,
            material_reference,
            light,
        });
    }
    Ok(primitives)
}

/// Resolves a static actor's exact mesh through its fragment graph.
fn actor_mesh<'a>(
    doc: &'a libeq::wld::parser::WldDoc,
    actor: &libeq::wld::parser::ActorDef,
) -> Option<&'a libeq::wld::parser::DmSpriteDef2> {
    let sprite: &libeq::wld::parser::DmSprite =
        skeleton::fragment(doc, *actor.fragment_references.first()?)?;
    doc.get(&sprite.reference)
}

/// The name EQ uses to match an actor model, such as `IT63` for `it63_ACTORDEF`:
/// upper case, without the `_ACTORDEF` suffix. Server strings stay names; they
/// never become paths.
#[must_use]
pub fn model_key(name: &str) -> String {
    let name = name.trim().to_ascii_uppercase();
    name.strip_suffix("_ACTORDEF").unwrap_or(&name).to_owned()
}

/// Reads the WLD solid-face flags independently of visible material batches,
/// in the renderer's frame with the same winding as the drawn triangles.
fn mesh_collision(mesh: &libeq::wld::Mesh<'_>) -> Vec<[[f32; 3]; 3]> {
    let center = mesh.center();
    let positions: Vec<[f32; 3]> = mesh
        .positions()
        .into_iter()
        .map(|p| [p[0] + center.0, p[1] + center.1, p[2] + center.2])
        .collect();
    solid_triangles(&positions, &mesh.collision_indices())
}

/// A one-mesh model's solid triangles, as (where the zone places it, kept
/// for a door only): a mesh in the [`no_hit`] case gives a placement none.
fn placed_collision(mesh: &libeq::wld::Mesh<'_>, no_hit: bool) -> (Triangles, Triangles) {
    let faces = object_collision(mesh);
    if no_hit {
        (Vec::new(), faces)
    } else {
        (faces, Vec::new())
    }
}

/// A placed object's or door's solid triangles, by [`object_solid_faces`].
fn object_collision(mesh: &libeq::wld::Mesh<'_>) -> Vec<[[f32; 3]; 3]> {
    let center = mesh.center();
    let positions: Vec<[f32; 3]> = mesh
        .positions()
        .into_iter()
        .map(|p| [p[0] + center.0, p[1] + center.1, p[2] + center.2])
        .collect();
    solid_triangles(&positions, &object_solid_faces(mesh))
}

/// The vertices of the faces a placed actor (a door or an object) collides
/// with: every face of a mesh [`SOLID_THROUGHOUT`] names (read F4b;
/// 0x10193510 marks it), otherwise every face but those flagged passable
/// (WLD 0x10). Whether the faces count where the zone places the mesh is
/// [`no_hit`]'s question.
fn object_solid_faces(mesh: &libeq::wld::Mesh<'_>) -> Vec<u32> {
    if mesh.name().is_some_and(solid_by_name) {
        mesh.indices()
    } else {
        mesh.collision_indices()
    }
}

/// Read R49-49c's no-hit case: an S3D mesh whose 0x36 flags lack 0x10000
/// and whose reference at +0x14 is empty (read F4g).
///
/// The engine's moving-sphere sweep (EQGraphicsDX9.dll 0x10192400) returns
/// no hit at once for a mesh whose switch +0x5c is set (0x10192406), which
/// this case sets (0x101885e0, 0x10193d70). That is every tree, plant and
/// grass mesh of the object archives, trunks included, so a walker passes
/// through them where the zone places them. Read R49-49d finds a WLD
/// placement always takes the model test, and read R49-49e follows the
/// player's wall sweep call by call to it: the item's test 0x1003e970,
/// 0x1003eb92, item vt+0x4c 0x10049a10, then the model wrapper's slot
/// +0x9c, which for a placement without an LOD list is 0x1004aa70, a jump
/// to 0x10192400. One step is still inferred: a placement with an LOD list
/// forwards (0x1004e3e0) to its current model's slot +0x9c, taken to be the
/// same wrapper. The engine's ray tests see every face of such a mesh; this
/// client's camera shares the walking world and passes through them too
/// (labelled departure `camera-through-no-hit`). Zone terrain, boats and EQG models are unchanged
/// (the EQG loader sets no switch).
fn no_hit(raw: &libeq::wld::parser::DmSpriteDef2) -> bool {
    raw.flags & 0x1_0000 == 0
        && matches!(
            raw.fragment4,
            libeq::wld::parser::FragmentRef::Name(libeq::wld::parser::StringReference(0), _)
        )
}

/// How [`SOLID_THROUGHOUT`] compares a mesh's name with one of its entries.
#[derive(Clone, Copy)]
enum NameMatch {
    /// The name starts with it, in any case.
    PrefixAnyCase,
    /// The name starts with it, case and all.
    Prefix,
    /// The name is it exactly.
    Exact,
}

/// The models the engine makes solid throughout by their mesh's name,
/// passable faces and all (EQGraphicsDX9.dll 0x10193510, read F4b): ladders,
/// the Neriak bars, one door, one portcullis and the `IT66` models. These are
/// the zone files' model identifiers.
const SOLID_THROUGHOUT: [(&str, NameMatch); 5] = [
    ("LADDER", NameMatch::PrefixAnyCase),
    ("HHCELL_DMSPRITEDEF", NameMatch::Exact),
    ("SBDOOR103_", NameMatch::Prefix),
    ("PORT1414_DMSPRITEDEF", NameMatch::Exact),
    ("IT66", NameMatch::PrefixAnyCase),
];

/// Whether [`SOLID_THROUGHOUT`] names this mesh.
fn solid_by_name(name: &str) -> bool {
    SOLID_THROUGHOUT.iter().any(|&(entry, how)| match how {
        NameMatch::PrefixAnyCase => name
            .get(..entry.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(entry)),
        NameMatch::Prefix => name.starts_with(entry),
        NameMatch::Exact => name == entry,
    })
}

/// Solid triangles over libeq positions, in the renderer's frame with the
/// same winding as the drawn triangles.
fn solid_triangles(positions: &[[f32; 3]], indices: &[u32]) -> Vec<[[f32; 3]; 3]> {
    indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter_map(|&triangle| {
            let mut corners = [[0.0; 3]; 3];
            for (out, index) in corners
                .iter_mut()
                .zip(eq_client_axes::wld_triangle(triangle))
            {
                *out = render(*positions.get(index as usize)?);
            }
            Some(corners)
        })
        .collect()
}

fn nonzero_scale(value: f32) -> f32 {
    if value.abs() <= f32::EPSILON {
        1.0
    } else {
        value
    }
}

/// Reads a texture a WLD (S3D) material names. WLD texture coordinates
/// address a DDS file's rows bottom-up, the opposite of a BMP's: the
/// Titanium program draws a DDS packed under a BMP's name (as HD texture
/// packs ship them, stored upside down against the stock BMP) the right way
/// up, and Luclin's own `.dds` textures likewise. So any DDS content is
/// turned top to bottom here, whatever its name.
fn load_texture(
    archive: &mut Archive<impl io::Read + io::Seek>,
    name: &str,
    textures: &mut Vec<ZoneTexture>,
    indices: &mut TextureIndex,
) -> Result<Option<usize>, LoadError> {
    load_texture_rows(archive, name, textures, indices, true)
}

/// Reads a texture with its rows as the file stores them, DDS included (EQG
/// models, whose coordinates aren't WLD's).
fn load_texture_as_stored(
    archive: &mut Archive<impl io::Read + io::Seek>,
    name: &str,
    textures: &mut Vec<ZoneTexture>,
    indices: &mut TextureIndex,
) -> Result<Option<usize>, LoadError> {
    load_texture_rows(archive, name, textures, indices, false)
}

fn load_texture_rows(
    archive: &mut Archive<impl io::Read + io::Seek>,
    name: &str,
    textures: &mut Vec<ZoneTexture>,
    indices: &mut TextureIndex,
    flip_dds: bool,
) -> Result<Option<usize>, LoadError> {
    if let Some(index) = indices.entries.get(name) {
        return Ok(Some(*index));
    }
    let texture = if let Some(texture) = indices.replacement(name)? {
        texture
    } else {
        let Some(bytes) = archive.get(name)? else {
            return Ok(None);
        };
        decode_texture(name, &bytes, flip_dds)?
    };
    let index = textures.len();
    textures.push(texture);
    indices.entries.insert(name.to_owned(), index);
    Ok(Some(index))
}

fn decode_texture(name: &str, bytes: &[u8], flip_dds: bool) -> Result<ZoneTexture, LoadError> {
    let mut rgba = dds::decode_image(bytes).map_err(|source| LoadError::DecodeTexture {
        name: name.to_owned(),
        source,
    })?;
    let mut compressed = dds::compressed(bytes);
    if flip_dds && dds::is_dds(bytes) {
        image::imageops::flip_vertical_in_place(&mut rgba);
        if let Some(compressed) = &mut compressed {
            dds::flip_blocks(compressed, rgba.width(), rgba.height());
        }
    }
    Ok(ZoneTexture {
        name: name.to_owned(),
        width: rgba.width(),
        height: rgba.height(),
        rgba8: rgba.into_raw(),
        color_key: bmp_color_key(bytes),
        compressed,
    })
}

/// The colour an archive texture's masked draws make transparent, as the
/// program's texture loader (EQGraphicsDX9.dll 0x1004f7a0) picks it: only an
/// 8-bit BMP has one, palette entry 0, and only when that colour is
/// magenta-like or index 0 fills a two-pixel pair at a corner of the pixel
/// data. Every other archive texture, DDS included, relies on its own alpha.
fn bmp_color_key(bytes: &[u8]) -> Option<[u8; 3]> {
    if bytes.get(..2)? != b"BM" {
        return None;
    }
    let word = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let dib_size = word(14)? as usize;
    let bits_per_pixel = u16::from_le_bytes(bytes.get(28..30)?.try_into().ok()?);
    let pixel_offset = word(10)? as usize;
    let palette_offset = 14_usize.checked_add(dib_size)?;
    if bits_per_pixel != 8 || palette_offset.checked_add(4)? > pixel_offset {
        return None;
    }
    let entry = bytes.get(palette_offset..palette_offset + 4)?;
    let key = [entry[2], entry[1], entry[0]];
    if key[0] >= 0xf0 && key[1] <= 0x10 && key[2] >= 0xf0 {
        return Some(key);
    }
    // Two indices at each end of the first and last rows of pixel data.
    let width = word(18)? as usize;
    let height = word(22)?.cast_signed().unsigned_abs() as usize;
    if width < 2 || height == 0 {
        return None;
    }
    let stride = width.div_ceil(4) * 4;
    let corner_pair = |row: usize, column: usize| {
        let at = pixel_offset + row * stride + column;
        bytes.get(at..at + 2) == Some(&[0, 0][..])
    };
    let rows = [0, height - 1];
    rows.iter()
        .any(|&row| corner_pair(row, 0) || corner_pair(row, width - 2))
        .then_some(key)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod mesh_attribute_tests;
