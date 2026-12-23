//! Item models from `gequip*.s3d` archives: what EQ draws for an
//! item on the ground, such as `IT63`, the small bag servers show by default.

use crate::Archive;
use std::collections::HashMap;
use std::io;
use std::path::Path;

use crate::{LoadError, StagedPrimitive, ZonePrimitive, ZoneTexture, model_key};

mod actor;
pub use actor::{ActorItems, ActorTiming, ItemEmitter};
pub(crate) use actor::{classic_clip, model_emitters};

/// One item model with its own textures, ready to draw.
#[derive(Clone, Debug)]
pub struct ItemModel {
    /// Model name without `_ACTORDEF`, such as `IT63`.
    pub name: String,
    /// Geometry grouped by material; texture indexes refer to `textures`.
    pub primitives: Vec<ZonePrimitive>,
    /// The textures this model uses.
    pub textures: Vec<ZoneTexture>,
    /// Whether the model is flat like a shield: two sides of similar length
    /// and a much thinner third.
    pub flat: bool,
    /// Authored actor emitters on this model.
    pub actor_emitters: Vec<ItemEmitter>,
    /// Optional weighted geometry and motion, for held equipment.
    pub rig: Option<Box<crate::characters::CharacterAsset>>,
}

/// Whether geometry is flat like a shield: the middle extent is over 60% of
/// the longest and the shortest under 20% of the middle. The installed IT200
/// series of shields all are; a sword or staff, long in one direction only,
/// is not.
fn flat(primitives: &[ZonePrimitive]) -> bool {
    let mut low = [f32::INFINITY; 3];
    let mut high = [f32::NEG_INFINITY; 3];
    for point in primitives.iter().flat_map(|part| &part.positions) {
        for axis in 0..3 {
            low[axis] = low[axis].min(point[axis]);
            high[axis] = high[axis].max(point[axis]);
        }
    }
    let mut extents: [f32; 3] = std::array::from_fn(|axis| high[axis] - low[axis]);
    if !extents.iter().all(|extent| extent.is_finite()) {
        return false;
    }
    extents.sort_by(f32::total_cmp);
    extents[1] > 0.6 * extents[2] && extents[0] < 0.2 * extents[1]
}

struct Entry {
    archive: usize,
    primitives: Vec<StagedPrimitive>,
}

struct ItemArchive {
    installed: bool,
    reader: Archive,
    textures: crate::TextureIndex,
}

/// Item models by name and source priority. Opening reads every model's geometry;
/// textures are decoded only when a model is built.
pub struct ItemModels {
    archives: Vec<ItemArchive>,
    models: HashMap<String, Vec<Entry>>,
}

type ArchiveWarning<'a> = dyn FnMut(&str, &io::Error) + 'a;
type ArchiveModels = (Archive, HashMap<String, Entry>);

fn read_models(path: &Path, stem: &str, index: usize) -> Result<Option<ArchiveModels>, LoadError> {
    let Some(mut archive) = Archive::open_installed(path)? else {
        return Ok(None);
    };
    let world_name = format!("{stem}.wld");
    let bytes = archive
        .get(&world_name)?
        .ok_or_else(|| LoadError::MissingWorld(world_name.clone()))?;
    let world = crate::parse_wld(&bytes, &world_name)?;
    let mut models = HashMap::new();
    for model in world.models() {
        let (Some(name), Some(mesh)) = (model.name(), model.mesh()) else {
            continue;
        };
        let primitives = crate::stage_mesh(&mesh, &[], None)?;
        if !primitives.is_empty() {
            models.entry(model_key(name)).or_insert(Entry {
                archive: index,
                primitives,
            });
        }
    }
    Ok(Some((archive, models)))
}

impl ItemModels {
    /// Opens the installed item archives and reads their static models. Models
    /// with a skeleton instead of a single mesh are left out.
    ///
    /// # Errors
    /// Returns [`LoadError`] when an installed archive or its WLD cannot be read.
    pub fn open(eq_directory: &Path) -> Result<Self, LoadError> {
        Self::open_with_graphics(eq_directory, &[])
    }

    /// Opens classic models and per-archive overlays in increasing priority.
    /// Earlier archive stems still win, including when a pack supplies one.
    /// Reopen after changing the selection or installation.
    ///
    /// # Errors
    /// As for [`Self::open`]. Invalid selections and unreadable overlays fail
    /// here. Image decoding errors are reported by [`Self::model`].
    pub fn open_with_graphics(eq_directory: &Path, ids: &[String]) -> Result<Self, LoadError> {
        let packs =
            crate::GraphicsPacks::open(eq_directory, ids).map_err(LoadError::GraphicsPack)?;
        Self::read_archives(eq_directory, &packs, None)
    }

    /// As [`Self::open_with_graphics`], but report a broken replacement archive
    /// and use installed textures for that archive alone. An individual image
    /// that fails to decode later still belongs to [`Self::model`].
    ///
    /// # Errors
    /// Invalid pack selections and failures in the installed archives are
    /// returned to the caller.
    pub fn open_with_archive_fallback(
        eq_directory: &Path,
        ids: &[String],
        mut report: impl FnMut(&str, &io::Error),
    ) -> Result<Self, LoadError> {
        let packs =
            crate::GraphicsPacks::open(eq_directory, ids).map_err(LoadError::GraphicsPack)?;
        Self::read_archives(eq_directory, &packs, Some(&mut report))
    }

    fn read_archives(
        directory: &Path,
        packs: &crate::GraphicsPacks,
        mut report: Option<&mut ArchiveWarning<'_>>,
    ) -> Result<Self, LoadError> {
        let mut result = Self {
            archives: Vec::new(),
            models: HashMap::new(),
        };
        for stem in crate::archives::ITEMS {
            let path = crate::archives::path(directory, stem);
            let name = crate::archives::s3d_name(stem);
            let sources = match packs.model_sources(&path) {
                Err(LoadError::GraphicsPack(error)) if report.is_some() => {
                    if let Some(warn) = report.as_mut() {
                        warn(&name, &error);
                    }
                    crate::GraphicsPacks::default().model_sources(&path)?
                }
                other => other?,
            };
            for source in sources {
                let installed = source.path == path;
                let loaded = read_models(&source.path, stem, result.archives.len());
                let (reader, entries) = match loaded {
                    Ok(Some(loaded)) => loaded,
                    Ok(None) => continue,
                    Err(error) if !installed => {
                        if let Some(warn) = report.as_mut() {
                            warn(&name, &io::Error::other(error));
                        }
                        continue;
                    }
                    Err(error) => return Err(error),
                };
                let textures = match source.images.index(&name) {
                    Err(LoadError::GraphicsPack(error)) if report.is_some() => {
                        if let Some(warn) = report.as_mut() {
                            warn(&name, &error);
                        }
                        crate::TextureIndex::default()
                    }
                    other => other?,
                };
                for (key, entry) in entries {
                    result.models.entry(key).or_default().push(entry);
                }
                result.archives.push(ItemArchive {
                    installed,
                    reader,
                    textures,
                });
            }
        }
        Ok(result)
    }

    /// Number of models available.
    #[must_use]
    pub fn len(&self) -> usize {
        self.models.len()
    }

    /// Names of the available models, such as `IT63`, in no particular order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.models.keys().map(String::as_str)
    }

    /// Whether no item archive was installed or none held a static model.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.models.is_empty()
    }

    /// Whether a model of this name, such as `IT63_ACTORDEF`, is available.
    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        self.models.contains_key(&model_key(name))
    }

    /// Build a model using the original geometry and textures, keeping the selected readers
    /// for the next request.
    ///
    /// # Errors
    /// The installed texture could not be read or decoded.
    pub fn installed_model(&mut self, name: &str) -> Result<Option<ItemModel>, LoadError> {
        self.build_model(name, true)
    }

    /// Builds a model with its textures; None when no archive has it.
    ///
    /// # Errors
    /// Returns [`LoadError`] when a texture cannot be read or decoded.
    pub fn model(&mut self, name: &str) -> Result<Option<ItemModel>, LoadError> {
        self.build_model(name, false)
    }

    fn build_model(&mut self, name: &str, installed: bool) -> Result<Option<ItemModel>, LoadError> {
        let key = model_key(name);
        let Some(entries) = self.models.get(&key) else {
            return Ok(None);
        };
        for entry in entries {
            let archive = &mut self.archives[entry.archive];
            if installed && !archive.installed {
                continue;
            }
            match realize(archive, entry, &key, installed) {
                Err(error @ LoadError::GraphicsPack(_)) => return Err(error),
                Err(_) if !archive.installed => {}
                result => return result.map(Some),
            }
        }
        Ok(None)
    }
}

fn realize(
    archive: &mut ItemArchive,
    entry: &Entry,
    key: &str,
    installed: bool,
) -> Result<ItemModel, LoadError> {
    let mut textures = Vec::new();
    // Reuse the archive readers, but offsets in one model's texture
    // vector cannot refer to images in the next model.
    let index = if installed {
        &mut crate::TextureIndex::default()
    } else {
        archive.textures.entries.clear();
        &mut archive.textures
    };
    let primitives: Vec<ZonePrimitive> = entry
        .primitives
        .iter()
        .cloned()
        .map(|primitive| primitive.realize(&mut archive.reader, &mut textures, index))
        .collect::<Result<_, _>>()?;
    Ok(ItemModel {
        name: key.to_owned(),
        flat: flat(&primitives),
        primitives,
        textures,
        actor_emitters: Vec::new(),
        rig: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_item_replacement_can_draw_the_original_without_losing_the_next_override() {
        use crate::graphics_packs::tests::{Installation, png};
        let root = Installation::new();
        let path = root.0.join("gequip.s3d");
        let data = crate::test_world::archive(&[("a.bmp", png(1)), ("b.bmp", png(2))]);
        std::fs::write(&path, data).unwrap();
        root.put("hd/gequip.s3d/a.bmp", &png(9));
        root.put("hd/gequip.s3d/b.bmp", b"broken");
        let packs = crate::GraphicsPacks::open(&root.0, &["hd".into()]).unwrap();
        let part = |name: &str| StagedPrimitive {
            positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            normals: Vec::new(),
            indices: vec![0, 1, 2],
            texture: Some(name.to_owned()),
            texture_coordinates: Vec::new(),
            material: None,
            material_reference: None,
            material_mode: crate::MaterialMode::Opaque,
            light: Vec::new(),
        };
        let mut models = ItemModels {
            archives: vec![ItemArchive {
                installed: true,
                reader: Archive::open(&path).unwrap(),
                textures: packs.index("gequip.s3d").unwrap(),
            }],
            models: HashMap::from([
                (
                    "IT63".to_owned(),
                    vec![Entry {
                        archive: 0,
                        primitives: vec![part("a.bmp"), part("b.bmp")],
                    }],
                ),
                (
                    "IT1".to_owned(),
                    vec![Entry {
                        archive: 0,
                        primitives: vec![part("a.bmp")],
                    }],
                ),
            ]),
        };
        assert!(matches!(
            models.model("IT63"),
            Err(LoadError::GraphicsPack(_))
        ));
        let bag = models.installed_model("IT63").unwrap().unwrap();
        assert_eq!(bag.primitives.len(), 2);
        assert_eq!(bag.primitives[0].texture, Some(0));
        assert_eq!(bag.primitives[1].texture, Some(1));
        assert_eq!(bag.textures[0].rgba8[0], 1);
        assert_eq!(bag.textures[1].rgba8[0], 2);
        let other = models.model("IT1").unwrap().unwrap();
        assert_eq!(other.textures[0].rgba8[0], 9);
    }

    #[test]
    fn an_installation_without_item_archives_has_no_models() {
        let mut models = ItemModels::open(Path::new("no such installation")).unwrap();
        assert!(models.is_empty());
        assert!(!models.contains("IT63_ACTORDEF"));
        assert!(models.model("IT63_ACTORDEF").unwrap().is_none());
    }

    #[test]
    #[ignore = "requires EQ_PROBE_INSTALL, a user-owned client installation"]
    fn reads_the_installed_item_models() {
        let install = std::env::var("EQ_PROBE_INSTALL").unwrap();
        let started = std::time::Instant::now();
        let mut models = ItemModels::open(Path::new(&install)).unwrap();
        let opened = started.elapsed();
        let bag = models.model("it63_ACTORDEF").unwrap().expect("IT63");
        let vertices: usize = bag.primitives.iter().map(|part| part.positions.len()).sum();
        let bounds = bag.primitives.iter().flat_map(|part| &part.positions).fold(
            ([f32::MAX; 3], [f32::MIN; 3]),
            |(low, high), p| {
                (
                    std::array::from_fn(|axis| low[axis].min(p[axis])),
                    std::array::from_fn(|axis| high[axis].max(p[axis])),
                )
            },
        );
        println!(
            "{} models opened in {opened:?}; IT63: {} primitives, {vertices} vertices, {} textures, bounds {bounds:?}",
            models.len(),
            bag.primitives.len(),
            bag.textures.len()
        );
        assert!(models.len() > 100);
        // The classic shields are flat; the models seen held in live tests are not.
        let mut names: Vec<String> = models.names().map(str::to_owned).collect();
        names.sort_by_key(|name| name[2..].parse::<u32>().unwrap_or(u32::MAX));
        let flat: Vec<_> = names
            .iter()
            .filter(|name| models.model(name).unwrap().unwrap().flat)
            .cloned()
            .collect();
        println!("flat models ({} of {}): {flat:?}", flat.len(), names.len());
        for shield in ["IT200", "IT201", "IT203", "IT210", "IT220"] {
            assert!(flat.iter().any(|name| name == shield), "{shield}");
        }
        for held in ["IT1", "IT10", "IT48", "IT112", "IT10653"] {
            assert!(!flat.iter().any(|name| name == held), "{held}");
        }
    }

    fn cuboid(size: [f32; 3]) -> ZonePrimitive {
        ZonePrimitive {
            positions: vec![[0.0; 3], size],
            normals: Vec::new(),
            texture_coordinates: Vec::new(),
            indices: Vec::new(),
            texture: None,
            material_mode: crate::MaterialMode::Opaque,
            light: Vec::new(),
        }
    }

    #[test]
    fn only_wide_thin_shapes_count_as_flat() {
        // A kite shield, a sword, a staff, a bag and a broad flat blade.
        assert!(flat(&[cuboid([2.7, 1.9, 0.15])]));
        assert!(!flat(&[cuboid([2.7, 0.6, 0.15])]));
        assert!(!flat(&[cuboid([0.1, 3.6, 0.4])]));
        assert!(!flat(&[cuboid([0.7, 0.8, 0.6])]));
        assert!(!flat(&[]));
    }
}
