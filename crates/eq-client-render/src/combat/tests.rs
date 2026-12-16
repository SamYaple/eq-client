use super::*;
use eq_client_core::stamp::Stamp;
use eq_client_core::stamp::Stamped;

fn table() -> Messages {
    Messages::parse(
        "EQST0002\n0 0\n1466 Melee stops.\n12156 whiff\n12157 whiffs\n\
             12158 %1 aim to %2 %3 and %4.\n12159 %1 aims to %2 %3 and %4.\n\
             12160 dealing %1 damage.\n12161 dealing just %1 damage point.\n\
             12162 %1 %2 %3, %4\n12150 %1 duck\n12151 %1 ducks\n12179 cut\n\
             12180 cuts\n12183 strike\n12184 strikes\n12185 Thou\n12187 THEE\n\
             12212 standing 1\n12213 standing 2\n12214 standing 3\n12215 standing 4\n\
             12216 standing 5\n12217 standing 6\n12218 standing 7\n12219 standing 8\n\
             12220 standing 9\n12231 synthetic yellow.\n\
             12239 %1 %2; %3\n434 %1 took %2 damage from a spell.\n",
    )
}

fn hit(source_id: u16, target_id: u16, kind: u8, outcome: DamageOutcome) -> Damage {
    Damage {
        target_id,
        source_id,
        kind,
        spell_id: None,
        outcome,
        push: None,
    }
}

#[test]
fn a_new_zone_session_turns_the_hosts_auto_attack_off_as_the_sessions_is() {
    let mut combat = CombatState::default();
    combat.follow_session(Some(1), true);
    combat.auto_attack = true;
    combat.follow_session(Some(1), true);
    assert!(combat.auto_attack);
    combat.follow_session(Some(2), true);
    assert!(!combat.auto_attack);
    combat.auto_attack = true;
    combat.follow_session(None, true);
    assert!(!combat.auto_attack);
    // Nothing was sent on, so no off is owed.
    assert!(!combat.off_unsent);
}

#[test]
fn a_reset_keeps_only_the_process_lifetime_tick_comparison() {
    assert!(CombatState::default().last_sent.is_none());
    for last_sent in [None, Some(false), Some(true)] {
        let mut combat = CombatState {
            auto_attack: true,
            idle: IdleSwings([1.0, 2.0]),
            session_id: Some(7),
            off_unsent: true,
            off_quiet: true,
            last_sent,
            positioning_intent: 2,
            seen_assists: 9,
            assist_attack: Some((30, std::time::Instant::now())),
        };
        combat.reset();
        assert_eq!(combat.last_sent, last_sent);
        assert_eq!(combat.positioning_intent(), 0);
        assert!(!combat.auto_attack);
        assert_eq!(combat.idle, IdleSwings::default());
        assert!(combat.session_id.is_none());
        assert!(!combat.off_unsent);
        assert!(!combat.off_quiet);
        assert_eq!(combat.seen_assists, 0);
        assert!(combat.assist_attack.is_none());
    }
}

#[test]
fn melee_text_follows_the_titanium_templates() {
    let messages = table();
    let names = |id: u16| {
        if id == 9 {
            "a rat".to_owned()
        } else {
            "someone".into()
        }
    };
    let text = |damage: Damage| {
        damage_text(
            &messages,
            eq_client_core::GameDialect::Titanium,
            7,
            None,
            names,
            &damage,
        )
        .map(|said| said.words.text)
    };
    assert_eq!(
        text(hit(7, 9, 1, DamageOutcome::Hit(5))).unwrap(),
        "Thou cut a rat, dealing 5 damage."
    );
    assert_eq!(
        text(hit(9, 7, 28, DamageOutcome::Hit(1))).unwrap(),
        "A rat strikes THEE, dealing just 1 damage point."
    );
    assert_eq!(
        text(hit(7, 9, 1, DamageOutcome::Miss)).unwrap(),
        "Thou aim to cut a rat and whiff."
    );
    assert_eq!(
        text(hit(9, 7, 28, DamageOutcome::Dodge)).unwrap(),
        "A rat aims to strike THEE and THEE duck."
    );
    assert_eq!(
        text(hit(7, 9, 1, DamageOutcome::Dodge)).unwrap(),
        "Thou aim to cut a rat and a rat ducks."
    );
    assert_eq!(
        text(hit(9, 11, 1, DamageOutcome::Hit(5))).as_deref(),
        Some("A rat cuts someone, dealing 5 damage.")
    );
    assert_eq!(
        text(hit(9, 11, 1, DamageOutcome::Dodge)).as_deref(),
        Some("A rat aims to cut someone and someone ducks.")
    );
    let spell = Damage {
        kind: SPELL_DAMAGE_KIND,
        spell_id: Some(93),
        ..hit(7, 9, 0, DamageOutcome::Hit(8))
    };
    assert_eq!(text(spell), None);
    for generation in [
        eq_client_core::GameDialect::EqMac,
        eq_client_core::GameDialect::Rof2,
    ] {
        assert_eq!(
            damage_text(&messages, generation, 7, None, names, &spell)
                .unwrap()
                .words
                .text,
            "A rat took 8 damage from a spell."
        );
    }
}

#[test]
fn consider_text_combines_standing_and_level_color() {
    let table = table();
    for faction in 1..=9 {
        let text = consideration_text(&table, "a rat", faction, Some(ConColor::Yellow));
        assert_eq!(
            text,
            super::super::chat::Said::official(format!(
                "A rat standing {faction}; synthetic yellow."
            ))
            .typed(15)
        );
    }
    let unknown = consideration_text(&table, "a rat", 77, None);
    assert_eq!(
        unknown,
        super::super::chat::Said::own(
            "A rat — faction standing unknown (code 77) — level assessment unknown."
        )
    );
}

#[test]
fn consider_text_uses_a_native_light_blue_summary() {
    let table = Messages::parse(
        "EQST0002\n0 1\n12239 %1 %2 %3\n12216 synthetic standing\n12232 synthetic light blue.\n",
    );
    assert_eq!(
        consideration_text(&table, "a rat", 5, Some(ConColor::LightBlue)),
        super::super::chat::Said::official("A rat synthetic standing synthetic light blue.")
            .typed(18),
    );
}

/// A player admitted with a creature targeted, the attack bound to the
/// third hotbutton, under this installed client.
fn attacking(
    client: eq_client_assets::ui::InstalledClient,
) -> (App, std::sync::mpsc::Receiver<ClientCommand>) {
    use crate::{hud::hotbar, online::testing};
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut online = crate::online::OnlineState::new(true);
    testing::generation(
        &mut online,
        match client {
            eq_client_assets::ui::InstalledClient::EqMac => eq_client_core::GameDialect::EqMac,
            eq_client_assets::ui::InstalledClient::Rof2 => eq_client_core::GameDialect::Rof2,
            eq_client_assets::ui::InstalledClient::Titanium => {
                eq_client_core::GameDialect::Titanium
            }
        },
    );
    testing::admit(&mut online, 7, testing::player(12));
    let mut creature = testing::pet(30, 12);
    creature.pet_owner = None;
    testing::spawn_entry(&mut online, 30, creature);
    online.select_target(Some(30));
    let mut bindings = hotbar::Bindings::default();
    bindings.0[2] = Some(hotbar::Action::Attack);
    let mut settings = crate::ViewerSettings::default();
    settings.0.installed_client = client;
    app.insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(Some(tx)))
        .insert_resource(bindings)
        .insert_resource(settings)
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<super::super::chat::ChatState>()
        .init_resource::<CombatState>()
        .insert_resource(Messages::parse(
            "EQST0002\n0 0\n12370 On.\n12371 Off.\n12696 Self.\n12697 Nobody.\n",
        ))
        .init_resource::<Time>()
        .add_systems(Update, (input, idle_swings).chain());
    app.world_mut().spawn((
        Window {
            focused: true,
            ..default()
        },
        bevy::window::PrimaryWindow,
    ));
    (app, rx)
}

fn press(app: &mut App) {
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.reset_all();
    keys.press(KeyCode::Digit3);
    app.update();
}

/// Exercise the actual typed/social route or button route, before the
/// combat system consumes the request on its next frame.
fn attack_line(app: &mut App, line: &str, button: bool) -> Result<(), String> {
    let world = app.world_mut();
    let mut online = world
        .remove_resource::<crate::online::OnlineState>()
        .unwrap();
    let mut chat = world.remove_resource::<crate::chat::ChatState>().unwrap();
    let outbox = world.remove_resource::<crate::outbox::Outbox>().unwrap();
    let settings = eq_client_core::qol::Settings::default();
    let result = if button {
        crate::chat::run_game_command(line, &mut online, &outbox, &mut chat, &settings);
        Ok(())
    } else {
        crate::chat::submit_typed_line(line, &mut chat, &mut online, &outbox, &settings)
    };
    world.insert_resource(online);
    world.insert_resource(chat);
    world.insert_resource(outbox);
    world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
    result
}

#[test]
fn explicit_attack_forms_are_idempotent_through_typed_and_button_routes() {
    for button in [false, true] {
        let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
        for (line, expected, intent) in [
            ("/AtTaCk On", Some(true), 1),
            ("/attack on", None, 2),
            ("/attack off", Some(false), 2),
            ("/attack OFF", None, 2),
        ] {
            attack_line(&mut app, line, button).unwrap();
            app.update();
            assert_eq!(sent(&rx), expected);
            assert_eq!(
                app.world().resource::<CombatState>().positioning_intent(),
                intent
            );
        }
        assert_eq!(lines(&app).len(), 2);
        assert!(!app.world().resource::<CombatState>().auto_attack);
        // Existing hotbar input still toggles both ways.
        press(&mut app);
        assert_eq!(sent(&rx), Some(true));
        press(&mut app);
        assert_eq!(sent(&rx), Some(false));
    }
}

#[test]
fn explicit_attack_keeps_order_and_the_original_request_stamp() {
    let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
    let made = std::time::Instant::now();
    app.world_mut()
        .resource_mut::<crate::outbox::Outbox>()
        .set_test_time(made);
    attack_line(&mut app, "/attack on", false).unwrap();
    attack_line(&mut app, "/attack off", false).unwrap();
    app.world_mut()
        .resource_mut::<crate::outbox::Outbox>()
        .set_test_time(made + std::time::Duration::from_secs(1));
    app.update();
    for enabled in [true, false] {
        assert!(
            matches!(rx.try_recv(), Ok(ClientCommand::Combat(Stamped { stamp: Stamp { session_id: 7, created }, command: CombatCommand::AutoAttack { enabled: actual } })) if actual == enabled && created == made)
        );
    }
    assert!(rx.try_recv().is_err());
}

#[test]
fn bare_attack_is_a_toggle_and_malformed_arguments_never_toggle() {
    assert_eq!(attack_request("/attack"), Some(Ok(AttackChoice::Toggle)));
    assert_eq!(attack_request("/attack   "), Some(Ok(AttackChoice::Toggle)));
    assert_eq!(attack_request("/say attack"), None);
    for line in [
        "/attack yes",
        "/attack 1",
        "/attack on off",
        "/attack off now",
    ] {
        let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
        assert!(attack_line(&mut app, line, false).is_err());
        app.update();
        assert_eq!(sent(&rx), None);
        assert!(!app.world().resource::<CombatState>().auto_attack);
    }
}

#[test]
fn bare_attack_shares_key_and_typed_dispatch_without_replay() {
    for button in [false, true] {
        let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
        attack_line(&mut app, "/attack", button).unwrap();
        app.update();
        assert_eq!(sent(&rx), Some(true));
        app.update();
        assert!(rx.try_recv().is_err());
        press(&mut app);
        assert_eq!(sent(&rx), Some(false));
        attack_line(&mut app, "/attack   ", button).unwrap();
        app.update();
        assert_eq!(sent(&rx), Some(true));
    }
}

#[test]
fn queued_attack_toggles_resolve_in_order_with_explicit_choices_and_original_stamps() {
    for (commands, expected) in [
        (vec!["/attack", "/attack"], vec![true, false]),
        (
            vec!["/attack on", "/attack", "/attack off", "/attack"],
            vec![true, false, true],
        ),
        (
            vec!["/attack", "/attack on", "/attack off", "/attack"],
            vec![true, false, true],
        ),
    ] {
        let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
        let made = std::time::Instant::now();
        app.world_mut()
            .resource_mut::<crate::outbox::Outbox>()
            .set_test_time(made);
        for command in commands {
            attack_line(&mut app, command, false).unwrap();
        }
        app.world_mut()
            .resource_mut::<crate::outbox::Outbox>()
            .set_test_time(made + std::time::Duration::from_secs(1));
        app.update();
        for enabled in expected {
            assert!(matches!(rx.try_recv(), Ok(ClientCommand::Combat(Stamped {
                stamp: Stamp { session_id: 7, created },
                command: CombatCommand::AutoAttack { enabled: actual }
            })) if enabled == actual && created == made));
        }
        assert!(rx.try_recv().is_err());
        app.update();
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn bare_attack_refusals_do_not_mutate_or_replay_after_target_or_admission_changes() {
    use crate::online::testing;
    for away in [false, true] {
        let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
        app.world_mut()
            .resource_mut::<crate::online::OnlineState>()
            .select_target(Some(12));
        attack_line(&mut app, "/attack", false).unwrap();
        app.update();
        assert!(rx.try_recv().is_err());
        assert_eq!(newest(&app).0, "Self.");
        assert!(!app.world().resource::<CombatState>().auto_attack);
        app.world_mut()
            .resource_mut::<crate::online::OnlineState>()
            .select_target(Some(30));
        app.update();
        assert!(rx.try_recv().is_err());
        attack_line(&mut app, "/attack", false).unwrap();
        if away {
            testing::admit(
                &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
                8,
                testing::player(12),
            );
        } else {
            app.world_mut()
                .resource_mut::<crate::chat::ChatState>()
                .forget_admission();
        }
        app.update();
        assert!(rx.try_recv().is_err());
        assert!(!app.world().resource::<CombatState>().auto_attack);
    }
    let (mut app, _rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
    let (sender, full) = std::sync::mpsc::sync_channel(0);
    app.insert_resource(crate::outbox::Outbox::new(Some(sender)));
    attack_line(&mut app, "/attack", false).unwrap();
    app.update();
    assert!(full.try_recv().is_err());
    assert!(!app.world().resource::<CombatState>().auto_attack);
    let (sender, healthy) = std::sync::mpsc::sync_channel(4);
    app.insert_resource(crate::outbox::Outbox::new(Some(sender)));
    app.update();
    assert!(healthy.try_recv().is_err());
}

#[test]
fn explicit_attack_uses_the_existing_self_target_guard() {
    let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
    app.world_mut()
        .resource_mut::<crate::online::OnlineState>()
        .select_target(Some(12));
    attack_line(&mut app, "/attack on", false).unwrap();
    app.update();
    assert_eq!(sent(&rx), None);
    assert_eq!(newest(&app).0, "Self.");
    assert!(!app.world().resource::<CombatState>().auto_attack);
}

#[test]
fn explicit_attack_obeys_posture_and_runs_without_keyboard_focus() {
    let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        [eq_client_core::WorldEvent::Posture {
            spawn_id: 12,
            posture: PostureState::Sitting,
        }],
    );
    attack_line(&mut app, "/attack on", false).unwrap();
    app.update();
    assert_eq!(sent(&rx), None);
    assert!(!app.world().resource::<CombatState>().auto_attack);
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        [eq_client_core::WorldEvent::Posture {
            spawn_id: 12,
            posture: PostureState::Standing,
        }],
    );
    let world = app.world_mut();
    let mut windows = world.query::<&mut Window>();
    for mut window in windows.iter_mut(world) {
        window.focused = false;
    }
    attack_line(&mut app, "/attack on", false).unwrap();
    app.update();
    assert_eq!(sent(&rx), Some(true));
}

#[test]
fn explicit_attack_does_not_replay_into_a_new_admission_or_after_forgetting() {
    use crate::online::testing;
    let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
    attack_line(&mut app, "/attack on", false).unwrap();
    testing::admit(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        8,
        testing::player(12),
    );
    app.update();
    assert!(rx.try_recv().is_err());
    assert!(!app.world().resource::<CombatState>().auto_attack);
    attack_line(&mut app, "/attack on", false).unwrap();
    app.world_mut()
        .resource_mut::<crate::chat::ChatState>()
        .forget_admission();
    app.update();
    assert!(rx.try_recv().is_err());
}

#[test]
fn explicit_attack_does_not_change_state_when_the_session_queue_is_full() {
    let (mut app, _rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
    let (tx, full) = std::sync::mpsc::sync_channel(0);
    app.insert_resource(crate::outbox::Outbox::new(Some(tx)));
    attack_line(&mut app, "/attack on", false).unwrap();
    app.update();
    assert!(full.try_recv().is_err());
    assert!(!app.world().resource::<CombatState>().auto_attack);
    assert_eq!(lines(&app), [] as [(String, Option<u32>); 0]);
}

#[test]
fn native_mac_keys_submit_attack_and_consider_through_the_normal_input_system() {
    let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::EqMac);
    app.insert_resource(crate::keys::KeyMap::for_client(
        eq_client_assets::ui::InstalledClient::EqMac,
    ));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyA);
    app.update();
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Combat(Stamped {
            stamp: Stamp { session_id: 7, .. },
            command: CombatCommand::AutoAttack { enabled: true, .. }
        }))
    ));
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::KeyC);
    }
    app.update();
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Combat(Stamped {
            stamp: Stamp { session_id: 7, .. },
            command: CombatCommand::Consider {
                own_id: 12,
                target_id: 30,
                ..
            }
        }))
    ));
    assert!(rx.try_recv().is_err());
}

/// The auto attack the frame sent, if it sent one, and nothing else.
fn sent(rx: &std::sync::mpsc::Receiver<ClientCommand>) -> Option<bool> {
    let enabled = rx.try_recv().ok().map(|command| {
        let ClientCommand::Combat(Stamped {
            stamp: Stamp { session_id: 7, .. },
            command: CombatCommand::AutoAttack { enabled, .. },
        }) = command
        else {
            panic!("the hotbutton sent something else: {command:?}");
        };
        enabled
    });
    assert!(rx.try_recv().is_err());
    enabled
}

fn newest(app: &App) -> (String, Option<u32>) {
    let chat = app.world().resource::<super::super::chat::ChatState>();
    let lines = chat.history.lines(eq_client_core::chat::ChatTab::All);
    let (_, line) = lines.last().expect("a line");
    (line.message.text.clone(), line.message_type)
}

#[test]
fn a_hotbutton_bound_to_melee_attack_turns_auto_attack_on_and_off() {
    let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
    press(&mut app);
    assert_eq!(sent(&rx), Some(true));
    assert!(app.world().resource::<CombatState>().auto_attack);
    press(&mut app);
    assert_eq!(sent(&rx), Some(false));
    assert!(!app.world().resource::<CombatState>().auto_attack);
}

/// Runs the frame `seconds` after the last with no key held.
fn idle(app: &mut App, seconds: f32) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_secs_f32(seconds));
    app.update();
}

fn lines(app: &App) -> Vec<(String, Option<u32>)> {
    let chat = app.world().resource::<super::super::chat::ChatState>();
    chat.history
        .lines(eq_client_core::chat::ChatTab::All)
        .iter()
        .map(|(_, line)| (line.message.text.clone(), line.message_type))
        .collect()
}

#[test]
fn titaniums_auto_attack_stays_on_without_a_target_and_says_so_each_swing() {
    let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
    app.world_mut()
        .resource_mut::<crate::online::OnlineState>()
        .select_target(None);
    press(&mut app);
    assert_eq!(sent(&rx), Some(true));
    assert_eq!(newest(&app), ("On.".into(), Some(13)));
    // Bare-handed, a swing comes due each 3.5 s: a line each time, and
    // auto attack stays on.
    idle(&mut app, 2.0);
    assert_eq!(lines(&app).len(), 1);
    idle(&mut app, 2.0);
    assert_eq!(newest(&app), ("Nobody.".into(), Some(303)));
    idle(&mut app, 3.5);
    assert_eq!(lines(&app).len(), 3);
    assert!(app.world().resource::<CombatState>().auto_attack);
    assert_eq!(sent(&rx), None);
    // A target the server can answer for ends the lines.
    app.world_mut()
        .resource_mut::<crate::online::OnlineState>()
        .select_target(Some(30));
    idle(&mut app, 4.0);
    assert_eq!(lines(&app).len(), 3);
}

#[test]
fn titanium_refuses_to_turn_auto_attack_on_against_the_player_themselves() {
    let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
    app.world_mut()
        .resource_mut::<crate::online::OnlineState>()
        .select_target(Some(12));
    press(&mut app);
    assert_eq!(sent(&rx), None);
    assert!(!app.world().resource::<CombatState>().auto_attack);
    assert_eq!(newest(&app).0, "Self.");
}

/// The server's assist answer names the creature, and the target takes
/// it, as the target system does, with Attack On Assist `on`.
fn assist_answered(app: &mut App, on: bool) {
    let mut options = crate::options::OptionsState::default();
    options.options.attack_on_assist = on;
    app.insert_resource(options);
    let mut online = app.world_mut().resource_mut::<crate::online::OnlineState>();
    online.select_target(None);
    crate::online::testing::news(
        &mut online,
        [eq_client_core::WorldEvent::Assisted(
            eq_client_core::socials::Assisted { target: Some(30) },
        )],
    );
    online.select_target(Some(30));
    idle(app, 0.0);
}

#[test]
fn attack_on_assist_starts_the_attack_when_the_answer_sets_the_target() {
    let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
    assist_answered(&mut app, true);
    assert_eq!(sent(&rx), Some(true));
    assert!(app.world().resource::<CombatState>().auto_attack);
    assert_eq!(newest(&app).0, "On.");
    // One answer starts it once.
    idle(&mut app, 0.1);
    assert_eq!(sent(&rx), None);
}

#[test]
fn without_attack_on_assist_the_answer_only_targets() {
    let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
    assist_answered(&mut app, false);
    assert_eq!(sent(&rx), None);
    assert!(!app.world().resource::<CombatState>().auto_attack);
    // The Mac-era client keeps today's answer with the option on.
    let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::EqMac);
    assist_answered(&mut app, true);
    assert_eq!(sent(&rx), None);
}

#[test]
fn a_weapon_swings_on_its_own_delay() {
    let mut swings = IdleSwings::default();
    // A 2.2 s primary and a 3.0 s secondary.
    let delays = [Some(2.2), Some(3.0)];
    assert_eq!(swings.advance(2.0, delays), 0);
    assert_eq!(swings.advance(0.5, delays), 1);
    assert_eq!(swings.advance(0.5, delays), 1);
    // A long frame says each hand's line once.
    assert_eq!(swings.advance(31.0, delays), 2);
    // A hand with nothing to swing starts again when it has.
    assert_eq!(swings.advance(1.0, [Some(2.2), None]), 0);
    assert!(swings.0[1].abs() < f32::EPSILON);
}

#[test]
fn the_mac_era_key_needs_no_target_but_a_standing_player_and_stops_when_they_sit() {
    use crate::online::testing;
    let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::EqMac);
    let posture = |app: &mut App, posture| {
        testing::news(
            &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
            [eq_client_core::WorldEvent::Posture {
                spawn_id: 12,
                posture,
            }],
        );
    };
    // Without a target, on, in the program's words and colour.
    app.world_mut()
        .resource_mut::<crate::online::OnlineState>()
        .select_target(None);
    press(&mut app);
    assert_eq!(sent(&rx), Some(true));
    assert_eq!(newest(&app).1, Some(13));
    // Sitting stops it by itself.
    posture(&mut app, PostureState::Sitting);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
    assert_eq!(sent(&rx), Some(false));
    assert!(!app.world().resource::<CombatState>().auto_attack);
    assert_eq!(newest(&app).1, Some(13));
    // Sitting, the key refuses and does not stand the player up.
    press(&mut app);
    assert_eq!(sent(&rx), None);
    assert!(!app.world().resource::<CombatState>().auto_attack);
    assert_eq!(
        app.world()
            .resource::<crate::online::OnlineState>()
            .world()
            .posture(12),
        Some(PostureState::Sitting)
    );
}

#[test]
fn titanium_keeps_attacking_through_a_posture_and_the_feign_press_ends_it_quietly() {
    use crate::online::testing;
    let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
    let posture = |app: &mut App, posture| {
        testing::news(
            &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
            [eq_client_core::WorldEvent::Posture {
                spawn_id: 12,
                posture,
            }],
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.update();
    };
    press(&mut app);
    assert_eq!(sent(&rx), Some(true));
    // Sitting, ducking and lying leave it on and send nothing (read
    // R19cd 3); the server decides the swings.
    for stance in [
        PostureState::Sitting,
        PostureState::Ducking,
        PostureState::Lying,
    ] {
        posture(&mut app, stance);
        assert_eq!(sent(&rx), None, "{stance:?}");
        assert!(app.world().resource::<CombatState>().auto_attack);
    }
    // Not standing, the key still turns it off, and refuses to turn it
    // on (line 0x3051).
    posture(&mut app, PostureState::Sitting);
    press(&mut app);
    assert_eq!(sent(&rx), Some(false));
    press(&mut app);
    assert_eq!(sent(&rx), None);
    assert!(!app.world().resource::<CombatState>().auto_attack);
    // The Feign Death press turns it off once, saying nothing.
    posture(&mut app, PostureState::Standing);
    press(&mut app);
    assert_eq!(sent(&rx), Some(true));
    let before = lines(&app).len();
    posture(&mut app, PostureState::Lying);
    app.world_mut().resource_mut::<CombatState>().end_quietly();
    app.update();
    assert_eq!(sent(&rx), Some(false));
    assert_eq!(lines(&app).len(), before, "no line: {:?}", lines(&app));
    // Standing from the feign leaves it off.
    posture(&mut app, PostureState::Standing);
    assert_eq!(sent(&rx), None);
    assert!(!app.world().resource::<CombatState>().auto_attack);
    // Off already, the press sends nothing.
    app.world_mut().resource_mut::<CombatState>().end_quietly();
    app.update();
    assert_eq!(sent(&rx), None);
}

#[test]
fn a_forced_off_that_meets_a_full_queue_goes_again_until_it_leaves() {
    use crate::online::testing;
    // The Mac-era client's posture rule makes the forced off.
    let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::EqMac);
    press(&mut app);
    assert_eq!(sent(&rx), Some(true));
    // A queue to the session with its one place taken.
    let (tx, full) = std::sync::mpsc::sync_channel(1);
    let filler =
        ClientCommand::Combat(Stamp::now(7).on(CombatCommand::AutoAttack { enabled: true }));
    tx.try_send(filler).unwrap();
    app.insert_resource(crate::outbox::Outbox::new(Some(tx)));
    testing::news(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        [eq_client_core::WorldEvent::Posture {
            spawn_id: 12,
            posture: PostureState::Sitting,
        }],
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
    assert!(!app.world().resource::<CombatState>().auto_attack);
    assert!(app.world().resource::<CombatState>().off_unsent);
    // The place frees: the off leaves on the next frame, once.
    assert!(full.try_recv().is_ok());
    app.update();
    assert_eq!(sent(&full), Some(false));
    app.update();
    assert_eq!(sent(&full), None);
    assert!(!app.world().resource::<CombatState>().off_unsent);
}

/// The toggles that left for `session`, in order.
fn toggles(rx: &std::sync::mpsc::Receiver<ClientCommand>, session: u64) -> Vec<bool> {
    rx.try_iter()
        .map(|command| {
            let ClientCommand::Combat(Stamped {
                stamp: Stamp { session_id, .. },
                command: CombatCommand::AutoAttack { enabled, .. },
            }) = command
            else {
                panic!("something else was sent: {command:?}");
            };
            assert_eq!(session_id, session, "sent to the wrong session");
            enabled
        })
        .collect()
}

/// Leaves the zone of session 7, then arrives in session 8: the world
/// is out of play for a frame between.
fn change_zone(app: &mut App) {
    use crate::online::testing;
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    let mut online = app.world_mut().resource_mut::<crate::online::OnlineState>();
    testing::connect(&mut online, false);
    app.update();
    let mut online = app.world_mut().resource_mut::<crate::online::OnlineState>();
    testing::admit(&mut online, 8, testing::player(12));
}

#[test]
fn titanium_sends_the_off_quietly_on_the_first_frame_in_play_after_a_zone_change() {
    // Read R49-32: the zone change turns auto attack off without a send,
    // and the tick sends the off once in play in the new zone.
    let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
    press(&mut app);
    assert_eq!(toggles(&rx, 7), [true]);
    let before = lines(&app).len();
    change_zone(&mut app);
    assert_eq!(toggles(&rx, 7), Vec::<bool>::new(), "nothing while leaving");
    app.update();
    assert_eq!(toggles(&rx, 8), [false]);
    assert_eq!(lines(&app).len(), before, "no line: {:?}", lines(&app));
    assert!(!app.world().resource::<CombatState>().auto_attack);
    // Once only: the next zone change owes nothing.
    app.update();
    assert_eq!(toggles(&rx, 8), Vec::<bool>::new());
}

#[test]
fn a_zone_change_owes_no_off_when_the_last_toggle_sent_was_off() {
    let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
    press(&mut app);
    press(&mut app);
    assert_eq!(toggles(&rx, 7), [true, false]);
    change_zone(&mut app);
    app.update();
    app.update();
    assert_eq!(toggles(&rx, 8), Vec::<bool>::new());
}

#[test]
fn the_mac_era_client_sends_nothing_at_a_zone_change_until_its_tick_is_read() {
    let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::EqMac);
    press(&mut app);
    assert_eq!(toggles(&rx, 7), [true]);
    change_zone(&mut app);
    app.update();
    app.update();
    assert_eq!(toggles(&rx, 8), Vec::<bool>::new());
    assert!(!app.world().resource::<CombatState>().auto_attack);
}

/// Install the production receiver before combat input, including the
/// presentation panels whose admission reset is absent from `change_zone`.
fn receive_updates(app: &mut App) -> std::sync::mpsc::Sender<eq_client_core::WorldUpdate> {
    use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
    let (tx, rx) = std::sync::mpsc::channel();
    app.insert_resource(crate::online::Updates(std::sync::Mutex::new(Some(rx))))
        .init_resource::<crate::hud::HudState>()
        .init_resource::<crate::notices::Lines>()
        .init_resource::<crate::motion::Controls>()
        .init_resource::<crate::trade::TradeState>()
        .init_resource::<crate::items::ItemState>()
        .init_resource::<crate::inventory::InventoryState>()
        .init_resource::<crate::sounds::Sounds>()
        .init_resource::<Assets<Image>>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_systems(Update, crate::online::receive.before(input));
    tx
}

fn arrival(session_id: u64) -> eq_client_core::WorldUpdate {
    eq_client_core::WorldUpdate::Game(eq_client_core::WorldEvent::Entered {
        capabilities: eq_client_core::Capability::ALL.to_vec(),
        choices: Vec::new(),
        session_id,
        zone: "example".into(),
        player: Box::new(crate::online::testing::player(12)),
        far_clip: None,
        spell_landing_flag: None,
        zone_id: 0,
    })
}

#[test]
fn titanium_receive_resets_preserve_the_last_toggle_until_arrival() {
    use eq_client_core::{CampStatus, WorldEvent, WorldUpdate, world::Link};
    // Both orders occur: the receiver may drain admission and Connected
    // together, or render a frame between those updates. Camp and a new
    // session must retain the same process-lifetime comparison value.
    for boundary in [
        WorldUpdate::Connection(Link::Zoning),
        WorldUpdate::Game(WorldEvent::Camp(CampStatus::Camped)),
        WorldUpdate::Connection(Link::Ended),
    ] {
        for split_arrival in [false, true] {
            let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
            let updates = receive_updates(&mut app);
            press(&mut app);
            assert_eq!(toggles(&rx, 7), [true]);
            let before = lines(&app).len();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
            updates.send(boundary.clone()).unwrap();
            app.update();
            assert_eq!(toggles(&rx, 7), Vec::<bool>::new());
            updates.send(arrival(8)).unwrap();
            if split_arrival {
                app.update();
                assert_eq!(toggles(&rx, 8), Vec::<bool>::new());
            }
            updates
                .send(WorldUpdate::Connection(Link::Connected))
                .unwrap();
            app.update();
            assert_eq!(
                toggles(&rx, 8),
                [false],
                "{boundary:?}, split={split_arrival}"
            );
            assert!(!app.world().resource::<CombatState>().auto_attack);
            assert!(lines(&app)[before..].iter().all(|(text, _)| text != "Off."));
            app.update();
            assert_eq!(toggles(&rx, 8), Vec::<bool>::new());
        }
    }
}

#[test]
fn receive_does_not_invent_an_off_for_unread_ticks_or_a_last_sent_off() {
    use eq_client_core::{WorldUpdate, world::Link};
    for client in [
        eq_client_assets::ui::InstalledClient::Titanium,
        eq_client_assets::ui::InstalledClient::EqMac,
        eq_client_assets::ui::InstalledClient::Rof2,
    ] {
        let (mut app, rx) = attacking(client);
        let updates = receive_updates(&mut app);
        press(&mut app);
        if client == eq_client_assets::ui::InstalledClient::Titanium {
            press(&mut app);
            assert_eq!(toggles(&rx, 7), [true, false]);
        } else {
            assert_eq!(toggles(&rx, 7), [true]);
        }
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        for update in [
            WorldUpdate::Connection(Link::Zoning),
            arrival(8),
            WorldUpdate::Connection(Link::Connected),
        ] {
            updates.send(update).unwrap();
        }
        app.update();
        app.update();
        assert_eq!(toggles(&rx, 8), Vec::<bool>::new());
        assert!(!app.world().resource::<CombatState>().auto_attack);
    }
}

#[test]
fn the_off_after_receive_retries_a_full_queue_in_the_new_admission() {
    use eq_client_core::{WorldUpdate, world::Link};
    let (mut app, rx) = attacking(eq_client_assets::ui::InstalledClient::Titanium);
    let updates = receive_updates(&mut app);
    press(&mut app);
    assert_eq!(toggles(&rx, 7), [true]);
    // Fill the four-place queue with old-admission requests. These do
    // not advance CombatState's comparison value and must not make the
    // automatic new-admission off disappear when try_post returns Busy.
    {
        let online = app.world().resource::<crate::online::OnlineState>();
        let outbox = app.world().resource::<crate::outbox::Outbox>();
        for _ in 0..4 {
            outbox
                .try_post(online.world(), |stamp| {
                    ClientCommand::Combat(stamp.on(CombatCommand::AutoAttack { enabled: true }))
                })
                .unwrap();
        }
    }
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    for update in [
        WorldUpdate::Connection(Link::Zoning),
        arrival(8),
        WorldUpdate::Connection(Link::Connected),
    ] {
        updates.send(update).unwrap();
    }
    app.update();
    assert!(app.world().resource::<CombatState>().off_unsent);
    assert_eq!(toggles(&rx, 7), [true; 4]);
    app.update();
    assert_eq!(toggles(&rx, 8), [false]);
    app.update();
    assert_eq!(toggles(&rx, 8), Vec::<bool>::new());
}

mod consider_feedback;
