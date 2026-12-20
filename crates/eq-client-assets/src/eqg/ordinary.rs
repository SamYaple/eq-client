//! Bounded ordinary EQG zone geometry and regions; no skeletal or external actors.
mod validate;

use std::collections::BTreeMap;
use std::fs::File;
use std::path::Path;

use glam::Vec3;
use libeq::pfs::PfsReader;
use libeq_eqg::{mesh::MeshKind, zone};

use super::{Failure, Staged, lights, mesh, placement_rotation, regions, render, unreadable};
use crate::{
    LoadError, ObjectMaterial, TerrainMaterial, Textures, ZoneAsset, ZoneModel, ZoneObject,
    ZoneTexture,
};

#[derive(Clone, Copy)]
enum Definition {
    Root,
    Model(usize),
}

struct Read<'a> {
    name: &'a str,
    archive: PfsReader<File>,
    mode: Textures,
    asset: ZoneAsset,
    definitions: BTreeMap<String, Definition>,
    bounds: Vec<(Vec3, Vec3)>,
    textures: Vec<ZoneTexture>,
    texture_indices: crate::TextureIndex,
    roots: usize,
}

pub(super) fn read(
    directory: &Path,
    name: &str,
    mode: Textures,
    packs: &crate::GraphicsPacks,
) -> Result<ZoneAsset, LoadError> {
    let path = crate::archives::eqg_path(directory, name);
    let file = File::open(&path).map_err(|source| LoadError::OpenArchive { path, source })?;
    let mut archive = PfsReader::open(file)?;
    let files = validate::files(&mut archive, name)?;
    let descriptor_name = format!("{name}.zon");
    let bytes = archive
        .get(&descriptor_name)?
        .ok_or(LoadError::MissingWorld(descriptor_name))?;
    let descriptor = zone::parse(&bytes).map_err(|error| unreadable(name, &error))?;
    if descriptor.version != 1 || !descriptor.trailing_data.is_empty() {
        return Err(unreadable(
            name,
            &"an ordinary EQG zone requires complete EQGZ1 records",
        ));
    }
    let mut read = Read::new(
        name,
        archive,
        &descriptor,
        mode,
        directory,
        packs.index(&crate::archives::eqg_name(name))?,
    )?;
    let mut slots = Vec::new();
    for offset in &descriptor.models {
        let offset = offset.ok_or_else(|| unreadable(name, &"undefined mandatory model slot"))?;
        let file = validate::mesh_name(
            descriptor
                .string(offset)
                .map_err(|error| unreadable(name, &error))?,
            name,
        )?;
        if read.definitions.contains_key(&file) {
            return Err(unreadable(name, &"duplicate descriptor model definition"));
        }
        slots.push(read.definition(&file)?);
    }
    if read.roots != 1 {
        return Err(unreadable(
            name,
            &"an ordinary EQG zone requires one raw terrain root",
        ));
    }
    // Extra actor definitions are discoverable (for example for doors), never
    // invented static placements. Preserve descriptor order before this sorted
    // catalog so its model ordinal mapping cannot be shifted by extra files.
    for file in files {
        if has_extension(&file, "mod") && !read.definitions.contains_key(&file) {
            read.definition(&file)?;
        } else if has_extension(&file, "ter") && !read.definitions.contains_key(&file) {
            return Err(unreadable(
                name,
                &"unreferenced terrain root is unsupported",
            ));
        }
    }
    for placement in &descriptor.placements {
        let definition = placement
            .model_index
            .and_then(|index| slots.get(usize::try_from(index).ok()?))
            .ok_or_else(|| unreadable(name, &"undefined placement model"))?;
        validate::placement(placement, name)?;
        if let Definition::Model(model) = *definition {
            let object = ZoneObject {
                model,
                translation: render(placement.position),
                rotation: placement_rotation(1, placement.rotation),
                scale: [placement.scale; 3],
                light: None,
            };
            validate::placed_bounds(&object, read.bounds[model], name)?;
            read.asset.objects.push(object);
        }
        // EQGT is a raw world root, not an unplaced or missing actor.
    }
    read.asset.textures = read.textures;
    Ok(read.asset)
}

impl<'a> Read<'a> {
    fn new(
        name: &'a str,
        archive: PfsReader<File>,
        descriptor: &zone::Zone<'_>,
        mode: Textures,
        directory: &Path,
        texture_indices: crate::TextureIndex,
    ) -> Result<Self, LoadError> {
        let regions = regions::from_descriptor(descriptor, name)?;
        // All modes validate supported mandatory descriptor forms. Only the scene
        // retains lamps/day light; neither solids nor regions decode any image.
        let lamps = lights::from_descriptor(descriptor, name)?;
        let asset = ZoneAsset {
            regions,
            short_name: name.to_owned(),
            primitives: Vec::new(),
            terrain_materials: Vec::new(),
            point_lights: if mode == Textures::Realize {
                lamps
            } else {
                Vec::new()
            },
            day_ambient: (mode == Textures::Realize)
                .then(|| crate::lighting::day_ambient(directory))
                .flatten(),
            textures: Vec::new(),
            models: Vec::new(),
            objects: Vec::new(),
            objects_unplaced: 0,
            object_skins_skipped: 0,
            object_lights_skipped: 0,
            collision: Vec::new(),
        };
        Ok(Self {
            name,
            archive,
            mode,
            asset,
            definitions: BTreeMap::new(),
            bounds: Vec::new(),
            textures: Vec::new(),
            texture_indices,
            roots: 0,
        })
    }

    fn definition(&mut self, file: &str) -> Result<Definition, LoadError> {
        let bytes = self
            .archive
            .get(file)?
            .ok_or_else(|| unreadable(self.name, &format!("missing mandatory model {file}")))?;
        let mesh = mesh::parse(&bytes)
            .map_err(|error| unreadable(self.name, &format!("{file}: {error}")))?;
        let bounds = validate::mesh(&mesh, self.name)?;
        let staged = Staged::zone_read(
            &mesh,
            self.mode,
            &mut self.archive,
            &mut self.textures,
            &mut self.texture_indices,
        )
        .map_err(|error| match error {
            Failure::Load(error) => error,
            Failure::Mesh(error) => unreadable(self.name, &error),
        })?;
        let definition = match mesh.kind {
            MeshKind::Terrain => {
                if !has_extension(file, "ter") {
                    return Err(unreadable(
                        self.name,
                        &"terrain definition has a non-terrain name",
                    ));
                }
                self.roots += 1;
                self.asset
                    .terrain_materials
                    .extend(staged.primitives.iter().map(|_| TerrainMaterial {
                        double_sided: false,
                        animation: None,
                    }));
                self.asset.primitives.extend(staged.primitives);
                self.asset.collision.extend(staged.collision);
                Definition::Root
            }
            MeshKind::Model => {
                let stem = file.strip_suffix(".mod").ok_or_else(|| {
                    unreadable(self.name, &"model definition has a non-model name")
                })?;
                let key = crate::model_key(stem);
                if self.asset.models.iter().any(|model| model.name == key) {
                    return Err(unreadable(self.name, &"ambiguous actor model identity"));
                }
                let index = self.asset.models.len();
                self.bounds.push(bounds);
                self.asset.models.push(ZoneModel {
                    name: key,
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
                    vertex_count: None,
                    radius: None,
                });
                Definition::Model(index)
            }
        };
        self.definitions.insert(file.to_owned(), definition);
        Ok(definition)
    }
}

fn has_extension(file: &str, extension: &str) -> bool {
    file.rsplit_once('.')
        .is_some_and(|(_, actual)| actual.eq_ignore_ascii_case(extension))
}
