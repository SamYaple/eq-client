//! Synthetic right-click requests and the shared visible refusal path.
use super::*;
use crate::{
    online::{OnlineState, testing},
    outbox::{Outbox, Refusal},
    windows::{Shown, WindowId},
};
use eq_client_core::inventory::InventoryCommand;
use eq_client_core::items::ItemCommand;
use eq_client_core::{Capability, ClientCommand, WorldEvent, books::Book};
use eq_client_core::{inventory::InventoryAnswer, stamp::Admitted};
use eq_client_core::{poisons::PoisonCommand, stamp::Stamp, stamp::Stamped};

fn online(reading: bool) -> OnlineState {
    let mut online = OnlineState::new(true);
    testing::news(
        &mut online,
        [WorldEvent::Entered {
            capabilities: if reading {
                vec![
                    Capability::Reading,
                    Capability::Inventory,
                    Capability::Meals,
                    Capability::GameplayDepartures,
                ]
            } else {
                Vec::new()
            },
            choices: Vec::new(),
            session_id: 7,
            zone: "qeytoqrg".into(),
            player: Box::new(testing::player(9)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    testing::connect(&mut online, true);
    let mut note = crate::preview::items().into_iter().next().unwrap();
    note.slot = InventorySlot(23);
    note.bag_slots = 0;
    note.book = Some(Book {
        file: "SyntheticText".into(),
        kind: 0,
    });
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![note]));
    online
}

fn click(online: &OnlineState, sender: &Outbox, shown: &mut Shown) {
    right_click(
        InventorySlot(23),
        online,
        sender,
        shown,
        &mut InventoryState::default(),
        |_| panic!("unexpected click effect"),
    );
}

#[test]
fn reading_click_posts_the_current_slot_without_inventing_text_or_opening_a_window() {
    let online = online(true);
    let before = online.world().inventory().clone();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let sender = Outbox::new(Some(tx));
    let mut shown = Shown::default();
    click(&online, &sender, &mut shown);
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Item(Stamped { stamp: Stamp { session_id: 7, .. }, command: ItemCommand::Read { selection, revision, .. } }) if revision == before.revision() && selection.slot() == InventorySlot(23)
    ));
    assert!(rx.try_recv().is_err());
    assert_eq!(sender.take_refused(), []);
    assert_eq!(online.world().inventory(), &before);
    assert!(online.world().reading().is_none());
    assert!(!shown.is_open(WindowId::Note));
    assert!(!shown.is_open(WindowId::Book));
}

#[test]
fn reading_post_refusals_reach_chat_once_without_a_second_window_notice() {
    for (case, expected) in [
        (0, Refusal::Offline),
        (1, Refusal::Unavailable(Capability::Reading)),
        (2, Refusal::Busy),
        (3, Refusal::Ended),
        (4, Refusal::Away),
    ] {
        let mut online = online(case != 1);
        if case == 4 {
            testing::link(&mut online, eq_client_core::world::Link::Zoning);
        }
        let (tx, rx) = std::sync::mpsc::sync_channel(usize::from(case != 2));
        let mut receiver = Some(rx);
        let sender = Outbox::new((case != 0).then_some(tx));
        if case == 3 {
            drop(receiver.take());
        }
        let mut shown = Shown::default();
        click(&online, &sender, &mut shown);
        if let Some(receiver) = &receiver {
            assert!(receiver.try_recv().is_err());
        }
        assert!(!shown.is_open(WindowId::Note));
        assert!(!shown.is_open(WindowId::Book));
        let mut app = App::new();
        app.insert_resource(sender)
            .init_resource::<crate::chat::ChatState>()
            .init_resource::<eq_client_state::asks::Asks>()
            .add_systems(Update, crate::chat::refusals::show);
        app.update();
        let history = &app.world().resource::<crate::chat::ChatState>().history;
        let lines = history.lines(eq_client_core::chat::ChatTab::System);
        assert_eq!(lines.len(), 1, "case {case}");
        assert_eq!(lines[0].1.message.text, expected.text(), "case {case}");
        app.update();
        assert_eq!(
            app.world()
                .resource::<crate::chat::ChatState>()
                .history
                .lines(eq_client_core::chat::ChatTab::System)
                .len(),
            1,
            "case {case}"
        );
    }
}

#[test]
fn queued_readable_projection_and_stale_inventory_do_not_submit_reads() {
    use eq_client_core::inventory::{InventoryActor, InventoryMove, MoveQuantity, MoveRules};
    let mut online = online(true);
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    let sender = Outbox::new(Some(tx));
    let request = Stamp {
        session_id: 7,
        created: std::time::Instant::now(),
    }
    .on(InventoryMove {
        revision: online.world().inventory().revision(),
        sequence: None,
        from: InventorySlot(23),
        to: InventorySlot::CURSOR,
        quantity: MoveQuantity::Whole,
    });
    let actor = InventoryActor {
        bank_access: false,
        class: Some(1),
        deity: None,
        dual_wield: None,
        race: 1,
        level: 1,
        trade_slots: 0,
        trade_no_drop: false,
        world_container: false,
    };
    online
        .queue_inventory_move(request, actor, &sender)
        .unwrap();
    let ClientCommand::Inventory(Stamped {
        stamp,
        command: InventoryCommand::Move(request),
    }) = rx.try_recv().unwrap()
    else {
        panic!("move");
    };
    let request = stamp.on(request);
    let mut state = InventoryState::default();
    right_click(
        InventorySlot::CURSOR,
        &online,
        &sender,
        &mut Shown::default(),
        &mut state,
        |_| panic!("unexpected click effect"),
    );
    assert!(rx.try_recv().is_err());
    assert_eq!(
        state.refused,
        ["Finish the queued item moves before reading"]
    );
    assert!(online.world().reading().is_none());
    let update = online
        .world()
        .worker_inventory()
        .plan_move_for(MoveRules::EqEmu, &request.command, actor)
        .unwrap();
    testing::news(
        &mut online,
        [WorldEvent::InventoryAnswer(Admitted {
            session_id: request.stamp.session_id,
            event: InventoryAnswer::Action {
                revision: request.command.revision,
                sequence: request.command.sequence,
                update: Some(update),
                error: None,
            },
        })],
    );
    assert!(!online.world().inventory_moves_pending());
    testing::inventory(&mut online, InventoryUpdate::Invalidated);
    state.read_slot(InventorySlot::CURSOR, &online, &sender);
    assert!(rx.try_recv().is_err());
    assert_eq!(
        state.refused,
        [
            "Finish the queued item moves before reading",
            "Wait for current inventory before reading"
        ]
    );
    assert!(online.world().reading().is_none());
}

fn poisoned(offered: bool) -> OnlineState {
    let mut online = OnlineState::new(true);
    testing::news(
        &mut online,
        [WorldEvent::Entered {
            capabilities: if offered {
                vec![Capability::Inventory, Capability::ApplyingPoison]
            } else {
                vec![Capability::Inventory]
            },
            choices: Vec::new(),
            session_id: 7,
            zone: "qeytoqrg".into(),
            player: Box::new(testing::player(9)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    testing::connect(&mut online, true);
    let mut vial = crate::preview::items().into_iter().next().unwrap();
    vial.slot = InventorySlot(23);
    vial.bag_slots = 0;
    vial.book = None;
    vial.rules.item_type = eq_network_game::poisons::POISON_ITEM_TYPE;
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![vial]));
    online
}

#[test]
fn a_poison_right_clicked_goes_on_from_its_slot_and_stays_until_the_server_says() {
    let online = poisoned(true);
    let before = online.world().inventory().clone();
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    let sender = Outbox::new(Some(tx));
    let mut shown = Shown::default();
    click(&online, &sender, &mut shown);
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Poison(Stamped {
            stamp: Stamp { session_id: 7, .. },
            command: PoisonCommand::Apply {
                slot: InventorySlot(23),
                ..
            }
        })
    ));
    assert!(rx.try_recv().is_err());
    assert_eq!(sender.take_refused(), []);
    assert_eq!(online.world().inventory(), &before);
}

#[test]
fn a_poison_on_a_server_without_it_is_refused_in_chat() {
    let online = poisoned(false);
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    let sender = Outbox::new(Some(tx));
    click(&online, &sender, &mut Shown::default());
    assert!(rx.try_recv().is_err());
    assert_eq!(
        sender.take_refused(),
        [Refusal::Unavailable(Capability::ApplyingPoison)]
    );
}

#[test]
fn a_poison_in_a_bag_falls_to_the_ordinary_item_use() {
    let mut online = poisoned(true);
    let mut bag = crate::preview::items().into_iter().next().unwrap();
    bag.slot = InventorySlot(24);
    bag.bag_slots = 4;
    bag.book = None;
    let mut vial = bag.clone();
    vial.slot = InventorySlot(24).child(0).unwrap();
    vial.bag_slots = 0;
    vial.rules.item_type = eq_network_game::poisons::POISON_ITEM_TYPE;
    testing::inventory(
        &mut online,
        InventoryUpdate::Snapshot(vec![bag, vial.clone()]),
    );
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    let sender = Outbox::new(Some(tx));
    right_click(
        vial.slot,
        &online,
        &sender,
        &mut Shown::default(),
        &mut InventoryState::default(),
        |_| panic!("unexpected click effect"),
    );
    assert!(
        !matches!(
            rx.try_recv(),
            Ok(ClientCommand::Poison(Stamped {
                command: PoisonCommand::Apply { .. },
                ..
            }))
        ),
        "a bag slot is not the program's item use"
    );
}

#[test]
fn right_tap_does_nothing_during_a_non_song_cast() {
    let mut source = online(true);
    testing::news(
        &mut source,
        [WorldEvent::Spell(eq_client_core::SpellUpdate::Began {
            caster_id: 9,
            spell_id: 10,
            duration_ms: 1000,
        })],
    );
    assert!(source.world().casting().holds_actions());
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    click(&source, &Outbox::new(Some(tx)), &mut Shown::default());
    assert!(rx.try_recv().is_err());
}

#[test]
fn right_tap_courtesy_reads_once_but_keeps_pending_and_hard_item_use_holds() {
    let mut source = online(true);
    testing::spell(
        &mut source,
        eq_client_core::SpellUpdate::Began {
            caster_id: 9,
            spell_id: 10,
            duration_ms: 1000,
        },
    );
    testing::casting_options(&mut source, true);
    assert!(source.world().casting().holds_actions());
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let sender = Outbox::new(Some(tx));
    click(&source, &sender, &mut Shown::default());
    assert!(matches!(rx.try_recv(), Ok(ClientCommand::Item(Stamped {
        command: ItemCommand::Read { selection, .. }, ..
    })) if selection.slot() == InventorySlot(23)));
    assert!(source.world().reading().is_none());
    testing::pending_cast(&mut source, Some(11));
    click(&source, &sender, &mut Shown::default());
    assert!(rx.try_recv().is_err());
    testing::pending_cast(&mut source, None);
    let mut meal = crate::preview::items().remove(0);
    meal.slot = InventorySlot(23);
    meal.bag_slots = 0;
    meal.book = None;
    meal.rules.item_type = 14;
    testing::inventory(&mut source, InventoryUpdate::Snapshot(vec![meal]));
    click(&source, &sender, &mut Shown::default());
    assert!(
        rx.try_recv().is_err(),
        "meal use did not inherit book permission"
    );
}

#[test]
fn right_tap_courtesy_opens_the_current_bag_without_a_worker_request() {
    let mut source = online(true);
    let mut bag = crate::preview::items().remove(0);
    bag.slot = InventorySlot(23);
    bag.bag_slots = 4;
    bag.book = None;
    testing::inventory(&mut source, InventoryUpdate::Snapshot(vec![bag]));
    testing::spell(
        &mut source,
        eq_client_core::SpellUpdate::Began {
            caster_id: 9,
            spell_id: 10,
            duration_ms: 1000,
        },
    );
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let sender = Outbox::new(Some(tx));
    let mut shown = Shown::default();
    let before = shown.is_open(WindowId::Bag(23));
    click(&source, &sender, &mut shown);
    assert_eq!(shown.is_open(WindowId::Bag(23)), before);
    testing::casting_options(&mut source, true);
    click(&source, &sender, &mut shown);
    assert_ne!(shown.is_open(WindowId::Bag(23)), before);
    assert!(rx.try_recv().is_err());
}

#[test]
fn right_tap_routes_a_meal_and_click_effect_only_from_top_level_slots() {
    use eq_client_core::inventory::{ClickEffect, ClickKind};
    let mut source = online(true);
    let mut item = crate::preview::items().remove(0);
    item.slot = InventorySlot(23);
    item.bag_slots = 0;
    item.book = None;
    item.rules.item_type = 14;
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    let sender = Outbox::new(Some(tx));
    testing::inventory(&mut source, InventoryUpdate::Snapshot(vec![item.clone()]));
    click(&source, &sender, &mut Shown::default());
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Food(Stamped {
            stamp: Stamp { session_id: 7, .. },
            command: FoodCommand::Consume {
                slot: InventorySlot(23)
            }
        })
    ));
    assert!(rx.try_recv().is_err());
    item.rules.item_type = 0;
    item.activation.effect = Some(ClickEffect {
        spell_id: 45,
        kind: ClickKind::Click,
        required_level: 1,
        effect_level: 1,
        cast_time_ms: 1000,
        recast_delay_seconds: 0,
        recast_type: 0,
    });
    for (slot, expected) in [(InventorySlot(23), true), (InventorySlot(251), false)] {
        item.slot = slot;
        testing::inventory(&mut source, InventoryUpdate::Snapshot(vec![item.clone()]));
        let mut used = false;
        right_click(
            slot,
            &source,
            &sender,
            &mut Shown::default(),
            &mut InventoryState::default(),
            |_| used = true,
        );
        assert_eq!(used, expected);
    }
}
