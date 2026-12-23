//! One owner of queued inventory projections over the ordered worker replica.
use super::{Changes, ClientWorld, Ignored, Reply, item_choice::Named};
use crate::inventory::{
    Inventory, InventoryActor, InventoryMove, InventoryUpdate, MoveRules, MoveSequence,
};
use crate::stamp::{Stamp, Stamped};
use anyhow::{Context, Result, ensure};
use std::collections::VecDeque;

const MAX_PENDING: usize = 64;

struct Pending {
    sequence: MoveSequence,
    revision: u64,
    update: InventoryUpdate,
}

#[derive(Default)]
pub(super) struct Moves {
    next_id: u64,
    pending: VecDeque<Pending>,
    pub(super) projected: Option<Inventory>,
    interrupted: bool,
    /// A root refusal was already offered for this still-draining queue.
    refused: bool,
}

impl Moves {
    /// Keep identities monotonic even if a reset resumes this same admission.
    pub(super) fn clear(&mut self) {
        *self = Self {
            next_id: self.next_id,
            ..Self::default()
        };
    }
    /// An intervening worker update discards the speculative overlay, not packets
    /// already handed to the worker. Their results still have to drain in order.
    pub(super) fn interrupt(&mut self) {
        self.projected = None;
        self.interrupted = !self.pending.is_empty();
    }
}

impl ClientWorld {
    /// Binds a drop to the current actor and one received cursor instance.
    ///
    /// # Errors
    /// Refuses unavailable providers, stale inventory and pending moves.
    pub fn prepare_cursor_drop(&self) -> Result<Stamped<crate::inventory::InventoryDrop>> {
        let request = self.cursor_drop_candidate()?;
        self.check_cursor_drop(&request)?;
        Ok(request)
    }

    fn cursor_drop_candidate(&self) -> Result<Stamped<crate::inventory::InventoryDrop>> {
        let inventory = self.inventory();
        let session_id = self.session_id().context("Enter the world first")?;
        let request = crate::inventory::InventoryDrop {
            own_id: self.player().context("The player is unavailable")?.spawn_id,
            revision: inventory.revision(),
            item: inventory
                .items()
                .get(&crate::inventory::InventorySlot::CURSOR)
                .context("The cursor is empty")?
                .clone(),
        };
        Ok(Stamp::now(session_id).on(request))
    }

    /// Revalidates an exact drop selection before sending it.
    ///
    /// # Errors
    /// Refuses a changed actor, admission, inventory, unknown load or unsupported drop.
    pub fn check_cursor_drop(
        &self,
        request: &Stamped<crate::inventory::InventoryDrop>,
    ) -> Result<()> {
        self.check_cursor_drop_context(request)?;
        self.inventory().plan_ground_drop(&request.command)?;
        Ok(())
    }

    fn check_cursor_drop_context(
        &self,
        request: &Stamped<crate::inventory::InventoryDrop>,
    ) -> Result<()> {
        ensure!(
            self.in_world() && self.can(crate::Capability::GroundDropping),
            "Ground dropping is unavailable"
        );
        ensure!(
            self.accepts_reply(request.stamp.session_id)
                && self
                    .player()
                    .is_some_and(|player| player.spawn_id == request.command.own_id),
            "The drop belongs to another admission or actor"
        );
        ensure!(
            !self.inventory_moves_pending(),
            "Finish the pending inventory move first"
        );
        ensure!(
            self.camp().is_none() && !self.arrival_held(),
            "Finish camping or carrier placement before dropping an item"
        );
        ensure!(
            self.carried_coin_count().is_some(),
            "A cursor drop needs current carried coin information"
        );
        ensure!(
            self.movement_weight().is_ok(),
            "A cursor drop needs current carried weight"
        );
        Ok(())
    }

    /// Whether the cursor's item can't be destroyed only because moves have
    /// yet to settle: their results are out, or the server may still refuse
    /// one. Asking again once they have settled is enough.
    #[must_use]
    pub fn cursor_destruction_waits(&self) -> bool {
        let inventory = self.inventory();
        self.in_world()
            && self
                .move_rules()
                .is_some_and(MoveRules::supports_cursor_destruction)
            && inventory.received()
            && !inventory.stale()
            && inventory
                .items()
                .contains_key(&crate::inventory::InventorySlot::CURSOR)
            && (self.inventory_moves_pending() || !inventory.cursor_destruction_custody_known())
    }

    /// Freezes one whole cursor instance for explicit destructive confirmation.
    ///
    /// # Errors
    /// Refuses unavailable providers/admissions, pending moves, uncertain state,
    /// populated containers and cursor queues.
    pub fn prepare_cursor_destruction(
        &self,
    ) -> Result<Stamped<crate::inventory::InventoryDestroy>> {
        let session_id = self.session_id().context("Enter the world first")?;
        let request = crate::inventory::InventoryDestroy {
            revision: self.inventory().revision(),
            item: self
                .inventory()
                .items()
                .get(&crate::inventory::InventorySlot::CURSOR)
                .context("The cursor is empty")?
                .clone(),
        };
        let request = Stamp::now(session_id).on(request);
        self.check_cursor_destruction(&request)?;
        Ok(request)
    }

    /// Revalidates the frozen admission, revision, whole quantity and identity.
    ///
    /// # Errors
    /// Changed inventory or session requires a new explicit confirmation.
    pub fn check_cursor_destruction(
        &self,
        request: &Stamped<crate::inventory::InventoryDestroy>,
    ) -> Result<()> {
        ensure!(
            self.in_world() && self.accepts_reply(request.stamp.session_id),
            "Inventory admission changed"
        );
        ensure!(
            !self.inventory_moves_pending(),
            "Finish the pending inventory move first"
        );
        let rules = self
            .move_rules()
            .context("Inventory policy is unavailable")?;
        self.inventory().plan_destroy(rules, &request.command)?;
        Ok(())
    }

    /// Where the server lets items go. Without rules, moves are refused; the
    /// installed generation is not a fallback.
    fn move_rules(&self) -> Option<MoveRules> {
        self.rules()?.inventory_moves.value
    }

    /// Whether local move results remain outstanding. This is a prerequisite
    /// for operations such as scribing, never a gate between successive moves.
    #[must_use]
    pub fn inventory_moves_pending(&self) -> bool {
        !self.inventory_moves.pending.is_empty()
    }

    /// Validates against the current projection and commits it only when enqueue
    /// succeeds. The callback must enqueue exactly this request once, in order.
    /// No server receipt or successful delivery is inferred.
    ///
    /// # Errors
    /// Refuses stale admissions, interrupted sequences, excessive queued work,
    /// invalid placement and enqueue failures without changing the projection.
    pub fn queue_inventory_move(
        &mut self,
        mut request: Stamped<InventoryMove>,
        actor: InventoryActor,
        enqueue: impl FnOnce(&Self, &Stamped<InventoryMove>) -> Result<()>,
    ) -> Result<()> {
        ensure!(
            self.in_world() && self.accepts_reply(request.stamp.session_id),
            "Inventory admission changed"
        );
        ensure!(
            !self.inventory_moves.interrupted,
            "Inventory changed; wait for queued move results, then select again"
        );
        ensure!(
            self.inventory_moves.pending.len() < MAX_PENDING,
            "Too many queued item moves"
        );
        let before = self.offering();
        let rules = self
            .move_rules()
            .context("Inventory placement policy is unavailable")?;
        let update = self
            .inventory()
            .plan_move_for(rules, &request.command, actor)?;
        let id = self
            .inventory_moves
            .next_id
            .checked_add(1)
            .context("Item move identities exhausted")?;
        let sequence = MoveSequence {
            id,
            after: self
                .inventory_moves
                .pending
                .back()
                .map(|move_| move_.sequence.id),
        };
        request.command.sequence = Some(sequence);
        let mut projected = self.inventory().clone();
        projected.apply(update.clone());
        enqueue(self, &request)?;
        self.inventory_moves.next_id = id;
        self.inventory_moves.pending.push_back(Pending {
            sequence,
            revision: request.command.revision,
            update,
        });
        self.inventory_moves.projected = Some(projected);
        self.follow_slots(&Named::Slots(vec![
            request.command.from,
            request.command.to,
        ]));
        // The move shows at once, before any update answers it.
        self.facts = self.facts.wrapping_add(1);
        self.reconsider(&before);
        if request.command.from.is_in_trade() || request.command.to.is_in_trade() {
            self.reset_trade_acceptance();
        }
        Ok(())
    }

    pub(super) fn inventory_move_result(
        &mut self,
        (session_id, revision, sequence): (u64, u64, Option<MoveSequence>),
        update: Option<&InventoryUpdate>,
        error: Option<&String>,
        changes: &mut Changes,
    ) {
        // A sequenced move or drop submission can arrive while the same
        // admission is suspended. Keep its revision-bound custody state.
        let drop_submission = matches!(
            update,
            Some(InventoryUpdate::GroundDropProjected(_) | InventoryUpdate::GroundDropUncertain(_))
        );
        if drop_submission && self.ended
            || (sequence.is_none() && !drop_submission && !self.connected)
            || error.is_some() == update.is_some()
        {
            changes.ignore(self.unlinked().unwrap_or(Ignored::Unexpected));
            return;
        }
        if let Some(
            InventoryUpdate::GroundDropProjected(projection)
            | InventoryUpdate::GroundDropUncertain(projection),
        ) = update
            && projection.revision != revision
        {
            changes.ignore(Ignored::Unexpected);
            return;
        }
        let before = self.offering();
        let mut apply = error.is_none() && update.is_some();
        if matches!(update, Some(InventoryUpdate::DestroyCursor)) {
            // Destruction still needs the exact revision. A ground projection
            // carries its own instance and cursor coverage; unrelated slots
            // cannot undo the submitted removal.
            apply &= self.inventory.revision() == revision;
        }
        if let Some(sequence) = sequence {
            let Some(pending) = self.inventory_moves.pending.front() else {
                changes.ignore(Ignored::Unexpected);
                return;
            };
            if pending.sequence != sequence || pending.revision != revision {
                changes.ignore(Ignored::Unexpected);
                return;
            }
            let matches = error.is_none()
                && update == Some(&pending.update)
                && self.inventory.revision() == revision;
            apply &= matches;
            self.inventory_moves.pending.pop_front();
            if !matches {
                self.inventory_moves.interrupt();
            }
        } else {
            self.inventory_moves.interrupt();
        }
        let present_error = error.is_none()
            || !self.inventory_moves.refused
            || sequence.is_none_or(|sequence| sequence.after.is_none());
        self.inventory_moves.refused |= error.is_some();
        if apply && let Some(update) = update {
            self.inventory.apply(update.clone());
            if drop_submission && !self.connected {
                // A result can drain after this admission loses its link.
                // It withdraws the old cursor without restoring readiness.
                self.inventory.apply(InventoryUpdate::Invalidated);
            }
        }
        if self.inventory_moves.pending.is_empty() {
            self.inventory_moves.projected = None;
            self.inventory_moves.interrupted = false;
            self.inventory_moves.refused = false;
        }
        // The result of a queued move changes nothing the view did not
        // already show, unless something came between.
        self.follow_slots(&match update {
            Some(update) if apply && sequence.is_none() => Named::by(update),
            _ => Named::Nothing,
        });
        changes.inventory = true;
        self.refresh_item_hp();
        self.reconsider(&before);
        changes.replies.push(Reply::InventoryMove {
            session_id,
            revision,
            error: error.cloned(),
            present_error,
        });
    }
}
