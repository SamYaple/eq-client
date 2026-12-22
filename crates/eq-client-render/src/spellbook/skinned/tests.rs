use super::*;
use eq_client_core::{SpellUpdate, WorldEvent, WorldUpdate, world::Link};

/// The spellbook command a sent command carries.
fn book(command: ClientCommand) -> SpellbookCommand {
    match command {
        ClientCommand::Spellbook(stamped) => stamped.command,
        other => panic!("not a spellbook command: {other:?}"),
    }
}

fn scroll(spell: u32) -> eq_client_core::inventory::InventoryItem {
    eq_client_core::inventory::InventoryItem {
        activation: eq_client_core::inventory::ItemActivation::default(),
        scroll_spell: Some(spell),
        book: None,
        rules: eq_client_core::inventory::ItemPlacement {
            item_type: 20,
            ..eq_client_core::inventory::ItemPlacement::default()
        },
        slot: InventorySlot::CURSOR,
        details: eq_client_core::ItemDetails {
            base_held_model: None,
            equipment: None,
            bonuses: None,
            id: 15000 + spell,
            name: "Synthetic scroll".into(),
            lore: String::new(),
            weight_tenths: 1,
            slots: 0,
            classes: 1,
            races: 1,
            flags: Vec::new(),
            stats: Vec::new(),
            price: None,
            icon: None,
        },
        stack_count: None,
        charges: 1,
        bag_slots: 0,
        augments: Default::default(),
    }
}

/// A player whose book holds spell 42 in its second place.
fn online() -> crate::online::OnlineState {
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 7, crate::online::testing::player(1));
    let mut book = eq_client_core::SpellBook::default();
    book.apply(&eq_client_core::SpellUpdate::Slot {
        slot: 1,
        spell_id: 42,
        mode: 0,
    });
    crate::online::testing::news(&mut online, [eq_client_core::WorldEvent::SpellBook(book)]);
    online
}

#[test]
fn book_slots_resolve_empty_occupied_and_hover_art_from_sidl() {
    let mut app = App::new();
    app.init_resource::<Assets<Image>>();
    crate::sheets::testing::blank(&mut app);
    let frame = |name, x| {
        format!(
            "<Ui2DAnimation item=\"{name}\"><Frames>\
            <Texture>spells01.tga</Texture><Location><X>{x}</X><Y>0</Y></Location>\
            <Size><CX>8</CX><CY>8</CY></Size></Frames></Ui2DAnimation>"
        )
    };
    let definitions = format!(
        "<XML>{}{}{}{}</XML>",
        frame("A_SpellBookSlot", 0),
        frame("BlueIconBackground", 10),
        frame("RedIconBackground", 20),
        frame("Hover", 30)
    );
    crate::sheets::testing::definitions(&mut app, &definitions);
    let mut fields = vec!["0"; 147];
    fields[0] = "42";
    fields[71] = "1";
    fields[131] = "5";
    let names = SpellNames::parse_for(
        &fields.join("^"),
        eq_client_assets::ui::InstalledClient::EqMac,
    );
    app.insert_resource(online())
        .insert_resource(names)
        .init_resource::<BookView>()
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig {
            eq_directory: Some("synthetic-install".into()),
            ..default()
        }))
        .add_systems(Update, frames);
    let spawn = |app: &mut App, place| {
        app.world_mut()
            .spawn((
                BookPlace(place),
                crate::skinned::SkinButton(eq_client_assets::sidl::ButtonLook {
                    flyby: Some(eq_client_assets::sidl::Piece {
                        texture: "spells01.tga".into(),
                        x: 30,
                        y: 0,
                        width: 8,
                        height: 8,
                    }),
                    ..default()
                }),
                Interaction::None,
                ImageNode::default(),
            ))
            .id()
    };
    let empty = spawn(&mut app, 0);
    let occupied = spawn(&mut app, 1);
    let rect = |app: &App, entity| app.world().get::<ImageNode>(entity).unwrap().rect;
    app.update();
    assert_eq!(rect(&app, empty), Some(Rect::new(0.0, 0.0, 8.0, 8.0)));
    assert_eq!(rect(&app, occupied), Some(Rect::new(10.0, 0.0, 18.0, 8.0)));
    *app.world_mut().get_mut::<Interaction>(occupied).unwrap() = Interaction::Hovered;
    app.update();
    assert_eq!(rect(&app, occupied), Some(Rect::new(30.0, 0.0, 38.0, 8.0)));
    *app.world_mut().get_mut::<Interaction>(occupied).unwrap() = Interaction::None;
    fields[71] = "0";
    app.insert_resource(SpellNames::parse_for(
        &fields.join("^"),
        eq_client_assets::ui::InstalledClient::EqMac,
    ));
    app.update();
    assert_eq!(rect(&app, occupied), Some(Rect::new(20.0, 0.0, 28.0, 8.0)));
    app.world_mut().resource_mut::<BookView>().spread = 1;
    app.update();
    assert_eq!(rect(&app, occupied), Some(Rect::new(0.0, 0.0, 8.0, 8.0)));
}

#[test]
fn a_place_on_the_open_pages_is_its_place_in_the_book() {
    let view = BookView {
        spread: 2,
        ..default()
    };
    assert_eq!(view.slot(0), 32);
    assert_eq!(view.slot(15), 47);
    let online = online();
    let first = BookView::default();
    assert_eq!(first.spell(online.world().spell_book(), 1), Some(42));
    assert_eq!(first.spell(online.world().spell_book(), 0), None);
    assert_eq!(view.spell(None, 1), None);
}

#[test]
fn a_scroll_is_scribed_into_the_empty_place_clicked_and_refused_elsewhere() {
    let mut online = online();
    crate::online::testing::inventory(
        &mut online,
        eq_client_core::inventory::InventoryUpdate::Snapshot(vec![scroll(73)]),
    );
    let (queue, sent) = std::sync::mpsc::sync_channel(4);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    let names = SpellNames::parse("73^Synthetic spell");
    let messages = crate::hud::messages::Messages::default();
    let mut requests = ActionRequests::default();
    // The place holds a spell.
    let refused = scribe(
        (&online, &outbox),
        (1, Some(42), Some(73)),
        (&names, &messages),
        Some(&mut requests),
        std::time::Instant::now(),
    );
    assert!(refused.is_some());
    assert!(sent.try_recv().is_err());
    // An empty place takes it, where it was clicked.
    let scribed = scribe(
        (&online, &outbox),
        (5, None, Some(73)),
        (&names, &messages),
        Some(&mut requests),
        std::time::Instant::now(),
    );
    assert_eq!(scribed, None);
    assert!(matches!(
        sent.try_recv().unwrap(),
        ClientCommand::Spellbook(Stamped {
            command: SpellbookCommand::Scribe {
                slot: 5,
                spell_id: 73,
                ..
            },
            ..
        })
    ));
    let request = requests.book.unwrap();
    assert_eq!(request.change, BookChange::Scribe);
    assert_eq!(request.label, "Scribing Synthetic spell");
    // A scroll for a spell the book has already is refused.
    crate::online::testing::inventory(
        &mut online,
        eq_client_core::inventory::InventoryUpdate::Snapshot(vec![scroll(42)]),
    );
    let refused = scribe(
        (&online, &outbox),
        (6, None, Some(42)),
        (&names, &messages),
        None,
        std::time::Instant::now(),
    );
    assert!(refused.is_some());
    assert!(sent.try_recv().is_err());
}

/// The Titanium press's refusal for this cursor item clicked into book
/// place `slot`: what the chat says, with nothing sent and the item
/// still on the cursor.
fn press(
    item: eq_client_core::inventory::InventoryItem,
    slot: usize,
    spells: &str,
) -> Option<Said> {
    let mut online = online();
    crate::online::testing::inventory(
        &mut online,
        eq_client_core::inventory::InventoryUpdate::Snapshot(vec![item.clone()]),
    );
    let (queue, sent) = std::sync::mpsc::sync_channel(4);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    let names = SpellNames::parse(spells);
    // A table with the program's ids, in placeholder words.
    let messages = crate::hud::messages::Messages::parse(
        "EQST0002\n0 1\n181 line 181\n6192 line 6192\n12047 line 12047\n\
             12048 line 12048 %1 %2\n12050 line 12050\n12051 line 12051\n",
    );
    let in_place = online
        .world()
        .spell_book()
        .and_then(|book| book.slots()[slot]);
    let said = scribe(
        (&online, &outbox),
        (slot, in_place, item.scroll_spell),
        (&names, &messages),
        None,
        std::time::Instant::now(),
    );
    assert!(sent.try_recv().is_err(), "a refused press sent a request");
    assert_eq!(
        online
            .world()
            .inventory()
            .items()
            .get(&InventorySlot::CURSOR),
        Some(&item)
    );
    said
}

#[allow(clippy::unnecessary_wraps)] // Compared with what a press returns.
fn official(text: &str) -> Option<Said> {
    Some(Said::official(text))
}

#[test]
fn the_titanium_press_refuses_in_the_programs_order_by_its_string_ids() {
    // Spell 73 is level 1 for the player's class (warrior); 74 level 2;
    // 75 has no warrior level.
    let mut fields = vec![""; 120];
    let mut spells = String::new();
    for (id, level) in [("73", "1"), ("74", "2"), ("75", "255")] {
        fields[0] = id;
        fields[1] = "Synthetic spell";
        fields[104] = level;
        spells.push_str(&fields.join("^"));
        spells.push('\n');
    }
    // Check 4: not a scroll (item type), or one the class cannot use.
    let mut not_scroll = scroll(73);
    not_scroll.rules.item_type = 0;
    assert_eq!(press(not_scroll, 5, &spells), official("line 181"));
    let mut other_class = scroll(73);
    other_class.details.classes = 2;
    assert_eq!(press(other_class.clone(), 5, &spells), official("line 181"));
    // The class test comes before the place, the book and the level.
    other_class.scroll_spell = Some(74);
    assert_eq!(press(other_class, 1, &spells), official("line 181"));
    // Check 5, then 6: the place holds a spell; the book has it.
    assert_eq!(press(scroll(74), 1, &spells), official("line 12051"));
    assert_eq!(press(scroll(42), 5, &spells), official("line 12050"));
    // Check 7: no level for the class; above the player's level, with
    // the level and the spell's name.
    assert_eq!(press(scroll(75), 5, &spells), official("line 12047"));
    assert_eq!(
        press(scroll(74), 5, &spells),
        official("line 12048 2 Synthetic spell")
    );
    // The level comes before the stack.
    let mut stack = scroll(74);
    stack.stack_count = Some(2);
    assert_eq!(
        press(stack.clone(), 5, &spells),
        official("line 12048 2 Synthetic spell")
    );
    // Check 8: a stack of two or more.
    stack.scroll_spell = Some(73);
    assert_eq!(press(stack, 5, &spells), official("line 6192"));
    // Without the installed strings, this client's words say it.
    let mut not_scroll = scroll(73);
    not_scroll.rules.item_type = 0;
    let mut online = online();
    crate::online::testing::inventory(
        &mut online,
        eq_client_core::inventory::InventoryUpdate::Snapshot(vec![not_scroll]),
    );
    let (queue, _sent) = std::sync::mpsc::sync_channel(4);
    let said = scribe(
        (&online, &crate::outbox::Outbox::new(Some(queue))),
        (5, None, None),
        (
            &SpellNames::parse(&spells),
            &crate::hud::messages::Messages::default(),
        ),
        None,
        std::time::Instant::now(),
    );
    assert_eq!(
        said,
        Some(Said::own("That is not a scroll you can scribe."))
    );
}

#[test]
fn a_pending_spell_action_returns_silently_on_titanium_and_says_so_on_the_mac_era() {
    for (generation, said) in [
        (eq_client_core::GameDialect::Titanium, None),
        (
            eq_client_core::GameDialect::EqMac,
            Some(Said::own("Wait for the current spell action")),
        ),
    ] {
        let mut online = online();
        let player = online.world().player().unwrap().clone();
        let mut world = eq_client_core::world::ClientWorld::default();
        world.carry_as(generation);
        crate::online::testing::set_world(&mut online, world);
        crate::online::testing::admit(&mut online, 7, player);
        let mut book = eq_client_core::SpellBook::default();
        book.apply(&eq_client_core::SpellUpdate::Slot {
            slot: 1,
            spell_id: 42,
            mode: 0,
        });
        crate::online::testing::news(
            &mut online,
            [
                eq_client_core::WorldEvent::SpellBook(book),
                eq_client_core::WorldEvent::BookAction(eq_client_core::BookActionStatus::Preparing),
            ],
        );
        crate::online::testing::inventory(
            &mut online,
            eq_client_core::inventory::InventoryUpdate::Snapshot(vec![scroll(73)]),
        );
        let (queue, sent) = std::sync::mpsc::sync_channel(4);
        let refused = scribe(
            (&online, &crate::outbox::Outbox::new(Some(queue))),
            (5, None, Some(73)),
            (
                &SpellNames::parse("73^Synthetic spell"),
                &crate::hud::messages::Messages::default(),
            ),
            None,
            std::time::Instant::now(),
        );
        assert_eq!(refused, said, "{generation:?}");
        assert!(sent.try_recv().is_err());
    }
}

#[test]
fn the_mac_era_press_keeps_its_earlier_rules() {
    let mut online = online();
    let player = online.world().player().unwrap().clone();
    let mut world = eq_client_core::world::ClientWorld::default();
    world.carry_as(eq_client_core::GameDialect::EqMac);
    crate::online::testing::set_world(&mut online, world);
    crate::online::testing::admit(&mut online, 7, player);
    crate::online::testing::news(
        &mut online,
        [eq_client_core::WorldEvent::SpellBook(
            eq_client_core::SpellBook::default(),
        )],
    );
    // A stack of a class's unusable scroll typed as no scroll, above
    // the player's level: none of the Titanium press's tests apply.
    let mut item = scroll(74);
    item.rules.item_type = 0;
    item.details.classes = 2;
    item.stack_count = Some(2);
    crate::online::testing::inventory(
        &mut online,
        eq_client_core::inventory::InventoryUpdate::Snapshot(vec![item]),
    );
    let (queue, sent) = std::sync::mpsc::sync_channel(4);
    let mut fields = vec![""; 120];
    fields[0] = "74";
    fields[104] = "2";
    let said = scribe(
        (&online, &crate::outbox::Outbox::new(Some(queue))),
        (5, None, Some(74)),
        (
            &SpellNames::parse(&fields.join("^")),
            &crate::hud::messages::Messages::default(),
        ),
        None,
        std::time::Instant::now(),
    );
    assert_eq!(said, None);
    assert!(matches!(
        sent.try_recv().unwrap(),
        ClientCommand::Spellbook(Stamped {
            command: SpellbookCommand::Scribe {
                slot: 5,
                spell_id: 74,
                ..
            },
            ..
        })
    ));
}

#[test]
fn a_right_click_chooses_a_spell_to_swap_or_delete_and_says_how() {
    let mut online = online();
    let (queue, sent) = std::sync::mpsc::sync_channel(4);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    let messages = crate::hud::messages::Messages::default();
    let mut hand = BookHand::default();
    // An empty place chooses nothing.
    let said = choose(
        (0, None),
        &mut hand,
        (online.world(), &outbox),
        (&messages, None),
    );
    assert_eq!(said, Vec::new());
    assert_eq!(hand.chosen, None);
    // A spell is chosen, with how to swap it and how to delete it.
    let said = choose(
        (1, Some(42)),
        &mut hand,
        (online.world(), &outbox),
        (&messages, None),
    );
    assert_eq!(said.len(), 2);
    assert!(said.iter().all(|(_, refused)| !refused));
    assert_eq!(hand.chosen, Some(Entry { slot: 1, spell: 42 }));
    // A right click on it again unchooses it.
    let said = choose(
        (1, Some(42)),
        &mut hand,
        (online.world(), &outbox),
        (&messages, None),
    );
    assert_eq!(said, Vec::new());
    assert!(hand.chosen.is_none());
    // A right click on another place swaps the two.
    choose(
        (1, Some(42)),
        &mut hand,
        (online.world(), &outbox),
        (&messages, None),
    );
    let said = choose(
        (9, None),
        &mut hand,
        (online.world(), &outbox),
        (&messages, None),
    );
    assert_eq!(said.len(), 1);
    assert_eq!(
        book(sent.try_recv().unwrap()),
        SpellbookCommand::Swap {
            from: 1,
            to: 9,
            from_spell: 42,
            to_spell: None,
        }
    );
    assert!(hand.chosen.is_none());
    // The worker confirms the swap before forwarding the new slots.
    for event in [
        WorldEvent::BookAction(BookActionStatus::Confirmed),
        WorldEvent::Spell(SpellUpdate::BookSwap { from: 1, to: 9 }),
    ] {
        crate::online::testing::book_news(&mut online, &outbox, event);
    }
    // The Delete key deletes the chosen spell; the answer is said once
    // the server gives it.
    choose(
        (9, Some(42)),
        &mut hand,
        (online.world(), &outbox),
        (&messages, None),
    );
    delete(&mut hand, online.world(), &outbox, None);
    assert_eq!(
        book(sent.try_recv().unwrap()),
        SpellbookCommand::Delete {
            slot: 9,
            spell_id: 42,
        }
    );
    let mut chat = ChatState::default();
    answer(&mut hand, online.world(), &messages, &mut chat);
    assert_eq!(chat.newest(), "");
    for status in [BookActionStatus::AwaitingReply, BookActionStatus::Confirmed] {
        crate::online::testing::book_news(&mut online, &outbox, WorldEvent::BookAction(status));
        answer(&mut hand, online.world(), &messages, &mut chat);
        assert_eq!(chat.newest(), "");
    }
    outbox.interrupt_book(online.world().session_id());
    answer(&mut hand, online.world(), &messages, &mut chat);
    assert!(hand.editing.is_some());
    assert_eq!(chat.newest(), "");

    crate::online::testing::book_news(
        &mut online,
        &outbox,
        WorldEvent::Spell(SpellUpdate::BookDeletion {
            slot: 9,
            success: true,
        }),
    );
    answer(&mut hand, online.world(), &messages, &mut chat);
    assert_eq!(chat.newest(), "The spell is gone from the book.");
    // With nothing chosen, the key does nothing.
    delete(&mut hand, online.world(), &outbox, None);
    assert!(sent.try_recv().is_err());
}

#[test]
fn a_late_delete_updates_the_book_without_claiming_a_timed_out_result() {
    let mut online = online();
    let mut hand = BookHand {
        chosen: Some(Entry { slot: 1, spell: 42 }),
        ..BookHand::default()
    };
    let (queue, sent) = std::sync::mpsc::sync_channel(1);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    let messages = crate::hud::messages::Messages::default();
    let mut chat = ChatState::default();
    delete(&mut hand, online.world(), &outbox, None);
    assert!(matches!(
        sent.try_recv().unwrap(),
        ClientCommand::Spellbook(Stamped {
            command: SpellbookCommand::Delete {
                slot: 1,
                spell_id: 42,
                ..
            },
            ..
        })
    ));

    crate::online::testing::book_news(
        &mut online,
        &outbox,
        WorldEvent::BookAction(BookActionStatus::AwaitingReply),
    );
    answer(&mut hand, online.world(), &messages, &mut chat);
    assert!(hand.editing.is_some());
    crate::online::testing::book_news(
        &mut online,
        &outbox,
        WorldEvent::BookAction(BookActionStatus::Unconfirmed),
    );
    answer(&mut hand, online.world(), &messages, &mut chat);
    assert!(hand.editing.is_none());
    assert_eq!(online.world().spell_book().unwrap().slots()[1], Some(42));
    assert_eq!(chat.newest(), "Spellbook change unconfirmed.");

    crate::online::testing::book_news(
        &mut online,
        &outbox,
        WorldEvent::Spell(SpellUpdate::BookDeletion {
            slot: 1,
            success: true,
        }),
    );
    answer(&mut hand, online.world(), &messages, &mut chat);
    assert!(hand.editing.is_none());
    assert_eq!(online.world().spell_book().unwrap().slots()[1], None);
    assert_eq!(chat.newest(), "Spellbook change unconfirmed.");
    assert!(sent.try_recv().is_err());
}

/// An app with the skin's book open, a spell chosen in place 1, and the
/// confirmation dialog's buttons answering before the book's clicks.
fn book_app() -> (App, std::sync::mpsc::Receiver<ClientCommand>) {
    let mut app = crate::testing::app();
    let (queue, sent) = std::sync::mpsc::sync_channel(4);
    let hand = BookHand {
        chosen: Some(Entry { slot: 1, spell: 42 }),
        ..BookHand::default()
    };
    let mut shown = crate::windows::Shown::default();
    shown.open(WindowId::Spellbook);
    app.insert_resource(online())
        .insert_resource(crate::outbox::Outbox::new(Some(queue)))
        .insert_resource(crate::skinned::Skinned::of(&[WindowId::Spellbook]))
        .insert_resource(shown)
        .insert_resource(hand)
        .add_systems(Update, (crate::confirm::buttons, clicks).chain());
    (app, sent)
}

/// Presses the Delete key afresh.
fn press_delete(app: &mut App) {
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.reset(KeyCode::Delete);
    keys.press(KeyCode::Delete);
}

/// Answers the confirmation dialog, with the key let go.
fn answer_dialog(app: &mut App, yes: bool) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset(KeyCode::Delete);
    let answer = app
        .world_mut()
        .spawn((Interaction::None, crate::confirm::AnswerButton(yes)))
        .id();
    crate::clicks::testing::click(app, answer);
}

#[test]
fn the_delete_key_asks_first_and_only_while_no_box_has_the_keyboard() {
    let (mut app, sent) = book_app();
    let question = Question::DeleteSpell { slot: 1, spell: 42 };
    // A Delete typed in the chat box asks nothing.
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    press_delete(&mut app);
    app.update();
    assert_eq!(app.world().resource::<Asked>().question(), None);
    // With the game holding the keyboard, it asks first.
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = false;
    app.update();
    assert!(sent.try_recv().is_err());
    assert_eq!(app.world().resource::<Asked>().question(), Some(question));
    // No keeps the spell, no longer chosen.
    answer_dialog(&mut app, false);
    app.update();
    assert!(sent.try_recv().is_err());
    assert!(app.world().resource::<BookHand>().chosen.is_none());
    // Chosen again, Yes deletes it.
    app.world_mut().resource_mut::<BookHand>().chosen = Some(Entry { slot: 1, spell: 42 });
    press_delete(&mut app);
    app.update();
    answer_dialog(&mut app, true);
    app.update();
    assert!(matches!(
        sent.try_recv().unwrap(),
        ClientCommand::Spellbook(Stamped {
            command: SpellbookCommand::Delete {
                slot: 1,
                spell_id: 42,
                ..
            },
            ..
        })
    ));
    assert!(app.world().resource::<BookHand>().chosen.is_none());
    // Closing the book takes a question back.
    app.world_mut().resource_mut::<BookHand>().chosen = Some(Entry { slot: 1, spell: 42 });
    press_delete(&mut app);
    app.update();
    assert_eq!(app.world().resource::<Asked>().question(), Some(question));
    app.world_mut()
        .resource_mut::<crate::windows::Shown>()
        .close(WindowId::Spellbook);
    app.update();
    assert_eq!(app.world().resource::<Asked>().question(), None);
}

#[test]
fn a_cast_does_not_stop_book_deletion_or_waive_its_real_consent() {
    use crate::online::testing;
    for enabled in [false, true] {
        let (mut app, sent) = book_app();
        let own = app
            .world()
            .resource::<crate::online::OnlineState>()
            .world()
            .player()
            .unwrap()
            .spawn_id;
        {
            let mut online = app.world_mut().resource_mut::<crate::online::OnlineState>();
            testing::spell(
                &mut online,
                SpellUpdate::Began {
                    caster_id: own,
                    spell_id: 42,
                    duration_ms: 1000,
                },
            );
            testing::casting_options(&mut online, enabled);
        }
        press_delete(&mut app);
        app.update();
        assert_eq!(
            app.world().resource::<Asked>().question(),
            Some(Question::DeleteSpell { slot: 1, spell: 42 })
        );
        assert!(sent.try_recv().is_err());
        answer_dialog(&mut app, true);
        app.update();
        assert!(matches!(
            sent.try_recv(),
            Ok(ClientCommand::Spellbook(Stamped {
                command: SpellbookCommand::Delete {
                    slot: 1,
                    spell_id: 42
                },
                ..
            }))
        ));
        app.update();
        assert!(sent.try_recv().is_err());
    }
}

#[test]
fn book_swapping_during_a_cast_still_requires_current_slots_and_no_pending_answer() {
    use crate::online::testing;
    let mut online = online();
    let own = online.world().player().unwrap().spawn_id;
    testing::spell(
        &mut online,
        SpellUpdate::Began {
            caster_id: own,
            spell_id: 42,
            duration_ms: 1000,
        },
    );
    let (queue, sent) = std::sync::mpsc::sync_channel(2);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    let messages = crate::hud::messages::Messages::default();
    let mut hand = BookHand::default();
    choose(
        (1, Some(42)),
        &mut hand,
        (online.world(), &outbox),
        (&messages, None),
    );
    testing::pending_cast(&mut online, Some(43));
    choose(
        (9, None),
        &mut hand,
        (online.world(), &outbox),
        (&messages, None),
    );
    assert!(sent.try_recv().is_err());
    assert_eq!(hand.chosen, Some(Entry { slot: 1, spell: 42 }));
    testing::pending_cast(&mut online, None);
    choose(
        (9, None),
        &mut hand,
        (online.world(), &outbox),
        (&messages, None),
    );
    assert_eq!(
        book(sent.try_recv().unwrap()),
        SpellbookCommand::Swap {
            from: 1,
            to: 9,
            from_spell: 42,
            to_spell: None,
        }
    );
    assert!(sent.try_recv().is_err());
}

#[test]
fn with_asking_turned_off_the_delete_key_deletes_at_once() {
    let (mut app, sent) = book_app();
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .set(
            eq_client_core::options::Toggle::Qol(Fix::AskBeforeDeletingSpells),
            false,
        );
    press_delete(&mut app);
    app.update();
    assert!(matches!(
        sent.try_recv().unwrap(),
        ClientCommand::Spellbook(Stamped {
            command: SpellbookCommand::Delete {
                slot: 1,
                spell_id: 42,
                ..
            },
            ..
        })
    ));
    assert_eq!(app.world().resource::<Asked>().question(), None);
}

#[test]
fn a_rejected_skinned_delete_keeps_its_result_when_the_link_resumes() {
    use crate::online::{OnlineState, Updates, receive};
    use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
    use eq_client_core::chat::ChatTab;
    use std::sync::{Mutex, mpsc};

    let (mut app, sent) = book_app();
    let (updates, incoming) = mpsc::channel();
    app.insert_resource(Updates(Mutex::new(Some(incoming))))
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_systems(Update, receive.before(clicks));

    press_delete(&mut app);
    app.update();
    answer_dialog(&mut app, true);
    app.update();
    assert!(matches!(
        sent.try_recv().unwrap(),
        ClientCommand::Spellbook(Stamped {
            command: SpellbookCommand::Delete {
                slot: 1,
                spell_id: 42,
                ..
            },
            ..
        })
    ));

    for update in [
        WorldUpdate::Game(WorldEvent::BookAction(BookActionStatus::Rejected(
            "Server rejected spellbook deletion".into(),
        ))),
        WorldUpdate::Game(WorldEvent::Spell(SpellUpdate::BookDeletion {
            slot: 1,
            success: false,
        })),
        WorldUpdate::Connection(Link::Zoning),
    ] {
        updates.send(update).unwrap();
    }
    app.update();
    let world = app.world().resource::<OnlineState>().world();
    assert!(world.book_action_status().is_none());
    assert!(!world.connected());
    assert!(app.world().resource::<BookHand>().editing.is_none());
    assert_eq!(
        app.world().resource::<ChatState>().newest(),
        "The spell stays in the book."
    );

    updates
        .send(WorldUpdate::Connection(Link::Connected))
        .unwrap();
    app.update();
    let world = app.world().resource::<OnlineState>().world();
    assert_eq!(world.session_id(), Some(7));
    app.world()
        .resource::<crate::outbox::Outbox>()
        .post(world, |stamp| {
            ClientCommand::Spellbook(stamp.on(SpellbookCommand::Memorize {
                preparation: None,
                gem: 0,
                spell_id: 42,
            }))
        })
        .unwrap();
    assert!(matches!(
        sent.try_recv().unwrap(),
        ClientCommand::Spellbook(Stamped {
            command: SpellbookCommand::Memorize { gem: 0, .. },
            ..
        })
    ));
    for event in [
        WorldEvent::BookAction(BookActionStatus::Confirmed),
        WorldEvent::Spell(SpellUpdate::Slot {
            slot: 0,
            spell_id: 42,
            mode: 1,
        }),
    ] {
        updates.send(WorldUpdate::Game(event)).unwrap();
    }
    app.update();
    let world = app.world().resource::<OnlineState>().world();
    assert_eq!(world.gem(0), Some(42));
    assert_eq!(world.spell_book().unwrap().slots()[1], Some(42));
    let chat = app.world().resource::<ChatState>();
    let lines = chat.history.lines(ChatTab::All);
    assert_eq!(
        lines
            .iter()
            .filter(|(_, line)| line.message.text == "The spell stays in the book.")
            .count(),
        1
    );
    assert!(
        lines
            .iter()
            .all(|(_, line)| line.message.text != "The spell is gone from the book.")
    );
}

#[test]
fn a_session_offering_neither_swaps_nor_deletes_chooses_nothing() {
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::news(
        &mut online,
        [eq_client_core::WorldEvent::Entered {
            capabilities: vec![Capability::Spellbook],
            choices: Vec::new(),
            session_id: 7,
            zone: "qeytoqrg".into(),
            player: Box::new(crate::online::testing::player(1)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    let (queue, _sent) = std::sync::mpsc::sync_channel(4);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    let messages = crate::hud::messages::Messages::default();
    let mut hand = BookHand::default();
    let said = choose(
        (1, Some(42)),
        &mut hand,
        (online.world(), &outbox),
        (&messages, None),
    );
    assert_eq!(said.len(), 1);
    assert!(said[0].1);
    assert!(hand.chosen.is_none());
}

#[test]
fn a_held_spell_goes_into_the_gem_clicked_unless_a_gem_has_it() {
    let online = online();
    let (queue, sent) = std::sync::mpsc::sync_channel(4);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    let names = SpellNames::parse("42^Synthetic spell");
    let messages = crate::hud::messages::Messages::default();
    let mut requests = ActionRequests::default();
    let held = Entry { slot: 1, spell: 42 };
    assert_eq!(
        memorize(
            held,
            2,
            (&online, &outbox),
            (&names, &messages),
            Some(&mut requests),
            std::time::Instant::now()
        ),
        None
    );
    assert!(matches!(
        sent.try_recv().unwrap(),
        ClientCommand::Spellbook(Stamped {
            command: SpellbookCommand::Memorize {
                gem: 2,
                spell_id: 42,
                ..
            },
            ..
        })
    ));
    let request = requests.book.unwrap();
    assert_eq!(request.change, BookChange::Memorize);
    assert_eq!(request.label, "Memorizing Synthetic spell into gem 3");
    let mut player = crate::online::testing::player(1);
    player.memorized_spells[4] = Some(42);
    let mut memorized = crate::online::OnlineState::new(true);
    crate::online::testing::admit(&mut memorized, 7, player);
    assert!(
        memorize(
            held,
            2,
            (&memorized, &outbox),
            (&names, &messages),
            None,
            std::time::Instant::now()
        )
        .is_some()
    );
    assert!(sent.try_recv().is_err());
}
