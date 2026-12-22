use super::*;
use crate::controls_base::{Button, Interaction};
use crate::online::testing;
use eq_client_core::food::FoodCommand;
use eq_client_core::inventory::InventoryCommand;
use eq_client_core::money::CoinAnswer;
use eq_client_core::poisons::PoisonCommand;
use eq_client_core::{
    ClientCommand, WorldEvent,
    inventory::{InventoryItem, InventorySlot, InventoryUpdate},
};
use eq_client_core::{exchange::TradeCommand, stamp::Stamped};
use eq_client_core::{inventory::InventoryAnswer, stamp::Admitted};
use eq_client_core::{merchant::MerchantCommand, stamp::Stamp};

#[test]
#[allow(clippy::too_many_lines)] // One reservation covers publication and the worker projection handoff.
fn staged_drop_owns_cursor_until_worker_projection_then_releases_submission_lock() {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 7, testing::player(9));
    testing::empty_carried_coins(&mut online);
    let original = cursor(17);
    testing::inventory(
        &mut online,
        InventoryUpdate::Snapshot(vec![original.clone()]),
    );
    let request = online.world().prepare_cursor_drop().unwrap();
    let revision = request.command.revision;
    let (sender, received) = std::sync::mpsc::sync_channel(4);
    let outbox = Outbox::new(Some(sender));
    let mut state = InventoryState::default();
    let mut chat = crate::chat::ChatState::default();
    let (publication, line) = state
        .stage_ground_drop(&online, &outbox, request, true, &mut chat, None)
        .unwrap();
    assert!(line.is_some());
    assert!(chat.history.line(line.unwrap()).is_some());
    assert!(state.cursor_drop_hidden(online.world()));
    assert_eq!(
        online
            .world()
            .inventory()
            .items()
            .get(&InventorySlot::CURSOR),
        Some(&original)
    );
    assert!(!online.world().worker_inventory().ground_drop_projected());
    assert!(received.try_recv().is_err(), "staging must not publish");
    let offer = || ClientCommand::Trade(Stamp::now(7).on(TradeCommand::Offer { with_id: 42 }));
    assert_eq!(
        outbox.for_script(Some(7)).send(online.world(), offer()),
        Err(crate::outbox::Refusal::CursorDropPending)
    );
    for command in [
        ClientCommand::Food(Stamp::now(7).on(FoodCommand::Consume {
            slot: InventorySlot::CURSOR,
        })),
        ClientCommand::Poison(Stamp::now(7).on(PoisonCommand::Apply {
            slot: InventorySlot::CURSOR,
        })),
        ClientCommand::Merchant(Stamp::now(7).on(MerchantCommand::Sell {
            merchant_id: 42,
            own_id: 9,
            slot: InventorySlot::CURSOR.0,
            quantity: 1,
        })),
    ] {
        assert_eq!(
            outbox.for_script(Some(7)).send(online.world(), command),
            Err(crate::outbox::Refusal::CursorDropPending)
        );
    }
    assert!(!state.click_slot(InventorySlot(22), false, &mut online, &outbox));
    state.actions.auto_store = true;
    state.store_cursor(&mut online, &outbox);
    assert!(!online.world().inventory_moves_pending());
    assert!(received.try_recv().is_err());

    // The consumer is released only after observing the staged line,
    // mask, unchanged custody and cursor lock. No sleeps choose order.
    let (release, gate) = std::sync::mpsc::sync_channel(1);
    let consumer = std::thread::spawn(move || {
        gate.recv_timeout(Duration::from_secs(5)).unwrap();
        let command = received.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(received.try_recv().is_err());
        (command, received)
    });
    release.send(()).unwrap();
    publication.publish().unwrap();
    let (command, received) = consumer.join().unwrap();
    assert!(matches!(
        command,
        ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Drop(_),
            ..
        })
    ));

    testing::news(
        &mut online,
        [WorldEvent::InventoryAnswer(Admitted {
            session_id: 7,
            event: InventoryAnswer::Action {
                revision,
                sequence: None,
                update: Some(InventoryUpdate::GroundDropProjected(
                    eq_client_core::inventory::InventoryDropProjection {
                        revision,
                        item: Box::new(original.clone()),
                    },
                )),
                error: None,
            },
        })],
    );
    assert!(state.ground_drop_result(7, revision, None));
    assert!(!state.cursor_drop_hidden(online.world()));
    assert!(online.world().worker_inventory().ground_drop_projected());
    assert!(
        !online
            .world()
            .inventory()
            .items()
            .contains_key(&InventorySlot::CURSOR)
    );
    assert_eq!(outbox.send(online.world(), offer()), Ok(()));
    assert!(matches!(
        received.try_recv(),
        Ok(ClientCommand::Trade(Stamped {
            command: TradeCommand::Offer { .. },
            ..
        }))
    ));
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![original]));
    assert!(!state.cursor_drop_hidden(online.world()));
}

#[test]
fn full_and_closed_queues_roll_back_only_local_drop_presentation() {
    for closed in [false, true] {
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 7, testing::player(9));
        testing::empty_carried_coins(&mut online);
        let original = cursor(17);
        testing::inventory(
            &mut online,
            InventoryUpdate::Snapshot(vec![original.clone()]),
        );
        let request = online.world().prepare_cursor_drop().unwrap();
        let (sender, receiver) = std::sync::mpsc::sync_channel(0);
        let receiver = (!closed).then_some(receiver);
        let outbox = Outbox::new(Some(sender));
        let mut state = InventoryState::default();
        let mut chat = crate::chat::ChatState::default();
        chat.history
            .push(crate::chat::system_line(crate::chat::Said::own(
                "Unrelated retained line",
            )));
        let before = chat.history.revision();
        assert!(
            state
                .submit_ground_drop(&online, &outbox, request, true, &mut chat, None)
                .is_err()
        );
        assert!(!state.cursor_drop_hidden(online.world()));
        assert_eq!(
            online
                .world()
                .inventory()
                .items()
                .get(&InventorySlot::CURSOR),
            Some(&original)
        );
        let lines = chat.history.lines(eq_client_core::chat::ChatTab::System);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].0, before);
        assert!(!online.world().worker_inventory().ground_drop_projected());
        let outcome = outbox.send(
            online.world(),
            ClientCommand::Trade(Stamp::now(7).on(TradeCommand::Offer { with_id: 42 })),
        );
        assert_eq!(
            outcome,
            Err(if closed {
                crate::outbox::Refusal::Ended
            } else {
                crate::outbox::Refusal::Busy
            })
        );
        if let Some(receiver) = receiver {
            assert!(receiver.try_recv().is_err());
        }
    }
}
use std::{num::NonZeroU32, sync::mpsc, time::Duration};

fn cursor(serial: u32) -> InventoryItem {
    let mut item = crate::preview::items().into_iter().next().unwrap();
    item.slot = InventorySlot::CURSOR;
    item.bag_slots = 0;
    item.stack_count = None;
    item.rules.ground_drop_serial = NonZeroU32::new(serial);
    item
}

#[test]
#[allow(clippy::too_many_lines)] // Exercise one cursor replacement and confirmed retry.
fn confirmation_refuses_replaced_cursor_and_submits_a_fresh_selection_once() {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 7, testing::player(9));
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![cursor(17)]));
    let coin_error = "A cursor drop needs current carried coin information";
    assert_eq!(
        online
            .world()
            .prepare_cursor_drop()
            .unwrap_err()
            .to_string(),
        coin_error
    );
    testing::news(
        &mut online,
        [WorldEvent::Coins(eq_client_core::Coins::default())],
    );
    assert_eq!(
        online
            .world()
            .prepare_cursor_drop()
            .unwrap_err()
            .to_string(),
        coin_error
    );
    testing::empty_carried_coins(&mut online);
    let selected = online.world().prepare_cursor_drop().unwrap();
    testing::news(
        &mut online,
        [WorldEvent::CoinAnswer(Admitted {
            session_id: 7,
            event: CoinAnswer::PurseUncertain,
        })],
    );
    assert_eq!(
        online
            .world()
            .check_cursor_drop(&selected)
            .unwrap_err()
            .to_string(),
        coin_error
    );
    testing::news(
        &mut online,
        [WorldEvent::Coins(eq_client_core::Coins::default())],
    );

    let (tx, rx) = mpsc::sync_channel(4);
    let mut app = crate::testing::app();
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(tx)))
        .init_resource::<InventoryState>()
        .init_resource::<Asked>()
        .add_systems(Update, (input, crate::confirm::buttons).chain());
    app.world_mut()
        .resource_mut::<crate::windows::Shown>()
        .open(crate::windows::WindowId::Inventory);
    let drop = app
        .world_mut()
        .spawn((Button, Interaction::None, Node::default(), DropButton))
        .id();
    let yes = app
        .world_mut()
        .spawn((
            Button,
            Interaction::None,
            crate::confirm::AnswerButton(true),
        ))
        .id();

    crate::clicks::testing::click(&mut app, drop);
    assert!(matches!(
        app.world().resource::<Asked>().question(),
        Some(Question::DropItem { .. })
    ));
    assert!(rx.try_recv().is_err());

    assert!(app.world().resource::<InventoryState>().action_under_way());
    *app.world_mut().resource_mut::<crate::escape::Escape>() = crate::escape::Escape::Inventory;
    app.update();
    assert!(app.world().resource::<Asked>().question().is_none());
    assert!(!app.world().resource::<InventoryState>().action_under_way());
    assert!(rx.try_recv().is_err());
    *app.world_mut().resource_mut::<crate::escape::Escape>() = crate::escape::Escape::Unused;
    crate::clicks::testing::click(&mut app, drop);

    let item = cursor(18);
    testing::inventory(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        InventoryUpdate::Set(vec![item.clone()]),
    );
    crate::clicks::testing::click(&mut app, yes);
    app.update();
    assert!(rx.try_recv().is_err());

    crate::clicks::testing::click(&mut app, drop);
    crate::clicks::testing::click(&mut app, yes);
    app.update();
    let ClientCommand::Inventory(Stamped {
        stamp,
        command: InventoryCommand::Drop(request),
    }) = rx.try_recv().unwrap()
    else {
        panic!("expected the typed drop");
    };
    assert_eq!((stamp.session_id, request.own_id), (7, 9));
    assert_eq!(request.item, item);
    app.update();
    assert!(rx.try_recv().is_err());
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .inventory()
            .items()
            .get(&InventorySlot::CURSOR),
        Some(&item)
    );
}

#[test]
fn projected_submission_allows_a_different_received_cursor_drop_without_readmission() {
    let original = cursor(17);
    let replacement = cursor(18);
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 7, testing::player(9));
    testing::empty_carried_coins(&mut online);
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![original]));
    let request = online.world().prepare_cursor_drop().unwrap();
    let revision = request.command.revision;
    testing::news(
        &mut online,
        [WorldEvent::InventoryAnswer(Admitted {
            session_id: 7,
            event: InventoryAnswer::Action {
                revision,
                sequence: None,
                update: Some(InventoryUpdate::GroundDropProjected(
                    (&request.command).into(),
                )),
                error: None,
            },
        })],
    );
    assert!(online.world().inventory().ground_drop_projected());
    assert!(
        !online
            .world()
            .inventory()
            .items()
            .contains_key(&InventorySlot::CURSOR)
    );
    testing::inventory(&mut online, InventoryUpdate::Cursor(vec![replacement]));
    let (tx, rx) = mpsc::sync_channel(4);
    let mut app = crate::testing::app();
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(tx)))
        .init_resource::<InventoryState>()
        .init_resource::<Asked>()
        .add_systems(Update, input);
    app.world_mut()
        .resource_mut::<crate::windows::Shown>()
        .open(crate::windows::WindowId::Inventory);
    let button = app
        .world_mut()
        .spawn((Button, Interaction::None, Node::default(), DropButton))
        .id();
    crate::clicks::testing::click(&mut app, button);
    assert_eq!(
        app.world().get::<Node>(button).unwrap().display,
        Display::Flex
    );
    assert!(matches!(
        app.world().resource::<Asked>().question(),
        Some(Question::DropItem { .. })
    ));
    assert!(rx.try_recv().is_err());
    app.world_mut().resource_mut::<Asked>().give(true);
    app.update();
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Drop(_),
            ..
        }))
    ));
    assert!(rx.try_recv().is_err());
}

/// With `/fastdrop` on, a click sends the drop once with no question,
/// and the same checks still refuse a cursor whose coins are unknown
/// (6.536).
#[test]
fn fast_drop_sends_once_without_asking_through_the_same_checks() {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 7, testing::player(9));
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![cursor(17)]));
    let (tx, rx) = mpsc::sync_channel(4);
    let mut app = crate::testing::app();
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(tx)))
        .init_resource::<InventoryState>()
        .insert_resource(crate::options::OptionsState::new(
            &eq_client_core::options::Options {
                no_safe_drop: NoSafeDrop::Fast,
                ..Default::default()
            },
        ))
        .init_resource::<Asked>()
        .add_systems(Update, input);
    app.world_mut()
        .resource_mut::<crate::windows::Shown>()
        .open(crate::windows::WindowId::Inventory);
    let drop = app
        .world_mut()
        .spawn((Button, Interaction::None, Node::default(), DropButton))
        .id();
    // The coins on hand are unknown: refused, asked nothing, sent nothing.
    crate::clicks::testing::click(&mut app, drop);
    assert!(app.world().resource::<Asked>().question().is_none());
    assert!(rx.try_recv().is_err());
    testing::empty_carried_coins(&mut app.world_mut().resource_mut::<OnlineState>());
    crate::clicks::testing::click(&mut app, drop);
    assert!(app.world().resource::<Asked>().question().is_none());
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Drop(_),
            ..
        }))
    ));
    // One at a time: a second click waits for the first's result.
    crate::clicks::testing::click(&mut app, drop);
    app.update();
    assert!(rx.try_recv().is_err());
}

#[test]
fn world_question_expires_and_a_late_yes_cannot_answer_a_fresh_attempt() {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 7, testing::player(9));
    testing::empty_carried_coins(&mut online);
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![cursor(17)]));
    let request = online.world().prepare_cursor_drop().unwrap();
    let (tx, rx) = mpsc::sync_channel(4);
    let mut app = crate::testing::app();
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(tx)))
        .add_systems(Update, (crate::confirm::settle, input).chain());
    app.world_mut()
        .resource_mut::<InventoryState>()
        .request_world_drop(request.clone());
    app.update();
    let first = app.world().resource::<Asked>().question().unwrap();
    assert!(
        !app.world()
            .resource::<crate::windows::Shown>()
            .is_open(crate::windows::WindowId::Inventory)
    );
    let wait = first.wait().unwrap();
    assert_eq!(wait, Duration::from_secs(20));
    app.world_mut().resource_mut::<Asked>().age(wait);
    app.update();
    app.world_mut().resource_mut::<Asked>().give(true);
    app.update();
    assert!(rx.try_recv().is_err());
    app.world_mut()
        .resource_mut::<InventoryState>()
        .request_world_drop(request);
    app.update();
    let second = app.world().resource::<Asked>().question().unwrap();
    assert_ne!(first, second);
    assert_eq!(app.world_mut().resource_mut::<Asked>().answer(first), None);
    app.world_mut().resource_mut::<Asked>().give(false);
    app.update();
    assert!(rx.try_recv().is_err());
    assert!(
        !app.world()
            .resource::<InventoryState>()
            .cursor_drop_hidden(app.world().resource::<OnlineState>().world())
    );
}

#[test]
fn world_question_rechecks_escape_custody_coins_and_admission_before_yes() {
    for case in 0..4 {
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 7, testing::player(9));
        testing::empty_carried_coins(&mut online);
        testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![cursor(17)]));
        let request = online.world().prepare_cursor_drop().unwrap();
        let (tx, rx) = mpsc::sync_channel(4);
        let mut app = crate::testing::app();
        app.insert_resource(online)
            .insert_resource(Outbox::new(Some(tx)))
            .add_systems(Update, input);
        app.world_mut()
            .resource_mut::<InventoryState>()
            .request_world_drop(request);
        app.update();
        assert!(app.world().resource::<Asked>().question().is_some());
        match case {
            0 => {
                app.world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .press(KeyCode::Escape);
            }
            1 => {
                let mut online = app.world_mut().resource_mut::<OnlineState>();
                testing::inventory(&mut online, InventoryUpdate::Set(vec![cursor(18)]));
                testing::inventory(&mut online, InventoryUpdate::Set(vec![cursor(17)]));
            }
            2 => {
                testing::news(
                    &mut app.world_mut().resource_mut::<OnlineState>(),
                    [WorldEvent::Coins(eq_client_core::Coins {
                        copper: 1,
                        ..Default::default()
                    })],
                );
            }
            _ => {
                testing::admit(
                    &mut app.world_mut().resource_mut::<OnlineState>(),
                    8,
                    testing::player(9),
                );
            }
        }
        app.world_mut().resource_mut::<Asked>().give(true);
        app.update();
        assert!(rx.try_recv().is_err(), "case {case}");
        assert!(app.world().resource::<Asked>().question().is_none());
    }
}

#[test]
fn world_question_waits_for_its_answer_while_another_window_is_in_front() {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 7, testing::player(9));
    testing::empty_carried_coins(&mut online);
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![cursor(17)]));
    let request = online.world().prepare_cursor_drop().unwrap();
    let (tx, rx) = mpsc::sync_channel(4);
    let mut app = crate::testing::app();
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(tx)))
        .add_systems(Update, input);
    app.world_mut()
        .resource_mut::<InventoryState>()
        .request_world_drop(request);
    app.update();
    let asked = app.world().resource::<Asked>().question();
    assert!(asked.is_some());
    crate::keys::testing::lose_window(&mut app);
    app.update();
    app.update();
    assert_eq!(app.world().resource::<Asked>().question(), asked);
    assert!(rx.try_recv().is_err());
    app.world_mut().resource_mut::<Asked>().give(true);
    app.update();
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Drop(_),
            ..
        }))
    ));
}

#[test]
fn cursor_drop_logs_only_the_actual_queue_attempt_and_its_disposition() {
    for capacity in [0, 1] {
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 7, testing::player(9));
        testing::empty_carried_coins(&mut online);
        let item = cursor(17);
        let item_id = item.details.id;
        testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item]));
        let request = online.world().prepare_cursor_drop().unwrap();
        let revision = request.command.revision;
        let (sender, receiver) = std::sync::mpsc::sync_channel(capacity);
        let outbox = Outbox::new(Some(sender));
        let records = crate::online::event_log::captured(|| {
            let (publication, receipt) =
                outbox.prepare_cursor_drop(online.world(), request).unwrap();
            assert_eq!(publication.publish().is_ok(), capacity == 1);
            drop(receipt);
        });
        assert_eq!(records.len(), 1, "{records:?}");
        let line = &records[0];
        assert!(line.starts_with("INFO ") && line.contains("ground_drop"));
        assert!(line.contains("admission=7"));
        assert!(line.contains(&format!("item_id={item_id}")));
        assert!(line.contains(&format!("revision={revision}")));
        assert!(line.contains(&format!("queued={}", capacity == 1)));
        assert_eq!(receiver.try_iter().count(), capacity);
        let abandoned = crate::online::event_log::captured(|| {
            let next = online.world().prepare_cursor_drop().unwrap();
            let (publication, receipt) = outbox.prepare_cursor_drop(online.world(), next).unwrap();
            drop(receipt);
            assert!(publication.publish().is_err());
        });
        assert_eq!(abandoned, [] as [String; 0]);
    }
}

/// A bag drops like any item, and a no-drop one, or one that holds a no-drop
/// item, says the program's line and stays, whatever `/fastdrop` says.
#[test]
fn a_bag_asks_like_any_item_and_a_no_drop_one_says_why_it_stays() {
    for (root, held, said) in [
        (false, false, None),
        (true, false, Some("That item is no drop.")),
        (true, true, Some("That item is no drop.")),
        (false, true, Some("That container holds a no drop item.")),
    ] {
        let mut bag = cursor(17);
        bag.bag_slots = 8;
        let mut inside = cursor(18);
        inside.slot = InventorySlot::CURSOR.child(9).unwrap();
        for (item, no_drop) in [(&mut bag, root), (&mut inside, held)] {
            item.rules.no_drop = no_drop;
            if no_drop {
                item.rules.ground_drop_serial = None;
            }
        }
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 7, testing::player(9));
        testing::empty_carried_coins(&mut online);
        testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![bag, inside]));
        let request = online.world().prepare_cursor_drop();
        assert_eq!(request.is_ok(), said.is_none());
        let (tx, rx) = mpsc::sync_channel(4);
        let mut app = crate::testing::app();
        app.insert_resource(online)
            .insert_resource(Outbox::new(Some(tx)))
            .add_systems(Update, input);
        let mut state = app.world_mut().resource_mut::<InventoryState>();
        match request {
            Ok(request) => state.request_world_drop(request),
            Err(why) => state.refuse_world_drop(why),
        }
        app.update();
        app.update();
        assert_eq!(
            app.world().resource::<Asked>().question().is_some(),
            said.is_none()
        );
        assert!(rx.try_recv().is_err());
        let chat = app.world().resource::<crate::chat::ChatState>();
        let lines = chat.history.lines(eq_client_core::chat::ChatTab::System);
        assert_eq!(lines.len(), usize::from(said.is_some()));
        if let Some(said) = said {
            assert!(format!("{:?}", lines[0].1).contains(said));
        }
    }
}
