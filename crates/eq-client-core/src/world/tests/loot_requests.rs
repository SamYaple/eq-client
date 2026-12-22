//! The core forwards local disposition; the requesting front end correlates it.
use super::*;
use eq_network_game::{loot::LootAnswer, stamp::Admitted};

#[test]
fn received_titanium_loot_close_clears_the_target_only_while_a_loot_lease_exists() {
    for generation in [
        crate::GameDialect::Titanium,
        crate::GameDialect::EqMac,
        crate::GameDialect::Rof2,
    ] {
        let mut world = admitted();
        world.carry_as(generation);
        world.select_target(Some(5));
        assert!(
            game(
                &mut world,
                WorldEvent::Loot(crate::loot::LootUpdate::Closed)
            )
            .ignored()
        );
        assert_eq!(world.target().selected, Some(5));
        world.open_loot(5);
        game(
            &mut world,
            WorldEvent::Loot(crate::loot::LootUpdate::Closed),
        );
        assert_eq!(
            world.target().selected,
            if generation == crate::GameDialect::Titanium {
                None
            } else {
                Some(5)
            }
        );
        world.select_target(Some(6));
        assert!(
            game(
                &mut world,
                WorldEvent::Loot(crate::loot::LootUpdate::Closed)
            )
            .ignored()
        );
        assert_eq!(world.target().selected, Some(6));
    }
}
use crate::loot::{LootRequest, LootRequestStatus};

#[test]
fn loot_request_results_retain_original_context_without_changing_world_authority() {
    let mut world = admitted();
    world.open_loot(9);
    let created = Instant::now();
    let loot = world.loot().cloned();
    let inventory = world.inventory().items().clone();
    let coins = world.coins().copied();
    for (created, request) in [
        (Some(created), LootRequest::Open { corpse_id: 9 }),
        (
            Some(created),
            LootRequest::Item {
                corpse_id: 9,
                own_id: 7,
                place: 13,
                auto: false,
            },
        ),
        (None, LootRequest::Close { corpse_id: 9 }),
    ] {
        for status in [
            LootRequestStatus::Sent,
            LootRequestStatus::Refused("Local refusal".into()),
        ] {
            let changes = game(
                &mut world,
                WorldEvent::LootAnswer(Admitted {
                    session_id: 1,
                    event: LootAnswer::Request {
                        created,
                        request,
                        status: status.clone(),
                    },
                }),
            );
            assert_eq!(
                changes.replies,
                [Reply::LootRequest {
                    session_id: 1,
                    created,
                    request,
                    status
                }]
            );
            assert!(
                changes.notices.is_empty(),
                "only the pending owner may present it"
            );
            assert!(!changes.inventory && !changes.trade && !changes.ignored());
            assert!(changes.reset.is_none());
            assert_eq!(world.loot(), loot.as_ref());
            assert_eq!(world.inventory().items(), &inventory);
            assert_eq!(world.coins().copied(), coins);
        }
    }
}

#[test]
fn local_loot_results_from_an_earlier_admission_or_disconnected_session_are_ignored() {
    let mut world = admitted();
    world.open_loot(9);
    let loot = world.loot().cloned();
    for (session_id, connected) in [(2, true), (1, false)] {
        world.connected = connected;
        for request in [
            LootRequest::Open { corpse_id: 9 },
            LootRequest::Close { corpse_id: 9 },
        ] {
            let changes = game(
                &mut world,
                WorldEvent::LootAnswer(Admitted {
                    session_id,
                    event: LootAnswer::Request {
                        created: None,
                        request,
                        status: LootRequestStatus::Refused("Old refusal".into()),
                    },
                }),
            );
            assert!(changes.ignored());
            assert!(changes.replies.is_empty() && changes.notices.is_empty());
            assert_eq!(world.loot(), loot.as_ref());
        }
    }
}
