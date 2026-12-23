use super::*;
use crate::controls_base::{Button, Interaction};
use crate::inventory::move_testing;
use crate::online::testing;
use eq_client_core::stamp::Stamped;
use eq_client_core::{
    Capability, WorldEvent,
    inventory::{InventoryMove, InventorySlot, InventoryUpdate, MoveRules},
};

fn online() -> OnlineState {
    let mut online = OnlineState::new(true);
    testing::news(
        &mut online,
        [WorldEvent::Entered {
            capabilities: vec![Capability::Inventory],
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
    let mut item = crate::preview::items().into_iter().next().unwrap();
    item.slot = InventorySlot::CURSOR;
    item.bag_slots = 0;
    item.stack_count = Some(7);
    item.rules.stack_size = 20;
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item]));
    online
}

/// A player with these coins on the cursor and nothing else there, on a
/// server that does or doesn't offer destroying coins.
fn with_cursor_coins(cursor: eq_client_core::Coins, offered: bool) -> OnlineState {
    let mut online = OnlineState::new(true);
    let mut capabilities = vec![Capability::Inventory];
    if offered {
        capabilities.push(Capability::DestroyingCoins);
    }
    testing::news(
        &mut online,
        [
            WorldEvent::Entered {
                capabilities,
                choices: Vec::new(),
                session_id: 7,
                zone: "qeytoqrg".into(),
                player: Box::new(testing::player(9)),
                far_clip: None,
                server: eq_client_core::server_rules::Server::EqEmu,
                zone_id: 0,
            },
            WorldEvent::Coins(eq_client_core::Coins::default()),
            WorldEvent::CoinsElsewhere {
                cursor,
                bank: eq_client_core::Coins::default(),
                given: eq_client_core::Coins::default(),
                offered: eq_client_core::Coins::default(),
            },
        ],
    );
    testing::connect(&mut online, true);
    testing::inventory(&mut online, InventoryUpdate::Snapshot(Vec::new()));
    online
}

fn platinum_and_gold() -> eq_client_core::Coins {
    eq_client_core::Coins {
        platinum: 3,
        gold: 2,
        ..eq_client_core::Coins::default()
    }
}

/// The coin destroys sent, in order.
fn destroyed(rx: &std::sync::mpsc::Receiver<ClientCommand>) -> Vec<(Coin, u32)> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .map(|command| match command {
            ClientCommand::Coins(Stamped {
                stamp: Stamp { session_id: 7, .. },
                command: CoinCommand::Destroy { destroy, .. },
            }) => (destroy.coin, destroy.amount),
            other => panic!("a coin destroy expected, got {other:?}"),
        })
        .collect()
}

#[test]
fn coins_on_the_cursor_take_the_destroy_button_and_dialog_scripts_click() {
    // A script's `click("destroy")` and dialog answer press these same
    // entities (the Select-tagged button and the dialog's Yes and No), so
    // a script destroys coins exactly as it destroys an item today.
    let (tx, rx) = std::sync::mpsc::sync_channel(8);
    let mut app = crate::testing::app();
    app.insert_resource(with_cursor_coins(platinum_and_gold(), true))
        .insert_resource(Outbox::new(Some(tx)))
        .init_resource::<InventoryState>()
        .init_resource::<Asked>()
        .add_systems(Update, (input, crate::confirm::buttons).chain());
    app.world_mut()
        .resource_mut::<crate::windows::Shown>()
        .open(crate::windows::WindowId::Inventory);
    let select = app
        .world_mut()
        .spawn((Button, Interaction::None, Node::default(), Action::Select))
        .id();
    let answer = |app: &mut App, yes| {
        app.world_mut()
            .spawn((Button, Interaction::None, crate::confirm::AnswerButton(yes)))
            .id()
    };
    let (no, yes) = (answer(&mut app, false), answer(&mut app, true));
    crate::clicks::testing::click(&mut app, select);
    assert_eq!(
        app.world().resource::<Asked>().question(),
        Some(Question::DestroyCoins {
            session_id: 7,
            coins: platinum_and_gold()
        })
    );
    assert_eq!(
        app.world().resource::<InventoryState>().actions.message,
        "Destroy 3 platinum? This cannot be undone. 2 gold stays on the cursor."
    );
    // No keeps the coins and sends nothing.
    crate::clicks::testing::click(&mut app, no);
    app.update();
    assert!(
        !app.world()
            .resource::<InventoryState>()
            .destruction
            .selecting()
    );
    assert!(app.world().resource::<Asked>().question().is_none());
    assert_eq!(destroyed(&rx), []);
    // Yes sends one destroy, of the first kind, the most valuable first,
    // once, as the program sends one move (read R49-11 d). The gold
    // stays on the cursor as the server holds it (6.512c).
    crate::clicks::testing::click(&mut app, select);
    crate::clicks::testing::click(&mut app, yes);
    app.update();
    assert_eq!(destroyed(&rx), [(Coin::Platinum, 3)]);
    app.update();
    assert_eq!(destroyed(&rx), []);
    assert!(
        !app.world()
            .resource::<InventoryState>()
            .destruction
            .selecting()
    );
}

#[test]
fn a_refused_destroy_says_nothing_was_destroyed() {
    // A queue with no room: the one destroy is refused.
    let online = with_cursor_coins(platinum_and_gold(), true);
    let (tx, rx) = std::sync::mpsc::sync_channel(0);
    let outbox = Outbox::new(Some(tx));
    let (mut state, mut asked) = (InventoryState::default(), Asked::default());
    state
        .destroy_action(Action::Select, &online, &outbox, &mut asked, Instant::now())
        .unwrap();
    let refusal = state
        .destroy_action(
            Action::Confirm,
            &online,
            &outbox,
            &mut asked,
            Instant::now(),
        )
        .unwrap_err();
    assert_eq!(
        refusal.to_string(),
        "Too many requests at once; try again; nothing was destroyed"
    );
    assert_eq!(destroyed(&rx), []);
    assert!(!state.destruction.selecting());
}

#[test]
fn an_unanswered_question_closes_after_ten_seconds_as_a_no() {
    // The program's dialog is timed, 10 s (read R49-11 b). A script that
    // answers nothing gets the same No.
    let (tx, rx) = std::sync::mpsc::sync_channel(8);
    let mut app = crate::testing::app();
    app.insert_resource(with_cursor_coins(platinum_and_gold(), true))
        .insert_resource(Outbox::new(Some(tx)))
        .init_resource::<InventoryState>()
        .init_resource::<Asked>()
        .add_systems(Update, (crate::confirm::settle, input).chain());
    app.world_mut()
        .resource_mut::<crate::windows::Shown>()
        .open(crate::windows::WindowId::Inventory);
    let select = app
        .world_mut()
        .spawn((Button, Interaction::None, Node::default(), Action::Select))
        .id();
    crate::clicks::testing::click(&mut app, select);
    let age = |app: &mut App, by: std::time::Duration| {
        app.world_mut().resource_mut::<Asked>().age(by);
    };
    age(&mut app, std::time::Duration::from_secs(9));
    app.update();
    assert!(app.world().resource::<Asked>().question().is_some());
    age(&mut app, std::time::Duration::from_secs(1));
    app.update();
    assert!(app.world().resource::<Asked>().question().is_none());
    assert!(
        !app.world()
            .resource::<InventoryState>()
            .destruction
            .selecting()
    );
    assert_eq!(destroyed(&rx), []);
}

#[test]
fn the_dialog_asks_with_the_installations_string_else_our_words() {
    let online = with_cursor_coins(platinum_and_gold(), true);
    let names = crate::spellbook::SpellNames::default();
    let question = Question::DestroyCoins {
        session_id: 7,
        coins: platinum_and_gold(),
    };
    // A synthetic stand-in for string 0x80d.
    let messages =
        crate::hud::messages::Messages::parse("EQST0002\n0 1\n2061 Synthetic coin question?\n");
    assert_eq!(
        question.text(&names, &online, Some(&messages), None),
        "Synthetic coin question?"
    );
    let ours = "Destroy 3 platinum? This cannot be undone. 2 gold stays on the cursor.";
    assert_eq!(question.text(&names, &online, None, None), ours);
    let lacking = crate::hud::messages::Messages::parse("EQST0002\n0 0\n");
    assert_eq!(question.text(&names, &online, Some(&lacking), None), ours);
}

#[test]
fn the_first_kind_on_the_cursor_is_the_one_destroyed_whole() {
    // This client's own coin controls hold one kind on the cursor at a
    // time (`coins::click` puts the cursor's coins down first), so two
    // kinds come only from what the server says the cursor holds.
    let coins = |platinum, gold, silver, copper| eq_client_core::Coins {
        platinum,
        gold,
        silver,
        copper,
    };
    let first = |coins| destroyed_kind(coins).map(|kind| (kind.coin, kind.amount));
    assert_eq!(first(coins(0, 0, 0, 5)), Some((Coin::Copper, 5)));
    assert_eq!(first(coins(0, 0, 3, 5)), Some((Coin::Silver, 3)));
    assert_eq!(first(coins(0, 2, 3, 5)), Some((Coin::Gold, 2)));
    assert_eq!(first(coins(1, 2, 3, 5)), Some((Coin::Platinum, 1)));
    assert_eq!(first(coins(0, 0, 0, 0)), None);
    assert_eq!(
        coins_question(coins(0, 0, 0, 5)),
        "Destroy 5 copper? This cannot be undone."
    );
    assert_eq!(
        coins_question(coins(0, 2, 3, 0)),
        "Destroy 2 gold? This cannot be undone. 3 silver stays on the cursor."
    );
}

#[test]
fn a_server_that_does_not_take_destroying_coins_is_never_asked() {
    let online = with_cursor_coins(platinum_and_gold(), false);
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let outbox = Outbox::new(Some(tx));
    let (mut state, mut asked) = (InventoryState::default(), Asked::default());
    let refusal = state
        .destroy_action(Action::Select, &online, &outbox, &mut asked, Instant::now())
        .unwrap_err();
    assert_eq!(refusal.to_string(), COINS_UNOFFERED);
    assert!(asked.question().is_none());
    assert!(!state.destruction.selecting());
    assert_eq!(destroyed(&rx), []);
}

#[test]
fn coins_that_change_after_the_question_are_not_destroyed() {
    let mut online = with_cursor_coins(platinum_and_gold(), true);
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let outbox = Outbox::new(Some(tx));
    let (mut state, mut asked) = (InventoryState::default(), Asked::default());
    state
        .destroy_action(Action::Select, &online, &outbox, &mut asked, Instant::now())
        .unwrap();
    testing::news(
        &mut online,
        [WorldEvent::CoinsElsewhere {
            cursor: eq_client_core::Coins {
                gold: 2,
                ..eq_client_core::Coins::default()
            },
            bank: eq_client_core::Coins::default(),
            given: eq_client_core::Coins::default(),
            offered: eq_client_core::Coins::default(),
        }],
    );
    assert!(
        state
            .destroy_action(
                Action::Confirm,
                &online,
                &outbox,
                &mut asked,
                Instant::now()
            )
            .is_err()
    );
    assert!(asked.question().is_none());
    assert!(!state.destruction.selecting());
    assert_eq!(destroyed(&rx), []);
}

#[test]
fn an_item_on_the_cursor_is_destroyed_as_before_whatever_coins_are_there() {
    let mut online = online();
    testing::news(
        &mut online,
        [
            WorldEvent::Coins(eq_client_core::Coins::default()),
            WorldEvent::CoinsElsewhere {
                cursor: platinum_and_gold(),
                bank: eq_client_core::Coins::default(),
                given: eq_client_core::Coins::default(),
                offered: eq_client_core::Coins::default(),
            },
        ],
    );
    let (tx, _rx) = std::sync::mpsc::sync_channel(4);
    let outbox = Outbox::new(Some(tx));
    let (mut state, mut asked) = (InventoryState::default(), Asked::default());
    state
        .destroy_action(Action::Select, &online, &outbox, &mut asked, Instant::now())
        .unwrap();
    assert!(matches!(
        asked.question(),
        Some(Question::DestroyItem { session_id: 7, .. })
    ));
    assert!(state.destruction.coins.is_none());
}

#[test]
fn coins_read_most_valuable_first() {
    let coins = |platinum, gold, silver, copper| eq_client_core::Coins {
        platinum,
        gold,
        silver,
        copper,
    };
    assert_eq!(coins_text(coins(0, 0, 0, 5)), "5 copper");
    assert_eq!(coins_text(coins(1, 0, 0, 5)), "1 platinum and 5 copper");
    assert_eq!(
        coins_text(coins(1, 2, 3, 4)),
        "1 platinum, 2 gold, 3 silver and 4 copper"
    );
}

#[test]
fn ordinary_destroy_button_and_dialog_yes_no_share_the_confirmation_owner() {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = crate::testing::app();
    app.insert_resource(online())
        .insert_resource(Outbox::new(Some(tx)))
        .init_resource::<InventoryState>()
        .init_resource::<Asked>()
        .add_systems(Update, (input, crate::confirm::buttons).chain());
    app.world_mut()
        .resource_mut::<crate::windows::Shown>()
        .open(crate::windows::WindowId::Inventory);
    let select = app
        .world_mut()
        .spawn((Button, Interaction::None, Node::default(), Action::Select))
        .id();
    let no = app
        .world_mut()
        .spawn((
            Button,
            Interaction::None,
            crate::confirm::AnswerButton(false),
        ))
        .id();
    let yes = app
        .world_mut()
        .spawn((
            Button,
            Interaction::None,
            crate::confirm::AnswerButton(true),
        ))
        .id();
    crate::clicks::testing::click(&mut app, select);
    assert!(
        app.world()
            .resource::<InventoryState>()
            .destruction
            .selecting()
    );
    assert!(rx.try_recv().is_err());
    crate::clicks::testing::click(&mut app, no);
    app.update();
    assert!(
        !app.world()
            .resource::<InventoryState>()
            .destruction
            .selecting()
    );
    assert!(rx.try_recv().is_err());
    crate::clicks::testing::click(&mut app, select);
    // The question waits while another window is in front.
    crate::keys::testing::lose_window(&mut app);
    app.update();
    app.update();
    assert!(
        app.world()
            .resource::<InventoryState>()
            .destruction
            .selecting()
    );
    assert!(rx.try_recv().is_err());
    crate::clicks::testing::click(&mut app, yes);
    app.update();
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Destroy(_),
            ..
        })
    ));
    app.update();
    assert!(rx.try_recv().is_err());
}

#[test]
fn fast_item_destroy_submits_the_current_item_once_without_opening_the_question() {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = crate::testing::app();
    app.insert_resource(online())
        .insert_resource(Outbox::new(Some(tx)))
        .insert_resource(crate::options::OptionsState::new(
            &eq_client_core::options::Options {
                fast_item_destroy: true,
                ..Default::default()
            },
        ))
        .init_resource::<InventoryState>()
        .init_resource::<Asked>()
        .add_systems(Update, input);
    app.world_mut()
        .resource_mut::<crate::windows::Shown>()
        .open(crate::windows::WindowId::Inventory);
    let select = app
        .world_mut()
        .spawn((Button, Interaction::None, Node::default(), Action::Select))
        .id();
    crate::clicks::testing::click(&mut app, select);
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Destroy(_),
            ..
        })
    ));
    assert!(
        !app.world()
            .resource::<InventoryState>()
            .destruction
            .selecting()
    );
    app.update();
    assert!(rx.try_recv().is_err());
}

/// `/fastdrop` lifts only the item drop's question: a destroy still
/// asks (6.536).
#[test]
fn a_destroy_still_asks_with_fast_drop_on() {
    let online = online();
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let outbox = Outbox::new(Some(tx));
    let mut state = InventoryState::default();
    let options = crate::options::OptionsState::new(&eq_client_core::options::Options {
        no_safe_drop: eq_client_core::options::NoSafeDrop::Fast,
        ..Default::default()
    });
    assert_eq!(
        options.options.no_safe_drop,
        eq_client_core::options::NoSafeDrop::Fast
    );
    let mut asked = Asked::default();
    state
        .destroy_action(Action::Select, &online, &outbox, &mut asked, Instant::now())
        .unwrap();
    assert!(matches!(
        asked.question(),
        Some(Question::DestroyItem { session_id: 7, .. })
    ));
    assert!(rx.try_recv().is_err());
}

#[test]
fn cancel_and_confirm_use_one_frozen_whole_cursor_and_never_remove_locally() {
    let online = online();
    let before = online.world().inventory().clone();
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let outbox = Outbox::new(Some(tx));
    let (mut state, mut asked) = (InventoryState::default(), Asked::default());
    state
        .destroy_action(Action::Select, &online, &outbox, &mut asked, Instant::now())
        .unwrap();
    assert!(matches!(
        asked.question(),
        Some(Question::DestroyItem { session_id: 7, .. })
    ));
    assert!(rx.try_recv().is_err());
    state
        .destroy_action(Action::Cancel, &online, &outbox, &mut asked, Instant::now())
        .unwrap();
    assert!(asked.question().is_none());
    assert!(
        state
            .destroy_action(
                Action::Confirm,
                &online,
                &outbox,
                &mut asked,
                Instant::now()
            )
            .is_err()
    );
    assert!(rx.try_recv().is_err());
    state
        .destroy_action(Action::Select, &online, &outbox, &mut asked, Instant::now())
        .unwrap();
    state
        .destroy_action(
            Action::Confirm,
            &online,
            &outbox,
            &mut asked,
            Instant::now(),
        )
        .unwrap();
    let ClientCommand::Inventory(Stamped {
        command: InventoryCommand::Destroy(request),
        ..
    }) = rx.try_recv().unwrap()
    else {
        panic!("typed destruction expected");
    };
    assert_eq!(request.revision, before.revision());
    assert_eq!(request.item, before.items()[&InventorySlot::CURSOR]);
    assert_eq!(request.item.stack_count, Some(7));
    assert!(
        state
            .destroy_action(
                Action::Confirm,
                &online,
                &outbox,
                &mut asked,
                Instant::now()
            )
            .is_ok()
    );
    assert!(
        state
            .destroy_action(Action::Select, &online, &outbox, &mut asked, Instant::now())
            .is_ok()
    );
    assert!(rx.try_recv().is_err());
    assert_eq!(online.world().inventory(), &before);
    assert!(!state.destruction_result(8, request.revision, None));
    assert!(state.destruction_result(7, request.revision, Some("Fixture refusal")));
    assert!(!state.destruction_result(7, request.revision, None));
    assert!(state.actions.message.contains("Fixture refusal"));
}

#[test]
fn replacement_quantity_change_and_link_reset_void_consent_without_a_packet() {
    for case in 0..3 {
        let mut online = online();
        let (tx, rx) = std::sync::mpsc::sync_channel(2);
        let outbox = Outbox::new(Some(tx));
        let (mut state, mut asked) = (InventoryState::default(), Asked::default());
        state
            .destroy_action(Action::Select, &online, &outbox, &mut asked, Instant::now())
            .unwrap();
        if case == 2 {
            testing::link(&mut online, eq_client_core::world::Link::Zoning);
        } else {
            let mut replacement =
                online.world().inventory().items()[&InventorySlot::CURSOR].clone();
            if case == 1 {
                replacement.stack_count = Some(6);
            }
            testing::inventory(&mut online, InventoryUpdate::Set(vec![replacement]));
        }
        assert!(
            state
                .destroy_action(
                    Action::Confirm,
                    &online,
                    &outbox,
                    &mut asked,
                    Instant::now()
                )
                .is_err()
        );
        assert!(state.destruction.selected.is_none());
        assert!(asked.question().is_none());
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn queue_failure_releases_confirmation_and_reset_does_not_replay() {
    let online = online();
    let (tx, rx) = std::sync::mpsc::sync_channel(0);
    let outbox = Outbox::new(Some(tx));
    let (mut state, mut asked) = (InventoryState::default(), Asked::default());
    state
        .destroy_action(Action::Select, &online, &outbox, &mut asked, Instant::now())
        .unwrap();
    assert!(
        state
            .destroy_action(
                Action::Confirm,
                &online,
                &outbox,
                &mut asked,
                Instant::now()
            )
            .is_err()
    );
    assert!(state.destruction.pending.is_none());
    assert!(state.destruction.selected.is_none());
    assert!(rx.try_recv().is_err());
    state.forget();
    assert!(
        state
            .destroy_action(
                Action::Confirm,
                &online,
                &outbox,
                &mut asked,
                Instant::now()
            )
            .is_err()
    );
}

#[test]
fn unsupported_provider_and_populated_containers_never_open_confirmation() {
    for unsupported_provider in [true, false] {
        let mut online = online();
        if unsupported_provider {
            testing::change_rules(&mut online, |rules| {
                rules.inventory_moves.value = Some(MoveRules::Quarm);
            });
        } else {
            let mut bag = online.world().inventory().items()[&InventorySlot::CURSOR].clone();
            bag.bag_slots = 4;
            bag.stack_count = None;
            let mut content = bag.clone();
            content.slot = InventorySlot(331);
            content.bag_slots = 0;
            testing::inventory(&mut online, InventoryUpdate::Set(vec![bag, content]));
        }
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let outbox = Outbox::new(Some(tx));
        let (mut state, mut asked) = (InventoryState::default(), Asked::default());
        assert!(
            state
                .destroy_action(Action::Select, &online, &outbox, &mut asked, Instant::now())
                .is_err()
        );
        assert!(asked.question().is_none());
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn empty_cursor_and_inflight_destroy_presses_are_quiet_and_never_queue_future_items() {
    let (tx, rx) = std::sync::mpsc::sync_channel(8);
    let mut app = crate::testing::app();
    let mut online = online();
    testing::inventory(&mut online, InventoryUpdate::Snapshot(Vec::new()));
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(tx)))
        .init_resource::<InventoryState>()
        .init_resource::<Asked>()
        .add_systems(Update, (input, crate::confirm::buttons).chain());
    app.world_mut()
        .resource_mut::<crate::windows::Shown>()
        .open(crate::windows::WindowId::Inventory);
    let select = app
        .world_mut()
        .spawn((Button, Interaction::None, Node::default(), Action::Select))
        .id();
    let yes = app
        .world_mut()
        .spawn((
            Button,
            Interaction::None,
            crate::confirm::AnswerButton(true),
        ))
        .id();
    crate::clicks::testing::click(&mut app, select);
    assert_eq!(app.world().resource::<InventoryState>().actions.message, "");
    assert!(app.world().resource::<Asked>().question().is_none());
    assert!(rx.try_recv().is_err());

    let item = self::online().world().inventory().items()[&InventorySlot::CURSOR].clone();
    testing::inventory(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        InventoryUpdate::Cursor(vec![item.clone()]),
    );
    app.update();
    assert!(
        rx.try_recv().is_err(),
        "an empty press cannot bind a later arrival"
    );
    crate::clicks::testing::click(&mut app, select);
    crate::clicks::testing::click(&mut app, yes);
    app.update();
    let ClientCommand::Inventory(Stamped {
        stamp,
        command: InventoryCommand::Destroy(request),
    }) = rx.try_recv().unwrap()
    else {
        panic!("one explicit destroy expected");
    };
    assert_eq!(request.item, item);
    crate::clicks::testing::click(&mut app, select);
    app.update();
    assert!(rx.try_recv().is_err());
    assert!(app.world().resource::<Asked>().question().is_none());
    assert_eq!(app.world().resource::<InventoryState>().actions.message, "");
    assert!(
        app.world_mut()
            .resource_mut::<InventoryState>()
            .destruction_result(stamp.session_id, request.revision, None)
    );
    assert_eq!(app.world().resource::<InventoryState>().actions.message, "");
}

#[test]
fn item_destroy_question_uses_installed_2043_with_the_current_name() {
    let online = online();
    let item = &online.world().inventory().items()[&InventorySlot::CURSOR];
    let question = CursorItem {
        session_id: 7,
        choice: online.world().choose_item(InventorySlot::CURSOR).unwrap(),
        item_id: item.details.id,
    }
    .question();
    let messages =
        crate::hud::messages::Messages::parse("EQST0002\n0 0\n2043 Installed destroy %1?\n");
    let names = crate::spellbook::SpellNames::default();
    assert_eq!(
        question.text(&names, &online, Some(&messages), None),
        format!("Installed destroy {}?", item.details.name)
    );
    let missing = crate::hud::messages::Messages::parse("EQST0002\n0 0\n2044 Another prompt\n");
    for catalog in [None, Some(&missing)] {
        assert_eq!(
            question.text(&names, &online, catalog, None),
            format!("Permanently destroy {}?", item.details.name)
        );
    }
}

fn two_item_dialog(outbox: Outbox) -> (App, Entity, Entity) {
    let mut app = crate::testing::app();
    let mut online = online();
    let mut first = online.world().inventory().items()[&InventorySlot::CURSOR].clone();
    first.slot = InventorySlot(23);
    let mut second = first.clone();
    second.slot = InventorySlot(24);
    second.details.id += 1;
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![first, second]));
    app.insert_resource(online)
        .insert_resource(outbox)
        .init_resource::<InventoryState>()
        .init_resource::<Asked>()
        .add_systems(Update, (input, crate::confirm::buttons).chain());
    app.world_mut()
        .resource_mut::<crate::windows::Shown>()
        .open(crate::windows::WindowId::Inventory);
    let select = app
        .world_mut()
        .spawn((Button, Interaction::None, Node::default(), Action::Select))
        .id();
    let yes = app
        .world_mut()
        .spawn((
            Button,
            Interaction::None,
            crate::confirm::AnswerButton(true),
        ))
        .id();
    (app, select, yes)
}

#[test]
fn two_real_slot_pickups_and_dialog_confirmations_send_independent_destroys() {
    use eq_client_core::{inventory::InventoryAnswer, stamp::Admitted};
    let (tx, rx) = std::sync::mpsc::sync_channel(8);
    let pickup_sender = Outbox::new(Some(tx.clone()));
    let (mut app, select, yes) = two_item_dialog(Outbox::new(Some(tx)));
    for slot in [23, 24] {
        app.world_mut()
            .resource_scope(|world, mut state: Mut<InventoryState>| {
                state.left_click_slot(
                    InventorySlot(slot),
                    true,
                    false,
                    &mut world.resource_mut::<OnlineState>(),
                    &pickup_sender,
                );
            });
        let ClientCommand::Inventory(Stamped {
            stamp,
            command: InventoryCommand::Move(pickup),
        }) = rx.try_recv().unwrap()
        else {
            panic!("ordinary pickup expected");
        };
        let update = InventoryUpdate::Prediction(
            app.world()
                .resource::<OnlineState>()
                .world()
                .inventory()
                .items()
                .values()
                .cloned()
                .collect(),
        );
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [WorldEvent::InventoryAnswer(Admitted {
                session_id: stamp.session_id,
                event: InventoryAnswer::Action {
                    revision: pickup.revision,
                    sequence: pickup.sequence,
                    update: Some(update),
                    error: None,
                },
            })],
        );
        app.world_mut()
            .resource_scope(|world, mut state: Mut<InventoryState>| {
                state.action_result(
                    stamp.session_id,
                    pickup.revision,
                    None,
                    true,
                    world.resource::<OnlineState>().world().inventory(),
                );
            });
        crate::clicks::testing::click(&mut app, select);
        assert!(app.world().resource::<Asked>().question().is_some());
        crate::clicks::testing::click(&mut app, yes);
        app.update();
        let ClientCommand::Inventory(Stamped {
            stamp,
            command: InventoryCommand::Destroy(destroy),
        }) = rx.try_recv().unwrap()
        else {
            panic!("explicit destroy expected");
        };
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [WorldEvent::InventoryAnswer(Admitted {
                session_id: stamp.session_id,
                event: InventoryAnswer::Action {
                    revision: destroy.revision,
                    sequence: None,
                    update: Some(InventoryUpdate::DestroyCursor),
                    error: None,
                },
            })],
        );
        assert!(
            app.world_mut()
                .resource_mut::<InventoryState>()
                .destruction_result(stamp.session_id, destroy.revision, None)
        );
        app.update();
        assert!(
            !app.world()
                .resource::<OnlineState>()
                .world()
                .inventory()
                .items()
                .contains_key(&InventorySlot::CURSOR)
        );
        assert!(rx.try_recv().is_err());
    }
}

/// Takes one from the stack of seven in slot 23, which leaves the session
/// unsure of the cursor until the server has had its time to refuse.
fn take_one(
    app: &mut App,
    rx: &std::sync::mpsc::Receiver<ClientCommand>,
) -> Stamped<InventoryMove> {
    app.world_mut()
        .resource_scope(|world, outbox: Mut<Outbox>| {
            move_testing::send(
                &mut world.resource_mut::<OnlineState>(),
                (&outbox, rx),
                (InventorySlot(23), InventorySlot::CURSOR),
                Some(1),
            )
        })
}

fn tell(app: &mut App, update: InventoryUpdate) {
    testing::inventory(&mut app.world_mut().resource_mut::<OnlineState>(), update);
    app.update();
}

fn destroys(rx: &std::sync::mpsc::Receiver<ClientCommand>) -> Vec<InventoryDestroy> {
    rx.try_iter()
        .map(|command| match command {
            ClientCommand::Inventory(Stamped {
                command: InventoryCommand::Destroy(destroy),
                ..
            }) => *destroy,
            other => panic!("a destroy expected, got {other:?}"),
        })
        .collect()
}

#[test]
fn a_destroy_pressed_before_the_move_settles_asks_once_it_has() {
    let (tx, rx) = std::sync::mpsc::sync_channel(8);
    let (mut app, select, yes) = two_item_dialog(Outbox::new(Some(tx)));
    let pickup = take_one(&mut app, &rx);
    // Pressed again and again, from before the session's own result on.
    crate::clicks::testing::click(&mut app, select);
    assert!(app.world().resource::<Asked>().question().is_none());
    move_testing::answer(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        &pickup,
        None,
    );
    crate::clicks::testing::click(&mut app, select);
    assert!(app.world().resource::<Asked>().question().is_none());
    assert_eq!(
        app.world().resource::<InventoryState>().actions.message,
        "Destroy waits for the last move to settle"
    );
    tell(&mut app, InventoryUpdate::Settled);
    assert!(matches!(
        app.world().resource::<Asked>().question(),
        Some(Question::DestroyItem { session_id: 7, .. })
    ));
    assert_eq!(destroys(&rx), [], "nothing goes without its question");
    crate::clicks::testing::click(&mut app, yes);
    app.update();
    let sent = destroys(&rx);
    let world = app.world().resource::<OnlineState>().world();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].item.stack_count, Some(1));
    assert_eq!(sent[0].revision, world.inventory().revision());
}

/// The whole of a slot may be destroyed at once, so its question is often
/// open when the move settles.
#[test]
fn an_open_destroy_question_stays_when_the_move_settles() {
    let (tx, rx) = std::sync::mpsc::sync_channel(8);
    let (mut app, select, yes) = two_item_dialog(Outbox::new(Some(tx)));
    let pickup = app
        .world_mut()
        .resource_scope(|world, outbox: Mut<Outbox>| {
            move_testing::send(
                &mut world.resource_mut::<OnlineState>(),
                (&outbox, &rx),
                (InventorySlot(23), InventorySlot::CURSOR),
                None,
            )
        });
    move_testing::answer(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        &pickup,
        None,
    );
    crate::clicks::testing::click(&mut app, select);
    let asked = app.world().resource::<Asked>().question();
    assert!(asked.is_some());
    tell(&mut app, InventoryUpdate::Settled);
    // Something eaten from another slot is no reason either.
    tell(
        &mut app,
        InventoryUpdate::Consume {
            slot: InventorySlot(24),
            charge: false,
        },
    );
    assert_eq!(app.world().resource::<Asked>().question(), asked);
    crate::clicks::testing::click(&mut app, yes);
    app.update();
    assert_eq!(destroys(&rx).len(), 1);
}

#[test]
fn a_waiting_destroy_never_takes_another_item() {
    for cause in 0..5 {
        let (tx, rx) = std::sync::mpsc::sync_channel(8);
        let (mut app, select, _) = two_item_dialog(Outbox::new(Some(tx)));
        let pickup = take_one(&mut app, &rx);
        crate::clicks::testing::click(&mut app, select);
        let refusal = (cause == 0).then_some("Server refused");
        move_testing::answer(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            &pickup,
            refusal,
        );
        app.update();
        let another = {
            let world = app.world().resource::<OnlineState>().world();
            let mut item = world.inventory().items()[&InventorySlot(23)].clone();
            item.slot = InventorySlot::CURSOR;
            item.stack_count = Some(1);
            item
        };
        match cause {
            // Refused, so the cursor is empty; then the like of it arrives.
            0 => tell(&mut app, InventoryUpdate::Cursor(vec![another])),
            // The server puts an equal item there.
            1 => tell(&mut app, InventoryUpdate::Set(vec![another])),
            // The next one waiting moves up.
            2 => {
                tell(&mut app, InventoryUpdate::Cursor(vec![another]));
                tell(&mut app, InventoryUpdate::Remove(InventorySlot::CURSOR));
            }
            3 => {
                app.world_mut()
                    .resource_mut::<crate::windows::Shown>()
                    .close(crate::windows::WindowId::Inventory);
                app.update();
                app.world_mut()
                    .resource_mut::<crate::windows::Shown>()
                    .open(crate::windows::WindowId::Inventory);
            }
            _ => testing::admit(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                8,
                testing::player(9),
            ),
        }
        if cause != 4 {
            tell(&mut app, InventoryUpdate::Settled);
        }
        app.update();
        assert!(
            app.world().resource::<Asked>().question().is_none(),
            "cause={cause}"
        );
        assert!(
            !app.world().resource::<InventoryState>().destruction.held(),
            "cause={cause}"
        );
        assert_eq!(destroys(&rx), [], "cause={cause}");
    }
}

#[test]
fn a_destroy_that_waits_too_long_says_so() {
    let (tx, rx) = std::sync::mpsc::sync_channel(8);
    let (mut app, select, _) = two_item_dialog(Outbox::new(Some(tx)));
    take_one(&mut app, &rx);
    crate::clicks::testing::click(&mut app, select);
    let later = Instant::now() + SETTLE_WAIT;
    app.world_mut()
        .resource_scope(|world, mut state: Mut<InventoryState>| {
            let online = world.resource::<OnlineState>();
            assert_eq!(state.held_destroy(online.world(), false, later), None);
            assert!(!state.destruction.held());
            assert_eq!(
                state.refused,
                ["The last move has not settled; press Destroy again"]
            );
        });
    assert_eq!(destroys(&rx), []);
}

#[test]
fn queued_items_do_not_replace_the_current_item_in_destroy_consent_or_submission() {
    let online = queued_cursor_online();
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = crate::testing::app();
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(tx)))
        .init_resource::<InventoryState>()
        .init_resource::<Asked>()
        .add_systems(Update, (input, crate::confirm::buttons).chain());
    app.world_mut()
        .resource_mut::<crate::windows::Shown>()
        .open(crate::windows::WindowId::Inventory);
    let select = app
        .world_mut()
        .spawn((Button, Interaction::None, Node::default(), Action::Select))
        .id();
    let no = app
        .world_mut()
        .spawn((
            Button,
            Interaction::None,
            crate::confirm::AnswerButton(false),
        ))
        .id();
    let yes = app
        .world_mut()
        .spawn((
            Button,
            Interaction::None,
            crate::confirm::AnswerButton(true),
        ))
        .id();
    crate::clicks::testing::click(&mut app, select);
    assert!(matches!(
        app.world().resource::<Asked>().question(),
        Some(Question::DestroyItem {
            session_id: 7,
            item_id: 12056,
            ..
        })
    ));
    assert!(rx.try_recv().is_err());
    crate::clicks::testing::click(&mut app, no);
    app.update();
    assert!(app.world().resource::<Asked>().question().is_none());
    assert!(rx.try_recv().is_err());
    crate::clicks::testing::click(&mut app, select);
    crate::clicks::testing::click(&mut app, yes);
    app.update();
    let ClientCommand::Inventory(Stamped {
        command: InventoryCommand::Destroy(request),
        ..
    }) = rx.try_recv().unwrap()
    else {
        panic!("expected the current item's explicit Destroy request");
    };
    assert_eq!(request.item.details.id, 12056);
    // Submission is not a received deletion. No queued successor is destroyed.
    let inventory = app.world().resource::<OnlineState>().world().inventory();
    assert_eq!(inventory.items()[&InventorySlot::CURSOR].details.id, 12056);
    assert_eq!(inventory.queued().count(), 2);
    app.update();
    assert!(rx.try_recv().is_err());
}

fn queued_cursor_online() -> OnlineState {
    let mut online = online();
    let mut current = online.world().inventory().items()[&InventorySlot::CURSOR].clone();
    current.details.id = 12056;
    current.details.name = "Held item fixture".into();
    let mut first = current.clone();
    first.details.id = 24990;
    first.details.name = "First queued fixture".into();
    let mut second = current.clone();
    second.details.id = 14751;
    second.details.name = "Second queued fixture".into();
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![current]));
    testing::inventory(&mut online, InventoryUpdate::Cursor(vec![first]));
    testing::inventory(&mut online, InventoryUpdate::Cursor(vec![second]));
    online
}

#[test]
fn a_current_item_question_cannot_destroy_a_successor_promoted_before_yes() {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = crate::testing::app();
    app.insert_resource(queued_cursor_online())
        .insert_resource(Outbox::new(Some(tx)))
        .init_resource::<InventoryState>()
        .init_resource::<Asked>()
        .add_systems(Update, (input, crate::confirm::buttons).chain());
    app.world_mut()
        .resource_mut::<crate::windows::Shown>()
        .open(crate::windows::WindowId::Inventory);
    let select = app
        .world_mut()
        .spawn((Button, Interaction::None, Node::default(), Action::Select))
        .id();
    let yes = app
        .world_mut()
        .spawn((
            Button,
            Interaction::None,
            crate::confirm::AnswerButton(true),
        ))
        .id();
    crate::clicks::testing::click(&mut app, select);
    assert!(matches!(
        app.world().resource::<Asked>().question(),
        Some(Question::DestroyItem { item_id: 12056, .. })
    ));
    testing::inventory(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        InventoryUpdate::Remove(InventorySlot::CURSOR),
    );
    crate::clicks::testing::click(&mut app, yes);
    app.update();
    assert!(rx.try_recv().is_err());
    assert!(app.world().resource::<Asked>().question().is_none());
    let inventory = app.world().resource::<OnlineState>().world().inventory();
    assert_eq!(inventory.items()[&InventorySlot::CURSOR].details.id, 24990);
    assert_eq!(inventory.queued().count(), 1);
    crate::clicks::testing::click(&mut app, select);
    assert!(matches!(
        app.world().resource::<Asked>().question(),
        Some(Question::DestroyItem { item_id: 24990, .. })
    ));
    assert!(rx.try_recv().is_err());
}
