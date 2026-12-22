//! Ground the revamped zones blend from two pictures: each vertex says how
//! much of either it takes, and a third picture, stretched over many repeats
//! of the two, shades it ([`eq_client_assets::GroundBlend`]).
//!
//! A standard material has no room for this, so such a surface always wears
//! [`GroundMaterial`]. It shares Rich Lighting's shader (`rich_light.wgsl`),
//! which draws it by the same rule as every other zone surface: the plain
//! look while Rich Lighting is off, and its lights while it is on.
use crate::{
    gpu_assets::TextureImages,
    rich_light::{BaseLight, BaseLightUniform, RichState, Tuning, lit_base},
};
use bevy::{
    mesh::MeshVertexBufferLayoutRef,
    pbr::{
        ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
        MaterialPlugin,
    },
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    },
    shader::ShaderRef,
};
use eq_client_assets::{GroundBlend, MaterialMode};
use std::collections::HashMap;

/// A terrain material wearing the blend.
pub type GroundMaterial = ExtendedMaterial<StandardMaterial, GroundLook>;

/// The blend's own inputs, beside the first picture, which is the plain
/// material's.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct GroundLook {
    #[uniform(50)]
    params: GroundParams,
    #[texture(51)]
    #[sampler(52)]
    second: Handle<Image>,
    #[texture(53)]
    #[sampler(54)]
    coverage: Handle<Image>,
}

/// Mirrors `BaseLight` in `rich_light.wgsl` as it is under `GROUND`.
#[derive(Clone, Copy, Debug, ShaderType, Reflect)]
struct GroundParams {
    #[reflect(ignore)]
    light: BaseLightUniform,
    /// How far the coverage picture's coordinates run against the others' (x).
    scale: Vec4,
}

impl MaterialExtension for GroundLook {
    fn fragment_shader() -> ShaderRef {
        "embedded://eq_client_world/rich_light.wgsl".into()
    }

    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(fragment) = &mut descriptor.fragment {
            fragment.shader_defs.push("GROUND".into());
        }
        Ok(())
    }
}

/// A terrain draw blended from two pictures. Its mesh holds each vertex's
/// shares as its second texture coordinates.
#[derive(Component)]
pub struct BlendedGround {
    /// The second picture and the coverage picture.
    pictures: [Handle<Image>; 2],
    scale: f32,
    /// The plain material, with the first picture, once the blend is worn.
    plain: Option<Handle<StandardMaterial>>,
}

impl BlendedGround {
    /// A zone's blended ground and each of its vertices' shares, for its mesh;
    /// None when the zone has not the pictures.
    #[must_use]
    pub fn of(blend: &GroundBlend, images: &[TextureImages]) -> Option<(Self, Vec<[f32; 2]>)> {
        let image = |index: usize| Some(images.get(index)?.for_draw(MaterialMode::Opaque));
        let (second, coverage) = (image(blend.second)?, image(blend.coverage)?);
        Some((
            Self::new(second, coverage, blend.coverage_scale),
            blend.shares.clone(),
        ))
    }

    /// Ground whose own material shows the first picture.
    #[must_use]
    pub const fn new(second: Handle<Image>, coverage: Handle<Image>, scale: f32) -> Self {
        Self {
            pictures: [second, coverage],
            scale,
            plain: None,
        }
    }

    pub(crate) const fn pictures(&self) -> &[Handle<Image>; 2] {
        &self.pictures
    }
}

/// Gives a ground new pictures of its own, and has it dress again.
pub(crate) fn replace_pictures(world: &mut World, ground: Entity, pictures: [Handle<Image>; 2]) {
    let mut entity = world.entity_mut(ground);
    let Some(mut blend) = entity.get_mut::<BlendedGround>() else {
        return;
    };
    blend.pictures = pictures;
    if let Some(plain) = blend.plain.take() {
        entity
            .insert(MeshMaterial3d(plain))
            .remove::<MeshMaterial3d<GroundMaterial>>();
    }
}

/// Registers the blend's material.
pub fn register(app: &mut App) {
    app.add_plugins(MaterialPlugin::<GroundMaterial>::default());
}

/// Dresses each blended ground, and keeps its light as Rich Lighting has it.
pub fn dress(
    mut commands: Commands,
    state: Res<RichState>,
    tuning: Res<Tuning>,
    mut undressed: Query<(
        Entity,
        &mut BlendedGround,
        &MeshMaterial3d<StandardMaterial>,
    )>,
    standard: Res<Assets<StandardMaterial>>,
    mut materials: ResMut<Assets<GroundMaterial>>,
    mut applied: Local<Option<Vec4>>,
) {
    let limits = state.surface_limits();
    // Only when the zone or the setting changes it, never with the sky.
    if *applied != Some(limits) {
        *applied = Some(limits);
        for (_, material) in materials.iter_mut() {
            material.extension.params.light = BaseLightUniform::from(&BaseLight::plain(limits));
        }
    }
    // Pieces of one ground, dressed together, share a material.
    let mut looks: HashMap<_, Handle<GroundMaterial>> = HashMap::new();
    for (entity, mut ground, material) in &mut undressed {
        let Some(source) = standard.get(&material.0) else {
            continue;
        };
        let [second, coverage] = ground.pictures.clone();
        let key = (
            material.0.id(),
            [second.id(), coverage.id()],
            ground.scale.to_bits(),
        );
        let look = looks.entry(key).or_insert_with(|| {
            materials.add(GroundMaterial {
                base: lit_base(source, &tuning),
                extension: GroundLook {
                    params: GroundParams {
                        light: BaseLightUniform::from(&BaseLight::plain(limits)),
                        scale: Vec4::new(ground.scale, 0.0, 0.0, 0.0),
                    },
                    second,
                    coverage,
                },
            })
        });
        ground.plain = Some(material.0.clone());
        commands
            .entity(entity)
            .insert(MeshMaterial3d(look.clone()))
            .remove::<MeshMaterial3d<StandardMaterial>>();
    }
}

#[cfg(test)]
mod tests;
