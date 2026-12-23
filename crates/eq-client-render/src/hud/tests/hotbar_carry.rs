use super::*;
use crate::clicks::{
    Clicks,
    testing::{press, release},
};
use crate::online::{OnlineState, testing};

/// A control the tests press.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct Control(u8);

/// The controls clicked so far, in order.
#[derive(Resource, Default)]
struct Clicked(Vec<u8>);

fn record(clicks: Clicks<Control>, mut clicked: ResMut<Clicked>) {
    clicked.0.extend(clicks.iter().map(|control| control.0));
}

/// The viewer's app with a player in the world whose first gem holds a
/// spell, the default hotbar and the hold rule.
fn app() -> App {
    let mut app = crate::testing::app();
    app.insert_resource(world())
        .init_resource::<Clicked>()
        .add_systems(Update, (route, record).chain());
    app
}

/// A player in the world whose first gem holds a spell.
fn world() -> OnlineState {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(1));
    testing::spell(
        &mut online,
        eq_client_core::SpellUpdate::Slot {
            slot: 0,
            spell_id: 73,
            mode: 1,
        },
    );
    online
}

fn control(app: &mut App, number: u8, source: Option<Source>) -> Entity {
    let mut control = app.world_mut().spawn((Control(number), Interaction::None));
    if let Some(source) = source {
        control.insert((
            Pickable(source),
            RelativeCursorPosition {
                cursor_over: true,
                normalized: Some(Vec2::ZERO),
            },
        ));
    }
    control.id()
}

fn hold(app: &mut App) {
    app.world_mut().resource_mut::<Presses>().hold_past();
    app.update();
}

fn clicked(app: &App) -> &[u8] {
    &app.world().resource::<Clicked>().0
}

fn hotkey(app: &App) -> Option<Action> {
    app.world().resource::<Carry>().hotkey()
}

fn slots(app: &App) -> [Option<Action>; 10] {
    app.world().resource::<Bindings>().0
}

/// Picks a gem's hotkey up with a hold, and lets go over the gem.
fn pick_up(app: &mut App, gem: Entity) {
    press(app, Some(gem));
    hold(app);
    release(app, Some(gem));
}

#[test]
fn a_quick_press_clicks_when_let_go_and_a_hold_picks_up_without_clicking() {
    let mut app = app();
    let gem = control(&mut app, 1, Some(Source::Gem(0)));
    let plain = control(&mut app, 2, None);
    press(&mut app, Some(gem));
    assert_eq!(clicked(&app), [] as [u8; 0]);
    release(&mut app, Some(gem));
    assert_eq!(clicked(&app), [1]);
    // A control a hold can't pick up from clicks as it is let go, as
    // every button does.
    press(&mut app, Some(plain));
    assert_eq!(clicked(&app), [1]);
    release(&mut app, Some(plain));
    assert_eq!(clicked(&app), [1, 2]);
    assert_eq!(hotkey(&app), None);
    press(&mut app, Some(gem));
    app.update();
    assert_eq!(hotkey(&app), None);
    hold(&mut app);
    assert_eq!(hotkey(&app), Some(Action::Gem(0)));
    // Let go over the gem, the hotkey stays on the cursor and nothing is
    // clicked; the gem keeps its spell, and the bar is unchanged.
    release(&mut app, Some(gem));
    assert_eq!(hotkey(&app), Some(Action::Gem(0)));
    assert_eq!(clicked(&app), [1, 2]);
    assert_eq!(slots(&app), Bindings::default().0);
}

#[test]
fn a_quick_press_let_go_off_its_control_clicks_nothing() {
    let mut app = app();
    let gem = control(&mut app, 1, Some(Source::Gem(0)));
    let other = control(&mut app, 2, Some(Source::Slot(1)));
    press(&mut app, Some(gem));
    release(&mut app, Some(other));
    press(&mut app, Some(gem));
    release(&mut app, None);
    assert_eq!(clicked(&app), [] as [u8; 0]);
    assert_eq!(hotkey(&app), None);
    assert_eq!(slots(&app), Bindings::default().0);
}

#[test]
fn a_press_that_could_not_pick_up_clicks_when_let_go_or_puts_the_cursor_down_at_once() {
    let mut app = app();
    let empty = control(&mut app, 1, Some(Source::Gem(1)));
    let gem = control(&mut app, 2, Some(Source::Gem(0)));
    // An empty gem has nothing to pick up: it clicks as a button does.
    press(&mut app, Some(empty));
    assert_eq!(clicked(&app), [] as [u8; 0]);
    release(&mut app, Some(empty));
    assert_eq!(clicked(&app), [1]);
    // Let go off it, it clicks nothing.
    press(&mut app, Some(empty));
    release(&mut app, None);
    assert_eq!(clicked(&app), [1]);
    // A modifier bypasses the hold rule and leaves the ordinary click.
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ShiftLeft);
    press(&mut app, Some(gem));
    assert_eq!(clicked(&app), [1]);
    release(&mut app, Some(gem));
    assert_eq!(clicked(&app), [1, 2]);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(KeyCode::ShiftLeft);
    // A spell from the book on the cursor goes into the gem at once.
    app.world_mut()
        .resource_mut::<crate::spellbook::BookHand>()
        .held = Some(crate::spellbook::Entry { slot: 3, spell: 9 });
    press(&mut app, Some(gem));
    assert_eq!(clicked(&app), [1, 2, 2]);
    hold(&mut app);
    assert_eq!(hotkey(&app), None);
    release(&mut app, Some(gem));
    assert_eq!(clicked(&app), [1, 2, 2]);
}

#[test]
fn a_hotkey_put_down_on_a_hotbutton_swaps_with_what_it_held() {
    let mut app = app();
    let gem = control(&mut app, 1, Some(Source::Gem(0)));
    let ninth = control(&mut app, 9, Some(Source::Slot(8)));
    let fifth = control(&mut app, 5, Some(Source::Slot(4)));
    app.world_mut().resource_mut::<Bindings>().0[4] = None;
    pick_up(&mut app, gem);
    press(&mut app, Some(ninth));
    assert_eq!(slots(&app)[8], Some(Action::Gem(0)));
    assert_eq!(hotkey(&app), Some(Action::Sit));
    release(&mut app, Some(ninth));
    press(&mut app, Some(fifth));
    assert_eq!(slots(&app)[4], Some(Action::Sit));
    assert_eq!(hotkey(&app), None);
    release(&mut app, Some(fifth));
    // The presses that put hotkeys down clicked nothing.
    assert_eq!(clicked(&app), [] as [u8; 0]);
}

#[test]
fn replacing_an_unusable_shortcut_carries_its_stored_binding() {
    let mut app = app();
    let gem = control(&mut app, 1, Some(Source::Gem(0)));
    let fifth = control(&mut app, 5, Some(Source::Slot(4)));
    let sixth = control(&mut app, 6, Some(Source::Slot(5)));
    // Hotbuttons 5 and 6 start as gems 5 and 6, which hold no spell.
    assert_eq!(slots(&app)[4], Some(Action::Gem(4)));
    assert_eq!(slots(&app)[5], Some(Action::Gem(5)));
    // A click swaps the stored shortcut, even without a memorized spell.
    pick_up(&mut app, gem);
    press(&mut app, Some(fifth));
    release(&mut app, Some(fifth));
    assert_eq!(slots(&app)[4], Some(Action::Gem(0)));
    assert_eq!(hotkey(&app), Some(Action::Gem(4)));
    press(&mut app, None);
    release(&mut app, None);
    // Letting go of a hold over another shortcut also swaps it.
    press(&mut app, Some(gem));
    hold(&mut app);
    release(&mut app, Some(sixth));
    assert_eq!(slots(&app)[5], Some(Action::Gem(0)));
    assert_eq!(hotkey(&app), Some(Action::Gem(5)));
    assert_eq!(clicked(&app), [] as [u8; 0]);
}

#[test]
fn a_hold_can_pick_up_a_stored_shortcut_whose_gem_is_empty() {
    let mut app = app();
    let fifth = control(&mut app, 5, Some(Source::Slot(4)));
    press(&mut app, Some(fifth));
    assert_eq!(clicked(&app), [] as [u8; 0]);
    hold(&mut app);
    assert_eq!(hotkey(&app), Some(Action::Gem(4)));
    release(&mut app, Some(fifth));
    assert_eq!(clicked(&app), [] as [u8; 0]);
    assert_eq!(slots(&app)[4], None);
    assert_eq!(hotkey(&app), Some(Action::Gem(4)));
}

#[test]
fn a_hotbutton_held_leaves_its_slot_and_drops_where_the_hold_is_let_go() {
    let mut app = app();
    let first = control(&mut app, 1, Some(Source::Slot(0)));
    let ninth = control(&mut app, 9, Some(Source::Slot(8)));
    press(&mut app, Some(first));
    hold(&mut app);
    assert_eq!(slots(&app)[0], None);
    assert_eq!(hotkey(&app), Some(Action::Gem(0)));
    // Let go over the hotbutton it came from, it stays on the cursor.
    release(&mut app, Some(first));
    assert_eq!(slots(&app)[0], None);
    assert_eq!(hotkey(&app), Some(Action::Gem(0)));
    // Put back, then held and let go over the ninth: they swap.
    press(&mut app, Some(first));
    release(&mut app, Some(first));
    assert_eq!(slots(&app)[0], Some(Action::Gem(0)));
    press(&mut app, Some(first));
    hold(&mut app);
    release(&mut app, Some(ninth));
    assert_eq!(slots(&app)[8], Some(Action::Gem(0)));
    assert_eq!(hotkey(&app), Some(Action::Sit));
    assert_eq!(clicked(&app), [] as [u8; 0]);
}

#[test]
fn a_click_elsewhere_throws_the_hotkey_away_and_does_nothing_else() {
    let mut app = app();
    let gem = control(&mut app, 1, Some(Source::Gem(0)));
    let plain = control(&mut app, 2, None);
    pick_up(&mut app, gem);
    press(&mut app, Some(plain));
    assert_eq!(hotkey(&app), None);
    assert_eq!(clicked(&app), [] as [u8; 0]);
    assert_eq!(
        app.world().get::<Interaction>(plain),
        Some(&Interaction::Hovered)
    );
    release(&mut app, Some(plain));
    // A click on the world, over no control, throws it away too, and
    // says so for the world's own click.
    pick_up(&mut app, gem);
    press(&mut app, None);
    assert_eq!(hotkey(&app), None);
    assert!(app.world().resource::<crate::clicks::Holds>().taken);
    release(&mut app, None);
    assert!(!app.world().resource::<crate::clicks::Holds>().taken);
    // A click on a gem with no hotkey left casts again.
    press(&mut app, Some(gem));
    release(&mut app, Some(gem));
    assert_eq!(clicked(&app), [1]);
}

#[test]
fn anything_else_on_the_cursor_or_leaving_the_world_ends_the_hotkey() {
    let mut app = app();
    let gem = control(&mut app, 1, Some(Source::Gem(0)));
    pick_up(&mut app, gem);
    app.world_mut()
        .resource_mut::<crate::spellbook::BookHand>()
        .held = Some(crate::spellbook::Entry { slot: 3, spell: 9 });
    app.update();
    assert_eq!(hotkey(&app), None);
    app.world_mut()
        .resource_mut::<crate::spellbook::BookHand>()
        .held = None;
    pick_up(&mut app, gem);
    let mut item = crate::preview::items().remove(0);
    item.slot = InventorySlot::CURSOR;
    testing::inventory(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        eq_client_core::inventory::InventoryUpdate::Snapshot(vec![item]),
    );
    app.update();
    assert_eq!(hotkey(&app), None);
    app.insert_resource(world());
    pick_up(&mut app, gem);
    assert_eq!(hotkey(&app), Some(Action::Gem(0)));
    app.insert_resource(OnlineState::new(true));
    app.update();
    assert_eq!(hotkey(&app), None);
}

#[test]
fn what_each_control_gives_follows_what_it_holds_now() {
    let online = world();
    let world = online.world();
    let bindings = Bindings::default();
    assert_eq!(
        Source::Gem(0).binding(world, &bindings, &crate::abilities::Choices::default()),
        Some(Action::Gem(0))
    );
    assert_eq!(
        Source::Gem(1).binding(world, &bindings, &crate::abilities::Choices::default()),
        None
    );
    // A hotbutton gives its stored shortcut independently of usability.
    assert_eq!(
        Source::Slot(0).binding(world, &bindings, &crate::abilities::Choices::default()),
        Some(Action::Gem(0))
    );
    assert_eq!(
        Source::Slot(1).binding(world, &bindings, &crate::abilities::Choices::default()),
        Some(Action::Gem(1))
    );
    assert_eq!(
        Source::Slot(8).binding(world, &bindings, &crate::abilities::Choices::default()),
        Some(Action::Sit)
    );
    assert_eq!(
        Source::Fixed(Action::Camp).binding(
            world,
            &bindings,
            &crate::abilities::Choices::default()
        ),
        Some(Action::Camp)
    );
}

#[test]
fn the_cursor_shows_a_gems_spell_an_items_picture_or_a_hotbuttons_words() {
    let mut online = world();
    let mut item = crate::preview::items().remove(0);
    item.slot = InventorySlot(23);
    item.details.icon = Some(500);
    let (id, name) = (item.details.id, item.details.name.clone());
    testing::inventory(
        &mut online,
        eq_client_core::inventory::InventoryUpdate::Snapshot(vec![item]),
    );
    let mut fields = vec!["0"; 145];
    fields[0] = "73";
    fields[1] = "Synthetic spell";
    fields[144] = "36";
    let names = crate::spellbook::SpellNames::parse(&fields.join("^"));
    let face = |hotkey| Face::of(hotkey, online.world(), &names);
    assert_eq!(
        face(Action::Gem(0)),
        Face {
            picture: Some(Picture::Spell(36)),
            words: "Synthetic spell".into(),
        }
    );
    let slot = InventorySlot(23);
    assert_eq!(
        face(Action::Item { slot, id }),
        Face {
            picture: Some(Picture::Item(500)),
            words: name,
        }
    );
    // Missing action data still leaves visible shortcut feedback.
    assert_eq!(
        face(Action::Item { slot, id: id + 1 }).words,
        "Item shortcut"
    );
    assert_eq!(face(Action::Gem(1)).words, "Spell gem 2");
    assert_eq!(
        face(Action::Camp),
        Face {
            picture: None,
            words: "Camp".into(),
        }
    );
}

#[test]
fn only_a_worn_or_carried_item_with_a_click_effect_is_given() {
    let mut online = world();
    let mut items = Vec::new();
    for slot in [0, 21, 22, 29, 251, 330, 30, 331, 2000, 2031, 3000, 4000] {
        let mut item = crate::preview::items().remove(0);
        item.slot = InventorySlot(slot);
        item.activation.effect = Some(eq_client_core::inventory::ClickEffect {
            spell_id: 73,
            kind: eq_client_core::inventory::ClickKind::Click,
            required_level: 1,
            effect_level: 1,
            cast_time_ms: 1000,
            recast_delay_seconds: 0,
            recast_type: 0,
        });
        items.push(item);
    }
    let mut plain = crate::preview::items().remove(0);
    plain.slot = InventorySlot(23);
    plain.activation.effect = None;
    items.push(plain);
    testing::inventory(
        &mut online,
        eq_client_core::inventory::InventoryUpdate::Snapshot(items),
    );
    let world = online.world();
    let given = |slot| {
        Source::Item(InventorySlot(slot)).binding(
            world,
            &Bindings::default(),
            &crate::abilities::Choices::default(),
        )
    };
    for slot in [0, 21, 22, 29, 251, 330] {
        assert!(
            matches!(given(slot), Some(Action::Item { slot: at, .. }) if at.0 == slot),
            "{slot}"
        );
    }
    // Not the cursor or a bag on it, the bank, a trade or a world
    // container, nor a carried item without a click effect.
    for slot in [30, 331, 2000, 2031, 3000, 4000, 23] {
        assert_eq!(given(slot), None, "{slot}");
    }
    // Editing a stored item shortcut does not depend on the item still
    // being usable. Activation checks remain separate.
    let id = world.inventory().items()[&InventorySlot(22)].details.id;
    let bound = |slot, id| {
        let mut bindings = Bindings::default();
        bindings.0[0] = Some(Action::Item {
            slot: InventorySlot(slot),
            id,
        });
        Source::Slot(0).binding(world, &bindings, &crate::abilities::Choices::default())
    };
    assert_eq!(
        bound(22, id),
        Some(Action::Item {
            slot: InventorySlot(22),
            id,
        })
    );
    for (slot, id) in [(22, id + 1), (23, id), (24, id), (2000, id)] {
        assert_eq!(
            bound(slot, id),
            Some(Action::Item {
                slot: InventorySlot(slot),
                id
            }),
            "{slot}"
        );
    }
}
