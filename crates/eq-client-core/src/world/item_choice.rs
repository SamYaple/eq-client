//! What the player chose in the inventory, told from anything that later
//! takes its place.
//!
//! The inventory's own revision counts every update, also those that change
//! no item: two seconds after a move the session files it as settled. A
//! choice held to that count would lapse with nothing of it changed, so a
//! choice is held to its own slot.
use super::ClientWorld;
use crate::inventory::{Inventory, InventoryItem, InventorySlot, InventoryUpdate};
use std::collections::{BTreeMap, BTreeSet};

/// One item the player chose, where it was. It stays current while the slot
/// and the bag it may be keep exactly what they held, and never becomes
/// current again after a change, not even for an equal item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemChoice {
    session: Option<u64>,
    slot: InventorySlot,
    touched: u64,
}

impl ItemChoice {
    /// The slot the item was chosen in.
    #[must_use]
    pub const fn slot(self) -> InventorySlot {
        self.slot
    }
}

/// When each slot last changed, by a count that never repeats.
#[derive(Debug, Default)]
pub(super) struct Touches {
    count: u64,
    slots: BTreeMap<InventorySlot, u64>,
    seen: BTreeMap<InventorySlot, InventoryItem>,
}

/// The slots an update speaks of. An equal item put there may still be
/// another one, as the next of two like items waiting for the cursor is.
pub(super) enum Named {
    /// Only what differs changed.
    Nothing,
    Slots(Vec<InventorySlot>),
    Everything,
}

impl Named {
    pub(super) fn by(update: &InventoryUpdate) -> Self {
        match update {
            InventoryUpdate::Settled
            | InventoryUpdate::Invalidated
            | InventoryUpdate::BandageStockPending(_)
            | InventoryUpdate::BandageStockUncertain(_)
            | InventoryUpdate::GroundDropLanded(_)
            | InventoryUpdate::TradeEmptied
            | InventoryUpdate::WorldEmptied
            | InventoryUpdate::WorldDetached
            | InventoryUpdate::Cursor(_) => Self::Nothing,
            InventoryUpdate::Snapshot(_) | InventoryUpdate::LocalReplica(_) => Self::Everything,
            InventoryUpdate::Set(items) => {
                Self::Slots(items.iter().map(|item| item.slot).collect())
            }
            // What waits behind the cursor's item may have moved up.
            InventoryUpdate::Prediction(_)
            | InventoryUpdate::DestroyCursor
            | InventoryUpdate::GroundDropProjected(_)
            | InventoryUpdate::GroundDropUncertain(_) => Self::Slots(vec![InventorySlot::CURSOR]),
            InventoryUpdate::Remove(slot)
            | InventoryUpdate::Used(slot)
            | InventoryUpdate::Unknown(slot)
            | InventoryUpdate::Consume { slot, .. }
            | InventoryUpdate::Deduct { slot, .. } => Self::Slots(vec![*slot]),
        }
    }
}

impl Touches {
    /// Keeps the count over a restart, so that no choice outlives it.
    pub(super) fn restarted(&self) -> Self {
        Self {
            count: self.count,
            ..Self::default()
        }
    }

    pub(super) fn follow(&mut self, now: &Inventory, named: &Named) {
        let items = now.items();
        let mut changed: BTreeSet<InventorySlot> = match named {
            Named::Nothing => BTreeSet::new(),
            Named::Slots(slots) => slots.iter().copied().collect(),
            Named::Everything => items.keys().copied().collect(),
        };
        changed.extend(self.seen.keys().filter(|slot| !items.contains_key(slot)));
        changed.extend(
            items
                .iter()
                .filter(|(slot, item)| self.seen.get(slot) != Some(item))
                .map(|(slot, _)| *slot),
        );
        if changed.is_empty() {
            return;
        }
        self.count = self.count.wrapping_add(1);
        for slot in changed {
            // A bag is no longer what it was once something in it changes.
            for slot in std::iter::once(slot).chain(slot.parent().map(|(bag, _)| bag)) {
                if let Some(item) = items.get(&slot) {
                    self.slots.insert(slot, self.count);
                    if self.seen.get(&slot) != Some(item) {
                        self.seen.insert(slot, item.clone());
                    }
                } else {
                    self.slots.remove(&slot);
                    self.seen.remove(&slot);
                }
            }
        }
    }
}

impl ClientWorld {
    /// The item in a slot as the player's choice; none where the slot is
    /// empty. It says which item was meant, not that it may be used.
    #[must_use]
    pub fn choose_item(&self, slot: InventorySlot) -> Option<ItemChoice> {
        Some(ItemChoice {
            session: self.session_id,
            slot,
            touched: *self.touches.slots.get(&slot)?,
        })
    }

    /// Whether what the player chose is still there, untouched since.
    #[must_use]
    pub fn choice_stands(&self, choice: ItemChoice) -> bool {
        self.choose_item(choice.slot) == Some(choice)
    }

    /// Follows what the player's view of the inventory holds now, after
    /// whatever changed it.
    pub(super) fn follow_slots(&mut self, named: &Named) {
        let now = self
            .inventory_moves
            .projected
            .as_ref()
            .unwrap_or(&self.inventory);
        self.touches.follow(now, named);
    }
}
