use super::*;
use crate::online::testing;
use eq_client_core::{
    Capability, WorldEvent,
    rules::{SpellScribeSelector, WorldRules},
};

fn online(selector: Option<u32>, profile_type: Option<u32>) -> OnlineState {
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.titanium_profile_type = profile_type;
    testing::news(
        &mut online,
        [
            WorldEvent::Rules(WorldRules {
                spell_scribe_selector: selector.map(SpellScribeSelector),
                ..WorldRules::default()
            }),
            WorldEvent::Entered {
                capabilities: vec![Capability::SpellScribeUtility],
                choices: Vec::new(),
                session_id: 5,
                zone: "qeytoqrg".into(),
                player: Box::new(player),
                far_clip: None,
                server: eq_client_core::server_rules::Server::EqEmu,
                zone_id: 0,
            },
        ],
    );
    testing::connect(&mut online, true);
    online
}

#[test]
fn spellscribe_typed_and_script_facade_share_guarded_routing_and_ignore_arguments() {
    for scripted in [false, true] {
        for (selector, profile_type, silent) in [
            (Some(0), Some(0), true),
            (Some(1), Some(2), true),
            (Some(1), Some(0), false),
            (None, Some(0), false),
            (Some(1), None, false),
        ] {
            let mut online = online(selector, profile_type);
            let (queue, received) = std::sync::mpsc::sync_channel(4);
            let outbox = crate::outbox::Outbox::new(Some(queue));
            let outbox = if scripted {
                outbox.for_script(Some(5))
            } else {
                outbox
            };
            let mut chat = ChatState::default();
            let mut asks = eq_client_state::asks::Asks::default();
            for line in ["/spellscribe", "/SPELLSCRIBE Other 12 9"] {
                let result = crate::chat::commands::testing::typed(
                    line,
                    (&mut chat, &mut asks),
                    &mut online,
                    &outbox,
                    &Settings::default(),
                );
                if selector.is_none() || profile_type.is_none() {
                    assert!(result.is_err());
                    assert!(received.try_recv().is_err());
                    continue;
                }
                result.unwrap();
                if silent {
                    assert!(received.try_recv().is_err());
                } else {
                    let ClientCommand::Social(Stamped { stamp, command }) =
                        received.try_recv().unwrap()
                    else {
                        panic!("expected the guarded utility command");
                    };
                    assert_eq!(stamp.session_id, 5);
                    assert_eq!(command, SocialCommand::SpellScribe);
                }
                assert!(received.try_recv().is_err());
            }
        }
    }
}

#[test]
fn spellscribe_client_stops_after_own_transition_and_resumes_only_from_a_new_snapshot() {
    let mut online = online(Some(1), Some(0));
    let (queue, received) = std::sync::mpsc::sync_channel(4);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    let mut chat = ChatState::default();
    let typed = |online: &mut OnlineState, chat: &mut ChatState| {
        crate::chat::commands::testing::typed(
            "/spellscribe",
            (chat, &mut Asks::default()),
            online,
            &outbox,
            &Settings::default(),
        )
    };
    typed(&mut online, &mut chat).unwrap();
    assert!(received.try_recv().is_ok());
    testing::news(
        &mut online,
        [WorldEvent::ProfileTypeInvalidated(
            eq_client_core::stamp::Admitted {
                session_id: 5,
                event: 7,
            },
        )],
    );
    assert!(typed(&mut online, &mut chat).is_err());
    assert!(received.try_recv().is_err());
    let mut player = testing::player(7);
    player.titanium_profile_type = Some(0);
    testing::admit(&mut online, 6, player);
    testing::connect(&mut online, true);
    // Admission fixtures offer all capabilities, just like the ordinary path.
    typed(&mut online, &mut chat).unwrap();
    assert!(received.try_recv().is_ok());
}

#[test]
fn gems_does_not_alias_the_spell_bar_or_send_a_game_request() {
    let mut online = online(Some(0), Some(0));
    let (queue, received) = std::sync::mpsc::sync_channel(1);
    let outbox = crate::outbox::Outbox::new(Some(queue));
    let mut chat = ChatState::default();
    let mut asks = eq_client_state::asks::Asks::default();
    for line in ["/gems", "/GEMS ignored"] {
        let result = crate::chat::commands::testing::typed(
            line,
            (&mut chat, &mut asks),
            &mut online,
            &outbox,
            &Settings::default(),
        );
        assert!(result.is_err(), "the separate game UI is unsupported");
        assert!(received.try_recv().is_err());
    }
}
