use super::*;

#[test]
fn titanium_starts_with_its_programs_keys() {
    use eq_client_assets::ui::InstalledClient;
    let map = KeyMap::for_client(InstalledClient::Titanium);
    let keys = |act| map.chords(act);
    assert_eq!(keys(Act::Autorun), [Chord::key(KeyCode::NumLock)]);
    // This client's own movement keys (Adam 12-08): W, A, S and D first
    // with the arrows second; the program's keypad keys are left free and
    // its duck key D moves to Z.
    assert_eq!(
        keys(Act::Forward),
        [Chord::key(KeyCode::KeyW), Chord::key(KeyCode::ArrowUp)]
    );
    assert_eq!(
        keys(Act::Back),
        [Chord::key(KeyCode::KeyS), Chord::key(KeyCode::ArrowDown)]
    );
    assert_eq!(
        keys(Act::TurnLeft),
        [Chord::key(KeyCode::KeyA), Chord::key(KeyCode::ArrowLeft)]
    );
    assert_eq!(
        keys(Act::TurnRight),
        [Chord::key(KeyCode::KeyD), Chord::key(KeyCode::ArrowRight)]
    );
    // Tab is Toggle Target; Target Next is listed without a key.
    assert_eq!(keys(Act::ToggleTarget), [Chord::key(KeyCode::Tab)]);
    assert_eq!(keys(Act::TargetNext), []);
    assert!(
        map.assignments()
            .any(|(listed, _)| listed == Act::TargetNext)
    );
    assert_eq!(keys(Act::Attack), [Chord::key(KeyCode::KeyQ)]);
    assert_eq!(keys(Act::Consider), [Chord::key(KeyCode::KeyC)]);
    assert_eq!(keys(Act::Duck), [Chord::key(KeyCode::KeyZ)]);
    assert_eq!(keys(Act::Use), [Chord::key(KeyCode::KeyU)]);
    assert_eq!(keys(Act::Walk), [Chord::ctrl(KeyCode::KeyR)]);
    assert_eq!(keys(Act::SitStand), [Chord::ctrl(KeyCode::KeyS)]);
    assert_eq!(
        keys(Act::Toggle(WindowId::Spellbook)),
        [Chord::ctrl(KeyCode::KeyB)]
    );
    assert_eq!(keys(Act::Gem(7)), [Chord::alt(KeyCode::Digit8)]);
    assert_eq!(keys(Act::Slot(9)), [Chord::key(KeyCode::Digit0)]);
    assert_eq!(keys(Act::HotbarPage(0)), [Chord::shift(KeyCode::Digit1)]);
    assert_eq!(keys(Act::HotbarPage(9)), [Chord::shift(KeyCode::Digit0)]);
    // Commands 17-19 of the program's table (read R13).
    assert_eq!(
        keys(Act::LookUp),
        [Chord::key(KeyCode::Numpad9), Chord::key(KeyCode::PageUp)]
    );
    assert_eq!(
        keys(Act::LookDown),
        [Chord::key(KeyCode::Numpad3), Chord::key(KeyCode::PageDown)]
    );
    assert_eq!(
        keys(Act::CenterView),
        [Chord::key(KeyCode::Numpad5), Chord::key(KeyCode::Home)]
    );
    for act in UNBOUND {
        assert_eq!(keys(act), [], "{act:?}");
        assert!(map.assignments().any(|(listed, _)| listed == act));
    }
    assert_eq!(keys(Act::Trade), []);
    // This client's own keys stay where the table leaves them free.
    assert_eq!(keys(Act::BindSlot(0)), []);
    assert_eq!(keys(Act::Loot), []);
    // No key does two things.
    let all: Vec<Chord> = map
        .assignments()
        .flat_map(|(_, chords)| chords.iter().copied().flatten())
        .collect();
    for (index, chord) in all.iter().enumerate() {
        assert!(!all[index + 1..].contains(chord), "{chord:?}");
    }
    // EqMac has its own read table, not requested Q/Z starting guesses.
    let mac = KeyMap::for_client(InstalledClient::EqMac);
    for client in [&map, &mac] {
        assert_eq!(
            client.chords(Act::Toggle(WindowId::Map)),
            [Chord::key(KeyCode::Backspace), Chord::key(KeyCode::KeyM)]
        );
    }
    assert_eq!(mac.chords(Act::Attack), [Chord::key(KeyCode::KeyA)]);
    assert_eq!(mac.chords(Act::Autorun), [Chord::key(KeyCode::NumLock)]);
    // The Mac-era table holds the same keys under commands not yet read.
    for act in [Act::LookUp, Act::LookDown, Act::CenterView] {
        assert_eq!(mac.chords(act), [], "{act:?}");
    }
}

#[test]
fn mac_native_command_keys_have_no_movement_or_command_conflicts() {
    let map = KeyMap::for_client(eq_client_assets::ui::InstalledClient::EqMac);
    for (act, key) in [
        (Act::Attack, KeyCode::KeyA),
        (Act::Consider, KeyCode::KeyC),
        (Act::Duck, KeyCode::KeyD),
        (Act::Use, KeyCode::KeyU),
    ] {
        let chord = Chord::key(key);
        assert_eq!(map.chords(act), [chord]);
        let owners: Vec<_> = map
            .assignments()
            .filter_map(|(owner, chords)| chords.contains(&Some(chord)).then_some(owner))
            .collect();
        assert_eq!(owners, [act]);
    }
    assert_eq!(
        map.chords(Act::TurnLeft),
        [Chord::key(KeyCode::Numpad4), Chord::key(KeyCode::ArrowLeft)]
    );
    for act in UNBOUND {
        assert_eq!(map.chords(act), [], "{act:?}");
    }
    assert_eq!(map.chords(Act::Walk), [Chord::ctrl(KeyCode::KeyR)]);
    assert_eq!(
        map.chords(Act::Toggle(WindowId::Spellbook)),
        [Chord::ctrl(KeyCode::KeyB)]
    );
    let chords: Vec<_> = map
        .assignments()
        .flat_map(|(_, chords)| chords.iter().flatten())
        .collect();
    for (index, chord) in chords.iter().enumerate() {
        assert!(!chords[index + 1..].contains(chord), "{chord:?}");
    }
}

#[test]
fn titanium_window_shortcuts_use_the_native_chords_and_fullscreen_keeps_alt_enter() {
    use eq_client_assets::ui::InstalledClient;
    let map = KeyMap::for_client(InstalledClient::Titanium);
    for (id, key) in [
        (WindowId::Player, KeyCode::KeyY),
        (WindowId::Group, KeyCode::KeyP),
        (WindowId::Target, KeyCode::KeyT),
        (WindowId::Spells, KeyCode::KeyS),
        (WindowId::Effects, KeyCode::KeyB),
        (WindowId::Actions, KeyCode::KeyH),
        (WindowId::PetInfo, KeyCode::F1),
        (WindowId::Compass, KeyCode::KeyD),
        (WindowId::Selector, KeyCode::KeyW),
        (WindowId::ShortEffects, KeyCode::KeyE),
        (WindowId::Guild, KeyCode::KeyG),
        (WindowId::BazaarSearch, KeyCode::KeyA),
        (WindowId::Friends, KeyCode::KeyF),
        (WindowId::CombatAbilities, KeyCode::KeyC),
    ] {
        assert_eq!(map.chords(Act::Toggle(id)), [Chord::alt(key)], "{id:?}");
    }
    assert_eq!(
        map.chords(Act::Fullscreen),
        [Chord::alt(KeyCode::Enter), Chord::key(KeyCode::F10),]
    );
}

#[test]
fn compass_binding_uses_the_installed_command_name() {
    let messages = crate::hud::messages::Messages::parse("EQST0002\n0 1\n3144 localized toggle\n");
    assert_eq!(
        Act::Toggle(WindowId::Compass).command_label(Some(&messages)),
        "localized toggle"
    );
}

#[test]
fn unsupported_native_commands_reserve_keys_against_unrelated_defaults() {
    use eq_client_assets::ui::InstalledClient;
    for client in [InstalledClient::Titanium, InstalledClient::EqMac] {
        let map = KeyMap::for_client(client);
        // Titanium's Ctrl+M shows the Actions window's Main tab (133).
        for chord in [
            Chord::shift(KeyCode::PageUp),
            Chord::shift(KeyCode::PageDown),
        ]
        .into_iter()
        .chain((client == InstalledClient::EqMac).then_some(Chord::key(KeyCode::F9)))
        .chain((client == InstalledClient::EqMac).then_some(Chord::ctrl(KeyCode::KeyM)))
        {
            assert!(client.default_keys().unwrap().iter().any(|entry| {
                matches!(entry.command, eq_client_assets::keys::Command::Reserved(_))
                    && table_chord(entry.key) == Some(chord)
            }));
            assert!(
                !map.assignments()
                    .any(|(_, chords)| chords.contains(&Some(chord))),
                "{client:?}: {chord:?}"
            );
        }
        for index in 0..10 {
            assert_eq!(map.chords(Act::BindSlot(index)), []);
            assert_eq!(map.chords(Act::ClearSlot(index)), []);
        }
        assert_eq!(map.chords(Act::FreeCamera), []);
        assert_eq!(map.chords(Act::CameraUp), []);
        assert_eq!(map.chords(Act::CameraDown), []);
    }
    // Titanium's Ctrl+1..8 use the Combat Abilities slots (204-211), and
    // its Ctrl+A/C/O/M show the Actions window's tabs (130-133).
    let titanium = KeyMap::for_client(InstalledClient::Titanium);
    assert_eq!(
        titanium.chords(Act::CombatSlot(0)),
        [Chord::ctrl(KeyCode::Digit1)]
    );
    assert_eq!(
        titanium.chords(Act::ActionsPage(0)),
        [Chord::ctrl(KeyCode::KeyM)]
    );
    assert_eq!(
        titanium.chords(Act::ActionsPage(1)),
        [Chord::ctrl(KeyCode::KeyA)]
    );
    assert_eq!(
        titanium.chords(Act::Chat(crate::key_commands::ChatKey::Tell)),
        [Chord::key(KeyCode::KeyT)]
    );
    assert_eq!(
        titanium.chords(Act::Chat(crate::key_commands::ChatKey::Emote)),
        [Chord::shift(KeyCode::Semicolon)]
    );
    assert_eq!(
        titanium.chords(Act::Chat(crate::key_commands::ChatKey::Channel)),
        [Chord::key(KeyCode::Semicolon)]
    );
}

#[test]
fn offline_fallback_and_test_apps_use_the_same_generation_builder() {
    use eq_client_assets::ui::InstalledClient;
    assert_eq!(
        KeyMap::default().0,
        KeyMap::for_client(InstalledClient::Titanium).0
    );
    for client in [InstalledClient::Titanium, InstalledClient::EqMac] {
        let mut settings = crate::ViewerSettings::default();
        settings.0.installed_client = client;
        let mut app = App::new();
        app.insert_resource(settings);
        crate::init_presentation(&mut app);
        assert_eq!(
            app.world().resource::<KeyMap>().0,
            KeyMap::for_client(client).0
        );
        testing::install(&mut app);
        assert_eq!(
            app.world().resource::<KeyMap>().0,
            KeyMap::for_client(client).0
        );
        let mut app = App::new();
        let mut settings = crate::ViewerSettings::default();
        settings.0.installed_client = client;
        app.insert_resource(settings);
        testing::install(&mut app);
        assert_eq!(
            app.world().resource::<KeyMap>().0,
            KeyMap::for_client(client).0
        );
    }
    let mut app = App::new();
    testing::install(&mut app);
    assert_eq!(app.world().resource::<KeyMap>().0, KeyMap::default().0);
}

#[test]
fn an_unattended_script_drives_a_window_without_the_focus() {
    #[derive(Resource, Default)]
    struct Seen(Option<bool>);
    let mut app = App::new();
    testing::install(&mut app);
    app.init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<Seen>()
        .add_systems(Update, |keys: Keys, mut seen: ResMut<Seen>| {
            seen.0 = Some(keys.window_focused());
        });
    app.world_mut().spawn((
        Window {
            focused: false,
            ..default()
        },
        PrimaryWindow,
    ));
    app.update();
    assert_eq!(app.world().resource::<Seen>().0, Some(false));
    // A script watched over, as on P99, still waits for the focus.
    app.insert_resource(crate::script::Script::new(Vec::new()));
    app.update();
    assert_eq!(app.world().resource::<Seen>().0, Some(false));
    // One on a local server runs unattended, focus or not.
    app.insert_resource(crate::script::Script::new(Vec::new()).local_session(true));
    app.update();
    assert_eq!(app.world().resource::<Seen>().0, Some(true));
}

fn keys(held: &[KeyCode], pressed: KeyCode) -> ButtonInput<KeyCode> {
    let mut keys = ButtonInput::default();
    for key in held {
        keys.press(*key);
    }
    keys.press(pressed);
    keys
}

#[test]
fn a_chord_matches_only_with_exactly_its_modifiers() {
    // Explicit editor assignments can override native reservations.
    let map = testing::map(&[
        (Act::BindSlot(0), Chord::ctrl(KeyCode::Digit1)),
        (Act::ClearSlot(0), Chord::ctrl_shift(KeyCode::Digit1)),
    ]);
    let presses = presses::Presses::default();
    let one = keys(&[], KeyCode::Digit1);
    let alt_one = keys(&[KeyCode::AltLeft], KeyCode::Digit1);
    let ctrl_one = keys(&[KeyCode::ControlRight], KeyCode::Digit1);
    let ctrl_shift_one = keys(&[KeyCode::ControlLeft, KeyCode::ShiftLeft], KeyCode::Digit1);
    assert!(map.just_pressed(&one, Act::Slot(0), &presses));
    assert!(!map.just_pressed(&one, Act::Gem(0), &presses));
    assert!(map.just_pressed(&alt_one, Act::Gem(0), &presses));
    assert!(!map.just_pressed(&alt_one, Act::Slot(0), &presses));
    assert!(map.just_pressed(&ctrl_one, Act::BindSlot(0), &presses));
    assert!(!map.just_pressed(&ctrl_shift_one, Act::BindSlot(0), &presses));
    assert!(map.just_pressed(&ctrl_shift_one, Act::ClearSlot(0), &presses));
    let tab = keys(&[KeyCode::ShiftRight], KeyCode::Tab);
    assert!(!map.just_pressed(&tab, Act::TargetPrevious, &presses));
    assert!(!map.just_pressed(&tab, Act::TargetNext, &presses));
}

#[test]
fn typing_in_map_search_blocks_gameplay_bindings() {
    #[derive(Resource, Default)]
    struct Seen(bool);
    let mut app = crate::testing::app();
    app.init_resource::<Seen>()
        .add_systems(Update, |keys: Keys, mut seen: ResMut<Seen>| {
            seen.0 = keys.pressed(Act::Attack);
        });
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyQ);
    app.world_mut()
        .resource_mut::<Typing>()
        .set(Holder::MapSearch, true);
    app.update();
    assert!(!app.world().resource::<Seen>().0);
    app.world_mut()
        .resource_mut::<Typing>()
        .set(Holder::MapSearch, false);
    app.update();
    assert!(app.world().resource::<Seen>().0);
}

#[test]
fn movement_keys_move_whatever_is_held_with_them() {
    let map = KeyMap::default();
    let walking = keys(&[KeyCode::ShiftLeft], KeyCode::ArrowUp);
    assert!(map.held(&walking, Act::Forward));
}

#[test]
fn hints_name_each_actions_key() {
    let map = KeyMap::default();
    assert_eq!(map.label(Act::Gem(0)), "Alt+1");
    assert_eq!(map.label(Act::ClearSlot(9)), "");
    assert_eq!(
        map.help(&[(Act::Consider, "consider"), (Act::Attack, "attack")]),
        "C: consider | Q: attack"
    );
    assert_eq!(
        map.named(Act::Toggle(WindowId::Spellbook), "Spellbook"),
        "Spellbook [Ctrl+B]"
    );
    assert_eq!(map.label(Act::Forward), "W");
    assert_eq!(key_name(KeyCode::F1), "F1");
}

#[test]
fn every_action_the_client_takes_has_a_key() {
    let map = KeyMap::default();
    for act in [
        Act::Toggle(WindowId::Inventory),
        Act::Toggle(WindowId::Spellbook),
        Act::TargetSelf,
        Act::Consider,
        Act::Use,
        Act::Gem(7),
        Act::Slot(9),
        Act::Jump,
        Act::Walk,
    ] {
        assert!(!map.chords(act).is_empty(), "{act:?}");
    }
}

#[test]
fn key_help_stays_within_the_default_fonts_ascii() {
    let map = KeyMap::default();
    for act in map.0.keys() {
        let help = map.help(&[(*act, "do it")]);
        assert!(help.is_ascii(), "{help}");
        assert!(map.named(*act, "it").is_ascii());
    }
}

#[test]
fn the_open_chat_line_passes_alt_ctrl_and_f_key_chords_on_but_keeps_what_it_types() {
    use super::passes_while_typing as passes;
    // Alt chords pass, even with the character Windows reports for them;
    // Ctrl and Alt together are Alt Gr, which types when it makes a
    // character.
    assert!(passes(KeyCode::KeyK, false, true, false));
    assert!(passes(KeyCode::KeyK, false, true, true));
    assert!(!passes(KeyCode::KeyQ, true, true, true));
    assert!(passes(KeyCode::KeyQ, true, true, false));
    assert!(passes(KeyCode::KeyB, true, false, false));
    assert!(!passes(KeyCode::Home, true, false, false));
    assert!(!passes(KeyCode::KeyV, true, false, false));
    assert!(passes(KeyCode::F1, false, false, false));
    assert!(!passes(KeyCode::KeyI, false, false, true));
    assert!(!passes(KeyCode::Enter, false, false, false));
    assert!(super::held_back_while_typing(Act::ToggleTarget));
    assert!(!super::held_back_while_typing(Act::Toggle(
        crate::windows::WindowId::MusicPlayer
    )));
}

#[test]
fn a_safe_lock_holds_only_the_keys_that_need_the_player_able_to_act() {
    #[derive(Resource, Default)]
    struct Seen(Vec<bool>);
    let mut app = App::new();
    testing::install(&mut app);
    app.init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<Seen>()
        .add_systems(Update, |keys: Keys, mut seen: ResMut<Seen>| {
            seen.0 = vec![keys.pressed(Act::ToggleTarget), keys.pressed(Act::Forward)];
        });
    app.world_mut().spawn((
        Window {
            focused: true,
            ..default()
        },
        PrimaryWindow,
    ));
    let press = |app: &mut App| {
        let mut input = ButtonInput::<KeyCode>::default();
        input.press(KeyCode::Tab);
        input.press(KeyCode::KeyW);
        app.insert_resource(input);
        app.update();
        std::mem::take(&mut app.world_mut().resource_mut::<Seen>().0)
    };
    assert_eq!(press(&mut app), [true, true]);
    app.insert_resource(crate::safe_lock::SafeLocked(true));
    assert_eq!(press(&mut app), [false, true]);
    assert!(super::needs_to_act(Act::CombatSlot(3)));
    assert!(super::needs_to_act(Act::Line(
        crate::key_lines::KeyLine::Camp
    )));
    assert!(!super::needs_to_act(Act::Line(
        crate::key_lines::KeyLine::StopCast
    )));
}

/// Every box, with its place in the set. The match has no wildcard, so a
/// new [`Holder`] cannot be left out of these tests.
const HOLDERS: [Holder; 20] = [
    Holder::Quantity,
    Holder::Login,
    Holder::MapSearch,
    Holder::ColorHex,
    Holder::Report,
    Holder::Social,
    Holder::MapLabel,
    Holder::Alarm,
    Holder::Notes,
    Holder::FileName,
    Holder::Contacts,
    Holder::Bazaar,
    Holder::SpellSearch,
    Holder::SpellSetName,
    Holder::GuildNote,
    Holder::Rebinding,
    Holder::Script,
    Holder::Inspect,
    Holder::Raid,
    Holder::CharacterCreate,
];

const fn place(field: Holder) -> usize {
    match field {
        Holder::Quantity => 0,
        Holder::Login => 1,
        Holder::MapSearch => 2,
        Holder::ColorHex => 3,
        Holder::Report => 4,
        Holder::Social => 5,
        Holder::MapLabel => 6,
        Holder::Alarm => 7,
        Holder::Notes => 8,
        Holder::FileName => 9,
        Holder::Contacts => 10,
        Holder::Bazaar => 11,
        Holder::SpellSearch => 12,
        Holder::SpellSetName => 13,
        Holder::GuildNote => 14,
        Holder::Rebinding => 15,
        Holder::Script => 16,
        Holder::Inspect => 17,
        Holder::Raid => 18,
        Holder::CharacterCreate => 19,
    }
}

fn holding(field: Holder) -> Typing {
    let mut typing = Typing::default();
    typing.set(field, true);
    typing
}

#[test]
fn every_box_takes_the_keyboard_from_the_game_and_from_the_chat_line_alone() {
    assert!(Typing::default().gameplay_available());
    assert!(Typing::composing().only_chat_line());
    assert!(!Typing::composing().gameplay_available());
    for (index, field) in HOLDERS.into_iter().enumerate() {
        assert_eq!(place(field), index);
        assert_eq!(Holders::of(&[field]), Holders(1 << index), "{field:?}");
        let mut typing = holding(field);
        assert!(typing.has(field) && typing.any(Holders::ALL), "{field:?}");
        assert!(!typing.gameplay_available(), "{field:?}");
        typing.composing = true;
        assert!(!typing.only_chat_line(), "{field:?}");
        // Setting one box says nothing about another.
        for other in HOLDERS.into_iter().filter(|other| *other != field) {
            assert!(!typing.has(other), "{field:?} set {other:?}");
        }
        typing.set(field, false);
        assert!(typing.only_chat_line(), "{field:?}");
    }
    assert_eq!(Holders::of(&HOLDERS), Holders::ALL);
}

#[test]
fn the_chat_drops_the_keys_of_the_same_ten_boxes() {
    let kept: Vec<_> = HOLDERS
        .into_iter()
        .filter(|field| holding(*field).any(Holders::KEEP_KEYS_FROM_CHAT))
        .collect();
    assert_eq!(
        kept,
        [
            Holder::Quantity,
            Holder::MapSearch,
            Holder::ColorHex,
            Holder::Report,
            Holder::Social,
            Holder::MapLabel,
            Holder::Alarm,
            Holder::Notes,
            Holder::Contacts,
            Holder::Bazaar,
        ]
    );
}

#[test]
fn the_chat_status_reports_the_same_boxes_as_other_text_input() {
    let left_out: Vec<_> = HOLDERS
        .into_iter()
        .filter(|field| !holding(*field).any(Holders::REPORTED_AS_OTHER_INPUT))
        .collect();
    assert_eq!(
        left_out,
        [Holder::FileName, Holder::Bazaar, Holder::GuildNote]
    );
}

#[test]
fn an_early_escape_outlives_the_routings_reset_once_and_a_late_one_does_not() {
    let mut typing = Typing::default();
    // Taken after the routing: seen for the rest of this frame, gone at
    // the next frame's routing.
    typing.route_escape(false);
    assert!(!typing.escape_taken());
    typing.take_escape();
    assert!(typing.escape_taken());
    typing.route_escape(false);
    assert!(!typing.escape_taken());

    // Taken before the routing: the routing keeps it, once.
    typing.take_escape_early();
    assert!(typing.escape_taken() && typing.escape_waits());
    typing.route_escape(false);
    assert!(typing.escape_taken() && !typing.escape_waits());
    typing.route_escape(false);
    assert!(!typing.escape_taken());

    // An early claim its box retires before the routing saw it is dropped.
    typing.take_escape_early();
    typing.retire_early_escape();
    typing.route_escape(false);
    assert!(!typing.escape_taken());

    // A tab drag that Escape ended uses the frame's Escape too.
    typing.route_escape(true);
    assert!(typing.escape_taken());
    typing.take_escape_if(false);
    assert!(typing.escape_taken());
    typing.release_escape();
    typing.take_escape_if(false);
    assert!(!typing.escape_taken());
    typing.take_escape_if(true);
    assert!(typing.escape_taken());
}
