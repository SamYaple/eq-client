//! A small shape of each kind of surface a zone and its people are drawn
//! with, for the login screen to hide.
//!
//! The graphics driver makes a kind of surface's program the first time one is
//! drawn, which can take longer than a frame. Drawn once behind the login
//! screen, each kind is ready when the first zone shows. The surfaces' own
//! systems dress the shapes by the player's settings, as they do a zone's.
use crate::{
    blended_ground::BlendedGround, character, gpu_assets, scene::SceneEntity, water::WaterSurface,
};
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::NoFrustumCulling,
    mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes},
    prelude::*,
    render::render_resource::Face,
};
use eq_client_assets::{
    BlendOpacity, MaterialMode, ZonePrimitive, characters::SkinBind, regions::Liquid,
};

const CORNERS: [[f32; 3]; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
const NORMALS: [[f32; 3]; 3] = [[0.0, 0.0, 1.0]; 3];

/// Each way a zone's material combines with what is behind it.
const MODES: [MaterialMode; 4] = [
    MaterialMode::Opaque,
    MaterialMode::Masked,
    MaterialMode::Blended(BlendOpacity::Half),
    MaterialMode::Additive,
];

/// A triangle with what a zone's meshes hold.
fn triangle() -> Mesh {
    gpu_assets::create_mesh(
        ZonePrimitive {
            positions: CORNERS.to_vec(),
            normals: NORMALS.to_vec(),
            texture_coordinates: vec![[0.0; 2]; 3],
            indices: vec![0, 1, 2],
            texture: None,
            material_mode: MaterialMode::Opaque,
            light: Vec::new(),
        },
        RenderAssetUsages::default(),
    )
}

/// Spawns the shapes. Like any scene, they go when a zone is entered.
pub fn spawn(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    bindposes: &mut Assets<SkinnedMeshInverseBindposes>,
) {
    let lit = triangle().with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0_f32; 4]; 3]);
    let ground = lit
        .clone()
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, vec![[0.5_f32; 2]; 3]);
    let (lit, ground) = (meshes.add(lit), meshes.add(ground));
    // Drawn wherever the camera looks.
    let shape = |mesh: &Handle<Mesh>, material: &Handle<StandardMaterial>| {
        (
            SceneEntity,
            NoFrustumCulling,
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
        )
    };
    let one_sided = |mode, materials: &mut Assets<StandardMaterial>| {
        let material = gpu_assets::create_material(mode, None, materials, true);
        if let Some(mut value) = materials.get_mut(&material) {
            value.double_sided = false;
            value.cull_mode = Some(Face::Back);
        }
        material
    };
    for mode in MODES {
        let both = gpu_assets::create_material(mode, None, materials, true);
        commands.spawn(shape(&lit, &both));
        commands.spawn(shape(&lit, &one_sided(mode, materials)));
    }
    let plain = one_sided(MaterialMode::Opaque, materials);
    commands.spawn((
        shape(&ground, &plain),
        BlendedGround::new(Handle::default(), Handle::default(), 1.0),
    ));
    for liquid in [Liquid::Water, Liquid::Lava] {
        commands.spawn((
            shape(&lit, &plain),
            WaterSurface::new(liquid, vec![Handle::default()], None),
        ));
    }
    let mut body = triangle();
    let skin = SkinBind {
        positions: &CORNERS,
        normals: &NORMALS,
        bones: &[0; 3],
        influences: None,
    };
    if character::bind(&mut body, skin).is_some() {
        let body = meshes.add(body);
        let bone = commands.spawn((SceneEntity, Transform::default())).id();
        let skeleton = SkinnedMesh {
            inverse_bindposes: bindposes
                .add(SkinnedMeshInverseBindposes::from(vec![Mat4::IDENTITY])),
            joints: vec![bone],
        };
        for mode in [MaterialMode::Opaque, MaterialMode::Masked] {
            let material = gpu_assets::create_material(mode, None, materials, true);
            if let Some(mut value) = materials.get_mut(&material) {
                crate::actor_light::takes_light(&mut value);
            }
            commands.spawn((shape(&body, &material), skeleton.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::world::CommandQueue;

    #[test]
    fn each_kind_of_surface_has_a_shape_drawn_wherever_the_camera_looks() {
        let mut world = World::new();
        let (mut meshes, mut materials, mut bindposes) = <(
            Assets<Mesh>,
            Assets<StandardMaterial>,
            Assets<SkinnedMeshInverseBindposes>,
        )>::default();
        let mut queue = CommandQueue::default();
        spawn(
            &mut Commands::new(&mut queue, &world),
            &mut meshes,
            &mut materials,
            &mut bindposes,
        );
        queue.apply(&mut world);
        let mut shapes =
            world.query_filtered::<&MeshMaterial3d<StandardMaterial>, With<NoFrustumCulling>>();
        let mut drawn: Vec<_> = shapes
            .iter(&world)
            .map(|material| materials.get(&material.0).unwrap().alpha_mode)
            .collect();
        assert_eq!(drawn.len(), 13);
        drawn.dedup();
        for mode in [
            AlphaMode::Opaque,
            AlphaMode::Mask(0.5),
            AlphaMode::Blend,
            AlphaMode::Add,
        ] {
            assert!(drawn.contains(&mode), "{mode:?}");
        }
        // The shapes and the character's bone go with the scene.
        let mut scene = world.query_filtered::<Entity, With<SceneEntity>>();
        assert_eq!(scene.iter(&world).count(), 14);
    }
}
