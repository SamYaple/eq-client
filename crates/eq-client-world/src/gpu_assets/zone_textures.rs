//! Static scene texture bindings. The source image identifies a slot within
//! one load. The material supplies both the archive role and the masking rule.
use super::{BuiltTextures, ObjectAnimation, TerrainAnimation, TerrainDraw, TextureImages};
use crate::{
    blended_ground::{self, BlendedGround},
    rich_light,
    scene::SceneEntity,
    staged::Store,
    water::WaterSurface,
};
use bevy::prelude::*;
use eq_client_assets::{
    MaterialMode, ZoneAsset,
    graphics_packs::{TextureRemap, ZoneTextureLayout},
};
use std::collections::HashMap;

type MaterialId = AssetId<StandardMaterial>;

#[derive(Clone, Copy)]
enum Draw {
    Terrain(MaterialMode),
    Object(MaterialMode),
}

struct Sources {
    layout: ZoneTextureLayout,
    slots: HashMap<AssetId<Image>, usize>,
}

impl Sources {
    fn new(layout: ZoneTextureLayout, textures: &[TextureImages]) -> Self {
        let mut slots = HashMap::new();
        for (index, pair) in textures.iter().enumerate() {
            slots.insert(pair.opaque.id(), index);
            slots.insert(pair.masked.id(), index);
        }
        Self { layout, slots }
    }
}

/// Texture references for the lifetime of one static scene. No handles here
/// keep a former scene's images or materials alive.
#[derive(Component)]
pub struct ZoneTextures {
    sources: Sources,
    draws: HashMap<MaterialId, Draw>,
}

impl ZoneTextures {
    /// Take the zone's textures for upload, retaining only the source layout.
    pub fn upload(
        zone: &mut ZoneAsset,
        images: &mut impl Store<Image>,
    ) -> (Self, Vec<TextureImages>) {
        let ZoneGraphics { layout, textures } = ZoneGraphics::take(zone);
        let textures = textures.store(images);
        (
            Self {
                sources: Sources::new(layout, &textures),
                draws: HashMap::new(),
            },
            textures,
        )
    }

    /// Record all materials in a merged draw, including each animation frame.
    pub fn terrain(&mut self, draw: &TerrainDraw, mode: MaterialMode) {
        let role = Draw::Terrain(mode);
        self.draws.insert(draw.material.id(), role);
        if let Some(animation) = &draw.animation {
            for material in &animation.materials {
                self.draws.insert(material.id(), role);
            }
        }
    }

    /// Model materials are also used by door models and batches.
    pub fn object(&mut self, material: &Handle<StandardMaterial>, mode: MaterialMode) {
        self.draws.insert(material.id(), Draw::Object(mode));
    }

    /// A reflected placement has its own culling but the same source.
    pub fn mirrored(&mut self, mirrored: &HashMap<MaterialId, Handle<StandardMaterial>>) {
        for (plain, reflected) in mirrored {
            if let Some(&role) = self.draws.get(plain) {
                self.draws.insert(reflected.id(), role);
            }
        }
    }

    /// Replace only the current static scene's textures before lighting and
    /// water presentation. The caller owns request ordering. A departed scene,
    /// incompatible layout or missing binding leaves every draw unchanged.
    pub fn replace(world: &mut World, scene: Entity, fresh: ZoneGraphics) -> bool {
        let Some(current) = world.get::<Self>(scene) else {
            return false;
        };
        let ZoneGraphics { layout, textures } = fresh;
        let Some(remap) = current.sources.layout.remap(&layout) else {
            return false;
        };
        let Some(mut images) = world.get_resource_mut::<Assets<Image>>() else {
            return false;
        };
        let textures = textures.store(&mut *images);
        let Some(change) = Change::prepare(world, scene, &remap, &textures) else {
            return false;
        };
        change.apply(world, scene, Sources::new(layout, &textures));
        true
    }
}

/// A zone's textures built into images, and which of its draws use them.
pub struct ZoneGraphics {
    layout: ZoneTextureLayout,
    textures: BuiltTextures,
}

impl ZoneGraphics {
    /// Builds the zone's textures, leaving it without them.
    fn take(zone: &mut ZoneAsset) -> Self {
        Self {
            layout: ZoneTextureLayout::capture(zone),
            textures: build(zone),
        }
    }
}

impl From<ZoneAsset> for ZoneGraphics {
    fn from(mut zone: ZoneAsset) -> Self {
        Self::take(&mut zone)
    }
}

pub(super) fn build(zone: &mut ZoneAsset) -> BuiltTextures {
    if !zone.prepared_textures.images.is_empty() {
        return super::texture_cache::built(std::mem::take(&mut zone.prepared_textures));
    }
    let terrain = zone.primitives.iter().enumerate().map(|(i, part)| {
        (
            part,
            zone.terrain_materials
                .get(i)
                .and_then(|m| m.animation.as_ref()),
        )
    });
    let objects = zone.models.iter().flat_map(|model| {
        model.primitives.iter().enumerate().map(|(i, part)| {
            (
                part,
                model.materials.get(i).and_then(|m| m.animation.as_ref()),
            )
        })
    });
    let masked = super::masked_texture_use(zone.textures.len(), terrain.chain(objects));
    BuiltTextures::masking(
        std::mem::take(&mut zone.textures),
        "zone texture",
        Some(&masked),
    )
}

#[derive(Default)]
struct Change {
    materials: Vec<(MaterialId, Handle<Image>)>,
    terrain: Vec<(Entity, Vec<Handle<Image>>)>,
    objects: Vec<(Entity, Vec<Handle<Image>>)>,
    water: Vec<(Entity, Vec<Handle<Image>>)>,
    ground: Vec<(Entity, [Handle<Image>; 2])>,
}

impl Change {
    fn prepare(
        world: &mut World,
        scene: Entity,
        remap: &TextureRemap,
        textures: &[TextureImages],
    ) -> Option<Self> {
        let mut terrain = world.query_filtered::<(Entity, &TerrainAnimation), With<SceneEntity>>();
        let mut objects = world.query_filtered::<(Entity, &ObjectAnimation), With<SceneEntity>>();
        let mut water = world.query_filtered::<(Entity, &WaterSurface), With<SceneEntity>>();
        let mut ground = world.query_filtered::<(Entity, &BlendedGround), With<SceneEntity>>();
        let current = world.get::<ZoneTextures>(scene)?;
        let image = |role: Draw, old: &Handle<Image>| {
            let slot = *current.sources.slots.get(&old.id())?;
            let (index, mode) = match role {
                Draw::Terrain(mode) => (remap.terrain(slot)?, mode),
                Draw::Object(mode) => (remap.object(slot)?, mode),
            };
            Some(textures.get(index)?.for_draw(mode))
        };
        let frames = |role, old: &[Handle<Image>]| {
            old.iter()
                .map(|frame| image(role, frame))
                .collect::<Option<Vec<_>>>()
        };
        let mut change = Self::default();
        let materials = world.get_resource::<Assets<StandardMaterial>>()?;
        for (&id, &role) in &current.draws {
            let material = materials.get(id)?;
            if let Some(texture) = &material.base_color_texture {
                change.materials.push((id, image(role, texture)?));
            }
        }
        for (entity, timer) in terrain.iter(world) {
            let role = *current.draws.get(&timer.materials.first()?.id())?;
            change.terrain.push((entity, frames(role, &timer.frames)?));
        }
        for (entity, timer) in objects.iter(world) {
            let role = *current.draws.get(&timer.targets.first()?.id())?;
            change
                .objects
                .push((entity, frames(role, &timer.animation.frames)?));
        }
        for (entity, surface) in water.iter(world) {
            let role = Draw::Terrain(MaterialMode::Opaque);
            change.water.push((entity, frames(role, surface.frames())?));
        }
        for (entity, blend) in ground.iter(world) {
            let role = Draw::Terrain(MaterialMode::Opaque);
            let [second, coverage] = blend.pictures();
            change
                .ground
                .push((entity, [image(role, second)?, image(role, coverage)?]));
        }
        Some(change)
    }

    // No system or deferred command runs between validation and this write.
    fn apply(self, world: &mut World, scene: Entity, sources: Sources) {
        let mut assets = world.resource_mut::<Assets<StandardMaterial>>();
        for (id, image) in self.materials {
            assets
                .get_mut(id)
                .expect("validated material")
                .base_color_texture = Some(image);
        }
        for (id, frames) in self.terrain {
            world
                .get_mut::<TerrainAnimation>(id)
                .expect("validated terrain")
                .frames = frames;
        }
        for (id, frames) in self.objects {
            world
                .get_mut::<ObjectAnimation>(id)
                .expect("validated object")
                .animation
                .frames = frames;
        }
        for (id, frames) in self.water {
            world
                .get_mut::<WaterSurface>(id)
                .expect("validated water")
                .replace_frames(frames);
        }
        for (id, pictures) in self.ground {
            blended_ground::replace_pictures(world, id, pictures);
        }
        world
            .get_mut::<ZoneTextures>(scene)
            .expect("validated scene")
            .sources = sources;
        rich_light::refresh_textures(world);
    }
}
