use super::*;
use eq_client_core::merchant::MerchantItem;
use eq_client_core::stamp::Stamped;
use eq_client_core::{loot::LootUpdate, merchant::MerchantUpdate};
use std::collections::BTreeMap;

fn pending(place: u16) -> PendingLoot {
    PendingLoot::new(
        crate::outbox::Stamp {
            session_id: 5,
            created: std::time::Instant::now(),
        },
        eq_client_core::loot::LootRequest::Item {
            corpse_id: 9,
            own_id: 7,
            place,
            auto: true,
        },
    )
}

#[test]
fn loot_receipt_releases_only_matching_manual_pending_and_stops_auto() {
    let mut trade = TradeState {
        loot: Some(LootWindow {
            name: "Corpse".into(),
            opening: None,
            pending: Some(pending(0)),
            loot_all: true,
        }),
        ..TradeState::default()
    };
    trade.received(1);
    assert_eq!(
        trade
            .loot
            .as_ref()
            .unwrap()
            .pending
            .and_then(PendingLoot::place),
        Some(0)
    );
    assert!(!trade.loot.as_ref().unwrap().loot_all);
    trade.received(0);
    assert_eq!(trade.loot.as_ref().unwrap().pending, None);
    assert!(!trade.loot.as_ref().unwrap().loot_all);
}

fn eqmac_loot_world() -> super::super::online::OnlineState {
    use eq_client_core::{WorldEvent, WorldUpdate, world::NoSpells};
    let mut online = super::super::online::OnlineState::new(false);
    super::super::online::testing::admit(&mut online, 5, super::super::online::testing::player(7));
    online.open_loot(9);
    let item = crate::preview::items().remove(0);
    for event in [
        WorldEvent::Loot(LootUpdate::Item {
            place: 0,
            item: Box::new(item),
        }),
        WorldEvent::Loot(LootUpdate::Listed { corpse_id: 9 }),
    ] {
        online.tell(
            &WorldUpdate::Game(event),
            std::time::Instant::now(),
            &NoSpells,
        );
    }
    online
}

#[test]
fn eqmac_loot_all_and_armed_auto_loop_send_nothing_but_manual_take_sends() {
    let online = eqmac_loot_world();
    let (sender, receiver) = std::sync::mpsc::sync_channel(8);
    let mut app = App::new();
    app.insert_resource(TradeState {
        loot: Some(LootWindow {
            name: "Corpse".into(),
            opening: None,
            pending: None,
            loot_all: false,
        }),
        ..TradeState::default()
    })
    .insert_resource(online)
    .insert_resource(crate::outbox::Outbox::new(Some(sender)))
    .init_resource::<windows::Shown>()
    .init_resource::<crate::notices::Lines>()
    .init_resource::<super::super::chat::ChatState>()
    .init_resource::<crate::ViewerSettings>()
    .init_resource::<crate::inventory::InventoryState>()
    .init_resource::<crate::hud::messages::Messages>()
    .init_resource::<super::super::escape::Escape>()
    .init_resource::<ButtonInput<KeyCode>>()
    .add_systems(Update, (super::super::online::carry_as, input).chain());
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = eq_client_assets::ui::InstalledClient::EqMac;
    crate::keys::testing::install(&mut app);
    crate::clicks::testing::install(&mut app);
    app.world_mut().spawn((
        Window {
            focused: true,
            ..default()
        },
        bevy::window::PrimaryWindow,
    ));
    let all = app
        .world_mut()
        .spawn((Button, Action::TakeAll, Interaction::None))
        .id();
    crate::clicks::testing::click(&mut app, all);
    assert!(receiver.try_recv().is_err());
    assert!(
        !app.world()
            .resource::<TradeState>()
            .loot
            .as_ref()
            .unwrap()
            .loot_all
    );
    // Also refuse an already-armed loop, independently of the UI entry.
    app.world_mut()
        .resource_mut::<TradeState>()
        .loot
        .as_mut()
        .unwrap()
        .loot_all = true;
    app.update();
    assert!(receiver.try_recv().is_err());
    let one = app
        .world_mut()
        .spawn((
            Button,
            Action::Take {
                place: 0,
                auto: false,
            },
            Interaction::None,
        ))
        .id();
    crate::clicks::testing::click(&mut app, one);
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Looting(Stamped {
            command: LootCommand::Take { place: 0, .. },
            ..
        }))
    ));
    assert_eq!(
        app.world()
            .resource::<TradeState>()
            .loot
            .as_ref()
            .unwrap()
            .pending
            .and_then(PendingLoot::place),
        Some(0)
    );
    assert!(receiver.try_recv().is_err());
}

/// A world where the player has this corpse and merchant open.
fn trading(
    corpse: Option<u16>,
    merchant: Option<(u16, BTreeMap<u32, MerchantItem>)>,
) -> super::super::online::OnlineState {
    use eq_client_core::{WorldEvent, WorldUpdate, world::NoSpells};
    let mut online = super::super::online::OnlineState::new(false);
    let mut news = Vec::new();
    if let Some(corpse_id) = corpse {
        online.open_loot(corpse_id);
        news.push(WorldEvent::Loot(LootUpdate::Opened {
            response: eq_client_core::loot::LootResponse::Normal,
            coins: eq_client_core::Coins::default(),
        }));
        news.push(WorldEvent::Loot(LootUpdate::Listed { corpse_id }));
    }
    if let Some((merchant_id, stock)) = merchant {
        news.push(WorldEvent::Merchant(MerchantUpdate::Opened {
            merchant_id,
            accepted: true,
            rate: 1.0,
        }));
        news.extend(
            stock
                .into_values()
                .map(|entry| WorldEvent::Merchant(MerchantUpdate::Item(Box::new(entry)))),
        );
    }
    for event in news {
        online.tell(
            &WorldUpdate::Game(event),
            std::time::Instant::now(),
            &NoSpells,
        );
    }
    online
}

#[test]
fn a_loot_window_being_dragged_follows_the_pointer_while_its_rows_change() {
    use bevy::math::{Affine2, DVec2};
    let mut app = App::new();
    app.insert_resource(TradeState {
        loot: Some(LootWindow {
            name: "Corpse".into(),
            opening: None,
            pending: None,
            loot_all: false,
        }),
        ..TradeState::default()
    })
    .insert_resource(trading(Some(7), None))
    .init_resource::<ButtonInput<MouseButton>>()
    .init_resource::<windows::DragState>()
    .init_resource::<crate::skinned::Skinned>()
    .add_systems(Update, (present, windows::input).chain());
    let mut window = Window {
        focused: true,
        resolution: bevy::window::WindowResolution::new(800, 600),
        ..default()
    };
    window.set_physical_cursor_position(Some(DVec2::new(100.0, 100.0)));
    let window = app
        .world_mut()
        .spawn((window, bevy::window::PrimaryWindow))
        .id();
    app.update();
    let panel = |app: &mut App| {
        app.world_mut()
            .query_filtered::<Entity, With<Panel>>()
            .single(app.world())
            .unwrap()
    };
    let frame = panel(&mut app);
    // Where the UI layout puts the window: 300 by 200 at (24, 110).
    app.world_mut().entity_mut(frame).insert((
        ComputedNode {
            size: Vec2::new(300.0, 200.0),
            inverse_scale_factor: 1.0,
            ..default()
        },
        UiGlobalTransform::from(Affine2::from_translation(Vec2::new(174.0, 210.0))),
    ));
    let title = app
        .world_mut()
        .query_filtered::<Entity, With<windows::TitleBar>>()
        .single(app.world())
        .unwrap();
    *app.world_mut().get_mut::<Interaction>(title).unwrap() = Interaction::Pressed;
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.update();
    // A loot reply changes the rows while the pointer moves on.
    app.world_mut().resource_mut::<TradeState>().changed();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_physical_cursor_position(Some(DVec2::new(140.0, 120.0)));
    app.update();
    assert_eq!(panel(&mut app), frame);
    let node = app.world().get::<Node>(frame).unwrap();
    assert_eq!((node.left, node.top), (px(64.0), px(130.0)));
}

#[test]
fn one_wheel_turn_scrolls_only_the_list_on_top() {
    use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
    let mut app = App::new();
    app.add_message::<MouseWheel>()
        .init_resource::<windows::pointer::Wheel>()
        .add_systems(
            Update,
            (windows::pointer::wheel, windows::pointer::scroll).chain(),
        );
    let mut window = Window::default();
    window.set_physical_cursor_position(Some(bevy::math::DVec2::new(100.0, 100.0)));
    let window = app
        .world_mut()
        .spawn((window, bevy::window::PrimaryWindow))
        .id();
    // The merchant's list dragged over the loot list, both long enough to scroll.
    let list = |app: &mut App, rows: Rows, stack: u32| {
        app.world_mut()
            .spawn((
                rows,
                windows::pointer::TakesWheel,
                Node {
                    overflow: Overflow::scroll_y(),
                    ..default()
                },
                InheritedVisibility::VISIBLE,
                ScrollPosition(Vec2::new(0.0, 50.0)),
                ComputedNode {
                    size: Vec2::new(200.0, 200.0),
                    content_size: Vec2::new(200.0, 1000.0),
                    inverse_scale_factor: 1.0,
                    ..default()
                },
                bevy::ui::ComputedStackIndex(stack),
                UiGlobalTransform::from(bevy::math::Affine2::from_translation(Vec2::new(
                    100.0, 100.0,
                ))),
            ))
            .id()
    };
    let (below, above) = (
        list(&mut app, Rows::Loot, 1),
        list(&mut app, Rows::Merchant, 2),
    );
    app.world_mut().write_message(MouseWheel {
        unit: MouseScrollUnit::Line,
        x: 0.0,
        y: -1.0,
        window,
        phase: bevy::input::touch::TouchPhase::Moved,
    });
    app.update();
    let offset = |entity| app.world().get::<ScrollPosition>(entity).unwrap().y;
    assert!(offset(above) > 50.0);
    assert!((offset(below) - 50.0).abs() < f32::EPSILON);
}

#[test]
fn containers_with_contents_are_not_offered_for_sale() {
    let items: BTreeMap<_, _> = crate::preview::items()
        .into_iter()
        .map(|item| (item.slot, item))
        .collect();
    let by_slot = |slot| &items[&eq_client_core::inventory::InventorySlot(slot)];
    // The backpack (22) holds rations; the satchel (23) holds arrows.
    assert!(holds_items(by_slot(22), &items));
    assert!(!holds_items(by_slot(13), &items));
    let mut emptied = items.clone();
    emptied.retain(|slot, _| slot.0 != 261);
    assert!(!holds_items(by_slot(23), &emptied));
}

#[test]
fn long_lists_scroll_inside_the_window_while_its_buttons_stay_outside() {
    let stock: BTreeMap<u32, MerchantItem> = crate::preview::items()
        .into_iter()
        .cycle()
        .take(30)
        .zip(1u32..)
        .map(|(item, slot)| {
            (
                slot,
                MerchantItem {
                    slot,
                    price: 10,
                    quantity: 0,
                    item,
                },
            )
        })
        .collect();
    let mut app = App::new();
    app.insert_resource(TradeState {
        merchant: Some(MerchantWindow {
            name: "Merchant".into(),
            chosen: None,
        }),
        ..TradeState::default()
    })
    .insert_resource(trading(None, Some((8, stock))))
    .init_resource::<crate::skinned::Skinned>()
    .add_systems(Update, present);
    app.update();
    let world = app.world_mut();
    let in_list = |world: &World, entity: Entity| {
        std::iter::successors(Some(entity), |entity| {
            world.get::<ChildOf>(*entity).map(ChildOf::parent)
        })
        .any(|entity| world.get::<Rows>(entity) == Some(&Rows::Merchant))
    };
    let buttons: Vec<(Entity, Action)> = world
        .query::<(Entity, &Action)>()
        .iter(world)
        .map(|(entity, action)| (entity, *action))
        .collect();
    assert_eq!(
        buttons
            .iter()
            .filter(|(entity, action)| matches!(action, Action::Buy(_)) && in_list(world, *entity))
            .count(),
        30
    );
    let done = buttons
        .iter()
        .find(|(_, action)| *action == Action::EndShop)
        .unwrap()
        .0;
    assert!(!in_list(world, done));
    // A rebuild, as after a sale, keeps the list where the player scrolled it.
    let mut lists = world.query_filtered::<&mut ScrollPosition, With<Rows>>();
    lists.single_mut(world).unwrap().y = 120.0;
    world.resource_mut::<TradeState>().changed();
    app.update();
    let world = app.world_mut();
    assert!(
        (world
            .query_filtered::<&ScrollPosition, With<Rows>>()
            .single(world)
            .unwrap()
            .y
            - 120.0)
            .abs()
            < 0.001
    );
}

#[test]
fn coins_format_by_denomination() {
    assert_eq!(coin_text(0), "0c");
    assert_eq!(coin_text(1234), "1p 2g 3s 4c");
    assert_eq!(coin_text(1005), "1p 5c");
}

#[test]
fn a_refused_item_ends_its_request_and_looting_everything() {
    let mut trade = TradeState {
        loot: Some(LootWindow {
            name: "a rat".into(),
            opening: None,
            pending: Some(pending(0)),
            loot_all: true,
        }),
        ..TradeState::default()
    };
    trade.taken(1, true);
    assert_eq!(
        trade
            .loot
            .as_ref()
            .unwrap()
            .pending
            .and_then(PendingLoot::place),
        Some(0)
    );
    trade.taken(0, false);
    let window = trade.loot.as_ref().unwrap();
    assert_eq!(window.pending, None);
    assert!(!window.loot_all);
    // Windows the world closed close too.
    trade.follow(&ClientWorld::default());
    assert!(trade.loot.is_none());
}

#[test]
fn a_window_closes_only_once_the_server_is_told() {
    let mut online = super::super::online::OnlineState::new(true);
    crate::online::testing::admit(
        &mut online,
        1,
        eq_client_core::PlayerState {
            name: "Example".into(),
            titanium_environment: None,
            titanium_profile_type: None,
            titanium_profile_expansions: None,
            titanium_aa_game_master: None,
            base_attributes: None,
            spawn_id: 7,
            race: 1,
            gender: 0,
            class: Some(2),
            deity: None,
            level: 1,
            position: eq_client_core::WorldPosition::default(),
            mana: 0,
            endurance: None,
            skills: None,
            practice_points: None,
            languages: None,
            intoxication: None,
            disciplines: None,
            spell_refresh_ms: None,
            memorized_spells: [None; 8],
            size: 6.0,
            walk_speed: 0.0,
            run_speed: 0.0,
            hp_percent: Some(100),
            appearance: eq_client_core::outfit::Appearance::default(),
            listing: eq_client_core::listing::Listing::default(),
            name_parts: eq_client_core::names::NameParts::default(),
            posture: None,
        },
    );
    // A command queue that can no longer take anything.
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    drop(receiver);
    let mut app = App::new();
    app.init_resource::<windows::Shown>();
    crate::keys::testing::install(&mut app);
    online.open_loot(9);
    app.insert_resource(online)
        .insert_resource(TradeState {
            loot: Some(LootWindow {
                name: "a rat".into(),
                opening: None,
                pending: None,
                loot_all: false,
            }),
            ..TradeState::default()
        })
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .init_resource::<crate::notices::Lines>()
        .init_resource::<super::super::chat::ChatState>()
        .init_resource::<crate::ViewerSettings>()
        .init_resource::<crate::inventory::InventoryState>()
        .init_resource::<crate::hud::messages::Messages>()
        .init_resource::<super::super::escape::Escape>()
        .init_resource::<ButtonInput<KeyCode>>()
        .add_systems(Update, input);
    crate::clicks::testing::install(&mut app);
    app.world_mut().spawn((
        Window {
            focused: true,
            ..default()
        },
        bevy::window::PrimaryWindow,
    ));
    let end = app
        .world_mut()
        .spawn((Button, Action::EndLoot, Interaction::None))
        .id();
    crate::clicks::testing::click(&mut app, end);
    assert!(app.world().resource::<TradeState>().loot.is_some());
}

#[test]
fn an_unanswered_shop_request_yields_to_the_latest_request_and_to_any_opened_shop() {
    use eq_client_core::{WorldEvent, WorldUpdate};
    let mut online = super::super::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(7));
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let outbox = crate::outbox::Outbox::new(Some(tx));
    let mut trade = TradeState::default();
    let stamp = outbox.stamp(online.world()).unwrap();
    trade
        .open_shop(online.world(), &outbox, stamp, 8, 7)
        .unwrap();
    assert_eq!(trade.opening_shop(online.world()), Some(8));
    // A later request supersedes one the server never answered.
    let stamp = outbox.stamp(online.world()).unwrap();
    trade
        .open_shop(online.world(), &outbox, stamp, 9, 7)
        .unwrap();
    assert_eq!(trade.opening_shop(online.world()), Some(9));
    assert_eq!(rx.try_iter().count(), 2);
    // Whichever shop the server opens settles the pending request.
    shop_opened(&mut online, 8);
    let _ = trade.merchant_news(
        &WorldUpdate::Game(WorldEvent::Merchant(MerchantUpdate::Opened {
            merchant_id: 8,
            accepted: true,
            rate: 1.0,
        })),
        online.world(),
    );
    assert!(trade.opening_shop(online.world()).is_none());
    assert_eq!(
        online.world().merchant().map(|shop| shop.merchant_id),
        Some(8)
    );
}

/// The server opening this merchant for the player at a neutral rate.
fn shop_opened(online: &mut super::super::online::OnlineState, merchant_id: u16) {
    use eq_client_core::{WorldEvent, WorldUpdate, world::NoSpells};
    online.tell(
        &WorldUpdate::Game(WorldEvent::Merchant(MerchantUpdate::Opened {
            merchant_id,
            accepted: true,
            rate: 1.0,
        })),
        std::time::Instant::now(),
        &NoSpells,
    );
}

#[test]
fn the_mac_era_window_prices_at_the_merchants_rate_and_refuses_a_buy_the_purse_cant_cover() {
    use eq_client_core::{WorldEvent, WorldUpdate, world::NoSpells};
    let mut online = super::super::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(7));
    let tell = |online: &mut super::super::online::OnlineState, event| {
        online.tell(
            &WorldUpdate::Game(event),
            std::time::Instant::now(),
            &NoSpells,
        );
    };
    tell(
        &mut online,
        WorldEvent::Merchant(MerchantUpdate::Opened {
            merchant_id: 8,
            accepted: true,
            rate: 1.25,
        }),
    );
    let mut item = crate::preview::items().remove(0);
    item.details.price = Some(10);
    tell(
        &mut online,
        WorldEvent::Merchant(MerchantUpdate::Item(Box::new(MerchantItem {
            slot: 3,
            price: 10,
            quantity: 0,
            item: item.clone(),
        }))),
    );
    tell(
        &mut online,
        WorldEvent::Coins(eq_client_core::Coins {
            copper: 12,
            ..eq_client_core::Coins::default()
        }),
    );
    let world = online.world();
    let titanium = TradeState::default();
    let mac = TradeState {
        prices: eq_client_assets::ui::InstalledClient::EqMac.merchant_prices(),
        merchant: Some(MerchantWindow {
            name: "Example Trader".into(),
            chosen: None,
        }),
        ..TradeState::default()
    };
    // Titanium shows the server's price; the Mac-era client the list
    // price at the rate, 12.5 rounded to 13, and pays 8 a unit.
    assert_eq!(titanium.ware_price(world, 10), 10);
    assert_eq!(mac.ware_price(world, 10), 13);
    assert_eq!(mac.sale_price(world, &item), Some(8));
    // 12 copper doesn't cover 13: refused in the program's words.
    assert_eq!(short_of(&mac, world, 3, 1), Some(12060));
    assert_eq!(short_of(&mac, world, 3, 2), Some(12061));
    assert_eq!(short_of(&titanium, world, 3, 1), None);
    // The line names the merchant and the ware.
    assert_eq!(
        short_names(&mac, world, 3),
        ["Example Trader".to_owned(), item.details.name.clone()]
    );
}

#[test]
fn the_merchant_window_opens_on_the_servers_answer_not_the_key() {
    let mut online = super::super::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(7));
    let mut merchant = crate::online::testing::pet(8, 7);
    merchant.pet_owner = None;
    merchant.class = Some(MERCHANT_CLASS);
    merchant.name = "Example_Trader00".into();
    crate::online::testing::spawn_entry(&mut online, 8, merchant);
    online.select_target(Some(8));
    let (sender, receiver) = std::sync::mpsc::sync_channel(4);
    let mut app = App::new();
    app.init_resource::<windows::Shown>();
    crate::keys::testing::install(&mut app);
    // Direct target trading is an explicit user shortcut, not native U.
    crate::keys::testing::bind(
        &mut app,
        crate::keys::Act::Trade,
        crate::keys::Chord::key(KeyCode::KeyT),
    );
    app.insert_resource(online)
        .init_resource::<TradeState>()
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .init_resource::<crate::notices::Lines>()
        .init_resource::<super::super::chat::ChatState>()
        .init_resource::<crate::ViewerSettings>()
        .init_resource::<crate::inventory::InventoryState>()
        .init_resource::<crate::hud::messages::Messages>()
        .init_resource::<super::super::escape::Escape>()
        .init_resource::<ButtonInput<KeyCode>>()
        .add_systems(Update, input);
    app.world_mut().spawn((
        Window {
            focused: true,
            ..default()
        },
        bevy::window::PrimaryWindow,
    ));
    let press_trade = |app: &mut App| {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyT);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(KeyCode::KeyT);
        keys.clear();
    };
    // The key asks; with no answer, as from a merchant out of the
    // server's range, no window opens.
    press_trade(&mut app);
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Merchant(Stamped {
            command: MerchantCommand::Shop {
                merchant_id: 8,
                open: true,
                ..
            },
            ..
        }))
    ));
    app.update();
    assert_eq!(app.world().resource::<TradeState>().merchant(), None);
    // Asking again asks again.
    press_trade(&mut app);
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Merchant(Stamped {
            command: MerchantCommand::Shop { merchant_id: 8, .. },
            ..
        }))
    ));
    // The server's answer opens it, named as the merchant is shown.
    shop_opened(
        &mut app
            .world_mut()
            .resource_mut::<super::super::online::OnlineState>(),
        8,
    );
    app.update();
    assert_eq!(
        app.world().resource::<TradeState>().merchant(),
        Some("Example Trader")
    );
    // Open, the key ends the trade.
    press_trade(&mut app);
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Merchant(Stamped {
            command: MerchantCommand::Shop { open: false, .. },
            ..
        }))
    ));
}

#[test]
fn a_takp_merchant_out_of_reach_is_considered_instead() {
    use eq_client_assets::ui::InstalledClient;
    let ask = |client, x: f32| {
        let mut online = super::super::online::OnlineState::new(true);
        crate::online::testing::admit(&mut online, 1, crate::online::testing::player(7));
        let mut merchant = crate::online::testing::pet(8, 7);
        merchant.pet_owner = None;
        merchant.class = Some(MERCHANT_CLASS);
        merchant.name = "Example_Trader00".into();
        merchant.position = online
            .world()
            .player()
            .map(|player| player.position)
            .unwrap_or_default();
        merchant.position.x += x;
        crate::online::testing::spawn_entry(&mut online, 8, merchant);
        online.select_target(Some(8));
        let (sender, receiver) = std::sync::mpsc::sync_channel(4);
        let mut settings = crate::ViewerSettings::default();
        settings.0.installed_client = client;
        let mut app = App::new();
        app.insert_resource(settings);
        app.init_resource::<windows::Shown>();
        crate::keys::testing::install(&mut app);
        crate::keys::testing::bind(
            &mut app,
            crate::keys::Act::Trade,
            crate::keys::Chord::key(KeyCode::KeyT),
        );
        app.insert_resource(online)
            .init_resource::<TradeState>()
            .init_resource::<crate::inventory::InventoryState>()
            .insert_resource(crate::outbox::Outbox::new(Some(sender)))
            .init_resource::<crate::notices::Lines>()
            .init_resource::<super::super::chat::ChatState>()
            .init_resource::<crate::hud::messages::Messages>()
            .init_resource::<super::super::escape::Escape>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, input);
        app.world_mut().spawn((
            Window {
                focused: true,
                ..default()
            },
            bevy::window::PrimaryWindow,
        ));
        // Native U is Use, not direct target trading. Merely selecting
        // a merchant and pressing it cannot invoke Trade's shortcut.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyU);
        app.update();
        assert!(receiver.try_recv().is_err());
        assert_eq!(app.world().resource::<TradeState>().merchant(), None);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyT);
        app.update();
        receiver.try_recv().ok()
    };
    // TAKP reaches a merchant at 20 in 3-D: within, it asks to trade;
    // beyond, it considers the merchant.
    assert!(matches!(
        ask(InstalledClient::EqMac, 20.0),
        Some(ClientCommand::Merchant(Stamped {
            command: MerchantCommand::Shop { open: true, .. },
            ..
        }))
    ));
    assert!(matches!(
        ask(InstalledClient::EqMac, 21.0),
        Some(ClientCommand::Combat(Stamped {
            command: CombatCommand::Consider { target_id: 8, .. },
            ..
        }))
    ));
    // Titanium's reach is unread: it asks, and the server decides.
    assert!(matches!(
        ask(InstalledClient::Titanium, 21.0),
        Some(ClientCommand::Merchant(Stamped {
            command: MerchantCommand::Shop { open: true, .. },
            ..
        }))
    ));
}

fn merchant_window_fixture() -> (
    App,
    std::sync::mpsc::Receiver<ClientCommand>,
    Vec<InventoryItem>,
) {
    use eq_client_core::{WorldEvent, WorldUpdate, inventory::InventorySlot, world::NoSpells};
    let mut online = super::super::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(7));
    let mut items = crate::preview::items();
    items.truncate(1);
    items[0].slot = InventorySlot(23);
    items[0].details.flags.clear();
    crate::online::testing::inventory(
        &mut online,
        eq_client_core::inventory::InventoryUpdate::Snapshot(items.clone()),
    );
    shop_opened(&mut online, 8);
    crate::online::testing::news(
        &mut online,
        [WorldEvent::Coins(eq_client_core::Coins::from_copper(1_000))],
    );
    online.tell(
        &WorldUpdate::Game(WorldEvent::Merchant(MerchantUpdate::Item(Box::new(
            MerchantItem {
                slot: 3,
                price: 10,
                quantity: 0,
                item: items[0].clone(),
            },
        )))),
        std::time::Instant::now(),
        &NoSpells,
    );
    let (sender, receiver) = std::sync::mpsc::sync_channel(4);
    let mut app = App::new();
    app.init_resource::<windows::Shown>();
    crate::keys::testing::install(&mut app);
    app.insert_resource(online)
        .insert_resource(TradeState {
            merchant: Some(MerchantWindow {
                name: "Merchant".into(),
                chosen: None,
            }),
            ..TradeState::default()
        })
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .init_resource::<crate::notices::Lines>()
        .init_resource::<super::super::chat::ChatState>()
        .init_resource::<crate::ViewerSettings>()
        .init_resource::<crate::inventory::InventoryState>()
        .init_resource::<crate::hud::messages::Messages>()
        .init_resource::<super::super::escape::Escape>()
        .init_resource::<ButtonInput<KeyCode>>()
        .add_systems(Update, input);
    crate::clicks::testing::install(&mut app);
    app.world_mut().spawn((
        Window {
            focused: true,
            ..default()
        },
        bevy::window::PrimaryWindow,
    ));
    (app, receiver, items)
}

#[test]
fn the_skins_merchant_window_buys_and_sells_what_it_has_chosen() {
    use eq_client_core::{WorldEvent, WorldUpdate, inventory::InventorySlot};
    let (mut app, receiver, items) = merchant_window_fixture();
    let press = |app: &mut App, action| {
        let button = app
            .world_mut()
            .spawn((Button, action, Interaction::None))
            .id();
        if let Action::Choose(slot) = action {
            let choice = super::merchant::WareChoice::read(
                app.world().resource::<crate::online::OnlineState>().world(),
                slot,
            )
            .unwrap();
            app.world_mut().entity_mut(button).insert(choice);
        }
        crate::clicks::testing::click(app, button);
        app.world_mut().despawn(button);
    };
    let receive = |app: &mut App, update| {
        app.world_mut()
            .resource_scope(|world, mut trade: Mut<TradeState>| {
                let _ = trade.merchant_news(
                    &WorldUpdate::Game(WorldEvent::Merchant(update)),
                    world.resource::<crate::online::OnlineState>().world(),
                );
            });
    };
    // Buy and Sell do nothing until something is chosen.
    press(&mut app, Action::BuyChosen);
    assert!(receiver.try_recv().is_err());
    press(&mut app, Action::Choose(3));
    assert_eq!(
        app.world().resource::<TradeState>().chosen(),
        Some(Chosen::Ware(3))
    );
    press(&mut app, Action::BuyChosen);
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Merchant(Stamped {
            command: MerchantCommand::Buy {
                slot: 3,
                quantity: 1,
                ..
            },
            ..
        }))
    ));
    receive(
        &mut app,
        MerchantUpdate::Bought {
            slot: 3,
            quantity: 1,
            price: 10,
        },
    );
    // A carried item chosen, as a click on it chooses it, is sold.
    assert!(app.world_mut().resource_mut::<TradeState>().offer(23));
    assert!(!app.world_mut().resource_mut::<TradeState>().offer(13));
    press(&mut app, Action::SellChosen);
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Merchant(Stamped {
            command: MerchantCommand::Sell { slot: 23, .. },
            ..
        }))
    ));
    receive(
        &mut app,
        MerchantUpdate::Sold {
            slot: 23,
            quantity: 1,
            price: 1,
        },
    );
    assert_eq!(app.world().resource::<TradeState>().chosen(), None);
    // A bag with something in it is not sold, whichever button asks.
    let mut bag = items[0].clone();
    bag.slot = InventorySlot(24);
    bag.bag_slots = 8;
    let mut inside = items[0].clone();
    inside.slot = InventorySlot(24).child(0).unwrap();
    crate::online::testing::inventory(
        &mut app
            .world_mut()
            .resource_mut::<super::super::online::OnlineState>(),
        eq_client_core::inventory::InventoryUpdate::Snapshot(vec![bag, inside]),
    );
    assert!(app.world_mut().resource_mut::<TradeState>().offer(24));
    press(&mut app, Action::SellChosen);
    press(&mut app, Action::Sell(24));
    assert!(receiver.try_recv().is_err());
}

#[test]
fn sales_stay_off_view_only_slots() {
    assert!(sellable_slot(22) && sellable_slot(300) && !sellable_slot(30) && !sellable_slot(13));
}

#[test]
fn fallback_item_rows_name_single_stacks_without_numbering_charged_items() {
    let mut item = crate::preview::items().remove(0);
    item.details.name = "Supply".into();
    item.charges = 20;
    for (count, expected) in [
        (Some(1), "Supply x1"),
        (Some(20), "Supply x20"),
        (None, "Supply"),
        (Some(0), "Supply"),
    ] {
        item.stack_count = count;
        assert_eq!(item_label(&item), expected);
    }
}
