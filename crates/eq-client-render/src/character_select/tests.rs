use super::*;
use eq_client_core::{CharacterChoice, ClientCommand};

fn creation_list(
    id: u64,
    characters: Vec<CharacterChoice>,
) -> eq_client_core::world::CharacterList {
    eq_client_core::world::CharacterList {
        connection_id: 3,
        selection_id: id,
        characters,
        creation: Some(eq_client_core::creation::Rules::Titanium),
        deletion: None,
    }
}

#[test]
fn shared_creation_success_selects_the_new_name_in_any_returned_order_without_entering() {
    let old = creation_list(7, vec![listed(0, "Existing", None)]);
    let previous = Selection::from_list(&old, None, None);
    let answer = eq_client_core::world::Creation {
        count: 1,
        name: "Newhero".into(),
        outcome: eq_client_core::creation::CreationOutcome::Created,
    };
    for characters in [
        vec![listed(5, "Newhero", None), listed(0, "Existing", None)],
        vec![listed(0, "Existing", None), listed(5, "NEWhero", None)],
    ] {
        let list = creation_list(8, characters);
        let selection = Selection::from_list(&list, Some(&previous), Some(&answer));
        assert_eq!(selection.chosen(), Some(5));
        assert!(!selection.entering());
        assert_eq!(selection.id(), 8);
    }
}

#[test]
fn creation_refusal_missing_or_ambiguous_name_and_other_connections_keep_default_selection() {
    use eq_client_core::creation::CreationOutcome;
    let old = creation_list(7, vec![listed(0, "Existing", None)]);
    let previous = Selection::from_list(&old, None, None);
    for (outcome, characters, connection) in [
        (
            CreationOutcome::NameRefused,
            vec![listed(0, "Existing", None), listed(5, "Newhero", None)],
            3,
        ),
        (
            CreationOutcome::Created,
            vec![listed(0, "Existing", None)],
            3,
        ),
        (
            CreationOutcome::Created,
            vec![
                listed(0, "Existing", None),
                listed(4, "Newhero", None),
                listed(5, "NEWHERO", None),
            ],
            3,
        ),
        (
            CreationOutcome::Created,
            vec![listed(0, "Existing", None), listed(5, "Newhero", None)],
            4,
        ),
    ] {
        let mut list = creation_list(8, characters);
        list.connection_id = connection;
        let answer = eq_client_core::world::Creation {
            count: 1,
            name: "Newhero".into(),
            outcome,
        };
        let selection = Selection::from_list(&list, Some(&previous), Some(&answer));
        assert_eq!(selection.chosen(), Some(0));
        assert!(!selection.entering());
    }
}

#[test]
fn a_creation_answer_is_not_replayed_on_later_lists_or_initial_connection() {
    let answer = eq_client_core::world::Creation {
        count: 1,
        name: "Newhero".into(),
        outcome: eq_client_core::creation::CreationOutcome::Created,
    };
    let list = creation_list(
        8,
        vec![listed(0, "Existing", None), listed(5, "Newhero", None)],
    );
    let first = Selection::from_list(&list, None, Some(&answer));
    assert_eq!(first.chosen(), Some(0));
    let later = creation_list(9, list.characters);
    let selection = Selection::from_list(&later, Some(&first), Some(&answer));
    assert_eq!(selection.chosen(), Some(0));
    assert!(!selection.entering());
}

#[test]
fn a_list_starts_on_the_character_last_played_unless_one_was_highlighted() {
    let names = || vec![listed(0, "One", None), listed(4, "Two", None)];
    let started = |last: Option<&str>| {
        let mut selection = Selection::new(7, names());
        selection.start_on(last);
        assert!(!selection.unsettled());
        selection.chosen()
    };
    assert_eq!(started(Some("Two")), Some(4));
    assert_eq!(started(Some("Gone")), Some(0));
    assert_eq!(started(None), Some(0));

    // A character just created, and one the server would not let in.
    let answer = eq_client_core::world::Creation {
        count: 1,
        name: "One".into(),
        outcome: eq_client_core::creation::CreationOutcome::Created,
    };
    let previous = Selection::from_list(&creation_list(7, vec![]), None, None);
    let list = creation_list(8, names());
    let mut created = Selection::from_list(&list, Some(&previous), Some(&answer));
    let mut refused = Selection::new(7, names());
    refused.refused_entry(7, 0, None, std::time::Instant::now());
    for selection in [&mut created, &mut refused] {
        selection.start_on(Some("Two"));
        assert_eq!(selection.chosen(), Some(0));
    }
}
use bevy::window::PrimaryWindow;

fn listed(slot: u8, name: &str, zone_id: Option<u32>) -> CharacterChoice {
    CharacterChoice {
        slot,
        name: name.into(),
        level: Some(12),
        zone_id,
        look: Some(eq_client_core::CharacterLook {
            class: 1,
            ..default()
        }),
    }
}

#[test]
fn the_highlighted_characters_zone_is_its_long_name_and_follows_the_highlight() {
    let mut selection = Selection::new(
        7,
        vec![
            listed(0, "Exampleone", Some(4)),
            listed(2, "Exampletwo", Some(9)),
            listed(5, "Examplethree", None),
            listed(6, "Examplefour", Some(65_000)),
            // The zone's number in the low 16 bits, as the program reads it.
            listed(7, "Examplefive", Some((5 << 16) | 4)),
        ],
    );
    assert_eq!(selection.chosen_zone(), Some("The Qeynos Hills"));
    assert!(selection.choose_named("exampletwo"));
    assert_eq!(selection.chosen_zone(), Some("West Freeport"));
    // A list without the zone, and a number the table doesn't know, name
    // none rather than one made up.
    assert!(selection.choose_named("Examplethree"));
    assert_eq!(selection.chosen_zone(), None);
    assert!(selection.choose_named("Examplefour"));
    assert_eq!(selection.chosen_zone(), None);
    assert!(selection.choose_named("Examplefive"));
    assert_eq!(selection.chosen_zone(), Some("The Qeynos Hills"));
    assert_eq!(Selection::new(7, vec![]).chosen_zone(), None);
}

#[test]
fn the_character_line_is_the_installed_string_with_all_four_parts_or_the_zone_alone() {
    // A test table: the line's string takes its four arguments in order.
    let messages =
        crate::hud::messages::Messages::parse("EQST0002\n0\n6681 <%1|%2|%3|%4>\n1502 Classone\n");
    let line = |entry: CharacterChoice, messages: &crate::hud::messages::Messages| {
        character_line(Some(&Selection::new(7, vec![entry])), messages)
    };
    assert_eq!(
        line(listed(0, "Exampleone", Some(4)), &messages).as_deref(),
        Some("<Exampleone|12|Classone|The Qeynos Hills>")
    );
    // Without the level, the class, or the class's string: the zone alone.
    let mut unlevelled = listed(0, "Exampleone", Some(4));
    unlevelled.level = None;
    assert_eq!(
        line(unlevelled, &messages).as_deref(),
        Some("The Qeynos Hills")
    );
    let mut unlooked = listed(0, "Exampleone", Some(4));
    unlooked.look = None;
    assert_eq!(
        line(unlooked, &messages).as_deref(),
        Some("The Qeynos Hills")
    );
    let mut unnamed = listed(0, "Exampleone", Some(4));
    unnamed.look = Some(eq_client_core::CharacterLook {
        class: 2,
        ..default()
    });
    assert_eq!(
        line(unnamed, &messages).as_deref(),
        Some("The Qeynos Hills")
    );
    // Without the line's string: the zone alone.
    let lacking = crate::hud::messages::Messages::parse("EQST0002\n0\n1502 Classone\n");
    assert_eq!(
        line(listed(0, "Exampleone", Some(4)), &lacking).as_deref(),
        Some("The Qeynos Hills")
    );
    // Without the zone: nothing, whatever else is known.
    assert_eq!(line(listed(0, "Exampleone", None), &messages), None);
    assert_eq!(line(listed(0, "Exampleone", Some(65_000)), &messages), None);
    assert_eq!(character_line(None, &messages), None);
}

/// An app drawing character select over this state and front end.
fn screen_app(
    state: OnlineState,
    front: crate::login::FrontEnd,
    outbox: crate::outbox::Outbox,
) -> App {
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    app.insert_resource(state)
        .insert_resource(outbox)
        .insert_resource(front)
        .init_resource::<crate::notices::Lines>()
        .init_resource::<crate::character_create::Editor>()
        .init_resource::<crate::confirm::Asked>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<super::super::navigation::NavigationKeys>()
        .init_resource::<crate::windows::Shown>()
        .init_resource::<crate::skinned::Skinned>()
        .init_resource::<crate::loading::Screen>()
        .init_resource::<crate::select_preview::Preview>()
        .init_resource::<crate::hud::messages::Messages>()
        .init_resource::<crate::options::OptionsState>()
        .init_resource::<crate::ViewerSettings>()
        .add_message::<AppExit>()
        .add_systems(Update, update);
    app.world_mut().spawn((
        Window {
            focused: true,
            ..default()
        },
        PrimaryWindow,
    ));
    app
}

fn deletion_state(connection_id: u64, selection_id: u64) -> OnlineState {
    let mut state = OnlineState::new(true);
    crate::online::testing::news(
        &mut state,
        [eq_client_core::WorldEvent::CharacterSelection {
            connection_id,
            selection_id,
            characters: vec![listed(0, "Disposable", Some(4))],
            creation: Some(eq_client_core::creation::Rules::Titanium),
            deletion: Some(eq_client_core::deletion::Rules::Titanium),
        }],
    );
    let list = state.world().characters().unwrap().clone();
    state.deletion.listed(&list);
    state.selection = Some(
        Selection::new(selection_id, list.characters.clone())
            .with_creation(list.creation)
            .with_deletion(list.scope(), list.deletion),
    );
    state
}

#[test]
fn ordinary_named_confirmation_sends_only_on_yes_and_keeps_back_available() {
    for yes in [false, true] {
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        let state = deletion_state(7, 9);
        let mut app = screen_app(
            state,
            crate::login::testing::past_login(),
            Outbox::new(Some(tx)),
        );
        crate::clicks::testing::install(&mut app);
        app.init_resource::<crate::ViewerSettings>()
            .init_resource::<crate::chat::ChatState>()
            .init_resource::<eq_client_state::asks::Asks>()
            .add_systems(Update, crate::confirm::buttons.before(update));
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Delete);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.update();
        assert!(rx.try_recv().is_err());
        let state = app.world().resource::<OnlineState>();
        let request = state.deletion.prompt().unwrap().clone();
        assert_eq!(request.name(), "Disposable");
        assert_eq!(
            request.scope(),
            eq_client_core::deletion::Scope {
                connection_id: 7,
                selection_id: 9
            }
        );
        assert!(
            app.world_mut()
                .query::<&Action>()
                .iter(app.world())
                .any(|action| matches!(action, Action::Quit))
        );
        let answer = app
            .world_mut()
            .query::<(Entity, &crate::confirm::AnswerButton)>()
            .iter(app.world())
            .find_map(|(entity, answer)| (answer.0 == yes).then_some(entity))
            .unwrap();
        crate::clicks::testing::click(&mut app, answer);
        if yes {
            assert!(
                matches!(rx.try_recv().unwrap(), ClientCommand::DeleteCharacter(sent) if sent == request)
            );
            assert!(app.world().resource::<OnlineState>().deletion.blocked());
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::Enter);
            app.update();
            assert!(rx.try_recv().is_err(), "pending deletion must hold entry");
        } else {
            assert!(rx.try_recv().is_err());
            assert!(!app.world().resource::<OnlineState>().deletion.blocked());
        }
    }
}

#[test]
fn script_uses_the_ordinary_identity_sender_and_stale_confirmation_cannot_send() {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let outbox = Outbox::new(Some(tx));
    let mut state = deletion_state(7, 9);
    assert!(
        state
            .script_character_deletion("disposable", "disposable", &outbox)
            .is_err()
    );
    assert!(
        state
            .script_character_deletion("Disposable", "Other", &outbox)
            .is_err()
    );
    assert!(rx.try_recv().is_err());
    let old = state.prepare_character_deletion().unwrap();
    let new_list = eq_client_core::world::CharacterList {
        connection_id: 8,
        selection_id: 9,
        characters: vec![listed(0, "Disposable", Some(4))],
        creation: None,
        deletion: Some(eq_client_core::deletion::Rules::Titanium),
    };
    state.deletion.listed(&new_list);
    assert!(
        state
            .submit_character_deletion(&old, "Disposable", &outbox)
            .is_err()
    );
    assert!(rx.try_recv().is_err());
    let mut state = deletion_state(8, 9);
    let request = state
        .script_character_deletion("Disposable", "Disposable", &outbox)
        .unwrap();
    assert!(
        matches!(rx.try_recv().unwrap(), ClientCommand::DeleteCharacter(sent) if sent == request)
    );
    assert!(
        state
            .script_character_deletion("Disposable", "Disposable", &outbox)
            .is_err()
    );
    assert!(rx.try_recv().is_err());
}

/// The layers character select's roots are drawn at.
fn root_layers(app: &mut App) -> Vec<i32> {
    app.world_mut()
        .query_filtered::<&GlobalZIndex, With<Root>>()
        .iter(app.world())
        .map(|layer| layer.0)
        .collect()
}

#[test]
fn the_loading_screen_covers_character_select_until_the_server_lists_again() {
    // Camped: the session is past the login and the world has sent no
    // list yet.
    let mut app = screen_app(
        OnlineState::new(true),
        crate::login::testing::past_login(),
        crate::outbox::Outbox::new(None),
    );
    app.update();
    assert_eq!(root_layers(&mut app), [crate::loading::LAYER]);
    assert_eq!(
        app.world_mut().query::<&Action>().iter(app.world()).count(),
        0
    );
    // The server's list replaces the cover.
    app.world_mut().resource_mut::<OnlineState>().selection = Some(Selection::new(
        8,
        vec![CharacterChoice {
            slot: 0,
            name: "Example".into(),
            level: Some(2),
            zone_id: None,
            look: None,
        }],
    ));
    app.update();
    let layers = root_layers(&mut app);
    assert_ne!(layers, [] as [i32; 0]);
    assert!(!layers.contains(&crate::loading::LAYER), "{layers:?}");
    assert_ne!(
        app.world_mut().query::<&Action>().iter(app.world()).count(),
        0
    );
    // A session that ends meanwhile leaves for the login screen, cover and
    // all.
    app.world_mut().resource_mut::<OnlineState>().selection = None;
    app.update();
    assert_eq!(root_layers(&mut app), [crate::loading::LAYER]);
    app.insert_resource(crate::login::FrontEnd::default());
    app.update();
    assert_eq!(root_layers(&mut app), [] as [i32; 0]);
}

#[test]
fn keyboard_selection_queues_the_server_slot_and_disappears_after_admission() {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut state = OnlineState::new(true);
    state.selection = Some(Selection::new(
        7,
        vec![CharacterChoice {
            slot: 3,
            name: "Example".into(),
            level: Some(1),
            zone_id: None,
            look: None,
        }],
    ));
    let mut app = screen_app(
        state,
        crate::login::FrontEnd::default(),
        crate::outbox::Outbox::new(Some(tx)),
    );
    app.update();
    assert!(rx.try_recv().is_err());
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ArrowDown);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Enter);
    app.update();
    assert_eq!(
        rx.try_recv().unwrap(),
        ClientCommand::SelectCharacter {
            selection_id: 7,
            slot: 3,
            player_trade: eq_client_core::exchange::PlayerTrade::Everyone,
        }
    );
    app.update();
    assert!(rx.try_recv().is_err());
    // Entering world, the loading screen covers the list.
    assert_eq!(root_layers(&mut app), [crate::loading::LAYER]);
    crate::online::testing::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        8,
        crate::online::testing::player(1),
    );
    app.update();
    let world = app.world_mut();
    assert_eq!(
        world
            .query_filtered::<Entity, With<Root>>()
            .iter(world)
            .count(),
        0
    );
}

#[test]
fn the_skins_character_buttons_name_their_slots_and_say_the_level_or_why_not() {
    let mut state = OnlineState::new(true);
    state.selection = Some(Selection::new(
        7,
        vec![CharacterChoice {
            slot: 0,
            name: "Example".into(),
            level: Some(5),
            zone_id: None,
            look: None,
        }],
    ));
    let mut app = App::new();
    app.insert_resource(state).add_systems(Update, names);
    let ink = Color::WHITE;
    let button_words = |slot| {
        (
            SlotName {
                slot,
                empty: "Empty slot".into(),
                ink,
            },
            Text::new(""),
            TextColor(ink),
        )
    };
    let (taken, empty) = (
        app.world_mut().spawn(button_words(0)).id(),
        app.world_mut().spawn(button_words(1)).id(),
    );
    let tips = [0, 1].map(|slot| {
        app.world_mut()
            .spawn((Action::Choose(slot), crate::tooltip::Tooltip::default()))
            .id()
    });
    app.update();
    let world = app.world();
    assert_eq!(world.get::<Text>(taken).unwrap().0, "Example");
    assert_eq!(world.get::<TextColor>(taken).unwrap().0, ink);
    assert_eq!(world.get::<Text>(empty).unwrap().0, "Empty slot");
    assert_eq!(world.get::<TextColor>(empty).unwrap().0, theme::INK_DIM);
    assert_eq!(
        world.get::<crate::tooltip::Tooltip>(tips[0]).unwrap().0,
        "Level 5"
    );
    // An empty slot gives the reason it does nothing, once the list came.
    assert_eq!(
        world.get::<crate::tooltip::Tooltip>(tips[1]).unwrap().0,
        "No character available in this slot"
    );
    app.world_mut()
        .resource_mut::<OnlineState>()
        .selection
        .as_mut()
        .unwrap()
        .creation = Some(eq_client_core::creation::Rules::Titanium);
    app.update();
    assert_eq!(app.world().get::<TextColor>(empty).unwrap().0, ink);
    assert_eq!(
        app.world()
            .get::<crate::tooltip::Tooltip>(tips[1])
            .unwrap()
            .0,
        "Create a character"
    );
    app.world_mut().resource_mut::<OnlineState>().selection = None;
    app.update();
    assert_eq!(
        app.world()
            .get::<crate::tooltip::Tooltip>(tips[1])
            .unwrap()
            .0,
        ""
    );
}

#[test]
fn empty_slots_open_creation_in_both_lists_without_a_separate_button() {
    use eq_client_core::creation::Rules;
    for rules in [Rules::Titanium, Rules::EqMac] {
        for skinned in [false, true] {
            let (tx, rx) = std::sync::mpsc::sync_channel(4);
            let mut state = OnlineState::new(true);
            state.selection = Some(
                Selection::new(7, vec![listed(0, "Example", Some(4))]).with_creation(Some(rules)),
            );
            let mut app = screen_app(
                state,
                crate::login::testing::past_login(),
                Outbox::new(Some(tx)),
            );
            crate::clicks::testing::install(&mut app);
            if skinned {
                app.insert_resource(crate::skinned::Skinned::of(&[WindowId::CharacterSelect]));
            }
            app.update();
            let empty = if skinned {
                assert_eq!(
                    app.world_mut().query::<&Action>().iter(app.world()).count(),
                    0,
                    "The installed list must not gain a separate create button"
                );
                app.world_mut()
                    .spawn((Action::Choose(1), Interaction::None))
                    .id()
            } else {
                let mut choices = app.world_mut().query::<(Entity, &Action)>();
                let slots = choices
                    .iter(app.world())
                    .filter(|(_, action)| matches!(action, Action::Choose(_)))
                    .count();
                assert_eq!(slots, rules.slots());
                choices
                    .iter(app.world())
                    .find_map(|(entity, action)| {
                        matches!(action, Action::Choose(1)).then_some(entity)
                    })
                    .unwrap()
            };
            crate::clicks::testing::click(&mut app, empty);
            assert!(
                app.world()
                    .resource::<crate::character_create::Editor>()
                    .active()
            );
            assert!(rx.try_recv().is_err(), "Opening a draft sends no request");
            assert_eq!(
                app.world()
                    .resource::<OnlineState>()
                    .selection
                    .as_ref()
                    .unwrap()
                    .chosen(),
                Some(0)
            );
        }
    }
}

#[test]
fn entry_requires_selection_and_never_duplicates_or_discards_a_full_queue() {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let queue = tx.clone();
    let sender = crate::outbox::Outbox::new(Some(tx));
    let world = eq_client_core::world::ClientWorld::default();
    let mut selection = Selection::new(
        7,
        vec![CharacterChoice {
            slot: 3,
            name: "Example".into(),
            level: Some(1),
            zone_id: Some(22),
            look: None,
        }],
    );
    // The list arrives with its first character highlighted.
    assert_eq!(selection.chosen(), Some(3));
    selection.selected = None;
    selection.enter(&sender, &world, |_| {
        (None, eq_client_core::exchange::PlayerTrade::Everyone)
    });
    assert!(rx.try_recv().is_err());
    selection.selected = Some(3);
    queue
        .try_send(ClientCommand::SelectCharacter {
            selection_id: 6,
            slot: 1,
            player_trade: eq_client_core::exchange::PlayerTrade::Everyone,
        })
        .unwrap();
    selection.enter(&sender, &world, |_| {
        (None, eq_client_core::exchange::PlayerTrade::Everyone)
    });
    assert!(!selection.submitted);
    rx.try_recv().unwrap();
    selection.enter(&sender, &world, |_| {
        (None, eq_client_core::exchange::PlayerTrade::Everyone)
    });
    selection.enter(&sender, &world, |_| {
        (None, eq_client_core::exchange::PlayerTrade::Everyone)
    });
    assert!(selection.submitted);
    assert_eq!(
        rx.try_recv().unwrap(),
        ClientCommand::SelectCharacter {
            selection_id: 7,
            slot: 3,
            player_trade: eq_client_core::exchange::PlayerTrade::Everyone,
        }
    );
    assert!(rx.try_recv().is_err());
}

#[test]
fn entry_gives_the_characters_saved_filters_first() {
    use eq_client_core::filters::{FilterCategory, FilterMode, ServerFilters};
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let sender = crate::outbox::Outbox::new(Some(tx));
    let world = eq_client_core::world::ClientWorld::default();
    let mut selection = Selection::new(
        7,
        vec![CharacterChoice {
            slot: 3,
            name: "Example".into(),
            level: Some(1),
            zone_id: Some(22),
            look: None,
        }],
    );
    let mut saved = ServerFilters::default();
    saved.set(FilterCategory::Auctions, FilterMode::Hide);
    let mut asked = Vec::new();
    let given = selection.enter(&sender, &world, |name| {
        asked.push(name.to_owned());
        (
            Some(saved.clone()),
            eq_client_core::exchange::PlayerTrade::NoOne,
        )
    });
    assert_eq!(asked, ["Example"]);
    assert_eq!(
        given,
        Some(Entered {
            filters: Some(saved.clone())
        })
    );
    assert_eq!(
        rx.try_iter().collect::<Vec<_>>(),
        [
            ClientCommand::ChooseServerFilters {
                selection_id: 7,
                filters: saved
            },
            ClientCommand::SelectCharacter {
                selection_id: 7,
                slot: 3,
                player_trade: eq_client_core::exchange::PlayerTrade::NoOne,
            }
        ]
    );
    // Once entering, nothing more is given.
    assert_eq!(
        selection.enter(&sender, &world, |_| (
            None,
            eq_client_core::exchange::PlayerTrade::Everyone
        )),
        None
    );
}

#[test]
fn a_refused_creation_shows_on_the_list_until_the_next_key() {
    use eq_client_core::{creation::CreationOutcome, world::Notice};
    let mut state = OnlineState::new(true);
    let mut selection = Selection::new(
        7,
        vec![CharacterChoice {
            slot: 3,
            name: "Example".into(),
            level: Some(1),
            zone_id: None,
            look: None,
        }],
    );
    let browse = "Select a character | Up/Down: browse | Enter: connect";
    assert_eq!(guidance(Some(&selection), "Connected"), browse);
    // Other news leaves the line alone.
    selection.hear(
        &Notice::Connection {
            link: eq_client_core::world::Link::Connected,
            dead: false,
        },
        None,
        std::time::Instant::now(),
    );
    assert_eq!(guidance(Some(&selection), "Connected"), browse);
    selection.hear(
        &Notice::CreationRefused {
            name: "Newname".into(),
            outcome: CreationOutcome::NameRefused,
        },
        None,
        std::time::Instant::now(),
    );
    let refused = crate::notices::creation_refusal("Newname", CreationOutcome::NameRefused);
    assert_eq!(guidance(Some(&selection), "Connected"), refused);
    state.selection = Some(selection);
    let (tx, _rx) = std::sync::mpsc::sync_channel(4);
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    app.insert_resource(state)
        .insert_resource(crate::outbox::Outbox::new(Some(tx)))
        .init_resource::<crate::notices::Lines>()
        .init_resource::<crate::character_create::Editor>()
        .init_resource::<crate::confirm::Asked>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<super::super::navigation::NavigationKeys>()
        .init_resource::<crate::windows::Shown>()
        .init_resource::<crate::skinned::Skinned>()
        .init_resource::<crate::login::FrontEnd>()
        .init_resource::<crate::options::OptionsState>()
        .init_resource::<crate::ViewerSettings>()
        .init_resource::<crate::loading::Screen>()
        .init_resource::<crate::select_preview::Preview>()
        .init_resource::<crate::hud::messages::Messages>()
        .add_message::<AppExit>()
        .add_systems(Update, update);
    app.world_mut().spawn((
        Window {
            focused: true,
            ..default()
        },
        PrimaryWindow,
    ));
    app.update();
    let shown = |app: &App| {
        let selection = app.world().resource::<OnlineState>().selection.as_ref();
        guidance(selection, "Connected").to_owned()
    };
    assert_eq!(shown(&app), refused);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ArrowDown);
    app.update();
    assert_eq!(shown(&app), browse);
}

#[test]
fn zone_unavailable_dialog_uses_the_refused_slot_localized_strings_and_native_deadlines() {
    use std::time::{Duration, Instant};
    let now = Instant::now();
    let messages = crate::hud::messages::Messages::parse(
        "EQST0002\n0\n1954 Ordinary\n6113 Hall\n5866 Tutorial\n",
    );
    for (zone, start, after_four) in [
        (None, vec!["Ordinary"], Vec::new()),
        (Some(33), vec!["Ordinary"], Vec::new()),
        (Some(188), vec!["Tutorial", "Ordinary"], vec!["Tutorial"]),
        (
            Some(0x0003_00bd),
            vec!["Tutorial", "Ordinary"],
            vec!["Tutorial"],
        ),
        (Some(345), vec!["Hall"], vec!["Hall"]),
    ] {
        let mut selection = Selection::new(
            7,
            vec![listed(1, "Other", None), listed(4, "Entered", zone)],
        );
        selection.refused_entry(6, 4, Some(&messages), now);
        selection.refused_entry(7, 2, Some(&messages), now);
        assert_eq!(selection.chosen(), Some(1));
        assert_eq!(selection.unavailable.len(), 0);
        selection.refused_entry(7, 4, Some(&messages), now);
        assert_eq!(selection.chosen(), Some(4));
        assert!(!selection.entering());
        let lines = |selection: &Selection| {
            selection
                .unavailable
                .iter()
                .map(|(s, _)| s.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(lines(&selection), start);
        selection.expire_refusal(now + Duration::from_millis(3999));
        assert_eq!(lines(&selection), start);
        selection.expire_refusal(now + Duration::from_secs(4));
        assert_eq!(lines(&selection), after_four);
        selection.expire_refusal(now + Duration::from_secs(6));
        assert_eq!(selection.unavailable.len(), 0);
    }
}
