//! Things the server puts among the player's own, in places a click has just
//! emptied or filled: step by step, so that what comes of each shows.
use crate::{Actor, CURSOR, holds_items, player::Player};
use eq_client_core::{
    ClientCommand,
    inventory::{InventorySlot, MoveQuantity},
    merchant::MerchantCommand,
    world::{Goods, Request},
};

impl Actor<'_> {
    /// Opens the nearest shop and says whose it is.
    pub fn open_shop(&mut self, player: &mut Player) -> Option<u16> {
        let own = player.world.player()?.position;
        let (distance, merchant_id) = player
            .world
            .spawns()
            .values()
            .map(|spawn| &spawn.state)
            .filter(|spawn| spawn.class == Some(41))
            .map(|spawn| {
                let at = spawn.position;
                ((own.x - at.x).hypot(own.y - at.y), spawn.spawn_id)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .filter(|found| found.0 < 100.0)?;
        let (own_id, stamp) = (player.own(), player.stamp());
        player.send(ClientCommand::Merchant(stamp.on(MerchantCommand::Shop {
            merchant_id,
            own_id,
            open: true,
        })));
        player.world.asked(stamp, Request::OpenShop { merchant_id });
        let open = player.until("", 5.0, |player| {
            player
                .world
                .merchant()
                .is_some_and(|open| open.merchant_id == merchant_id)
                .then_some(())
        });
        if open.is_none() {
            self.tally
                .count(format!("the shop at {distance:.0} did not open"));
            return None;
        }
        player.rest(0.5);
        Some(merchant_id)
    }

    pub fn close_shop(player: &mut Player, merchant_id: u16) {
        let (own_id, stamp) = (player.own(), player.stamp());
        player.send(ClientCommand::Merchant(stamp.on(MerchantCommand::Shop {
            merchant_id,
            own_id,
            open: false,
        })));
        player.world.close_shop();
        player.rest(0.3);
    }

    /// Buys, and waits for the merchant's answer.
    pub fn buy(&mut self, player: &mut Player, merchant_id: u16, slot: u32, quantity: u32) -> bool {
        let (own_id, stamp) = (player.own(), player.stamp());
        player.send(ClientCommand::Merchant(stamp.on(MerchantCommand::Buy {
            merchant_id,
            own_id,
            slot,
            quantity,
        })));
        let goods = Goods::Ware(slot);
        player.world.asked(
            stamp,
            Request::Trade {
                merchant_id,
                goods,
                quantity,
            },
        );
        let answered = player
            .until("", 8.0, |player| {
                (!player.world.trade_pending()).then_some(())
            })
            .is_some();
        player.rest(0.4);
        answered
    }

    /// A ware of the open shop: one that stacks, or one that does not.
    pub fn ware(player: &Player, stacks: bool) -> Option<u32> {
        let open = player.world.merchant()?;
        open.stock
            .iter()
            .filter(|(_, ware)| (ware.item.rules.stack_size > 1) == stacks)
            .filter(|(_, ware)| ware.item.bag_slots == 0)
            .min_by_key(|(_, ware)| ware.price)
            .map(|(slot, _)| *slot)
    }

    /// The places the server looks through for a free one, in its order
    /// (`InventoryProfile::FindFreeSlot`).
    fn order(player: &Player) -> Vec<InventorySlot> {
        let items = player.world.inventory().items();
        let main = (22..=29).map(InventorySlot);
        let cells = (22..=29)
            .filter_map(|at| items.get(&InventorySlot(at)))
            .flat_map(|bag| (0..bag.bag_slots).filter_map(|cell| bag.slot.child(cell)));
        main.chain(cells).collect()
    }

    /// Empties the first place the server would use, into the bank.
    fn empty_first(&mut self, player: &mut Player) -> Option<InventorySlot> {
        let order = Self::order(player);
        let (from, to) = {
            let items = player.world.inventory().items();
            let from = order.iter().copied().find(|slot| {
                items
                    .get(slot)
                    .is_none_or(|item| item.bag_slots == 0 && !holds_items(item, items))
            })?;
            let mut bank = (2000..=2007).map(InventorySlot).chain(
                (2000..=2007)
                    .filter_map(|at| items.get(&InventorySlot(at)))
                    .filter(|bag| bag.rules.bag_size == 4)
                    .flat_map(|bag| (0..bag.bag_slots).filter_map(|cell| bag.slot.child(cell))),
            );
            (from, bank.find(|slot| !items.contains_key(slot))?)
        };
        if player.world.inventory().items().contains_key(&from) {
            player.move_item(from, CURSOR, MoveQuantity::Whole).ok()?;
            player.rest(0.4);
            player.move_item(CURSOR, to, MoveQuantity::Whole).ok()?;
            player.rest(2.5);
        }
        Some(from)
    }

    /// Tells whether the inventory is still usable after a scene.
    pub fn scene(&mut self, player: &mut Player, name: &str) {
        let stale = player.world.inventory().stale();
        let what = if stale { "NOT USABLE" } else { "usable" };
        println!("SCENE {}: {name}: the inventory is {what}", self.name);
        self.tally.count(format!("scene {name}: {what}"));
        self.agrees(player, "after a scene");
    }

    /// Buys into a place just emptied, then onto a stack just moved, then
    /// puts a full bag down and takes it up at once. True if the inventory
    /// is still usable.
    pub fn arrivals(&mut self, player: &mut Player, which: usize) -> bool {
        if !self.free_hand(player) {
            return true;
        }
        match which {
            0 => {
                let Some(first) = self.empty_first(player) else {
                    self.tally.count("scene: nothing to empty");
                    return true;
                };
                let Some(shop) = self.open_shop(player) else {
                    return true;
                };
                if let Some(ware) = Self::ware(player, false).or_else(|| Self::ware(player, true)) {
                    println!("SCENE {}: {first:?} is empty, buys ware {ware}", self.name);
                    self.buy(player, shop, ware, 1);
                    self.scene(player, "bought into an emptied place");
                }
                Self::close_shop(player, shop);
            }
            1 => {
                let Some(first) = self.empty_first(player) else {
                    self.tally.count("scene: nothing to empty");
                    return true;
                };
                let Some(shop) = self.open_shop(player) else {
                    return true;
                };
                let ware = Self::ware(player, true);
                if let Some(ware) = ware {
                    self.buy(player, shop, ware, 3);
                }
                Self::close_shop(player, shop);
                let to = Self::order(player)
                    .into_iter()
                    .rfind(|slot| !player.world.inventory().items().contains_key(slot));
                let (Some(ware), Some(to)) = (ware, to) else {
                    return !player.world.inventory().stale();
                };
                println!(
                    "SCENE {}: the stack goes from {first:?} to {to:?}",
                    self.name
                );
                let moved = player.move_item(first, CURSOR, MoveQuantity::Whole).is_ok() && {
                    player.rest(0.4);
                    player.move_item(CURSOR, to, MoveQuantity::Whole).is_ok()
                };
                if !moved {
                    self.free_hand(player);
                    return !player.world.inventory().stale();
                }
                player.rest(2.5);
                let Some(shop) = self.open_shop(player) else {
                    return true;
                };
                self.buy(player, shop, ware, 3);
                self.scene(player, "bought onto a moved stack");
                Self::close_shop(player, shop);
            }
            _ => {
                let found = {
                    let items = player.world.inventory().items();
                    let bag = (22..=29).map(InventorySlot).find(|slot| {
                        items
                            .get(slot)
                            .is_some_and(|bag| bag.bag_slots > 0 && holds_items(bag, items))
                    });
                    bag
                };
                let Some(from) = found else {
                    self.tally.count("scene: no full bag");
                    return true;
                };
                let taken = player.move_item(from, CURSOR, MoveQuantity::Whole).is_ok();
                player.rest(1.0);
                if taken {
                    // Down, up and down again, faster than the answer.
                    for (one, other) in [(CURSOR, from), (from, CURSOR), (CURSOR, from)] {
                        if let Err(error) = player.move_item(one, other, MoveQuantity::Whole) {
                            self.tally.count(format!("scene, client: {error}"));
                        }
                    }
                    player.rest(1.5);
                }
                self.scene(player, "a full bag put down, up and down");
            }
        }
        !player.world.inventory().stale()
    }
}
