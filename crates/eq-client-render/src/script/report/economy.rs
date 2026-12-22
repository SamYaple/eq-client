//! Read-only projections for checking scripted transactions.
use crate::trade::{TradeState, merchant_status};
use eq_client_core::{
    money::CoinPlace,
    world::{Asked, ClientWorld, Goods, Stage},
};
use serde_json::{Value, json};

/// What the player asked for that still waits, in the order asked.
fn requests(world: &ClientWorld) -> Vec<Value> {
    world
        .requests()
        .iter()
        .map(|waiting| {
            json!({
                "asked": match waiting.request.kind() {
                    Asked::Corpse => "corpse",
                    Asked::Loot => "loot",
                    Asked::Shop => "shop",
                    Asked::Trade => "trade",
                    Asked::Purchase => "purchase",
                },
                "stage": match waiting.stage {
                    Stage::Queued => "queued",
                    Stage::Submitted => "submitted",
                    Stage::Arriving => "arriving",
                    Stage::Unanswered => "unanswered",
                },
            })
        })
        .collect()
}

pub(super) fn state(world: &ClientWorld, trade: &TradeState) -> Value {
    let merchant = world.merchant().map(|merchant| {
        let rows = merchant
            .stock
            .values()
            .take(80)
            .map(|entry| {
                json!({
                    "slot": entry.slot,
                    "item_id": entry.item.details.id,
                    "listed_copper": entry.price,
                    "displayed_copper": trade.ware_price(world, entry.price),
                    "quantity": entry.quantity,
                })
            })
            .collect::<Vec<_>>();
        let selection = trade.chosen().map(|chosen| {
            let (side, slot, item_id) = match chosen {
                Goods::Ware(slot) => (
                    "buy",
                    i64::from(slot),
                    merchant.stock.get(&slot).map(|entry| entry.item.details.id),
                ),
                Goods::Carried(slot) => (
                    "sell",
                    i64::from(slot),
                    world
                        .inventory()
                        .items()
                        .get(&eq_client_core::inventory::InventorySlot(slot))
                        .map(|item| item.details.id),
                ),
            };
            json!({
                "side": side,
                "slot": slot,
                "item_id": item_id,
                "displayed_one_copper": trade.quantity_quote(world, 1),
            })
        });
        json!({
            "merchant_id": merchant.merchant_id,
            "revision": world.merchant_revision(),
            "row_count": merchant.stock.len(),
            "rows": rows,
            "selection": selection,
            "action_status": merchant_status(world),
        })
    });
    let loot = world.loot().map(|loot| {
        let rows = loot
            .items
            .iter()
            .take(32)
            .map(|(place, item)| {
                json!({
                    "place": place,
                    "item_id": item.details.id,
                    "stack_count": item.stack_count,
                })
            })
            .collect::<Vec<_>>();
        json!({
            "corpse_id": loot.corpse_id,
            "listed": loot.listed,
            "row_count": loot.items.len(),
            "rows": rows,
        })
    });
    json!({
        "version": 1,
        "session_id": world.session_id(),
        "merchant": merchant,
        "busy": world.busy(),
        "requests": requests(world),
        "merchant_opening_unconfirmed": world.opening_shop(),
        "loot": loot,
        "given_coins": world.coins_in(CoinPlace::Trade),
        "offered_coins": world.offered_coins(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::{OnlineState, testing};
    use eq_client_core::{
        WorldEvent,
        loot::LootUpdate,
        merchant::{MerchantItem, MerchantUpdate},
        world::Request,
    };

    #[test]
    fn report_keeps_stock_and_corpse_rows_separate_from_delivery() {
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        online.open_loot(10);
        let item = crate::preview::items().remove(0);
        let item_id = item.details.id;
        testing::news(
            &mut online,
            [
                WorldEvent::Merchant(MerchantUpdate::Opened {
                    merchant_id: 9,
                    accepted: true,
                    rate: 1.0,
                }),
                WorldEvent::Merchant(MerchantUpdate::Item(Box::new(MerchantItem {
                    slot: 3,
                    price: 42,
                    quantity: 2,
                    item: item.clone(),
                }))),
                WorldEvent::Loot(LootUpdate::Item {
                    place: 2,
                    item: Box::new(item),
                }),
                WorldEvent::Loot(LootUpdate::Listed { corpse_id: 10 }),
            ],
        );
        let report = state(online.world(), &TradeState::default());
        assert_eq!(report["session_id"], 1);
        assert_eq!(report["merchant"]["merchant_id"], 9);
        assert_eq!(
            report["merchant"]["rows"][0],
            json!({
                "slot": 3, "item_id": item_id, "listed_copper": 42,
                "displayed_copper": 42, "quantity": 2,
            })
        );
        assert_eq!(report["loot"]["corpse_id"], 10);
        assert_eq!(report["loot"]["rows"][0]["item_id"], item_id);
        assert_eq!(report["loot"]["listed"], true);
        assert_eq!(report["given_coins"], Value::Null);
        assert!(online.world().inventory().items().is_empty());
    }

    #[test]
    fn report_says_what_still_waits_and_whether_the_next_must() {
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        let read = |online: &OnlineState| {
            let report = state(online.world(), &TradeState::default());
            (report["busy"].clone(), report["requests"].clone())
        };
        assert_eq!(read(&online), (json!(false), json!([])));
        let stamp = eq_client_core::stamp::Stamp::now(1);
        online.asked(stamp, Request::OpenShop { merchant_id: 9 });
        // A merchant out of reach never answers: that alone holds nothing back.
        assert_eq!(
            read(&online),
            (json!(false), json!([{"asked": "shop", "stage": "queued"}]))
        );
        online.asked(stamp, Request::OpenCorpse { corpse_id: 10 });
        assert_eq!(
            read(&online),
            (
                json!(true),
                json!([
                    {"asked": "shop", "stage": "queued"},
                    {"asked": "corpse", "stage": "queued"},
                ])
            )
        );
    }
}
