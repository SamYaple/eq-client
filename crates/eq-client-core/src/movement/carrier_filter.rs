//! Titanium's walking object filter is distinct from floor and headroom.
use super::{CollisionInstance, CollisionWorld};
use eq_network_game::world::SpawnKind;

#[derive(Clone, Copy)]
pub(super) enum SweepPurpose {
    Body,
    Walking,
    Descending,
    /// Doors alone, lifts and hung platforms with them.
    Doors,
}

impl CollisionWorld {
    pub(super) fn carrier_blocks(
        &self,
        purpose: SweepPurpose,
        instance: &CollisionInstance,
    ) -> bool {
        // [R] eqgame.exe 0x48acef uses 0x42cf6e for walking, also aboard
        // a ship: +0x158 is the boat link, not the +0x160 mount/rider link.
        // Preserve player/unknown/unclassified carriers (separate gap 6.665).
        !(self.titanium_walking_origin.is_some()
            && matches!(purpose, SweepPurpose::Walking | SweepPurpose::Descending)
            && instance.spawn_kind == Some(SpawnKind::Npc))
    }
}
