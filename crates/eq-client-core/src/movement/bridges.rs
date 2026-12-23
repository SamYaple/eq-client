//! Doors that tip down into a floor: raised drawbridges, as a route sees them.
use super::{CollisionMesh, CollisionWorld, Solidity};
use glam::Vec3;
use std::sync::Arc;

/// How far apart two lowered bridges may end and still be walked as one, as
/// the two halves of a drawbridge are.
const MEET: f32 = 1.0;

impl CollisionWorld {
    /// Replaces the drawbridges: each door's id and its collider as it lies
    /// once it has come down, wherever it stands now.
    pub fn set_bridges(&mut self, bridges: Vec<(u8, Arc<CollisionMesh>)>) {
        self.bridges = bridges.into();
    }

    /// The doors that are drawbridges.
    pub fn bridge_ids(&self) -> impl Iterator<Item = u8> {
        self.bridges.iter().map(|(id, _)| *id)
    }

    /// The same world with these doors open: out of the way, and a drawbridge
    /// lying lowered.
    #[must_use]
    pub fn with_doors_open(&self, doors: &[u8]) -> Self {
        let mut opened = self.without_doors(doors);
        if self.bridges.iter().any(|(id, _)| doors.contains(id)) {
            let lowered = self
                .bridges
                .iter()
                .filter(|(id, _)| doors.contains(id))
                .map(|(id, mesh)| (Some(*id), Arc::clone(mesh), Solidity::BOTH));
            opened.obstacles = opened.obstacles.iter().cloned().chain(lowered).collect();
        }
        opened
    }

    /// The doors to open with `door` to pass it: itself, and for a drawbridge
    /// the others of `allowed` that its lowered end meets, and so on.
    pub(super) fn opened_with(&self, door: u8, allowed: &[u8]) -> Vec<u8> {
        let mut met = vec![door];
        let mut next = 0;
        while let Some(at) = met.get(next).and_then(|id| self.lowered(*id)) {
            for (id, mesh) in self.bridges.iter() {
                if !met.contains(id) && allowed.contains(id) && meet(at, bounds(mesh), MEET) {
                    met.push(*id);
                }
            }
            next += 1;
        }
        met
    }

    /// The bounds of a drawbridge once lowered; None for any other door.
    fn lowered(&self, door: u8) -> Option<(Vec3, Vec3)> {
        let (_, mesh) = self.bridges.iter().find(|(id, _)| *id == door)?;
        Some(bounds(mesh))
    }

    /// How far it is over these drawbridges once lowered, from corner to corner.
    pub(super) fn bridge_length(&self, doors: &[u8]) -> f32 {
        doors
            .iter()
            .filter_map(|door| self.lowered(*door))
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
            .map_or(0.0, |(low, high)| (high - low).with_y(0.0).length())
    }

    /// Whether this door is a drawbridge.
    pub(super) fn is_bridge(&self, door: u8) -> bool {
        self.bridges.iter().any(|(id, _)| *id == door)
    }

    /// These doors that come within `margin` of the box spanning `from` and
    /// `to`, as they stand now or as they lie once lowered.
    pub(super) fn doors_between(
        &self,
        doors: &[u8],
        from: Vec3,
        to: Vec3,
        margin: f32,
    ) -> impl Iterator<Item = u8> {
        let within = (from.min(to), from.max(to));
        let standing = self
            .obstacles
            .iter()
            .filter_map(|(id, mesh, _)| Some(((*id)?, mesh)));
        let lowered = self.bridges.iter().map(|(id, mesh)| (*id, mesh));
        standing
            .chain(lowered)
            .filter(move |(id, mesh)| doors.contains(id) && meet(within, bounds(mesh), margin))
            .map(|(id, _)| id)
    }
}

/// A collider's low corner and its high one.
pub(super) fn bounds(mesh: &CollisionMesh) -> (Vec3, Vec3) {
    let bounds = mesh.mesh.local_aabb();
    (
        Vec3::from_array(bounds.mins.into()),
        Vec3::from_array(bounds.maxs.into()),
    )
}

/// Whether two boxes come within `margin` of each other.
fn meet(a: (Vec3, Vec3), b: (Vec3, Vec3), margin: f32) -> bool {
    a.0.cmple(b.1 + margin).all() && a.1.cmpge(b.0 - margin).all()
}
