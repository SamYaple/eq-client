//! Rigid placements of shared solid geometry; moving a placement keeps its BVH.
use super::{CollisionMesh, facing::Facing};
use glam::{Quat, Vec3};
use parry3d::{
    bounding_volume::Aabb,
    math::{Pose, Rotation, Vector},
    query::{
        DefaultQueryDispatcher, Ray, RayCast, ShapeCastHit, ShapeCastOptions, Unsupported,
        cast_shapes,
    },
    shape::{Capsule, CompositeShape, CompositeShapeRef, Shape, TriMesh},
};
use std::sync::Arc;

/// A rigid placement of immutable collision geometry. Scale is part of the
/// shared geometry; translation and rotation do not rebuild its triangles/BVH.
#[derive(Clone)]
pub struct CollisionInstance {
    mesh: Arc<CollisionMesh>,
    pose: Pose,
    pub(super) spawn_kind: Option<eq_network_game::world::SpawnKind>,
}

impl CollisionInstance {
    /// Places already scaled geometry in the Y-up world frame.
    ///
    /// # Errors
    /// Rejects non-finite translation and a non-finite or non-unit rotation.
    pub fn new(
        mesh: Arc<CollisionMesh>,
        translation: Vec3,
        rotation: Quat,
    ) -> Result<Self, String> {
        if !translation.is_finite() || !rotation.is_finite() || !rotation.is_normalized() {
            return Err("collision placement requires finite translation and unit rotation".into());
        }
        Ok(Self {
            mesh,
            spawn_kind: None,
            pose: Pose::from_parts(
                Vector::from_array(translation.to_array()),
                Rotation::from_array(rotation.to_array()),
            ),
        })
    }

    pub(super) fn identity(mesh: Arc<CollisionMesh>) -> Self {
        Self {
            mesh,
            pose: Pose::IDENTITY,
            spawn_kind: None,
        }
    }

    /// Retains the received kind of a spawned carrier independently of its
    /// model or race. Unclassified instances retain their existing solidity.
    #[must_use]
    pub fn with_spawn_kind(mut self, kind: eq_network_game::world::SpawnKind) -> Self {
        self.spawn_kind = Some(kind);
        self
    }

    pub(super) fn same_placement(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.mesh, &other.mesh)
            && self.pose == other.pose
            && self.spawn_kind == other.spawn_kind
    }

    pub(super) fn surface(&self) -> Surface<'_> {
        Surface {
            mesh: &self.mesh.mesh,
            pose: self.pose,
        }
    }
}

/// A query view; callers pass its pose to narrow-phase tests, and traverse
/// its shared BVH in authored coordinates.
#[derive(Clone, Copy)]
pub(super) struct Surface<'a> {
    pub(super) mesh: &'a TriMesh,
    pub(super) pose: Pose,
}

impl<'a> Surface<'a> {
    pub(super) fn identity(mesh: &'a CollisionMesh) -> Self {
        Self {
            mesh: &mesh.mesh,
            pose: Pose::IDENTITY,
        }
    }

    pub(super) fn cast_ray(self, ray: &Ray, reach: f32, solid: bool) -> Option<f32> {
        self.mesh.cast_ray(&self.pose, ray, reach, solid)
    }

    /// A support query skips downward-facing faces, without changing the
    /// geometry used by walls, ceilings or viewing rays (6.651, Titanium
    /// 0x10185790 / 0x10192400). The same rule on Mac is inferred.
    /// A two-sided render material still contributes only its authored front.
    pub(super) fn cast_floor(self, ray: &Ray, reach: f32) -> Option<f32> {
        self.floor_face(ray, reach).map(|(_, distance)| distance)
    }

    /// Height at the stationary X/Z on this already selected supporting face.
    /// Recovering the height by subtracting f32 ray travel from a changing ray
    /// origin can cycle through several values on exactly the same triangle.
    #[allow(clippy::cast_possible_truncation)] // Convert the final height back to scene precision.
    pub(super) fn resting_floor(self, ray: &Ray, reach: f32) -> Option<f32> {
        let (index, _) = self.floor_face(ray, reach)?;
        let face = self.mesh.triangle(index);
        let [a, b, c] = [face.a, face.b, face.c].map(|vertex| {
            Vec3::from_array(self.pose.transform_point(vertex).to_array()).as_dvec3()
        });
        let normal = (b - a).cross(c - a);
        if normal.y == 0. {
            return None;
        }
        let delta_x = f64::from(ray.origin.x) - a.x;
        let delta_z = f64::from(ray.origin.z) - a.z;
        Some((a.y - (delta_x * normal.x + delta_z * normal.z) / normal.y) as f32)
    }

    fn floor_face(self, ray: &Ray, reach: f32) -> Option<(u32, f32)> {
        let local = ray.inverse_transform_by(&self.pose);
        let up = self.pose.rotation.inverse() * Vector::Y;
        self.mesh
            .bvh()
            .cast_ray(&local, reach, |index, best| {
                let face = self.mesh.triangle(index);
                // Test the authored normal before ray casting: returned
                // hit normals can be flipped to face the incoming ray.
                (face.scaled_normal().dot(up) >= 0.0)
                    .then(|| face.cast_local_ray(&local, best, false))
                    .flatten()
            })
            .filter(|(_, time)| *time < reach)
    }

    /// The opposite face test for a ceiling: authored downward-facing faces,
    /// including placed carriers. Returned ray normals can face either way.
    pub(super) fn cast_ceiling(self, ray: &Ray, reach: f32) -> Option<f32> {
        let local = ray.inverse_transform_by(&self.pose);
        let up = self.pose.rotation.inverse() * Vector::Y;
        self.mesh
            .bvh()
            .cast_ray(&local, reach, |index, best| {
                let face = self.mesh.triangle(index);
                (face.scaled_normal().dot(up) <= 0.0)
                    .then(|| face.cast_local_ray(&local, best, false))
                    .flatten()
            })
            .filter(|(_, time)| *time < reach)
            .map(|(_, time)| time)
    }

    /// A descending body must use the floor query's authored face direction.
    /// Search all candidates so a rejected ceiling cannot hide a lower landing.
    pub(super) fn cast_descent(
        self,
        pose: &Pose,
        velocity: Vector,
        capsule: &Capsule,
        options: ShapeCastOptions,
    ) -> Result<Option<ShapeCastHit>, Unsupported> {
        let local_pose = self.pose.inverse() * *pose;
        let local_velocity = self.pose.rotation.inverse() * velocity;
        let start = capsule.compute_aabb(&local_pose);
        let margin = Vector::splat(options.target_distance);
        let bounds = Aabb::new(
            start.mins + local_velocity.min(Vector::ZERO) - margin,
            start.maxs + local_velocity.max(Vector::ZERO) + margin,
        );
        let mut nearest: Option<ShapeCastHit> = None;
        for index in self.mesh.bvh().intersect_aabb(&bounds) {
            let triangle = self.mesh.triangle(index);
            if triangle.scaled_normal().dot(local_velocity) > 0.0 {
                continue;
            }
            if let Some(hit) = cast_shapes(
                pose,
                velocity,
                capsule,
                &self.pose,
                Vector::ZERO,
                &triangle,
                options,
            )? && nearest
                .as_ref()
                .is_none_or(|prior| hit.time_of_impact < prior.time_of_impact)
            {
                nearest = Some(hit);
            }
        }
        Ok(nearest)
    }

    /// The first face `shape` meets from its front.
    pub(super) fn cast_facing(
        self,
        pose: &Pose,
        velocity: Vector,
        shape: &dyn Shape,
        options: ShapeCastOptions,
    ) -> Option<ShapeCastHit> {
        let relative = self.pose.inv_mul(pose);
        let along = self.pose.rotation.inverse() * velocity;
        let facing = Facing {
            mesh: self.mesh,
            from: relative.translation,
            along,
            radius: 0.0,
        };
        CompositeShapeRef(&facing as &dyn CompositeShape)
            .cast_shape(&DefaultQueryDispatcher, &relative, along, shape, options)
            .map(|(_, hit)| hit.swapped())
    }

    pub(super) fn minimum_y(self) -> f32 {
        if self.pose == Pose::IDENTITY {
            return self.mesh.local_aabb().mins.y;
        }
        // Placement diagnosis uses this as an exact search extent, not a
        // broad-phase bound. A rotated AABB can include unoccupied corners.
        self.mesh
            .vertices()
            .iter()
            .map(|point| self.pose.transform_point(*point).y)
            .min_by(f32::total_cmp)
            .unwrap_or(self.pose.translation.y)
    }
}

#[cfg(test)]
mod tests;
