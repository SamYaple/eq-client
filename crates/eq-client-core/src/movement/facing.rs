//! The faces a walking body meets: those it comes at from the front. The
//! Titanium program's wall sweep skips a face whose normal points along the
//! move, and one the body's middle is behind already (`EQGraphicsDX9.dll`
//! 0x10192400, 0x1019d160), whatever its material. So a wall with one side
//! stops a body from that side alone.
//!
//! Nor does the body's sphere, on its way straight down or up, meet a face
//! that it goes along and is in already, as one put too close to a wall is:
//! only the rounding of its numbers would tell a hit from a miss there. The
//! program does meet it (0x1019d160) and pushes the body off, unless a ceiling
//! is in the way: then the body hangs. Ours falls (our choice). A body that
//! also moves across is pushed off as the program's is.
use super::sphere_contact::{Contact, contact};
use parry3d::{
    bounding_volume::{Aabb, BoundingVolume},
    math::{Pose, Vector},
    partitioning::{Bvh, BvhLeafCost},
    query::{PointQuery, Ray, RayCast, details::NormalConstraints},
    shape::{CompositeShape, Shape, TriMesh, Triangle},
};
use std::cmp::Ordering;

/// How far off a face's plane a move may point and still go along it, as a
/// share of its length: more than its numbers' rounding, and far less than a
/// body feels.
const ALONG: f32 = 1e-4;

/// `mesh` as a body whose middle is at `from` meets it on its way along
/// `along`, both in the mesh's own frame.
pub(super) struct Facing<'a> {
    pub mesh: &'a TriMesh,
    pub from: Vector,
    pub along: Vector,
    /// The radius about the body's middle within which it is in a face it goes
    /// along, and so doesn't meet it; 0 where it meets every such face.
    pub radius: f32,
}

impl BvhLeafCost for Contact {
    fn cost(&self) -> f32 {
        self.share()
    }
}

impl Facing<'_> {
    /// The first of these faces that a sphere touches on its way, by its index
    /// in the mesh, and how.
    pub(super) fn first_contact(&self, radius: f32, end: f32) -> Option<(u32, Contact)> {
        let way = Ray::new(self.from, self.along);
        self.mesh.bvh().find_best(
            end,
            |node, best| {
                let near = Aabb::new(node.mins(), node.maxs()).loosened(radius);
                near.cast_local_ray(&way, best, true).unwrap_or(f32::MAX)
            },
            |index, _| {
                let face = self.met(index)?;
                let corners = [face.a, face.b, face.c].map(glam::Vec3::as_dvec3);
                contact(
                    corners,
                    self.from.as_dvec3(),
                    self.along.as_dvec3(),
                    f64::from(radius),
                )
            },
        )
    }

    /// Whether the middle of a capsule passes through a face it meets.
    pub(super) fn crosses(&self) -> bool {
        let way = Ray::new(self.from, self.along);
        self.mesh
            .bvh()
            .cast_ray(&way, 1.0, |index, best| {
                self.met(index)?.cast_local_ray(&way, best, false)
            })
            .is_some()
    }

    /// This face, where the body meets it.
    fn met(&self, index: u32) -> Option<Triangle> {
        let face = self.mesh.triangle(index);
        let normal = face.scaled_normal();
        let met = match normal.dot(self.along).partial_cmp(&0.0) {
            // Into its front, from before it.
            Some(Ordering::Less) => normal.dot(self.from - face.a) > 0.0,
            // Along it: its edges are met from either side.
            Some(Ordering::Equal) => true,
            _ => false,
        };
        let goes_along = -normal.dot(self.along) <= ALONG * normal.length() * self.along.length();
        (met && !(goes_along && face.distance_to_local_point(self.from, false) < self.radius))
            .then_some(face)
    }
}

impl CompositeShape for Facing<'_> {
    fn map_part_at(
        &self,
        index: u32,
        f: &mut dyn FnMut(Option<&Pose>, &dyn Shape, Option<&dyn NormalConstraints>),
    ) {
        if let Some(face) = self.met(index) {
            f(None, &face, None);
        }
    }

    fn bvh(&self) -> &Bvh {
        self.mesh.bvh()
    }
}
