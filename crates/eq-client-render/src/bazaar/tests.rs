use super::*;
use crate::keys::Holder;
use crate::{clicks::testing::click, online::testing, real_clock::TestNow};
use bevy::{input::ButtonState, window::PrimaryWindow};
use eq_client_core::{
    ClientCommand, WorldEvent,
    bazaar::{BazaarEvent, BazaarListing},
    stamp::Stamped,
    world::BazaarStatus,
};
use std::{
    sync::mpsc::{Receiver, sync_channel},
    time::Duration,
};

pub(crate) fn online(at: Instant) -> OnlineState {
    let mut online = OnlineState::new(true);
    testing::generation(&mut online, GameDialect::Titanium);
    testing::news_at(
        &mut online,
        [WorldEvent::Entered {
            capabilities: vec![eq_client_core::Capability::BazaarSearching],
            choices: Vec::new(),
            session_id: 1,
            zone: "bazaar".into(),
            zone_id: eq_client_core::bazaar::ZONE_ID,
            player: Box::new(testing::player(12)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
        }],
        at,
    );
    testing::connect(&mut online, true);
    let mut trader = testing::pet(5, 12);
    trader.kind = eq_client_core::SpawnKind::Player;
    trader.pet_owner = None;
    trader.name = "Synthetic_Seller".into();
    testing::news_at(
        &mut online,
        [
            WorldEvent::Spawns(vec![trader]),
            WorldEvent::Bazaar(BazaarEvent::TraderSign { spawn: 5, on: true }),
        ],
        at,
    );
    online
}

fn app() -> (App, Receiver<ClientCommand>, Instant) {
    let at = Instant::now();
    let mut app = crate::testing::app();
    let (sender, received) = sync_channel(32);
    let mut outbox = Outbox::new(Some(sender));
    outbox.set_test_time(at);
    app.insert_resource(online(at))
        .insert_resource(outbox)
        .insert_resource(TestNow(at))
        .init_resource::<Form>()
        .init_resource::<bevy::text::FontCx>()
        .init_resource::<bevy::text::LayoutCx>()
        .init_resource::<bevy::clipboard::Clipboard>()
        .add_message::<KeyboardInput>()
        .add_systems(
            Update,
            (
                follow,
                open,
                focus,
                editor::synchronize,
                edit,
                input,
                availability,
                view::fill,
            )
                .chain(),
        );
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::BazaarSearch);
    app.update();
    (app, received, at)
}

fn at(app: &mut App, now: Instant) {
    app.insert_resource(TestNow(now));
    app.world_mut().resource_mut::<Outbox>().set_test_time(now);
    app.update();
}

fn action(app: &mut App, action: Action) -> Entity {
    app.world_mut().spawn((Button, action)).id()
}

fn query(app: &mut App) -> Entity {
    *app.world_mut()
        .resource_mut::<Form>()
        .words_mut(Field::Name) = "Synthetic".into();
    action(app, Action::Query)
}

fn news(app: &mut App, now: Instant, event: BazaarEvent) {
    testing::news_at(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Bazaar(event)],
        now,
    );
}

#[test]
fn bazaar_ui_click_and_paint_share_done_three_second_and_pending_gates() {
    let (mut app, received, start) = app();
    let query = query(&mut app);
    app.update();
    assert!(app.world().get::<Greyed>(query).is_none());
    crate::clicks::testing::press(&mut app, Some(query));
    assert!(received.try_recv().is_err());
    crate::clicks::testing::release(&mut app, Some(query));
    assert!(matches!(
        received.try_recv().unwrap(),
        ClientCommand::Bazaar(Stamped {
            command: BazaarCommand::Search { .. },
            ..
        })
    ));
    assert!(app.world().get::<Greyed>(query).is_some());
    click(&mut app, query);
    assert!(received.try_recv().is_err());
    news(
        &mut app,
        start + Duration::from_secs(1),
        BazaarEvent::SearchDone,
    );
    at(&mut app, start + Duration::from_millis(2999));
    assert!(app.world().get::<Greyed>(query).is_some());
    click(&mut app, query);
    assert!(received.try_recv().is_err());
    at(&mut app, start + Duration::from_secs(3));
    assert!(app.world().get::<Greyed>(query).is_none());
    click(&mut app, query);
    assert!(matches!(
        received.try_recv().unwrap(),
        ClientCommand::Bazaar(_)
    ));
    assert!(received.try_recv().is_err());
}

#[test]
fn bazaar_open_reset_close_and_reopen_never_send_or_clear_pending_pacing() {
    let (mut app, received, start) = app();
    let query = query(&mut app);
    click(&mut app, query);
    received.try_recv().unwrap();
    let reset = action(&mut app, Action::Reset);
    let refresh = action(&mut app, Action::RefreshTraders);
    click(&mut app, reset);
    click(&mut app, refresh);
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .bazaar()
            .status(),
        BazaarStatus::Waiting
    );
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::BazaarSearch);
    app.update();
    crate::chat::commands::testing::ask(&mut app, Open);
    at(&mut app, start + Duration::from_secs(5));
    assert!(
        app.world()
            .resource::<Shown>()
            .displayed(WindowId::BazaarSearch)
    );
    assert!(received.try_recv().is_err());
    assert!(app.world().get::<Greyed>(query).is_some());
}

#[test]
fn bazaar_normal_text_input_and_fresh_enter_submit_once_while_held_enter_is_inert() {
    let (mut app, received, start) = app();
    let mut queue = bevy::ecs::world::CommandQueue::default();
    let field = Commands::new(&mut queue, app.world())
        .spawn((Button, Field::Name, Node::default()))
        .with_children(|parent| {
            editor::spawn(
                parent,
                Field::Name,
                Node::default(),
                crate::theme::font(crate::theme::Size::Body),
                Color::WHITE,
            );
        })
        .id();
    queue.apply(app.world_mut());
    crate::clicks::testing::press(&mut app, Some(field));
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    let key = |logical_key, text, repeat| KeyboardInput {
        logical_key,
        key_code: KeyCode::Enter,
        state: ButtonState::Pressed,
        text,
        repeat,
        window,
    };
    app.world_mut().write_message(key(
        Key::Character("s".into()),
        Some("Synthetic".into()),
        false,
    ));
    app.world_mut().write_message(key(Key::Enter, None, false));
    app.update();
    assert!(matches!(
        received.try_recv().unwrap(),
        ClientCommand::Bazaar(_)
    ));
    assert!(!app.world().resource::<Typing>().gameplay_available());
    news(
        &mut app,
        start + Duration::from_secs(1),
        BazaarEvent::SearchDone,
    );
    at(&mut app, start + Duration::from_secs(3));
    app.world_mut().write_message(key(Key::Enter, None, true));
    app.update();
    assert!(received.try_recv().is_err());
    app.world_mut().write_message(key(Key::Enter, None, false));
    app.update();
    assert!(matches!(
        received.try_recv().unwrap(),
        ClientCommand::Bazaar(_)
    ));
    app.world_mut().write_message(key(Key::Escape, None, false));
    app.update();
    assert!(!app.world().resource::<Typing>().has(Holder::Bazaar));
    assert!(app.world().resource::<Typing>().escape_taken());
}

#[test]
fn bazaar_dropdown_does_not_retarget_a_delayed_choice_after_player_id_reuse() {
    let (mut app, received, start) = app();
    {
        let world = app.world_mut();
        let online = world.remove_resource::<OnlineState>().unwrap();
        let mut form = world.resource_mut::<Form>();
        assert_eq!(
            form.open_choices(Filter::Trader, online.world(), None)
                .len(),
            2
        );
        world.insert_resource(online);
    }
    let mut replacement = testing::pet(5, 12);
    replacement.kind = eq_client_core::SpawnKind::Player;
    replacement.name = "Replacement".into();
    replacement.pet_owner = None;
    testing::news_at(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [
            WorldEvent::Spawns(vec![replacement]),
            WorldEvent::Bazaar(BazaarEvent::TraderSign { spawn: 5, on: true }),
        ],
        start,
    );
    let world = app.world_mut();
    let online = world.remove_resource::<OnlineState>().unwrap();
    assert!(
        !world
            .resource_mut::<Form>()
            .choose(Filter::Trader, 1, online.world())
    );
    assert_eq!(world.resource::<Form>().criteria().unwrap().trader, None);
    world.insert_resource(online);
    assert!(received.try_recv().is_err());
}

#[test]
fn bazaar_seller_rows_keep_exact_incarnation_and_explicit_timeout_discards_partial_rows() {
    let (mut app, received, start) = app();
    let query = query(&mut app);
    click(&mut app, query);
    received.try_recv().unwrap();
    news(
        &mut app,
        start,
        BazaarEvent::Results(vec![BazaarListing {
            trader: Some(5),
            item_id: 1,
            serial: Some(2),
            name: "Synthetic item".into(),
            count: Some(1),
            price: 1001,
            stat: Some(0),
            listings: None,
        }]),
    );
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .bazaar_seller_name(0),
        Some("Synthetic_Seller")
    );
    let mut replacement = testing::pet(5, 12);
    replacement.kind = eq_client_core::SpawnKind::Player;
    replacement.name = "Different_Player".into();
    testing::news_at(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Spawns(vec![replacement])],
        start,
    );
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .bazaar_seller_name(0),
        None
    );
    // The ordinary world update drives the same expiry clock; no automatic send.
    app.world_mut().resource_mut::<OnlineState>().tick(
        start + Duration::from_secs(10),
        &eq_client_core::world::NoSpells,
    );
    at(&mut app, start + Duration::from_secs(10));
    let world = app.world().resource::<OnlineState>().world();
    assert_eq!(world.bazaar().status(), BazaarStatus::Expired);
    assert_eq!(world.bazaar().rows(), []);
    assert!(received.try_recv().is_err());
}

#[test]
fn bazaar_admission_and_dialect_changes_clear_queued_form_work_without_sending() {
    let (mut app, received, _) = app();
    {
        let mut asks = app.world_mut().resource_mut::<Asks>();
        asks.ask(Open);
        asks.forget(eq_client_state::asks::Moment::SessionEnded);
        assert_eq!(asks.waiting::<Open>(), None);
    }
    let _ = query(&mut app);
    {
        let mut form = app.world_mut().resource_mut::<Form>();
        form.submit = true;
        form.editing = Some(Field::Name);
    }
    crate::chat::commands::testing::ask(&mut app, Open);
    testing::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        2,
        testing::player(12),
    );
    app.update();
    assert_eq!(app.world().resource::<Form>().words(Field::Name), "");
    assert!(!app.world().resource::<Form>().submit);
    assert_eq!(crate::chat::commands::testing::waiting::<Open>(&app), None);
    assert!(!app.world().resource::<Typing>().has(Holder::Bazaar));
    testing::generation(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        GameDialect::EqMac,
    );
    app.update();
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::BazaarSearch);
    crate::chat::commands::testing::ask(&mut app, Open);
    app.update();
    assert!(
        !app.world()
            .resource::<Shown>()
            .displayed(WindowId::BazaarSearch)
    );
    assert!(received.try_recv().is_err());
}

#[test]
fn bazaar_expired_selected_trader_blocks_query_instead_of_broadening_to_any() {
    let (mut app, received, start) = app();
    let query = query(&mut app);
    {
        let world = app.world_mut();
        let online = world.remove_resource::<OnlineState>().unwrap();
        let mut form = world.resource_mut::<Form>();
        form.open_choices(Filter::Trader, online.world(), None);
        assert!(form.choose(Filter::Trader, 1, online.world()));
        world.insert_resource(online);
    }
    let mut replacement = testing::pet(5, 12);
    replacement.kind = eq_client_core::SpawnKind::Player;
    replacement.pet_owner = None;
    testing::news_at(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [
            WorldEvent::Spawns(vec![replacement]),
            WorldEvent::Bazaar(BazaarEvent::TraderSign { spawn: 5, on: true }),
        ],
        start,
    );
    app.update();
    assert!(app.world().resource::<Form>().criteria().is_err());
    assert!(app.world().get::<Greyed>(query).is_some());
    click(&mut app, query);
    assert!(received.try_recv().is_err());
    {
        let world = app.world_mut();
        let online = world.remove_resource::<OnlineState>().unwrap();
        let mut form = world.resource_mut::<Form>();
        form.open_choices(Filter::Trader, online.world(), None);
        assert!(form.choose(Filter::Trader, 0, online.world()));
        world.insert_resource(online);
    }
    click(&mut app, query);
    assert!(
        matches!(received.try_recv().unwrap(), ClientCommand::Bazaar(request)
        if matches!(&request.command, BazaarCommand::Search { criteria } if criteria.trader.is_none()))
    );
    assert!(received.try_recv().is_err());
}

#[test]
fn bazaar_query_searches_with_no_trader_known_and_says_why_when_it_cannot() {
    let (mut app, received, start) = app();
    let said = |app: &App| {
        app.world()
            .resource::<ChatState>()
            .history
            .lines(eq_client_core::chat::ChatTab::All)
            .iter()
            .map(|line| line.1.message.text.clone())
            .collect::<Vec<_>>()
    };
    news(
        &mut app,
        start,
        BazaarEvent::TraderSign {
            spawn: 5,
            on: false,
        },
    );
    let empty = action(&mut app, Action::Query);
    click(&mut app, empty);
    assert!(received.try_recv().is_err());
    assert!(
        said(&app)
            .iter()
            .any(|line| line.contains("choose a filter")),
        "{:?}",
        said(&app)
    );
    let query = query(&mut app);
    app.update();
    assert!(app.world().get::<Greyed>(query).is_none());
    click(&mut app, query);
    assert!(matches!(
        received.try_recv().unwrap(),
        ClientCommand::Bazaar(_)
    ));
    click(&mut app, query);
    assert!(received.try_recv().is_err());
    assert!(
        said(&app)
            .iter()
            .any(|line| line.contains("Wait for the last search to finish")),
        "{:?}",
        said(&app)
    );
}
