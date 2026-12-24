//! Inventory selection and submission; UI intent never carries raw packet bytes.
use super::{InventorySlot, InventoryState};
use crate::{
    online::OnlineState,
    outbox::{Outbox, Stamp},
};
use bevy::log::info;
use eq_client_core::items::ItemCommand;
use eq_client_core::{
    ClientCommand,
    inventory::{Inventory, InventoryActor, InventoryCommand, InventoryMove, MoveQuantity},
    money::{Coin, CoinPlace, CoinTransfer},
    qol::Fix,
    world::{ClientWorld, ItemChoice, SongBreakItem, TargetMove, TargetRefusal},
};
use std::{num::NonZeroU32, time::Instant};

#[derive(Default)]
pub(super) struct Actions {
    pub last_use: Option<Instant>,
    pending_use: Option<(u64, u64)>,
    pub auto_store: bool,
    pub split: Option<SplitSelection>,
    pub pending: Option<(u64, u64, bool)>,
    pub message: String,
    /// Coins the quantity picker took, for the coins system to move.
    pub coins: Option<CoinTransfer>,
    /// Confirmed UI intent, revalidated and submitted by the merchant owner.
    pub merchant: Option<(crate::trade::MerchantSelection, u32)>,
    /// An item clicked while singing that a break in the song can fit, for
    /// `song_break` to break the song off for.
    song_break: Option<SongBreakItem>,
}

/// What handing the cursor's item to an opening give window did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Handed {
    /// Nothing was on the cursor.
    Nothing,
    /// It went onto a stack, which may leave the rest on the cursor.
    Stacked,
    /// It went into an empty slot, or the move was refused and said why.
    Placed,
    /// No slot could take it.
    NoRoom,
}

/// What a quantity picker takes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Picked {
    /// A stack in an inventory slot, as it was when chosen.
    Stack(ItemChoice),
    /// Coins of one kind in a place.
    Coins(CoinPlace, Coin),
    Merchant(crate::trade::MerchantSelection),
}

pub(super) struct SplitSelection {
    pub picked: Picked,
    /// How many to take; none while a number typed in the quantity window
    /// has been erased.
    pub amount: u32,
    pub available: u32,
}

#[derive(bevy::prelude::Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SplitAction {
    Less,
    More,
    Minimum,
    Maximum,
    Confirm,
    Cancel,
}

/// The most of one coin kind `/autoinventory` puts in the purse: a move
/// that would pass it says nothing and sends nothing (0x475ce4, read R49-8 c).
const PURSE_LIMIT: u64 = 1_000_000_000;

/// Whether the program's cast start takes the item for a potion (0x412e0b):
/// a common item (class 0) of type 21 whose click spell is 2 or above. That
/// 21 means a potion is inferred.
fn is_potion(item: &eq_client_core::inventory::InventoryItem) -> bool {
    const POTION: u8 = 21;
    item.rules.titanium_item_class == Some(0)
        && item.rules.item_type == POTION
        && item
            .activation
            .effect
            .as_ref()
            .is_some_and(|effect| effect.spell_id >= 2)
}

/// Whom the item in this slot is cast at, by the rules a gem's cast follows,
/// after the target it leaves chosen where it moves that
/// ([`ClientWorld::target_after_cast`]).
fn item_target(
    world: &ClientWorld,
    spells: &crate::spellbook::SpellNames,
    slot: InventorySlot,
    chosen: Option<u16>,
) -> (Option<TargetMove>, Result<u16, TargetRefusal>) {
    let item = world.inventory().items().get(&slot);
    let aim = item
        .and_then(|item| item.activation.effect.as_ref())
        .and_then(|effect| spells.aim(effect.spell_id));
    let potion = item.is_some_and(is_potion);
    (
        world.target_after_cast(aim, potion),
        world.cast_target(aim, chosen, potion),
    )
}

/// Whether a click may name this target: none, the player, or a spawn they
/// can see.
fn target_available(world: &ClientWorld, own: u16, target_id: u16) -> bool {
    target_id == 0
        || target_id == own
        || world
            .spawn(target_id)
            .is_some_and(|spawn| world.can_see(&spawn.state))
}

impl From<TargetRefusal> for super::ProgramLine {
    fn from(refusal: TargetRefusal) -> Self {
        let (string_id, words) = refusal.line();
        Self {
            string_id,
            words,
            colour: TargetRefusal::COLOUR,
        }
    }
}

enum StoreFailure {
    Actor(anyhow::Error),
    Destination(anyhow::Error),
    Move(anyhow::Error),
}

impl InventoryState {
    pub(crate) fn select_merchant(
        &mut self,
        selection: crate::trade::MerchantSelection,
        available: u32,
    ) {
        self.actions.auto_store = false;
        self.actions.merchant = None;
        self.actions.split = Some(SplitSelection {
            picked: Picked::Merchant(selection),
            amount: 1,
            available,
        });
        self.revision = self.revision.wrapping_add(1);
    }

    pub(crate) fn picking_merchant(&self) -> bool {
        self.actions
            .split
            .as_ref()
            .is_some_and(|split| matches!(split.picked, Picked::Merchant(_)))
    }

    pub(crate) fn merchant_quantity(&self) -> Option<u32> {
        self.actions
            .split
            .as_ref()
            .and_then(|split| matches!(split.picked, Picked::Merchant(_)).then_some(split.amount))
    }

    pub(crate) fn cancel_merchant(&mut self) {
        if self.picking_merchant() || self.actions.merchant.is_some() {
            self.cancel_split();
        }
    }

    pub(crate) fn refresh_merchant(
        &mut self,
        trade: &crate::trade::TradeState,
        world: &eq_client_core::world::ClientWorld,
    ) {
        if self.actions.merchant.is_some_and(|(selection, _)| !selection.current(trade, world)) || self.actions.split.as_ref().is_some_and(|split| {
            matches!(split.picked, Picked::Merchant(selection) if !selection.current(trade, world))
        }) {
            self.cancel_split();
            self.refuse("Merchant or inventory changed; choose the item again".into());
        }
    }

    pub(crate) fn take_merchant(&mut self) -> Option<(crate::trade::MerchantSelection, u32)> {
        self.actions.merchant.take()
    }

    /// Refuses the player's action: the inventory's line says why, and so
    /// does the chat (`say_refusals`), as the official client says its
    /// refusals. Progress, such as a move under way, stays in the line.
    pub(super) fn refuse(&mut self, refusal: String) {
        self.actions.message.clone_from(&refusal);
        if !refusal.is_empty() {
            self.refused.push(refusal);
        }
    }

    /// Selects from the submitted replica, never a queued display projection.
    /// Only received server text opens a read window.
    pub(super) fn read_slot(&mut self, slot: InventorySlot, online: &OnlineState, sender: &Outbox) {
        let result = (|| -> anyhow::Result<()> {
            anyhow::ensure!(
                !online.world().inventory_moves_pending(),
                "Finish the queued item moves before reading"
            );
            let inventory = online.world().worker_inventory();
            anyhow::ensure!(
                inventory.received() && !inventory.stale(),
                "Wait for current inventory before reading"
            );
            let selection = eq_client_core::books::ReadSelection::capture(inventory, slot)?;
            sender.post(online.world(), |stamp| {
                ClientCommand::Item(stamp.on(ItemCommand::Read {
                    revision: inventory.revision(),
                    selection: Box::new(selection),
                }))
            })?;
            Ok(())
        })();
        if let Err(error) = result {
            self.refuse(crate::outbox::window_line(&error));
        }
    }

    /// An item used while a cast or a Bard's song holds it back goes
    /// nowhere. The Titanium program says so only when the song alone holds
    /// it (0x51a306); during any other cast it returns with no line, for a
    /// Bard too (0x51a3a0). A song already stopping for an item says nothing.
    fn refuse_during_cast(
        &mut self,
        world: &eq_client_core::world::ClientWorld,
        slot: InventorySlot,
    ) {
        info!(
            "Item use in slot {} not sent: a cast or song is under way",
            slot.0
        );
        let casting = world.casting();
        if !casting.holds_actions() && !casting.melody.broken_off() {
            self.refused_line = Some(super::STOP_SINGING);
        }
    }

    /// The item clicked while singing, once, to break the song off for.
    pub(super) fn take_song_break(&mut self) -> Option<SongBreakItem> {
        self.actions.song_break.take()
    }

    /// Queues an explicit click effect without predicting charges or inventory changes.
    /// While singing, an item that could be used now asks for a break in the
    /// song where the player's choice allows it, and is refused elsewhere.
    /// Gives the target a cast leaves chosen once it came to its target, sent
    /// or refused, where it moves that, for [`crate::target::after_cast`].
    #[must_use]
    pub(super) fn use_slot(
        &mut self,
        slot: InventorySlot,
        (online, spells, qol): (
            &OnlineState,
            &crate::spellbook::SpellNames,
            &eq_client_core::qol::Settings,
        ),
        sender: &Outbox,
        target: Option<u16>,
        before: impl FnOnce() -> Vec<eq_client_core::chat::ChatLine>,
    ) -> Option<TargetMove> {
        if online.world().ability_reply_pending() {
            return None;
        }
        let held = online.world().casting().holds_item_use();
        if held && !(qol.on(Fix::UseItemsWhileSinging) && online.world().song_to_break().is_some())
        {
            self.refuse_during_cast(online.world(), slot);
            if sender.scripted() {
                self.held_back = Some(slot);
            }
            return None;
        }
        self.actions.auto_store = false;
        self.actions.split = None;
        let mut moved = None;
        let inventory = online.world().inventory();
        let result = (|| -> anyhow::Result<()> {
            use anyhow::{Context, ensure};
            let stamp = sender.stamp(online.world())?;
            ensure!(
                !online.world().inventory_moves_pending(),
                "Finish the pending inventory move first"
            );
            ensure!(
                !inventory.items().contains_key(&InventorySlot::CURSOR),
                "Place the cursor item before using an item"
            );
            let now = stamp.created;
            ensure!(
                self.actions.pending_use.is_none(),
                "Item use is already queued; wait for worker feedback"
            );
            ensure!(
                self.actions.last_use.is_none_or(
                    |last| now.duration_since(last) >= std::time::Duration::from_secs(1)
                ),
                "Wait briefly before using another item"
            );
            let player = online
                .world()
                .player()
                .context("Character data is unavailable")?;
            let session_id = stamp.session_id;
            let (leaves, aimed) = item_target(online.world(), spells, slot, target);
            let target_id = aimed.unwrap_or(0);
            let request = stamp.on(eq_client_core::inventory::ItemUse {
                request_id: self
                    .next_use_id
                    .checked_add(1)
                    .context("Item-use request IDs exhausted")?,
                revision: inventory.revision(),
                slot,
                target_id,
                // Read R49-21b's song test from the installed spell data,
                // for the item's own spell (6.542).
                installed_class_spell: inventory
                    .items()
                    .get(&slot)
                    .and_then(|item| item.activation.effect.as_ref())
                    .zip(player.class)
                    .and_then(|(effect, class)| {
                        spells.installed_class_spell(effect.spell_id, class)
                    }),
            });
            let available = target_available(online.world(), player.spawn_id, target_id);
            // The Mac-era program drops invisibility before the item's own
            // checks, as for a gem's cast. A song is broken off only for an
            // item that passes them, which then comes back here.
            if !held {
                self.said.extend(before());
            }
            inventory.prepare_item_cast(&request.command, player.level, available)?;
            // The cast start checks the item before its target.
            if let Err(refusal) = aimed {
                moved = leaves;
                self.refused_line = Some(refusal.into());
                return Ok(());
            }
            if held {
                self.actions.song_break = inventory.items().get(&slot).map(|item| SongBreakItem {
                    slot,
                    item: item.details.id,
                    target,
                });
                return Ok(());
            }
            moved = leaves;
            let request_id = request.command.request_id;
            sender.send(
                online.world(),
                ClientCommand::Inventory(request.map(InventoryCommand::Use)),
            )?;
            self.actions.last_use = Some(now);
            self.next_use_id = request_id;
            self.actions.pending_use = Some((session_id, request_id));
            Ok(())
        })();
        // A use sent says nothing; the cast bar shows the effect once the
        // server takes it.
        match result {
            Ok(()) => self.actions.message.clear(),
            Err(error) => self.refuse(crate::outbox::window_line(&error)),
        }
        self.revision = self.revision.wrapping_add(1);
        moved
    }

    /// Takes the answer to the pending item use, never an earlier one;
    /// success is submission, not activation.
    pub fn item_use_result(
        &mut self,
        session_id: u64,
        request_id: u64,
        error: Option<String>,
        present_error: bool,
    ) {
        if self.actions.pending_use != Some((session_id, request_id)) {
            return;
        }
        self.actions.pending_use = None;
        match error {
            None => {
                self.actions.message =
                    "Item-use packet submitted; waiting for server result".into();
            }
            Some(reason) if reason == eq_client_core::abilities::PENDING_ASK_REASON => {
                self.actions.message.clear();
            }
            Some(reason) if present_error => self.refuse(format!("Item use rejected: {reason}")),
            Some(reason) => self.actions.message = format!("Item use rejected: {reason}"),
        }
        self.revision = self.revision.wrapping_add(1);
    }

    /// Discards unsent selection and pending presentation when leaving an admission.
    pub fn cancel_actions(&mut self) {
        self.actions = Actions::default();
        self.revision = self.revision.wrapping_add(1);
    }

    /// Matches a worker result to its admission and source revision, never a later move.
    pub fn action_result(
        &mut self,
        session_id: u64,
        revision: u64,
        error: Option<String>,
        present_error: bool,
        inventory: &Inventory,
    ) {
        let held = error.as_deref() == Some(eq_client_core::abilities::PENDING_ASK_REASON);
        let present_error = present_error && !held;
        if self.ground_drop_result(session_id, revision, error.as_deref())
            || self.destruction_result(session_id, revision, error.as_deref())
        {
            return;
        }
        let Some((pending_session, pending_revision, to_cursor)) = self.actions.pending else {
            return;
        };
        if pending_session != session_id {
            return;
        }
        if pending_revision != revision {
            if let Some(error) = error {
                self.actions.auto_store = false;
                if present_error {
                    self.refuse(error);
                }
            }
            return;
        }
        self.actions.pending = None;
        if error.is_some() {
            self.actions.auto_store = false;
        }
        if let Some(error) = error {
            if held {
                self.actions.message.clear();
            } else if present_error {
                self.refuse(error);
            }
        } else if to_cursor || inventory.items().contains_key(&InventorySlot::CURSOR) {
            self.actions.message = "Item is on the cursor; choose a destination".into();
        } else {
            // The worker reports its send, not the server's acceptance.
            self.actions.message = "Move sent; placement is a local prediction".into();
        }
        self.revision = self.revision.wrapping_add(1);
    }

    /// Chooses a quantity for an empty-cursor stack click. The modifiers
    /// request all or one; neither changes placement or a single item.
    pub(super) fn left_click_slot(
        &mut self,
        slot: InventorySlot,
        whole: bool,
        one: bool,
        online: &mut OnlineState,
        sender: &Outbox,
    ) {
        if online.world().ability_reply_pending() {
            return;
        }
        let inventory = online.world().inventory();
        let stack = !inventory.items().contains_key(&InventorySlot::CURSOR)
            && online
                .world()
                .coins_in(CoinPlace::Cursor)
                .is_none_or(|coins| coins.is_empty())
            && inventory
                .items()
                .get(&slot)
                .and_then(|item| item.stack_count)
                .is_some_and(|count| count > 1);
        // A stack already offered for trade isn't a source for a split.
        // A held item still follows the normal placement path.
        if stack && slot.is_trade() {
            return;
        }
        if stack && !whole && !one {
            self.select_split(slot, online.world());
        } else {
            // Shift takes precedence when both shortcuts are held.
            self.click_slot(slot, stack && one && !whole, online, sender);
        }
    }

    /// Picks up, places, or swaps an item through the real EQ cursor.
    pub(super) fn click_slot(
        &mut self,
        slot: InventorySlot,
        split: bool,
        online: &mut OnlineState,
        sender: &Outbox,
    ) -> bool {
        if online.world().ability_reply_pending() {
            return false;
        }
        self.actions.auto_store = false;
        self.actions.split = None;
        let result = self.try_click(slot, split.then_some(NonZeroU32::MIN), online, sender);
        let queued = result.is_ok();
        if let Err(error) = result {
            self.refuse(crate::outbox::window_line(&error));
        }
        self.revision = self.revision.wrapping_add(1);
        queued
    }

    /// Opens a quantity picker bound to the stack in this slot as it is now.
    pub(crate) fn select_split(&mut self, slot: InventorySlot, world: &ClientWorld) {
        self.actions.auto_store = false;
        self.actions.split = None;
        let inventory = world.inventory();
        let stack = inventory
            .items()
            .get(&slot)
            .and_then(|item| item.stack_count)
            .filter(|count| *count > 1)
            .zip(world.choose_item(slot));
        if inventory.stale() || inventory.items().contains_key(&InventorySlot::CURSOR) {
            self.refuse("Finish the current cursor move first".into());
        } else if let Some((available, choice)) = stack {
            self.actions.split = Some(SplitSelection {
                picked: Picked::Stack(choice),
                amount: available,
                available,
            });
        } else {
            self.refuse("Choose a stack with more than one item".into());
        }
        self.revision = self.revision.wrapping_add(1);
    }

    /// How many the quantity picker takes, of how many there are, while it
    /// is open.
    pub(crate) fn picked(&self) -> Option<(u32, u32)> {
        self.actions
            .split
            .as_ref()
            .map(|split| (split.amount, split.available))
    }

    /// Sets how many the picker takes from a place along its slider, from
    /// 0.0 for one to 1.0 for all of them; a place beyond either end is that
    /// end.
    pub(crate) fn slide_amount(&mut self, along: f32) {
        let Some(split) = &mut self.actions.split else {
            return;
        };
        let span = split.available.saturating_sub(1);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "a place along the slider, between none and all of a pile"
        )]
        let past_one = (along.clamp(0.0, 1.0) * span as f32).round() as u32;
        let amount = past_one.min(span) + 1;
        if split.amount != amount {
            split.amount = amount;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// Where the picker's amount sits along its slider, from 0.0 for one to
    /// 1.0 for all of them, while it is open.
    pub(crate) fn amount_along(&self) -> Option<f32> {
        #[allow(
            clippy::cast_precision_loss,
            reason = "a place along the slider, between none and all of a pile"
        )]
        self.picked().map(|(amount, available)| {
            if available > 1 {
                amount.saturating_sub(1) as f32 / (available - 1) as f32
            } else {
                1.0
            }
        })
    }

    /// A digit typed at the end of the picker's number; a number over how
    /// many there are becomes all of them.
    pub(crate) fn type_digit(&mut self, digit: u32) {
        let Some(split) = &mut self.actions.split else {
            return;
        };
        split.amount = split
            .amount
            .saturating_mul(10)
            .saturating_add(digit)
            .min(split.available);
        self.revision = self.revision.wrapping_add(1);
    }

    /// Empties the picker's number, as typing over its selection does.
    pub(crate) fn clear_amount(&mut self) {
        let Some(split) = &mut self.actions.split else {
            return;
        };
        split.amount = 0;
        self.revision = self.revision.wrapping_add(1);
    }

    /// Takes the last digit off the picker's number.
    pub(crate) fn erase_digit(&mut self) {
        let Some(split) = &mut self.actions.split else {
            return;
        };
        split.amount /= 10;
        self.revision = self.revision.wrapping_add(1);
    }

    /// Closes the quantity picker without taking anything.
    pub(crate) fn cancel_split(&mut self) {
        self.actions.merchant = None;
        if self.actions.split.take().is_some() {
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// Adjusts or submits a selected quantity without replaying stale
    /// selections. Accepting none, a number typed away, takes nothing; nor
    /// does accepting more coins than their place now holds, as when a
    /// purchase spent some while the picker was open: the player chooses
    /// again, as for a stack that changed.
    pub(crate) fn split_action(
        &mut self,
        action: SplitAction,
        online: &mut OnlineState,
        sender: &Outbox,
    ) {
        let Some(mut selection) = self.actions.split.take() else {
            return;
        };
        self.revision = self.revision.wrapping_add(1);
        if let Picked::Stack(stack) = selection.picked
            && !online.world().choice_stands(stack)
        {
            self.refuse("Inventory changed; choose the stack again".into());
            return;
        }
        match action {
            SplitAction::Less => selection.amount = selection.amount.saturating_sub(1).max(1),
            SplitAction::More => {
                selection.amount = selection.amount.saturating_add(1).min(selection.available);
            }
            SplitAction::Minimum => selection.amount = 1,
            SplitAction::Maximum => selection.amount = selection.available,
            SplitAction::Cancel => return,
            SplitAction::Confirm if selection.amount == 0 => return,
            SplitAction::Confirm => {
                match selection.picked {
                    Picked::Merchant(merchant) => {
                        self.actions.merchant = Some((merchant, selection.amount));
                    }
                    Picked::Stack(stack) => {
                        if let Err(error) = self.try_click(
                            stack.slot(),
                            NonZeroU32::new(selection.amount),
                            online,
                            sender,
                        ) {
                            self.refuse(crate::outbox::window_line(&error));
                        }
                    }
                    Picked::Coins(place, coin) => {
                        let held = online
                            .world()
                            .coins_in(place)
                            .map_or(0, |coins| coins.of(coin));
                        if held < selection.amount {
                            self.refuse("The coins changed; choose them again".into());
                        } else {
                            self.actions.coins = Some(CoinTransfer {
                                from: place,
                                to: CoinPlace::Cursor,
                                coin,
                                into: coin,
                                amount: selection.amount,
                            });
                        }
                    }
                }
                return;
            }
        }
        self.actions.split = Some(selection);
    }

    fn store_one(&mut self, online: &mut OnlineState, sender: &Outbox) -> Result<(), StoreFailure> {
        let actor = self.actor(online).map_err(StoreFailure::Actor)?;
        let slot = online
            .world()
            .inventory()
            .auto_store_destination(actor)
            .map_err(StoreFailure::Destination)?;
        self.try_click(slot, None, online, sender)
            .map_err(StoreFailure::Move)
    }

    /// Prepare one controlled test move into carried storage. Unlike
    /// /autoinventory, this rule never chooses a worn slot or moves coins.
    pub(crate) fn store_test_item(
        &mut self,
        online: &mut OnlineState,
        sender: &Outbox,
    ) -> Result<(), &'static str> {
        if self.demo || self.actions.coins.is_some() || self.actions.pending_use.is_some() {
            return Err("cursor_unavailable");
        }
        self.store_one(online, sender)
            .map_err(|error| match error {
                StoreFailure::Actor(_) => "cursor_unavailable",
                StoreFailure::Destination(_) => "cursor_no_room",
                StoreFailure::Move(_) => "cursor_move_refused",
            })?;
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    /// Advances automatic storage by one validated move against the latest local projection.
    pub(super) fn store_cursor(&mut self, online: &mut OnlineState, sender: &Outbox) {
        if !self.actions.auto_store {
            return;
        }
        let inventory = online.world().inventory();
        if !inventory.items().contains_key(&InventorySlot::CURSOR) {
            self.actions.auto_store = false;
            return;
        }
        if let Err(
            StoreFailure::Actor(error)
            | StoreFailure::Destination(error)
            | StoreFailure::Move(error),
        ) = self.store_one(online, sender)
        {
            self.actions.auto_store = false;
            self.refuse(crate::outbox::window_line(&error));
        }
        self.revision = self.revision.wrapping_add(1);
    }

    /// Puts the cursor item away as `/autoinventory` does (read R46
    /// section 1): one move, to the first place the program's order finds.
    /// Coins on the cursor go to the purse, whole, unless that would put
    /// more than a billion of the kind there, which is silent (0x475ce4,
    /// read R49-8 c). Nothing on the cursor is nothing to do. `Ok(false)` is
    /// no place the item fits; an error is any other reason the move can't
    /// go.
    pub(super) fn auto_inventory(
        &mut self,
        online: &mut OnlineState,
        sender: &Outbox,
    ) -> anyhow::Result<bool> {
        let inventory = online.world().inventory();
        if !inventory.items().contains_key(&InventorySlot::CURSOR) {
            if let Some((coin, amount)) = crate::coins::on_cursor(online.world()) {
                let carried = online
                    .world()
                    .coins_in(CoinPlace::Purse)
                    .map_or(0, |purse| purse.of(coin));
                if u64::from(carried) + u64::from(amount) <= PURSE_LIMIT {
                    crate::coins::send(
                        CoinTransfer {
                            from: CoinPlace::Cursor,
                            to: CoinPlace::Purse,
                            coin,
                            into: coin,
                            amount,
                        },
                        online,
                        sender,
                    );
                    self.revision = self.revision.wrapping_add(1);
                }
            }
            return Ok(true);
        }
        anyhow::ensure!(
            inventory.received() && !inventory.stale(),
            "Wait for a current inventory snapshot"
        );
        let actor = self.actor(online)?;
        let Ok((destination, _)) = inventory.auto_inventory_destination(actor) else {
            return Ok(false);
        };
        // The click takes as much of a stack as the one it lands on holds,
        // the quantity the rule planned.
        self.try_click(destination, None, online, sender)?;
        self.revision = self.revision.wrapping_add(1);
        Ok(true)
    }

    /// Hands the item on the cursor to the open give window, by the
    /// installed generation's `rule`: under
    /// [`eq_client_assets::ui::GiveAtOpen::StackFirst`] onto a stack of the
    /// same item with room left, else into the first empty slot.
    pub(crate) fn hand_over_cursor(
        &mut self,
        online: &mut OnlineState,
        sender: &Outbox,
        rule: eq_client_assets::ui::GiveAtOpen,
    ) -> Handed {
        let world = online.world();
        let slots = world
            .exchange()
            .map_or(0, eq_client_core::world::Exchange::trade_slots);
        let items = world.inventory().items();
        let Some(held) = items.get(&InventorySlot::CURSOR) else {
            return Handed::Nothing;
        };
        let trade = || (0..i32::from(slots)).map(|index| InventorySlot(3000 + index));
        // A stack of the same item with room left takes it first.
        let stack = (rule == eq_client_assets::ui::GiveAtOpen::StackFirst
            && held.stack_count.is_some())
        .then(|| {
            trade().find(|slot| {
                items.get(slot).is_some_and(|other| {
                    other.details.id == held.details.id
                        && other.stack_count.unwrap_or(0) < other.rules.stack_size
                })
            })
        })
        .flatten();
        if let Some(slot) = stack {
            if !self.click_slot(slot, false, online, sender) {
                return Handed::Placed;
            }
            // The projection shows any remainder immediately; a refusal
            // stops automatic handover without replaying queued operations.
            return if online
                .world()
                .inventory()
                .items()
                .contains_key(&InventorySlot::CURSOR)
            {
                Handed::Stacked
            } else {
                Handed::Placed
            };
        }
        match trade().find(|slot| !items.contains_key(slot)) {
            Some(slot) => {
                self.click_slot(slot, false, online, sender);
                Handed::Placed
            }
            None => Handed::NoRoom,
        }
    }

    fn actor(&self, online: &OnlineState) -> anyhow::Result<InventoryActor> {
        use anyhow::Context;
        let exchange = online.world().exchange();
        let trade_slots = exchange.map_or(0, eq_client_core::world::Exchange::trade_slots);
        // An NPC takes NO DROP items; another player never does.
        let trade_no_drop = exchange
            .is_none_or(|exchange| exchange.partner == eq_client_core::exchange::Partner::Npc);
        let world_container = online.world().container().is_some();
        if self.demo {
            return Ok(InventoryActor {
                bank_access: self.bank_open(online.world()),
                dual_wield: None,
                deity: None,
                class: Some(1),
                race: 1,
                level: 60,
                trade_slots,
                trade_no_drop,
                world_container,
            });
        }
        let player = online
            .world()
            .player()
            .context("Character data is unavailable")?;
        Ok(InventoryActor {
            bank_access: self.bank_open(online.world()),
            deity: player.deity,
            dual_wield: player
                .skills
                .as_ref()
                .and_then(|skills| skills.get(22))
                .copied(),
            class: player.class,
            race: player.race,
            level: player.level,
            trade_slots,
            trade_no_drop,
            world_container,
        })
    }

    #[allow(clippy::too_many_lines)] // One transactional path keeps validation and submission adjacent.
    fn try_click(
        &mut self,
        slot: InventorySlot,
        split: Option<NonZeroU32>,
        online: &mut OnlineState,
        sender: &Outbox,
    ) -> anyhow::Result<()> {
        use anyhow::{Context, ensure};
        let inventory = online.world().inventory();
        ensure!(
            online
                .world()
                .coins_in(CoinPlace::Cursor)
                .is_none_or(|coins| coins.is_empty()),
            "Put the coins on the cursor down first"
        );
        // The offline demo settles its own moves; online, the outbox stamps
        // the move, or says why not.
        let stamp = if self.demo {
            Stamp {
                session_id: 0,
                created: Instant::now(),
            }
        } else {
            sender.stamp(online.world())?
        };
        ensure!(
            inventory.received() && !inventory.stale(),
            "Wait for a current inventory snapshot"
        );
        let trade_slots = online
            .world()
            .exchange()
            .map_or(0, eq_client_core::world::Exchange::trade_slots);
        ensure!(
            slot.is_equipment()
                || slot.is_carried()
                || slot == InventorySlot::CURSOR
                || (slot.is_personal_bank() && self.bank_open(online.world()))
                || (slot.is_trade() && slot.0 - 3000 < i32::from(trade_slots))
                || (slot.is_world() && online.world().container().is_some()),
            "This slot is view only"
        );
        let cursor_item = inventory.items().get(&InventorySlot::CURSOR);
        let (from, to, quantity, to_cursor) = if let Some(item) = cursor_item {
            ensure!(
                slot != InventorySlot::CURSOR,
                "Choose a destination for the cursor item"
            );
            let quantity =
                if let Some(destination) = inventory.items().get(&slot).filter(|other| {
                    other.details.id == item.details.id && item.stack_count.is_some()
                }) {
                    let free = destination
                        .rules
                        .stack_size
                        .saturating_sub(destination.stack_count.unwrap_or(0));
                    let amount = item.stack_count.unwrap_or(0).min(free);
                    MoveQuantity::Count(
                        NonZeroU32::new(amount)
                            .context("This stack is full or its capacity is unknown")?,
                    )
                } else {
                    MoveQuantity::Whole
                };
            (InventorySlot::CURSOR, slot, quantity, false)
        } else {
            ensure!(
                slot != InventorySlot::CURSOR,
                "The cursor is empty; choose an item to pick up"
            );
            let item = inventory
                .items()
                .get(&slot)
                .context("Choose an item to pick up")?;
            self.actions.message = format!("Picking up {}", item.details.name);
            (
                slot,
                InventorySlot::CURSOR,
                split.map_or(MoveQuantity::Whole, MoveQuantity::Count),
                true,
            )
        };
        let revision = inventory.revision();
        let actor = self.actor(online)?;
        let request = stamp.on(InventoryMove {
            sequence: None,
            revision,
            from,
            to,
            quantity,
        });
        let update = inventory.plan_move(&request.command, actor)?;
        if self.demo {
            // The offline demo settles the move itself, as the server would.
            let mut after = inventory.clone();
            after.apply(update.clone());
            self.demo_news.push(update);
            self.actions.message = if after.items().contains_key(&InventorySlot::CURSOR) {
                "Item is on the cursor; choose a destination".into()
            } else {
                "Item placed locally (offline demo)".into()
            };
        } else {
            online.queue_inventory_move(request, actor, sender)?;
            self.actions.pending = Some((stamp.session_id, revision, to_cursor));
            self.actions.message = if to_cursor {
                "Picking item up onto cursor".into()
            } else {
                "Placing cursor item".into()
            };
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
