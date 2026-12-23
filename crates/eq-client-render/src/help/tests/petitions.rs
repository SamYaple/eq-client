//! Ordinary input and the actual skin tab identities; no session or GPU.
use super::*;
use bevy::ecs::system::RunSystemOnce;
use eq_client_core::{ClientCommand, WorldEvent, reports::ReportCommand, rules::WorldRules};
use std::{fmt::Write as _, path::PathBuf, sync::mpsc};

struct Install(PathBuf);
impl Install {
    fn new(name: &str, pages: &[&str]) -> Self {
        let root = std::env::temp_dir().join(format!("eq-ticket-{name}-{}", std::process::id()));
        let folder = root.join("uifiles/default");
        std::fs::create_dir_all(&folder).unwrap();
        for file in ["EQUI_Animations.xml", "EQUI_Templates.xml"] {
            std::fs::write(folder.join(file), "<XML/>").unwrap();
        }
        let mut xml = String::from("<XML>");
        for name in pages {
            write!(
                xml,
                "<Page item=\"{name}\"><TabText>{name}</TabText></Page>"
            )
            .unwrap();
        }
        xml.push_str(
            "<TabBox item=\"TicketWindow_Subwindows\"><Size><CX>400</CX><CY>300</CY></Size>",
        );
        for name in pages {
            write!(xml, "<Pages>{name}</Pages>").unwrap();
        }
        xml.push_str("</TabBox><Screen item=\"TicketWindow\"><Size><CX>420</CX><CY>340</CY></Size><Pieces>TicketWindow_Subwindows</Pieces></Screen></XML>");
        std::fs::write(folder.join("EQUI_TicketWindow.xml"), xml).unwrap();
        std::fs::create_dir_all(root.join("help")).unwrap();
        std::fs::write(root.join("help/help.html"), "Synthetic contents").unwrap();
        std::fs::write(root.join("help/other.html"), "Synthetic linked page").unwrap();
        Self(root)
    }
}
impl Drop for Install {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn setup(directory: &Path, skin: &str, on: bool) -> (App, mpsc::Receiver<ClientCommand>) {
    let mut app = crate::testing::app();
    crate::online::testing::admit(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        1,
        crate::online::testing::player(7),
    );
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        [WorldEvent::Rules(WorldRules {
            petition_window: Some(on),
            ..default()
        })],
    );
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some(directory.to_owned());
    app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = skin.into();
    let (tx, rx) = mpsc::sync_channel(8);
    app.insert_resource(crate::outbox::Outbox::new(Some(tx)));
    install(&mut app);
    (app, rx)
}

fn app(directory: &Path, skin: &str, on: bool) -> (App, mpsc::Receiver<ClientCommand>) {
    let (mut app, rx) = setup(directory, skin, on);
    app.add_systems(Update, crate::skinned::apply.before(follow))
        .add_systems(Update, crate::skinned::tabs.after(follow));
    app.world_mut()
        .run_system_once(|mut commands: Commands| {
            crate::windows::frame(&mut commands, WINDOW, Node::default());
        })
        .unwrap();
    app.update();
    assert!(
        app.world_mut()
            .query::<&TicketTab>()
            .iter(app.world())
            .next()
            .is_some(),
        "TicketWindow must build selectable named pages through the ordinary skin renderer"
    );
    (app, rx)
}

fn typed(app: &mut App, line: &str) {
    let line = line.to_owned();
    app.world_mut()
        .run_system_once(
            move |mut chat: ResMut<crate::chat::ChatState>,
                  mut asks: ResMut<Asks>,
                  mut online: ResMut<crate::online::OnlineState>,
                  outbox: ResMut<crate::outbox::Outbox>| {
                crate::chat::commands::testing::typed(
                    &line,
                    (&mut chat, &mut asks),
                    &mut online,
                    &outbox,
                    &eq_client_core::qol::Settings::default(),
                )
                .unwrap();
            },
        )
        .unwrap();
    app.update();
}

fn choose(app: &mut App, kind: TicketTab) {
    let page = app
        .world_mut()
        .query::<(&TicketTab, &crate::skinned::SkinPage)>()
        .iter(app.world())
        .find(|(found, _)| **found == kind)
        .unwrap()
        .1
        .clone();
    app.world_mut()
        .resource_mut::<crate::skinned::Tabs>()
        .choose_page(&page);
    app.update();
}

fn selected(app: &mut App, kind: TicketTab) -> bool {
    app.world_mut()
        .query::<(&TicketTab, &Node)>()
        .iter(app.world())
        .find(|(found, _)| **found == kind)
        .is_some_and(|(_, node)| node.display == Display::Flex)
}

fn toggles(app: &mut App, rx: &mpsc::Receiver<ClientCommand>) {
    for line in ["/petition", "/petition ignored words", "/PETITION   "] {
        choose(app, TicketTab::NewTicket);
        typed(app, line);
        assert!(app.world().resource::<Shown>().displayed(WINDOW));
        assert!(selected(app, TicketTab::KnowledgeBase));
        choose(app, TicketTab::NewTicket);
        typed(app, line);
        assert!(!app.world().resource::<Shown>().displayed(WINDOW));
        assert!(selected(app, TicketTab::NewTicket)); // Closing does not select.
    }
    choose(app, TicketTab::NewTicket);
    typed(app, "/deletepetition");
    assert!(app.world().resource::<Shown>().displayed(WINDOW));
    assert!(selected(app, TicketTab::NewTicket)); // Delete does not force a page.
    typed(app, "/viewpetition");
    assert!(!app.world().resource::<Shown>().displayed(WINDOW));
    assert!(selected(app, TicketTab::NewTicket)); // View-close does not select.
    typed(app, "/viewpetition");
    assert!(app.world().resource::<Shown>().displayed(WINDOW));
    assert!(selected(app, TicketTab::OpenTickets));
    typed(app, "/deletepetition");
    assert!(!app.world().resource::<Shown>().displayed(WINDOW));
    // The ordinary selector opening returns to Help rather than Open Tickets.
    app.world_mut().resource_mut::<Shown>().open(WINDOW);
    app.update();
    assert!(selected(app, TicketTab::Help));
    assert!(rx.try_recv().is_err());
    assert_eq!(
        crate::chat::commands::testing::waiting::<crate::reports::ReportLine>(app),
        None
    );
    assert_eq!(
        app.world()
            .resource::<crate::chat::ChatState>()
            .report_echo
            .len(),
        0
    );
}

fn lazy_cycle(directory: &Path, skin: &str) {
    let (mut app, rx) = setup(directory, skin, true);
    app.add_systems(
        Update,
        (
            crate::item_slots::frames,
            crate::skinned::apply,
            crate::skinned::tabs,
        )
            .chain()
            .after(follow),
    );
    let count = |app: &mut App| {
        app.world_mut()
            .query::<&TicketTab>()
            .iter(app.world())
            .count()
    };
    app.update();
    assert_eq!(count(&mut app), 0);
    for (line, wanted) in [
        ("/petition", TicketTab::KnowledgeBase),
        ("/viewpetition", TicketTab::OpenTickets),
        ("/petition ignored words", TicketTab::KnowledgeBase),
        ("/deletepetition", TicketTab::NewTicket),
    ] {
        typed(&mut app, line);
        assert!(selected(&mut app, wanted), "{skin}: {line}");
        app.update();
        assert!(selected(&mut app, wanted));
        choose(&mut app, TicketTab::NewTicket);
        assert!(selected(&mut app, TicketTab::NewTicket));
        typed(&mut app, line);
        assert_eq!(count(&mut app), 0);
    }
    app.world_mut().resource_mut::<Shown>().open(WINDOW);
    app.update();
    assert!(selected(&mut app, TicketTab::Help));
    assert!(rx.try_recv().is_err());
}

#[test]
fn ticket_commands_resolve_pages_after_frame_creation_and_recreation() {
    let input = Install::new(
        "lazy",
        &[
            "NewTicketPage",
            "HelpPage",
            "OpenTicketsPage",
            "KnowledgeBasePage",
        ],
    );
    lazy_cycle(&input.0, "default");
}

#[test]
fn reordered_named_ticket_pages_keep_view_delete_and_ordinary_help_distinct() {
    let input = Install::new(
        "reordered",
        &[
            "HelpPage",
            "OpenTicketsPage",
            "KnowledgeBasePage",
            "NewTicketPage",
        ],
    );
    let (mut app, rx) = app(&input.0, "default", true);
    toggles(&mut app, &rx);
}

#[test]
fn normal_help_links_select_the_help_page_after_a_petition_window_opening() {
    let input = Install::new("links", &["OpenTicketsPage", "NewTicketPage", "HelpPage"]);
    let (mut app, rx) = app(&input.0, "default", true);
    typed(&mut app, "/viewpetition");
    assert!(selected(&mut app, TicketTab::OpenTickets));
    app.world_mut().write_message(Opened("other.html".into()));
    app.update();
    assert!(selected(&mut app, TicketTab::Help));
    assert_eq!(
        app.world().resource::<Help>().page.as_deref(),
        Some("other.html")
    );
    app.world_mut().write_message(Clicked("help.html".into()));
    app.update();
    assert_eq!(
        app.world().resource::<Help>().page.as_deref(),
        Some("help.html")
    );
    assert!(rx.try_recv().is_err());
}

#[test]
fn a_received_mode_change_updates_service_pages_on_the_same_cached_frame_and_skin() {
    let input = Install::new(
        "mode",
        &[
            "OpenTicketsPage",
            "HelpPage",
            "NewTicketPage",
            "KnowledgeBasePage",
        ],
    );
    let (mut app, rx) = app(&input.0, "default", false);
    let frame = app
        .world_mut()
        .query_filtered::<Entity, With<crate::windows::Frame>>()
        .iter(app.world())
        .next()
        .unwrap();
    let count = |app: &mut App| {
        app.world_mut()
            .query::<&TicketTab>()
            .iter(app.world())
            .count()
    };
    assert_eq!(count(&mut app), 1);
    assert!(selected(&mut app, TicketTab::Help));
    for (mode, expected) in [(true, 4), (false, 1)] {
        crate::online::testing::news(
            &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
            [WorldEvent::Rules(WorldRules {
                petition_window: Some(mode),
                ..default()
            })],
        );
        app.update();
        assert_eq!(count(&mut app), expected);
        assert!(selected(&mut app, TicketTab::Help));
        assert!(app.world().get::<crate::windows::Frame>(frame).is_some());
        if mode {
            typed(&mut app, "/viewpetition");
            assert!(selected(&mut app, TicketTab::OpenTickets));
        } else {
            assert!(selected(&mut app, TicketTab::Help));
            typed(&mut app, "/deletepetition");
            assert!(app.world().resource::<Shown>().displayed(WINDOW));
        }
        let pages = app
            .world_mut()
            .query_filtered::<Entity, With<TicketTab>>()
            .iter(app.world())
            .collect::<Vec<_>>();
        app.update();
        assert_eq!(
            app.world_mut()
                .query_filtered::<Entity, With<TicketTab>>()
                .iter(app.world())
                .collect::<Vec<_>>(),
            pages
        );
    }
    assert!(
        matches!(rx.try_recv(), Ok(ClientCommand::Report(s)) if s.command == ReportCommand::DeletePetition)
    );
    assert!(rx.try_recv().is_err());
}

#[test]
fn missing_ticket_page_never_falls_back_to_a_name_send_and_server_off_keeps_its_wire_route() {
    let input = Install::new("missing", &["HelpPage", "NewTicketPage"]);
    let (mut on, rx) = app(&input.0, "default", true);
    typed(&mut on, "/petition ignored words");
    assert!(on.world().resource::<Shown>().displayed(WINDOW));
    assert!(selected(&mut on, TicketTab::Help));
    assert!(rx.try_recv().is_err());
    typed(&mut on, "/petition");
    assert!(!on.world().resource::<Shown>().displayed(WINDOW));
    typed(&mut on, "/viewpetition");
    assert!(on.world().resource::<Shown>().displayed(WINDOW));
    assert!(selected(&mut on, TicketTab::Help));
    assert!(rx.try_recv().is_err());
    let (mut off, rx) = app(&input.0, "default", false);
    typed(&mut off, "/viewpetition");
    typed(&mut off, "/deletepetition");
    assert!(!off.world().resource::<Shown>().displayed(WINDOW));
    assert_eq!(
        rx.try_iter()
            .map(|c| match c {
                ClientCommand::Report(s) => s.command,
                other => panic!("{other:?}"),
            })
            .collect::<Vec<_>>(),
        [ReportCommand::ViewPetition, ReportCommand::DeletePetition]
    );
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with default and Velious TicketWindow skins"]
fn installed_ticket_window_mode_on_reuses_both_skins_without_name_packets() {
    let root = PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    for skin in ["default", "velious"] {
        let (mut app, rx) = app(&root, skin, true);
        toggles(&mut app, &rx);
        lazy_cycle(&root, skin);
    }
}

#[test]
fn text_mode_petition_keeps_words_empty_prompt_and_guidehelp_independent() {
    let input = Install::new("submission-text", &["HelpPage", "KnowledgeBasePage"]);
    for mode in [false, true] {
        let (mut app, rx) = app(&input.0, "default", mode);
        typed(&mut app, "/petition   ");
        typed(&mut app, "/petition Synthetic words");
        typed(&mut app, "/guidehelp Separate guide words");
        let reports = rx
            .try_iter()
            .map(|c| match c {
                ClientCommand::Report(s) => s.command,
                other => panic!("{other:?}"),
            })
            .collect::<Vec<_>>();
        let guide = ReportCommand::Petition {
            text: "Separate guide words".into(),
        };
        if mode {
            assert_eq!(reports, [guide]);
            assert!(!app.world().resource::<Shown>().displayed(WINDOW));
        } else {
            assert_eq!(
                reports,
                [
                    ReportCommand::Petition {
                        text: "Synthetic words".into()
                    },
                    guide
                ]
            );
            assert!(!app.world().resource::<Shown>().displayed(WINDOW));
        }
        let chat = app.world().resource::<crate::chat::ChatState>();
        assert_eq!(chat.report_echo.len(), if mode { 1 } else { 2 });
        assert_eq!(
            crate::chat::commands::testing::waiting::<crate::reports::ReportLine>(&app).is_some(),
            !mode
        );
    }
}

#[test]
fn queued_petition_entry_is_discarded_at_the_admission_boundary_before_help_follow() {
    let input = Install::new("submission-reset", &["HelpPage", "KnowledgeBasePage"]);
    let (mut app, rx) = app(&input.0, "default", true);
    app.world_mut()
        .run_system_once(
            |mut chat: ResMut<crate::chat::ChatState>,
             mut asks: ResMut<Asks>,
             mut online: ResMut<crate::online::OnlineState>,
             outbox: ResMut<crate::outbox::Outbox>| {
                crate::chat::commands::testing::typed(
                    "/petition ignored",
                    (&mut chat, &mut asks),
                    &mut online,
                    &outbox,
                    &eq_client_core::qol::Settings::default(),
                )
                .unwrap();
                assert_eq!(asks.waiting(), Some(&PetitionAction::PetitionEntry));
                chat.forget_admission();
                asks.forget(eq_client_state::asks::Moment::SessionEnded);
            },
        )
        .unwrap();
    app.update();
    assert!(!app.world().resource::<Shown>().displayed(WINDOW));
    assert_eq!(
        crate::chat::commands::testing::waiting::<PetitionAction>(&app),
        None
    );
    assert!(rx.try_recv().is_err());
}
