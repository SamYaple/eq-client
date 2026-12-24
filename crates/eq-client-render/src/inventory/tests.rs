use super::*;
use crate::controls_base::Button;
use bevy::input::{
    ButtonState,
    keyboard::{Key, KeyboardInput, NativeKey},
};
fn app() -> App {
    let mut app = crate::testing::app();
    app.add_systems(Startup, |mut commands: Commands| {
        spawn(&mut commands);
        super::super::items::spawn(&mut commands);
    })
    .add_systems(
        Update,
        (
            crate::windows::toggle,
            crate::hud::hotbar::carry::route,
            input,
            settle,
            update,
            feedback,
            super::super::items::update,
        )
            .chain(),
    );
    app
}
#[test]
fn merchant_selection_highlights_plain_and_skinned_slots_after_pointer_release() {
    use crate::{
        online::{OnlineState, testing},
        trade::TradeState,
    };
    use eq_client_core::{WorldEvent, merchant::MerchantUpdate};
    let mut app = crate::testing::app();
    app.add_systems(Update, feedback);
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    let mut first = crate::preview::items().remove(4);
    first.slot = InventorySlot(23);
    let mut next = first.clone();
    next.slot = InventorySlot(24);
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![first, next]));
    testing::news(
        &mut online,
        [WorldEvent::Merchant(MerchantUpdate::Opened {
            merchant_id: 8,
            accepted: true,
            rate: 1.0,
        })],
    );
    let mut trade = TradeState::default();
    trade.follow(online.world());
    assert!(trade.offer(23));
    app.insert_resource(online).insert_resource(trade);
    let plain = app
        .world_mut()
        .spawn((
            Button,
            SlotButton(InventorySlot(23)),
            BorderColor::all(theme::EDGE),
            Interaction::None,
        ))
        .id();
    let skin = app
        .world_mut()
        .spawn((
            Button,
            SlotButton(InventorySlot(23)),
            Outline::new(px(0.0), px(0.0), theme::FOCUS),
        ))
        .id();
    app.update();
    assert_eq!(
        *app.world().get::<BorderColor>(plain).unwrap(),
        BorderColor::all(theme::FOCUS)
    );
    assert_eq!(app.world().get::<Outline>(skin).unwrap().width, px(1.0));
    assert_eq!(
        *app.world().get::<Interaction>(plain).unwrap(),
        Interaction::None
    );
    assert!(app.world_mut().resource_mut::<TradeState>().offer(24));
    app.update();
    assert_eq!(app.world().get::<Outline>(skin).unwrap().width, px(0.0));
    assert_eq!(
        *app.world().get::<BorderColor>(plain).unwrap(),
        BorderColor::all(theme::EDGE_HELD)
    );
    assert!(app.world_mut().resource_mut::<TradeState>().offer(23));
    testing::inventory(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        InventoryUpdate::Remove(InventorySlot(23)),
    );
    app.update();
    assert_eq!(app.world().get::<Outline>(skin).unwrap().width, px(0.0));
    assert!(app.world_mut().resource_mut::<TradeState>().offer(24));
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Merchant(MerchantUpdate::Closed)],
    );
    app.update();
    assert!(
        !app.world()
            .resource::<TradeState>()
            .selected_sale(app.world().resource::<OnlineState>().world(), 24)
    );
}

#[test]
fn only_typing_keeps_the_inventory_key_from_the_game() {
    let mut app = app();
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyI);
    app.update();
    assert!(
        !app.world()
            .resource::<crate::windows::Shown>()
            .is_open(crate::windows::WindowId::Inventory)
    );
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = false;
    let world = app.world_mut();
    let mut windows = world.query::<&mut Window>();
    windows.single_mut(world).unwrap().focused = false;
    app.update();
    assert!(
        app.world()
            .resource::<crate::windows::Shown>()
            .is_open(crate::windows::WindowId::Inventory)
    );
}

#[test]
fn putting_the_cursor_item_away_goes_on_while_another_window_is_in_front() {
    use crate::online::{OnlineState, testing};
    use eq_client_core::{ClientCommand, inventory::InventoryCommand, stamp::Stamped};
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 7, testing::player(9));
    let mut held = crate::preview::items().remove(4);
    held.slot = InventorySlot::CURSOR;
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![held]));
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = app();
    app.insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(Some(tx)));
    app.world_mut()
        .resource_mut::<crate::windows::Shown>()
        .open(crate::windows::WindowId::Inventory);
    app.world_mut()
        .resource_mut::<InventoryState>()
        .actions
        .auto_store = true;
    crate::keys::testing::lose_window(&mut app);
    app.update();
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Move(_),
            ..
        }))
    ));
}

#[test]
fn inventory_toggle_tabs_and_local_inspection_work_without_a_network_sender() {
    let mut app = app();
    crate::online::testing::inventory(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        InventoryUpdate::Snapshot(crate::preview::items()),
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyI);
    app.update();
    assert!(
        app.world()
            .resource::<crate::windows::Shown>()
            .is_open(crate::windows::WindowId::Inventory)
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    app.world_mut().resource_mut::<InventoryState>().tab = Tab::Inventory;
    app.update();
    let world = app.world_mut();
    let mut rows = world.query::<(&SlotButton, &mut Interaction)>();
    let (_, mut interaction) = rows
        .iter_mut(world)
        .find(|(slot, _)| slot.0 == InventorySlot(251))
        .unwrap();
    *interaction = Interaction::Hovered;
    let since = std::time::Instant::now();
    app.insert_resource(crate::real_clock::TestNow(since));
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Right);
    app.update();
    assert_eq!(
        app.world().resource::<crate::items::ItemState>().selected(),
        None
    );
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
    app.insert_resource(crate::real_clock::TestNow(
        since + crate::hud::hotbar::carry::HOLD,
    ));
    app.update();
    assert_eq!(
        app.world().resource::<crate::items::ItemState>().selected(),
        None
    );
    app.insert_resource(crate::real_clock::TestNow(
        since + std::time::Duration::from_millis(751),
    ));
    app.update();
    assert_eq!(
        app.world()
            .resource::<super::super::items::ItemState>()
            .selected(),
        Some(3)
    );
    let world = app.world_mut();
    let mut text = world.query_filtered::<&Text, With<super::super::items::ItemText>>();
    assert!(text.single(world).unwrap().0.contains("Preview rations"));
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Right);
    app.update();
    assert_eq!(
        app.world().resource::<crate::items::ItemState>().selected(),
        None
    );
    // The world forgets the inventory, as when the player camps.
    *app.world_mut()
        .resource_mut::<super::super::online::OnlineState>() =
        super::super::online::OnlineState::new(false);
    app.world_mut().resource_mut::<InventoryState>().forget();
    app.update();
    let world = app.world_mut();
    let mut text = world.query::<&Text>();
    assert!(text.iter(world).any(|t| t.0 == "?"));
    assert!(!text.iter(world).any(|t| t.0 == "Preview rations x20"));
}
#[test]
fn bags_show_empty_capacity_and_bank_items_are_separate() {
    let mut inventory = Inventory::default();
    inventory.apply(InventoryUpdate::Snapshot(crate::preview::items()));
    let packs = visible_slots(&inventory, Tab::Inventory);
    assert!(packs.contains(&InventorySlot(254)));
    assert!(!packs.contains(&InventorySlot(2000)));
    assert!(!InventoryState::default().bank_open(&ClientWorld::default()));
    assert_eq!(
        visible_slots(&inventory, Tab::Bank),
        (2000..=2007).map(InventorySlot).collect::<Vec<_>>()
    );
}
#[test]
fn pending_asks_leave_the_stack_and_cursor_unchanged_and_open_no_quantity_picker() {
    let mut state = InventoryState::default();
    let mut online = crate::online::OnlineState::new(true);
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let outbox = crate::outbox::Outbox::new(Some(tx));
    crate::online::testing::generation(&mut online, eq_client_core::GameDialect::Titanium);
    crate::online::testing::admit(&mut online, 7, crate::online::testing::player(9));
    let item = crate::preview::items()
        .into_iter()
        .find(|item| item.stack_count.is_some_and(|count| count > 1))
        .unwrap();
    let slot = item.slot;
    crate::online::testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item]));
    crate::online::testing::pending_asks(&mut online, 7, 1);
    state.left_click_slot(slot, false, false, &mut online, &outbox);
    assert!(state.actions.split.is_none());
    assert!(!state.click_slot(slot, false, &mut online, &outbox));
    assert!(rx.try_recv().is_err());
    assert!(online.world().inventory().items().contains_key(&slot));
    assert!(
        !online
            .world()
            .inventory()
            .items()
            .contains_key(&InventorySlot::CURSOR)
    );
    crate::online::testing::pending_asks(&mut online, 7, 0);
    state.left_click_slot(slot, false, false, &mut online, &outbox);
    assert!(state.actions.split.is_some());
}

#[test]
fn stack_pickup_shortcuts_work_on_the_count_and_the_item_face() {
    for (modifier, expected) in [
        (KeyCode::ControlLeft, 1),
        (KeyCode::ControlRight, 1),
        (KeyCode::ShiftLeft, 20),
        (KeyCode::ShiftRight, 20),
    ] {
        for count in [false, true] {
            let mut app = crate::testing::app();
            app.add_systems(Update, (input, settle).chain());
            app.world_mut().resource_mut::<InventoryState>().demo = true;
            crate::online::testing::inventory(
                &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
                InventoryUpdate::Snapshot(
                    crate::preview::items()
                        .into_iter()
                        .filter(|item| item.slot != InventorySlot::CURSOR)
                        .collect(),
                ),
            );
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(modifier);
            let slot = InventorySlot(251);
            app.world_mut()
                .spawn((Button, SlotButton(slot), crate::clicks::OnPress));
            if count {
                app.world_mut()
                    .spawn((SplitStack(slot), Interaction::Pressed));
            }
            press_slot(&mut app, slot.0);
            assert!(app.world().resource::<InventoryState>().picked().is_none());
            assert_eq!(
                items(&app).items()[&InventorySlot::CURSOR].stack_count,
                Some(expected)
            );
            assert_eq!(
                items(&app)
                    .items()
                    .get(&slot)
                    .and_then(|item| item.stack_count),
                (expected == 1).then_some(19)
            );
        }
    }
}

#[test]
fn stack_pickup_shortcuts_select_a_merchant_offer_without_moving_or_selling() {
    use crate::{
        online::{OnlineState, testing},
        trade::TradeState,
        windows::WindowId,
    };
    use eq_client_core::{WorldEvent, merchant::MerchantUpdate};
    for modifier in [KeyCode::ShiftLeft, KeyCode::ControlRight] {
        let mut app = crate::testing::app();
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        let mut stack = crate::preview::items()
            .into_iter()
            .find(|item| item.slot == InventorySlot(251))
            .unwrap();
        stack.slot = InventorySlot(23);
        testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![stack]));
        testing::news(
            &mut online,
            [WorldEvent::Merchant(MerchantUpdate::Opened {
                merchant_id: 8,
                accepted: true,
                rate: 1.0,
            })],
        );
        let mut trade = TradeState::default();
        trade.follow(online.world());
        let (tx, rx) = std::sync::mpsc::sync_channel(2);
        app.insert_resource(online)
            .insert_resource(trade)
            .insert_resource(crate::outbox::Outbox::new(Some(tx)))
            .insert_resource(crate::skinned::Skinned::of(&[WindowId::Merchant]))
            .add_systems(Update, input);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(modifier);
        app.world_mut().spawn((
            Button,
            SlotButton(InventorySlot(23)),
            crate::clicks::OnPress,
        ));
        press_slot(&mut app, 23);
        let world = app.world();
        assert!(
            world
                .resource::<TradeState>()
                .selected_sale(world.resource::<OnlineState>().world(), 23)
        );
        assert!(world.resource::<InventoryState>().picked().is_none());
        assert!(!items(&app).items().contains_key(&InventorySlot::CURSOR));
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn plain_click_opens_picker_and_buttons_pick_up_the_selected_quantity() {
    let mut app = app();
    crate::online::testing::inventory(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        InventoryUpdate::Snapshot(
            crate::preview::items()
                .into_iter()
                .filter(|item| item.slot != InventorySlot::CURSOR)
                .collect(),
        ),
    );
    {
        app.world_mut()
            .resource_mut::<crate::windows::Shown>()
            .open(crate::windows::WindowId::Inventory);
        let mut state = app.world_mut().resource_mut::<InventoryState>();
        state.demo = true;
    }
    app.update();
    press_slot(&mut app, 251);
    assert_eq!(
        app.world().resource::<InventoryState>().picked(),
        Some((20, 20))
    );
    for choose_less in [true, false] {
        let world = app.world_mut();
        let button = world
            .query::<(Entity, &interaction::SplitAction)>()
            .iter(world)
            .find(|(_, action)| {
                matches!(
                    (choose_less, action),
                    (true, interaction::SplitAction::Less)
                        | (false, interaction::SplitAction::Confirm)
                )
            })
            .map(|(button, _)| button)
            .unwrap();
        crate::clicks::testing::click(&mut app, button);
    }
    assert!(
        app.world()
            .resource::<InventoryState>()
            .actions
            .split
            .is_none()
    );
    let items = items(&app);
    assert_eq!(items.items()[&InventorySlot::CURSOR].stack_count, Some(19));
    assert_eq!(items.items()[&InventorySlot(251)].stack_count, Some(1));
}

#[test]
fn left_click_uses_the_cursor_and_escape_does_not_discard_a_held_item() {
    let mut app = app();
    crate::online::testing::inventory(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        InventoryUpdate::Snapshot(
            crate::preview::items()
                .into_iter()
                .filter(|item| item.slot != InventorySlot::CURSOR)
                .collect(),
        ),
    );
    {
        app.world_mut()
            .resource_mut::<crate::windows::Shown>()
            .open(crate::windows::WindowId::Inventory);
        let mut state = app.world_mut().resource_mut::<InventoryState>();
        state.demo = true;
        state.tab = Tab::Inventory;
    }
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ShiftLeft);
    press_slot(&mut app, 251);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(KeyCode::ShiftLeft);
    assert_eq!(
        items(&app).items()[&InventorySlot::CURSOR].stack_count,
        Some(20)
    );
    press_slot(&mut app, 24);
    assert_eq!(
        items(&app).items()[&InventorySlot(24)].stack_count,
        Some(20)
    );
    assert!(!items(&app).items().contains_key(&InventorySlot(251)));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ShiftLeft);
    press_slot(&mut app, 24);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(KeyCode::ShiftLeft);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    app.update();
    assert!(items(&app).items().contains_key(&InventorySlot::CURSOR));
}

/// The items as the world has them.
fn items(app: &App) -> &Inventory {
    app.world()
        .resource::<super::super::online::OnlineState>()
        .world()
        .inventory()
}
fn press_slot(app: &mut App, slot: i32) {
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .reset_all();
    let world = app.world_mut();
    let mut slots = world.query::<(&SlotButton, &mut Interaction)>();
    for (button, mut interaction) in slots.iter_mut(world) {
        *interaction = if button.0 == InventorySlot(slot) {
            Interaction::Pressed
        } else {
            Interaction::None
        };
    }
    world
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .reset_all();
}

#[test]
fn right_tapping_a_bag_waits_for_the_same_slot_and_ignores_modified_releases() {
    use crate::windows::{Shown, WindowId};
    let mut app = crate::testing::app();
    app.add_systems(Update, input);
    crate::online::testing::inventory(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        InventoryUpdate::Snapshot(crate::preview::items()),
    );
    let id = WindowId::Bag(22);
    let bag = app
        .world_mut()
        .spawn((SlotButton(InventorySlot(22)), Interaction::Hovered))
        .id();
    let mut gesture = |modifier: Option<KeyCode>, release_over: bool, expected: bool| {
        app.world_mut()
            .resource_mut::<crate::keys::Typing>()
            .composing = false;
        if let Some(m) = modifier {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(m);
        }
        *app.world_mut().get_mut::<Interaction>(bag).unwrap() = Interaction::Hovered;
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        app.update();
        assert!(!app.world().resource::<Shown>().is_open(id));
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear();
        if !release_over {
            *app.world_mut().get_mut::<Interaction>(bag).unwrap() = Interaction::None;
        }
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(MouseButton::Right);
        app.update();
        assert_eq!(app.world().resource::<Shown>().is_open(id), expected);
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear();
        if let Some(m) = modifier {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .release(m);
        }
    };
    gesture(Some(KeyCode::ShiftLeft), true, false);
    gesture(Some(KeyCode::AltRight), true, false);
    gesture(None, false, false);
    gesture(Some(KeyCode::ControlLeft), true, false);
    gesture(None, true, true);
}

#[test]
fn displayed_stack_counts_use_stack_metadata_including_one_not_capacity_or_charges() {
    let mut item = crate::preview::items().remove(0);
    for (count, capacity, charges, expected) in [
        (Some(1), 20, 0, Some(1)),
        (Some(20), 20, 0, Some(20)),
        (Some(1), 1, 5, Some(1)),
        (None, 20, 20, None),
        (None, 1, 1, None),
        (Some(0), 20, 0, None),
    ] {
        item.stack_count = count;
        item.rules.stack_size = capacity;
        item.charges = charges;
        assert_eq!(
            super::displayed_stack_count(&item),
            expected,
            "count={count:?} capacity={capacity} charges={charges}"
        );
    }
}

#[test]
fn the_inventory_at_rest_is_not_drawn_again() {
    let mut app = app();
    crate::online::testing::inventory(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        InventoryUpdate::Snapshot(crate::preview::items()),
    );
    app.world_mut()
        .resource_mut::<crate::windows::Shown>()
        .open(crate::windows::WindowId::Inventory);
    for _ in 0..2 {
        app.update();
    }
    assert_eq!(crate::testing::touched::<Node>(&mut app), 0);
    assert_eq!(crate::testing::touched::<BorderColor>(&mut app), 0);
}

/// What the window reports of a key.
fn typed(key_code: KeyCode, state: ButtonState, repeat: bool) -> KeyboardInput {
    KeyboardInput {
        key_code,
        logical_key: Key::Unidentified(NativeKey::Unidentified),
        state,
        text: None,
        repeat,
        window: Entity::PLACEHOLDER,
    }
}

/// Presses and lets go of these keys one after the other, all within a frame.
fn press_in_one_frame(app: &mut App, keys: &[KeyCode]) {
    for &key in keys {
        app.world_mut().write_message_batch([
            typed(key, ButtonState::Pressed, false),
            typed(key, ButtonState::Released, false),
        ]);
        let mut held = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        held.press(key);
        held.release(key);
    }
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
}

#[test]
fn the_number_box_has_the_keyboard_as_the_window_opens() {
    use crate::inventory::quantity::{Amount, AmountBox, show_amount, type_amount};
    use crate::keys::{Holder, Typing};
    use eq_client_core::money::{Coin, CoinPlace};
    let mut app = crate::testing::app();
    app.add_message::<KeyboardInput>()
        .add_systems(Update, (type_amount, show_amount).chain());
    let number_box = app
        .world_mut()
        .spawn((Button, AmountBox, Interaction::None))
        .id();
    let number = app.world_mut().spawn((Amount, Text::default())).id();
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        [eq_client_core::WorldEvent::Coins(eq_client_core::Coins {
            gold: 40,
            ..Default::default()
        })],
    );
    let pick = |app: &mut App| {
        app.world_mut()
            .resource_mut::<InventoryState>()
            .select_coins(CoinPlace::Purse, Coin::Gold, 40);
        app.update();
    };
    let press = |app: &mut App, key: KeyCode| press_in_one_frame(app, &[key]);
    let shown = |app: &App| app.world().get::<Text>(number).unwrap().0.clone();
    let picked = |app: &App| app.world().resource::<InventoryState>().picked();
    let counting = |app: &App| app.world().resource::<Typing>().has(Holder::Quantity);
    let highlighted = |app: &App| {
        app.world()
            .get::<bevy::text::TextBackgroundColor>(number)
            .is_some()
    };
    // Opening it gives the box the keyboard, with no click, and selects the
    // number; the game's keys wait.
    app.world_mut().resource_mut::<Typing>().composing = true;
    pick(&mut app);
    app.update();
    assert!(counting(&app));
    assert!(!app.world().resource::<Typing>().composing);
    let mut keys = bevy::ecs::system::SystemState::<crate::keys::Keys>::new(app.world_mut());
    assert!(!keys.get(app.world()).unwrap().has_keyboard());
    assert_eq!(shown(&app), "40");
    assert!(highlighted(&app));
    // The first digit replaces it; typing goes on from its end, and a
    // letter types nothing.
    press(&mut app, KeyCode::Numpad1);
    assert_eq!(shown(&app), "1|");
    app.update();
    assert!(!highlighted(&app));
    press(&mut app, KeyCode::KeyI);
    press(&mut app, KeyCode::Digit2);
    assert_eq!(picked(&app), Some((12, 40)));
    assert_eq!(shown(&app), "12|");
    // Escape closes it and takes nothing, and nothing else takes the press.
    press(&mut app, KeyCode::Escape);
    assert!(!counting(&app));
    assert!(app.world().resource::<Typing>().escape_taken());
    assert!(picked(&app).is_none());
    // Opened again, it has the keyboard and its number selected again:
    // Backspace empties it. A click on the box puts the caret at the end.
    pick(&mut app);
    assert!(counting(&app));
    press(&mut app, KeyCode::Backspace);
    assert_eq!(shown(&app), "|");
    pick(&mut app);
    *app.world_mut().get_mut::<Interaction>(number_box).unwrap() = Interaction::Pressed;
    app.update();
    assert!(counting(&app));
    assert_eq!(shown(&app), "40|");
    // Enter accepts the number: the coins go to the cursor.
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Digit7);
    press(&mut app, KeyCode::Enter);
    assert!(!counting(&app));
    assert!(picked(&app).is_none());
    let taken = app
        .world_mut()
        .resource_mut::<InventoryState>()
        .take_coins()
        .unwrap();
    assert_eq!((taken.coin, taken.amount), (Coin::Gold, 7));
}

#[test]
fn the_number_box_reads_the_keys_of_one_frame_in_the_order_they_came() {
    use crate::inventory::quantity::type_amount;
    use eq_client_core::money::{Coin, CoinPlace};
    const DIGITS: [KeyCode; 10] = [
        KeyCode::Digit0,
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    let mut app = crate::testing::app();
    app.add_message::<KeyboardInput>()
        .add_systems(Update, type_amount);
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        [eq_client_core::WorldEvent::Coins(eq_client_core::Coins {
            gold: 100,
            ..Default::default()
        })],
    );
    let pick = |app: &mut App| {
        app.world_mut()
            .resource_mut::<InventoryState>()
            .select_coins(CoinPlace::Purse, Coin::Gold, 100);
        app.update();
    };
    let picked = |app: &App| app.world().resource::<InventoryState>().picked();
    // Any two digits, the same one twice among them.
    for (tens, first) in (0..).zip(DIGITS) {
        for (ones, second) in (0..).zip(DIGITS) {
            pick(&mut app);
            press_in_one_frame(&mut app, &[first, second]);
            assert_eq!(picked(&app), Some((tens * 10 + ones, 100)));
            press_in_one_frame(&mut app, &[KeyCode::Escape]);
        }
    }
    // Enter takes the number typed before it, and nothing typed after it.
    pick(&mut app);
    let keys = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Enter,
        KeyCode::Digit3,
    ];
    press_in_one_frame(&mut app, &keys);
    assert!(picked(&app).is_none());
    let taken = app
        .world_mut()
        .resource_mut::<InventoryState>()
        .take_coins()
        .unwrap();
    assert_eq!(taken.amount, 12);
    // A key held down counts once.
    pick(&mut app);
    app.world_mut().write_message_batch([
        typed(KeyCode::Digit4, ButtonState::Pressed, false),
        typed(KeyCode::Digit4, ButtonState::Pressed, true),
    ]);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Digit4);
    app.update();
    assert_eq!(picked(&app), Some((4, 100)));
    press_in_one_frame(&mut app, &[KeyCode::Escape]);
    // A press that another field took back is not the box's.
    app.world_mut()
        .write_message(typed(KeyCode::Digit9, ButtonState::Pressed, false));
    pick(&mut app);
    assert_eq!(picked(&app), Some((100, 100)));
}

#[test]
fn the_quantity_window_opens_while_the_player_picks_and_closing_it_takes_nothing() {
    use crate::inventory::quantity::window;
    use crate::skinned::Skinned;
    use crate::windows::{Shown, WindowId};
    use eq_client_core::money::{Coin, CoinPlace};
    let mut app = crate::testing::app();
    app.add_systems(Update, window);
    app.insert_resource(Skinned::of(&[WindowId::Inventory]));
    let pick = |app: &mut App| {
        app.world_mut()
            .resource_mut::<InventoryState>()
            .select_coins(CoinPlace::Purse, Coin::Gold, 12);
        app.update();
    };
    let open = |app: &App| app.world().resource::<Shown>().is_open(WindowId::Quantity);
    pick(&mut app);
    assert!(open(&app));
    // Picking up, or cancelling, closes it.
    app.world_mut()
        .resource_mut::<InventoryState>()
        .cancel_split();
    app.update();
    assert!(!open(&app));
    // Closing it, as its close box does, takes nothing.
    pick(&mut app);
    app.world_mut()
        .resource_mut::<Shown>()
        .dismiss(WindowId::Quantity);
    app.update();
    assert!(app.world().resource::<InventoryState>().picked().is_none());
    assert!(!open(&app));
    // The client's own inventory keeps its own picker.
    app.insert_resource(Skinned::default());
    pick(&mut app);
    assert!(!open(&app));
}
