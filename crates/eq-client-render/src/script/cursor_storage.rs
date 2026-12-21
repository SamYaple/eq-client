//! Optional setup for local test-control starts. Never drive a move twice.
use crate::{confirm::Asked, inventory::InventoryState, online::OnlineState, outbox::Outbox};
use eq_client_core::inventory::{Inventory, InventorySlot};
use std::time::Duration;

/// An accepted start owns only the original cursor and its queued items.
/// Require the exact projected slots and queue to survive worker settlement.
pub(super) struct Storage {
    admission: u64,
    revision: u64,
    projected: Option<Box<Inventory>>,
    started: Option<Duration>,
    moves: u32,
}

impl Storage {
    pub(super) fn new(admission: u64, online: &OnlineState) -> Self {
        Self {
            admission,
            revision: online.world().worker_inventory().revision(),
            projected: None,
            started: None,
            moves: 0,
        }
    }

    pub(super) fn initial(&self, online: &OnlineState) -> Result<(), &'static str> {
        let world = online.world();
        if world.session_id() != Some(self.admission) {
            return Err("cursor_admission_changed");
        }
        if world.worker_inventory().revision() != self.revision {
            return Err("cursor_inventory_changed");
        }
        if world.worker_inventory().predicted() {
            return Err("cursor_pending");
        }
        Ok(())
    }

    /// True only once the worker's view and the controller agree on empty hands.
    pub(super) fn advance(
        &mut self,
        now: Duration,
        online: &mut OnlineState,
        state: Option<&mut InventoryState>,
        sender: &Outbox,
        asked: Option<&Asked>,
    ) -> Result<bool, &'static str> {
        let state = state.ok_or("cursor_unavailable")?;
        let world = online.world();
        if world.session_id() != Some(self.admission) {
            return Err("cursor_admission_changed");
        }
        if now.saturating_sub(*self.started.get_or_insert(now)) >= Duration::from_secs(60) {
            return Err("cursor_timeout");
        }
        if asked.is_none_or(|q| {
            q.question().is_some() || q.presented().is_some() || q.has_pending_answer()
        }) {
            return Err("cursor_prompt");
        }
        let inventory = world.worker_inventory();
        if !online.enabled
            || !world.connected()
            || world.pending_transfer().is_some()
            || world.player().is_none()
            || !inventory.received()
            || inventory.stale()
        {
            return Err("cursor_unavailable");
        }
        match world.known_cursor_coins() {
            None => return Err("cursor_coins_unknown"),
            Some(coins) if !coins.is_empty() => return Err("cursor_coins"),
            Some(_) => (),
        }
        if let Some(expected) = &self.projected {
            if world.inventory_moves_pending() {
                return Ok(false);
            }
            if inventory.items() != expected.items() || !inventory.queued().eq(expected.queued()) {
                return Err("cursor_move_changed");
            }
            // A local projection alone is insufficient. Ordinary moves may
            // settle by silence under the worker's existing policy.
            if inventory.predicted() {
                return Ok(false);
            }
        } else {
            self.initial(online)?;
        }
        if state.cursor_unsettled() || world.inventory_moves_pending() {
            return Err("cursor_pending");
        }
        if !inventory.items().contains_key(&InventorySlot::CURSOR) {
            return if inventory.queued().next().is_none() {
                Ok(true)
            } else {
                Err("cursor_queued")
            };
        }
        if self.moves >= 128 {
            return Err("cursor_move_limit");
        }
        state.store_test_item(online, sender)?;
        self.projected = Some(Box::new(online.world().inventory().clone()));
        self.moves += 1;
        Ok(false)
    }
}
