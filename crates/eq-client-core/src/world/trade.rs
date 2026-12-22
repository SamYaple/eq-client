//! Looting a corpse, trading with a merchant and handing items to another
//! character: what the player opened, and what the server listed in it.
use super::Notice;
use crate::{
    exchange::{ExchangeUpdate, Partner},
    inventory::InventoryItem,
    loot::{LootResponse, LootUpdate},
    merchant::{MerchantItem, MerchantUpdate},
};
use std::collections::{BTreeMap, BTreeSet};

/// Whether the verified Titanium player-trade readiness and item-notice
/// rules apply. Other generations retain their existing behavior.
pub const fn uses_titanium_trade_rules(generation: crate::GameDialect) -> bool {
    // Titanium eqgame.exe: send 0x569e4e, receive 0x454380;
    // 0x454384 compares byte +4, leaving the remaining padding unchecked.
    crate::generations::dialect(generation).verified_trade_rules
}

/// A corpse the player is looting.
#[derive(Clone, Debug, PartialEq)]
pub struct Loot {
    /// The corpse.
    pub corpse_id: u16,
    /// Its name as the player saw it when they opened it.
    pub name: String,
    /// Whether the server granted this corpse's opening request. This does
    /// not require an item or a completed listing, and proves no delivery.
    pub granted: bool,
    /// Its items, by their place on the corpse, from 0.
    pub items: BTreeMap<u16, InventoryItem>,
    /// Whether the server has listed every item.
    pub listed: bool,
}

/// Which reply can advance the client's existing automatic loot loop.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LootContinuation {
    /// Preserve the Titanium path driven by its existing item result.
    TakenReply,
    /// Receipt retires a view only. Automatic continuation is not established.
    Manual,
}

impl LootContinuation {
    /// The client generation's established loot continuation policy.
    pub(super) const fn of(generation: crate::GameDialect) -> Self {
        if crate::generations::dialect(generation).loot_continues_on_reply {
            Self::TakenReply
        } else {
            Self::Manual
        }
    }

    /// Whether the existing automatic loop has a supported reply boundary.
    #[must_use]
    pub const fn automatic(self) -> bool {
        matches!(self, Self::TakenReply)
    }
}

/// What the player buys from a merchant or sells to one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Goods {
    /// One of the merchant's wares, by list slot.
    Ware(u32),
    /// One of the player's carried items, by its place.
    Carried(i32),
}

/// A merchant the player is trading with.
#[derive(Clone, Debug, PartialEq)]
pub struct Merchant {
    /// The merchant.
    pub merchant_id: u16,
    /// Their name as the player saw it when the shop opened.
    pub name: String,
    /// What they sell, by list slot.
    pub stock: BTreeMap<u32, MerchantItem>,
    /// The price rate the server gave when the merchant opened, which the
    /// official client works a sale's offer out with (inferred: `EQEmu`
    /// sends one over what it pays per copper of an item's price).
    pub rate: f32,
}

impl Merchant {
    /// What this merchant pays for a carried item sold to them, in copper,
    /// as `EQEmu`'s merchants pay (three sales checked against the purse at
    /// a neutral merchant): its price times how many are sold (a charged
    /// item counts as one), times the merchant's modifier, then times 0.95,
    /// each product cut to whole copper. None without the item's price or
    /// a usable rate. Whether a server type's merchants pay so is the session's
    /// `Capability::MerchantOffers`.
    #[must_use]
    pub fn offer(&self, item: &InventoryItem) -> Option<u32> {
        offer(
            item.details.price?,
            item.stack_count.unwrap_or(1).max(1),
            self.rate,
        )
    }
}

/// What `EQEmu` pays for `count` of an item of this price, mirroring its
/// `Handle_OP_ShopPlayerSell`: the price times the count, times the
/// merchant's modifier, stored into whole copper, then times 0.95 and
/// stored again, each product in `f32` as the server's, so a fraction is
/// always cut and never rounded up. The modifier is 1 / (0.95 x the rate
/// the merchant opened with), exactly one at neutral standing; away from
/// it, recovering it from the `f32` rate can miss by a copper where a
/// product lands within a hair of a whole copper. None for a rate that
/// prices nothing or a price too large to count.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)] // The server's own f32 products and whole-copper stores.
fn offer(price: u32, count: u32, rate: f32) -> Option<u32> {
    const BUY_COST: f32 = 0.95;
    if !(rate.is_finite() && rate > 0.0) {
        return None;
    }
    let modifier = 1.0 / (BUY_COST * rate);
    let worth = (price.checked_mul(count)? as f32 * modifier) as u32;
    Some((worth as f32 * BUY_COST) as u32)
}

/// Who asked for a give or trade window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asker {
    /// The player: what they hold on the cursor goes in when the window
    /// opens.
    Player,
    /// Another player, whose request the session took.
    Partner,
}

/// A give or trade window the player asked for, or has open.
#[derive(Clone, Debug, PartialEq)]
pub struct Exchange {
    /// The character on the other side.
    pub with: u16,
    /// Who they are, which decides the window.
    pub partner: Partner,
    /// How many trade slots the window has.
    pub slots: u8,
    /// Whether their answer has opened the window.
    pub open: bool,
    /// Who asked for it.
    pub asker: Asker,
    /// Whether the player clicked Give or Trade since anything put in last
    /// undid it.
    pub given: bool,
    /// Whether the other player clicked Trade since anything put in last
    /// undid it.
    pub partner_accepted: bool,
    /// What the other player put in, by their trade slot (0 to 7).
    pub theirs: BTreeMap<u8, InventoryItem>,
    /// Their trade slots holding an item in a record layout the session
    /// doesn't read yet: taken, with what fills them unknown.
    pub unread: BTreeSet<u8>,
}

impl Exchange {
    /// A window the player asked for, before the answer.
    #[must_use]
    pub const fn asked(with: u16, partner: Partner) -> Self {
        Self {
            with,
            partner,
            slots: partner.slots(),
            open: false,
            asker: Asker::Player,
            given: false,
            partner_accepted: false,
            theirs: BTreeMap::new(),
            unread: BTreeSet::new(),
        }
    }

    /// How many trade slots the player may fill now: none until the window
    /// opens.
    #[must_use]
    pub const fn trade_slots(&self) -> u8 {
        if self.open { self.slots } else { 0 }
    }

    /// Anything put in undoes both sides' clicks, as servers undo them.
    pub(super) const fn undo_clicks(&mut self) {
        self.given = false;
        self.partner_accepted = false;
    }
}

/// The loot, merchant and give windows the player opened, as the server
/// fills them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Trade {
    pub loot: Option<Loot>,
    pub merchant: Option<Merchant>,
    pub(super) merchant_slots: BTreeMap<u32, u64>,
    pub exchange: Option<Exchange>,
}

impl Trade {
    /// Follows the server's word on the corpse being looted; the session
    /// adds the coins it handed over to the purse. False when no corpse is
    /// open.
    pub(super) fn loot(&mut self, update: &LootUpdate) -> bool {
        let Some(loot) = self.loot.as_mut() else {
            return false;
        };
        match update {
            LootUpdate::Opened { response, .. } => {
                if matches!(response, LootResponse::Normal) {
                    loot.granted = true;
                } else {
                    self.loot = None;
                }
            }
            LootUpdate::Item { place, item } => {
                loot.items.insert(*place, (**item).clone());
            }
            LootUpdate::Listed { corpse_id } => {
                if *corpse_id == loot.corpse_id {
                    loot.listed = true;
                }
            }
            LootUpdate::Taken { place, accepted } => {
                if *accepted {
                    loot.items.remove(place);
                }
            }
            // Receipt retires the official client's view, not inventory or
            // successful delivery. Refusal may still follow this echo.
            LootUpdate::Acknowledged { place } => {
                loot.items.remove(place);
            }
            LootUpdate::Closed => self.loot = None,
        }
        true
    }

    /// Follows the server's word on the merchant: it opens the window,
    /// answering the player's request, or refuses; the stock and the close
    /// are news of the merchant open. The session takes a purchase's price
    /// from the purse. False when the news is of no open merchant.
    pub(super) fn merchant(
        &mut self,
        update: &MerchantUpdate,
        revision: u64,
        name: impl FnOnce(u16) -> String,
    ) -> bool {
        if let MerchantUpdate::Opened {
            merchant_id,
            accepted,
            rate,
        } = update
        {
            // Only the server's answer opens a merchant; a request it
            // ignores, as one out of its range, opens nothing.
            self.merchant_slots.clear();
            self.merchant = accepted.then(|| Merchant {
                merchant_id: *merchant_id,
                name: name(*merchant_id),
                stock: BTreeMap::new(),
                rate: *rate,
            });
            return true;
        }
        let Some(merchant) = self.merchant.as_mut() else {
            return false;
        };
        match update {
            MerchantUpdate::Item(entry) => {
                // Replaying exactly the same received record preserves the row.
                // A changed record gets a new stamp even if it later changes back.
                if merchant.stock.get(&entry.slot) != Some(entry.as_ref()) {
                    self.merchant_slots.insert(entry.slot, revision);
                }
                merchant.stock.insert(entry.slot, (**entry).clone());
            }
            MerchantUpdate::Removed { slot } => {
                self.merchant_slots.remove(slot);
                merchant.stock.remove(slot);
            }
            MerchantUpdate::Closed => {
                self.merchant_slots.clear();
                self.merchant = None;
            }
            // The session moves the purse and the inventory.
            MerchantUpdate::Opened { .. }
            | MerchantUpdate::Bought { .. }
            | MerchantUpdate::Sold { .. } => (),
        }
        true
    }
}

impl Trade {
    /// Follows the server's word on a give or trade window, and the
    /// session's on another player's request it took. False when the news
    /// is not about the window the player has.
    pub(super) fn exchange(&mut self, update: &ExchangeUpdate) -> bool {
        if let ExchangeUpdate::Taken { from } = update {
            let Ok(with) = u16::try_from(*from) else {
                return false;
            };
            self.exchange = Some(Exchange {
                open: true,
                asker: Asker::Partner,
                ..Exchange::asked(with, Partner::Player)
            });
            return true;
        }
        let Some(exchange) = self.exchange.as_mut() else {
            return false;
        };
        match update {
            ExchangeUpdate::Opened { with } if u32::from(exchange.with) == *with => {
                exchange.open = true;
            }
            ExchangeUpdate::Offered { index, item } => {
                exchange.unread.remove(index);
                exchange.theirs.insert(*index, (**item).clone());
                exchange.undo_clicks();
            }
            ExchangeUpdate::Unread { index, .. } => {
                exchange.theirs.remove(index);
                exchange.unread.insert(*index);
                exchange.undo_clicks();
            }
            ExchangeUpdate::Withdrawn { index } => {
                exchange.theirs.remove(index);
                exchange.unread.remove(index);
                exchange.undo_clicks();
            }
            // The server undid both sides' clicks, or their coins changed,
            // which the session counts itself.
            ExchangeUpdate::AcceptsReset | ExchangeUpdate::Coins { .. } => exchange.undo_clicks(),
            ExchangeUpdate::Accepted { by } if u32::from(exchange.with) == *by => {
                exchange.partner_accepted = true;
            }
            ExchangeUpdate::Finished | ExchangeUpdate::Cancelled { .. } => self.exchange = None,
            ExchangeUpdate::Busy { by, .. } if u32::from(exchange.with) == *by => {
                self.exchange = None;
            }
            _ => return false,
        }
        true
    }
}

/// What an applied loot reply tells the player.
pub(super) fn loot_notice(update: &LootUpdate) -> Option<Notice> {
    match update {
        LootUpdate::Opened {
            response: LootResponse::Normal,
            coins,
        } => (coins.total_copper() > 0).then_some(Notice::LootCoins(*coins)),
        LootUpdate::Opened { response, .. } => Some(Notice::LootRefused(*response)),
        LootUpdate::Taken {
            accepted: false, ..
        } => Some(Notice::ItemRefused),
        _ => None,
    }
}

/// What an applied merchant reply tells the player.
pub(super) fn merchant_notice(update: &MerchantUpdate) -> Option<Notice> {
    matches!(
        update,
        MerchantUpdate::Opened {
            accepted: false,
            ..
        }
    )
    .then_some(Notice::ShopRefused)
}
