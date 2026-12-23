//! Refresh actor visuals while preserving their logical roots. Instance
//! count may change during a read. The identity of the prepared source, not
//! the race name or a spawn ID, decides whether its result still applies.
use super::{AnimatedCharacter, Model, PreparedCharacter};
use crate::staged::{Staged, Stages};
use crate::{
    entities::NearbyEntities,
    gpu_assets::{BuiltTextures, ZoneGraphics, ZoneTextures},
};
use bevy::prelude::*;
use eq_client_assets::{LoadError, characters::CharacterAsset, graphics_packs::GraphicsPacks};
use std::{collections::HashMap, sync::Arc};

type Bases = HashMap<AssetId<StandardMaterial>, usize>;

struct Source {
    asset: Arc<CharacterAsset>,
    bases: Bases,
}

fn stages(world: &World) -> Option<Stages> {
    Some(Stages::of(
        world.get_resource()?,
        world.get_resource()?,
        world.get_resource()?,
        world.get_resource()?,
    ))
}

/// Strong references to the distinct models a worker needs to read.
#[derive(Default)]
pub struct CharacterSources(Vec<Source>, Option<Stages>);

impl CharacterSources {
    /// Include hidden parts, the player's reusable model and cached models
    /// even when no instance of one happens to be drawn this frame.
    pub fn capture(world: &mut World) -> Self {
        let mut sources = Self::default();
        for actor in world.query::<&AnimatedCharacter>().iter(world) {
            let bases = sources.bases(&actor.asset);
            for part in &actor.parts {
                bases.insert(part.base.id(), part.index);
            }
        }
        for model in world.query::<&Model>().iter(world) {
            sources.prepared(&model.0);
        }
        if let Some(nearby) = world.get_resource::<NearbyEntities>() {
            for prepared in nearby.models.values().flatten() {
                sources.prepared(prepared);
            }
        }
        sources.1 = stages(world);
        sources
    }

    fn prepared(&mut self, model: &PreparedCharacter) {
        let bases = self.bases(&model.asset);
        for (index, _, material) in &model.primitives {
            bases.insert(material.id(), *index);
        }
    }

    fn bases(&mut self, asset: &Arc<CharacterAsset>) -> &mut Bases {
        let index = self
            .0
            .iter()
            .position(|source| Arc::ptr_eq(&source.asset, asset))
            .unwrap_or_else(|| {
                self.0.push(Source {
                    asset: asset.clone(),
                    bases: Bases::new(),
                });
                self.0.len() - 1
            });
        &mut self.0[index].bases
    }

    /// Read and stage models, their attachments and images off the frame thread.
    ///
    /// # Errors
    /// Returns the first archive or texture error without changing any draw.
    pub fn read(self, packs: &GraphicsPacks) -> Result<CharacterTextures, LoadError> {
        let cache = eq_client_assets::characters::CharacterArchives::default();
        self.load_with(
            |asset| match asset.reload_model(&cache, packs) {
                Ok(next) => Ok(Some(next)),
                Err(error @ LoadError::GraphicsPack(_)) => Err(error),
                Err(_) if asset.pack_only() => Ok(None),
                Err(error) => Err(error),
            },
            CharacterAsset::has_model_overlay,
        )
    }

    fn load_with(
        self,
        mut read: impl FnMut(&CharacterAsset) -> Result<Option<CharacterAsset>, LoadError>,
        rebuild: impl Fn(&CharacterAsset) -> bool,
    ) -> Result<CharacterTextures, LoadError> {
        let mut loaded = Vec::new();
        let mut staged = self.1.map(|names| names.stage());
        for source in self.0 {
            let Some(asset) = read(&source.asset)? else {
                loaded.push(Reread {
                    source: source.asset,
                    update: Change::Unavailable,
                });
                continue;
            };
            let update = if rebuild(&source.asset) || rebuild(&asset) {
                let invalid =
                    || LoadError::ParseWorld("cannot prepare replacement character".into());
                let model = super::prepare(asset, staged.as_mut().ok_or_else(invalid)?)
                    .ok_or_else(invalid)?;
                Change::Model(Box::new(model))
            } else {
                let images = BuiltTextures::of(asset.textures.clone(), "character texture");
                Change::Images(Arc::new(asset), Some(images))
            };
            loaded.push(Reread {
                source: source.asset,
                update,
            });
        }
        Ok(CharacterTextures(loaded, staged))
    }
}

/// One model read again, and its textures built.
struct Reread {
    source: Arc<CharacterAsset>,
    update: Change,
}

enum Change {
    Unavailable,
    Images(Arc<CharacterAsset>, Option<BuiltTextures>),
    Model(Box<PreparedCharacter>),
}

/// A worker result, still bound to the exact sources it read.
pub struct CharacterTextures(Vec<Reread>, Option<Staged>);

impl CharacterTextures {
    fn fresh(&self, old: &Arc<CharacterAsset>) -> Option<&Change> {
        self.0
            .iter()
            .find(|reread| Arc::ptr_eq(&reread.source, old))
            .map(|reread| &reread.update)
    }

    /// Check all character bindings before touching the static scene. The
    /// exclusive update cannot acquire another actor between checks and commit.
    /// The caller checks request order and retires derived gear looks on success.
    pub fn replace_scene(
        self,
        world: &mut World,
        scene: Entity,
        zone: ZoneGraphics,
        packs: &[String],
    ) -> bool {
        let current = CharacterSources::capture(world);
        // Only the nearby resolver knows how to replace a missing model.
        // Never commit a partial scene if a player or preview would lose its rig.
        let missing =
            |asset: &Arc<CharacterAsset>| matches!(self.fresh(asset), Some(Change::Unavailable));
        if world
            .query::<&Model>()
            .iter(world)
            .any(|model| missing(&model.0.asset))
        {
            return false;
        }
        let mut actors = world.query::<(Entity, &AnimatedCharacter)>();
        let nearby = world.get_resource::<NearbyEntities>();
        if actors.iter(world).any(|(root, actor)| {
            missing(&actor.asset)
                && !nearby.is_some_and(|n| n.rendered.values().any(|&e| e == root))
        }) {
            return false;
        }
        let Some(materials) = world.get_resource::<Assets<StandardMaterial>>() else {
            return false;
        };
        for source in &current.0 {
            let Some(fresh) = self.fresh(&source.asset) else {
                return false;
            };
            let Change::Images(fresh, _) = fresh else {
                if current.1.is_none() || source.bases.keys().any(|id| !materials.contains(*id)) {
                    return false;
                }
                continue;
            };
            for (&material, &index) in &source.bases {
                let Some(part) = fresh.primitives.get(index) else {
                    return false;
                };
                if !materials.contains(material)
                    || part
                        .texture
                        .is_some_and(|slot| slot >= fresh.textures.len())
                {
                    return false;
                }
            }
        }
        if !ZoneTextures::replace(world, scene, zone) {
            return false;
        }
        self.apply(world, current, packs);
        true
    }

    fn apply(mut self, world: &mut World, current: CharacterSources, packs: &[String]) {
        if let Some(stage) = self.1.take() {
            stage.images.install(&mut world.resource_mut());
            stage.meshes.install(&mut world.resource_mut());
            stage.materials.install(&mut world.resource_mut());
            stage.bindposes.install(&mut world.resource_mut());
        }
        for source in current.0 {
            let reread = self
                .0
                .iter_mut()
                .find(|reread| Arc::ptr_eq(&reread.source, &source.asset))
                .expect("validated source");
            // The current sources name each model once.
            let Change::Images(fresh, images) = &mut reread.update else {
                continue;
            };
            let images = images
                .take()
                .expect("one source per model")
                .store(&mut *world.resource_mut::<Assets<Image>>());
            let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
            for (id, index) in source.bases {
                let part = &fresh.primitives[index];
                let mut material = materials.get_mut(id).expect("validated base");
                material.base_color_texture = part
                    .texture
                    .map(|slot| images[slot].for_draw(part.material_mode));
            }
        }
        let mut rebuild = Vec::new();
        let mut removed = Vec::new();
        for (root, mut actor) in world
            .query::<(Entity, &mut AnimatedCharacter)>()
            .iter_mut(world)
        {
            match self.fresh(&actor.asset).expect("validated model") {
                Change::Unavailable => removed.push(root),
                Change::Images(fresh, _) => actor.asset = fresh.clone(),
                Change::Model(model) => rebuild.push((
                    root,
                    actor.model,
                    model,
                    (actor.feet, actor.scale),
                    actor.layers.clone(),
                )),
            }
        }
        // Drop only the old visual hierarchy. The movement root, session
        // identity and unrelated children survive even a skeleton change.
        if !rebuild.is_empty() {
            let mut commands = world.commands();
            for (root, old, model, placement, layers) in rebuild {
                commands.entity(old).despawn();
                super::hang(&mut commands, root, model, placement, &layers);
            }
            world.flush();
        }
        let rebind = |model: &mut PreparedCharacter| match self
            .fresh(&model.asset)
            .expect("validated model")
        {
            Change::Unavailable => unreachable!("validated model"),
            Change::Images(fresh, _) => model.asset = fresh.clone(),
            Change::Model(fresh) => *model = (**fresh).clone(),
        };
        for mut model in world.query::<&mut Model>().iter_mut(world) {
            rebind(&mut model.0);
        }
        if let Some(mut nearby) = world.get_resource_mut::<NearbyEntities>() {
            // Let normal spawn reconciliation choose a stand-in or marker.
            nearby.models.retain(|_, entry| {
                if let Some(model) = entry {
                    if matches!(self.fresh(&model.asset), Some(Change::Unavailable)) {
                        return false;
                    }
                    rebind(model);
                }
                true
            });
            nearby.rendered.retain(|_, root| !removed.contains(root));
            nearby.archives = eq_client_assets::characters::CharacterArchives::default();
            if nearby.models.values().any(Option::is_none) {
                nearby.models.retain(|_, model| model.is_some());
                nearby.revisions.clear();
            }
            // A pending read still belongs to the previous pack contents,
            // even if the ordered names are identical.
            nearby.loading.clear();
            packs.clone_into(&mut nearby.graphics_packs);
        }
        for root in removed {
            world.despawn(root);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        character::testing,
        water::tests::{lit_sheet, sheet},
    };
    use eq_client_core::player_models::Generation;

    fn model(world: &mut World) -> PreparedCharacter {
        testing::stores(world);
        let mut asset = CharacterAsset::testing();
        asset.textures = vec![eq_client_assets::ZoneTexture {
            name: "face.bmp".into(),
            width: 1,
            height: 1,
            rgba8: vec![7, 0, 0, 255],
            color_key: None,
            compressed: None,
        }];
        asset.primitives[0].texture = Some(0);
        testing::prepared_from(world, asset)
    }

    fn changed(world: &mut World) -> CharacterTextures {
        let sources = CharacterSources::capture(world);
        assert_eq!(sources.0.len(), 1);
        sources
            .load_with(
                |asset| {
                    let mut next = asset.clone();
                    next.textures[0].rgba8[0] = 33;
                    Ok(Some(next))
                },
                |_| false,
            )
            .unwrap()
    }

    fn pixel(world: &World, material: &Handle<StandardMaterial>) -> u8 {
        let texture = world
            .resource::<Assets<StandardMaterial>>()
            .get(material)
            .unwrap()
            .base_color_texture
            .as_ref()
            .unwrap();
        world
            .resource::<Assets<Image>>()
            .get(texture)
            .unwrap()
            .data
            .as_ref()
            .unwrap()[0]
    }

    #[test]
    fn refreshing_a_rig_replaces_visual_children_and_cached_models_only() {
        let (mut app, scene, _, _) = lit_sheet();
        let world = app.world_mut();
        let prepared = model(world);
        let root = testing::drawn(world, &prepared);
        let old = world.get::<AnimatedCharacter>(root).unwrap().model;
        let extra = world.spawn(ChildOf(root)).id();
        world.entity_mut(root).insert(Model(prepared.clone()));
        let key = ("HUM", Generation::Classic);
        let mut nearby = NearbyEntities::default();
        nearby.models.insert(key, Some(prepared.clone()));
        nearby.models.insert(("ELM", Generation::Classic), None);
        world.insert_resource(nearby);
        let update = CharacterSources::capture(world)
            .load_with(
                |asset| {
                    let mut fresh = asset.clone();
                    fresh.textures[0].rgba8[0] = 92;
                    fresh.primitives[0].positions[0][0] += 1.0;
                    Ok(Some(fresh))
                },
                |_| true,
            )
            .unwrap();
        assert!(update.replace_scene(world, scene, sheet(15).into(), &["new".into()]));
        assert!(world.get_entity(old).is_err());
        assert_eq!(world.get::<ChildOf>(extra).unwrap().parent(), root);
        let drawn = world.get::<AnimatedCharacter>(root).unwrap();
        assert_ne!(old, drawn.model);
        assert_eq!(pixel(world, &drawn.parts[0].base), 92);
        let cached = world.resource::<NearbyEntities>();
        assert!(!cached.models.contains_key(&("ELM", Generation::Classic)));
        assert!(Arc::ptr_eq(
            &drawn.asset,
            &cached.models[&key].as_ref().unwrap().asset
        ));
        assert!(Arc::ptr_eq(
            &drawn.asset,
            &world.get::<Model>(root).unwrap().0.asset
        ));
        assert_ne!(
            prepared.primitives[0].1,
            world.get::<Model>(root).unwrap().0.primitives[0].1
        );
    }

    #[test]
    fn clearing_a_pack_only_model_leaves_nearby_fallback_to_the_spawn_resolver() {
        let (mut app, scene, _, _) = lit_sheet();
        let world = app.world_mut();
        let prepared = model(world);
        let root = testing::drawn(world, &prepared);
        let key = ("ELM", Generation::Classic);
        let mut nearby = NearbyEntities::default();
        nearby.models.insert(key, Some(prepared.clone()));
        nearby.rendered.insert(7, root);
        world.insert_resource(nearby);
        let missing = |world: &mut World| {
            CharacterSources::capture(world)
                .load_with(|_| Ok(None), |_| true)
                .unwrap()
        };
        world.entity_mut(root).insert(Model(prepared));
        assert!(!missing(world).replace_scene(world, scene, sheet(15).into(), &[]));
        assert!(world.get::<AnimatedCharacter>(root).is_some());
        world.entity_mut(root).remove::<Model>();
        assert!(missing(world).replace_scene(world, scene, sheet(15).into(), &[]));
        assert!(world.get_entity(root).is_err());
        let nearby = world.resource::<NearbyEntities>();
        assert!(!nearby.rendered.contains_key(&7));
        assert!(!nearby.models.contains_key(&key));
    }

    #[test]
    fn retained_models_share_fresh_pixels_without_restarting_a_pose() {
        let (mut app, scene, _, _) = lit_sheet();
        let world = app.world_mut();
        let prepared = model(world);
        let own = testing::drawn(world, &prepared);
        world.entity_mut(own).insert(Model(prepared.clone()));
        let mut nearby = NearbyEntities::default();
        let key = ("HUM", Generation::Classic);
        nearby.models.insert(key, Some(prepared.clone()));
        world.insert_resource(nearby);
        let update = changed(world);
        // A new instance of the same loaded model can arrive during the read.
        let other = testing::drawn(world, &prepared);
        world
            .resource_mut::<NearbyEntities>()
            .rendered
            .insert(9, other);
        let mut actor = world.get_mut::<AnimatedCharacter>(other).unwrap();
        actor.elapsed = 1.25;
        let joints = actor.joints.clone();
        let part = actor.parts[0].entity;
        let base = actor.parts[0].base.clone();
        assert_eq!(pixel(world, &base), 7);
        assert!(update.replace_scene(world, scene, sheet(15).into(), &["bright".into()]));
        let actor = world.get::<AnimatedCharacter>(other).unwrap();
        assert_eq!(actor.joints, joints);
        assert_eq!(actor.elapsed.to_bits(), 1.25_f32.to_bits());
        assert_eq!(actor.parts[0].entity, part);
        assert_eq!(actor.parts[0].base, base);
        assert_eq!(pixel(world, &base), 33);
        let nearby = world.resource::<NearbyEntities>();
        assert_eq!(nearby.graphics_packs, ["bright"]);
        assert_eq!(nearby.rendered[&9], other);
        assert!(!Arc::ptr_eq(&actor.asset, &prepared.asset));
        for asset in [
            &world.get::<AnimatedCharacter>(own).unwrap().asset,
            &world.get::<Model>(own).unwrap().0.asset,
            &nearby.models[&key].as_ref().unwrap().asset,
        ] {
            assert!(Arc::ptr_eq(&actor.asset, asset));
            assert_eq!(asset.textures[0].rgba8[0], 33);
        }
    }

    #[test]
    fn a_cached_model_with_no_draws_checks_its_material_and_refreshes_before_first_use() {
        let (mut app, scene, ground, _) = lit_sheet();
        let world = app.world_mut();
        let prepared = model(world);
        let base = prepared.primitives[0].2.clone();
        let key = ("HUM", Generation::Classic);
        let mut nearby = NearbyEntities::default();
        nearby.models.insert(key, Some(prepared));
        nearby.graphics_packs.push("bright".into());
        world.insert_resource(nearby);
        let update = changed(world);
        let material = world
            .resource_mut::<Assets<StandardMaterial>>()
            .remove(&base)
            .unwrap();
        assert!(!update.replace_scene(world, scene, sheet(15).into(), &[]));
        assert!(world.get::<crate::rich_light::Parked>(ground).is_some());
        assert_eq!(
            world.resource::<NearbyEntities>().graphics_packs,
            ["bright"]
        );
        world
            .resource_mut::<Assets<StandardMaterial>>()
            .insert(base.id(), material)
            .unwrap();
        let update = changed(world);
        assert!(update.replace_scene(world, scene, sheet(15).into(), &["bright".into()]));
        let cached = world.resource::<NearbyEntities>().models[&key]
            .clone()
            .unwrap();
        let root = testing::drawn(world, &cached);
        let actor = world.get::<AnimatedCharacter>(root).unwrap();
        assert_eq!(actor.asset.textures[0].rgba8[0], 33);
        assert_eq!(pixel(world, &actor.parts[0].base), 33);
    }

    #[test]
    fn an_unread_model_or_departed_scene_prevents_a_partial_refresh() {
        let (mut app, scene, ground, _) = lit_sheet();
        let world = app.world_mut();
        let prepared = model(world);
        let own = testing::drawn(world, &prepared);
        let base = &prepared.primitives[0].2;
        let update = changed(world);
        let other = model(world);
        let extra = world.spawn(Model(other)).id();
        assert!(!update.replace_scene(world, scene, sheet(15).into(), &[]));
        assert!(world.get::<crate::rich_light::Parked>(ground).is_some());
        world.despawn(extra);
        let update = changed(world);
        world.despawn(scene);
        assert!(!update.replace_scene(world, scene, sheet(15).into(), &[]));
        assert_eq!(pixel(world, base), 7);
        assert!(Arc::ptr_eq(
            &world.get::<AnimatedCharacter>(own).unwrap().asset,
            &prepared.asset
        ));
    }
}
