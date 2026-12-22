use super::*;
use crate::online::{OnlineState, testing};
use eq_client_core::{
    Capability, ClientCommand, WorldEvent,
    rules::{SpellScribeSelector, WorldRules},
};
use eq_network_game::socials::SocialCommand;

#[test]
fn actual_script_slash_steps_follow_the_same_spellscribe_guards() {
    for raw in [0, 1] {
        let (mut app, _) = background(vec![
            Step::Slash("/spellscribe".into()),
            Step::Slash("/SPELLSCRIBE Other 12 9".into()),
        ]);
        let mut online = OnlineState::new(true);
        let mut player = testing::player(7);
        player.titanium_profile_type = Some(0);
        testing::news(
            &mut online,
            [
                WorldEvent::Rules(WorldRules {
                    spell_scribe_selector: Some(SpellScribeSelector(raw)),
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
        let (queue, received) = std::sync::mpsc::sync_channel(4);
        app.insert_resource(online)
            .insert_resource(crate::outbox::Outbox::new(Some(queue)));
        for ms in (0..=1_000).step_by(10) {
            frame_at(&mut app, ms);
        }
        let sent: Vec<_> = received.try_iter().collect();
        assert_eq!(sent.len(), if raw == 0 { 0 } else { 2 });
        for command in sent {
            assert!(
                matches!(command, ClientCommand::Social(Stamped { stamp, command: SocialCommand::SpellScribe }) if stamp.session_id == 5)
            );
        }
        assert_eq!(
            app.world().resource::<RunStatus>().phase(),
            Phase::Completed
        );
    }
}

#[test]
fn actual_script_gems_reports_the_separate_missing_game_instead_of_sending_a_request() {
    let (mut app, _) = background(vec![Step::Slash("/gems".into())]);
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 5, testing::player(7));
    testing::connect(&mut online, true);
    let (queue, received) = std::sync::mpsc::sync_channel(1);
    app.insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(Some(queue)));
    for ms in (0..=500).step_by(10) {
        frame_at(&mut app, ms);
    }
    assert!(received.try_recv().is_err());
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Failed);
    assert!(status.events().back().unwrap().message.contains("gems"));
}
