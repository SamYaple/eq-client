//! Actual typed dispatch, admitted local results and per-kind deferred wording.
use super::*;
use crate::chat::ChatState;
use eq_client_core::{
    reports::{ReportAnswer, ReportKind},
    world::Notice,
};

fn ready() -> (OnlineState, ChatState) {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(1));
    (online, ChatState::default())
}

fn typed(
    online: &mut OnlineState,
    chat: &mut ChatState,
    outbox: &crate::outbox::Outbox,
    line: &str,
) {
    crate::chat::commands::testing::typed(
        line,
        (chat, &mut Asks::default()),
        online,
        outbox,
        &eq_client_core::qol::Settings::default(),
    )
    .unwrap();
}

fn result(
    online: &mut OnlineState,
    chat: &mut ChatState,
    admission: u64,
    answer: ReportAnswer,
) -> Vec<Notice> {
    result_using(online, chat, admission, answer, None)
}

fn result_using(
    online: &mut OnlineState,
    chat: &mut ChatState,
    admission: u64,
    answer: ReportAnswer,
    messages: Option<&crate::hud::messages::Messages>,
) -> Vec<Notice> {
    let changes = online.tell(
        &WorldUpdate::Game(WorldEvent::ReportAnswer(Admitted {
            session_id: admission,
            event: answer,
        })),
        std::time::Instant::now(),
        &NoSpells,
    );
    for notice in &changes.notices {
        let _ = echoed(notice, messages, chat);
    }
    changes.notices
}

fn words(chat: &ChatState) -> Vec<&str> {
    chat.history
        .lines(eq_client_core::chat::ChatTab::All)
        .into_iter()
        .map(|(_, line)| line.message.text.as_str())
        .collect()
}

fn sent(report: ReportKind) -> ReportAnswer {
    ReportAnswer::Sent { report }
}

#[test]
fn a_received_new_admission_clears_old_report_attribution_and_ticket_actions() {
    let (mut app, sender) = held_rules_receiver();
    app.insert_resource(crate::loading::Loading::waiting_for_gesture(false));
    app.world_mut()
        .resource_mut::<ChatState>()
        .report_echo
        .remember(
            Some(ReportKind::Bug),
            Some(crate::reports::PendingEcho::bug()),
        );
    assert_eq!(app.world().resource::<ChatState>().report_echo.len(), 1);
    for asked in [
        crate::help::PetitionAction::View,
        crate::help::PetitionAction::PetitionEntry,
    ] {
        crate::chat::commands::testing::ask(&mut app, asked);
    }
    sender.send(held_entry(2)).unwrap();
    app.update();
    assert_eq!(
        app.world().resource::<OnlineState>().world().session_id(),
        Some(2)
    );
    assert_eq!(app.world().resource::<ChatState>().report_echo.len(), 0);
    assert_eq!(
        crate::chat::commands::testing::waiting::<crate::help::PetitionAction>(&app),
        None
    );
}

#[test]
fn same_kind_petition_or_guide_burst_attributes_a_before_b_is_refused() {
    let messages = crate::hud::messages::Messages::parse(
        "EQST0002\n2\n12325 Synthetic petition: %1\n3560 Synthetic guide: %1\n",
    );
    for second in ["/petition B", "/guidehelp B"] {
        let (mut online, mut chat) = ready();
        let (tx, rx) = std::sync::mpsc::sync_channel(8);
        let outbox = crate::outbox::Outbox::new(Some(tx));
        for line in ["/petition A", "/viewpetition", second, "/bugreport C"] {
            typed(&mut online, &mut chat, &outbox, line);
        }
        assert_eq!(rx.try_iter().count(), 4);
        assert_eq!(chat.report_echo.len(), 3);
        result(&mut online, &mut chat, 1, sent(ReportKind::PetitionQueue));
        result(&mut online, &mut chat, 1, sent(ReportKind::Bug));
        assert_eq!(chat.report_echo.len(), 2);
        result_using(
            &mut online,
            &mut chat,
            1,
            sent(ReportKind::Petition),
            Some(&messages),
        );
        assert_eq!(
            words(&chat),
            ["Your bug report was sent.", "Synthetic petition: A"]
        );
        result(
            &mut online,
            &mut chat,
            1,
            ReportAnswer::Refused {
                report: ReportKind::Petition,
                reason: "Synthetic pacing refusal".into(),
            },
        );
        assert_eq!(chat.report_echo.len(), 0);
        assert_eq!(
            words(&chat),
            ["Your bug report was sent.", "Synthetic petition: A"]
        );
    }
}

#[test]
fn bounded_same_kind_tail_drains_and_recovers_without_an_admission_reset() {
    let messages = crate::hud::messages::Messages::parse("EQST0002\n1\n12325 Synthetic: %1\n");
    let (mut online, mut chat) = ready();
    let (tx, rx) = std::sync::mpsc::sync_channel(64);
    let outbox = crate::outbox::Outbox::new(Some(tx));
    for index in 0..35 {
        typed(
            &mut online,
            &mut chat,
            &outbox,
            &format!("/petition {index}"),
        );
    }
    typed(&mut online, &mut chat, &outbox, "/bugreport Separate");
    assert_eq!(rx.try_iter().count(), 36);
    assert_eq!(chat.report_echo.len(), 33);
    result(&mut online, &mut chat, 1, sent(ReportKind::Bug));
    for index in 0..32 {
        result_using(
            &mut online,
            &mut chat,
            1,
            sent(ReportKind::Petition),
            Some(&messages),
        );
        assert_eq!(
            words(&chat).last(),
            Some(&format!("Synthetic: {index}").as_str())
        );
    }
    // Available storage must not attribute new words ahead of the three gaps.
    typed(&mut online, &mut chat, &outbox, "/petition Still in tail");
    assert_eq!(rx.try_iter().count(), 1);
    for index in 0..4 {
        let answer = if index % 2 == 0 {
            sent(ReportKind::Petition)
        } else {
            ReportAnswer::Refused {
                report: ReportKind::Petition,
                reason: "Synthetic refusal".into(),
            }
        };
        result_using(&mut online, &mut chat, 1, answer, Some(&messages));
    }
    assert_eq!(words(&chat).len(), 33);
    typed(&mut online, &mut chat, &outbox, "/petition Recovered");
    result_using(
        &mut online,
        &mut chat,
        1,
        sent(ReportKind::Petition),
        Some(&messages),
    );
    assert_eq!(words(&chat).last(), Some(&"Synthetic: Recovered"));
    for _ in 0..34 {
        typed(&mut online, &mut chat, &outbox, "/petition Reset me");
    }
    chat.forget_admission();
    assert_eq!(chat.report_echo.len(), 0);
    typed(&mut online, &mut chat, &outbox, "/petition After reset");
    result_using(
        &mut online,
        &mut chat,
        1,
        sent(ReportKind::Petition),
        Some(&messages),
    );
    assert_eq!(words(&chat).last(), Some(&"Synthetic: After reset"));
}

#[test]
fn silent_queue_submit_and_result_in_either_order_preserve_the_staff_echo_once() {
    for (queue_first, staff_result_first) in
        [(false, false), (false, true), (true, false), (true, true)]
    {
        let (mut online, mut chat) = ready();
        let (tx, rx) = std::sync::mpsc::sync_channel(8);
        let outbox = crate::outbox::Outbox::new(Some(tx));
        let lines = if queue_first {
            [
                "/viewpetition",
                "/deletepetition",
                "/petition Synthetic request.",
            ]
        } else {
            [
                "/petition Synthetic request.",
                "/viewpetition",
                "/deletepetition",
            ]
        };
        for line in lines {
            typed(&mut online, &mut chat, &outbox, line);
        }
        assert_eq!(rx.try_iter().count(), 3);
        assert_eq!(chat.report_echo.len(), 1);
        if staff_result_first {
            result(
                &mut online,
                &mut chat,
                1,
                ReportAnswer::Sent {
                    report: ReportKind::Petition,
                },
            );
        }
        for answer in [
            ReportAnswer::Sent {
                report: ReportKind::PetitionQueue,
            },
            ReportAnswer::Refused {
                report: ReportKind::PetitionQueue,
                reason: "Synthetic queue refusal".into(),
            },
        ] {
            let notices = result(&mut online, &mut chat, 1, answer);
            assert_eq!(notices.len(), 1);
            assert_eq!(chat.report_echo.len(), usize::from(!staff_result_first));
            assert_eq!(
                chat.history.lines(eq_client_core::chat::ChatTab::All).len(),
                usize::from(staff_result_first)
            );
        }
        if !staff_result_first {
            result(
                &mut online,
                &mut chat,
                1,
                ReportAnswer::Sent {
                    report: ReportKind::Petition,
                },
            );
        }
        assert_eq!(chat.report_echo.len(), 0);
        assert_eq!(
            chat.history.lines(eq_client_core::chat::ChatTab::All).len(),
            1
        );
        // A repeated local result cannot replay the consumed native echo.
        result(
            &mut online,
            &mut chat,
            1,
            ReportAnswer::Sent {
                report: ReportKind::Petition,
            },
        );
        assert_eq!(
            chat.history.lines(eq_client_core::chat::ChatTab::All).len(),
            1
        );
    }
}

#[test]
fn matching_refusal_clears_only_its_kind_and_admission_change_discards_old_echoes() {
    let (mut online, mut chat) = ready();
    let (tx, _rx) = std::sync::mpsc::sync_channel(8);
    let outbox = crate::outbox::Outbox::new(Some(tx));
    typed(
        &mut online,
        &mut chat,
        &outbox,
        "/petition Synthetic request.",
    );
    typed(
        &mut online,
        &mut chat,
        &outbox,
        "/bugreport Synthetic report.",
    );
    assert_eq!(chat.report_echo.len(), 2);
    let refused = result(
        &mut online,
        &mut chat,
        1,
        ReportAnswer::Refused {
            report: ReportKind::Bug,
            reason: "Synthetic bug refusal".into(),
        },
    );
    assert!(matches!(
        refused.as_slice(),
        [Notice::ReportRefused {
            report: ReportKind::Bug,
            ..
        }]
    ));
    assert_eq!(chat.report_echo.len(), 1);
    // The ordinary reset clears pending asks; core admission filtering also
    // rejects results from the old session before rendering can see them.
    chat.forget_admission();
    testing::admit(&mut online, 2, testing::player(1));
    assert_eq!(chat.report_echo.len(), 0);
    let stale = result(
        &mut online,
        &mut chat,
        1,
        ReportAnswer::Sent {
            report: ReportKind::Petition,
        },
    );
    assert_eq!(stale, []);
    assert_eq!(
        chat.history.lines(eq_client_core::chat::ChatTab::All).len(),
        0
    );
}
