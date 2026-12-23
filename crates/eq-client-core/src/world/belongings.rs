//! News about what the player owns and trades: the inventory and its
//! moves, item uses, coins, the corpse being looted, the merchant and the
//! give window.
use super::{Asked, Changes, ClientWorld, Ignored, Notice, Reply, item_choice::Named, trade};
use crate::{
    exchange::ExchangeUpdate, inventory::InventoryUpdate, loot::LootUpdate,
    merchant::MerchantUpdate,
};
use std::time::Instant;

/// What the player has put in an open give or trade window.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Offering {
    items: Vec<(crate::inventory::InventorySlot, u32, Option<u32>)>,
    coins: crate::Coins,
}

impl ClientWorld {
    /// The nearest banker the player can use from where the world has them:
    /// none while they are dead or out of the world. Whether the bank is open
    /// follows from this alone, so a step or a banker's leaving closes it in
    /// the frame the world hears of it.
    #[must_use]
    pub fn banker_in_reach(&self) -> Option<&crate::SpawnState> {
        if !self.connected || self.is_dead() || self.session_id.is_none() {
            return None;
        }
        let here = self.player()?.position;
        let distance =
            |at: crate::WorldPosition| (here.x - at.x).hypot(here.y - at.y).hypot(here.z - at.z);
        self.spawns()
            .values()
            .map(|spawn| &spawn.state)
            .filter(|spawn| crate::inventory::banker_in_range(here, spawn))
            .min_by(|a, b| distance(a.position).total_cmp(&distance(b.position)))
    }

    /// The inventory changed; what equipped items give may change with it.
    pub(super) fn inventory_news(&mut self, update: &InventoryUpdate, changes: &mut Changes) {
        self.inventory_moves.interrupt();
        self.inventory.apply(update.clone());
        self.follow_slots(&Named::by(update));
        changes.inventory = true;
        self.refresh_item_hp();
    }

    /// The server's word on an item use the player asked for.
    pub(super) fn item_used(
        &self,
        (session_id, request_id): (u64, u64),
        (error, string_id): (Option<&String>, Option<u32>),
        changes: &mut Changes,
    ) {
        if self.connected {
            // A refusal the program words itself is said in the chat, as
            // the program says it, and not a second time by the inventory.
            let spoken = match (error, string_id) {
                (Some(reason), Some(string_id)) => {
                    changes.notices.push(Notice::ItemUseRefused {
                        reason: reason.clone(),
                        string_id: Some(string_id),
                    });
                    true
                }
                _ => false,
            };
            changes.replies.push(Reply::ItemUse {
                session_id,
                request_id,
                error: error.cloned(),
                present_error: !spoken,
            });
        } else {
            changes.ignore(self.unlinked().unwrap_or(Ignored::Unexpected));
        }
    }

    /// The session's local result for a loot request: only the exact one that
    /// waits takes it, and a refusal is told once.
    pub(super) fn loot_request_result(
        &mut self,
        session_id: u64,
        created: Option<Instant>,
        request: crate::loot::LootRequest,
        status: &crate::loot::LootRequestStatus,
        now: Instant,
        changes: &mut Changes,
    ) {
        if self.connected {
            if let Some(reason) = self.loot_disposed(request, (session_id, created), status, now) {
                changes.replies.push(Reply::LootRefused { request, reason });
            }
        } else {
            changes.ignore(self.unlinked().unwrap_or(Ignored::Unexpected));
        }
    }

    /// News of the corpse being looted.
    pub(super) fn loot_news(&mut self, update: &LootUpdate, now: Instant, changes: &mut Changes) {
        if self.zone.trade.loot(update) {
            // The native server-reply handler clears the loot target,
            // never the earlier local request (0x52b026, read6.698).
            let clears_target =
                crate::generations::dialect(self.generation).loot_reply_clears_target;
            if clears_target && matches!(update, LootUpdate::Closed) {
                self.select_target(None);
            }
            changes.trade = true;
            changes.notices.extend(trade::loot_notice(update));
            // Granted or refused, the opening is answered.
            if let LootUpdate::Opened { .. } = update {
                self.requests.end(Asked::Corpse);
            }
            // Each answers the request for that place. A receipt says
            // nothing of delivery and asks for no other item; a granted
            // item is still on its way.
            match update {
                LootUpdate::Taken {
                    place,
                    accepted: true,
                } => self.requests.loot_granted(*place, now),
                LootUpdate::Taken { place, .. } | LootUpdate::Acknowledged { place } => {
                    self.requests.loot_answered(*place);
                }
                _ => (),
            }
            if let LootUpdate::Taken { place, accepted } = update {
                changes.replies.push(Reply::LootTaken {
                    place: *place,
                    accepted: *accepted,
                });
            }
            if let LootUpdate::Acknowledged { place } = update {
                changes.replies.push(Reply::LootReceived { place: *place });
            }
        } else {
            // The window the server closes may be closed here already.
            changes.ignore(match update {
                LootUpdate::Closed => Ignored::ByDesign,
                _ => self.out_of_phase().unwrap_or(Ignored::Unexpected),
            });
        }
    }

    /// News of the merchant's stock and the player's trades with them.
    pub(super) fn merchant_news(&mut self, update: &MerchantUpdate, changes: &mut Changes) {
        let zone = &mut self.zone;
        let named = |id: u16| {
            zone.spawns
                .get(&id)
                .map(|spawn| crate::entities::display_name(&spawn.state.name))
                .unwrap_or_default()
        };
        if zone
            .trade
            .merchant(update, self.merchant_revision.wrapping_add(1), named)
        {
            match update {
                MerchantUpdate::Opened { .. }
                | MerchantUpdate::Item(_)
                | MerchantUpdate::Removed { .. }
                | MerchantUpdate::Closed => {
                    self.merchant_revision = self.merchant_revision.wrapping_add(1);
                }
                MerchantUpdate::Bought { .. } | MerchantUpdate::Sold { .. } => (),
            }
            changes.trade = true;
            changes.notices.extend(trade::merchant_notice(update));
        } else {
            changes.ignore(match update {
                MerchantUpdate::Closed => Ignored::ByDesign,
                _ => self.out_of_phase().unwrap_or(Ignored::Unexpected),
            });
        }
    }

    /// News of the give window the player asked for.
    pub(super) fn exchange_news(&mut self, update: &ExchangeUpdate, changes: &mut Changes) {
        if self.zone.trade.exchange(update) {
            changes.trade = true;
            if trade::uses_titanium_trade_rules(self.generation)
                && let ExchangeUpdate::Offered { item, .. } = update
                && let Some(exchange) = self.zone.trade.exchange.as_ref()
                && exchange.partner == crate::exchange::Partner::Player
                && let Some(partner) = self.spawn(exchange.with)
            {
                changes.notices.push(Notice::TradeItemOffered {
                    partner: crate::entities::display_name(&partner.state.name),
                    item: item.details.name.clone(),
                });
            }
            // Policy reasons are reported once by the exchange owner.
            if let ExchangeUpdate::Busy { reason, .. } = update
                && !matches!(reason, Some(0x62 | 0x63))
            {
                changes
                    .notices
                    .push(Notice::GiveRefused("They are busy".into()));
            }
        } else {
            changes.ignore(match update {
                ExchangeUpdate::Finished | ExchangeUpdate::Cancelled { .. } => Ignored::ByDesign,
                _ => self.out_of_phase().unwrap_or(Ignored::Unexpected),
            });
        }
    }

    /// What the player has put in the open window: the items in its slots
    /// and the coins given.
    pub(super) fn offering(&self) -> Offering {
        if self.zone.trade.exchange.is_none() {
            return Offering::default();
        }
        Offering {
            items: self
                .inventory()
                .items()
                .iter()
                .filter(|(slot, _)| slot.is_in_trade())
                .map(|(slot, item)| (*slot, item.details.id, item.stack_count))
                .collect(),
            coins: self.wallet.given,
        }
    }

    /// Anything the player put in undoes both sides' Give or Trade clicks,
    /// as servers undo them (`EQEmu`'s `Trade::AddEntity` and coin moves).
    pub(super) fn reconsider(&mut self, before: &Offering) {
        if *before != self.offering()
            && let Some(exchange) = self.zone.trade.exchange.as_mut()
        {
            exchange.undo_clicks();
        }
    }
}
