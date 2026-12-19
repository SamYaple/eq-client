//! A local reservation before publishing a drop to the asynchronous worker.
use super::{ClientCommand, ClientWorld, Outbox, Refusal, SyncSender, TrySendError};
use eq_client_core::exchange::TradeCommand;
use eq_client_core::food::FoodCommand;
use eq_client_core::inventory::{InventoryCommand, InventoryDrop};
use eq_client_core::items::ItemCommand;
use eq_client_core::locks::lock;
use eq_client_core::loot::LootCommand;
use eq_client_core::merchant::MerchantCommand;
use eq_client_core::money::CoinCommand;
use eq_client_core::poisons::PoisonCommand;
use eq_client_core::tradeskills::ContainerCommand;
use eq_client_core::{SpellbookCommand, stamp::Stamped};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub(super) struct Pending {
    next: u64,
    held: Option<(u64, u64)>,
}

impl Pending {
    pub(super) fn in_admission(&self, session: Option<u64>) -> bool {
        self.held
            .is_some_and(|(_, admission)| Some(admission) == session)
    }
}

/// Keeps the local cursor lock until refusal or the matching worker result.
pub(crate) struct DropReceipt {
    pending: Arc<Mutex<Pending>>,
    id: u64,
}

impl Drop for DropReceipt {
    fn drop(&mut self) {
        let mut pending = lock(&self.pending);
        if pending.held.is_some_and(|(id, _)| id == self.id) {
            pending.held = None;
        }
    }
}

/// Exactly one immutable command, publishable only after local presentation.
pub(crate) struct DropPublication {
    queue: SyncSender<ClientCommand>,
    command: ClientCommand,
    pending: Arc<Mutex<Pending>>,
    id: u64,
}

impl DropPublication {
    /// Publishes once after the caller has staged its local presentation.
    ///
    /// # Errors
    /// Refuses a withdrawn reservation, or a full or closed queue.
    pub(crate) fn publish(self) -> Result<(), Refusal> {
        let pending = lock(&self.pending);
        if pending.held.is_none_or(|(id, _)| id != self.id) {
            return Err(Refusal::Away);
        }
        let intent = match &self.command {
            ClientCommand::Inventory(Stamped {
                stamp,
                command: InventoryCommand::Drop(request),
            }) => Some((stamp.session_id, request.revision, request.item.details.id)),
            _ => None,
        };
        let result = self.queue.try_send(self.command);
        drop(pending);
        if let Some((admission, revision, item_id)) = intent {
            crate::online::event_log::cursor_drop(admission, revision, item_id, result.is_ok());
        }
        result.map_err(|error| match error {
            TrySendError::Full(_) => Refusal::Busy,
            TrySendError::Disconnected(_) => Refusal::Ended,
        })
    }
}

impl Outbox {
    /// Validates queue/provider state and reserves cursor ownership without
    /// publishing. The caller stores the receipt and stages its local effects
    /// before publishing, dropping the receipt on a definitive queue refusal.
    ///
    /// # Errors
    /// Refuses unavailable admissions/providers, another cursor owner or an
    /// unusable local reservation. No command has been published on error.
    pub(crate) fn prepare_cursor_drop(
        &self,
        world: &ClientWorld,
        request: Stamped<InventoryDrop>,
    ) -> Result<(DropPublication, DropReceipt), Refusal> {
        self.reserve_cursor_drop(world, request)
            .inspect_err(|refusal| self.refused(*refusal))
    }

    fn reserve_cursor_drop(
        &self,
        world: &ClientWorld,
        request: Stamped<InventoryDrop>,
    ) -> Result<(DropPublication, DropReceipt), Refusal> {
        let session = request.stamp.session_id;
        if Some(session) != world.session_id() {
            return Err(Refusal::Away);
        }
        let command = ClientCommand::Inventory(
            request.map(|request| InventoryCommand::Drop(Box::new(request))),
        );
        let queue = self.check(world, &command)?.clone();
        let mut pending = lock(&self.cursor_drop);
        if pending.in_admission(world.session_id()) {
            return Err(Refusal::CursorDropPending);
        }
        let id = pending.next.checked_add(1).ok_or(Refusal::Busy)?;
        pending.next = id;
        pending.held = Some((id, session));
        Ok((
            DropPublication {
                queue,
                command,
                pending: self.cursor_drop.clone(),
                id,
            },
            DropReceipt {
                pending: self.cursor_drop.clone(),
                id,
            },
        ))
    }
}

pub(super) fn consumes_cursor(command: &ClientCommand) -> bool {
    match command {
        ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Move(request),
            ..
        }) => {
            request.from == eq_client_core::inventory::InventorySlot::CURSOR
                || request.to == eq_client_core::inventory::InventorySlot::CURSOR
                || request.from.is_in_cursor_bag()
                || request.to.is_in_cursor_bag()
        }
        ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Drop(_) | InventoryCommand::Destroy(_),
            ..
        })
        | ClientCommand::Trade(Stamped {
            command: TradeCommand::Offer { .. },
            ..
        })
        | ClientCommand::Coins(Stamped {
            command: CoinCommand::Destroy { .. },
            ..
        })
        | ClientCommand::Spellbook(Stamped {
            command: SpellbookCommand::Scribe { .. },
            ..
        })
        | ClientCommand::Item(Stamped {
            command: ItemCommand::PickUp { .. },
            ..
        })
        | ClientCommand::Looting(Stamped {
            command: LootCommand::Take { .. },
            ..
        })
        | ClientCommand::Container(Stamped {
            command: ContainerCommand::Combine { .. },
            ..
        }) => true,
        ClientCommand::Coins(Stamped {
            command: CoinCommand::Move { transfer, .. },
            ..
        }) => {
            transfer.from == eq_client_core::money::CoinPlace::Cursor
                || transfer.to == eq_client_core::money::CoinPlace::Cursor
        }
        ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Use(request),
            ..
        }) => request.slot == eq_client_core::inventory::InventorySlot::CURSOR,
        ClientCommand::Food(Stamped {
            command: FoodCommand::Consume { slot, .. },
            ..
        })
        | ClientCommand::Poison(Stamped {
            command: PoisonCommand::Apply { slot, .. },
            ..
        }) => *slot == eq_client_core::inventory::InventorySlot::CURSOR || slot.is_in_cursor_bag(),
        ClientCommand::Merchant(Stamped {
            command: MerchantCommand::Sell { slot, .. },
            ..
        }) => {
            let slot = eq_client_core::inventory::InventorySlot(*slot);
            slot == eq_client_core::inventory::InventorySlot::CURSOR || slot.is_in_cursor_bag()
        }
        _ => false,
    }
}
