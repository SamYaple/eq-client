//! How many one merchant trade takes, and what keeps it from going.
use super::*;
use crate::{
    inventory::{InventoryItem, InventorySlot, InventoryUpdate},
    merchant::{MerchantItem, MerchantUpdate},
    world::{Goods, Request, TradeRefused, holds_items},
};
use eq_network_game::stamp::Stamp;

const WARE: Goods = Goods::Ware(3);
const CARRIED: Goods = Goods::Carried(23);

/// Five of a stack of up to 20, in a pack slot.
fn stack() -> InventoryItem {
    let mut item = chest();
    item.slot = InventorySlot(23);
    item.stack_count = Some(5);
    item.rules.stack_size = 20;
    item
}

fn stock(world: &mut ClientWorld, item: InventoryItem, quantity: u32) {
    let ware = MerchantItem {
        slot: 3,
        price: 10,
        quantity,
        item,
    };
    game(
        world,
        WorldEvent::Merchant(MerchantUpdate::Item(Box::new(ware))),
    );
}

fn purse(world: &mut ClientWorld, copper: u32) {
    game(world, WorldEvent::Coins(Coins::from_copper(copper)));
}

fn carry(world: &mut ClientWorld, update: InventoryUpdate) {
    game(world, WorldEvent::Inventory(update));
}

/// A player with 1000 copper and the stack, at a shop that sells the same.
fn shopping() -> ClientWorld {
    let mut world = admitted();
    carry(&mut world, InventoryUpdate::Snapshot(vec![stack()]));
    purse(&mut world, 1_000);
    game(
        &mut world,
        WorldEvent::Merchant(MerchantUpdate::Opened {
            merchant_id: 8,
            accepted: true,
            rate: 1.0,
        }),
    );
    stock(&mut world, stack(), 0);
    world
}

fn limit(world: &ClientWorld, goods: Goods) -> Result<u32, TradeRefused> {
    world.trade_limit(goods, |listed| listed)
}

#[test]
fn the_bounds_are_the_stack_the_stock_the_purse_and_one_for_charged_items() {
    let mut world = shopping();
    assert_eq!(limit(&world, WARE), Ok(20));
    assert_eq!(limit(&world, CARRIED), Ok(5));
    stock(&mut world, stack(), 4);
    assert_eq!(limit(&world, WARE), Ok(4));
    purse(&mut world, 29);
    assert_eq!(limit(&world, WARE), Ok(2));
    // The purse pays what the window asks, not what the server listed.
    assert_eq!(world.trade_limit(WARE, |listed| listed * 2), Ok(1));
    purse(&mut world, 9);
    assert_eq!(limit(&world, WARE), Err(TradeRefused::Short(3)));
    assert_eq!(world.trade_limit(WARE, |_| 0), Ok(4));
    purse(&mut world, 1_000);
    let mut unknown = stack();
    unknown.rules.stack_size = 0;
    stock(&mut world, unknown, u32::MAX);
    assert_eq!(limit(&world, WARE), Ok(1));
    let mut charged = stack();
    charged.stack_count = None;
    charged.charges = 10;
    charged.activation.maximum_charges = 10;
    stock(&mut world, charged, 10);
    assert_eq!(limit(&world, WARE), Ok(1));
}

#[test]
fn no_drop_full_bags_and_stale_inventory_are_not_offered() {
    let mut world = shopping();
    let mut item = stack();
    item.details.flags.push("NO DROP".into());
    carry(&mut world, InventoryUpdate::Set(vec![item.clone()]));
    assert_eq!(
        limit(&world, CARRIED),
        Err("The merchant will not buy NO DROP items.".into())
    );
    item.details.flags.clear();
    item.bag_slots = 2;
    let mut inside = item.clone();
    inside.slot = InventorySlot(23).child(0).unwrap();
    carry(&mut world, InventoryUpdate::Set(vec![item, inside.clone()]));
    let items = world.inventory().items();
    assert!(holds_items(&items[&InventorySlot(23)], items));
    assert!(!holds_items(&items[&inside.slot], items));
    assert_eq!(
        limit(&world, CARRIED),
        Err("Empty the bag before selling it.".into())
    );
    carry(&mut world, InventoryUpdate::Invalidated);
    assert_eq!(
        limit(&world, WARE),
        Err("Wait for current inventory before trading".into())
    );
}

#[test]
fn a_sale_takes_only_what_the_player_carries() {
    let mut world = shopping();
    for (slot, carried) in [(22, true), (300, true), (30, false), (13, false)] {
        let words = if carried {
            "Choose a current carried item"
        } else {
            "Choose a carried item to sell"
        };
        assert_eq!(limit(&world, Goods::Carried(slot)), Err(words.into()));
    }
    // A zero price does not refuse a sale: the server decides.
    let mut worthless = stack();
    worthless.details.price = Some(0);
    worthless.stack_count = None;
    carry(&mut world, InventoryUpdate::Set(vec![worthless]));
    assert_eq!(limit(&world, CARRIED), Ok(1));
}

#[test]
fn a_buy_is_refused_in_the_programs_order() {
    let mut world = shopping();
    // A ware the merchant no longer lists passes silently (read R49-35 a).
    assert_eq!(limit(&world, Goods::Ware(99)), Err(TradeRefused::Silent));
    // Something on the cursor comes before the coins; selling keeps this
    // client's words for it.
    let mut held = stack();
    held.slot = InventorySlot::CURSOR;
    carry(&mut world, InventoryUpdate::Set(vec![held]));
    purse(&mut world, 1);
    assert_eq!(limit(&world, WARE), Err(TradeRefused::CursorItem));
    assert_eq!(
        limit(&world, CARRIED),
        Err("Place the cursor item before trading".into())
    );
    carry(&mut world, InventoryUpdate::Remove(InventorySlot::CURSOR));
    assert_eq!(limit(&world, WARE), Err(TradeRefused::Short(3)));
    // A trade that waits comes before everything the purse says.
    world.asked(
        Stamp::now(1),
        Request::Trade {
            merchant_id: 8,
            goods: WARE,
            quantity: 1,
        },
    );
    assert_eq!(limit(&world, WARE), Err(TradeRefused::Silent));
    assert_eq!(
        limit(&world, CARRIED),
        Err("Wait for the pending merchant result".into())
    );
    game(&mut world, WorldEvent::Merchant(MerchantUpdate::Closed));
    assert_eq!(limit(&world, WARE), Err(TradeRefused::Silent));
    assert_eq!(
        limit(&world, CARRIED),
        Err("Open the merchant again".into())
    );
}
