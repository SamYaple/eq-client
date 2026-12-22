use super::*;
use crate::{
    inventory::{InventoryState, SplitAction},
    online::{OnlineState, testing},
};
use eq_client_core::world::NoSpells;
use eq_client_core::{
    Coins,
    inventory::{InventoryItem, InventorySlot, InventoryUpdate},
    merchant::{MerchantItem, MerchantUpdate},
};
use eq_client_core::{merchant::MerchantAnswer, stamp::Admitted};
use eq_client_core::{merchant::MerchantCommand, stamp::Stamped};
use std::sync::mpsc::{self, Receiver};

fn stock(item: InventoryItem, quantity: u32, price: u32) -> WorldEvent {
    WorldEvent::Merchant(MerchantUpdate::Item(Box::new(MerchantItem {
        slot: 3,
        price,
        quantity,
        item,
    })))
}

fn fixture() -> (OnlineState, TradeState, Outbox, Receiver<ClientCommand>) {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    let mut item = crate::preview::items().remove(4);
    item.slot = InventorySlot(23);
    item.stack_count = Some(5);
    item.rules.stack_size = 20;
    item.details.price = Some(20);
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item.clone()]));
    testing::news(
        &mut online,
        [
            WorldEvent::Coins(Coins::from_copper(1_000)),
            WorldEvent::Merchant(MerchantUpdate::Opened {
                merchant_id: 8,
                accepted: true,
                rate: 1.0,
            }),
            stock(item, 0, 10),
        ],
    );
    let mut trade = TradeState::default();
    trade.follow(online.world());
    choose(&mut trade, online.world(), Goods::Ware(3));
    let (tx, rx) = mpsc::sync_channel(8);
    (online, trade, Outbox::new(Some(tx)), rx)
}

fn choose(trade: &mut TradeState, world: &ClientWorld, chosen: Goods) -> Selection {
    trade.chosen = Some(chosen);
    trade.changed();
    let selection = trade.quantity_selection(world).unwrap();
    trade.merchant_choice = Some(selection);
    selection
}

fn submit(
    trade: &mut TradeState,
    online: &mut OnlineState,
    outbox: &Outbox,
    selection: Selection,
    count: u32,
) -> Result<(), Refused> {
    let stamp = outbox.peek(online.world()).unwrap();
    trade.submit_quantity(online, outbox, stamp, selection, count)
}

/// The world, then the merchant window, take one update, as each frame does.
fn receive(
    online: &mut OnlineState,
    trade: &mut TradeState,
    update: &WorldUpdate,
) -> Option<Notice> {
    let changes = online.tell(update, std::time::Instant::now(), &NoSpells);
    trade.merchant_news(update, changes.merchant_trade)
}

#[test]
fn merchant_quantity_bounds_use_stack_stock_money_and_one_for_charged_items() {
    let (mut online, trade, _, _) = fixture();
    assert_eq!(trade.quantity_limit(online.world(), Goods::Ware(3)), Ok(20));
    assert_eq!(
        trade.quantity_limit(online.world(), Goods::Carried(23)),
        Ok(5)
    );
    let item = online.world().merchant().unwrap().stock[&3].item.clone();
    testing::news(&mut online, [stock(item.clone(), 4, 10)]);
    assert_eq!(trade.quantity_limit(online.world(), Goods::Ware(3)), Ok(4));
    testing::news(&mut online, [WorldEvent::Coins(Coins::from_copper(29))]);
    assert_eq!(trade.quantity_limit(online.world(), Goods::Ware(3)), Ok(2));
    testing::news(&mut online, [WorldEvent::Coins(Coins::from_copper(9))]);
    assert!(
        trade
            .quantity_limit(online.world(), Goods::Ware(3))
            .is_err()
    );
    testing::news(&mut online, [WorldEvent::Coins(Coins::from_copper(1_000))]);
    let mut unknown = item.clone();
    unknown.rules.stack_size = 0;
    testing::news(&mut online, [stock(unknown, u32::MAX, 10)]);
    assert_eq!(trade.quantity_limit(online.world(), Goods::Ware(3)), Ok(1));
    let mut charged = item;
    charged.stack_count = None;
    charged.charges = 10;
    charged.activation.maximum_charges = 10;
    testing::news(&mut online, [stock(charged, 10, 10)]);
    assert_eq!(trade.quantity_limit(online.world(), Goods::Ware(3)), Ok(1));
}

#[test]
fn merchant_quantity_zero_excess_and_changed_purse_never_send() {
    let (mut online, mut trade, outbox, rx) = fixture();
    let selection = trade.quantity_selection(online.world()).unwrap();
    let before = online.world().inventory().clone();
    for count in [0, 21, u32::MAX] {
        assert!(submit(&mut trade, &mut online, &outbox, selection, count).is_err());
    }
    testing::news(&mut online, [WorldEvent::Coins(Coins::from_copper(10))]);
    assert!(selection.current(&trade, online.world()));
    assert!(submit(&mut trade, &mut online, &outbox, selection, 2).is_err());
    assert!(rx.try_recv().is_err());
    assert_eq!(*online.world().inventory(), before);
    assert!(merchant_status(online.world()).is_none());
}

#[test]
fn merchant_quantity_partial_buy_and_sale_only_queue_exact_intent() {
    for chosen in [Goods::Ware(3), Goods::Carried(23)] {
        let (mut online, mut trade, outbox, rx) = fixture();
        let selection = choose(&mut trade, online.world(), chosen);
        let before = online.world().inventory().clone();
        let coins = online.world().coins().copied();
        let mut picker = InventoryState::default();
        picker.select_merchant(
            selection,
            trade.quantity_limit(online.world(), chosen).unwrap(),
        );
        picker.erase_digit();
        picker.type_digit(2);
        picker.split_action(SplitAction::Confirm, &mut online, &outbox);
        let (selection, count) = picker.take_merchant().unwrap();
        assert_eq!(count, 2);
        submit(&mut trade, &mut online, &outbox, selection, count).unwrap();
        match (chosen, rx.try_recv().unwrap()) {
            (
                Goods::Ware(3),
                ClientCommand::Merchant(Stamped {
                    command:
                        MerchantCommand::Buy {
                            slot: 3,
                            quantity: 2,
                            ..
                        },
                    ..
                }),
            )
            | (
                Goods::Carried(23),
                ClientCommand::Merchant(Stamped {
                    command:
                        MerchantCommand::Sell {
                            slot: 23,
                            quantity: 2,
                            ..
                        },
                    ..
                }),
            ) => (),
            other => panic!("wrong merchant intent: {other:?}"),
        }
        assert!(picker.take_merchant().is_none());
        assert!(submit(&mut trade, &mut online, &outbox, selection, count).is_err());
        assert!(rx.try_recv().is_err());
        assert_eq!(*online.world().inventory(), before);
        assert_eq!(online.world().coins(), coins.as_ref());
    }
}

#[test]
fn merchant_quantity_stale_catalog_inventory_choice_and_admission_are_rejected() {
    for cause in 0..5 {
        let (mut online, mut trade, outbox, rx) = fixture();
        let selection = trade.quantity_selection(online.world()).unwrap();
        let mut picker = InventoryState::default();
        picker.select_merchant(selection, 20);
        match cause {
            0 => testing::news(
                &mut online,
                [WorldEvent::Merchant(MerchantUpdate::Removed { slot: 3 })],
            ),
            1 => testing::inventory(&mut online, InventoryUpdate::Remove(InventorySlot(23))),
            2 => {
                choose(&mut trade, online.world(), Goods::Carried(23));
            }
            3 => online.close_shop(),
            _ => testing::admit(&mut online, 2, testing::player(7)),
        }
        picker.refresh_merchant(&trade, online.world());
        assert!(!picker.picking_merchant());
        assert!(!selection.current(&trade, online.world()));
        assert!(submit(&mut trade, &mut online, &outbox, selection, 1).is_err());
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn merchant_quantity_cancel_zero_and_disconnect_discard_unsent_intent() {
    for cause in 0..4 {
        let (mut online, trade, outbox, rx) = fixture();
        let selection = trade.quantity_selection(online.world()).unwrap();
        let mut picker = InventoryState::default();
        picker.select_merchant(selection, 20);
        match cause {
            0 => picker.split_action(SplitAction::Cancel, &mut online, &outbox),
            1 => {
                picker.erase_digit();
                picker.split_action(SplitAction::Confirm, &mut online, &outbox);
            }
            2 => {
                picker.split_action(SplitAction::Confirm, &mut online, &outbox);
                picker.cancel_merchant();
            }
            _ => {
                testing::connect(&mut online, false);
                picker.refresh_merchant(&trade, online.world());
            }
        }
        assert!(picker.take_merchant().is_none());
        assert!(!picker.picking_merchant());
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn merchant_quantity_refusal_and_uncertainty_preserve_holdings_and_never_retry() {
    let (mut online, mut trade, outbox, rx) = fixture();
    let selection = trade.quantity_selection(online.world()).unwrap();
    let before = online.world().inventory().clone();
    let coins = online.world().coins().copied();
    submit(&mut trade, &mut online, &outbox, selection, 2).unwrap();
    rx.try_recv().unwrap();
    let _ = receive(
        &mut online,
        &mut trade,
        &WorldUpdate::Game(WorldEvent::MerchantAnswer(Admitted {
            session_id: 9,
            event: MerchantAnswer::Unanswered {
                reason: "old".into(),
            },
        })),
    );
    assert_eq!(
        merchant_status(online.world()),
        Some("Waiting for merchant")
    );
    let _ = receive(
        &mut online,
        &mut trade,
        &WorldUpdate::Game(WorldEvent::MerchantAnswer(Admitted {
            session_id: 1,
            event: MerchantAnswer::Unanswered {
                reason: "unknown".into(),
            },
        })),
    );
    assert_eq!(merchant_status(online.world()), Some("Outcome unknown"));
    let ware = online.world().merchant().unwrap().stock[&3].item.clone();
    let _ = receive(
        &mut online,
        &mut trade,
        &WorldUpdate::Game(stock(ware, 0, 10)),
    );
    let _ = receive(
        &mut online,
        &mut trade,
        &WorldUpdate::Game(WorldEvent::Merchant(MerchantUpdate::Bought {
            slot: 4,
            quantity: 2,
            price: 20,
        })),
    );
    assert!(
        trade
            .quantity_limit(online.world(), Goods::Ware(3))
            .is_err()
    );
    assert!(rx.try_recv().is_err());
    let _ = receive(
        &mut online,
        &mut trade,
        &WorldUpdate::Game(WorldEvent::MerchantAnswer(Admitted {
            session_id: 1,
            event: MerchantAnswer::Refused {
                reason: "refused".into(),
            },
        })),
    );
    assert!(merchant_status(online.world()).is_none());
    assert!(trade.chosen().is_none());
    assert_eq!(*online.world().inventory(), before);
    assert_eq!(online.world().coins(), coins.as_ref());
}

#[test]
fn merchant_quantity_matching_received_result_releases_only_its_action() {
    for chosen in [Goods::Ware(3), Goods::Carried(23)] {
        let (mut online, mut trade, outbox, rx) = fixture();
        let selection = choose(&mut trade, online.world(), chosen);
        submit(&mut trade, &mut online, &outbox, selection, 2).unwrap();
        rx.try_recv().unwrap();
        let event = match chosen {
            Goods::Ware(slot) => MerchantUpdate::Bought {
                slot,
                quantity: 2,
                price: 20,
            },
            Goods::Carried(slot) => MerchantUpdate::Sold {
                slot,
                quantity: 2,
                price: 38,
            },
        };
        let _ = receive(
            &mut online,
            &mut trade,
            &WorldUpdate::Game(WorldEvent::Merchant(event)),
        );
        assert!(merchant_status(online.world()).is_none());
        assert!(trade.chosen().is_none());
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn merchant_quantity_zero_result_or_received_close_releases_ui_without_delivery() {
    for (chosen, result) in [
        (
            Goods::Ware(3),
            MerchantUpdate::Bought {
                slot: 0,
                quantity: 0,
                price: 0,
            },
        ),
        (
            Goods::Carried(23),
            MerchantUpdate::Sold {
                slot: -1,
                quantity: 0,
                price: 0,
            },
        ),
        (Goods::Ware(3), MerchantUpdate::Closed),
    ] {
        let (mut online, mut trade, outbox, rx) = fixture();
        let before = online.world().inventory().clone();
        let selection = choose(&mut trade, online.world(), chosen);
        submit(&mut trade, &mut online, &outbox, selection, 2).unwrap();
        rx.try_recv().unwrap();
        let _ = receive(
            &mut online,
            &mut trade,
            &WorldUpdate::Game(WorldEvent::Merchant(result)),
        );
        assert!(merchant_status(online.world()).is_none());
        assert_eq!(*online.world().inventory(), before);
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn merchant_quantity_sale_can_select_the_remaining_received_stack() {
    let (mut online, mut trade, outbox, rx) = fixture();
    let selection = choose(&mut trade, online.world(), Goods::Carried(23));
    submit(&mut trade, &mut online, &outbox, selection, 2).unwrap();
    rx.try_recv().unwrap();
    // The session supplies the deduction; the merchant UI does not infer it.
    testing::inventory(
        &mut online,
        InventoryUpdate::Deduct {
            slot: InventorySlot(23),
            quantity: 2,
        },
    );
    let _ = receive(
        &mut online,
        &mut trade,
        &WorldUpdate::Game(WorldEvent::Merchant(MerchantUpdate::Sold {
            slot: 23,
            quantity: 2,
            price: 38,
        })),
    );
    let selection = choose(&mut trade, online.world(), Goods::Carried(23));
    let mut picker = InventoryState::default();
    picker.select_merchant(
        selection,
        trade
            .quantity_limit(online.world(), Goods::Carried(23))
            .unwrap(),
    );
    picker.split_action(SplitAction::Maximum, &mut online, &outbox);
    assert_eq!(picker.picked(), Some((3, 3)));
    picker.split_action(SplitAction::Confirm, &mut online, &outbox);
    let (selection, count) = picker.take_merchant().unwrap();
    submit(&mut trade, &mut online, &outbox, selection, count).unwrap();
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Merchant(Stamped {
            command: MerchantCommand::Sell {
                slot: 23,
                quantity: 3,
                ..
            },
            ..
        }))
    ));
}

#[test]
fn merchant_quantity_no_drop_full_bags_and_stale_inventory_are_not_offered() {
    let (mut online, trade, _, _) = fixture();
    let mut item = online.world().inventory().items()[&InventorySlot(23)].clone();
    item.details.flags.push("NO DROP".into());
    testing::inventory(&mut online, InventoryUpdate::Set(vec![item.clone()]));
    assert!(
        trade
            .quantity_limit(online.world(), Goods::Carried(23))
            .is_err()
    );
    item.details.flags.clear();
    item.bag_slots = 2;
    let mut inside = item.clone();
    inside.slot = InventorySlot(23).child(0).unwrap();
    testing::inventory(&mut online, InventoryUpdate::Set(vec![item, inside]));
    assert!(
        trade
            .quantity_limit(online.world(), Goods::Carried(23))
            .is_err()
    );
    testing::inventory(&mut online, InventoryUpdate::Invalidated);
    assert!(
        trade
            .quantity_limit(online.world(), Goods::Ware(3))
            .is_err()
    );
}

fn click<T: bevy::prelude::Component>(app: &mut bevy::prelude::App, action: T) {
    use bevy::prelude::*;
    let button = app
        .world_mut()
        .spawn((Button, Interaction::None, action))
        .id();
    crate::clicks::testing::click(app, button);
    app.world_mut().despawn(button);
}

#[test]
fn merchant_quantity_product_buttons_share_the_picker_and_close_discards_it() {
    use bevy::prelude::*;
    let (online, trade, outbox, rx) = fixture();
    let mut app = crate::testing::app();
    app.insert_resource(online)
        .insert_resource(trade)
        .insert_resource(outbox)
        .add_systems(
            Update,
            (crate::inventory::input, super::super::input).chain(),
        );
    click(&mut app, super::super::Action::BuyChosen);
    assert!(rx.try_recv().is_err());
    assert_eq!(
        app.world().resource::<InventoryState>().picked(),
        Some((1, 20))
    );
    click(&mut app, SplitAction::More);
    assert_eq!(
        app.world().resource::<InventoryState>().picked(),
        Some((2, 20))
    );
    assert_eq!(
        app.world()
            .resource::<TradeState>()
            .quantity_quote(app.world().resource::<OnlineState>().world(), 2),
        Some(20)
    );
    click(&mut app, SplitAction::Confirm);
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Merchant(Stamped {
            command: MerchantCommand::Buy {
                slot: 3,
                quantity: 2,
                ..
            },
            ..
        }))
    ));
    click(&mut app, super::super::Action::BuyChosen);
    assert!(rx.try_recv().is_err());
    assert!(!app.world().resource::<InventoryState>().picking_merchant());
    // Closing while a mutation is queued sends only the explicit close.
    click(&mut app, super::super::Action::EndShop);
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Merchant(Stamped {
            command: MerchantCommand::Shop { open: false, .. },
            ..
        }))
    ));
    assert!(rx.try_recv().is_err());

    let (online, trade, outbox, rx) = fixture();
    app.insert_resource(online)
        .insert_resource(trade)
        .insert_resource(outbox);
    click(&mut app, super::super::Action::BuyChosen);
    click(&mut app, super::super::Action::EndShop);
    assert!(!app.world().resource::<InventoryState>().picking_merchant());
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Merchant(Stamped {
            command: MerchantCommand::Shop { open: false, .. },
            ..
        }))
    ));
    assert!(rx.try_recv().is_err());
}

#[test]
fn merchant_quantity_pending_transfer_and_terminal_end_never_repeat_the_action() {
    for terminal in [false, true] {
        let (mut online, mut trade, outbox, rx) = fixture();
        let selection = trade.quantity_selection(online.world()).unwrap();
        submit(&mut trade, &mut online, &outbox, selection, 2).unwrap();
        rx.try_recv().unwrap();
        let update = if terminal {
            WorldUpdate::Connection(eq_client_core::world::Link::Ended)
        } else {
            WorldUpdate::Game(WorldEvent::ZoneTransfer(eq_client_core::ZoneOffer {
                zone_id: 2,
                instance_id: 0,
                position: eq_client_core::WorldPosition::default(),
                reason: 0,
                to_bind: false,
                solicited: true,
            }))
        };
        let _ = receive(&mut online, &mut trade, &update);
        assert!(merchant_status(online.world()).is_none());
        assert!(!selection.current(&trade, online.world()));
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn a_buy_follows_the_programs_order_and_lines() {
    let (mut online, mut trade, outbox, rx) = fixture();
    let selection = trade.quantity_selection(online.world()).unwrap();
    // A quantity below one, and a ware the merchant no longer lists, pass
    // silently (read R49-35 a).
    assert_eq!(
        submit(&mut trade, &mut online, &outbox, selection, 0),
        Err(Refused::Silent)
    );
    assert_eq!(
        trade.quantity_limit(online.world(), Goods::Ware(99)),
        Err(Refused::Silent)
    );
    // A silent refusal can't read as a buy that went: nothing is sent and
    // the merchant's action status, which a script's report shows as
    // `merchant.action_status`, stays empty.
    assert!(rx.try_recv().is_err());
    assert_eq!(merchant_status(online.world()), None);
    // Something on the cursor: the program's line, before the coins.
    let mut held = crate::preview::items().remove(4);
    held.slot = InventorySlot::CURSOR;
    testing::inventory(&mut online, InventoryUpdate::Set(vec![held]));
    testing::news(&mut online, [WorldEvent::Coins(Coins::from_copper(1))]);
    assert_eq!(
        trade.quantity_limit(online.world(), Goods::Ware(3)),
        Err(Refused::CursorItem)
    );
    // Selling keeps this client's words for the cursor.
    assert_eq!(
        trade.quantity_limit(online.world(), Goods::Carried(23)),
        Err(Refused::Words("Place the cursor item before trading"))
    );
    // With the cursor clear, coins short of one ware: line 0x2f1c.
    testing::inventory(&mut online, InventoryUpdate::Remove(InventorySlot::CURSOR));
    assert_eq!(
        trade.quantity_limit(online.world(), Goods::Ware(3)),
        Err(Refused::Short(3))
    );
    assert!(rx.try_recv().is_err());
    // A pending action passes silently.
    testing::news(&mut online, [WorldEvent::Coins(Coins::from_copper(1_000))]);
    let selection = choose(&mut trade, online.world(), Goods::Ware(3));
    submit(&mut trade, &mut online, &outbox, selection, 1).unwrap();
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Merchant(Stamped {
            command: MerchantCommand::Buy { .. },
            ..
        }))
    ));
    // A buy that went shows as waiting; the silent refusal of a second
    // press neither sends nor changes that.
    assert_eq!(
        merchant_status(online.world()),
        Some("Waiting for merchant")
    );
    assert_eq!(
        trade.quantity_limit(online.world(), Goods::Ware(3)),
        Err(Refused::Silent)
    );
    assert!(rx.try_recv().is_err());
    assert_eq!(
        merchant_status(online.world()),
        Some("Waiting for merchant")
    );
}

#[test]
fn titanium_sale_words_wait_for_a_matched_result_after_the_item_has_left() {
    let (mut online, mut trade, outbox, rx) = fixture();
    let mut item = online.world().inventory().items()[&InventorySlot(23)].clone();
    item.details.name = "Bat Fur".into();
    item.details.price = Some(15);
    item.stack_count = Some(1);
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item]));
    testing::news(
        &mut online,
        [WorldEvent::Merchant(MerchantUpdate::Opened {
            merchant_id: 8,
            accepted: true,
            rate: f32::from_bits(0x3f86_bca2),
        })],
    );
    trade.follow(online.world());
    trade.prices = Some(eq_client_assets::merchants::TITANIUM);
    let mut merchant = testing::pet(8, 7);
    merchant.name = "Merchant_Iludarae".into();
    testing::spawns(&mut online, vec![merchant]);
    let selection = choose(&mut trade, online.world(), Goods::Carried(23));
    assert_eq!(trade.quantity_quote(online.world(), 1), Some(14));
    submit(&mut trade, &mut online, &outbox, selection, 1).unwrap();
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Merchant(Stamped {
            command: MerchantCommand::Sell {
                slot: 23,
                quantity: 1,
                ..
            },
            ..
        }))
    ));
    let result = |slot, quantity| {
        WorldUpdate::Game(WorldEvent::Merchant(MerchantUpdate::Sold {
            slot,
            quantity,
            price: 13,
        }))
    };
    assert_eq!(receive(&mut online, &mut trade, &result(24, 1)), None);
    assert_eq!(receive(&mut online, &mut trade, &result(23, 2)), None);
    assert_eq!(
        receive(
            &mut online,
            &mut trade,
            &WorldUpdate::Game(WorldEvent::MerchantAnswer(Admitted {
                session_id: 1,
                event: MerchantAnswer::Unanswered {
                    reason: "unknown".into()
                }
            }))
        ),
        None
    );
    // The session's deduction can reach the host before the sale event.
    testing::inventory(&mut online, InventoryUpdate::Remove(InventorySlot(23)));
    // The worker credits the server-paid amount independently of the quote.
    testing::news(&mut online, [WorldEvent::Coins(Coins::from_copper(13))]);
    let purse = online.world().coins().copied();
    assert_eq!(
        receive(&mut online, &mut trade, &result(23, 1)),
        Some(Notice::MerchantSold {
            merchant: "Merchant Iludarae".into(),
            item: "Bat Fur".into(),
            price: 14,
            no_value: false,
        })
    );
    assert_eq!(receive(&mut online, &mut trade, &result(23, 1)), None);
    assert_eq!(
        online.world().coins(),
        purse.as_ref(),
        "caption never changes custody"
    );
    assert!(rx.try_recv().is_err(), "receipt/duplicate never retries");
}

#[test]
fn failed_send_refusal_close_and_other_generations_never_say_native_sale_success() {
    for outcome in [0, 1, 2, 3] {
        let (mut online, mut trade, outbox, rx) = fixture();
        trade.prices = Some(if outcome == 3 {
            eq_client_assets::merchants::EQMAC
        } else {
            eq_client_assets::merchants::TITANIUM
        });
        let selection = choose(&mut trade, online.world(), Goods::Carried(23));
        if outcome == 0 {
            // The admitted selection is stamped before the worker disconnects.
            // Keep the sender so this exercises send, rather than missing-queue setup.
            let (tx, disconnected) = mpsc::sync_channel(1);
            let failed = Outbox::new(Some(tx));
            let stamp = failed.peek(online.world()).unwrap();
            drop(disconnected);
            assert_eq!(
                trade.submit_quantity(&mut online, &failed, stamp, selection, 1),
                Ok(())
            );
            assert_eq!(failed.take_refused(), [crate::outbox::Refusal::Ended]);
            assert!(merchant_status(online.world()).is_none());
            assert!(trade.merchant_sale.is_none());
            assert!(rx.try_recv().is_err(), "failed send queues no sale");
        } else {
            submit(&mut trade, &mut online, &outbox, selection, 1).unwrap();
            assert!(matches!(
                rx.try_recv(),
                Ok(ClientCommand::Merchant(Stamped {
                    command: MerchantCommand::Sell {
                        slot: 23,
                        quantity: 1,
                        ..
                    },
                    ..
                }))
            ));
            assert!(rx.try_recv().is_err(), "one successful submission only");
        }
        let update = match outcome {
            1 => MerchantUpdate::Sold {
                slot: 23,
                quantity: 0,
                price: 0,
            },
            2 => MerchantUpdate::Closed,
            _ => MerchantUpdate::Sold {
                slot: 23,
                quantity: 1,
                price: 20,
            },
        };
        assert_eq!(
            receive(
                &mut online,
                &mut trade,
                &WorldUpdate::Game(WorldEvent::Merchant(update))
            ),
            None
        );
    }
}

#[test]
fn titanium_zero_value_and_unretained_augment_prices_are_not_invented() {
    let (mut online, mut trade, _, _) = fixture();
    trade.prices = Some(eq_client_assets::merchants::TITANIUM);
    for flag in ["NO RENT", "NO DROP"] {
        let mut item = online.world().inventory().items()[&InventorySlot(23)].clone();
        item.details.flags = vec![flag.into()];
        testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item]));
        choose(&mut trade, online.world(), Goods::Carried(23));
        assert_eq!(trade.quantity_quote(online.world(), 1), Some(0));
    }
    let mut item = online.world().inventory().items()[&InventorySlot(23)].clone();
    item.details.flags.clear();
    item.augments[0] = Some(100);
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item]));
    choose(&mut trade, online.world(), Goods::Carried(23));
    assert_eq!(trade.quantity_quote(online.world(), 1), None);
}

#[test]
fn titanium_eligible_zero_value_sale_waits_for_the_server() {
    for (stack, quantity) in [(None, 1), (Some(3), 2)] {
        for accepted in [false, true] {
            let (mut online, mut trade, outbox, rx) = fixture();
            let mut item = online.world().inventory().items()[&InventorySlot(23)].clone();
            item.details.name = "Worthless item".into();
            item.details.price = Some(0);
            item.details.flags.clear();
            item.bag_slots = 0;
            item.stack_count = stack;
            testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item]));
            trade.prices = Some(eq_client_assets::merchants::TITANIUM);
            let selection = choose(&mut trade, online.world(), Goods::Carried(23));
            let inventory = online.world().inventory().clone();
            let purse = online.world().coins().copied();
            assert_eq!(trade.quantity_quote(online.world(), quantity), Some(0));
            assert_eq!(
                trade.quantity_limit(online.world(), Goods::Carried(23)),
                Ok(stack.unwrap_or(1))
            );
            submit(&mut trade, &mut online, &outbox, selection, quantity).unwrap();
            assert!(matches!(
                rx.try_recv(),
                Ok(ClientCommand::Merchant(Stamped { command: MerchantCommand::Sell { slot: 23, quantity: sent, .. }, .. })) if sent == quantity
            ));
            assert!(rx.try_recv().is_err());
            assert!(merchant_status(online.world()).is_some());
            assert!(submit(&mut trade, &mut online, &outbox, selection, quantity).is_err());
            assert!(rx.try_recv().is_err(), "pending sale never retries");
            assert_eq!(*online.world().inventory(), inventory);
            assert_eq!(online.world().coins(), purse.as_ref());
            let reply = WorldUpdate::Game(WorldEvent::Merchant(MerchantUpdate::Sold {
                slot: if accepted { 23 } else { -1 },
                quantity: if accepted { quantity } else { 0 },
                price: 0,
            }));
            if accepted {
                testing::inventory(
                    &mut online,
                    InventoryUpdate::Deduct {
                        slot: InventorySlot(23),
                        quantity,
                    },
                );
            }
            assert_eq!(
                receive(&mut online, &mut trade, &reply),
                accepted.then(|| Notice::MerchantSold {
                    merchant: String::new(),
                    item: "Worthless item".into(),
                    price: 0,
                    no_value: true,
                })
            );
            assert!(merchant_status(online.world()).is_none());
            assert_eq!(receive(&mut online, &mut trade, &reply), None);
            assert_eq!(online.world().coins(), purse.as_ref());
            if !accepted {
                assert_eq!(*online.world().inventory(), inventory);
            }
            assert!(rx.try_recv().is_err(), "reply never sends another sale");
        }
    }
}

#[test]
fn titanium_positive_base_rounding_to_zero_retains_the_numeric_text_kind() {
    let (mut online, mut trade, outbox, rx) = fixture();
    let mut item = online.world().inventory().items()[&InventorySlot(23)].clone();
    item.details.name = "Tiny value".into();
    item.details.price = Some(1);
    item.details.flags.clear();
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item]));
    testing::news(
        &mut online,
        [WorldEvent::Merchant(MerchantUpdate::Opened {
            merchant_id: 8,
            accepted: true,
            rate: 4.0,
        })],
    );
    trade.follow(online.world());
    trade.prices = Some(eq_client_assets::merchants::TITANIUM);
    let selection = choose(&mut trade, online.world(), Goods::Carried(23));
    assert_eq!(trade.quantity_quote(online.world(), 1), Some(0));
    submit(&mut trade, &mut online, &outbox, selection, 1).unwrap();
    rx.try_recv().unwrap();
    testing::inventory(&mut online, InventoryUpdate::Remove(InventorySlot(23)));
    assert_eq!(
        receive(
            &mut online,
            &mut trade,
            &WorldUpdate::Game(WorldEvent::Merchant(MerchantUpdate::Sold {
                slot: 23,
                quantity: 1,
                price: 0,
            }))
        ),
        Some(Notice::MerchantSold {
            merchant: String::new(),
            item: "Tiny value".into(),
            price: 0,
            no_value: false,
        })
    );
}

#[test]
fn titanium_zero_quote_does_not_bypass_known_item_restrictions() {
    let (mut online, mut trade, outbox, rx) = fixture();
    let mut item = online.world().inventory().items()[&InventorySlot(23)].clone();
    item.details.price = Some(0);
    item.details.flags = vec!["NO DROP".into()];
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item]));
    trade.prices = Some(eq_client_assets::merchants::TITANIUM);
    let selection = choose(&mut trade, online.world(), Goods::Carried(23));
    assert_eq!(trade.quantity_quote(online.world(), 1), Some(0));
    assert_eq!(
        submit(&mut trade, &mut online, &outbox, selection, 1),
        Err(Refused::Words("The merchant will not buy NO DROP items."))
    );
    assert!(merchant_status(online.world()).is_none());
    assert!(rx.try_recv().is_err());
}

#[test]
fn a_different_merchant_or_admission_drops_the_old_sale_caption() {
    for fresh_admission in [false, true] {
        let (mut online, mut trade, outbox, _rx) = fixture();
        trade.prices = Some(eq_client_assets::merchants::TITANIUM);
        let selection = choose(&mut trade, online.world(), Goods::Carried(23));
        submit(&mut trade, &mut online, &outbox, selection, 1).unwrap();
        if fresh_admission {
            testing::admit(&mut online, 2, testing::player(7));
        } else {
            testing::news(
                &mut online,
                [WorldEvent::Merchant(MerchantUpdate::Opened {
                    merchant_id: 9,
                    accepted: true,
                    rate: 1.0,
                })],
            );
        }
        assert_eq!(
            receive(
                &mut online,
                &mut trade,
                &WorldUpdate::Game(WorldEvent::Merchant(MerchantUpdate::Sold {
                    slot: 23,
                    quantity: 1,
                    price: 20,
                }))
            ),
            None
        );
        trade.follow(online.world());
        assert!(trade.merchant_sale.is_none());
    }
}

#[test]
fn pending_asks_defer_merchant_purchase_and_name_the_merchant_for_a_sale() {
    let (mut online, mut trade, outbox, rx) = fixture();
    testing::generation(&mut online, eq_client_core::GameDialect::Titanium);
    testing::pending_asks(&mut online, 1, 1);
    for (chosen, refusal) in [
        (Goods::Ware(3), Refused::Silent),
        (Goods::Carried(23), Refused::SaleHeld),
    ] {
        let selection = choose(&mut trade, online.world(), chosen);
        assert_eq!(
            submit(&mut trade, &mut online, &outbox, selection, 1),
            Err(refusal)
        );
        assert!(rx.try_recv().is_err());
    }
    testing::pending_asks(&mut online, 1, 0);
    let selection = choose(&mut trade, online.world(), Goods::Ware(3));
    assert!(submit(&mut trade, &mut online, &outbox, selection, 1).is_ok());
    assert!(matches!(rx.try_recv(), Ok(ClientCommand::Merchant(_))));
}

#[test]
fn pending_asks_worker_sale_refusal_only_settles_the_matching_merchant_and_admission() {
    let (mut online, mut trade, outbox, rx) = fixture();
    let sale = choose(&mut trade, online.world(), Goods::Carried(23));
    submit(&mut trade, &mut online, &outbox, sale, 1).unwrap();
    assert!(rx.try_recv().is_ok());
    for (session_id, merchant_id, remains_pending) in [(9, 8, true), (1, 9, true), (1, 8, false)] {
        let reply = WorldUpdate::Game(WorldEvent::MerchantAnswer(Admitted {
            session_id,
            event: MerchantAnswer::SaleHeldForSkillReply { merchant_id },
        }));
        assert!(receive(&mut online, &mut trade, &reply).is_none());
        assert_eq!(merchant_status(online.world()).is_some(), remains_pending);
    }
}

#[test]
fn a_buy_row_choice_matches_its_entry_not_an_unrelated_redraw() {
    for cause in 0..11 {
        let (mut online, mut trade, _, _) = fixture();
        let selection = trade.quantity_selection(online.world()).unwrap();
        let original = online.world().merchant().unwrap().stock[&3].clone();
        match cause {
            0 => {
                let mut other = original.clone();
                other.slot = 9;
                testing::news(
                    &mut online,
                    [WorldEvent::Merchant(MerchantUpdate::Item(Box::new(other)))],
                );
            }
            1 => testing::news(
                &mut online,
                [WorldEvent::Merchant(MerchantUpdate::Item(Box::new(
                    original,
                )))],
            ),
            2 => {
                let mut changed = original;
                changed.price += 1;
                testing::news(
                    &mut online,
                    [WorldEvent::Merchant(MerchantUpdate::Item(Box::new(
                        changed,
                    )))],
                );
            }
            3 => testing::news(
                &mut online,
                [
                    WorldEvent::Merchant(MerchantUpdate::Removed { slot: 3 }),
                    WorldEvent::Merchant(MerchantUpdate::Item(Box::new(original))),
                ],
            ),
            4 => testing::news(
                &mut online,
                [
                    WorldEvent::Merchant(MerchantUpdate::Opened {
                        merchant_id: 8,
                        accepted: true,
                        rate: 1.0,
                    }),
                    WorldEvent::Merchant(MerchantUpdate::Item(Box::new(original))),
                ],
            ),
            5 => testing::admit(&mut online, 2, testing::player(7)),
            6 => trade.changed(),
            7 => {
                let received = online.world().inventory().items()[&InventorySlot(23)].clone();
                testing::inventory(&mut online, InventoryUpdate::Set(vec![received]));
            }
            8 | 9 => {
                let mut changed = original;
                if cause == 8 {
                    changed.quantity = 2;
                } else {
                    changed.item.details.id += 1;
                }
                testing::news(
                    &mut online,
                    [WorldEvent::Merchant(MerchantUpdate::Item(Box::new(
                        changed,
                    )))],
                );
            }
            _ => {
                let mut changed = original.clone();
                changed.price += 1;
                testing::news(
                    &mut online,
                    [
                        WorldEvent::Merchant(MerchantUpdate::Item(Box::new(changed))),
                        WorldEvent::Merchant(MerchantUpdate::Item(Box::new(original))),
                    ],
                );
            }
        }
        assert_eq!(
            selection.choice_current(&trade, online.world()),
            matches!(cause, 0 | 1 | 6 | 7),
            "cause={cause}"
        );
        assert!(
            !selection.current(&trade, online.world()),
            "picker stamp must stay strict, cause={cause}"
        );
    }
}
