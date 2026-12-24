//! Two characters who trade with each other, and give things to an NPC.
use crate::{Actor, CURSOR, chores, player::Player};
use anyhow::{Context, Result};
use eq_client_core::{
    ClientCommand,
    exchange::TradeCommand,
    inventory::{InventorySlot, MoveQuantity},
    money::{Coin, CoinCommand, CoinPlace, CoinTransfer},
};
use std::time::{Duration, Instant};

/// Runs both sides for a while.
fn both(a: &mut Player, b: &mut Player, seconds: f32) {
    until(a, b, seconds, |_, _| false);
}

fn until(
    a: &mut Player,
    b: &mut Player,
    seconds: f32,
    mut done: impl FnMut(&Player, &Player) -> bool,
) -> bool {
    let end = Instant::now() + Duration::from_secs_f32(seconds);
    loop {
        a.pump();
        b.pump();
        if done(a, b) {
            return true;
        }
        if !a.alive() || !b.alive() || Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn open(player: &Player) -> bool {
    player
        .world
        .exchange()
        .is_some_and(|exchange| exchange.open)
}

/// Gets something onto the cursor: an item, or coins.
fn take_up(actor: &mut Actor, player: &mut Player) -> bool {
    for _ in 0..12 {
        let coins = player
            .world
            .coins_in(CoinPlace::Cursor)
            .is_some_and(|coins| !coins.is_empty());
        if coins || player.world.inventory().items().contains_key(&CURSOR) {
            return true;
        }
        if actor.dice.chance(20) {
            actor.coins(player);
        } else {
            actor.click(player);
            player.rest(0.05);
        }
    }
    false
}

/// Puts what the cursor holds into the open window.
fn put_in(actor: &mut Actor, player: &mut Player) {
    let coins = player.world.coins_in(CoinPlace::Cursor).and_then(|coins| {
        Coin::ALL
            .into_iter()
            .find(|coin| coins.of(*coin) > 0)
            .map(|coin| (coin, coins.of(coin)))
    });
    if let Some((coin, amount)) = coins {
        let transfer = CoinTransfer {
            from: CoinPlace::Cursor,
            to: CoinPlace::Trade,
            coin,
            into: coin,
            amount,
        };
        let stamp = player.stamp();
        player.send(ClientCommand::Coins(
            stamp.on(CoinCommand::Move { transfer }),
        ));
        player.world.reset_trade_acceptance();
        actor.tally.count("coins into the trade");
        player.until("", 1.5, |player| {
            player
                .world
                .coins_in(CoinPlace::Cursor)
                .is_none_or(|coins| coins.is_empty())
                .then_some(())
        });
        return;
    }
    let slots = player
        .world
        .exchange()
        .map_or(0, eq_client_core::world::Exchange::trade_slots);
    let free: Vec<InventorySlot> = (0..i32::from(slots))
        .map(|at| InventorySlot(3000 + at))
        .filter(|slot| !player.world.inventory().items().contains_key(slot))
        .collect();
    let Some(to) = actor.dice.pick(&free).copied() else {
        actor.free_hand(player);
        return;
    };
    match player.move_item(CURSOR, to, MoveQuantity::Whole) {
        Ok(()) => {
            player.world.reset_trade_acceptance();
            actor.tally.count("item into the trade");
        }
        Err(error) => {
            actor.tally.count(format!("client: trade slot: {error}"));
            actor.free_hand(player);
        }
    }
}

fn accept(player: &mut Player) {
    if player
        .world
        .exchange()
        .is_some_and(|exchange| exchange.open && !exchange.given)
    {
        let stamp = player.stamp();
        player.send(ClientCommand::Trade(stamp.on(TradeCommand::Accept)));
        player.world.give();
    }
}

fn cancel(player: &mut Player) {
    let stamp = player.stamp();
    player.send(ClientCommand::Trade(stamp.on(TradeCommand::Cancel)));
    player.world.close_trade();
}

fn offer(player: &mut Player, with_id: u16) {
    let stamp = player.stamp();
    player.send(ClientCommand::Trade(
        stamp.on(TradeCommand::Offer { with_id }),
    ));
    player.world.offer_trade(with_id);
}

/// One trade from the offer to its end.
fn trade<'t>(one: &mut Actor<'t>, a: &mut Player, two: &mut Actor<'t>, b: &mut Player) {
    if !one.free_hand(a) || !two.free_hand(b) || !take_up(one, a) {
        return;
    }
    let other = b.own();
    if a.world.spawn(other).is_none() {
        one.tally.count("does not see the other");
        both(a, b, 1.0);
        return;
    }
    one.tally.count("offered a trade");
    let before = chores::wealth(&[&one.id, &two.id]);
    offer(a, other);
    if !until(a, b, 6.0, |a, b| open(a) && open(b)) {
        one.tally.count("the trade did not open");
        a.say(&format!(
            "!! no trade: mine {:?}, theirs {:?}",
            a.world.exchange().map(|exchange| exchange.open),
            b.world.exchange().map(|exchange| exchange.open)
        ));
        if a.world.exchange().is_some() {
            cancel(a);
        }
        if b.world.exchange().is_some() {
            cancel(b);
        }
        both(a, b, 1.5);
        one.free_hand(a);
        return;
    }
    put_in(one, a);
    for _ in 0..one.dice.below(7) {
        let mine = one.dice.chance(50);
        let (actor, player) = if mine {
            (&mut *one, &mut *a)
        } else {
            (&mut *two, &mut *b)
        };
        if open(player) && actor.free_hand(player) && take_up(actor, player) {
            put_in(actor, player);
        }
        let pause = one.dice.below(400) as f32 / 1000.0;
        both(a, b, pause);
    }
    let end = one.dice.below(100);
    if end < 20 {
        one.tally.count("cancelled the trade");
        if one.dice.chance(50) {
            cancel(a);
        } else {
            cancel(b);
        }
    } else {
        if end < 40 && open(a) {
            // Something more after a click on Trade: both have to click again.
            accept(b);
            let pause = one.dice.below(300) as f32 / 1000.0;
            both(a, b, pause);
            if take_up(one, a) {
                put_in(one, a);
            }
            both(a, b, 0.3);
            one.tally.count("added after a click on Trade");
        }
        one.free_hand(a);
        two.free_hand(b);
        for round in 0..3 {
            accept(a);
            let pause = one.dice.below(500) as f32 / 1000.0;
            both(a, b, pause);
            accept(b);
            if until(a, b, 3.0, |a, b| {
                a.world.exchange().is_none() && b.world.exchange().is_none()
            }) {
                one.tally.count(format!("trade over after round {round}"));
                break;
            }
        }
    }
    if !until(a, b, 4.0, |a, b| {
        a.world.exchange().is_none() && b.world.exchange().is_none()
    }) {
        one.tally.count("the trade stayed open");
        a.say(&format!(
            "!! still open: mine {:?}, theirs {:?}",
            a.world.exchange(),
            b.world.exchange()
        ));
        one.history(a);
        two.history(b);
        one.faults += 1;
        cancel(a);
        cancel(b);
    }
    both(a, b, 1.5);
    if a.alive()
        && b.alive()
        && !chores::kept(one.name, &before, &chores::wealth(&[&one.id, &two.id]))
    {
        one.faults += 1;
        a.say("!! a trade changed what the two own together");
        one.history(a);
        two.history(b);
    }
}

/// Hands an NPC near a few things, as in the give window.
fn give(actor: &mut Actor, player: &mut Player) {
    let Some(own) = player.world.player().map(|own| own.position) else {
        return;
    };
    let npc = player
        .world
        .spawns()
        .values()
        .map(|spawn| &spawn.state)
        .filter(|spawn| {
            spawn.kind == eq_client_core::SpawnKind::Npc
                && (own.x - spawn.position.x).hypot(own.y - spawn.position.y) < 40.0
        })
        .map(|spawn| spawn.spawn_id)
        .min();
    let Some(npc) = npc else { return };
    if !actor.free_hand(player) || !take_up(actor, player) {
        return;
    }
    actor.tally.count("offered a gift");
    offer(player, npc);
    if player
        .until("", 6.0, |player| open(player).then_some(()))
        .is_none()
    {
        actor.tally.count("the gift did not open");
        if player.world.exchange().is_some() {
            cancel(player);
        }
        actor.free_hand(player);
        return;
    }
    put_in(actor, player);
    for _ in 0..actor.dice.below(4) {
        if open(player) && actor.free_hand(player) && take_up(actor, player) {
            put_in(actor, player);
        }
        player.rest(0.1);
    }
    actor.free_hand(player);
    if actor.dice.chance(25) {
        cancel(player);
    } else {
        accept(player);
    }
    player.until("", 5.0, |player| {
        player.world.exchange().is_none().then_some(())
    });
    if player.world.exchange().is_some() {
        actor.tally.count("the gift stayed open");
        player.say("!! the gift stayed open");
        actor.history(player);
        cancel(player);
    }
    player.rest(1.0);
}

pub fn play<'t>(one: &mut Actor<'t>, two: &mut Actor<'t>, end: Instant) -> Result<()> {
    one.prepare().context("prepare")?;
    two.prepare().context("prepare")?;
    let mut a = one.enter()?;
    let mut b = two.enter()?;
    both(&mut a, &mut b, 2.0);
    one.agrees(&mut a, "at the first login");
    two.agrees(&mut b, "at the first login");
    while Instant::now() < end {
        match one.dice.below(100) {
            0..=69 => {
                if one.dice.chance(50) {
                    trade(one, &mut a, two, &mut b);
                } else {
                    trade(two, &mut b, one, &mut a);
                }
            }
            70..=84 => {
                if one.dice.chance(50) {
                    give(one, &mut a);
                } else {
                    give(two, &mut b);
                }
            }
            _ => {
                for _ in 0..6 {
                    one.click(&mut a);
                    two.click(&mut b);
                    both(&mut a, &mut b, 0.1);
                }
            }
        }
        both(&mut a, &mut b, 0.5);
        for (actor, player) in [(&mut *one, &mut a), (&mut *two, &mut b)] {
            actor.complaints(player);
            if let Some(end) = player.ended.clone() {
                actor.faults += 1;
                actor.tally.count(format!("thrown out: {end}"));
                player.say("!! thrown out");
                actor.history(player);
                player.halt();
                std::thread::sleep(Duration::from_secs(15));
                *player = actor.enter()?;
                actor.agrees(player, "after being thrown out");
            } else if !actor.agrees(player, "after a trade") {
                player.camp();
                player.halt();
                *player = actor.enter()?;
                actor.agrees(player, "after a new login");
            }
        }
    }
    one.free_hand(&mut a);
    two.free_hand(&mut b);
    a.camp();
    b.camp();
    Ok(())
}
