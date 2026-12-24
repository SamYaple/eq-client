//! Classic character archive discovery, independent of the renderer and session.

mod model;
mod visual;
pub(crate) use model::load_eqg_item;
pub use model::{
    Attachment, BonePose, CharacterAsset, CharacterPose, CreationAppearance, Influences, Piece,
    STANDING_CLIP, SkinBind, load_character, load_creation_character, load_luclin_character,
    luclin_source,
};

use crate::Archive;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use libeq::wld::Wld;
use libeq::wld::parser::{DmSprite, FragmentRef, FragmentType, HierarchicalSpriteDef, WldDoc};

use crate::LoadError;

/// The character archives parsed for the models read from them, each parsed
/// once however many models it holds or lends movements to: most of a zone's
/// spawns come from the same two or three. Clones share the archives, so
/// models can be read side by side; a fresh handle starts empty.
#[derive(Clone, Default)]
pub struct CharacterArchives {
    archives: Arc<Mutex<HashMap<PathBuf, Parsed>>>,
    sources: visual::Sources,
    packs: crate::GraphicsPacks,
    // Local to one logical read, including its donors and attachments.
    model_overlay: std::sync::OnceLock<()>,
}

/// One archive's WLD, once parsed. Its own lock is held while it is read, so
/// the readers of other archives go on meanwhile.
type Parsed = Arc<Mutex<Option<Arc<Wld>>>>;

impl CharacterArchives {
    /// The archive's parsed WLD, read by the first to ask while the others
    /// who want it wait. A failure is not kept: the next to ask tries again.
    fn read(&self, path: &Path) -> Result<Arc<Wld>, LoadError> {
        let entry = {
            let mut archives = self.archives.lock().unwrap_or_else(PoisonError::into_inner);
            Arc::clone(archives.entry(path.to_owned()).or_default())
        };
        let mut parsed = entry.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(world) = &*parsed {
            return Ok(Arc::clone(world));
        }
        let world = Arc::new(model::read_world(path)?);
        *parsed = Some(Arc::clone(&world));
        Ok(world)
    }

    /// Forgets the archives, once no more models are to be read from them for
    /// now. Reads still running keep theirs.
    pub fn clear(&self) {
        let mut archives = self.archives.lock().unwrap_or_else(PoisonError::into_inner);
        archives.clear();
        self.sources
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    /// The archives parsed and still held.
    #[cfg(test)]
    fn held(&self) -> usize {
        let archives = self.archives.lock().unwrap_or_else(PoisonError::into_inner);
        archives
            .values()
            .filter(|entry| entry.lock().is_ok_and(|parsed| parsed.is_some()))
            .count()
    }
}

/// Finds a classic model in the zone archive or the installation's global
/// archives, with the movements it borrows from another model in any of them,
/// all read through `parsed`.
///
/// # Errors
/// Returns [`LoadError::InvalidZoneName`] for a zone name that could leave the
/// installation, and otherwise the last asset error when no candidate supplies
/// a usable model.
pub fn load_installed_character(
    directory: &Path,
    zone: &str,
    model: &str,
    parsed: &CharacterArchives,
) -> Result<CharacterAsset, LoadError> {
    let zone = crate::zone_name(zone)?;
    let mut archives = vec![crate::archives::zone_characters(zone)];
    archives.extend(crate::archives::global_characters());
    load_from(directory, archives, model, parsed)
        .or_else(|classic| model::load_eqg(directory, Some(zone), model).ok_or(classic))
}

/// Load the creation portrait with the selected models and textures.
///
/// # Errors
/// Returns the original preview error or an invalid graphics pack.
pub fn load_creation_character_with_graphics(
    directory: &Path,
    model: &str,
    look: CreationAppearance,
    ids: &[String],
) -> Result<CharacterAsset, LoadError> {
    let packs = crate::GraphicsPacks::open(directory, ids).map_err(LoadError::GraphicsPack)?;
    visual::Request::Creation(directory.into(), look).load(
        model,
        &CharacterArchives::default(),
        &packs,
    )
}

/// Load a classic model from the selected packs or the requested archive.
///
/// # Errors
/// Returns the original character error or an unreadable pack texture.
pub fn load_character_with_graphics(
    path: &Path,
    model: &str,
    packs: &crate::graphics_packs::GraphicsPacks,
) -> Result<CharacterAsset, LoadError> {
    visual::Request::Single(path.into()).load(model, &CharacterArchives::default(), packs)
}

/// Resolve complete models and animation donors in normal archive order.
/// Within a given archive the last pack supplying the requested model wins.
///
/// # Errors
/// Returns errors reading a model or selecting its images.
pub fn load_installed_character_with_graphics(
    directory: &Path,
    zone: Option<&str>,
    model: &str,
    parsed: &CharacterArchives,
    ids: &[String],
) -> Result<CharacterAsset, LoadError> {
    let packs = crate::GraphicsPacks::open(directory, ids).map_err(LoadError::GraphicsPack)?;
    visual::Request::Classic(directory.into(), zone.map(str::to_owned)).load(model, parsed, &packs)
}

/// Read a Luclin player and its supporting appearance archives together.
///
/// # Errors
/// Returns an error if the model or a required appearance resource is unavailable.
pub fn load_luclin_with_graphics(
    directory: &Path,
    model: &str,
    (race, gender): (u32, u32),
    parsed: &CharacterArchives,
    ids: &[String],
) -> Result<CharacterAsset, LoadError> {
    let packs = crate::GraphicsPacks::open(directory, ids).map_err(LoadError::GraphicsPack)?;
    let look = CreationAppearance {
        race,
        gender,
        ..CreationAppearance::default()
    };
    visual::Request::Creation(directory.into(), look).load(model, parsed, &packs)
}

/// Finds a classic model in the installation's global archives alone, as
/// [`load_installed_character`] does past a zone's own: the model a race
/// draws with wherever a zone doesn't replace it.
///
/// # Errors
/// The last asset error when no global archive supplies a usable model.
pub fn load_global_character(
    directory: &Path,
    model: &str,
    parsed: &CharacterArchives,
) -> Result<CharacterAsset, LoadError> {
    load_from(
        directory,
        crate::archives::global_characters().collect(),
        model,
        parsed,
    )
    .or_else(|classic| model::load_eqg(directory, None, model).ok_or(classic))
}

/// The model from the first of `archives` (by stem) under `directory` that
/// supplies a usable one, borrowing movements from the others.
fn load_from(
    directory: &Path,
    archives: Vec<String>,
    model: &str,
    parsed: &CharacterArchives,
) -> Result<CharacterAsset, LoadError> {
    let archives: Vec<_> = archives
        .into_iter()
        .map(|archive| crate::archives::path(directory, &archive))
        .collect();
    let mut last_error = None;
    for (index, archive) in archives.iter().enumerate() {
        // Another candidate may hold the movements this model borrows.
        let others: Vec<_> = archives
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != index)
            .map(|(_, path)| path.clone())
            .collect();
        match model::load_with_donors(archive, model, &others, parsed) {
            Ok(asset) => return Ok(asset),
            Err(error @ LoadError::GraphicsPack(_)) => return Err(error),
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or_else(|| invalid("no character archive candidates")))
}

/// A skeletal model available in a locally supplied character archive.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CharacterDefinition {
    /// WLD skeleton identifier, retained for subsequent mesh and animation lookup.
    pub name: String,
    /// Number of bones in original WLD order (the skin weights use these indices).
    pub bone_count: usize,
    /// Mesh identifiers explicitly attached to this skeleton.
    pub meshes: Vec<String>,
}

/// Lists skeletons and validates their base tracks and attached mesh references.
///
/// This first model-loading stage deliberately does not infer race, equipment,
/// or appearance from filename prefixes. Those belong to the character selection
/// and session layers.
///
/// # Errors
/// Returns an error for unreadable archives, absent WLD data, or broken skeleton
/// references. Game asset bytes are never written to the project directory.
pub fn inspect_archive(path: &Path) -> Result<Vec<CharacterDefinition>, LoadError> {
    let mut archive = Archive::open(path)?;
    let stem = path
        .file_stem()
        .and_then(|name| name.to_str())
        .ok_or_else(|| LoadError::ParseWorld("character archive needs a UTF-8 filename".into()))?;
    let world_name = format!("{stem}.wld");
    let bytes = archive
        .get(&world_name)?
        .ok_or(LoadError::MissingWorld(world_name))?;
    let doc = WldDoc::parse(&bytes).map_err(|errors| {
        LoadError::ParseWorld(format!("{} character WLD parse errors", errors.len()))
    })?;
    let mut characters = Vec::new();
    for skeleton in doc.fragment_iter::<HierarchicalSpriteDef>() {
        let name = doc
            .get_string(skeleton.name_reference)
            .ok_or_else(|| invalid("skeleton name"))?
            .to_owned();
        let bones = crate::skeleton::Skeleton::read(&doc, skeleton)?;
        for rest in &bones.rest {
            match rest {
                crate::skeleton::Rest::Untracked => return Err(invalid("fragment type")),
                crate::skeleton::Rest::NoDefinition => return Err(invalid("base track")),
                crate::skeleton::Rest::NoFrames { count: 0 } => {
                    return Err(invalid("empty base track"));
                }
                _ => {}
            }
        }
        let mut meshes = Vec::new();
        for &reference in skeleton.dm_sprites.as_deref().unwrap_or_default() {
            let sprite: &DmSprite = resolve(&doc, reference)?;
            // libeq types this reference as a modern mesh, but global_chr also
            // contains legacy 0x2c skins (including the invisible-man model).
            let FragmentRef::Index(index, _) = sprite.reference else {
                return Err(invalid("named skin reference"));
            };
            let fragment = index
                .checked_sub(1)
                .and_then(|index| doc.at(index as usize));
            let name_reference = match fragment {
                Some(FragmentType::DmSpriteDef2(mesh)) => mesh.name_reference,
                Some(FragmentType::DmSpriteDef(mesh)) => mesh.name_reference,
                _ => return Err(invalid("skin mesh")),
            };
            let mesh_name = doc
                .get_string(name_reference)
                .ok_or_else(|| invalid("mesh name"))?;
            meshes.push(mesh_name.to_owned());
        }
        characters.push(CharacterDefinition {
            name,
            bone_count: skeleton.dags.len(),
            meshes,
        });
    }
    Ok(characters)
}

fn resolve<T: libeq::wld::parser::Fragment + 'static>(
    doc: &WldDoc,
    index: u32,
) -> Result<&T, LoadError> {
    let index = i32::try_from(index)
        .ok()
        .filter(|index| *index > 0)
        .ok_or_else(|| invalid("fragment index"))?;
    doc.get(&FragmentRef::new(index))
        .ok_or_else(|| invalid("fragment type"))
}

fn invalid(detail: &str) -> LoadError {
    LoadError::ParseWorld(format!("invalid character {detail}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn server_zone_names_never_leave_the_installation() {
        assert!(matches!(
            super::load_installed_character(
                std::path::Path::new("unused"),
                "../secrets",
                "HUM",
                &super::CharacterArchives::default(),
            ),
            Err(crate::LoadError::InvalidZoneName(_))
        ));
    }

    use crate::skeleton::validate_parents;

    #[test]
    fn hierarchy_accepts_parent_after_child_and_multiple_roots() {
        assert!(validate_parents(&[Some(2), None, Some(1), None]).is_ok());
    }

    #[test]
    #[ignore = "requires EQ_PROBE_INSTALL, a user-owned client installation"]
    fn installed_models_name_their_materials_and_find_other_looks() {
        let install = std::env::var("EQ_PROBE_INSTALL").unwrap();
        let install = std::path::Path::new(&install);
        let donors = super::CharacterArchives::default();
        let human = super::load_installed_character(install, "qeynos2", "HUM", &donors).unwrap();
        let materials: Vec<_> = human.materials.iter().flatten().collect();
        println!("HUM materials: {materials:?}");
        assert!(
            materials
                .iter()
                .any(|name| name.as_str() == "HUMCH0001_MDF")
        );
        assert!(human.has_material("humch0201_mdf"));
        let (chain, _) = human.material_texture("HUMCH0201_MDF").unwrap().unwrap();
        assert!(chain.width > 0 && chain.name.contains("humch0201"));
        assert!(human.material_texture("HUMCH9901_MDF").unwrap().is_none());
        // Both hands and the shield point are on the skeleton.
        let (_, attachments) = human.pose_with_attachments("P01", 0.0, true, &[]);
        println!("HUM attachments: {attachments:?}");
        assert!(attachments.iter().all(Option::is_some));
        // The right hand is on the right. A model faces heading 0 as stored,
        // with up along Y, so its right is facing × up; a mirrored frame would
        // put the right hand on the left.
        let right = eq_client_axes::from_wld(glam::Vec3::X).cross(glam::Vec3::Y);
        let side = |point: super::Attachment| {
            attachments[point.index()]
                .unwrap()
                .w_axis
                .truncate()
                .dot(right)
        };
        assert!(side(super::Attachment::RightHand) > 0.0);
        assert!(side(super::Attachment::LeftHand) < 0.0);
        // The robe body and the three helmed heads come with the model, and
        // the archive has every robe's materials.
        for piece in [
            super::Piece::Body(1),
            super::Piece::Head(1),
            super::Piece::Head(2),
            super::Piece::Head(3),
        ] {
            assert!(human.pieces.contains(&piece), "{piece:?}");
        }
        assert!(human.has_material("CLK0701_MDF") && human.has_material("CLK1006_MDF"));

        // The Barbarian leather head uses a numbered helmet surface and a
        // separate face. Both need to survive the installed-model load.
        let barbarian = super::load_global_character(install, "BAM", &donors).unwrap();
        for name in ["BAMHE0102_MDF", "BAMHE0001_MDF"] {
            assert!(
                barbarian
                    .pieces
                    .iter()
                    .zip(&barbarian.materials)
                    .any(|(piece, material)| *piece == super::Piece::Head(1)
                        && material.as_deref() == Some(name))
            );
            assert!(barbarian.material_texture(name).unwrap().is_some());
        }
    }

    #[test]
    fn hierarchy_rejects_cycles_and_invalid_indices() {
        assert!(validate_parents(&[Some(1), Some(0)]).is_err());
        assert!(validate_parents(&[Some(0)]).is_err());
        assert!(validate_parents(&[Some(4)]).is_err());
    }

    #[test]
    #[ignore = "requires EQ_PROBE_INSTALL, a user-owned client installation"]
    fn a_zone_model_borrows_movements_kept_in_a_global_archive() {
        let install = std::env::var("EQ_PROBE_INSTALL").unwrap();
        let install = std::path::Path::new(&install);
        let donors = super::CharacterArchives::default();
        for model in ["COM", "COF"] {
            let coldain =
                super::load_installed_character(install, "thurgadina", model, &donors).unwrap();
            let codes = coldain.animation_codes();
            println!("{model} clips: {codes:?}");
            assert!(codes.contains(&"P01") && codes.contains(&"L01"));
            // The one-archive loader still sees only the zone archive's tracks.
            let alone = super::load_character(&install.join("thurgadina_chr.s3d"), model).unwrap();
            assert_eq!(alone.animation_codes(), [] as [&str; 0]);
        }
        // Both came from the zone's archive and borrowed from global_chr and
        // the later movements.
        assert_eq!(donors.held(), 3);
        let donors = super::CharacterArchives::default();
        let human = super::load_installed_character(install, "qeynos2", "HUM", &donors).unwrap();
        let alone = super::load_character(&install.join("global_chr.s3d"), "HUM").unwrap();
        for code in alone.animation_codes() {
            assert_eq!(human.clip_seconds(code), alone.clip_seconds(code), "{code}");
        }
        // The relaxed stance and its idle move are the donor's later ones.
        for code in ["P08", "O02", "S28"] {
            assert_eq!(alone.clip_seconds(code), None, "{code}");
            assert!(human.clip_seconds(code).is_some(), "{code}");
        }
        // The human's own archive holds its donor, so past the zone's, which
        // lacks it, only the later movements are read.
        assert_eq!(donors.held(), 3);
    }

    /// Prints, for each model a zone shows, what the client would draw: the
    /// archive it came from, its pieces, its base-look height and, per clip,
    /// how far the base-look pieces reach and whether any point is lost
    /// (not finite). A model that loads yet draws nothing visible shows here
    /// as no base pieces, a collapsed height or lost points.
    #[test]
    #[ignore = "requires EQ_PROBE_INSTALL, a user-owned client installation"]
    fn inspect_zone_models() {
        let install = std::env::var("EQ_PROBE_INSTALL").unwrap();
        let install = std::path::Path::new(&install);
        let zone = std::env::var("EQ_PROBE_ZONE").unwrap_or_else(|_| "akanon".into());
        let models = std::env::var("EQ_PROBE_MODELS")
            .unwrap_or_else(|_| "CLM,CLF,GNM,GNF,RAT,SPI,BET,SNA,BIX,DWM,DWF".into());
        let donors = super::CharacterArchives::default();
        for model in models.split(',').map(str::trim).filter(|m| !m.is_empty()) {
            let asset = match super::load_installed_character(install, &zone, model, &donors) {
                Ok(asset) => asset,
                Err(error) => {
                    println!("{model}: not loaded ({error})");
                    continue;
                }
            };
            let archive = asset
                .source()
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let mut pieces: Vec<String> = asset.pieces.iter().map(|p| format!("{p:?}")).collect();
            pieces.dedup();
            let base: Vec<bool> = asset.pieces.iter().map(|piece| piece.base()).collect();
            let shown = base.iter().filter(|shown| **shown).count();
            println!(
                "{model}: from {archive}; {} primitives, {shown} in the base look; pieces {pieces:?}; base span {:?}; clips {:?}",
                asset.primitives.len(),
                asset.span(),
                asset.animation_codes(),
            );
            for clip in asset.animation_codes() {
                let length = asset.clip_seconds(clip).unwrap_or(0.0);
                for at in [0.0, length / 2.0] {
                    let (poses, _) = asset.pose_with_attachments(clip, at, true, &base);
                    let points: Vec<[f32; 3]> = poses
                        .iter()
                        .flatten()
                        .flat_map(|pose| pose.positions.iter().copied())
                        .collect();
                    let lost = points
                        .iter()
                        .filter(|p| !p.iter().all(|v| v.is_finite()))
                        .count();
                    let reach = |axis: usize| {
                        points
                            .iter()
                            .map(|p| p[axis])
                            .filter(|v| v.is_finite())
                            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| {
                                (lo.min(v), hi.max(v))
                            })
                    };
                    println!(
                        "  {clip} at {at:.2}s: x {:?} y {:?} z {:?}; {} points, {lost} lost",
                        reach(0),
                        reach(1),
                        reach(2),
                        points.len(),
                    );
                }
            }
        }
    }

    /// Prints how many bones the skeletons of every character archive in the
    /// installation have, the most in each archive and every model over 256,
    /// the most joints a skin may have where it is drawn; fails if any is.
    #[test]
    #[ignore = "requires EQ_PROBE_INSTALL, a user-owned client installation"]
    fn inspect_bone_counts() {
        let install = std::env::var("EQ_PROBE_INSTALL").unwrap();
        let mut archives: Vec<_> = std::fs::read_dir(&install)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.to_ascii_lowercase().ends_with("_chr.s3d"))
            })
            .collect();
        archives.sort();
        let (mut models, mut most, mut over) = (0, 0, Vec::new());
        for archive in &archives {
            let Ok(characters) = super::inspect_archive(archive) else {
                continue;
            };
            let mut names: Vec<String> = characters
                .into_iter()
                .filter_map(|character| character.name.split('_').next().map(str::to_owned))
                .collect();
            names.sort();
            names.dedup();
            let mut archive_most = 0;
            for name in names {
                let Ok(asset) = super::load_character(archive, &name) else {
                    continue;
                };
                models += 1;
                archive_most = archive_most.max(asset.bone_count());
                if asset.bone_count() > 256 {
                    over.push(format!("{name} ({})", asset.bone_count()));
                }
            }
            most = usize::max(most, archive_most);
            let file = archive.file_name().unwrap_or_default().to_string_lossy();
            println!("{file}: at most {archive_most} bones");
        }
        println!(
            "{} archives, {models} models, at most {most} bones; over 256: {over:?}",
            archives.len()
        );
        assert_eq!(over, Vec::<String>::new());
    }

    /// Prints, for every model in a zone's character archive, which movement
    /// clips move the body below the root (checklist 6.232). A model whose
    /// walk moves only the root is drawn walking in its run, and the other
    /// way round. `EQ_PROBE_ZONE` defaults to the gnolls' zone.
    #[test]
    #[ignore = "requires EQ_PROBE_INSTALL, a user-owned client installation"]
    fn inspect_movement_clips() {
        let install = std::env::var("EQ_PROBE_INSTALL").unwrap();
        let install = std::path::Path::new(&install);
        let zone = std::env::var("EQ_PROBE_ZONE").unwrap_or_else(|_| "qeytoqrg".into());
        let archive = install.join(format!("{zone}_chr.s3d"));
        let mut models: Vec<String> = super::inspect_archive(&archive)
            .unwrap()
            .into_iter()
            .filter_map(|character| character.name.split('_').next().map(str::to_owned))
            .collect();
        models.sort();
        models.dedup();
        let donors = super::CharacterArchives::default();
        for model in models {
            match super::load_installed_character(install, &zone, &model, &donors) {
                Ok(asset) => {
                    let codes = asset.animation_codes();
                    let clips: Vec<String> = ["L01", "L02", "L06", "L08"]
                        .into_iter()
                        .filter(|clip| codes.contains(clip))
                        .map(|clip| {
                            format!(
                                "{clip} {}",
                                if asset.clip_moves_body(clip) {
                                    "body"
                                } else {
                                    "root only"
                                }
                            )
                        })
                        .collect();
                    println!("{model}: {}", clips.join(", "));
                }
                Err(error) => println!("{model}: not loaded ({error})"),
            }
        }
    }

    /// Writes an archive of one material into a scratch folder of its own.
    fn scratch(label: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        use crate::test_world::{OLD_FORMAT, WorldFile, material, write_archive};
        let folder =
            std::env::temp_dir().join(format!("eq-characters-{label}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut world = WorldFile::new(OLD_FORMAT);
        let name = world.name("HUMCH0001_MDF");
        world.fragment(0x30, material(name, 0x8000_0001));
        write_archive(&folder, "a_chr.s3d", &[("a_chr.wld", world.bytes())]);
        let archive = folder.join("a_chr.s3d");
        (folder, archive)
    }

    #[test]
    fn models_read_side_by_side_share_one_parse_of_an_archive() {
        let (folder, archive) = scratch("shared");
        let archives = super::CharacterArchives::default();
        let worlds: Vec<_> = std::thread::scope(|scope| {
            let readers: Vec<_> = (0..4)
                .map(|_| scope.spawn(|| archives.clone().read(&archive).unwrap()))
                .collect();
            readers
                .into_iter()
                .map(|reader| reader.join().unwrap())
                .collect()
        });
        assert_eq!(archives.held(), 1);
        assert_eq!(worlds[0].materials().count(), 1);
        for world in &worlds {
            assert!(std::sync::Arc::ptr_eq(world, &worlds[0]));
        }
        // Once let go it is read again.
        archives.clear();
        assert_eq!(archives.held(), 0);
        let again = archives.read(&archive).unwrap();
        assert!(!std::sync::Arc::ptr_eq(&again, &worlds[0]));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn an_archive_being_read_or_missing_keeps_no_other_from_being_read() {
        let (folder, archive) = scratch("apart");
        let archives = super::CharacterArchives::default();
        let slow = super::Parsed::default();
        archives
            .archives
            .lock()
            .unwrap()
            .insert("slow_chr.s3d".into(), slow.clone());
        let reading = slow.lock().unwrap();
        let later = folder.join("b_chr.s3d");
        assert!(archives.read(&later).is_err());
        assert!(archives.read(&archive).is_ok());
        drop(reading);
        // The failure was not kept.
        let world = std::fs::read(&archive).unwrap();
        std::fs::write(&later, world).unwrap();
        assert!(matches!(
            archives.read(&later),
            Err(crate::LoadError::MissingWorld(name)) if name == "b_chr.wld"
        ));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
