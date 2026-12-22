//! How many of something one merchant trade takes, and why one doesn't go.
//! The rules read what the server listed and what the player holds. What a
//! ware costs is the installed client's rule, so the caller prices it.
use super::{Asked, ClientWorld, Goods};
use crate::inventory::{InventoryItem, InventorySlot};
use crate::no_drop::is_no_drop;
use std::collections::BTreeMap;

/// Why a merchant trade doesn't go. The Titanium program's buy (0x53826a,
/// read R49-35 a) passes over some cases silently and says others in its
/// own lines; the rest are this client's own guards, in its words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TradeRefused {
    /// The program says nothing: an action pending, no merchant, no ware.
    Silent,
    /// Something on the cursor: line 0x2164, colour 0x114.
    CursorItem,
    /// A sale while an ability reply is outstanding names the merchant.
    SaleHeld,
    /// The coins don't cover one of the ware: line 0x2f1c, colour 0x111.
    Short(u32),
    /// This client's own words.
    Words(&'static str),
}

impl From<&'static str> for TradeRefused {
    fn from(words: &'static str) -> Self {
        Self::Words(words)
    }
}

/// A container with anything inside: selling it would sell its contents too, and
/// the official client asks for it to be emptied first.
pub fn holds_items(item: &InventoryItem, items: &BTreeMap<InventorySlot, InventoryItem>) -> bool {
    item.bag_slots > 0
        && (0..10)
            .filter_map(|index| item.slot.child(index))
            .any(|child| items.contains_key(&child))
}

impl ClientWorld {
    /// The most of `chosen` one trade with the open merchant takes now;
    /// `price` turns a ware's listed price into what one costs the player.
    ///
    /// Uses decoded bounds only. An unknown stack limit permits one, and a
    /// non-stackable (including charged) item is one item, not its charges.
    ///
    /// # Errors
    /// Refuses a trade that can't go at all, with what the player is told.
    pub fn trade_limit(
        &self,
        chosen: Goods,
        price: impl FnOnce(u32) -> u32,
    ) -> Result<u32, TradeRefused> {
        // The program's buy, in its order (read R49-35 a): pending, no
        // merchant or no ware, then the cursor, then the coins. It has no
        // room check: the server says when the item doesn't fit.
        let buying = matches!(chosen, Goods::Ware(_));
        if self.ability_reply_pending() {
            return Err(if buying {
                TradeRefused::Silent
            } else {
                TradeRefused::SaleHeld
            });
        }
        if self.requests().get(Asked::Trade).is_some() {
            return Err(if buying {
                TradeRefused::Silent
            } else {
                "Wait for the pending merchant result".into()
            });
        }
        if !self.in_world() || self.merchant().is_none() {
            return Err(if buying {
                TradeRefused::Silent
            } else {
                "Open the merchant again".into()
            });
        }
        if let Goods::Ware(slot) = chosen
            && self
                .merchant()
                .is_none_or(|open| !open.stock.contains_key(&slot))
        {
            return Err(TradeRefused::Silent);
        }
        let inventory = self.inventory();
        if !inventory.received() || inventory.stale() || self.inventory_moves_pending() {
            return Err("Wait for current inventory before trading".into());
        }
        if inventory.items().contains_key(&InventorySlot::CURSOR) {
            return Err(if buying {
                TradeRefused::CursorItem
            } else {
                "Place the cursor item before trading".into()
            });
        }
        let limit = match chosen {
            Goods::Ware(slot) => {
                let open = self.merchant().ok_or(TradeRefused::Silent)?;
                let ware = open.stock.get(&slot).ok_or(TradeRefused::Silent)?;
                let mut limit = if ware.item.stack_count.is_some() {
                    ware.item.rules.stack_size.max(1)
                } else {
                    1
                };
                // Zero supplies no finite stock bound. Positive counts (also
                // large sentinel values) can only tighten the decoded stack bound.
                if ware.quantity > 0 {
                    limit = limit.min(ware.quantity);
                }
                let purse = self
                    .coins()
                    .ok_or("Wait for current coins before buying")?
                    .total_copper();
                let unit = price(ware.price);
                if unit > 0 {
                    limit = limit.min(u32::try_from(purse / u64::from(unit)).unwrap_or(u32::MAX));
                    limit = limit.min(u32::MAX / unit);
                }
                // Not even one: the program's line for a quantity of one.
                if limit == 0 {
                    return Err(TradeRefused::Short(slot));
                }
                limit
            }
            Goods::Carried(slot) => {
                if !InventorySlot(slot).is_carried() {
                    return Err("Choose a carried item to sell".into());
                }
                let item = inventory
                    .items()
                    .get(&InventorySlot(slot))
                    .ok_or("Choose a current carried item")?;
                // A zero quote does not refuse a sale. Keep the decoded item
                // eligibility checks separate and let the server decide the result.
                if is_no_drop(item) {
                    return Err("The merchant will not buy NO DROP items.".into());
                }
                if holds_items(item, inventory.items()) {
                    return Err("Empty the bag before selling it.".into());
                }
                item.stack_count.unwrap_or(1)
            }
        };
        if limit == 0 {
            Err("You do not have enough coins or items for that trade".into())
        } else {
            Ok(limit)
        }
    }
}
