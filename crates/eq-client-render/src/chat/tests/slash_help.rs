use super::*;
use crate::commands::help::Asked;
use crate::{commands::help, hud::messages::Messages as InstalledMessages};
use eq_client_core::GameDialect;

fn app_for_role(gm: bool) -> (App, std::sync::mpsc::Receiver<ClientCommand>) {
    let (mut app, receiver) = slash_app(false);
    let mut player = crate::online::testing::player(1);
    player.appearance.titanium_gm = Some(u32::from(gm));
    player.listing.game_master = gm;
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        crate::online::testing::admit(&mut online, 1, player);
        crate::online::testing::generation(&mut online, GameDialect::Titanium);
    }
    app.init_resource::<crate::windows::Shown>()
        .add_plugins(crate::reports::ReportsPlugin)
        .configure_sets(Update, crate::Slot::Answers.after(input))
        .add_systems(Update, help::answer.in_set(crate::Slot::Answers));
    (app, receiver)
}

fn history(app: &App) -> Vec<(String, Option<u32>, Source)> {
    app.world()
        .resource::<ChatState>()
        .history
        .lines(ChatTab::All)
        .into_iter()
        .map(|(_, line)| (line.message.text.clone(), line.message_type, line.source))
        .collect()
}

#[test]
fn typed_help_reaches_history_with_separator_and_colour_for_both_roles() {
    for gm in [false, true] {
        let (mut app, receiver) = app_for_role(gm);
        send_typed(&mut app, "/HeLp\t  NoRmAl");
        let rows = history(&app);
        assert_eq!(rows.len(), 153);
        assert_eq!(rows[1].0, "-".repeat(80));
        assert!(rows.iter().all(|(_, colour, _)| *colour == Some(0x111)));
        for name in [
            "/petition",
            "/viewpetition",
            "/deletepetition",
            "/selfkill",
            "/adventure",
            "/gems",
            "/msg",
            "/send",
        ] {
            assert!(
                rows.iter().any(|(text, _, _)| text == &format!("  {name}")),
                "{name}, gm={gm}"
            );
        }
        assert!(receiver.try_recv().is_err());
        assert_eq!(commands::testing::waiting::<Asked>(&app), None);
        let revision = app.world().resource::<ChatState>().history.revision();
        app.update();
        assert_eq!(
            app.world().resource::<ChatState>().history.revision(),
            revision
        );
        for command in ["/selfkill", "/adventure"] {
            assert_eq!(
                crate::commands::unknown(command, app.world().resource::<OnlineState>().world()),
                !gm
            );
        }
        send_typed(&mut app, "/selfkill");
        send_typed(&mut app, "/adventure");
        assert!(receiver.try_recv().is_err());
        assert_eq!(
            app.world().resource::<ChatState>().history.revision(),
            revision + if gm { 0 } else { 2 }
        );
    }
}

#[test]
fn help_listing_does_not_change_any_of_the_three_petition_dispatches() {
    for gm in [false, true] {
        let (mut app, receiver) = app_for_role(gm);
        send_typed(&mut app, "/help normal");
        for command in [
            "/petition Synthetic request",
            "/viewpetition",
            "/deletepetition",
        ] {
            send_typed(&mut app, command);
        }
        let sent: Vec<_> = receiver
            .try_iter()
            .map(|command| {
                let ClientCommand::Report(Stamped { stamp, command }) = command else {
                    panic!("unexpected command")
                };
                assert_eq!(stamp.session_id, 1);
                command
            })
            .collect();
        assert_eq!(
            sent,
            [
                ReportCommand::Petition {
                    text: "Synthetic request".into()
                },
                ReportCommand::ViewPetition,
                ReportCommand::DeletePetition
            ]
        );
        assert_eq!(history(&app).len(), 153);
    }
}

#[test]
fn typed_help_usage_is_local_and_admission_reset_discards_a_deferred_listing() {
    let (mut app, receiver) = app_for_role(false);
    for command in ["/help", "/help unknown", "/help norm", "/help normal extra"] {
        let before = app.world().resource::<ChatState>().history.revision();
        send_typed(&mut app, command);
        assert_eq!(
            app.world().resource::<ChatState>().history.revision(),
            before + 6
        );
    }
    assert!(receiver.try_recv().is_err());
    app.world_mut()
        .run_system_once(
            |mut chat: ResMut<ChatState>,
             mut asks: ResMut<Asks>,
             mut online: ResMut<OnlineState>,
             outbox: ResMut<crate::outbox::Outbox>| {
                crate::chat::commands::testing::typed(
                    "/help normal",
                    (&mut chat, &mut asks),
                    &mut online,
                    &outbox,
                    &Settings::default(),
                )
                .unwrap();
                assert_eq!(asks.waiting(), Some(&Asked("normal".into())));
                chat.forget_admission();
                asks.forget(eq_client_state::asks::Moment::SessionEnded);
            },
        )
        .unwrap();
    let before = app.world().resource::<ChatState>().history.revision();
    app.update();
    assert_eq!(
        app.world().resource::<ChatState>().history.revision(),
        before
    );
    assert!(
        !app.world()
            .resource::<crate::windows::Shown>()
            .displayed(WindowId::Help)
    );
}

#[test]
fn other_generations_keep_their_existing_unsupported_help_route() {
    for generation in [GameDialect::EqMac, GameDialect::Rof2] {
        let (mut app, receiver) = app_for_role(false);
        crate::online::testing::generation(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            generation,
        );
        send_typed(&mut app, "/help normal");
        assert_eq!(commands::testing::waiting::<Asked>(&app), None);
        assert_eq!(history(&app).len(), 1);
        assert!(history(&app)[0].0.contains("does not take /help"));
        assert!(receiver.try_recv().is_err());
    }
}

#[test]
fn keyboard_help_uses_localized_selectors_and_display_without_changing_execution() {
    let (mut app, receiver) = app_for_role(false);
    app.insert_resource(InstalledMessages::parse(
        "EQST0002\n0 0\n13120 ordinary\n13131 synthetic heading\n13950 /localized-who\n",
    ));
    send_typed(&mut app, "/HeLp   OrDiNaRy");
    let rows = history(&app);
    assert_eq!(rows.len(), 153);
    assert_eq!(
        rows[0],
        ("synthetic heading".into(), Some(0x111), Source::Official)
    );
    assert_eq!(
        rows[2],
        ("  /localized-who".into(), Some(0x111), Source::Official)
    );
    assert_eq!(
        crate::commands::resolve("localized-who"),
        crate::commands::Resolved::Nothing
    );
    assert!(receiver.try_recv().is_err());
    let before = app.world().resource::<ChatState>().history.revision();
    send_typed(&mut app, "/help normal");
    assert_eq!(
        app.world().resource::<ChatState>().history.revision(),
        before + 6
    );
}

#[test]
fn deferred_help_keeps_request_order_and_discards_a_changed_generation() {
    let (mut app, receiver) = app_for_role(false);
    app.world_mut()
        .run_system_once(
            |mut chat: ResMut<ChatState>,
             mut asks: ResMut<Asks>,
             mut online: ResMut<OnlineState>,
             outbox: ResMut<crate::outbox::Outbox>| {
                for line in ["/help voice", "/help guild"] {
                    crate::chat::commands::testing::typed(
                        line,
                        (&mut chat, &mut asks),
                        &mut online,
                        &outbox,
                        &Settings::default(),
                    )
                    .unwrap();
                }
            },
        )
        .unwrap();
    app.update();
    let rows = history(&app);
    assert_eq!(rows.len(), 18);
    assert_eq!(rows[2].0, "  /vplay");
    assert_eq!(rows[8].0, "  /guildsay");
    commands::testing::ask(&mut app, Asked("normal".into()));
    crate::online::testing::generation(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        GameDialect::EqMac,
    );
    app.update();
    assert_eq!(history(&app).len(), 18);
    assert_eq!(commands::testing::waiting::<Asked>(&app), None);
    assert!(receiver.try_recv().is_err());
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL pointing to an installed Titanium client"]
fn installed_help_categories_and_display_names_reach_real_chat_history() {
    use eq_client_assets::{strings::StringTable, ui::InstalledClient};
    let directory =
        std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").expect("EQ_PROBE_INSTALL"));
    let strings = StringTable::read(&directory, InstalledClient::Titanium).unwrap();
    for (selector, count) in [
        (13120, 151),
        (13121, 92),
        (13122, 10),
        (13123, 4),
        (13124, 17),
    ] {
        for gm in [false, true] {
            let (mut app, receiver) = app_for_role(gm);
            app.insert_resource(InstalledMessages::load(
                Some(&directory),
                InstalledClient::Titanium,
            ));
            send_typed(
                &mut app,
                &format!("/help {}", strings.argument_free(selector).unwrap()),
            );
            let rows = history(&app);
            assert_eq!(rows.len(), count + 2);
            assert_eq!(rows[0].0, strings.argument_free(13131).unwrap());
            assert_eq!(rows[0].2, Source::Official);
            assert_eq!(rows[1].0, "-".repeat(80));
            assert!(rows.iter().all(|(_, colour, _)| *colour == Some(0x111)));
            if selector == 13120 {
                for id in [13993, 5056, 5057, 6177, 5148] {
                    let expected = format!("  {}", strings.argument_free(id).unwrap());
                    assert!(
                        rows.iter()
                            .any(|(text, _, source)| text == &expected
                                && *source == Source::Official)
                    );
                }
            }
            assert!(receiver.try_recv().is_err());
        }
    }
}
