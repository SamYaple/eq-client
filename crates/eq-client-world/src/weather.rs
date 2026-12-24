//! What weather falls on: the zone's drawn faces, built with its collision.
use bevy::prelude::*;
use eq_client_assets::{ZoneAsset, ZonePrimitive};
use eq_client_core::movement::CollisionWorld;

/// What a drop's fall meets: the zone's drawn faces and its placed objects',
/// whichever way they face and solid or not. The original's line test reads
/// the zone mesh and every actor not built on a skeleton, keeps faces it
/// treats as passable and skips those it treats as invisible, and has no
/// facing test (`EQGraphicsDX9.dll` 0x1006dc8f..0x1006dc9f, 0x1018c510,
/// 0x1006db40). So rain stops on awnings and tree tops, unlike a walker.
/// Doors are left out (labelled departure `rain-through-doors`: they
/// move, and few roof anything), and every placed object counts, skeletal or not.
#[derive(Default, Resource)]
pub struct Cover(
    /// The faces, as one world to cast drops down through; None for no zone.
    pub Option<CollisionWorld>,
);

impl Cover {
    /// Built with the zone's collision, off the render thread.
    #[must_use]
    pub fn of(zone: &ZoneAsset) -> Self {
        Self(CollisionWorld::new(Self::triangles(zone)).ok())
    }

    pub(crate) fn triangles(zone: &ZoneAsset) -> Vec<[[f32; 3]; 3]> {
        let mut triangles = drawn_triangles(&zone.primitives, Mat4::IDENTITY);
        for object in &zone.objects {
            if let Some(model) = zone.models.get(object.model) {
                let transform = crate::scene_collision::object_transform(object).to_matrix();
                triangles.extend(drawn_triangles(&model.primitives, transform));
            }
        }
        triangles
    }
}

/// The faces of `primitives` placed by `transform`, leaving out any face
/// that names a missing corner.
#[must_use]
pub fn drawn_triangles(primitives: &[ZonePrimitive], transform: Mat4) -> Vec<[[f32; 3]; 3]> {
    primitives
        .iter()
        .flat_map(|primitive| {
            primitive
                .indices
                .as_chunks::<3>()
                .0
                .iter()
                .filter_map(|indices| {
                    let corner = |index: u32| {
                        let point = Vec3::from_array(*primitive.positions.get(index as usize)?);
                        Some(transform.transform_point3(point).to_array())
                    };
                    Some([
                        corner(indices[0])?,
                        corner(indices[1])?,
                        corner(indices[2])?,
                    ])
                })
        })
        .collect()
}
