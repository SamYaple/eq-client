use super::*;
use crate::{
    WorldEvent, WorldUpdate,
    world::{NoSpells, Stage},
};
use eq_network_game::{
    purchases::PurchaseAnswer,
    stamp::{Admitted, Stamp},
};

const RANK: Action = Action::TrainLeadership {
    ability: 0,
    rank: 1,
    cost: 2,
};
const ITEM: Action = Action::BuyAdventure {
    merchant: 9,
    revision: 1,
    item: 42,
    cost: 3,
};

/// A world in admission 1 whose player bought this at `now`.
fn buying(action: Action, now: Instant) -> ClientWorld {
    let mut world = ClientWorld {
        session_id: Some(1),
        ..ClientWorld::default()
    };
    ask(&mut world, action, now);
    world
}

fn ask(world: &mut ClientWorld, action: Action, now: Instant) {
    let after = world.point_purchases().outcome.as_ref().map(|(at, _)| *at);
    world.asked(
        Stamp {
            session_id: 1,
            created: now,
        },
        Request::Purchase {
            purchase: Purchase::Points(action),
            after,
        },
    );
}

fn result(world: &mut ClientWorld, update: Update) {
    let update = WorldUpdate::Game(WorldEvent::PurchaseAnswer(Admitted {
        session_id: 1,
        event: PurchaseAnswer::Points { update },
    }));
    world.apply(&update, Instant::now(), &NoSpells);
}

const fn led(ability: u8, rank: u8) -> Update {
    Update::LeadershipRank {
        ability,
        rank,
        remaining: 0,
    }
}

#[test]
fn only_the_result_of_the_purchase_ends_it() {
    let now = Instant::now();
    for (action, update, end) in [
        (RANK, led(0, 2), Some(PurchaseEnd::Led)),
        (RANK, led(0, 3), None),
        (RANK, led(1, 2), None),
        (RANK, Update::AdventureReceived(42), None),
        (
            ITEM,
            Update::AdventureReceived(42),
            Some(PurchaseEnd::Delivered),
        ),
        (ITEM, Update::AdventureReceived(43), None),
        (
            ITEM,
            Update::Refused(ITEM, "Too dear".into()),
            Some(PurchaseEnd::Refused("Too dear".into())),
        ),
        (ITEM, Update::Refused(RANK, "Too dear".into()), None),
        (ITEM, Update::NoAnswer(ITEM), Some(PurchaseEnd::Unknown)),
        (ITEM, Update::NoAnswer(RANK), None),
    ] {
        let mut world = buying(action, now);
        assert_eq!(world.take_purchase_end(now), None);
        let said = format!("{action:?} {update:?}");
        result(&mut world, update);
        let ends = end.is_some();
        assert_eq!(
            world.take_purchase_end(now),
            end.map(|end| (Purchase::Points(action), end)),
            "{said}"
        );
        assert_eq!(world.take_purchase_end(now), None, "{said}: once");
        assert_eq!(world.requests().get(Asked::Purchase).is_none(), ends);
    }
}

#[test]
fn a_result_from_before_the_purchase_does_not_answer_it() {
    let now = Instant::now();
    let mut world = buying(RANK, now);
    result(&mut world, led(0, 2));
    assert!(world.take_purchase_end(now).is_some());
    ask(&mut world, RANK, now);
    assert_eq!(world.take_purchase_end(now), None);
}

#[test]
fn silence_ends_a_purchase_after_five_seconds_and_leaving_the_world_at_once() {
    let now = Instant::now();
    let mut world = buying(ITEM, now);
    let waiting = world.requests().get(Asked::Purchase).unwrap();
    assert_eq!(waiting.stage, Stage::Queued);
    assert!(!world.busy());
    assert_eq!(
        world.take_purchase_end(now + Duration::from_millis(4_999)),
        None
    );
    assert_eq!(
        world.take_purchase_end(now + PURCHASE_WAIT),
        Some((Purchase::Points(ITEM), PurchaseEnd::Unknown))
    );
    let mut world = buying(ITEM, now);
    let camped = WorldUpdate::Game(WorldEvent::Camp(crate::CampStatus::Camped));
    world.apply(&camped, now, &NoSpells);
    assert!(world.requests().get(Asked::Purchase).is_none());
    assert_eq!(world.take_purchase_end(now + PURCHASE_WAIT), None);
}
