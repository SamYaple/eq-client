//! Zones in the EQG format newer clients install, read through David Henry's
//! MIT `libeq_eqg` reader (github.com/djhenry/libeq, commit 686b74a).
//!
//! [`load_eqg_zone`] reads a zone's descriptor (`<zone>.zon`, `EQGZ`), its
//! terrain and model meshes (`EQGT`, `EQGM`) and the placements of its models
//! into the same [`ZoneAsset`] the classic S3D loader gives. The ordinary
//! loaders admit only a bounded static profile, for a zone whose chosen
//! archive is its EQG; other EQGs use this explicit reader. All ordinary consumers share source selection.
//!
//! EQGT root face orientation and placed-model rotation follow the
//! original terrain and actor paths. Zone EQGM corner order follows the
//! original static-model plane construction; native GPU culling is not
//! established by that read. Other choices remain inferred (6.498), including
//! attachment winding, filename fallbacks and materials.
//! An ordinary EQG zone requires complete static geometry and supported
//! regions. Its view draws a material's diffuse picture or blended ground with
//! the light baked into it: no complete graphics or shader parity is claimed.

mod baked;
#[cfg(test)]
mod light_tests;
mod lights;
mod ordinary;
mod regions;

use crate::Archive;
use crate::TextureIndex;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use glam::{EulerRot, Quat, Vec3};
use libeq_eqg::mesh::{self, Mesh, MeshKind};
use libeq_eqg::zone;

use baked::Baked;

use crate::{
    BlendOpacity, GroundBlend, LoadError, MaterialMode, ObjectMaterial, TerrainMaterial, ZoneAsset,
    ZoneModel, ZoneObject, ZonePrimitive, ZoneTexture, load_texture_as_stored, zone_name,
};

/// A triangle the zone's solids leave out: walked and seen through
/// (inferred, 6.498).
const PASSABLE: u32 = 0x01;

/// The material property naming a material's diffuse texture (inferred,
/// 6.498).
const DIFFUSE: &[u8] = b"e_TextureDiffuse0";

/// What ground blended from two pictures names in place of a diffuse one
/// (`Opaque_MaxTerrain.fx`, [`GroundBlend`]): the two pictures, the one that
/// shades them, and how far that one's coordinates run against theirs.
const DETAIL: &[u8] = b"e_TextureDetail1";
const SECOND_DETAIL: &[u8] = b"e_TextureDetail2";
const COVERAGE: &[u8] = b"e_TextureCoverage";
const COVERAGE_SCALE: &[u8] = b"e_fCoverageScale";

/// A material property whose value is an offset into the string table.
const STRING_PROPERTY: u32 = 2;

/// A material property whose value is a float's bits.
const FLOAT_PROPERTY: u32 = 0;

/// Loads an EQG zone from an `EverQuest` installation: `<zone>.eqg`.
///
/// # Errors
///
/// Returns [`LoadError`] when the name is unsafe, the archive is missing or
/// unreadable, it holds no zone descriptor, a descriptor or mesh is
/// malformed, or a texture cannot be decoded. A reader panic on data it
/// can't read is [`LoadError::Unreadable`].
pub fn load_eqg_zone(eq_directory: &Path, short_name: &str) -> Result<ZoneAsset, LoadError> {
    let short_name = zone_name(short_name)?;
    guarded(short_name, || read(eq_directory, short_name))
}

pub(super) fn load_ordinary(
    directory: &Path,
    name: &str,
    mode: crate::Textures,
    packs: &crate::GraphicsPacks,
) -> Result<ZoneAsset, LoadError> {
    guarded(name, || ordinary::read(directory, name, mode, packs))
}

/// Runs an EQG zone's read through its reader, a crate of another project
/// that panics on some data it cannot read, and turns such a panic into
/// [`LoadError::Unreadable`] carrying its message, so a zone the reader stops
/// on is a zone that can't be loaded, said as such, rather than a panic in
/// the loading task. The WLD reader needs no such guard: it returns errors.
fn guarded<T>(
    zone: &str,
    read: impl FnOnce() -> Result<T, LoadError> + std::panic::UnwindSafe,
) -> Result<T, LoadError> {
    std::panic::catch_unwind(read).unwrap_or_else(|panic| {
        let message = panic
            .downcast_ref::<&str>()
            .map(|message| (*message).to_owned())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "no message".to_owned());
        Err(LoadError::Unreadable {
            zone: zone.to_owned(),
            message,
        })
    })
}

fn read(eq_directory: &Path, short_name: &str) -> Result<ZoneAsset, LoadError> {
    let archive_path = crate::archives::eqg_path(eq_directory, short_name);
    let mut archive = Archive::open(&archive_path)?;
    let descriptor = Descriptor::read(&archive_path, &mut archive, short_name)?;
    let descriptor = descriptor.parse(short_name)?;
    let mut textures = Vec::new();
    let mut texture_indices = TextureIndex::default();
    let mut asset = ZoneAsset {
        regions: regions::from_descriptor(&descriptor, short_name)?,
        short_name: short_name.to_owned(),
        primitives: Vec::new(),
        terrain_materials: Vec::new(),
        point_lights: lights::from_descriptor(&descriptor, short_name)?,
        day_light: crate::lighting::day_light(eq_directory),
        sky_light: None,
        own_ambient: [0.0; 3],
        textures: Vec::new(),
        prepared_textures: crate::prepared::Textures::default(),
        models: Vec::new(),
        objects: Vec::new(),
        objects_unplaced: 0,
        object_skins_skipped: 0,
        object_lights_skipped: 0,
        pictureless: Vec::new(),
        layout: crate::ZoneLayout::default(),
        surface_light: crate::SurfaceLight::default(),
        collision: Vec::new(),
    };
    let baked = Baked::new(&descriptor);
    // Each of the descriptor's models, as a model of the asset's when it is
    // one, the terrain's meshes drawn in place.
    let mut models: Vec<Option<usize>> = Vec::with_capacity(descriptor.models.len());
    let mut corners = Vec::new();
    for name in &descriptor.models {
        let Some(offset) = name else {
            models.push(None);
            continue;
        };
        let name = descriptor
            .string(*offset)
            .map_err(|error| unreadable(short_name, &error))?;
        let Some((file_name, bytes)) = model_file(&mut archive, name)? else {
            models.push(None);
            continue;
        };
        let mesh = mesh::parse(&bytes).map_err(|error| unreadable(short_name, &error))?;
        let staged = Staged::zone(&mesh, &mut archive, &mut textures, &mut texture_indices)
            .map_err(|error| match error {
                Failure::Load(error) => error,
                Failure::Mesh(error) => unreadable(short_name, &error),
            })?;
        asset.report(&staged.pictureless);
        match mesh.kind {
            MeshKind::Terrain => {
                let light = baked.ground(&mut archive, &file_name, mesh.vertices.len())?;
                asset.lay_ground(staged, light.as_deref());
                models.push(None);
            }
            MeshKind::Model => {
                models.push(Some(asset.models.len()));
                corners.push((mesh.vertices.len(), staged.corners));
                asset.models.push(ZoneModel {
                    name: file_name,
                    materials: staged
                        .primitives
                        .iter()
                        .map(|_| ObjectMaterial {
                            double_sided: false,
                            animation: None,
                        })
                        .collect(),
                    primitives: staged.primitives,
                    collision: staged.collision,
                    no_hit_collision: Vec::new(),
                    // The reads cover WLD actors only: a door of this
                    // model keeps its geometric radius.
                    radius: None,
                    vertex_count: None,
                });
            }
        }
    }
    for placement in actors(&descriptor) {
        let model = placement
            .model_index
            .and_then(|index| models.get(usize::try_from(index).ok()?).copied().flatten());
        let Some(model) = model else {
            asset.objects_unplaced += 1;
            continue;
        };
        let (vertices, corners) = &corners[model];
        let light = baked.placed(&mut archive, placement, *vertices)?;
        asset.objects.push(ZoneObject {
            model,
            translation: render(placement.position),
            rotation: placement_rotation(placement.rotation),
            scale: [placement.scale; 3],
            light: light.map(|light| by_corner(&light, corners)),
        });
    }
    asset.textures = textures;
    asset.finish_light(eq_directory);
    Ok(asset)
}

/// A zone's descriptor, not yet parsed, and the one version its place takes.
struct Descriptor {
    bytes: Vec<u8>,
    version: u32,
}

impl Descriptor {
    /// Reads the descriptor beside the archive, or without one the archive's
    /// own member, in the original's order (`EQGraphicsDX9.dll` 0x10054d10).
    /// It takes the member whose name holds `.ZON` and never compares it with
    /// the zone: Lavastorm's is `lava.zon`. An archive with several is
    /// refused, since only their order in it would tell them apart.
    fn read(eqg: &Path, archive: &mut Archive, zone: &str) -> Result<Self, LoadError> {
        if let Some(path) = crate::archives::loose_descriptor(eqg) {
            // 0x10052ba0 and 0x10053c30 take version 2 alone.
            let unopened = |source| LoadError::OpenArchive {
                path: path.clone(),
                source,
            };
            if std::fs::metadata(&path).map_err(unopened)?.len() > MOST_DESCRIPTOR {
                return Err(unreadable(zone, &"an EQG zone descriptor far too large"));
            }
            let bytes = std::fs::read(&path).map_err(unopened)?;
            return Ok(Self { bytes, version: 2 });
        }
        let missing = || LoadError::MissingWorld(format!("{zone}.zon"));
        let mut found = archive
            .filenames()?
            .into_iter()
            .filter(|name| crate::archives::is_descriptor(name));
        let name = found.next().ok_or_else(missing)?;
        if found.next().is_some() {
            return Err(unreadable(zone, &"several EQG zone descriptors"));
        }
        let bytes = archive.get(&name)?.ok_or_else(missing)?;
        // 0x10053620 takes version 1 alone.
        Ok(Self { bytes, version: 1 })
    }

    fn parse(&self, zone: &str) -> Result<zone::Zone<'_>, LoadError> {
        let parsed = zone::parse(&self.bytes).map_err(|error| unreadable(zone, &error))?;
        if parsed.version != self.version {
            return Err(unreadable(
                zone,
                &format!(
                    "a version {} EQG zone descriptor where version {} belongs",
                    parsed.version, self.version
                ),
            ));
        }
        Ok(parsed)
    }
}

/// The descriptor's placements of actors. A loose descriptor's first record is
/// the terrain's: `EQGraphicsDX9.dll` 0x10053c30 starts its loop at the second
/// and gives the first one's vertex colours to the terrain it loads. The loop
/// for the archive's own descriptor (0x10053620) starts at the first.
fn actors<'a, 'b>(descriptor: &'a zone::Zone<'b>) -> &'a [zone::Placement<'b>] {
    let terrain = usize::from(descriptor.version == 2);
    descriptor.placements.get(terrain..).unwrap_or_default()
}

/// The numbers of the zone lines an EQG's descriptor lists.
pub(super) fn zone_line_numbers(eqg: &Path, name: &str) -> Result<BTreeSet<u32>, LoadError> {
    guarded(name, || {
        let descriptor = Descriptor::read(eqg, &mut Archive::open(eqg)?, name)?;
        regions::zone_line_numbers(&descriptor.parse(name)?, name)
    })
}

/// The most bytes a descriptor beside an archive may hold; the largest
/// installed is two million.
const MOST_DESCRIPTOR: u64 = 1 << 24;

/// A model name's file in the archive: the name as it is, else with the
/// model or terrain extension (inferred, 6.498).
fn model_file(archive: &mut Archive, name: &[u8]) -> Result<Option<(String, Vec<u8>)>, LoadError> {
    let name = String::from_utf8_lossy(name).to_ascii_lowercase();
    for candidate in [name.clone(), format!("{name}.mod"), format!("{name}.ter")] {
        if let Some(bytes) = archive.get(&candidate)? {
            return Ok(Some((name, bytes)));
        }
    }
    Ok(None)
}

type ItemGeometry = (Vec<ZonePrimitive>, Vec<ZoneTexture>);

/// Reuses EQG material/geometry decoding for rigid item attachments. An EQG
/// skeleton needs a separate skin-and-pose reader.
pub(crate) fn rigid_item(
    archive: &mut Archive,
    stem: &str,
) -> Result<Option<ItemGeometry>, LoadError> {
    let Some(bytes) = archive.get(&format!("{stem}.mod"))? else {
        return Ok(None);
    };
    let mesh = mesh::parse(&bytes).map_err(|error| unreadable(stem, &error))?;
    if mesh.kind != MeshKind::Model || mesh.bone_count != Some(0) {
        return Ok(None);
    }
    let mut textures = Vec::new();
    let staged = Staged::from(
        &mesh,
        MeshUse::Attachment,
        archive,
        &mut textures,
        &mut TextureIndex::default(),
    )
    .map_err(|error| match error {
        Failure::Load(error) => error,
        Failure::Mesh(error) => unreadable(stem, &error),
    })?;
    Ok((!staged.primitives.is_empty()).then_some((staged.primitives, textures)))
}

/// Geometry grouped by material, with the corresponding authored vertex
/// indices after the normal EQG winding and material remap.
pub(crate) type RigGeometry = Vec<(ZonePrimitive, Vec<usize>)>;

pub(crate) fn rig_geometry(
    mesh: &Mesh<'_>,
    archive: &mut Archive,
    textures: &mut Vec<ZoneTexture>,
    texture_indices: &mut TextureIndex,
) -> Result<RigGeometry, LoadError> {
    let staged = Staged::from(
        mesh,
        MeshUse::Attachment,
        archive,
        textures,
        texture_indices,
    )
    .map_err(|error| match error {
        Failure::Load(error) => error,
        Failure::Mesh(error) => unreadable("character geometry", &error),
    })?;
    let mut vertices = vec![Vec::new(); mesh.materials.len()];
    for triangle in &mesh.triangles {
        if let Some(indices) = vertices.get_mut(triangle.material_index as usize) {
            indices.extend(eq_client_axes::wld_triangle(
                triangle.vertex_indices.map(|index| index as usize),
            ));
        }
    }
    Ok(staged
        .primitives
        .into_iter()
        .zip(vertices.into_iter().filter(|vertices| !vertices.is_empty()))
        .collect())
}

fn unreadable(zone: &str, error: &dyn std::fmt::Display) -> LoadError {
    LoadError::Unreadable {
        zone: zone.to_owned(),
        message: error.to_string(),
    }
}

enum Failure {
    Load(LoadError),
    Mesh(mesh::ParseError),
}

impl From<LoadError> for Failure {
    fn from(error: LoadError) -> Self {
        Self::Load(error)
    }
}

impl From<mesh::ParseError> for Failure {
    fn from(error: mesh::ParseError) -> Self {
        Self::Mesh(error)
    }
}

/// The zone's plane convention is read independently of item and rig geometry.
#[derive(Clone, Copy)]
enum MeshUse {
    Zone,
    Attachment,
}

impl MeshUse {
    /// The name of a material's shader, by which it is drawn. An attachment is
    /// drawn solid whatever its shader.
    fn shader<'a>(
        self,
        mesh: &'a Mesh<'_>,
        material: &mesh::Material,
    ) -> Result<Option<&'a [u8]>, mesh::ParseError> {
        match (self, material.shader_offset) {
            (Self::Zone, Some(offset)) => mesh.string(offset).map(Some),
            _ => Ok(None),
        }
    }
}

/// One mesh's drawn primitives, one per material its triangles use, and its
/// solids, in the renderer's frame.
struct Staged {
    primitives: Vec<ZonePrimitive>,
    /// What each primitive's own picture is blended with, if anything.
    blends: Vec<Option<GroundBlend>>,
    /// Whether each primitive is lava, which shows its glow whatever the
    /// light: the original lights it only where its picture is opaque
    /// (`RegionLava`), which little of it is.
    glows: Vec<bool>,
    /// The mesh's own vertex behind each vertex of the primitives, one
    /// primitive after another.
    corners: Vec<u32>,
    collision: Vec<[[f32; 3]; 3]>,
    /// The drawn materials no picture was found for.
    pictureless: Vec<String>,
}

impl Staged {
    fn zone(
        mesh: &Mesh<'_>,
        archive: &mut Archive,
        textures: &mut Vec<ZoneTexture>,
        texture_indices: &mut TextureIndex,
    ) -> Result<Self, Failure> {
        Self::from(mesh, MeshUse::Zone, archive, textures, texture_indices)
    }

    fn from(
        mesh: &Mesh<'_>,
        usage: MeshUse,
        archive: &mut Archive,
        textures: &mut Vec<ZoneTexture>,
        texture_indices: &mut TextureIndex,
    ) -> Result<Self, Failure> {
        Self::read(
            mesh,
            usage,
            crate::Textures::Realize,
            archive,
            textures,
            texture_indices,
        )
    }

    fn zone_read(
        mesh: &Mesh<'_>,
        mode: crate::Textures,
        archive: &mut Archive,
        textures: &mut Vec<ZoneTexture>,
        texture_indices: &mut TextureIndex,
    ) -> Result<Self, Failure> {
        Self::read(
            mesh,
            MeshUse::Zone,
            mode,
            archive,
            textures,
            texture_indices,
        )
    }

    fn read(
        mesh: &Mesh<'_>,
        usage: MeshUse,
        mode: crate::Textures,
        archive: &mut Archive,
        textures: &mut Vec<ZoneTexture>,
        texture_indices: &mut TextureIndex,
    ) -> Result<Self, Failure> {
        let mut by_material: Vec<Option<Faces>> = std::iter::repeat_with(|| None)
            .take(if mode == crate::Textures::Realize {
                mesh.materials.len()
            } else {
                0
            })
            .collect();
        let mut collision = Vec::new();
        for triangle in &mesh.triangles {
            // The reader keeps every index within the mesh's vertices.
            let corners = triangle.vertex_indices.map(|index| {
                usize::try_from(index)
                    .ok()
                    .and_then(|at| Some((index, mesh.vertices.get(at)?)))
            });
            let [Some(a), Some(b), Some(c)] = corners else {
                continue;
            };
            // EQGraphicsDX9.dll's terrain and static EQGM paths both store
            // [a,c,b] and construct the opposite of a conventional plane normal.
            // Source order supplies that plane to our conventional consumers.
            // Keep item/rig ordering isolated from this zone-only plane read;
            // it does not establish the original GPU culling convention.
            let corners = match (mesh.kind, usage, mesh.bone_count) {
                (MeshKind::Terrain, _, _) | (MeshKind::Model, MeshUse::Zone, Some(0)) => [a, b, c],
                (MeshKind::Model, _, _) => eq_client_axes::wld_triangle([a, b, c]),
            };
            if triangle.flags & PASSABLE == 0 {
                collision.push(corners.map(|(_, vertex)| render(vertex.position)));
            }
            // A triangle with no material of the mesh's is a solid alone.
            let Some(slot) = usize::try_from(triangle.material_index)
                .ok()
                .and_then(|index| by_material.get_mut(index))
            else {
                continue;
            };
            slot.get_or_insert_with(Faces::none).add(corners);
        }
        let mut primitives = Vec::new();
        let mut blends = Vec::new();
        let mut glows = Vec::new();
        let mut corners = Vec::new();
        let mut pictureless = Vec::new();
        for (material, faces) in mesh.materials.iter().zip(by_material) {
            let Some(Faces {
                mut primitive,
                shares,
                corners: drawn,
            }) = faces
            else {
                continue;
            };
            let shader = usage.shader(mesh, material)?;
            primitive.material_mode = material_mode(shader);
            glows.push(named_for(shader, b"Lava"));
            let mut load = |property| -> Result<Option<usize>, Failure> {
                let Some(name) = picture(mesh, material, property)? else {
                    return Ok(None);
                };
                Ok(load_texture_as_stored(
                    archive,
                    &name,
                    textures,
                    texture_indices,
                )?)
            };
            let mut blend = None;
            if picture(mesh, material, DIFFUSE)?.is_some() {
                primitive.texture = load(DIFFUSE)?;
            } else {
                primitive.texture = load(DETAIL)?;
                if let (Some(second), Some(coverage)) = (load(SECOND_DETAIL)?, load(COVERAGE)?)
                    && primitive.texture.is_some()
                    && shares.len() == primitive.positions.len()
                {
                    blend = Some(GroundBlend {
                        second,
                        coverage,
                        coverage_scale: number(mesh, material, COVERAGE_SCALE)?.unwrap_or(1.0),
                        shares,
                    });
                }
            }
            if primitive.texture.is_none() && matches!(usage, MeshUse::Zone) {
                primitive.texture = Some(plain(textures));
                pictureless.push(named(mesh, material)?);
            }
            primitives.push(primitive);
            blends.push(blend);
            corners.extend(drawn);
        }
        Ok(Self {
            primitives,
            blends,
            glows,
            corners,
            collision,
            pictureless,
        })
    }

    /// Splits the ground by the squares of a grid, all but its lava, which
    /// takes no light. A material's faces span the zone, while a draw takes
    /// the few lights nearest to it: the original draws them by region.
    fn split(&mut self) {
        let whole = std::mem::take(&mut self.primitives);
        let blends = std::mem::take(&mut self.blends);
        let glows = std::mem::take(&mut self.glows);
        for ((primitive, blend), glows) in whole.into_iter().zip(blends).zip(glows) {
            if glows {
                self.primitives.push(primitive);
                self.blends.push(blend);
                self.glows.push(true);
                continue;
            }
            for corners in squares(&primitive) {
                self.primitives.push(primitive.only(&corners));
                self.blends.push(blend.as_ref().map(|blend| GroundBlend {
                    shares: picked(&blend.shares, &corners),
                    ..*blend
                }));
                self.glows.push(false);
            }
        }
    }

    /// Gives the primitives the light baked into the mesh's vertices.
    fn bake(&mut self, light: &[[u8; 4]]) {
        let mut corners = by_corner(light, &self.corners).into_iter();
        for (primitive, glows) in self.primitives.iter_mut().zip(&self.glows) {
            let light: Vec<_> = corners.by_ref().take(primitive.positions.len()).collect();
            if !glows {
                primitive.light = light;
            }
        }
    }
}

/// The baked colour of ground without a list.
const UNLISTED: [u8; 4] = [0x1f, 0x1f, 0x1f, 0];

/// The side of a square the ground is split by, in world units: what a
/// terrain mesh of a classic zone is merged by, and so a draw's usual size.
const SQUARE: f32 = 256.0;

/// The vertices of a primitive's triangles by the square of the ground each
/// triangle's middle is in. Each vertex belongs to one triangle.
fn squares(primitive: &ZonePrimitive) -> impl Iterator<Item = Vec<usize>> {
    let mut squares: BTreeMap<[i32; 2], Vec<usize>> = BTreeMap::new();
    for triangle in primitive.indices.as_chunks::<3>().0 {
        let corners = triangle.map(|corner| corner as usize);
        #[allow(clippy::cast_possible_truncation)] // Zone coordinates.
        let square = [0, 2].map(|axis| {
            let sum: f32 = corners
                .iter()
                .map(|corner| primitive.positions[*corner][axis])
                .sum();
            (sum / 3.0 / SQUARE).floor() as i32
        });
        squares.entry(square).or_default().extend(corners);
    }
    squares.into_values()
}

/// These of a list.
fn picked<T: Copy>(all: &[T], at: &[usize]) -> Vec<T> {
    at.iter().map(|index| all[*index]).collect()
}

impl ZonePrimitive {
    /// The primitive with these corners of its triangles alone.
    fn only(&self, corners: &[usize]) -> Self {
        Self {
            positions: picked(&self.positions, corners),
            normals: picked(&self.normals, corners),
            texture_coordinates: picked(&self.texture_coordinates, corners),
            indices: (0..).take(corners.len()).collect(),
            texture: self.texture,
            material_mode: self.material_mode,
            light: picked(&self.light, corners),
        }
    }
}

/// The light baked into a mesh's vertices, for each vertex drawn from it.
fn by_corner(light: &[[u8; 4]], corners: &[u32]) -> Vec<[u8; 4]> {
    // The reader keeps every index within the mesh's vertices, and a list
    // has one colour for each.
    let at = |corner: &u32| light[*corner as usize];
    corners.iter().map(at).collect()
}

impl ZoneAsset {
    /// Adds the zone's ground, with the light baked into its mesh's vertices.
    fn lay_ground(&mut self, mut ground: Staged, light: Option<&[[u8; 4]]>) {
        if let Some(light) = light {
            ground.bake(light);
            ground.split();
            self.surface_light = crate::SurfaceLight::Eqg;
        }
        let materials = ground.blends.into_iter().zip(ground.glows);
        self.terrain_materials
            .extend(materials.map(|(blend, glows)| TerrainMaterial {
                double_sided: false,
                animation: None,
                blend,
                glows,
            }));
        self.primitives.extend(ground.primitives);
        self.collision.extend(ground.collision);
    }

    /// Completes the light of a zone whose ground has it baked in, once all of
    /// it is read: its sky's colours, and the original's dark grey for a
    /// ground mesh without a list of its own (`EQGraphicsDX9.dll` 0x10021260).
    fn finish_light(&mut self, eq_directory: &Path) {
        if self.surface_light != crate::SurfaceLight::Eqg {
            return;
        }
        self.sky_light = crate::lighting::sky_light(eq_directory, &self.short_name);
        for (primitive, material) in self.primitives.iter_mut().zip(&self.terrain_materials) {
            if primitive.light.is_empty() && !material.glows {
                primitive.light = vec![UNLISTED; primitive.positions.len()];
            }
        }
    }

    /// Keeps each pictureless material once: many meshes share one.
    fn report(&mut self, materials: &[String]) {
        for material in materials {
            if !self.pictureless.contains(material) {
                self.pictureless.push(material.clone());
            }
        }
    }
}

/// The faces of one of a mesh's materials.
struct Faces {
    primitive: ZonePrimitive,
    /// Each vertex's shares of the two pictures its ground may blend.
    shares: Vec<[f32; 2]>,
    /// As [`Staged::corners`].
    corners: Vec<u32>,
}

impl Faces {
    /// A solid surface with no faces yet.
    const fn none() -> Self {
        Self {
            primitive: ZonePrimitive {
                positions: Vec::new(),
                normals: Vec::new(),
                texture_coordinates: Vec::new(),
                indices: Vec::new(),
                texture: None,
                material_mode: MaterialMode::Opaque,
                light: Vec::new(),
            },
            shares: Vec::new(),
            corners: Vec::new(),
        }
    }

    /// Adds one, by its corners' vertices and their places in the mesh.
    fn add(&mut self, corners: [(u32, &mesh::Vertex); 3]) {
        let primitive = &mut self.primitive;
        for (corner, vertex) in corners {
            let index = u32::try_from(primitive.positions.len()).unwrap_or(u32::MAX);
            primitive.positions.push(render(vertex.position));
            primitive.normals.push(render(vertex.normal));
            primitive.texture_coordinates.push(vertex.uv0);
            primitive.indices.push(index);
            self.shares.extend(vertex.uv1);
            self.corners.push(corner);
        }
    }
}

/// What a zone's surface shows where its picture is missing: a plain grey,
/// which no one takes for the material's own look.
const PLAIN: [u8; 4] = [96, 96, 96, 255];

/// The plain texture, added once.
fn plain(textures: &mut Vec<ZoneTexture>) -> usize {
    let found = textures.iter().position(|texture| texture.name.is_empty());
    found.unwrap_or_else(|| {
        textures.push(ZoneTexture {
            name: String::new(),
            width: 1,
            height: 1,
            rgba8: PLAIN.to_vec(),
            color_key: None,
            compressed: None,
        });
        textures.len() - 1
    })
}

/// A material for the log: its name, its shader and the pictures it names.
fn named(mesh: &Mesh<'_>, material: &mesh::Material) -> Result<String, mesh::ParseError> {
    let text = |offset| -> Result<String, mesh::ParseError> {
        Ok(String::from_utf8_lossy(mesh.string(offset)?).into_owned())
    };
    let mut pictures = Vec::new();
    for property in &material.properties {
        if property.kind == STRING_PROPERTY {
            pictures.push(text(property.value)?);
        }
    }
    let shader = material.shader_offset.map(text).transpose()?;
    Ok(format!(
        "{} ({}): {}",
        text(material.name_offset)?,
        shader.as_deref().unwrap_or("no shader"),
        pictures.join(", ")
    ))
}

/// How a material's shader combines it with the scene behind it. The original
/// looks for these words anywhere in the shader's name, in this order
/// (`EQGraphicsDX9.dll` 0x10016ab0): water, terrain and lava materials have
/// classes of their own whatever else the name says; `Chroma` tests the
/// texture's alpha, `Alpha` blends by it and `AddAlpha` adds (0x1006e240,
/// 0x10074a80). `Opaque` is no word it knows, only what is left.
fn material_mode(shader: Option<&[u8]>) -> MaterialMode {
    let says = |word| named_for(shader, word);
    if [&b"Water"[..], b"Terrain", b"Lava"].into_iter().any(says) {
        MaterialMode::Opaque
    } else if says(b"AddAlpha") {
        MaterialMode::Additive
    } else if says(b"Alpha") {
        MaterialMode::Blended(BlendOpacity::Texture)
    } else if says(b"Chroma") {
        MaterialMode::Masked
    } else {
        MaterialMode::Opaque
    }
}

/// Whether a shader's name holds a word.
fn named_for(shader: Option<&[u8]>, word: &[u8]) -> bool {
    shader.is_some_and(|name| name.windows(word.len()).any(|part| part == word))
}

/// The value of a material's property of this name and kind, if it has one.
fn property(
    mesh: &Mesh<'_>,
    material: &mesh::Material,
    (name, kind): (&[u8], u32),
) -> Result<Option<u32>, mesh::ParseError> {
    for property in &material.properties {
        if property.kind == kind && mesh.string(property.name_offset)? == name {
            return Ok(Some(property.value));
        }
    }
    Ok(None)
}

/// The file a material's picture property names.
fn picture(
    mesh: &Mesh<'_>,
    material: &mesh::Material,
    name: &[u8],
) -> Result<Option<String>, mesh::ParseError> {
    property(mesh, material, (name, STRING_PROPERTY))?
        .map(|value| Ok(String::from_utf8_lossy(mesh.string(value)?).to_ascii_lowercase()))
        .transpose()
}

/// A material's float property, when it is a number.
fn number(
    mesh: &Mesh<'_>,
    material: &mesh::Material,
    name: &[u8],
) -> Result<Option<f32>, mesh::ParseError> {
    let value = property(mesh, material, (name, FLOAT_PROPERTY))?.map(f32::from_bits);
    Ok(value.filter(|value| value.is_finite()))
}

/// Converts an EQG position or normal to the renderer's frame, taking EQG
/// files to store geometry as WLD files do (inferred, 6.498).
fn render(vector: [f32; 3]) -> [f32; 3] {
    eq_client_axes::from_wld(Vec3::from_array(vector)).to_array()
}

/// Converts a placement's rotation to a quaternion in the renderer's frame.
fn placement_rotation([first, second, third]: [f32; 3]) -> [f32; 4] {
    // EQGraphicsDX9.dll 0x100537a3 and 0x1018fe36: the first angle is
    // graphics Z, the second Y and the third X, applied X then Y then Z. The
    // loop at 0x10053c30 hands a loose descriptor's angles over the same way.
    let rotation = Quat::from_euler(EulerRot::ZYX, first, second, third);
    eq_client_axes::wld_rotation(rotation).to_array()
}

#[cfg(test)]
mod tests {
    use super::*;
    use libeq::pfs::PfsWriter;
    use std::io::Cursor;

    mod baked_light;
    mod ordinary_loading;
    mod zone_models;

    /// A string table and the offset of each string in it.
    fn strings(names: &[&str]) -> (Vec<u8>, Vec<u32>) {
        let mut table = Vec::new();
        let mut offsets = Vec::new();
        for name in names {
            offsets.push(u32::try_from(table.len()).unwrap());
            table.extend(name.as_bytes());
            table.push(0);
        }
        (table, offsets)
    }

    fn words(bytes: &mut Vec<u8>, words: &[u32]) {
        for word in words {
            bytes.extend(word.to_le_bytes());
        }
    }

    fn floats(bytes: &mut Vec<u8>, floats: &[f32]) {
        for float in floats {
            bytes.extend(float.to_le_bytes());
        }
    }

    /// A version 1 mesh: two materials (the first with a diffuse texture),
    /// four vertices and three triangles: one per material, and one passable
    /// on the first material.
    fn mesh(magic: [u8; 4]) -> Vec<u8> {
        let (table, at) = strings(&[
            "Wall",
            "Opaque_MaxCB1.fx",
            "e_TextureDiffuse0",
            "wall.dds",
            "Floor",
        ]);
        let mut bytes = magic.to_vec();
        words(
            &mut bytes,
            &[1, u32::try_from(table.len()).unwrap(), 2, 4, 3],
        );
        if &magic == b"EQGM" {
            words(&mut bytes, &[0]);
        }
        bytes.extend(&table);
        words(
            &mut bytes,
            &[0, at[0], at[1], 1, at[2], STRING_PROPERTY, at[3]],
        );
        words(&mut bytes, &[1, at[4], u32::MAX, 0]);
        for position in [
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [0.0, 20.0, 0.0],
            [0.0, 0.0, 30.0],
        ] {
            floats(&mut bytes, &position);
            floats(&mut bytes, &[0.0, 0.0, 1.0, 0.5, 0.25]);
        }
        words(&mut bytes, &[0, 1, 2, 0, 0]);
        words(&mut bytes, &[0, 1, 3, 1, 0]);
        words(&mut bytes, &[0, 2, 3, 0, PASSABLE]);
        bytes
    }

    /// A version 1 descriptor naming `models` and placing model 1 once.
    fn descriptor(models: &[&str]) -> Vec<u8> {
        descriptor_with_placements(
            1,
            models,
            &[
                (1, [1.0, 2.0, 3.0, 0.0, 0.0, 0.0, 2.0]),
                (u32::MAX, [0.0; 7]),
            ],
        )
    }

    fn descriptor_with_placements(
        version: u32,
        models: &[&str],
        placements: &[(u32, [f32; 7])],
    ) -> Vec<u8> {
        let mut names: Vec<&str> = models.to_vec();
        names.push("Tree01");
        let (table, at) = strings(&names);
        let mut bytes = b"EQGZ".to_vec();
        words(&mut bytes, &[version, u32::try_from(table.len()).unwrap()]);
        words(
            &mut bytes,
            &[
                u32::try_from(models.len()).unwrap(),
                u32::try_from(placements.len()).unwrap(),
                0,
                0,
            ],
        );
        bytes.extend(&table);
        words(&mut bytes, &at[..models.len()]);
        for (model, transform) in placements {
            words(&mut bytes, &[*model, at[models.len()]]);
            floats(&mut bytes, transform);
            if version == 2 {
                words(&mut bytes, &[0]);
            }
        }
        bytes
    }

    fn install(files: &[(&str, &[u8])]) -> tempfile_dir::Dir {
        let dir = tempfile_dir::Dir::new();
        let mut writer = PfsWriter::create(Cursor::new(Vec::new())).unwrap();
        for (name, bytes) in files {
            writer.insert(*name, *bytes).unwrap();
        }
        std::fs::write(
            dir.path().join("example.eqg"),
            writer.finish().unwrap().into_inner(),
        )
        .unwrap();
        dir
    }

    /// A directory removed when the test ends.
    mod tempfile_dir {
        use std::path::{Path, PathBuf};

        pub(super) struct Dir(PathBuf);

        impl Dir {
            pub(super) fn new() -> Self {
                static NEXT: std::sync::atomic::AtomicUsize =
                    std::sync::atomic::AtomicUsize::new(0);
                let path = std::env::temp_dir().join(format!(
                    "eqg-test-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                ));
                std::fs::create_dir_all(&path).unwrap();
                Self(path)
            }

            pub(super) fn path(&self) -> &Path {
                &self.0
            }
        }

        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    fn texture() -> Vec<u8> {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(2, 2, image::Rgba([9, 8, 7, 255]))
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        png
    }

    /// Separate horizontal, overhead and sloped faces, in graphics coordinates.
    fn surfaces(magic: [u8; 4]) -> Vec<u8> {
        let (table, at) = strings(&["Surface"]);
        let mut bytes = magic.to_vec();
        words(
            &mut bytes,
            &[1, u32::try_from(table.len()).unwrap(), 1, 9, 3],
        );
        if &magic == b"EQGM" {
            words(&mut bytes, &[0]);
        }
        bytes.extend(&table);
        words(&mut bytes, &[0, at[0], u32::MAX, 0]);
        for (points, normal) in [
            (
                [[11.0, -9.0, 3.0], [17.0, -9.0, 3.0], [11.0, 1.0, 3.0]],
                Vec3::Z,
            ),
            (
                [[11.0, -9.0, 13.0], [11.0, 1.0, 13.0], [17.0, -9.0, 13.0]],
                Vec3::NEG_Z,
            ),
            (
                [[31.0, -9.0, 3.0], [37.0, -9.0, 5.0], [31.0, 1.0, 3.0]],
                Vec3::new(-1.0, 0.0, 3.0).normalize(),
            ),
        ] {
            for point in points {
                floats(&mut bytes, &point);
                floats(&mut bytes, &normal.to_array());
                floats(&mut bytes, &[0.25, 0.75]);
            }
        }
        for first in [0, 3, 6] {
            words(&mut bytes, &[first, first + 1, first + 2, 0, 0]);
        }
        bytes
    }

    fn surface_zone() -> ZoneAsset {
        let dir = install(&[
            (
                "example.zon",
                &descriptor_with_placements(1, &["surface.ter"], &[]),
            ),
            ("surface.ter", &surfaces(*b"EQGT")),
        ]);
        load_eqg_zone(dir.path(), "example").unwrap()
    }

    fn normal(points: [[f32; 3]; 3]) -> Vec3 {
        let [a, b, c] = points.map(Vec3::from_array);
        (b - a).cross(c - a).normalize()
    }

    #[test]
    fn eqgt_root_floor_and_ceiling_keep_their_authored_facing() {
        let zone = surface_zone();
        assert_eq!(zone.collision.len(), 3);
        assert_eq!(normal(zone.collision[0]), Vec3::Y);
        assert_eq!(normal(zone.collision[1]), Vec3::NEG_Y);
        let primitive = &zone.primitives[0];
        for (indices, solid) in primitive
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .zip(&zone.collision)
        {
            let drawn = indices.map(|index| primitive.positions[index as usize]);
            assert_eq!(drawn, *solid);
        }
        assert!(!zone.terrain_materials[0].double_sided);
    }

    #[test]
    fn eqgt_sloped_root_faces_its_stored_normal_after_the_graphics_basis() {
        let zone = surface_zone();
        let primitive = &zone.primitives[0];
        let expected = Vec3::new(-1.0, 3.0, 0.0).normalize();
        assert!((normal(zone.collision[2]) - expected).length() < 1e-6);
        assert!((Vec3::from_array(primitive.normals[6]) - expected).length() < 1e-6);
        // Positions are already in the world root; no descriptor pose belongs here.
        assert_eq!(
            zone.collision[0],
            [[11.0, 3.0, 9.0], [17.0, 3.0, 9.0], [11.0, 3.0, -1.0]]
        );
        assert!(
            primitive.texture_coordinates.iter().all(
                |uv| (uv[0] - 0.25).abs() < f32::EPSILON && (uv[1] - 0.75).abs() < f32::EPSILON
            )
        );
    }

    #[test]
    fn equipment_geometry_does_not_require_particle_files_or_an_emitter_catalog() {
        let dir = install(&[
            ("it42.mod", &mesh(*b"EQGM")),
            ("wall.dds", &texture()),
            ("it43.mod", &surfaces(*b"EQGM")),
            ("it43.pts", b"unused"),
            ("it44.mod", &surfaces(*b"EQGM")),
            ("it44.pts", b""),
            ("it44.prt", b""),
        ]);
        std::fs::rename(
            dir.path().join("example.eqg"),
            dir.path().join("omensequip.eqg"),
        )
        .unwrap();
        for catalog in [true, false] {
            let path = dir.path().join("ActorEmittersNew.edd");
            if catalog {
                std::fs::write(&path, b"EDD\x00110\0").unwrap();
            } else {
                std::fs::remove_file(&path).unwrap();
            }
            let mut items = crate::items::ActorItems::open(dir.path()).unwrap().unwrap();
            for name in ["IT42", "IT43", "IT44"] {
                let model = items
                    .model(name)
                    .unwrap()
                    .expect("equipment without particles");
                assert_eq!(model.name, name);
                assert!(!model.primitives.is_empty());
                assert!(model.actor_emitters.is_empty());
                assert!(model.rig.is_none());
                if name == "IT42" {
                    assert_eq!(model.textures[0].name, "wall.dds");
                }
            }
            assert!(items.model("IT45").unwrap().is_none());
            assert!(items.model("IT42x").unwrap().is_none());
        }
    }

    #[test]
    fn eqgm_zone_plane_keeps_item_and_rig_winding_isolated() {
        let dir = install(&[
            ("example.zon", &descriptor(&["surface.mod", "surface.mod"])),
            ("surface.mod", &surfaces(*b"EQGM")),
        ]);
        let zone = load_eqg_zone(dir.path(), "example").unwrap();
        let zone_plane = [[11.0, 3.0, 9.0], [17.0, 3.0, 9.0], [11.0, 3.0, -1.0]];
        assert_eq!(zone.models[0].collision[0], zone_plane);
        let expected = [[11.0, 3.0, 9.0], [11.0, 3.0, -1.0], [17.0, 3.0, 9.0]];
        let mut archive = Archive::open(&dir.path().join("example.eqg")).unwrap();
        let (primitives, _) = rigid_item(&mut archive, "surface").unwrap().unwrap();
        assert_eq!(primitives[0].positions[..3], expected);
        let bytes = surfaces(*b"EQGM");
        let mesh = mesh::parse(&bytes).unwrap();
        let geometry = rig_geometry(
            &mesh,
            &mut archive,
            &mut Vec::new(),
            &mut TextureIndex::default(),
        )
        .unwrap();
        assert_eq!(geometry[0].1[..3], [0, 2, 1]);
        assert_eq!(geometry[0].0.positions[..3], expected);
    }

    fn placed_model(angles: [f32; 3]) -> ZoneAsset {
        let [heading, pitch, roll] = angles;
        let dir = install(&[
            (
                "example.zon",
                &descriptor_with_placements(
                    1,
                    &["surface.mod"],
                    &[(0, [7.0, 11.0, 13.0, heading, pitch, roll, 2.0])],
                ),
            ),
            ("surface.mod", &surfaces(*b"EQGM")),
        ]);
        load_eqg_zone(dir.path(), "example").unwrap()
    }

    fn placed_first_point(zone: &ZoneAsset) -> Vec3 {
        let object = &zone.objects[0];
        let point = Vec3::from_array(zone.models[object.model].primitives[0].positions[0]);
        Quat::from_array(object.rotation) * (point * Vec3::from_array(object.scale))
            + Vec3::from_array(object.translation)
    }

    #[test]
    fn eqgz1_placed_heading_turns_about_graphics_up_before_translation() {
        let zone = placed_model([std::f32::consts::FRAC_PI_2, 0.0, 0.0]);
        // Graphics (11,-9,3) -> (9,11,3), scaled2 and translated(7,11,13).
        assert!((placed_first_point(&zone) - Vec3::new(25.0, 19.0, -33.0)).length() < 1e-5);
    }

    #[test]
    fn eqgz1_placed_three_angle_rotation_keeps_component_order_and_uniform_scale() {
        let angles = [0.3_f32, -0.5, 1.1];
        let zone = placed_model(angles);
        let [a, b, c] = angles;
        let (sa, ca) = a.sin_cos();
        let (sb, cb) = b.sin_cos();
        let (sc, cc) = c.sin_cos();
        let [point_x, point_y, point_z] = [11.0, -9.0, 3.0];
        // Direct matrix coefficients, independent of the quaternion constructor.
        let rotated = Vec3::new(
            cb * ca * point_x
                + (sc * sb * ca - cc * sa) * point_y
                + (cc * sb * ca + sc * sa) * point_z,
            cb * sa * point_x
                + (sc * sb * sa + cc * ca) * point_y
                + (cc * sb * sa - sc * ca) * point_z,
            -sb * point_x + sc * cb * point_y + cc * cb * point_z,
        );
        let world = rotated * 2.0 + Vec3::new(7.0, 11.0, 13.0);
        let expected = Vec3::new(world.x, world.z, -world.y);
        assert!((placed_first_point(&zone) - expected).length() < 1e-5);
        assert_eq!(zone.objects[0].scale, [2.0; 3]);
    }

    #[test]
    fn a_descriptor_beside_the_archive_places_all_but_its_first_record() {
        let zon = |version| {
            descriptor_with_placements(
                version,
                &["surface.mod"],
                &[
                    (0, [50.0, -70.0, 90.0, 0.0, 0.0, 0.0, 3.0]),
                    (0, [7.0, 11.0, 13.0, 0.3, -0.5, 1.1, 2.0]),
                ],
            )
        };
        let model = surfaces(*b"EQGM");
        // The archive's own descriptor is only read where none lies beside it.
        let dir = install(&[("example.zon", &zon(1)), ("surface.mod", &model)]);
        let inside = load_eqg_zone(dir.path(), "example").unwrap();
        assert_eq!(inside.objects.len(), 2);
        std::fs::write(dir.path().join("Example.ZON"), zon(2)).unwrap();
        let beside = load_eqg_zone(dir.path(), "example").unwrap();
        assert_eq!(beside.objects.len(), 1);
        assert_eq!(beside.objects[0].translation, inside.objects[1].translation);
        assert_eq!(beside.objects[0].rotation, inside.objects[1].rotation);
        // Each place takes its own version alone.
        std::fs::write(dir.path().join("Example.ZON"), zon(1)).unwrap();
        assert!(load_eqg_zone(dir.path(), "example").is_err());
        let swapped = install(&[("example.zon", &zon(2)), ("surface.mod", &model)]);
        assert!(load_eqg_zone(swapped.path(), "example").is_err());
    }

    #[test]
    fn a_descriptor_far_larger_than_any_installed_is_refused_unread() {
        let dir = install(&[]);
        let beside = std::fs::File::create(dir.path().join("example.zon")).unwrap();
        beside.set_len(MOST_DESCRIPTOR + 1).unwrap();
        let Err(LoadError::Unreadable { message, .. }) = load_eqg_zone(dir.path(), "example")
        else {
            panic!("the descriptor is refused");
        };
        assert!(message.contains("too large"), "{message}");
    }

    /// A version 1 descriptor with a zone line for each of `tags`.
    fn descriptor_with_lines(tags: &[&str]) -> Vec<u8> {
        let (table, at) = strings(tags);
        let mut bytes = b"EQGZ".to_vec();
        words(&mut bytes, &[1, u32::try_from(table.len()).unwrap()]);
        words(&mut bytes, &[0, 0, u32::try_from(tags.len()).unwrap(), 0]);
        bytes.extend(&table);
        for name in at {
            words(&mut bytes, &[name]);
            floats(&mut bytes, &[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 5.0, 5.0, 5.0]);
        }
        bytes
    }

    #[test]
    fn the_version_with_more_of_its_zone_lines_on_the_servers_list_loads() {
        use crate::ZoneLayout::{Classic, Revamped};
        let choice = |dir: &tempfile_dir::Dir, asked, listed: Option<&[u32]>| {
            let listed = || listed.map(<[u32]>::to_vec);
            crate::layout_on_server(dir.path(), "example", asked, listed).layout
        };
        let lines = descriptor_with_lines(&["ATP_01_Exit", "ATP_02_Exit"]);
        let dir = install(&[("example.zon", &lines)]);
        crate::testing::write_zone_lines(dir.path(), "example", &[1, 2, 20]);
        for asked in [Classic, Revamped] {
            assert_eq!(choice(&dir, asked, Some(&[10, 20, 77])), Revamped);
            assert_eq!(choice(&dir, asked, Some(&[1, 2, 20, 77])), Classic);
            assert_eq!(choice(&dir, asked, Some(&[1, 77])), Classic);
            assert_eq!(choice(&dir, asked, Some(&[])), Classic);
            // The list never came.
            assert_eq!(choice(&dir, asked, None), Classic);
            // One line of each: the list fits both.
            assert_eq!(choice(&dir, asked, Some(&[20])), asked);
        }
        // A classic zone without numbered lines, as Nektulos.
        crate::testing::write_zone_lines(dir.path(), "example", &[]);
        for asked in [Classic, Revamped] {
            assert_eq!(choice(&dir, asked, Some(&[10, 77])), Revamped);
            assert_eq!(choice(&dir, asked, Some(&[1, 77])), Classic);
        }
    }

    #[test]
    fn the_players_choice_stands_without_two_versions_to_tell_apart() {
        use crate::ZoneLayout::{Classic, Revamped};
        let chosen = |dir: &tempfile_dir::Dir, asked| {
            let unasked = || panic!("the server's list is not needed");
            let choice = crate::layout_on_server(dir.path(), "example", asked, unasked);
            assert!(choice.compared.is_none());
            choice.layout
        };
        let numbered = descriptor_with_lines(&["ATP_01_Exit"]);
        // One version installed.
        let alone = install(&[("example.zon", &numbered)]);
        // An EQG without numbered zone lines.
        let unnumbered = install(&[("example.zon", &descriptor_with_lines(&["AWT_01"]))]);
        crate::testing::write_zone_lines(unnumbered.path(), "example", &[1]);
        for asked in [Classic, Revamped] {
            assert_eq!(chosen(&alone, asked), asked);
            assert_eq!(chosen(&unnumbered, asked), asked);
        }
    }

    /// A terrain whose one triangle's material names two detail pictures, with
    /// each vertex's share of them as version 2 stores it, or without.
    fn blended_ground(shares: bool) -> Vec<u8> {
        let (table, at) = strings(&[
            "Ground",
            "Opaque_MaxTerrain.fx",
            "e_TextureDetail1",
            "wall.dds",
            "e_TextureDetail2",
            "rock.dds",
            "e_TextureCoverage",
            "Coverage.dds",
            "e_fCoverageScale",
        ]);
        let mut bytes = b"EQGT".to_vec();
        let version = if shares { 2 } else { 1 };
        words(
            &mut bytes,
            &[version, u32::try_from(table.len()).unwrap(), 1, 3, 1],
        );
        bytes.extend(&table);
        words(&mut bytes, &[0, at[0], at[1], 4]);
        words(&mut bytes, &[at[8], FLOAT_PROPERTY, 0.05_f32.to_bits()]);
        words(&mut bytes, &[at[4], STRING_PROPERTY, at[5]]);
        words(&mut bytes, &[at[2], STRING_PROPERTY, at[3]]);
        words(&mut bytes, &[at[6], STRING_PROPERTY, at[7]]);
        for position in [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 20.0, 0.0]] {
            floats(&mut bytes, &position);
            floats(&mut bytes, &[0.0, 0.0, 1.0, 0.5, 0.25]);
        }
        words(&mut bytes, &[0, 1, 2, 0, 0]);
        if shares {
            words(&mut bytes, &[1]);
            floats(&mut bytes, &[1.0, 0.0, 0.25, 0.75, 0.0, 1.0]);
        }
        bytes
    }

    #[test]
    fn ground_blended_from_two_pictures_keeps_them_and_each_vertex_s_shares() {
        let zon = descriptor_with_placements(1, &["ground.ter"], &[]);
        let picture = texture();
        let read = |ground: &[u8], pictures: &[&str]| {
            let mut files = vec![("example.zon", zon.as_slice()), ("ground.ter", ground)];
            files.extend(pictures.iter().map(|name| (*name, picture.as_slice())));
            load_eqg_zone(install(&files).path(), "example").unwrap()
        };
        let all = ["wall.dds", "rock.dds", "coverage.dds"];
        let zone = read(&blended_ground(true), &all);
        let name = |index: usize| zone.textures[index].name.as_str();
        assert_eq!(zone.primitives[0].texture.map(name), Some("wall.dds"));
        let blend = zone.terrain_materials[0].blend.as_ref().unwrap();
        assert_eq!(name(blend.second), "rock.dds");
        assert_eq!(name(blend.coverage), "coverage.dds");
        assert_eq!(blend.coverage_scale.to_bits(), 0.05_f32.to_bits());
        assert_eq!(blend.shares, [[1.0, 0.0], [0.25, 0.75], [0.0, 1.0]]);
        // Without the shares, or a picture, the first picture is drawn alone.
        for alone in [
            read(&blended_ground(false), &all),
            read(&blended_ground(true), &all[..2]),
        ] {
            assert!(alone.terrain_materials[0].blend.is_none());
            assert_eq!(alone.textures[0].name, "wall.dds");
        }
    }

    #[test]
    fn eqgz1_root_and_missing_definition_slots_never_become_placed_models() {
        let dir = install(&[
            (
                "example.zon",
                &descriptor_with_placements(
                    1,
                    &["root.ter", "missing.mod", "surface.mod"],
                    &[
                        (0, [50.0, -70.0, 90.0, 0.3, -0.5, 1.1, 3.0]),
                        (1, [50.0, -70.0, 90.0, 0.3, -0.5, 1.1, 3.0]),
                        (2, [7.0, 11.0, 13.0, 0.0, 0.0, 0.0, 2.0]),
                    ],
                ),
            ),
            ("root.ter", &surfaces(*b"EQGT")),
            ("surface.mod", &surfaces(*b"EQGM")),
        ]);
        let zone = load_eqg_zone(dir.path(), "example").unwrap();
        assert_eq!(zone.models.len(), 1);
        assert_eq!(zone.objects.len(), 1);
        assert_eq!(zone.objects[0].model, 0);
        assert_eq!(zone.objects[0].translation, [7.0, 13.0, -11.0]);
        assert_eq!(zone.objects_unplaced, 2);
        assert_eq!(zone.collision[0][0], [11.0, 3.0, 9.0]);
        assert_eq!(zone.primitives[0].positions[0], [11.0, 3.0, 9.0]);
    }

    #[test]
    fn an_eqg_zone_reads_its_terrain_models_placements_and_textures() {
        let terrain = mesh(*b"EQGT");
        let model = mesh(*b"EQGM");
        let png = texture();
        let dir = install(&[
            ("example.zon", &descriptor(&["ter_example", "tree01.mod"])),
            ("ter_example.ter", &terrain),
            ("tree01.mod", &model),
            ("wall.dds", &png),
        ]);
        let zone = load_eqg_zone(dir.path(), "example").unwrap();
        // The terrain: both materials drawn, the passable triangle drawn but
        // not solid.
        assert_eq!(zone.primitives.len(), 2);
        assert_eq!(zone.terrain_materials.len(), 2);
        assert_eq!(zone.triangle_count(), 3);
        assert_eq!(zone.collision.len(), 2);
        assert_eq!(zone.primitives[0].texture, Some(0));
        assert_eq!(zone.textures[0].name, "wall.dds");
        // A material with no picture to be found is drawn plain, not white,
        // and named once however many meshes use it.
        assert_eq!(zone.primitives[1].texture, Some(1));
        assert_eq!(zone.textures[1].rgba8, PLAIN);
        assert_eq!(zone.textures.len(), 2);
        assert_eq!(zone.pictureless, ["Floor (no shader): "]);
        // Every position went through the one conversion.
        assert_eq!(zone.collision[0][0], render([0.0, 0.0, 0.0]),);
        assert!(
            zone.primitives[0]
                .positions
                .contains(&render([0.0, 20.0, 0.0]))
        );
        // The model, placed once; the placement of no model is counted.
        assert_eq!(zone.models.len(), 1);
        assert_eq!(zone.models[0].name, "tree01.mod");
        assert_eq!(zone.models[0].primitives.len(), 2);
        assert_eq!(zone.models[0].collision.len(), 2);
        assert_eq!(zone.objects.len(), 1);
        assert_eq!(zone.objects[0].model, 0);
        assert_eq!(zone.objects[0].translation, render([1.0, 2.0, 3.0]));
        assert_eq!(zone.objects[0].scale, [2.0; 3]);
        assert_eq!(zone.objects_unplaced, 1);
        // No lights.
        assert_eq!(zone.point_lights.len(), 0);
    }

    #[test]
    fn a_shader_s_name_says_how_its_material_combines_with_the_scene() {
        for (shader, expected) in [
            ("Opaque_MaxCB1.fx", MaterialMode::Opaque),
            ("Chroma_MPLBumpAT.fx", MaterialMode::Masked),
            (
                "Alpha_MPLBasicA.fx",
                MaterialMode::Blended(BlendOpacity::Texture),
            ),
            ("AddAlpha_MaxC1.fx", MaterialMode::Additive),
            ("Alpha_MaxWater.fx", MaterialMode::Opaque),
            ("Chroma_MaxTerrain.fx", MaterialMode::Opaque),
        ] {
            assert_eq!(material_mode(Some(shader.as_bytes())), expected, "{shader}");
        }
        assert_eq!(material_mode(None), MaterialMode::Opaque);
    }

    #[test]
    fn a_bad_eqg_archive_is_an_error_not_a_crash() {
        let terrain = mesh(*b"EQGT");
        let zon = descriptor(&["ter_example", "tree01"]);
        // A truncated mesh.
        let dir = install(&[
            ("example.zon", &zon),
            ("ter_example.ter", &terrain[..terrain.len() - 1]),
        ]);
        let Err(LoadError::Unreadable { message, .. }) = load_eqg_zone(dir.path(), "example")
        else {
            panic!("a truncated mesh is unreadable");
        };
        assert!(message.contains("truncated"), "{message}");
        // The whole archive reads once the mesh is whole.
        let whole = install(&[("example.zon", &zon), ("ter_example.ter", &terrain)]);
        assert!(load_eqg_zone(whole.path(), "example").is_ok());
        // A truncated descriptor.
        let dir = install(&[("example.zon", &zon[..zon.len() - 1])]);
        assert!(matches!(
            load_eqg_zone(dir.path(), "example"),
            Err(LoadError::Unreadable { .. })
        ));
        // No descriptor, no archive, an archive that isn't one, an unsafe name.
        let dir = install(&[("ter_example.ter", &terrain)]);
        assert!(matches!(
            load_eqg_zone(dir.path(), "example"),
            Err(LoadError::MissingWorld(_))
        ));
        assert!(matches!(
            load_eqg_zone(dir.path(), "absent"),
            Err(LoadError::OpenArchive { .. })
        ));
        std::fs::write(dir.path().join("broken.eqg"), b"not an archive").unwrap();
        assert!(load_eqg_zone(dir.path(), "broken").is_err());
        assert!(matches!(
            load_eqg_zone(dir.path(), "../example"),
            Err(LoadError::InvalidZoneName(_))
        ));
    }

    #[test]
    fn the_explicit_reader_keeps_its_old_missing_definition_fixture() {
        // An installation with only the EQG archive offers it to the bounded
        // ordinary reader, which refuses a descriptor naming a missing model.
        let terrain = mesh(*b"EQGT");
        let dir = install(&[
            ("example.zon", &descriptor(&["ter_example", "tree01"])),
            ("ter_example.ter", &terrain),
        ]);
        assert!(matches!(
            crate::load_zone(dir.path(), "example"),
            Err(LoadError::Unreadable { .. })
        ));
        assert!(load_eqg_zone(dir.path(), "example").is_ok());
    }
    fn region_descriptor(version: u32, regions: &[(&str, [f32; 9])]) -> Vec<u8> {
        let names: Vec<_> = regions.iter().map(|(name, _)| *name).collect();
        let (table, offsets) = strings(&names);
        let mut bytes = b"EQGZ".to_vec();
        words(
            &mut bytes,
            &[
                version,
                u32::try_from(table.len()).unwrap(),
                0,
                0,
                u32::try_from(regions.len()).unwrap(),
                0,
            ],
        );
        bytes.extend(table);
        for ((_, data), offset) in regions.iter().zip(offsets) {
            words(&mut bytes, &[offset]);
            floats(&mut bytes, data);
        }
        bytes
    }

    fn region_zone(version: u32, regions: &[(&str, [f32; 9])]) -> Result<ZoneAsset, LoadError> {
        let bytes = region_descriptor(version, regions);
        // Version 1 lies in the archive and version 2 beside it.
        let directory = if version == 1 {
            install(&[("example.zon", &bytes)])
        } else {
            let directory = install(&[]);
            std::fs::write(directory.path().join("example.zon"), &bytes).unwrap();
            directory
        };
        load_eqg_zone(directory.path(), "example")
    }

    fn region_at_graphics(zone: &ZoneAsset, point: [f32; 3]) -> Option<crate::regions::ZoneLine> {
        zone.regions.zone_line_at(render(point))
    }

    #[test]
    fn eqgz1_regions_keep_position_and_signed_scale_in_the_graphics_basis() {
        use crate::regions::{RegionKind, ZoneLine};
        let zone = region_zone(
            1,
            &[("ATP_01_synthetic", [10., 20., 30., 0., 0., 0., 2., -4., 8.])],
        )
        .unwrap();
        assert_eq!(zone.regions.boundary_region_count(), 1);
        for point in [[10., 20., 30.], [11., 17., 37.], [8., 24., 22.]] {
            assert_eq!(
                region_at_graphics(&zone, point),
                Some(ZoneLine::Reference(10))
            );
        }
        assert_eq!(region_at_graphics(&zone, [12.01, 20., 30.]), None);
        assert_eq!(
            zone.regions.kind_at(render([12.01, 20., 30.])),
            Some(RegionKind::DRY)
        );
        assert_eq!(zone.regions.kind_at([f32::NAN, 0., 0.]), None);
    }

    #[test]
    fn eqgz1_regions_quantize_native_heading_instead_of_using_actor_radians() {
        use crate::regions::ZoneLine;
        let first = region_zone(
            1,
            &[(
                "ATP_02_synthetic",
                [10., 20., 30., 128.1, 0., 0., 2., -4., 8.],
            )],
        )
        .unwrap();
        let second = region_zone(
            1,
            &[(
                "ATP_02_synthetic",
                [10., 20., 30., 128.9, 0., 0., 2., -4., 8.],
            )],
        )
        .unwrap();
        for point in [[10., 21.9, 30.], [13.9, 20., 30.]] {
            assert_eq!(
                region_at_graphics(&first, point),
                Some(ZoneLine::Reference(20))
            );
            assert_eq!(
                region_at_graphics(&second, point),
                region_at_graphics(&first, point)
            );
        }
        assert_eq!(region_at_graphics(&first, [10., 22.1, 30.]), None);
        assert_eq!(region_at_graphics(&first, [14.1, 20., 30.]), None);
    }

    #[test]
    fn eqgz1_regions_include_faces_and_prefer_the_first_overlapping_record() {
        use crate::regions::ZoneLine;
        let data = [0., 0., 0., 0., 0., 0., 2., -4., 8.];
        let zone = region_zone(1, &[("ATP_01_first", data), ("ATP_02_second", data)]).unwrap();
        for point in [
            [2., 0., 0.],
            [-2., 0., 0.],
            [0., 4., 0.],
            [0., -4., 0.],
            [0., 0., 8.],
            [0., 0., -8.],
        ] {
            assert_eq!(
                region_at_graphics(&zone, point),
                Some(ZoneLine::Reference(10))
            );
        }
        assert!(
            zone.regions
                .segment_known(render([2., -3., 0.]), render([2., 3., 0.]))
        );
        let reversed = region_zone(1, &[("ATP_02_second", data), ("ATP_01_first", data)]).unwrap();
        assert_eq!(
            region_at_graphics(&reversed, [0.; 3]),
            Some(ZoneLine::Reference(20))
        );
    }

    #[test]
    fn eqgz1_regions_find_a_thin_route_without_sampling_or_retriggering_admission() {
        use crate::regions::ZoneLine;
        let zone = region_zone(
            1,
            &[("ATP_03_thin", [0.2001, 0., 0., 0., 0., 0., 0.0001, 2., 2.])],
        )
        .unwrap();
        let start = render([0., 0., 0.]);
        let end = render([1., 0., 0.]);
        let entry = zone.regions.zone_line_entry(start, end).unwrap();
        assert_eq!(
            zone.regions.zone_line_at(entry),
            Some(ZoneLine::Reference(30))
        );
        assert_eq!(zone.regions.zone_line_entry(entry, end), None);
    }

    #[test]
    fn eqgz1_regions_keep_the_native_five_digit_atp_and_six_digit_reference_fields() {
        use crate::regions::ZoneLine;
        let data = [0., 0., 0., 0., 0., 0., 2., 4., 8.];
        for (name, expected) in [
            ("ATP_00012_synthetic", 120),
            ("ATP_99999_synthetic", 999_990),
            ("ATP_01name", 10),
            ("ATP_Name", 0),
        ] {
            let zone = region_zone(1, &[(name, data)]).unwrap();
            assert_eq!(
                region_at_graphics(&zone, [0.; 3]),
                Some(ZoneLine::Reference(expected))
            );
        }
    }

    #[test]
    fn eqgz1_liquid_volumes_fill_every_view_the_classic_regions_fill() {
        use crate::regions::{Liquid, Medium, RegionKind, ZoneLine};
        let at = |x: f32| [x, 0., 0., 0., 0., 0., 2., -2., 2.];
        let zone = region_zone(
            1,
            &[
                ("ALV_pool", at(0.)),
                ("AWT_pool", at(10.)),
                ("AVW_pool", at(20.)),
                ("ATP_02_exit", at(30.)),
                ("unknown", at(40.)),
                ("atp_03", at(50.)),
                ("AWT", at(60.)),
                // Listed after the pool it shares space with, so hidden there.
                ("AWT_under", [0., 0., -2., 0., 0., 0., 2., 2., 2.]),
            ],
        )
        .unwrap();
        let regions = &zone.regions;
        for (x, kind, liquid, medium) in [
            (0., RegionKind::LAVA, Some(Liquid::Lava), Medium::Lava),
            (10., RegionKind::WATER, Some(Liquid::Water), Medium::Water),
            (
                20.,
                RegionKind::VELIOUS_WATER,
                None,
                Medium::OtherSubmerging,
            ),
            (30., RegionKind::DRY, None, Medium::Air),
            (40., RegionKind::DRY, None, Medium::Air),
            (50., RegionKind::DRY, None, Medium::Air),
            (60., RegionKind::DRY, None, Medium::Air),
            (70., RegionKind::DRY, None, Medium::Air),
        ] {
            let point = render([x, 0., 0.]);
            assert_eq!(regions.kind_at(point), Some(kind), "{x}");
            assert_eq!(regions.liquid_at(point), liquid, "{x}");
            assert_eq!(regions.medium_at(point), Some(medium), "{x}");
        }
        assert_eq!(regions.boundary_region_count(), 1);
        assert_eq!(
            region_at_graphics(&zone, [30., 0., 0.]),
            Some(ZoneLine::Reference(20))
        );
        // From above, the pool's own top; below its floor, the later water.
        let top = render([0., 0., 9.]);
        assert_eq!(regions.liquid_surface(top, -9.), Some((2., Liquid::Lava)));
        assert!(regions.passes_through(top, render([0., 0., -9.]), Liquid::Water));
        assert_eq!(
            regions.liquid_at(render([0., 0., -3.])),
            Some(Liquid::Water)
        );
        let own = regions.clone().with_titanium_own_liquids();
        assert_eq!(own.liquid_at(render([20., 0., 0.])), Some(Liquid::Water));
        assert_ne!(own.liquid_fingerprint(), regions.liquid_fingerprint());
    }

    #[test]
    fn a_box_over_many_volumes_copies_their_shared_list_once() {
        use crate::regions::Liquid;
        // A stream of overlapping pools, as Lavastorm's: copying the rest of
        // the list from each face would take 7^40 nodes.
        let pools: Vec<_> = (0..40_u8)
            .map(|at| {
                let x = f32::from(at) * 3.;
                ("ALV_pool", [x, 0., 0., 0., 0., 0., 2., 2., 2.])
            })
            .collect();
        let regions = region_zone(1, &pools).unwrap().regions;
        let inside = regions.within([-9., -1., -9.], [130., 9., 9.]).unwrap();
        for x in 0..130_u8 {
            for height in [-0.5, 1.9, 2.1] {
                let point = render([f32::from(x), 0.5, height]);
                assert_eq!(inside.liquid_at(point), regions.liquid_at(point));
            }
        }
        assert_eq!(inside.liquid_at(render([4., 0., 0.])), Some(Liquid::Lava));
        assert!(regions.within([-9., 3., -9.], [130., 9., 9.]).is_none());
    }

    #[test]
    fn parting_many_volumes_changes_no_answer() {
        use crate::regions::{Liquid, ZoneLine};
        // Turned, overlapping volumes of four kinds, listed in one zone and
        // each alone, there as lava so that it always shows its shape.
        let volumes: Vec<_> = (0..120_u8)
            .map(|at| {
                let [x, y, z] = [at % 12, at / 12, at % 5].map(f32::from);
                let tag = ["ALV_pool", "AWT_pool", "unknown", "ATP_07_exit"][usize::from(at % 4)];
                let turn = f32::from(at) * 11.;
                (tag, [x * 30., y * 25., z, turn, 0., 0., 19., -17., 6.])
            })
            .collect();
        let regions = region_zone(1, &volumes).unwrap().regions;
        let shapes: Vec<_> = volumes
            .iter()
            .map(|(tag, data)| {
                (
                    tag,
                    region_zone(1, &[("ALV_shape", *data)]).unwrap().regions,
                )
            })
            .collect();
        let mut held = [0; 5];
        for step in 0..4000_u32 {
            let share =
                |by: u32, over: u16| f32::from(u16::try_from(step * by % u32::from(over)).unwrap());
            let point = render([
                share(37, 380) - 20.,
                share(53, 280) - 20.,
                share(7, 24) - 10.,
            ]);
            let first = shapes
                .iter()
                .find(|(_, shape)| shape.liquid_at(point).is_some())
                .map(|(tag, _)| **tag);
            let (count, expected) = match first {
                None => (0, (None, None)),
                Some("ALV_pool") => (1, (Some(Liquid::Lava), None)),
                Some("AWT_pool") => (2, (Some(Liquid::Water), None)),
                Some("unknown") => (3, (None, None)),
                Some(_) => (4, (None, Some(ZoneLine::Reference(70)))),
            };
            held[count] += 1;
            let found = (regions.liquid_at(point), regions.zone_line_at(point));
            assert_eq!(found, expected, "{point:?}");
        }
        assert!(held.iter().all(|&count| count > 100), "{held:?}");
    }

    #[test]
    fn a_zone_of_too_many_volumes_is_refused() {
        let at = |x: f32| ("ALV_pool", [x, 0., 0., 0., 0., 0., 2., 2., 2.]);
        let apart: Vec<_> = (0..1025_u16).map(|x| at(f32::from(x) * 9.)).collect();
        assert!(region_zone(1, &apart[..1024]).is_ok());
        assert!(region_zone(1, &apart).is_err());
        assert!(region_zone(1, &[at(0.); 128]).is_ok());
        assert!(region_zone(1, &[at(0.); 129]).is_err());
    }

    #[test]
    fn floor_points_reach_the_last_of_many_volumes_under_one_floor() {
        use crate::regions::ZoneLine;
        // One large floor lies in every pool, cut by each before the exit.
        let mut volumes: Vec<_> = [-60., -30., 0., 30., 60.]
            .into_iter()
            .map(|x| ("ALV_pool", [x, 0., 0., 0., 0., 0., 5., 5., 5.]))
            .collect();
        volumes.push(("ATP_04_exit", [0., 40., 0., 0., 0., 0., 5., 5., 5.]));
        let zone = region_zone(1, &volumes).unwrap();
        let floor = [[-200., 0., -200.], [-200., 0., 200.], [300., 0., 0.]];
        let points = zone
            .regions
            .zone_line_floor_points(&[floor], 0.5, |_| true, &|| false);
        assert_ne!(points, [] as [[f32; 3]; 0]);
        for [x, y, z] in points {
            assert_eq!(
                zone.regions.zone_line_at([x, y + 0.5, z]),
                Some(ZoneLine::Reference(40))
            );
        }
    }

    #[test]
    fn a_zone_s_descriptor_is_its_archive_s_only_one_whatever_its_name() {
        let zon = region_descriptor(1, &[]);
        let named = install(&[("Exam.ZON", &zon)]);
        assert!(load_eqg_zone(named.path(), "example").is_ok());
        let two = install(&[("example.zon", &zon), ("other.zon", &zon)]);
        assert!(matches!(
            load_eqg_zone(two.path(), "example"),
            Err(LoadError::Unreadable { .. })
        ));
    }

    #[test]
    fn eqgz1_regions_reject_unsupported_or_unusable_records_instead_of_losing_them() {
        let data = [0., 0., 0., 0., 0., 0., 2., 4., 8.];
        for name in ["ATP_-1", "ATP_100000"] {
            assert!(region_zone(1, &[(name, data)]).is_err(), "{name}");
        }
        for (index, invalid) in [(0, f32::NAN), (3, f32::INFINITY), (6, 0.0)] {
            let mut broken = data;
            broken[index] = invalid;
            assert!(region_zone(1, &[("ATP_01_synthetic", broken)]).is_err());
        }
        for version in [1, 2] {
            let zone = region_zone(version, &[("ATP_01_synthetic", data)]).unwrap();
            assert_eq!(
                region_at_graphics(&zone, [1., 3., 7.]),
                Some(crate::regions::ZoneLine::Reference(10))
            );
        }
    }

    #[test]
    fn eqgz1_regions_supply_floor_route_points_using_the_same_authored_volume() {
        use crate::regions::ZoneLine;
        let zone = region_zone(
            1,
            &[("ATP_04_floor", [0., 0., 0., 0., 0., 0., 0.001, 2., 2.])],
        )
        .unwrap();
        let floors = [[[-1., -0.5, -1.], [-1., -0.5, 1.], [1., -0.5, -1.]]];
        let points = zone
            .regions
            .zone_line_floor_points(&floors, 0.5, |_| true, &|| false);
        assert_ne!(points, [] as [[f32; 3]; 0]);
        for point in points {
            let origin = (Vec3::from_array(point) + Vec3::Y * 0.5).to_array();
            assert_eq!(
                zone.regions.zone_line_at(origin),
                Some(ZoneLine::Reference(40))
            );
        }
    }
    #[test]
    fn eqgz1_regions_apply_negated_pitch_and_third_axis_roll() {
        use crate::regions::ZoneLine;
        let pitched = region_zone(
            1,
            &[("ATP_01_pitch", [0., 0., 0., 64.9, 64.1, 0., 8., 0.5, 0.5])],
        )
        .unwrap();
        // A long local X points equally along graphics X/Y and toward +Z.
        assert_eq!(
            region_at_graphics(&pitched, [3.5, 3.5, 4.9]),
            Some(ZoneLine::Reference(10))
        );
        assert_eq!(region_at_graphics(&pitched, [3.5, 3.5, -4.9]), None);
        let rolled = region_zone(
            1,
            &[("ATP_02_roll", [0., 0., 0., 0., 0., 64.9, 0.5, 8., 0.5])],
        )
        .unwrap();
        assert_eq!(
            region_at_graphics(&rolled, [0., 4.9, 4.9]),
            Some(ZoneLine::Reference(20))
        );
        assert_eq!(region_at_graphics(&rolled, [0., 4.9, -4.9]), None);
    }
}
