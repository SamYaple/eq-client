//! Merchant quantity intent. Holdings and transaction outcomes belong to the session.
use super::TradeState;
use crate::{
    online::OnlineState,
    outbox::{Outbox, Stamp},
};
use eq_client_core::{
    ClientCommand, WorldEvent, WorldUpdate,
    merchant::{MerchantCommand, MerchantUpdate},
    world::{
        Asked, ClientWorld, Goods, ItemChoice, Notice, Request, Stage, TradeNews, TradeRefused,
    },
};

/// What the player chose to buy or to sell. It stays theirs to act on while
/// that ware or that item is as it was, whatever else the shop's list or the
/// inventory takes in meanwhile.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Selection {
    session: u64,
    merchant: u16,
    pub(super) chosen: Goods,
    bound: Bound,
}

/// The ware in its place on the list, or the item in its slot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Bound {
    Ware(super::merchant::WareChoice),
    Item(ItemChoice),
}

#[cfg(test)]
mod tests;

impl Selection {
    pub(super) fn same_shop(self, world: &ClientWorld) -> bool {
        world.session_id() == Some(self.session)
            && world
                .merchant()
                .is_some_and(|open| open.merchant_id == self.merchant)
    }
    /// How many may go is asked again as it is sent ([`TradeState::submit_quantity`]).
    pub(crate) fn current(self, trade: &TradeState, world: &ClientWorld) -> bool {
        world.in_world()
            && self.same_shop(world)
            && trade.chosen() == Some(self.chosen)
            && match self.bound {
                Bound::Ware(ware) => ware.current(world),
                Bound::Item(item) => world.choice_stands(item),
            }
    }
}

/// Retains native caption inputs before the session's inventory deduction.
/// This conveys no success; only a matched positive received sale uses it.
#[derive(Clone, Debug)]
pub(super) struct SaleNotice {
    merchant: String,
    item: String,
    base: u32,
    rate: f32,
    prices: eq_client_assets::merchants::MerchantPrices,
}

/// What the merchant window says of the purchase or sale that waits.
pub(crate) fn merchant_status(world: &ClientWorld) -> Option<&'static str> {
    world.requests().get(Asked::Trade).map(|waiting| {
        if waiting.stage == Stage::Unanswered {
            "Outcome unknown"
        } else {
            "Waiting for merchant"
        }
    })
}

impl TradeState {
    /// Display a quote for the explicitly selected count, without changing
    /// holdings. An unread sale quote remains unknown.
    pub(crate) fn quantity_quote(&self, world: &ClientWorld, quantity: u32) -> Option<u32> {
        match self.chosen()? {
            Goods::Ware(slot) => self
                .ware_price(world, world.merchant()?.stock.get(&slot)?.price)
                .checked_mul(quantity),
            Goods::Carried(slot) => {
                let item = world
                    .inventory()
                    .items()
                    .get(&eq_client_core::inventory::InventorySlot(slot))?;
                if let Some(prices) = self.prices {
                    let rate = world.merchant()?.rate;
                    if prices.says_sale && (!rate.is_finite() || rate <= 0.0) {
                        return None;
                    }
                    return u32::try_from(prices.sale_total(
                        super::sale_base(prices, item)?,
                        rate,
                        quantity,
                    ))
                    .ok();
                }
                if !crate::outbox::offered(world, eq_client_core::Capability::MerchantOffers) {
                    return None;
                }
                let mut offered = item.clone();
                if offered.stack_count.is_some() {
                    offered.stack_count = Some(quantity);
                }
                world.merchant()?.offer(&offered)
            }
        }
    }

    pub(super) fn quantity_selection(&self, world: &ClientWorld) -> Option<Selection> {
        Some(Selection {
            session: world.session_id()?,
            merchant: world.merchant()?.merchant_id,
            chosen: self.chosen()?,
            bound: match self.chosen()? {
                Goods::Ware(slot) => Bound::Ware(super::merchant::WareChoice::read(world, slot)?),
                Goods::Carried(slot) => {
                    Bound::Item(world.choose_item(eq_client_core::inventory::InventorySlot(slot))?)
                }
            },
        })
    }

    /// Keeps a press on Buy or Sell until the moves before it have their
    /// results, which come in order and always come: until then nothing may
    /// be traded. False, holding nothing, where there is nothing to trade.
    pub(super) fn hold_press(&mut self, world: &ClientWorld, choice: Goods) -> bool {
        if !world.inventory_moves_pending() {
            return false;
        }
        self.chosen = Some(choice);
        self.changed();
        self.merchant_choice = self.quantity_selection(world);
        self.press_held = self.merchant_choice.is_some();
        self.press_held
    }

    /// The press kept, once nothing holds it any more. What was chosen is
    /// looked at again like any other press's.
    pub(super) fn held_press(&mut self, world: &ClientWorld) -> Option<super::Action> {
        if world.inventory_moves_pending() || !std::mem::take(&mut self.press_held) {
            return None;
        }
        Some(match self.chosen()? {
            Goods::Ware(_) => super::Action::BuyChosen,
            Goods::Carried(_) => super::Action::SellChosen,
        })
    }

    /// The most of these goods one trade takes, at the prices the window shows.
    pub(super) fn quantity_limit(
        &self,
        world: &ClientWorld,
        chosen: Goods,
    ) -> Result<u32, TradeRefused> {
        world.trade_limit(chosen, |listed| self.ware_price(world, listed))
    }

    /// Revalidate the exact selection immediately before its one submission.
    pub(super) fn submit_quantity(
        &mut self,
        online: &mut OnlineState,
        outbox: &Outbox,
        stamp: Stamp,
        selection: Selection,
        quantity: u32,
    ) -> Result<(), TradeRefused> {
        let world = online.world();
        if !selection.current(self, world) || selection.session != stamp.session_id {
            return Err("Merchant or inventory changed; choose the item again".into());
        }
        let limit = self.quantity_limit(world, selection.chosen)?;
        // The program's buy passes over a quantity below one silently.
        if quantity == 0 && matches!(selection.chosen, Goods::Ware(_)) {
            return Err(TradeRefused::Silent);
        }
        if quantity == 0 || quantity > limit {
            return Err("Choose a positive quantity within the current trade limit".into());
        }
        let own_id = world.player().ok_or("Enter the world first")?.spawn_id;
        let command = match selection.chosen {
            Goods::Ware(slot) => ClientCommand::Merchant(
                Stamp {
                    session_id: stamp.session_id,
                    created: stamp.created,
                }
                .on(MerchantCommand::Buy {
                    merchant_id: selection.merchant,
                    own_id,
                    slot,
                    quantity,
                }),
            ),
            Goods::Carried(slot) => ClientCommand::Merchant(
                Stamp {
                    session_id: stamp.session_id,
                    created: stamp.created,
                }
                .on(MerchantCommand::Sell {
                    merchant_id: selection.merchant,
                    own_id,
                    slot,
                    quantity,
                }),
            ),
        };
        if outbox.send(world, command).is_ok() {
            self.merchant_sale = (|| {
                let Goods::Carried(slot) = selection.chosen else {
                    return None;
                };
                let prices = self.prices.filter(|prices| prices.says_sale)?;
                let item = world
                    .inventory()
                    .items()
                    .get(&eq_client_core::inventory::InventorySlot(slot))?;
                let base = super::sale_base(prices, item)?;
                let rate = world.merchant()?.rate;
                if !rate.is_finite() || rate <= 0.0 {
                    return None;
                }
                Some(SaleNotice {
                    merchant: world
                        .merchant()
                        .and_then(|merchant| world.spawn(merchant.merchant_id))
                        .map(|spawn| eq_client_core::entities::display_name(&spawn.state.name))
                        .unwrap_or_default(),
                    item: item.details.name.clone(),
                    base,
                    rate,
                    prices,
                })
            })();
            online.asked(
                stamp,
                Request::Trade {
                    merchant_id: selection.merchant,
                    goods: selection.chosen,
                    quantity,
                },
            );
            self.changed();
        }
        Ok(())
    }

    /// Follows news the world accepted: `trade` is what it did to the
    /// purchase or sale that waited. Gives the line of a sale that went
    /// through, priced as the player saw it.
    pub(crate) fn merchant_news(
        &mut self,
        update: &WorldUpdate,
        trade: Option<TradeNews>,
    ) -> Option<Notice> {
        let update = match update {
            WorldUpdate::Game(WorldEvent::Merchant(update)) => Some(update),
            _ => None,
        };
        let answered = trade == Some(TradeNews::Answered);
        // A fresh explicit choice is required for the next transaction, and
        // at a shop that opens.
        if answered || matches!(update, Some(MerchantUpdate::Opened { .. })) {
            self.chosen = None;
            self.merchant_choice = None;
            self.changed();
        } else if trade.is_some() {
            self.changed();
        }
        let sale = self.merchant_sale.take_if(|_| answered)?;
        match update {
            Some(MerchantUpdate::Sold { slot, quantity, .. }) if *slot >= 0 && *quantity > 0 => {
                u32::try_from(sale.prices.sale_total(sale.base, sale.rate, *quantity))
                    .ok()
                    .map(|price| Notice::MerchantSold {
                        merchant: sale.merchant,
                        item: sale.item,
                        price: u64::from(price),
                        no_value: sale.base == 0,
                    })
            }
            _ => None,
        }
    }
}
