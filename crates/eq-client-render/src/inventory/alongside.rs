//! The inventory window beside the windows a player moves items through. The
//! original opens it with the merchant, the bank, a trade, a give and a
//! corpse, and closes it again with them unless the player had it open.
use super::InventoryState;
use crate::online::OnlineState;
use crate::windows::{Shown, WindowId};
use bevy::prelude::*;
use eq_client_core::world::ClientWorld;

/// Whether one of the windows the inventory opens with is open.
fn accompanies(world: &ClientWorld, state: &InventoryState, shown: &Shown) -> bool {
    world.merchant().is_some()
        || world.loot().is_some_and(|loot| loot.granted)
        || world.exchange().is_some_and(|exchange| exchange.open)
        || shown.is_open(WindowId::Bank) && state.bank_open(world)
}

/// Opens the inventory with the first of those windows, and closes it with
/// the last if it was closed before. Between the two it is the player's to
/// close and open. The window stays where it was last placed.
pub(crate) fn follow(
    online: Res<OnlineState>,
    state: Res<InventoryState>,
    mut shown: ResMut<Shown>,
    // Whether it was closed as the first opened; None while none is open.
    mut was_closed: Local<Option<bool>>,
) {
    let accompanies = accompanies(online.world(), &state, &shown);
    if accompanies == was_closed.is_some() {
        return;
    }
    if accompanies {
        let closed = !shown.is_open(WindowId::Inventory);
        if closed {
            shown.open(WindowId::Inventory);
        }
        *was_closed = Some(closed);
    } else if was_closed.take() == Some(true) {
        shown.close(WindowId::Inventory);
    }
}
