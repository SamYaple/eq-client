//! What the player asked of a merchant, from the request to its answer.
use super::*;
use crate::{
    merchant::{MerchantAnswer, MerchantUpdate},
    world::{Asked, Goods, Request, Stage, TradeNews},
};
use eq_network_game::{
    stamp::{Admitted, Stamp},
    waits::{RequestWait, WaitState, WaitedRequest},
};

const MERCHANT: u16 = 8;

fn opened(merchant_id: u16, accepted: bool) -> WorldEvent {
    WorldEvent::Merchant(MerchantUpdate::Opened {
        merchant_id,
        accepted,
        rate: 1.0,
    })
}

fn sold(slot: i32, quantity: u32) -> WorldEvent {
    WorldEvent::Merchant(MerchantUpdate::Sold {
        slot,
        quantity,
        price: 1,
    })
}

fn bought(slot: u32, quantity: u32) -> WorldEvent {
    WorldEvent::Merchant(MerchantUpdate::Bought {
        slot,
        quantity,
        price: 1,
    })
}

fn answer(session_id: u64, event: MerchantAnswer) -> WorldEvent {
    WorldEvent::MerchantAnswer(Admitted { session_id, event })
}

/// A player at an open shop who asked for two of these goods.
fn trading(goods: Goods) -> ClientWorld {
    let mut world = admitted();
    game(&mut world, opened(MERCHANT, true));
    world.asked(
        Stamp::now(1),
        Request::Trade {
            merchant_id: MERCHANT,
            goods,
            quantity: 2,
        },
    );
    world
}

fn stage(world: &ClientWorld, kind: Asked) -> Option<Stage> {
    world.requests().get(kind).map(|waiting| waiting.stage)
}

#[test]
fn only_the_answer_to_a_trade_ends_it() {
    let (ware, carried) = (Goods::Ware(3), Goods::Carried(23));
    for (goods, news, ends) in [
        (ware, bought(3, 2), true),
        (ware, bought(3, 1), true),
        // An echo of nothing may refuse an earlier trade: the session says.
        (ware, bought(0, 0), false),
        (ware, bought(3, 0), false),
        (ware, bought(4, 2), false),
        (ware, bought(3, 3), false),
        (ware, sold(3, 2), false),
        (carried, sold(23, 2), true),
        (carried, sold(-1, 0), false),
        (carried, sold(-1, 1), false),
        (carried, sold(23, 0), false),
        (carried, sold(24, 1), false),
        (carried, bought(23, 2), false),
        (ware, WorldEvent::Merchant(MerchantUpdate::Closed), true),
        (ware, opened(MERCHANT, true), false),
        (
            ware,
            answer(
                1,
                MerchantAnswer::Refused {
                    reason: "no".into(),
                },
            ),
            true,
        ),
        (
            ware,
            answer(
                9,
                MerchantAnswer::Refused {
                    reason: "no".into(),
                },
            ),
            false,
        ),
        (
            carried,
            answer(
                1,
                MerchantAnswer::SaleHeldForSkillReply {
                    merchant_id: MERCHANT,
                },
            ),
            true,
        ),
        (
            carried,
            answer(1, MerchantAnswer::SaleHeldForSkillReply { merchant_id: 9 }),
            false,
        ),
        (
            ware,
            answer(
                1,
                MerchantAnswer::SaleHeldForSkillReply {
                    merchant_id: MERCHANT,
                },
            ),
            false,
        ),
    ] {
        let mut world = trading(goods);
        let said = format!("{goods:?} {news:?}");
        let changes = game(&mut world, news);
        assert_eq!(
            changes.merchant_trade,
            ends.then_some(TradeNews::Answered),
            "{said}"
        );
        assert_eq!(
            stage(&world, Asked::Trade),
            (!ends).then_some(Stage::Queued),
            "{said}"
        );
    }
}

#[test]
fn an_unanswered_trade_holds_nothing_back_and_can_still_be_answered() {
    let mut world = trading(Goods::Ware(3));
    let silence = || MerchantAnswer::Unanswered {
        reason: "unknown".into(),
    };
    assert_eq!(game(&mut world, answer(9, silence())).merchant_trade, None);
    assert_eq!(stage(&world, Asked::Trade), Some(Stage::Queued));
    assert_eq!(
        game(&mut world, answer(1, silence())).merchant_trade,
        Some(TradeNews::Unanswered)
    );
    assert_eq!(stage(&world, Asked::Trade), Some(Stage::Unanswered));
    assert!(!world.trade_pending());
    assert_eq!(
        game(&mut world, bought(3, 2)).merchant_trade,
        Some(TradeNews::Answered)
    );
    assert_eq!(stage(&world, Asked::Trade), None);
}

#[test]
fn a_trade_the_session_gives_up_is_over_but_not_one_made_since() {
    let settled = |session_id| {
        WorldEvent::RequestWait(Admitted {
            session_id,
            event: RequestWait {
                request: WaitedRequest::MerchantTrade,
                state: WaitState::Settled,
            },
        })
    };
    let silent = || {
        let mut world = trading(Goods::Ware(3));
        let silence = MerchantAnswer::Unanswered {
            reason: "unknown".into(),
        };
        game(&mut world, answer(1, silence));
        world
    };
    let mut world = silent();
    assert_eq!(game(&mut world, settled(9)).merchant_trade, None);
    assert_eq!(stage(&world, Asked::Trade), Some(Stage::Unanswered));
    assert_eq!(
        game(&mut world, settled(1)).merchant_trade,
        Some(TradeNews::GivenUp)
    );
    assert_eq!(stage(&world, Asked::Trade), None);

    // The word on the first trade comes while the next one waits.
    let mut world = silent();
    world.asked(
        Stamp::now(1),
        Request::Trade {
            merchant_id: MERCHANT,
            goods: Goods::Carried(23),
            quantity: 1,
        },
    );
    assert_eq!(game(&mut world, settled(1)).merchant_trade, None);
    assert!(world.trade_pending());
}

#[test]
fn a_trade_ends_with_the_shop_it_was_made_at() {
    // Another merchant, or the server's refusal of this one.
    for (merchant, accepted) in [(9, true), (MERCHANT, false)] {
        let mut world = trading(Goods::Carried(23));
        let changes = game(&mut world, opened(merchant, accepted));
        assert_eq!(changes.merchant_trade, None, "nothing answered it");
        assert_eq!(stage(&world, Asked::Trade), None);
        assert_eq!(game(&mut world, sold(23, 2)).merchant_trade, None);
    }
    // The player's own closing: the next shop can be traded with at once.
    let mut world = trading(Goods::Carried(23));
    assert!(world.busy());
    world.close_shop();
    assert_eq!(stage(&world, Asked::Trade), None);
    assert!(!world.busy());
}

#[test]
fn a_shop_asked_for_waits_until_one_opens_or_the_admission_ends() {
    let asking = |merchant_id| {
        let mut world = admitted();
        world.asked(Stamp::now(1), Request::OpenShop { merchant_id });
        world
    };
    let mut world = asking(MERCHANT);
    assert_eq!(world.opening_shop(), Some(MERCHANT));
    assert!(!world.busy(), "a merchant out of reach never answers");
    // The latest is the one that waits.
    world.asked(Stamp::now(1), Request::OpenShop { merchant_id: 9 });
    assert_eq!(world.opening_shop(), Some(9));
    assert_eq!(world.requests().iter().count(), 1);
    for accepted in [true, false] {
        let mut world = asking(9);
        game(&mut world, opened(MERCHANT, accepted));
        assert_eq!(world.opening_shop(), None, "accepted={accepted}");
    }
    let mut world = asking(MERCHANT);
    world.apply(
        &WorldUpdate::Connection(Link::Ended),
        Instant::now(),
        &NoSpells,
    );
    assert_eq!(world.opening_shop(), None);
}

#[test]
fn a_shop_keeps_the_name_its_merchant_had_when_it_opened() {
    let mut world = admitted();
    let named = |id, name: &str| SpawnState {
        name: name.into(),
        ..spawn(id)
    };
    game(
        &mut world,
        WorldEvent::Spawns(vec![
            named(MERCHANT, "Example_Trader00"),
            named(9, "Other_Trader00"),
        ]),
    );
    let name = |world: &ClientWorld| world.merchant().map(|shop| shop.name.clone());
    game(&mut world, opened(MERCHANT, true));
    assert_eq!(name(&world).as_deref(), Some("Example Trader"));
    game(&mut world, WorldEvent::Despawn(MERCHANT));
    assert_eq!(name(&world).as_deref(), Some("Example Trader"));
    // Another merchant without a close between names the window anew.
    game(&mut world, opened(9, true));
    assert_eq!(name(&world).as_deref(), Some("Other Trader"));
}
