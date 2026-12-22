//! The faces a walking body meets: those it comes at from the front. The
//! Titanium program's wall sweep skips a face whose normal points along the
//! move, and one the body's middle is behind already (`EQGraphicsDX9.dll`
//! 0x10192400, 0x1019d160), whatever its material. So a wall with one side
//! stops a body from that side alone.
use parry3d::{
    math::{Pose, Vector},
    partitioning::Bvh,
    query::details::NormalConstraints,
    shape::{CompositeShape, Shape, TriMesh},
};
use std::cmp::Ordering;

/// `mesh` as a body whose middle is at `from` meets it on its way along
/// `along`, both in the mesh's own frame.
pub(super) struct Facing<'a> {
    pub mesh: &'a TriMesh,
    pub from: Vector,
    pub along: Vector,
}

impl CompositeShape for Facing<'_> {
    fn map_part_at(
        &self,
        index: u32,
        f: &mut dyn FnMut(Option<&Pose>, &dyn Shape, Option<&dyn NormalConstraints>),
    ) {
        let face = self.mesh.triangle(index);
        let normal = face.scaled_normal();
        let met = match normal.dot(self.along).partial_cmp(&0.0) {
            // Into its front, from before it.
            Some(Ordering::Less) => normal.dot(self.from - face.a) > 0.0,
            // Along it: its edges are met from either side.
            Some(Ordering::Equal) => true,
            _ => false,
        };
        if met {
            f(None, &face, None);
        }
    }

    fn bvh(&self) -> &Bvh {
        self.mesh.bvh()
    }
}
