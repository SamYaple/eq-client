#[test]
fn same_name_variants_keep_distinct_mechanics_by_spell_id() {
    let mut fields = vec!["0"; 183];
    fields[0] = "42";
    fields[1] = "Synthetic shared name";
    fields[16] = "11";
    fields[17] = "270";
    fields[181] = "7";
    fields[182] = "13";
    let first = fields.join("^");
    fields[0] = "84";
    fields[16] = "5";
    fields[182] = "21";
    let names = super::SpellNames::parse(&format!("{first}\n{}", fields.join("^")));
    assert_eq!(names.label(42), names.label(84));
    assert_eq!(
        names.mechanics(42).unwrap().base_duration(1),
        Some(eq_client_assets::spells::BaseDuration::Ticks(120))
    );
    assert_eq!(
        names.mechanics(84).unwrap().base_duration(1),
        Some(eq_client_assets::spells::BaseDuration::Ticks(2))
    );
    assert!(names.mechanics(123).is_none());
    assert_eq!(
        names
            .mechanics(42)
            .unwrap()
            .alternate_duration
            .unwrap()
            .duration,
        13
    );
    assert_eq!(
        names
            .mechanics(84)
            .unwrap()
            .alternate_duration
            .unwrap()
            .duration,
        21
    );
}
use super::*;
use bevy::window::PrimaryWindow;
use eq_client_core::stamp::Stamp;

#[test]
fn an_aliased_cast_result_releases_only_the_cast_fence() {
    use crate::online::{OnlineState, testing};
    use eq_client_core::{BookActionStatus, SpellUpdate};

    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 7, testing::player(1));
    assert!(!action_pending(online.world()));
    testing::pending_cast(&mut online, Some(42));
    assert!(action_pending(online.world()));
    testing::spell(
        &mut online,
        SpellUpdate::Began {
            caster_id: 1,
            spell_id: 2935,
            duration_ms: 3000,
        },
    );
    testing::pending_cast(&mut online, None);
    assert!(action_pending(online.world()));

    testing::book_action(&mut online, BookActionStatus::AwaitingReply);
    testing::spell(
        &mut online,
        SpellUpdate::Mana {
            spell_id: 42,
            keep_casting: false,
        },
    );
    assert!(action_pending(online.world()));
    testing::book_action(&mut online, BookActionStatus::Confirmed);
    assert!(!action_pending(online.world()));
}

#[test]
fn manual_courtesy_preserves_song_pending_and_automatic_book_holds() {
    use crate::online::{OnlineState, testing};
    use eq_client_core::{BookActionStatus, CastAnswer, SpellUpdate, WorldEvent, stamp::Admitted};
    for enabled in [false, true] {
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 7, testing::player(1));
        testing::spell(
            &mut online,
            SpellUpdate::Began {
                caster_id: 1,
                spell_id: 42,
                duration_ms: 1000,
            },
        );
        // The ordinary cast can release both manual actions while seated.
        testing::news(
            &mut online,
            [WorldEvent::Posture {
                spawn_id: 1,
                posture: eq_client_core::PostureState::Sitting,
            }],
        );
        testing::casting_options(&mut online, enabled);
        assert!(
            action_pending(online.world()),
            "automatic paths stay strict"
        );
        assert!(
            !book_edit_pending(online.world()),
            "book slot edits are always-on parity"
        );
        assert_eq!(memorize_pending(online.world()), !enabled);
        assert_eq!(scribe_pending(online.world()), !enabled);
        testing::news(
            &mut online,
            [WorldEvent::CastAnswer(Admitted {
                session_id: 7,
                event: CastAnswer::Singing { spell_id: Some(42) },
            })],
        );
        assert!(!memorize_pending(online.world()));
        assert!(
            scribe_pending(online.world()),
            "the stricter existing song rule remains"
        );
        testing::pending_cast(&mut online, Some(43));
        assert!(memorize_pending(online.world()));
        assert!(book_edit_pending(online.world()));
        testing::pending_cast(&mut online, None);
        testing::book_action(&mut online, BookActionStatus::AwaitingReply);
        assert!(book_edit_pending(online.world()));
        assert!(memorize_pending(online.world()));
        assert!(scribe_pending(online.world()));
    }
}

#[test]
fn gem_hints_show_current_occupant_replacement_and_busy_state() {
    let names = SpellNames::parse("42^Example spell\n43^Replacement spell");
    let mut spells = [None; 8];
    assert_eq!(
        gem_description(2, &spells, Some(42), &names, false),
        "Gem 3: Empty\nClick to memorize here"
    );
    spells[2] = Some(42);
    assert_eq!(
        gem_description(2, &spells, Some(43), &names, false),
        "Gem 3: Example spell\nClick to replace this spell"
    );
    assert!(gem_description(2, &spells, Some(42), &names, false).contains("Already memorized"));
    assert!(
        gem_description(2, &spells, Some(43), &names, true)
            .contains("Wait for the current spell action")
    );
    spells[2] = Some(999);
    assert!(gem_description(2, &spells, None, &names, false).contains("Spell 999"));
}

#[test]
fn spell_details_distinguish_missing_values_from_zero_and_replace_whole_records() {
    let mut fields = vec!["0"; 145];
    fields[0] = "73";
    fields[1] = "Synthetic spell";
    fields[9] = "100";
    fields[13] = "2500";
    fields[19] = "20";
    fields[144] = "36";
    let valid = fields.join("^");
    let data = SpellNames::parse(&valid);
    assert_eq!(data.details(73), "Base: 20 mana | 2.5s cast | 100 range");
    fields[9] = "NaN";
    fields[13] = "-1";
    fields[19] = "bad";
    let data = SpellNames::parse(&fields.join("^"));
    assert_eq!(data.details(73), "Base: -- mana | --s cast | -- range");
    assert_eq!(data.label(73), "Synthetic spell");
    fields[9] = "0";
    fields[13] = "0";
    fields[19] = "0";
    assert_eq!(
        SpellNames::parse(&fields.join("^")).details(73),
        "Base: 0 mana | 0.0s cast | 0 range"
    );
    let replaced = SpellNames::parse(&format!("{valid}\n73^Replacement"));
    assert_eq!(replaced.label(73), "Replacement");
    assert!(replaced.icon(73).is_none());
    assert!(replaced.timing(73).is_none());
    assert!(replaced.details(73).contains("-- mana"));
}

#[test]
fn scribe_control_queues_current_scroll_without_consuming_it() {
    use eq_client_core::inventory::{InventoryItem, InventorySlot, InventoryUpdate, ItemPlacement};
    let details = eq_client_core::ItemDetails {
        base_held_model: None,
        equipment: None,
        bonuses: None,
        id: 301,
        name: "Synthetic scroll".into(),
        lore: String::new(),
        weight_tenths: 1,
        slots: 0,
        classes: 1,
        // No race may use it: a scroll skips the race mask (read R49-34
        // a), so it still scribes.
        races: 0,
        flags: Vec::new(),
        stats: Vec::new(),
        price: None,
        icon: None,
    };
    let book = eq_client_core::SpellBook::titanium_profile(&vec![0; 19592]).unwrap();
    let mut online = super::super::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 7, crate::online::testing::player(1));
    crate::online::testing::inventory(
        &mut online,
        InventoryUpdate::Snapshot(vec![InventoryItem {
            activation: eq_client_core::inventory::ItemActivation::default(),
            scroll_spell: Some(73),
            book: None,
            rules: ItemPlacement {
                item_type: 20,
                ..ItemPlacement::default()
            },
            slot: InventorySlot::CURSOR,
            details,
            stack_count: None,
            charges: 1,
            bag_slots: 0,
            augments: Default::default(),
        }]),
    );
    let before = online.world().inventory().clone();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let sender = crate::outbox::Outbox::new(Some(tx));
    let mut fields = [""; 120];
    fields[0] = "73";
    for (level, refusal) in [
        (
            "2",
            super::ScribeRefusal::Level {
                required: 2,
                spell: "Spell 73".into(),
            },
        ),
        (
            "255",
            super::ScribeRefusal::NoClassLevel("Synthetic scroll".into()),
        ),
    ] {
        fields[104] = level;
        let names = super::SpellNames::parse(&fields.join("^"));
        let error = request_scribe(Some(&online), Some(&book), Some(&sender), &names).unwrap_err();
        assert_eq!(error.downcast_ref::<super::ScribeRefusal>(), Some(&refusal));
        assert!(rx.try_recv().is_err());
        assert_eq!(online.world().inventory(), &before);
    }
    fields[104] = "1";
    let names = super::SpellNames::parse(&fields.join("^"));
    request_scribe(Some(&online), Some(&book), Some(&sender), &names).unwrap();
    assert!(
        matches!(rx.try_recv().unwrap(), eq_client_core::ClientCommand::Spellbook(Stamped { stamp: Stamp { session_id: 7, .. }, command: SpellbookCommand::Scribe { slot: 0, spell_id: 73, revision, .. } }) if revision == before.revision())
    );
    assert_eq!(online.world().inventory(), &before);
    crate::online::testing::connect(&mut online, false);
    assert!(request_scribe(Some(&online), Some(&book), Some(&sender), &names).is_err());
    assert!(rx.try_recv().is_err());
}

#[test]
fn the_song_test_reads_the_classs_level_neither_0_nor_255() {
    use eq_client_core::spell_tables::{Binding, Policy};
    const BARD: u32 = 8;
    let mut fields = [""; 120];
    fields[0] = "73";
    // Fields 104 to 119 are the class levels, Warrior first.
    let bard = 104 + usize::try_from(BARD - 1).unwrap();
    for (level, class_spell) in [("10", true), ("1", true), ("255", false), ("0", false)] {
        fields[bard] = level;
        let names = super::SpellNames::parse(&fields.join("^"));
        assert_eq!(
            names.installed_class_spell(73, BARD),
            Some(class_spell),
            "{level}"
        );
    }
    // Another class's spell: the Bard level is 255.
    fields[104] = "1";
    fields[bard] = "255";
    let mut names = super::SpellNames::parse(&fields.join("^"));
    assert_eq!(names.installed_class_spell(73, 1), Some(true));
    assert_eq!(names.installed_class_spell(73, BARD), Some(false));
    // No record, no class, or no installed definitions: no word.
    assert_eq!(names.installed_class_spell(74, BARD), None);
    assert_eq!(names.installed_class_spell(73, 0), None);
    assert_eq!(
        super::SpellNames::default().installed_class_spell(73, BARD),
        None
    );
    names.bind(Binding::new(Policy::Project1999));
    assert_eq!(names.installed_class_spell(73, 1), None);
}

#[test]
fn input_bard_exception_requires_installed_level_and_a_known_clear_flag() {
    let mut fields = vec!["0"; 169];
    fields[0] = "73";
    for level in ["0", "1", "254", "255", ""] {
        fields[111] = level;
        for flag in ["0", "1", ""] {
            fields[168] = flag;
            let names = SpellNames::parse(&fields.join("^"));
            assert_eq!(
                names.installed_bard_cast_exempt(73),
                matches!(level, "1" | "254") && flag == "0",
                "{level}/{flag}"
            );
            assert!(!names.installed_bard_cast_exempt(74));
        }
    }
    fields[111] = "1";
    let missing_flag = SpellNames::parse(&fields[..120].join("^"));
    assert!(!missing_flag.installed_bard_cast_exempt(73));
    assert_eq!(
        missing_flag.installed_class_spell(73, 8),
        Some(true),
        "the pre-existing item/song classifier stays level-only"
    );
}

#[test]
fn selected_spell_follows_confirmed_reordering_but_not_manual_browsing() {
    let mut entries: Vec<_> = (0..16)
        .map(|slot| (slot, u32::try_from(slot + 1).unwrap()))
        .collect();
    let mut selection = BookSelection {
        selected: Some(8),
        ..default()
    };
    assert_eq!(selection.relocated_page(&entries), None);
    // A request alone does not change entries or force a page change.
    assert_eq!(selection.relocated_page(&entries), None);
    entries[7].1 = 9;
    entries[8].1 = 8;
    assert_eq!(selection.relocated_page(&entries), Some(1));
    assert_eq!(selection.relocated_page(&entries), None);
    entries[7].1 = 8;
    entries[8].1 = 9;
    assert_eq!(selection.relocated_page(&entries), Some(0));
    selection.selected = Some(16);
    assert_eq!(selection.relocated_page(&entries), None);
    entries.retain(|(_, id)| *id != 16);
    assert_eq!(selection.relocated_page(&entries), None);
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "Keep the ordered integration scenario and its assertions together"
)]
fn deletion_buttons_require_confirmation_and_keep_queued_state_when_closed() {
    use crate::book_delete::Action;
    let (sender, receiver) = std::sync::mpsc::sync_channel(4);
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 7, crate::online::testing::player(1));
    let mut book = eq_client_core::SpellBook::default();
    book.apply(&eq_client_core::SpellUpdate::Slot {
        slot: 3,
        spell_id: 42,
        mode: 0,
    });
    let mut app = App::new();
    crate::clicks::testing::install(&mut app);
    crate::keys::testing::install(&mut app);
    app.init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<crate::chat::ChatState>()
        .init_resource::<SpellNames>()
        .insert_resource({
            let mut online = online;
            crate::online::testing::book(&mut online, book.clone());
            online
        })
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .init_resource::<crate::hud::HudState>()
        .init_resource::<BookSelection>()
        .insert_resource(BookView::default())
        .insert_resource({
            let mut shown = crate::windows::Shown::default();
            shown.open(crate::windows::WindowId::Spellbook);
            shown
        })
        .add_systems(Startup, |mut commands: Commands| spawn(&mut commands))
        .add_systems(Update, update);
    let window = app
        .world_mut()
        .spawn((
            Window {
                focused: true,
                ..default()
            },
            PrimaryWindow,
        ))
        .id();
    app.update();
    let world = app.world_mut();
    let row = world
        .query::<(Entity, &BookEntry)>()
        .iter(world)
        .find(|(_, entry)| entry.0 == 0)
        .unwrap()
        .0;
    let click = |app: &mut App, entity: Entity| crate::clicks::testing::click(app, entity);
    let buttons: Vec<_> = world
        .query::<(Entity, &Action)>()
        .iter(world)
        .map(|(entity, action)| (entity, *action))
        .collect();
    let button = |action| {
        buttons
            .iter()
            .find(|(_, value)| *value == action)
            .unwrap()
            .0
    };
    click(&mut app, row);
    assert_eq!(
        app.world()
            .get::<Node>(button(Action::Confirm))
            .unwrap()
            .display,
        Display::None
    );
    click(&mut app, button(Action::Confirm));
    assert!(receiver.try_recv().is_err());
    click(&mut app, button(Action::Select));
    assert_eq!(
        app.world()
            .get::<Node>(button(Action::Confirm))
            .unwrap()
            .display,
        Display::Flex
    );
    assert_eq!(
        app.world()
            .get::<Node>(button(Action::Earlier))
            .unwrap()
            .display,
        Display::None
    );
    click(&mut app, button(Action::Cancel));
    assert_eq!(
        app.world()
            .get::<Node>(button(Action::Select))
            .unwrap()
            .display,
        Display::Flex
    );
    click(&mut app, button(Action::Confirm));
    assert!(receiver.try_recv().is_err());
    click(&mut app, button(Action::Select));
    app.world_mut().get_mut::<Window>(window).unwrap().focused = false;
    app.update();
    app.world_mut().get_mut::<Window>(window).unwrap().focused = true;
    click(&mut app, button(Action::Confirm));
    assert!(receiver.try_recv().is_err());
    click(&mut app, button(Action::Select));
    click(&mut app, button(Action::Confirm));
    assert!(matches!(
        receiver.try_recv().unwrap(),
        eq_client_core::ClientCommand::Spellbook(Stamped {
            stamp: Stamp { session_id: 7, .. },
            command: SpellbookCommand::Delete {
                slot: 3,
                spell_id: 42,
                ..
            }
        })
    ));
    app.world_mut()
        .resource_mut::<crate::windows::Shown>()
        .close(crate::windows::WindowId::Spellbook);
    app.update();
    app.world_mut()
        .resource_mut::<crate::windows::Shown>()
        .open(crate::windows::WindowId::Spellbook);
    click(&mut app, button(Action::Select));
    click(&mut app, button(Action::Confirm));
    assert!(receiver.try_recv().is_err());
    assert_eq!(
        app.world()
            .resource::<crate::online::OnlineState>()
            .world()
            .spell_book(),
        Some(&book)
    );
}

#[test]
fn minimized_book_stays_collapsed_while_spell_rows_refresh() {
    let mut app = App::new();
    crate::clicks::testing::install(&mut app);
    crate::keys::testing::install(&mut app);
    app.init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<super::super::windows::DragState>()
        .init_resource::<super::super::chat::ChatState>()
        .init_resource::<super::super::hud::HudState>()
        .insert_resource(crate::online::OnlineState::new(false))
        .init_resource::<SpellNames>()
        .init_resource::<BookSelection>()
        .insert_resource(BookView::default())
        .insert_resource({
            let mut shown = crate::windows::Shown::default();
            shown.open(crate::windows::WindowId::Spellbook);
            shown
        })
        .add_systems(Startup, |mut commands: Commands| spawn(&mut commands))
        .add_systems(Update, (super::super::windows::input, update).chain());
    app.world_mut().spawn((
        Window {
            focused: true,
            ..default()
        },
        PrimaryWindow,
    ));
    app.update();
    let world = app.world_mut();
    let button = world
        .query_filtered::<Entity, With<super::super::windows::Minimize>>()
        .single(world)
        .unwrap();
    let row = world
        .query::<(Entity, &BookEntry)>()
        .iter(world)
        .find(|(_, entry)| entry.0 == 0)
        .unwrap()
        .0;
    let body = world.get::<ChildOf>(row).unwrap().parent();
    crate::clicks::testing::click(&mut app, button);
    let mut book = eq_client_core::SpellBook::default();
    book.apply(&eq_client_core::SpellUpdate::Slot {
        slot: 0,
        spell_id: 42,
        mode: 0,
    });
    crate::online::testing::book(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        book,
    );
    app.update();
    assert_eq!(app.world().get::<Node>(row).unwrap().display, Display::Flex);
    assert_eq!(
        app.world().get::<Node>(body).unwrap().display,
        Display::None
    );
    app.world_mut().entity_mut(button).insert(Interaction::None);
    app.update();
    crate::clicks::testing::click(&mut app, button);
    assert_eq!(
        app.world().get::<Node>(body).unwrap().display,
        Display::Flex
    );
    assert_eq!(app.world().get::<Text>(row).unwrap().0, "1 | Spell 42");
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "Keep the ordered integration scenario and its assertions together"
)]
fn opening_book_shows_server_slots_and_chat_typing_does_not_toggle_it() {
    let mut profile = vec![0; 19592];
    profile[2312..2316].copy_from_slice(&42u32.to_le_bytes());
    let book = eq_client_core::SpellBook::titanium_profile(&profile).unwrap();
    let mut app = App::new();
    crate::clicks::testing::install(&mut app);
    crate::keys::testing::install(&mut app);
    app.init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<BookView>()
        .init_resource::<BookSelection>()
        .init_resource::<super::super::chat::ChatState>()
        .init_resource::<super::super::hud::HudState>()
        .insert_resource({
            let mut online = crate::online::OnlineState::new(false);
            crate::online::testing::book(&mut online, book.clone());
            online
        })
        .insert_resource(SpellNames::parse("42^Example spell"))
        .init_resource::<crate::windows::Shown>()
        .init_resource::<crate::windows::Stack>()
        .init_resource::<crate::escape::Escape>()
        .add_systems(Update, (crate::windows::toggle, update).chain());
    app.world_mut().spawn((
        Window {
            focused: true,
            ..default()
        },
        PrimaryWindow,
    ));
    let frame = app.world_mut().spawn((Node::default(), BookFrame)).id();
    let label = app.world_mut().spawn((Text::new(""), BookText)).id();
    let hint = app.world_mut().spawn((Text::new(""), GemHint)).id();
    let empty = app
        .world_mut()
        .spawn((
            Text::new(""),
            BookEntry(1),
            Interaction::None,
            Node::default(),
            BackgroundColor::default(),
        ))
        .id();
    let text = app
        .world_mut()
        .spawn((
            Text::new(""),
            BookEntry(0),
            Interaction::None,
            Node::default(),
            BackgroundColor::default(),
        ))
        .id();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ControlLeft);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyB);
    app.update();
    assert_eq!(
        app.world().get::<Node>(frame).unwrap().display,
        Display::Flex
    );
    assert!(
        app.world()
            .get::<Text>(text)
            .unwrap()
            .0
            .contains("Example spell")
    );
    assert_eq!(
        app.world().get::<Node>(empty).unwrap().display,
        Display::None
    );
    // Typing in the open chat line leaves the book alone. (A fresh Ctrl+B
    // there would still toggle it: the chat edit passes Ctrl chords on to
    // the key map.)
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    app.update();
    assert_eq!(
        app.world().get::<Node>(frame).unwrap().display,
        Display::Flex
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = false;
    let mut online = super::super::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 7, crate::online::testing::player(1));
    // The admission brings its book along.
    crate::online::testing::book(&mut online, book);
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    app.insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(Some(tx)));
    let gem = app
        .world_mut()
        .spawn((GemChoice(2), Interaction::None, BackgroundColor::default()))
        .id();
    crate::clicks::testing::click(&mut app, gem);
    assert!(
        app.world()
            .get::<Text>(hint)
            .unwrap()
            .0
            .contains("Select a spell first")
    );
    assert!(rx.try_recv().is_err());
    *app.world_mut().get_mut::<Interaction>(gem).unwrap() = Interaction::None;
    crate::online::testing::book_action(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        eq_client_core::BookActionStatus::Rejected("Example rejection".into()),
    );
    crate::clicks::testing::click(&mut app, text);
    assert_eq!(
        app.world().get::<BackgroundColor>(text).unwrap().0,
        crate::theme::BUTTON_ON
    );
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    crate::clicks::testing::click(&mut app, gem);
    assert!(rx.try_recv().is_err());
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = false;
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    app.world_mut().get_mut::<Window>(window).unwrap().focused = false;
    *app.world_mut().get_mut::<Interaction>(gem).unwrap() = Interaction::None;
    app.update();
    crate::clicks::testing::click(&mut app, gem);
    assert!(rx.try_recv().is_err());
    app.world_mut().get_mut::<Window>(window).unwrap().focused = true;
    // Returning focus does not replay a previously held click.
    app.update();
    assert!(rx.try_recv().is_err());
    *app.world_mut().get_mut::<Interaction>(gem).unwrap() = Interaction::None;
    app.update();
    crate::clicks::testing::click(&mut app, gem);
    assert!(matches!(
        rx.try_recv().unwrap(),
        eq_client_core::ClientCommand::Spellbook(Stamped {
            stamp: Stamp { session_id: 7, .. },
            command: SpellbookCommand::Memorize {
                gem: 2,
                spell_id: 42,
                ..
            }
        })
    ));
    // A request sent says nothing until the server answers.
    assert_eq!(app.world().resource::<BookSelection>().message, "");
    // Even an identical rejection is a new reply, and shows.
    app.world_mut()
        .resource_scope(|world, mut online: Mut<crate::online::OnlineState>| {
            crate::online::testing::book_news(
                &mut online,
                world.resource::<crate::outbox::Outbox>(),
                eq_client_core::WorldEvent::BookAction(eq_client_core::BookActionStatus::Rejected(
                    "Example rejection".into(),
                )),
            );
        });
    app.update();
    assert!(
        app.world()
            .get::<Text>(label)
            .unwrap()
            .0
            .contains("Rejected: Example rejection")
    );
    crate::online::testing::book_action(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        eq_client_core::BookActionStatus::Preparing,
    );
    *app.world_mut().get_mut::<Interaction>(gem).unwrap() = Interaction::None;
    app.update();
    crate::clicks::testing::click(&mut app, gem);
    assert!(rx.try_recv().is_err());
    crate::online::testing::book_action(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        eq_client_core::BookActionStatus::Cancelled("Server relocated character".into()),
    );
    *app.world_mut().get_mut::<Interaction>(gem).unwrap() = Interaction::None;
    app.update();
    assert!(
        app.world()
            .get::<Text>(label)
            .unwrap()
            .0
            .contains("Server relocated character")
    );
    crate::clicks::testing::click(&mut app, gem);
    assert!(matches!(
        rx.try_recv().unwrap(),
        eq_client_core::ClientCommand::Spellbook(Stamped {
            stamp: Stamp { session_id: 7, .. },
            command: SpellbookCommand::Memorize {
                gem: 2,
                spell_id: 42,
                ..
            }
        })
    ));
    {
        let mut online = app.world_mut().resource_mut::<crate::online::OnlineState>();
        crate::online::testing::book_action(
            &mut online,
            eq_client_core::BookActionStatus::Confirmed,
        );
        crate::online::testing::spell(
            &mut online,
            eq_client_core::SpellUpdate::Slot {
                slot: 2,
                spell_id: 42,
                mode: 1,
            },
        );
    }
    *app.world_mut().get_mut::<Interaction>(gem).unwrap() = Interaction::None;
    app.update();
    crate::clicks::testing::click(&mut app, gem);
    assert!(rx.try_recv().is_err());
    assert!(
        app.world()
            .get::<Text>(hint)
            .unwrap()
            .0
            .contains("Already memorized here")
    );
}
