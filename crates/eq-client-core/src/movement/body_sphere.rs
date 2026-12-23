//! Explicit per-query sphere geometry. A definition's raw field is not this type.
use super::{CollisionWorld, Pose, Surface, Vec3, facing::Facing};
use parry3d::{
    math::Vector,
    query::{
        DefaultQueryDispatcher, PointQueryWithLocation, ShapeCastHit, ShapeCastOptions,
        ShapeCastStatus,
    },
    shape::{CompositeShape, CompositeShapeRef, SharedShape, TrianglePointLocation},
};

/// A validated world-space body sphere on a disposable movement snapshot.
/// The producer must supply the selected model's complete scaled radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodySphere {
    radius: f32,
    origin_height: f32,
    lift: f32,
}
impl BodySphere {
    /// Known positive world radius, origin-to-soles height and origin lift.
    /// Unknown/invalid measurements provide no new shape or movement authority.
    #[must_use]
    pub fn new(radius: f32, origin_height: f32, lift: f32) -> Option<Self> {
        (radius.is_finite()
            && radius > 0.0
            && origin_height.is_finite()
            && origin_height > 0.0
            && lift.is_finite()
            && lift >= 0.0)
            .then_some(Self {
                radius,
                origin_height,
                lift,
            })
    }
    /// The radius used by the actual triangle query, with no added capsule skin.
    #[must_use]
    pub const fn radius(self) -> f32 {
        self.radius
    }
    /// Sphere center height above the actor origin.
    #[must_use]
    pub const fn lift(self) -> f32 {
        self.lift
    }
    /// The first face met, by its index in the mesh, and how.
    pub(super) fn cast(
        self,
        surface: Surface<'_>,
        pose: &Pose,
        velocity: Vector,
        options: ShapeCastOptions,
    ) -> Option<(u32, ShapeCastHit)> {
        let relative = surface.pose.inv_mul(pose);
        let local_velocity = surface.pose.rotation.inverse() * velocity;
        let straight = velocity.x == 0.0 && velocity.z == 0.0;
        let facing = Facing {
            mesh: surface.mesh,
            from: relative.translation,
            along: local_velocity,
            radius: if straight { self.radius } else { 0.0 },
        };
        let (index, hit) = CompositeShapeRef(&facing as &dyn CompositeShape).cast_shape(
            &DefaultQueryDispatcher,
            &relative,
            local_velocity,
            &parry3d::shape::Ball::new(self.radius),
            options,
        )?;
        let mut hit = hit.swapped();
        // Keep the cast's triangle and TOI. GJK's search direction need not be
        // the sphere's geometric normal: on a large planar wall its tiny
        // tangential error would otherwise become actual vertical movement.
        // A sphere that touches at the start is told the same way. Overlaps,
        // uncertain contacts and faces it steps off retain the backend's
        // penetration policy.
        if hit.status == ShapeCastStatus::Converged {
            let triangle = surface.mesh.triangle(index);
            let centre = relative.translation + local_velocity * hit.time_of_impact;
            let (projection, location) =
                triangle.project_local_point_and_get_location(centre, false);
            let offset = centre - projection.point;
            let outward = match location {
                TrianglePointLocation::OnFace(..) => triangle.normal().map(|normal| {
                    if normal.dot(offset) < 0.0 {
                        -normal
                    } else {
                        normal
                    }
                }),
                _ => offset.try_normalize(),
            };
            let leaves = |outward: &Vector| outward.dot(local_velocity) > 0.0;
            if let Some(outward) = outward.filter(|outward| !leaves(outward)) {
                hit.normal1 = relative.rotation.inverse() * -outward;
                hit.normal2 = outward;
                hit.witness1 = hit.normal1 * self.radius;
                hit.witness2 = projection.point;
            }
        }
        Some((index, hit))
    }

    /// Native actor-origin height over its soles, before the sweep lift.
    #[must_use]
    pub const fn origin_height(self) -> f32 {
        self.origin_height
    }
    pub(super) fn placed(self, feet: Vec3) -> (Pose, SharedShape) {
        // eqgame.exe 0x48ade8-0x48ae13; EQGraphicsDX9.dll 0x10036eb0.
        let center = feet + Vec3::Y * (self.origin_height + self.lift);
        (
            Pose::translation(center.x, center.y, center.z),
            SharedShape::ball(self.radius),
        )
    }
}
impl CollisionWorld {
    /// Use an explicitly resolved sphere only for this disposable query view.
    /// None preserves the existing provisional shape `[I]`; it does not supply a
    /// native radius. Carrier, swim and static navigation views remain separate.
    #[must_use]
    pub fn with_body_sphere(mut self, body: Option<BodySphere>) -> Self {
        self.body.set_sphere(body);
        self
    }
    /// The resolved body query on this view, if supplied by its producer.
    #[must_use]
    pub const fn body_sphere(&self) -> Option<BodySphere> {
        self.body.sphere()
    }
    pub(super) fn query_body(&self, feet: Vec3, height: f32) -> (Pose, SharedShape) {
        self.body.sphere().map_or_else(
            || {
                let height = self.body.height_or(height);
                let (pose, capsule) = super::body_from(feet, self.body.base(), height);
                (pose, SharedShape::new(capsule))
            },
            |sphere| sphere.placed(feet),
        )
    }
}
#[cfg(test)]
mod tests;
