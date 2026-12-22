use super::*;
use crate::bazaar::{BazaarAnswer, BazaarCommand, BazaarCriteria, BazaarEvent, BazaarListing};
use crate::stamp::Stamp;
use crate::world::{BazaarRequest, BazaarStatus};
use std::{cell::Cell, time::Duration};

fn in_bazaar() -> ClientWorld {
    let mut world = ClientWorld::default();
    let mut entry = entered(1);
    if let WorldEvent::Entered {
        capabilities,
        zone_id,
        zone,
        ..
    } = &mut entry
    {
        capabilities.push(crate::Capability::BazaarSearching);
        *zone_id = crate::bazaar::ZONE_ID;
        *zone = "bazaar".into();
    }
    game(&mut world, entry);
    connection(&mut world, true, false);
    let mut trader = spawn(5);
    trader.kind = SpawnKind::Player;
    trader.name = "Synthetic".into();
    game(&mut world, WorldEvent::Spawns(vec![trader]));
    game(
        &mut world,
        WorldEvent::Bazaar(BazaarEvent::TraderSign { spawn: 5, on: true }),
    );
    world
}

fn search() -> BazaarCommand {
    BazaarCommand::Search {
        criteria: BazaarCriteria {
            name: "Synthetic".into(),
            max_level: Some(70),
            ..BazaarCriteria::default()
        },
    }
}

fn submit(
    world: &mut ClientWorld,
    at: Instant,
    command: BazaarCommand,
    sent: &Cell<usize>,
) -> anyhow::Result<()> {
    world.submit_bazaar(
        Stamp {
            session_id: 1,
            created: at,
        },
        command,
        |_, command| {
            assert!(matches!(command, crate::ClientCommand::Bazaar(_)));
            sent.set(sent.get() + 1);
            Ok(())
        },
    )
}

fn receive(world: &mut ClientWorld, at: Instant, event: BazaarEvent) -> Changes {
    world.apply(&WorldUpdate::Game(WorldEvent::Bazaar(event)), at, &NoSpells)
}

fn rows() -> BazaarEvent {
    BazaarEvent::Results(vec![BazaarListing {
        trader: Some(5),
        item_id: 42,
        serial: Some(3),
        name: "Synthetic".into(),
        count: Some(2),
        price: 1001,
        stat: Some(2),
        listings: None,
    }])
}

#[test]
fn bazaar_ordinary_requests_send_once_and_query_needs_done_and_three_seconds() {
    let mut world = in_bazaar();
    let at = Instant::now();
    let sent = Cell::new(0);
    assert!(world.bazaar_blocked(BazaarRequest::Search, at).is_none());
    submit(&mut world, at, search(), &sent).unwrap();
    assert!(submit(&mut world, at, search(), &sent).is_err());
    receive(&mut world, at + Duration::from_millis(500), rows());
    assert_eq!(
        world.bazaar().rows().first().map(|row| row.price),
        Some(1001)
    );
    assert!(
        world
            .bazaar_blocked(BazaarRequest::Search, at + Duration::from_secs(3))
            .is_some()
    );
    receive(
        &mut world,
        at + Duration::from_secs(1),
        BazaarEvent::SearchDone,
    );
    assert_eq!(world.bazaar().status(), BazaarStatus::Received);
    assert!(
        world
            .bazaar_blocked(BazaarRequest::Search, at + Duration::from_millis(2999))
            .is_some()
    );
    assert!(
        world
            .bazaar_blocked(BazaarRequest::Search, at + Duration::from_secs(3))
            .is_none()
    );
    submit(&mut world, at + Duration::from_secs(3), search(), &sent).unwrap();
    assert_eq!(sent.get(), 2);
    assert_eq!(world.bazaar().rows(), &[]);
}

#[test]
fn bazaar_timeout_discards_partial_rows_and_requires_an_explicit_recovery_request() {
    let mut world = in_bazaar();
    let at = Instant::now();
    let sent = Cell::new(0);
    submit(&mut world, at, search(), &sent).unwrap();
    receive(&mut world, at + Duration::from_secs(1), rows());
    world.tick(at + Duration::from_secs(10), &NoSpells);
    assert_eq!(world.bazaar().status(), BazaarStatus::Expired);
    assert_eq!(world.bazaar().rows(), &[]);
    assert!(
        receive(
            &mut world,
            at + Duration::from_secs(10),
            BazaarEvent::SearchDone
        )
        .ignored()
    );
    assert_eq!(sent.get(), 1);
    submit(&mut world, at + Duration::from_secs(10), search(), &sent).unwrap();
    assert_eq!(sent.get(), 2);
    assert_eq!(world.bazaar().status(), BazaarStatus::Waiting);
    receive(
        &mut world,
        at + Duration::from_secs(11),
        BazaarEvent::SearchDone,
    );
    assert_eq!(world.bazaar().rows(), &[]);
    assert_eq!(world.bazaar().status(), BazaarStatus::Received);
}

#[test]
fn bazaar_welcome_is_received_counts_only_and_other_kinds_do_not_complete_it() {
    let mut world = in_bazaar();
    let at = Instant::now();
    let sent = Cell::new(0);
    submit(&mut world, at, BazaarCommand::Welcome, &sent).unwrap();
    assert!(receive(&mut world, at, rows()).ignored());
    assert!(receive(&mut world, at, BazaarEvent::SearchDone).ignored());
    assert_eq!(world.bazaar().counts(), None);
    receive(
        &mut world,
        at,
        BazaarEvent::Welcome {
            traders: 2,
            items: 3,
        },
    );
    assert_eq!(world.bazaar().counts(), Some((2, 3)));
    assert_eq!(world.bazaar().status(), BazaarStatus::Received);
    assert_eq!(world.bazaar().rows(), &[]);
    assert!(
        world
            .bazaar_blocked(BazaarRequest::Welcome, at + Duration::from_secs(2))
            .is_none()
    );
}

#[test]
fn bazaar_refusal_and_queue_failure_never_claim_delivery_or_a_completed_search() {
    let mut world = in_bazaar();
    let at = Instant::now();
    assert!(
        world
            .submit_bazaar(
                Stamp {
                    session_id: 1,
                    created: at
                },
                search(),
                |_, _| anyhow::bail!("synthetic full queue")
            )
            .is_err()
    );
    assert_eq!(world.bazaar().status(), BazaarStatus::Idle);
    let sent = Cell::new(0);
    submit(&mut world, at, search(), &sent).unwrap();
    let refused = |session_id| {
        WorldEvent::BazaarAnswer(Admitted {
            session_id,
            event: BazaarAnswer::Refused {
                reason: "Synthetic refusal".into(),
            },
        })
    };
    assert!(game(&mut world, refused(2)).ignored());
    assert_eq!(world.bazaar().status(), BazaarStatus::Waiting);
    game(&mut world, refused(1));
    assert_eq!(world.bazaar().status(), BazaarStatus::Refused);
    assert_eq!(world.bazaar().refusal(), Some("Synthetic refusal"));
    assert!(receive(&mut world, at, rows()).ignored());
    assert!(receive(&mut world, at, BazaarEvent::SearchDone).ignored());
}

#[test]
fn bazaar_unknown_npc_and_reused_trader_ids_are_never_a_trader_to_search() {
    let mut world = in_bazaar();
    let at = Instant::now();
    assert_eq!(world.bazaar_traders(), [5]);
    game(&mut world, WorldEvent::Spawns(vec![spawn(5)]));
    assert_eq!(world.bazaar_traders(), []);
    receive(
        &mut world,
        at,
        BazaarEvent::TraderSign { spawn: 5, on: true },
    );
    receive(
        &mut world,
        at,
        BazaarEvent::TraderSign {
            spawn: 77,
            on: true,
        },
    );
    assert_eq!(world.bazaar_traders(), []);
    let sent = Cell::new(0);
    let one_trader = BazaarCommand::Search {
        criteria: BazaarCriteria {
            trader: Some(5),
            ..BazaarCriteria::default()
        },
    };
    assert!(submit(&mut world, at, one_trader, &sent).is_err());
    assert_eq!(sent.get(), 0);
}

#[test]
fn bazaar_with_no_trader_known_still_searches_and_ends_empty() {
    let mut world = in_bazaar();
    let at = Instant::now();
    let sent = Cell::new(0);
    receive(
        &mut world,
        at,
        BazaarEvent::TraderSign {
            spawn: 5,
            on: false,
        },
    );
    assert_eq!(world.bazaar_traders(), []);
    submit(&mut world, at, search(), &sent).unwrap();
    assert_eq!(sent.get(), 1);
    receive(&mut world, at, BazaarEvent::SearchDone);
    assert_eq!(world.bazaar().status(), BazaarStatus::Received);
    assert_eq!(world.bazaar().rows(), &[]);
}

#[test]
fn bazaar_says_why_a_search_is_blocked() {
    let at = Instant::now();
    let why = |world: &ClientWorld, at| world.bazaar_blocked(BazaarRequest::Search, at);
    let mut world = in_bazaar();
    let sent = Cell::new(0);
    submit(&mut world, at, search(), &sent).unwrap();
    assert_eq!(why(&world, at), Some("Wait for the last search to finish."));
    receive(&mut world, at, BazaarEvent::SearchDone);
    assert_eq!(
        why(&world, at),
        Some("Wait a moment before searching again.")
    );
    world.capabilities.clear();
    assert_eq!(
        why(&world, at),
        Some("Bazaar search is not offered on this server.")
    );
    let mut entry = entered(2);
    if let WorldEvent::Entered { capabilities, .. } = &mut entry {
        capabilities.push(crate::Capability::BazaarSearching);
    }
    game(&mut world, entry);
    connection(&mut world, true, false);
    assert_eq!(why(&world, at), Some("You can search only in the Bazaar."));
    connection(&mut world, false, true);
    assert_eq!(why(&world, at), Some("You are not in a zone."));
}

#[test]
fn bazaar_keeps_safe_sdk_bounds_and_rejects_unavailable_or_nonsearch_commands() {
    let at = Instant::now();
    let sent = Cell::new(0);
    for criteria in [
        BazaarCriteria {
            name: "X".into(),
            ..BazaarCriteria::default()
        },
        BazaarCriteria {
            name: "Synthetic".into(),
            max_platinum: Some(u32::MAX),
            ..BazaarCriteria::default()
        },
        BazaarCriteria {
            name: "Synthetic".into(),
            min_level: Some(71),
            max_level: Some(70),
            ..BazaarCriteria::default()
        },
    ] {
        assert!(
            submit(
                &mut in_bazaar(),
                at,
                BazaarCommand::Search { criteria },
                &sent
            )
            .is_err()
        );
    }
    assert!(
        submit(
            &mut in_bazaar(),
            at,
            BazaarCommand::Browse { trader: 5 },
            &sent
        )
        .is_err()
    );
    assert!(submit(&mut in_bazaar(), at, BazaarCommand::EndBrowse, &sent).is_err());
    let mut world = in_bazaar();
    world.capabilities.clear();
    assert!(submit(&mut world, at, search(), &sent).is_err());
    world.capabilities.push(crate::Capability::BazaarSearching);
    world.generation = crate::GameDialect::EqMac;
    assert!(submit(&mut world, at, search(), &sent).is_err());
    assert_eq!(sent.get(), 0);
}

#[test]
fn bazaar_new_admission_and_connection_loss_clear_received_rows_and_pending_state() {
    for new_admission in [false, true] {
        let mut world = in_bazaar();
        let at = Instant::now();
        let sent = Cell::new(0);
        submit(&mut world, at, search(), &sent).unwrap();
        receive(&mut world, at, rows());
        if new_admission {
            game(&mut world, entered(2));
        } else {
            connection(&mut world, false, true);
        }
        assert_eq!(world.bazaar().status(), BazaarStatus::Idle);
        assert_eq!(world.bazaar().rows(), &[]);
        assert_eq!(world.bazaar_traders(), []);
        assert!(receive(&mut world, at, BazaarEvent::SearchDone).ignored());
        assert_eq!(sent.get(), 1);
    }
}

#[test]
fn bazaar_stale_scope_wrong_zone_and_other_dialects_never_reach_the_queue() {
    let at = Instant::now();
    let sent = Cell::new(0);
    let mut world = in_bazaar();
    assert!(
        world
            .submit_bazaar(
                Stamp {
                    session_id: 2,
                    created: at
                },
                search(),
                |_, _| {
                    sent.set(sent.get() + 1);
                    Ok(())
                }
            )
            .is_err()
    );
    for generation in [crate::GameDialect::EqMac, crate::GameDialect::Rof2] {
        world.generation = generation;
        assert!(submit(&mut world, at, BazaarCommand::Welcome, &sent).is_err());
    }
    world.generation = crate::GameDialect::Titanium;
    let mut entry = entered(1);
    if let WorldEvent::Entered { capabilities, .. } = &mut entry {
        capabilities.push(crate::Capability::BazaarSearching);
    }
    game(&mut world, entry);
    connection(&mut world, true, false);
    assert!(submit(&mut world, at, BazaarCommand::Welcome, &sent).is_err());
    assert_eq!(world.bazaar().status(), BazaarStatus::Idle);
    assert_eq!(sent.get(), 0);
}

#[test]
fn bazaar_received_rows_are_bounded_and_limit_provenance_is_retained() {
    let mut world = in_bazaar();
    let at = Instant::now();
    let sent = Cell::new(0);
    submit(&mut world, at, search(), &sent).unwrap();
    let BazaarEvent::Results(rows) = rows() else {
        unreachable!()
    };
    let row = rows.first().unwrap();
    receive(
        &mut world,
        at,
        BazaarEvent::Results(vec![row.clone(); crate::bazaar::MOST_ROWS + 1]),
    );
    assert_eq!(world.bazaar().rows().len(), crate::bazaar::MOST_ROWS);
    assert!(world.bazaar().limited());
    assert_eq!(world.bazaar().status(), BazaarStatus::Waiting);
    receive(&mut world, at, BazaarEvent::SearchDone);
    assert_eq!(world.bazaar().status(), BazaarStatus::Received);
    assert!(world.bazaar().limited());
    assert_eq!(sent.get(), 1);
}
