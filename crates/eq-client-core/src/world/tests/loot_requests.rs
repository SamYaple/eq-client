//! What the player asked of a corpse, from the request to its answer.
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
use crate::inventory::{InventoryItem, InventorySlot, InventoryUpdate};
use crate::loot::{LootRequest, LootRequestStatus, LootResponse, LootUpdate};
use eq_network_game::stamp::Stamp;
use std::time::Duration;

const TAKE: LootRequest = LootRequest::Item {
    corpse_id: 9,
    own_id: 7,
    place: 13,
    auto: false,
};

/// The session's local result for a loot request made at this moment.
fn result(request: LootRequest, created: Option<Instant>, status: LootRequestStatus) -> WorldEvent {
    WorldEvent::LootAnswer(Admitted {
        session_id: 1,
        event: LootAnswer::Request {
            created,
            request,
            status,
        },
    })
}

fn refused() -> LootRequestStatus {
    LootRequestStatus::Refused("Local refusal".into())
}

/// A world whose player asked to open corpse 9 and for an item on it.
fn asking() -> (ClientWorld, Stamp) {
    let mut world = admitted();
    let stamp = Stamp::now(1);
    world.asked(stamp, Request::OpenCorpse { corpse_id: 9 });
    world.asked(
        stamp,
        Request::TakeLoot {
            corpse_id: 9,
            own_id: 7,
            place: 13,
            auto: false,
        },
    );
    (world, stamp)
}

fn waiting(world: &ClientWorld) -> Vec<(Asked, Stage)> {
    world
        .requests()
        .iter()
        .map(|waiting| (waiting.request.kind(), waiting.stage))
        .collect()
}

#[test]
fn a_loot_result_nothing_waits_on_changes_nothing() {
    let mut world = admitted();
    world.open_loot(9);
    let created = Instant::now();
    let loot = world.loot().cloned();
    let inventory = world.inventory().items().clone();
    let coins = world.coins().copied();
    for (created, request) in [
        (Some(created), LootRequest::Open { corpse_id: 9 }),
        (Some(created), TAKE),
        (None, LootRequest::Close { corpse_id: 9 }),
    ] {
        for status in [LootRequestStatus::Sent, refused()] {
            let changes = game(&mut world, result(request, created, status.clone()));
            // A close has nothing waiting, so its refusal is only said.
            let said = status != LootRequestStatus::Sent && created.is_none();
            assert_eq!(
                changes.replies,
                said.then(|| Reply::LootRefused {
                    request,
                    reason: "Local refusal".into()
                })
                .into_iter()
                .collect::<Vec<_>>()
            );
            assert!(changes.notices.is_empty(), "only the front end presents it");
            assert!(!changes.inventory && !changes.trade && !changes.ignored());
            assert!(changes.reset.is_none());
            assert_eq!(world.loot(), loot.as_ref());
            assert_eq!(world.inventory().items(), &inventory);
            assert_eq!(world.coins().copied(), coins);
        }
    }
}

#[test]
fn a_request_sent_waits_for_the_server_and_can_no_longer_be_refused_here() {
    let (mut world, stamp) = asking();
    let queued = [(Asked::Corpse, Stage::Queued), (Asked::Loot, Stage::Queued)];
    assert_eq!(waiting(&world), queued);
    game(
        &mut world,
        result(TAKE, Some(stamp.created), LootRequestStatus::Sent),
    );
    assert_eq!(
        waiting(&world),
        [
            (Asked::Corpse, Stage::Queued),
            (Asked::Loot, Stage::Submitted)
        ]
    );
    let late = game(&mut world, result(TAKE, Some(stamp.created), refused()));
    assert_eq!(late.replies, []);
    assert_eq!(waiting(&world).len(), 2);
    // Another place's answer is not this request's.
    let taken = |place| {
        WorldEvent::Loot(LootUpdate::Taken {
            place,
            accepted: true,
        })
    };
    game(&mut world, taken(12));
    assert_eq!(waiting(&world).len(), 2);
    game(&mut world, taken(13));
    assert_eq!(waiting(&world), [(Asked::Corpse, Stage::Queued)]);
}

#[test]
fn a_refused_opening_closes_the_corpse_and_a_refused_item_leaves_it_open() {
    let (mut world, stamp) = asking();
    let created = Some(stamp.created);
    let changes = game(&mut world, result(TAKE, created, refused()));
    assert_eq!(changes.replies.len(), 1);
    assert_eq!(waiting(&world), [(Asked::Corpse, Stage::Queued)]);
    assert!(world.loot().is_some());
    let opening = LootRequest::Open { corpse_id: 9 };
    let changes = game(&mut world, result(opening, created, refused()));
    assert_eq!(changes.replies.len(), 1);
    assert!(world.loot().is_none());
    assert_eq!(waiting(&world), []);
    // Said once.
    let changes = game(&mut world, result(opening, created, refused()));
    assert_eq!(changes.replies, []);
}

/// Something that closes the open corpse.
type Ending = fn(&mut ClientWorld);

/// Nothing asked of a corpse outlives it, whatever closes it.
#[test]
fn every_way_a_corpse_closes_lets_go_of_what_was_asked_of_it() {
    let endings: [(&str, Ending); 8] = [
        ("the player", ClientWorld::close_loot),
        ("opening another", |world| world.open_loot(10)),
        ("opening the same one again", |world| world.open_loot(9)),
        ("the server", |world| {
            game(world, WorldEvent::Loot(LootUpdate::Closed));
        }),
        ("a refusal", |world| {
            game(
                world,
                WorldEvent::Loot(LootUpdate::Opened {
                    response: LootResponse::TooFar,
                    coins: Coins::default(),
                }),
            );
        }),
        ("the next zone", |world| {
            game(world, entered(2));
        }),
        ("the session's end", |world| {
            world.apply(
                &WorldUpdate::Connection(Link::Ended),
                Instant::now(),
                &NoSpells,
            );
        }),
        ("a new session", ClientWorld::restart),
    ];
    for (what, end) in endings {
        let (mut world, _) = asking();
        assert_eq!(waiting(&world).len(), 2);
        end(&mut world);
        assert!(waiting(&world).is_empty(), "{what}");
    }
}

#[test]
fn the_servers_word_on_the_opening_ends_it_and_leaves_the_item_on_its_way() {
    let (mut world, _) = asking();
    game(
        &mut world,
        WorldEvent::Loot(LootUpdate::Opened {
            response: LootResponse::Normal,
            coins: Coins::default(),
        }),
    );
    assert_eq!(waiting(&world), [(Asked::Loot, Stage::Queued)]);
    assert!(world.busy(), "the corpse is still open");
}

#[test]
fn an_opened_corpse_keeps_the_name_the_player_saw() {
    let mut world = admitted();
    let mut corpse = spawn(9);
    corpse.name = "a_rat's_corpse000".into();
    game(&mut world, WorldEvent::Spawns(vec![corpse]));
    world.open_loot(9);
    assert_eq!(world.loot().unwrap().name, "a rat's corpse");
    game(&mut world, WorldEvent::Despawn(9));
    assert_eq!(world.loot().unwrap().name, "a rat's corpse");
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

/// An item of this kind, and how many are in it.
fn stack(slot: InventorySlot, id: u32, count: Option<u32>) -> InventoryItem {
    let mut item = chest();
    item.slot = slot;
    item.details.id = id;
    item.stack_count = count;
    item
}

/// A world that asked for the only item on corpse 9, with this inventory.
fn asked_for(looted: InventoryItem, held: Vec<InventoryItem>) -> ClientWorld {
    let mut world = admitted();
    inventory(&mut world, InventoryUpdate::Snapshot(held));
    world.open_loot(9);
    game(
        &mut world,
        WorldEvent::Loot(LootUpdate::Item {
            place: 0,
            item: Box::new(looted),
        }),
    );
    world.asked(
        Stamp::now(1),
        Request::TakeLoot {
            corpse_id: 9,
            own_id: 7,
            place: 0,
            auto: true,
        },
    );
    world
}

fn inventory(world: &mut ClientWorld, update: InventoryUpdate) {
    game(world, WorldEvent::Inventory(update));
}

fn grant(world: &mut ClientWorld) {
    game(
        world,
        WorldEvent::Loot(LootUpdate::Taken {
            place: 0,
            accepted: true,
        }),
    );
}

const PACK: InventorySlot = InventorySlot(22);
const ARRIVING: [(Asked, Stage); 1] = [(Asked::Loot, Stage::Arriving)];

#[test]
fn a_granted_item_is_on_its_way_until_the_inventory_holds_it() {
    for slot in [InventorySlot::CURSOR, PACK] {
        let mut world = asked_for(stack(PACK, 50, None), Vec::new());
        grant(&mut world);
        assert!(world.loot().unwrap().items.is_empty());
        assert_eq!(waiting(&world), ARRIVING);
        // Something else that arrives is not it.
        let other = stack(InventorySlot(23), 51, None);
        inventory(&mut world, InventoryUpdate::Set(vec![other]));
        assert_eq!(waiting(&world), ARRIVING);
        let item = stack(slot, 50, None);
        inventory(&mut world, InventoryUpdate::Set(vec![item]));
        assert_eq!(waiting(&world), []);
    }
}

#[test]
fn an_item_that_arrives_before_its_grant_is_not_waited_for_again() {
    let mut world = asked_for(stack(PACK, 50, None), Vec::new());
    let item = stack(PACK, 50, None);
    inventory(&mut world, InventoryUpdate::Set(vec![item]));
    assert_eq!(waiting(&world), [(Asked::Loot, Stage::Queued)]);
    grant(&mut world);
    assert_eq!(waiting(&world), []);
}

/// The server fills the stack in the pack, then puts the rest on the cursor.
#[test]
fn a_stack_put_in_two_places_has_arrived_with_its_last_unit() {
    let held = stack(PACK, 50, Some(18));
    let mut world = asked_for(stack(PACK, 50, Some(5)), vec![held]);
    grant(&mut world);
    let filled = stack(PACK, 50, Some(20));
    inventory(&mut world, InventoryUpdate::Set(vec![filled]));
    assert_eq!(waiting(&world), ARRIVING);
    let rest = stack(InventorySlot::CURSOR, 50, Some(3));
    inventory(&mut world, InventoryUpdate::Set(vec![rest]));
    assert_eq!(waiting(&world), []);
}

#[test]
fn an_item_that_never_arrives_is_waited_for_only_so_long() {
    let mut world = asked_for(stack(PACK, 50, None), Vec::new());
    grant(&mut world);
    let granted = Instant::now();
    world.tick(granted + Duration::from_secs(1), &NoSpells);
    assert_eq!(waiting(&world), ARRIVING);
    world.tick(granted + Duration::from_secs(3), &NoSpells);
    assert_eq!(waiting(&world), []);
}

/// The server ends the loot for an item request too soon after the last, so
/// an item that arrives at once still holds the next one back that long.
#[test]
fn the_next_item_waits_out_the_servers_pause() {
    let rules = eq_network_game::server_rules::Server::Takp.rules();
    let pause = rules.loot_item_pace.value.unwrap();
    let mut world = asked_for(stack(PACK, 50, None), Vec::new());
    world.play_by(rules);
    let sent = Instant::now();
    let request = LootRequest::Item {
        corpse_id: 9,
        own_id: 7,
        place: 0,
        auto: true,
    };
    let created = world
        .requests()
        .get(Asked::Loot)
        .map(|waiting| waiting.stamp.created);
    let item = stack(PACK, 50, None);
    for event in [
        result(request, created, LootRequestStatus::Sent),
        WorldEvent::Loot(LootUpdate::Taken {
            place: 0,
            accepted: true,
        }),
        WorldEvent::Inventory(InventoryUpdate::Set(vec![item])),
    ] {
        world.apply(&WorldUpdate::Game(event), sent, &NoSpells);
    }
    assert_eq!(world.inventory().items().len(), 1);
    world.tick(sent + pause / 2, &NoSpells);
    assert_eq!(waiting(&world), ARRIVING);
    world.tick(sent + pause, &NoSpells);
    assert_eq!(waiting(&world), []);
}
