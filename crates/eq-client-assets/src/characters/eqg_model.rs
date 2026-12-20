//! Installed EQG character models and their packaged animation tracks.

use std::{
    collections::HashMap,
    fs::File,
    io,
    path::{Path, PathBuf},
};

use libeq::pfs::PfsReader;
use libeq_eqg::mesh;

use super::{
    CharacterAsset, Piece,
    eqg_rig::{self, Influences, Input, Rig},
};
use crate::{LoadError, ZonePrimitive, ZoneTexture, skeleton::Skin};

struct Model {
    rig: Rig,
    parts: Vec<(Piece, ZonePrimitive, Skin)>,
    textures: Vec<ZoneTexture>,
    texture_indices: crate::TextureIndex,
}

impl Model {
    fn new(rig: Rig) -> Self {
        Self {
            rig,
            parts: Vec::new(),
            textures: Vec::new(),
            texture_indices: crate::TextureIndex::default(),
        }
    }

    fn add(
        &mut self,
        mesh: &mesh::Mesh<'_>,
        weights: &[Influences],
        piece: Piece,
        archive: &mut PfsReader<File>,
    ) -> Result<(), LoadError> {
        for (mut primitive, indices) in
            crate::eqg::rig_geometry(mesh, archive, &mut self.textures, &mut self.texture_indices)?
        {
            for coordinate in &mut primitive.texture_coordinates {
                coordinate[1] = 1.0 - coordinate[1];
            }
            let influences: Vec<_> = indices.iter().map(|&index| weights[index]).collect();
            let skin = Skin {
                positions: primitive.positions.clone(),
                normals: primitive.normals.clone(),
                bones: influences
                    .iter()
                    .map(|vertex| usize::from(vertex.joints[0]))
                    .collect(),
                influences: Some(influences),
            };
            self.parts.push((piece, primitive, skin));
        }
        Ok(())
    }

    fn finish(self, name: String, source: PathBuf) -> Option<CharacterAsset> {
        let Self {
            rig,
            parts,
            textures,
            ..
        } = self;
        if parts.is_empty() {
            return None;
        }
        let mut primitives = Vec::new();
        let mut pieces = Vec::new();
        let mut skins = Vec::new();
        for (piece, primitive, skin) in parts {
            pieces.push(piece);
            primitives.push(primitive);
            skins.push(skin);
        }
        let attachments = [
            ["ARMR_WEAP", "R_POINT", "R_POINT_POINT"],
            ["ARML_WEAP", "L_POINT", "L_POINT_POINT"],
            ["ARML_SHLD", "SHIELD_POINT", "SHIELD_POINT_POINT"],
        ]
        .map(|aliases| {
            aliases
                .iter()
                .find_map(|alias| rig.names.iter().position(|bone| bone == alias))
        });
        let names: Vec<_> = rig.names.iter().map(String::as_str).collect();
        let spell_points = super::spell_points(&names, &name, &rig.parents);
        Some(CharacterAsset {
            name,
            materials: vec![None; primitives.len()],
            primitives,
            textures,
            pieces,
            source,
            graphics: crate::GraphicsPacks::default(),
            luclin: false,
            root_bone: rig.root_bone,
            catalog: HashMap::new(),
            parents: rig.parents.clone(),
            base_pose: Vec::new(),
            clips: HashMap::new(),
            skins,
            attachments,
            spell_points,
            cosmetics: [None; 2],
            head: None,
            // [I] EQG definition radius/actor class has not been established.
            collision_definition: None,
            eqg: Some(rig),
        })
    }
}

pub(in crate::characters) fn load(
    directory: &Path,
    zone: Option<&str>,
    model: &str,
) -> Option<CharacterAsset> {
    let stem = model.to_ascii_lowercase();
    if stem.is_empty() || !stem.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return None;
    }
    let zone_archives = zone.into_iter().flat_map(|zone| {
        [
            directory.join(format!("{zone}_chr.eqg")),
            directory.join(format!("{zone}.eqg")),
        ]
    });
    zone_archives
        .chain([directory.join(format!("{stem}.eqg"))])
        .find_map(|path| read(directory, path, &stem).ok().flatten())
}

fn read(directory: &Path, path: PathBuf, stem: &str) -> Result<Option<CharacterAsset>, LoadError> {
    let file = match File::open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(LoadError::OpenArchive { path, source }),
    };
    let mut archive = PfsReader::open(file)?;
    let mut model = read_model(&mut archive, stem)?;
    if let Some(model) = &mut model {
        model.rig.emitters =
            crate::items::model_emitters(directory, &mut archive, stem, &model.rig.names)
                .unwrap_or_default();
    }
    Ok(model.and_then(|model| model.finish(stem.to_ascii_uppercase(), path)))
}

fn read_model(archive: &mut PfsReader<File>, stem: &str) -> Result<Option<Model>, LoadError> {
    let mut model = if let Some(bytes) = archive.get(&format!("{stem}.mds"))? {
        read_mds(&bytes, stem, archive)?
    } else if let Some(bytes) = archive.get(&format!("{stem}.mod"))? {
        read_mod(&bytes, archive)?
    } else {
        return Ok(None);
    };
    read_clips(archive, stem, &mut model.rig)?;
    Ok(Some(model))
}

pub(crate) fn read_item(
    archive: &mut PfsReader<File>,
    source: PathBuf,
    stem: &str,
) -> Result<Option<CharacterAsset>, LoadError> {
    Ok(
        read_model(archive, stem)?
            .and_then(|model| model.finish(stem.to_ascii_uppercase(), source)),
    )
}

fn read_mod(bytes: &[u8], archive: &mut PfsReader<File>) -> Result<Model, LoadError> {
    let mesh = mesh::parse(bytes).map_err(|_| eqg_rig::invalid("model geometry"))?;
    let bones = mesh.bone_count.unwrap_or_default() as usize;
    let rows = mesh
        .trailing_data
        .split_at_checked(bones.saturating_mul(56))
        .ok_or_else(|| eqg_rig::invalid("bone table"))?;
    let rig = Rig::read(rows.0, mesh.string_table, bones)
        .ok_or_else(|| eqg_rig::invalid("bone hierarchy"))?;
    let weights = read_weights(rows.1, mesh.vertices.len(), bones)?;
    let mut model = Model::new(rig);
    model.add(&mesh, &weights, Piece::Fixed, archive)?;
    Ok(model)
}

fn read_weights(bytes: &[u8], vertices: usize, bones: usize) -> Result<Vec<Influences>, LoadError> {
    let expected = vertices.saturating_mul(36);
    let (rows, tail) = bytes
        .split_at_checked(expected)
        .ok_or_else(|| eqg_rig::invalid("weight table length"))?;
    if !matches!(tail, [] | [0, 0, 0, 0]) {
        return Err(eqg_rig::invalid("weight table suffix"));
    }
    eqg_rig::weights(rows, vertices, bones).ok_or_else(|| eqg_rig::invalid("skin weights"))
}

struct Sections<'a> {
    version: u32,
    strings: &'a [u8],
    materials: u32,
    material_bytes: &'a [u8],
    bones: usize,
    bone_bytes: &'a [u8],
    pieces: usize,
    input: Input<'a>,
}

fn read_sections(bytes: &[u8]) -> Option<Sections<'_>> {
    let mut input = Input::new(bytes);
    if input.take(4)? != b"EQGS" {
        return None;
    }
    let version = input.word()?;
    if !(1..=3).contains(&version) {
        return None;
    }
    let string_bytes = input.count()?;
    let materials = input.word()?;
    let bones = input.count()?;
    let pieces = input.count()?;
    let strings = input.take(string_bytes)?;
    let materials_start = input.remaining;
    for _ in 0..materials {
        input.take(12)?;
        let properties = input.count()?;
        input.take(properties.checked_mul(12)?)?;
    }
    let material_bytes = &materials_start[..materials_start.len() - input.remaining.len()];
    let bone_bytes = input.take(bones.checked_mul(56)?)?;
    Some(Sections {
        version,
        strings,
        materials,
        material_bytes,
        bones,
        bone_bytes,
        pieces,
        input,
    })
}

struct Part<'a> {
    name: &'a str,
    main: bool,
    mesh: Vec<u8>,
    weights: &'a [u8],
    vertices: usize,
}

impl<'a> Sections<'a> {
    fn take_part(&mut self) -> Option<Part<'a>> {
        let main = self.input.word()? != 0;
        let name = eqg_rig::name(self.strings, self.input.word()?)?;
        let vertices = self.input.count()?;
        let triangles = self.input.count()?;
        let assignments = self.input.count()?;
        if assignments != vertices {
            return None;
        }
        let vertex_size = if self.version == 3 { 44 } else { 32 };
        let geometry = self.input.take(
            vertices
                .checked_mul(vertex_size)?
                .checked_add(triangles.checked_mul(20)?)?,
        )?;
        let weights = self.input.take(vertices.checked_mul(36)?)?;
        // An EQGS piece shares its model's materials and uses the same
        // vertex/face format as EQGM. Feed that geometry to the common reader.
        let mut mesh = b"EQGM".to_vec();
        for word in [
            self.version,
            u32::try_from(self.strings.len()).ok()?,
            self.materials,
            u32::try_from(vertices).ok()?,
            u32::try_from(triangles).ok()?,
            0,
        ] {
            mesh.extend_from_slice(&word.to_le_bytes());
        }
        mesh.extend_from_slice(self.strings);
        mesh.extend_from_slice(self.material_bytes);
        mesh.extend_from_slice(geometry);
        if self.version == 2 {
            mesh.extend_from_slice(&0_u32.to_le_bytes());
        }
        Some(Part {
            name,
            main,
            mesh,
            weights,
            vertices,
        })
    }
}

fn read_mds(bytes: &[u8], stem: &str, archive: &mut PfsReader<File>) -> Result<Model, LoadError> {
    let mut sections = read_sections(bytes).ok_or_else(|| eqg_rig::invalid("multipart header"))?;
    let rig = Rig::read(sections.bone_bytes, sections.strings, sections.bones)
        .ok_or_else(|| eqg_rig::invalid("multipart bone hierarchy"))?;
    let mut model = Model::new(rig);
    let code = stem.to_ascii_uppercase();
    for _ in 0..sections.pieces {
        let part = sections
            .take_part()
            .ok_or_else(|| eqg_rig::invalid("multipart piece"))?;
        let mesh = mesh::parse(&part.mesh).map_err(|_| eqg_rig::invalid("multipart geometry"))?;
        let weights = read_weights(part.weights, part.vertices, sections.bones)?;
        let name = part.name.to_ascii_uppercase();
        let piece = Piece::of(&code, &format!("{name}_DMSPRITEDEF"));
        if piece != Piece::Fixed || part.main {
            model.add(&mesh, &weights, piece, archive)?;
        }
    }
    if !matches!(sections.input.remaining, [] | [0, 0, 0, 0]) {
        return Err(eqg_rig::invalid("multipart model suffix"));
    }
    Ok(model)
}

fn read_clips(archive: &mut PfsReader<File>, stem: &str, rig: &mut Rig) -> Result<(), LoadError> {
    let suffix = format!("_{stem}.ani");
    let mut files = archive.filenames()?;
    files.sort_unstable();
    for file in files {
        let lower = file.to_ascii_lowercase();
        if !lower.ends_with(&suffix) {
            continue;
        }
        let Some((prefix, take)) = lower.split_once('_') else {
            continue;
        };
        if !take.starts_with("ba_1_") {
            continue;
        }
        let Some(code) = clip_code(prefix) else {
            continue;
        };
        if rig.length(code).is_some() {
            continue;
        }
        if let Some(bytes) = archive.get(&file)? {
            rig.add_clip(code, &bytes);
        }
    }
    Ok(())
}

/// Semantic pose equivalents for verified installed names. The digits in an
/// EQGA filename choose its variant, independently of wire animation IDs.
fn clip_code(prefix: &str) -> Option<&'static str> {
    if prefix == "bwlk" {
        return Some("BWLK");
    }
    let native = match prefix {
        "slpr" => 1,
        "blpr" => 2,
        "stpr" => 3,
        "sl2h" => 7,
        "bl2h" => 8,
        "st2h" => 9,
        "bash" => 12,
        "patk" => 13,
        "kick" => 16,
        "rkck" => 17,
        "mha1" => 23,
        "walk" => 25,
        "nrun" => 27,
        "stnd" => 31,
        "idle" => 32,
        "jmpa" => 44,
        "jmpu" => 45,
        "cwlk" => 46,
        "clmb" => 47,
        "twtr" => 48,
        "swim" => 49,
        "gcst" => 54,
        "dcst" => 55,
        "mcst" => 56,
        "flch" => 64,
        "msht" => 65,
        "crmp" => 67,
        "fall" => 72,
        "nbow" => 73,
        _ => return None,
    };
    crate::items::classic_clip(native)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    #[ignore = "requires EQ_PROBE_INSTALL, a user-owned Titanium client installation"]
    fn installed_eqg_body_rigs_have_weighted_meshes_and_timed_poses() {
        let directory = PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
        for (code, bones) in [("CWR", 33), ("CWG", 66), ("MUR", 84)] {
            let asset = crate::characters::load_installed_character(
                &directory,
                "qeynos",
                code,
                &crate::characters::DonorArchives::default(),
            )
            .unwrap();
            assert_eq!(asset.bone_count(), bones);
            assert_eq!(asset.inverse_bind().unwrap().len(), bones);
            let skin = asset.skin(0).unwrap();
            assert!(
                skin.influences
                    .unwrap()
                    .iter()
                    .any(|vertex| vertex.weights[1] > 0.0)
            );
            let extent = asset.span().unwrap();
            assert!(extent.1 - extent.0 > 1.0, "{code} {extent:?}");
            assert!(asset.clip_seconds("P01").unwrap() > 0.0, "{code}");
            let seconds = asset.clip_seconds("L02").unwrap();
            assert!(seconds > 0.0, "{code}");
            let start = asset.pose("L02", 0.0);
            let middle = asset.pose("L02", seconds * 0.5);
            assert!(
                start.iter().zip(middle).any(|(a, b)| a
                    .positions
                    .iter()
                    .zip(b.positions)
                    .any(|(a, b)| Vec3::from_array(*a).distance(Vec3::from_array(b)) > 0.01)),
                "{code}"
            );
            assert!(asset.standing_bottom().is_some());
            assert!(
                asset
                    .actor_emitters()
                    .iter()
                    .any(|effect| effect.bone.is_some())
            );
            assert!(asset.actor_emitters().iter().any(|effect| {
                matches!(effect.timing, crate::items::ActorTiming::Animation { .. })
            }));
        }
    }
}
