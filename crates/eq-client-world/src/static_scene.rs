//! What a zone's entry draws besides its characters: the terrain, the placed
//! objects and the door models, with the light baked over them. Building it
//! takes long enough to stall a frame, so the job that reads the zone builds
//! it ([`crate::staged`]) and the frame thread only spawns it.
use crate::{
    blended_ground::BlendedGround,
    doors,
    gpu_assets::{self, ObjectAnimation, TerrainAnimation, TextureImages, ZoneTextures},
    lighting::{LitMesh, Placed, SceneLights},
    scene::SceneEntity,
    scene_collision::object_transform,
    staged::Store,
    static_batch, water,
    zone_light::Effect,
};
use bevy::{asset::RenderAssetUsages, prelude::*};
use eq_client_assets::{
    MaterialMode, SurfaceLight, TerrainMaterial, ZoneAsset, ZoneModel, ZoneObject, ZonePrimitive,
    regions::Liquid,
};
use std::collections::HashMap;

/// One drawn terrain mesh, its texture animation, the pictures it blends and,
/// for the top of a liquid, what Better Water draws it with.
struct Terrain {
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
    animation: Option<TerrainAnimation>,
    ground: Option<BlendedGround>,
    surface: Option<water::WaterSurface>,
}

/// A zone's drawn scene, built and not yet spawned.
pub struct StaticScene {
    bindings: ZoneTextures,
    lights: SceneLights,
    doors: doors::Models,
    terrain: Vec<Terrain>,
    /// Placed objects: merged ones stand at the origin.
    objects: Vec<(Transform, Handle<Mesh>, Handle<StandardMaterial>)>,
    animations: Vec<ObjectAnimation>,
}

impl StaticScene {
    /// Builds the scene, its assets going into the given stores. With
    /// `terrain_only` it holds no objects and no doors.
    pub fn build(
        mut zone: ZoneAsset,
        terrain_only: bool,
        images: &mut impl Store<Image>,
        meshes: &mut impl Store<Mesh>,
        materials: &mut impl Store<StandardMaterial>,
    ) -> Self {
        let (bindings, textures) = ZoneTextures::upload(&mut zone, images);
        let mut lights =
            SceneLights::new(zone.short_name, zone.point_lights, zone.day_light.as_ref());
        lights.surface_light = zone.surface_light;
        lights.sky = zone.sky_light;
        let mut scene = Self {
            bindings,
            lights,
            doors: doors::Models::default(),
            terrain: Vec::new(),
            objects: Vec::new(),
            animations: Vec::new(),
        };
        // Which drawn terrain is the top of water or lava, for Better Water.
        let solid = water::solid_centroids(&zone.collision);
        let liquids = water::surface_liquids(&zone.primitives, &zone.regions, &solid);
        scene.add_terrain(
            zone.primitives,
            &zone.terrain_materials,
            &liquids,
            &textures,
            (meshes, materials),
        );
        if !terrain_only {
            scene.add_objects(zone.models, &zone.objects, &textures, (meshes, materials));
        }
        scene
    }

    /// Whether the zone is drawn by its baked light, as newer files are.
    fn eqg(&self) -> bool {
        self.lights.surface_light == SurfaceLight::Eqg
    }

    /// A placed model's effect, by where it stands.
    fn model_effect(&self, at: [f32; 3]) -> Effect {
        if self.eqg() {
            Effect::Model(at)
        } else {
            Effect::Region
        }
    }

    fn add_terrain(
        &mut self,
        primitives: Vec<ZonePrimitive>,
        authored: &[TerrainMaterial],
        liquids: &[Option<Liquid>],
        textures: &[TextureImages],
        (meshes, materials): (&mut impl Store<Mesh>, &mut impl Store<StandardMaterial>),
    ) {
        // A water or lava surface merges only with surfaces of its own liquid,
        // which Better Water dresses alike.
        let kinds: Vec<_> = liquids
            .iter()
            .map(|liquid| liquid.map_or(0, water::merge_kind))
            .collect();
        let eqg = self.eqg();
        // Each drawn primitive's light, blend and liquid, in the order the
        // draws come back.
        let sources: Vec<_> = primitives
            .iter()
            .enumerate()
            .filter(|(_, primitive)| gpu_assets::drawn(primitive))
            .map(|(index, primitive)| {
                let surface = liquids[index].map(|liquid| {
                    let (frames, frame_millis) =
                        gpu_assets::opaque_frames(primitive.texture, authored.get(index), textures);
                    water::WaterSurface::new(liquid, frames, frame_millis)
                });
                let material = authored.get(index);
                let ground = material
                    .and_then(|material| material.blend.as_ref())
                    .and_then(|blend| BlendedGround::of(blend, textures));
                let (positions, normals) = (&primitive.positions, &primitive.normals);
                // Its mesh is known once drawn.
                let lit = LitMesh {
                    mesh: Handle::default(),
                    offset: 0,
                    light: baked_light(primitive),
                    placed_at: (normals.len() == positions.len())
                        .then(|| (positions.clone(), normals.clone())),
                    effect: if eqg && ground.is_some() {
                        Effect::Ground
                    } else {
                        Effect::Region
                    },
                    additive: eqg && material.is_some_and(|material| material.glows)
                        || primitive.material_mode == MaterialMode::Additive,
                };
                (lit, primitive.material_mode, ground, surface)
            })
            .collect();
        let draws = gpu_assets::create_merged_terrain(
            primitives,
            authored,
            (&kinds, Some(gpu_assets::TERRAIN_CELL)),
            textures,
            (meshes, materials),
        );
        for (draw, (mut lit, mode, ground, surface)) in draws.into_iter().zip(sources) {
            // Each surface keeps its own light, written into its part of a
            // merged mesh.
            lit.mesh = draw.mesh.clone();
            lit.offset = draw.offset;
            self.lights.meshes.push(lit);
            if !draw.spawn {
                continue;
            }
            self.bindings.terrain(&draw, mode);
            let ground = ground.map(|(ground, shares)| {
                if let Some(mut mesh) = meshes.get_mut(draw.mesh.id()) {
                    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, shares);
                }
                ground
            });
            self.terrain.push(Terrain {
                mesh: draw.mesh,
                material: draw.material,
                animation: draw.animation,
                ground,
                surface,
            });
        }
    }

    fn add_objects(
        &mut self,
        models: Vec<ZoneModel>,
        objects: &[ZoneObject],
        textures: &[TextureImages],
        (meshes, materials): (&mut impl Store<Mesh>, &mut impl Store<StandardMaterial>),
    ) {
        let (sources, primitives): (Vec<_>, Vec<_>) = models
            .into_iter()
            .map(|model| self.add_model(model, textures, (meshes, materials)))
            .unzip();
        let batched = static_batch::batch(&sources, objects, static_batch::CELL);
        for batch in batched.batches {
            let material = primitives[batch.model][batch.primitive].1.clone();
            let geometry = batch.geometry;
            let (light, positions, normals) = (
                geometry.light.clone(),
                geometry.positions.clone(),
                geometry.normals.clone(),
            );
            let mesh = meshes.add(gpu_assets::create_mesh(
                geometry,
                RenderAssetUsages::default(),
            ));
            if normals.len() == positions.len() && light.len() == positions.len() {
                // Each placement of a newer zone takes lights of its own.
                let parts = if self.eqg() {
                    let ends = batch.parts.iter().skip(1).map(|(_, start)| *start);
                    batch
                        .parts
                        .iter()
                        .zip(ends.chain([light.len()]))
                        .map(|(&(object, start), end)| (Some(object), start..end))
                        .collect()
                } else {
                    vec![(None, 0..light.len())]
                };
                for (object, part) in parts {
                    self.lights.meshes.push(LitMesh {
                        offset: part.start,
                        mesh: mesh.clone(),
                        light: light[part.clone()].to_vec(),
                        placed_at: Some((positions[part.clone()].to_vec(), normals[part].to_vec())),
                        effect: object.map_or(Effect::Region, |object| {
                            Effect::Model(objects[object].translation)
                        }),
                        additive: false,
                    });
                }
            } else {
                self.lights.plain.push(mesh.id());
            }
            self.objects.push((Transform::default(), mesh, material));
        }
        let mut mirrored = HashMap::new();
        for (object, primitive) in batched.apart {
            let object = &objects[object];
            let (mut mesh, mut material) = primitives[object.model][primitive].clone();
            let transform = object_transform(object);
            // A placement with a light of its own gets its own mesh, so its
            // colours are its own.
            let model = &sources[object.model];
            let source = &model[primitive];
            if let Some(light) = static_batch::own_lights(object, model)[primitive] {
                mesh = meshes.add(gpu_assets::create_mesh(
                    source.clone(),
                    RenderAssetUsages::default(),
                ));
                self.lights.meshes.push(LitMesh {
                    offset: 0,
                    mesh: mesh.clone(),
                    light: light.to_vec(),
                    placed_at: placed_at(&transform, source),
                    effect: self.model_effect(object.translation),
                    additive: source.material_mode == MaterialMode::Additive,
                });
            }
            if transform.to_matrix().determinant() < 0.0 {
                material = gpu_assets::mirrored_material(&material, materials, &mut mirrored);
            }
            self.objects.push((transform, mesh, material));
        }
        self.bindings.mirrored(&mirrored);
        for animation in &mut self.animations {
            animation.include_mirrored(&mirrored);
        }
    }

    /// Adds one object model, which its doors and placements share: its
    /// drawn geometry, and that geometry's meshes and materials.
    fn add_model(
        &mut self,
        model: ZoneModel,
        textures: &[TextureImages],
        (meshes, materials): (&mut impl Store<Mesh>, &mut impl Store<StandardMaterial>),
    ) -> (Vec<ZonePrimitive>, doors::Primitives) {
        let sources: Vec<_> = model
            .primitives
            .iter()
            .filter(|primitive| gpu_assets::drawn(primitive))
            .cloned()
            .collect();
        let pick = doors::PickMesh::from_model(&model);
        let draws = gpu_assets::create_zone_object_primitives(
            model.primitives,
            &model.materials,
            textures,
            meshes,
            materials,
        );
        self.animations.extend(draws.animations);
        // A model's meshes are shared by its doors and the placements drawn
        // apart without a light of their own: the base pass alone.
        for ((mesh, material), source) in draws.primitives.iter().zip(&sources) {
            self.bindings.object(material, source.material_mode);
            self.lights.meshes.push(LitMesh {
                offset: 0,
                mesh: mesh.clone(),
                light: baked_light(source),
                placed_at: None,
                effect: self.model_effect([0.0; 3]),
                additive: source.material_mode == MaterialMode::Additive,
            });
        }
        let collision = doors::collision(model.collision, model.no_hit_collision);
        self.doors.0.insert(
            doors::model_key(&model.name),
            doors::Model {
                radius: doors::model_radius(model.radius, &collision),
                primitives: draws.primitives.clone(),
                collision,
                pick,
            },
        );
        (sources, draws.primitives)
    }

    /// Spawns the scene, its assets stored by now.
    pub fn spawn(self, commands: &mut Commands) {
        for terrain in self.terrain {
            let mut entity = commands.spawn((
                SceneEntity,
                Mesh3d(terrain.mesh),
                MeshMaterial3d(terrain.material),
            ));
            if let Some(animation) = terrain.animation {
                entity.insert(animation);
            }
            if let Some(ground) = terrain.ground {
                entity.insert(ground);
            }
            if let Some(surface) = terrain.surface {
                entity.insert(surface);
            }
        }
        commands.spawn_batch(
            self.objects
                .into_iter()
                .map(|(transform, mesh, material)| {
                    (
                        SceneEntity,
                        transform,
                        Mesh3d(mesh),
                        MeshMaterial3d(material),
                    )
                })
                .collect::<Vec<_>>(),
        );
        commands.spawn((SceneEntity, self.bindings));
        for animation in self.animations {
            commands.spawn((SceneEntity, animation));
        }
        commands.insert_resource(self.lights);
        commands.insert_resource(self.doors);
    }
}

/// A primitive's own baked light, or none at the full ambient weight.
fn baked_light(primitive: &ZonePrimitive) -> Vec<[u8; 4]> {
    let count = primitive.positions.len();
    if primitive.light.len() == count {
        primitive.light.clone()
    } else {
        vec![static_batch::NO_LIGHT; count]
    }
}

/// Where a placement's vertices stand and face in the world, for a source
/// with a normal per vertex.
fn placed_at(transform: &Transform, source: &ZonePrimitive) -> Option<Placed> {
    if source.normals.len() != source.positions.len() {
        return None;
    }
    let matrix = transform.to_matrix();
    let positions = source
        .positions
        .iter()
        .map(|point| matrix.transform_point3(Vec3::from_array(*point)).to_array())
        .collect();
    let normals = source
        .normals
        .iter()
        .map(|normal| {
            (transform.rotation * Vec3::from_array(*normal))
                .normalize_or_zero()
                .to_array()
        })
        .collect();
    Some((positions, normals))
}
