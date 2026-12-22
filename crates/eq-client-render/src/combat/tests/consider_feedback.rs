//! Argument-free Consider and native pet-silence controls through normal routes.
use super::*;
use crate::{
    chat::ChatState,
    online::{OnlineState, testing},
};
use eq_client_assets::ui::InstalledClient;
use eq_client_core::{
    WorldEvent,
    pets::{PetAnswer, PetCommand, PetIdentity, PetRequest},
    stamp::Admitted,
    targets::TargetCommand,
};

fn setup() -> (App, std::sync::mpsc::Receiver<ClientCommand>) {
    let (mut app, rx) = attacking(InstalledClient::Titanium);
    app.insert_resource(Messages::parse(
        "EQST0002\n0 0\n12240 synthetic key prompt\n13063 synthetic slash prompt\n\
         13091 synthetic no-pet prompt\n13104 synthetic pet selected\n",
    ));
    app.add_systems(Update, crate::pet::say_pet_target.after(input));
    (app, rx)
}

#[test]
fn consider_feedback_typed_and_button_routes_keep_the_target_and_request_stamp() {
    for (line, button) in [("/consider", false), ("/Co", false), ("/consider", true)] {
        let (mut app, rx) = setup();
        attack_line(&mut app, line, button).unwrap();
        let asked = app.world().resource::<ChatState>().consider_asked[0].0;
        // A command already submitted by text/UI does not need native key focus.
        app.world_mut()
            .resource_mut::<crate::keys::Typing>()
            .composing = true;
        app.update();
        assert!(matches!(rx.try_recv(), Ok(ClientCommand::Combat(Stamped {
            stamp,
            command: CombatCommand::Consider { own_id: 12, target_id: 30 },
        })) if stamp == asked));
        assert!(rx.try_recv().is_err());
        assert_eq!(lines(&app), [] as [(String, Option<u32>); 0]);
        assert_eq!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .target()
                .selected,
            Some(30)
        );
        assert!(!attack(&app).on());
        app.update();
        assert!(
            rx.try_recv().is_err(),
            "the submitted command is consumed once"
        );
    }
}

#[test]
fn consider_feedback_empty_target_uses_the_installed_slash_prompt_per_request() {
    for button in [false, true] {
        let (mut app, rx) = setup();
        app.world_mut()
            .resource_mut::<OnlineState>()
            .select_target(None);
        for _ in 0..2 {
            attack_line(&mut app, "/consider", button).unwrap();
            app.update();
        }
        assert!(rx.try_recv().is_err());
        assert_eq!(
            lines(&app),
            vec![("synthetic slash prompt".into(), None); 2]
        );
    }
}

#[test]
fn consider_feedback_native_key_keeps_target_requests_and_uses_the_titanium_command_prompt() {
    for selected in [None, Some(30)] {
        let (mut app, rx) = setup();
        app.world_mut()
            .resource_mut::<OnlineState>()
            .select_target(selected);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyC);
        app.update();
        if selected.is_some() {
            assert!(matches!(
                rx.try_recv(),
                Ok(ClientCommand::Combat(Stamped {
                    command: CombatCommand::Consider {
                        own_id: 12,
                        target_id: 30
                    },
                    ..
                }))
            ));
            assert_eq!(lines(&app), [] as [(String, Option<u32>); 0]);
        } else {
            assert_eq!(lines(&app), [("synthetic slash prompt".into(), None)]);
        }
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn consider_feedback_three_fresh_default_key_presses_print_even_inside_the_repeat_window() {
    use crate::real_clock::TestNow;
    use eq_client_core::qol::Fix;
    use std::time::{Duration, Instant};
    let (mut app, rx) = setup();
    app.init_resource::<crate::options::OptionsState>()
        .add_systems(Update, crate::chat::follow_options.before(input));
    // This is the normal default, not a test opt-out or --force-qol setting.
    assert!(
        app.world()
            .resource::<crate::options::OptionsState>()
            .options
            .qol
            .on(Fix::QuietRepeats)
    );
    app.world_mut()
        .resource_mut::<OnlineState>()
        .select_target(None);
    let start = Instant::now();
    for (index, seconds) in [0, 2, 4].into_iter().enumerate() {
        // No wall-clock sleep: fresh responses must also survive presses
        // that arrive closer together than the incident's two-second gaps.
        app.insert_resource(TestNow(start + Duration::from_secs(seconds)));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyC);
        app.update();
        assert_eq!(lines(&app).len(), index + 1);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        // Extra held-key frames do not create fresh Consider requests.
        app.update();
        app.update();
        assert_eq!(lines(&app).len(), index + 1);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::KeyC);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
    }
    assert_eq!(
        lines(&app),
        vec![("synthetic slash prompt".into(), None); 3]
    );
    assert!(
        rx.try_recv().is_err(),
        "a missing target never requests an assessment"
    );
}

#[test]
fn consider_feedback_titanium_key_and_typed_command_share_the_installed_prompt() {
    let (mut app, rx) = setup();
    app.world_mut()
        .resource_mut::<OnlineState>()
        .select_target(None);
    for button in [false, true] {
        attack_line(&mut app, "/consider", button).unwrap();
        app.update();
    }
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyC);
    app.update();
    assert_eq!(
        lines(&app),
        vec![("synthetic slash prompt".into(), None); 3]
    );
    assert!(rx.try_recv().is_err());
}

#[test]
fn consider_feedback_other_dialects_keep_their_key_prompt_and_repeat_policy() {
    for client in [InstalledClient::EqMac, InstalledClient::Rof2] {
        let (mut app, rx) = attacking(client);
        // Exercise an assigned key, without inventing unread RoF2 defaults.
        crate::keys::testing::bind(
            &mut app,
            crate::keys::Act::Consider,
            crate::keys::Chord::key(KeyCode::KeyC),
        );
        app.insert_resource(Messages::parse(
            "EQST0002\n0 0\n12240 synthetic old prompt\n13063 synthetic Titanium prompt\n",
        ));
        app.init_resource::<crate::options::OptionsState>()
            .add_systems(Update, crate::chat::follow_options.before(input));
        app.world_mut()
            .resource_mut::<OnlineState>()
            .select_target(None);
        for _ in 0..3 {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::KeyC);
            app.update();
        }
        assert_eq!(lines(&app), [("synthetic old prompt".into(), None)]);
        assert!(rx.try_recv().is_err());
    }
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with Titanium's installed string table"]
fn consider_feedback_installed_key_and_typed_prompts_use_the_native_command_string() {
    let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    let messages = Messages::load(Some(&directory), InstalledClient::Titanium);
    let expected = messages.argument_free(13063).unwrap().to_owned();
    assert_ne!(messages.argument_free(12240), Some(expected.as_str()));
    let (mut app, rx) = setup();
    app.insert_resource(messages);
    app.world_mut()
        .resource_mut::<OnlineState>()
        .select_target(None);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyC);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    attack_line(&mut app, "/consider", false).unwrap();
    app.update();
    assert_eq!(lines(&app), vec![(expected, None); 2]);
    assert!(rx.try_recv().is_err());
}

#[test]
fn consider_feedback_captures_the_selected_target_and_expires_with_its_admission() {
    let (mut app, rx) = setup();
    attack_line(&mut app, "/consider", false).unwrap();
    app.world_mut()
        .resource_mut::<OnlineState>()
        .select_target(None);
    app.update();
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Combat(Stamped {
            command: CombatCommand::Consider { target_id: 30, .. },
            ..
        }))
    ));
    assert_eq!(lines(&app), [] as [(String, Option<u32>); 0]);
    attack_line(&mut app, "/consider", false).unwrap();
    testing::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        8,
        testing::player(12),
    );
    app.update();
    assert!(rx.try_recv().is_err());
    assert_eq!(lines(&app), [] as [(String, Option<u32>); 0]);
    attack_line(&mut app, "/consider", false).unwrap();
    app.world_mut()
        .resource_mut::<ChatState>()
        .forget_admission();
    assert_eq!(
        app.world().resource::<ChatState>().consider_asked,
        [] as [(crate::outbox::Stamp, Option<u16>); 0]
    );
    app.update();
    assert!(rx.try_recv().is_err());
}

#[test]
fn pet_feedback_empty_unknown_and_no_pet_orders_preserve_native_silence() {
    for button in [false, true] {
        let (mut app, rx) = setup();
        assert!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .pet_intent()
                .is_none()
        );
        for line in ["/pet", "/pet dance"] {
            attack_line(&mut app, line, button).unwrap();
            app.update();
            assert!(rx.try_recv().is_err());
            assert_eq!(lines(&app), [] as [(String, Option<u32>); 0]);
        }
        attack_line(&mut app, "/pet back off", button).unwrap();
        app.update();
        assert!(matches!(
            rx.try_recv(),
            Ok(ClientCommand::Pet(Stamped {
                command: PetRequest::Order {
                    command: PetCommand::BackOff,
                    pet: None,
                    ..
                },
                ..
            }))
        ));
        assert!(rx.try_recv().is_err());
        assert_eq!(lines(&app), [] as [(String, Option<u32>); 0]);
    }
}

#[test]
fn pet_feedback_target_keeps_local_feedback_and_ordinary_selection_with_and_without_a_pet() {
    for button in [false, true] {
        let (mut app, rx) = setup();
        attack_line(&mut app, "/pet target", button).unwrap();
        app.update();
        assert_eq!(lines(&app), [("synthetic no-pet prompt".into(), None)]);
        assert!(rx.try_recv().is_err());
        let pet = PetIdentity {
            spawn_id: 8,
            revision: 2,
        };
        {
            let mut online = app.world_mut().resource_mut::<OnlineState>();
            testing::spawn_entry(&mut online, 8, testing::pet(8, 12));
            testing::news(
                &mut online,
                [WorldEvent::PetAnswer(Admitted {
                    session_id: 7,
                    event: PetAnswer::Own { pet: Some(pet) },
                })],
            );
        }
        attack_line(&mut app, "/pet target", button).unwrap();
        app.update();
        assert!(matches!(rx.try_recv(), Ok(ClientCommand::Target(Stamped {
            command: TargetCommand::Select { spawn_id: Some(8), expected_pet: Some(expected), .. }, ..
        })) if expected == pet));
        assert!(rx.try_recv().is_err());
        assert_eq!(
            lines(&app),
            [
                ("synthetic no-pet prompt".into(), None),
                ("synthetic pet selected".into(), None)
            ]
        );
        assert_eq!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .target()
                .selected,
            Some(8)
        );
    }
}

#[test]
fn consider_feedback_other_dialects_keep_their_existing_command_route() {
    for generation in [
        eq_client_core::GameDialect::EqMac,
        eq_client_core::GameDialect::Rof2,
    ] {
        let (mut app, rx) = setup();
        testing::generation(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            generation,
        );
        assert!(attack_line(&mut app, "/consider", false).is_err());
        assert_eq!(
            app.world().resource::<ChatState>().consider_asked,
            [] as [(crate::outbox::Stamp, Option<u16>); 0]
        );
        app.update();
        assert!(rx.try_recv().is_err());
    }
}
