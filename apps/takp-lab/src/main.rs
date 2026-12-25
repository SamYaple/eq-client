//! Plays a private TAKP server on this machine: characters with random
//! belongings make a player's clicks at random, and what the client then
//! shows is compared with what the server has stored.
mod arrivals;
mod chores;
mod gear;
mod goods;
mod pairs;
mod parties;
mod player;
mod rough;
mod skills;
mod spells;
mod study;
mod taken;
mod tour;
mod walks;

use anyhow::{Context, Result, bail};
use eq_client_core::{
    ClientCommand,
    creation::NewCharacter,
    inventory::{InventoryItem, InventorySlot, MoveQuantity},
    merchant::MerchantCommand,
    money::{Coin, CoinCommand, CoinPlace, CoinTransfer},
    world::{Goods, Request, holds_items},
};
use player::{Dice, Player, clock, sql};
use std::{
    collections::BTreeMap,
    num::NonZeroU32,
    sync::{
        Arc, Mutex,
        mpsc::{Sender, channel},
    },
    time::{Duration, Instant},
};

const CURSOR: InventorySlot = InventorySlot::CURSOR;

/// Name, race, class, and the stat that takes the free points.
const CAST: [(&str, u32, u32, usize); 15] = [
    // The game master.
    ("Labhelpa", 1, 1, 0),
    ("Labwara", 1, 1, 0),
    ("Labcleri", 1, 2, 6),
    ("Labpala", 5, 3, 0),
    ("Labrange", 7, 4, 0),
    ("Labdrui", 11, 6, 6),
    ("Labmonka", 1, 7, 0),
    ("Labbarda", 7, 8, 2),
    ("Labrogu", 12, 9, 0),
    ("Labwiza", 3, 12, 5),
    ("Labenche", 5, 14, 5),
    ("Labbeas", 130, 15, 0),
    ("Labmagi", 12, 13, 5),
    ("Labshama", 2, 10, 6),
    ("Labogre", 8, 1, 0),
];

#[derive(Default)]
pub struct Tally(BTreeMap<String, usize>);

impl Tally {
    fn count(&mut self, what: impl Into<String>) {
        *self.0.entry(what.into()).or_default() += 1;
    }
}

/// The library's slot for a slot number in the server's table.
const fn slot_of(stored: i32) -> i32 {
    match stored {
        0 => 30,
        250..=339 | 2030..=2109 => stored + 1,
        _ => stored,
    }
}

/// What the server has stored for a character, by the library's slots.
/// Rows in a bag's places where no bag is, or past its size, are left over:
/// the server keeps them when a bag gives its slot to something else, and
/// passes over them at the next login.
fn stored(id: &str) -> BTreeMap<i32, String> {
    holds(id)
        .into_iter()
        .map(|(slot, item, charges)| (slot, format!("{item} x{charges}")))
        .collect()
}

/// The same as slots, items and charges.
fn holds(id: &str) -> Vec<(i32, u32, i64)> {
    let rows: Vec<(i32, u32, i64, i32)> = sql(&format!(
        "SELECT ci.slotid,ci.itemid,ci.charges,IF(i.itemclass=1,i.bagslots,0) \
         FROM character_inventory ci LEFT JOIN items i ON i.id=ci.itemid \
         WHERE ci.id={id} ORDER BY ci.slotid"
    ))
    .lines()
    .filter_map(|line| {
        let mut cells = line.split('\t');
        Some((
            slot_of(cells.next()?.parse().ok()?),
            cells.next()?.parse().ok()?,
            cells.next()?.parse().ok()?,
            cells.next()?.parse().unwrap_or(0),
        ))
    })
    .collect();
    let bags: BTreeMap<i32, i32> = rows.iter().map(|(slot, .., size)| (*slot, *size)).collect();
    rows.into_iter()
        .filter(|(slot, ..)| {
            InventorySlot(*slot).parent().is_none_or(|(parent, cell)| {
                bags.get(&parent.0)
                    .is_some_and(|size| *size > 0 && i32::from(cell) < 10)
            })
        })
        .map(|(slot, item, charges, _)| (slot, item, charges))
        .collect()
}

/// What the client shows, in the same words.
fn shown(player: &Player) -> BTreeMap<i32, String> {
    let told = |item: &InventoryItem| {
        format!(
            "{} x{}",
            item.details.id,
            item.stack_count.map_or(item.charges, |count| count as i32)
        )
    };
    let inventory = player.world.inventory();
    let mut all: BTreeMap<i32, String> = inventory
        .items()
        .iter()
        .map(|(slot, item)| (slot.0, told(item)))
        .collect();
    for (at, group) in inventory.queued().enumerate() {
        if let Some(item) = group.first() {
            all.insert(8001 + at as i32, told(item));
        }
    }
    all
}

/// The purse, the bank and the cursor as the server stored them.
fn stored_coins(id: &str) -> String {
    sql(&format!(
        "SELECT platinum,gold,silver,copper,platinum_bank,gold_bank,silver_bank,copper_bank,\
         platinum_cursor,gold_cursor,silver_cursor,copper_cursor FROM character_currency WHERE id={id}"
    ))
}

fn shown_coins(player: &Player) -> String {
    let mut all = Vec::new();
    for place in [CoinPlace::Purse, CoinPlace::Bank, CoinPlace::Cursor] {
        for coin in Coin::ALL {
            all.push(
                player
                    .world
                    .coins_in(place)
                    .map_or("?".to_owned(), |coins| coins.of(coin).to_string()),
            );
        }
    }
    all.join("\t")
}

pub struct Actor<'a> {
    account: String,
    name: &'static str,
    id: String,
    race: u32,
    class: u32,
    stat: usize,
    dice: Dice,
    tally: Tally,
    faults: usize,
    table: &'a [goods::Item],
    /// The level this class learns each known spell at.
    levels: BTreeMap<u32, u8>,
    /// Places of the book a spell was deleted from.
    deleted: std::collections::BTreeSet<u16>,
    /// The set scenes this one plays first.
    scenes: &'static [usize],
}

impl Actor<'_> {
    /// Makes the account and the character, and gives them their things.
    fn prepare(&mut self) -> Result<()> {
        // The server makes an unknown account and refuses it once.
        let mut first = Player::login(&self.account, self.name)?;
        first.until("the refusal", 30.0, |player| player.ended.clone());
        first.stop();
        let choice = sql(&format!(
            "SELECT deity,start_zone FROM char_create_combinations WHERE race={} AND class={} LIMIT 1",
            self.race, self.class
        ));
        let mut cells = choice.split('\t').map(str::parse::<u32>);
        let (Some(Ok(deity)), Some(Ok(start))) = (cells.next(), cells.next()) else {
            bail!(
                "no way to create race {} class {}: {choice}",
                self.race,
                self.class
            );
        };
        let character = NewCharacter::with_points_in(
            self.name,
            (self.race, self.class, 0),
            (deity, start),
            self.stat,
        )?;
        let mut player = Player::login(&self.account, self.name)?;
        player.select(Some(character), false)?;
        player.stop();
        self.id = sql(&format!(
            "SELECT id FROM character_data WHERE name='{}'",
            self.name
        ));
        let id = &self.id;
        println!(
            "== {} is character {id}; first things: {}",
            self.name,
            sql(&format!(
                "SELECT GROUP_CONCAT(CONCAT(slotid,':',itemid,'x',charges)) FROM character_inventory WHERE id={id}"
            ))
        );
        // The dressers rise from the first level.
        let level = if self.scenes.contains(&7) { 1 } else { 60 };
        // What level 60 asks for (`Client::GetEXPForLevel`), or the server
        // corrects it and disconnects the character.
        let experience = i64::from(level == 60)
            * (205_379
                * 3
                * match self.race {
                    2 => 1_050,
                    9 | 128 => 1_200,
                    10 => 1_150,
                    11 => 950,
                    _ => 1_000,
                }
                + 1_000_000);
        // Between a banker and a merchant in North Freeport.
        sql(&format!(
            "UPDATE character_data SET zone_id=8,x=-237,y=-43,z=4,heading=0,level={level},level2={level},\
             exp={experience},\
             cur_hp=2000,mana=2000,str=200,hunger_level=6000,thirst_level=6000,firstlogon=0 WHERE id={id}"
        ));
        sql(&format!(
            "REPLACE INTO character_bind (id,is_home,zone_id,x,y,z,heading) VALUES \
             ({id},0,8,-237,-43,4,0),({id},1,8,-237,-43,4,0)"
        ));
        sql(&format!(
            "REPLACE INTO character_currency (id,platinum,gold,silver,copper,platinum_bank,\
             gold_bank,silver_bank,copper_bank) VALUES ({id},900,75,64,53,412,31,22,13)"
        ));
        sql(&format!(
            "REPLACE INTO character_skills (id,skill_id,value) VALUES ({id},22,200)"
        ));
        let load = goods::Load::draw(self.table, self.race, self.class, &mut self.dice);
        println!("== {} is given {} things", self.name, load.rows.len());
        load.store(id);
        // The whole client plays without the scenes.
        let scenes = std::env::var_os("LAB_PREPARE").is_none();
        if scenes && self.scenes.contains(&3) {
            taken::lay_out_kit(id);
        }
        if scenes && self.scenes.contains(&8) {
            taken::fill_up(id);
        }
        self.learn();
        if !scenes {
            for at in 0..3 {
                self.lay_corpse(at);
            }
        }
        Ok(())
    }

    /// Leaves a corpse of this character's in the zone, before the zone
    /// starts, with as much on it as somebody carries.
    fn lay_corpse(&mut self, at: i32) {
        let load = goods::Load::draw(self.table, self.race, self.class, &mut self.dice);
        let (id, name, x) = (&self.id, self.name, -240 + 3 * at);
        sql(&format!(
            "INSERT INTO character_corpses (charid,charname,zone_id,x,y,z,heading,time_of_death,\
             size,level,race,class,copper,silver,gold,platinum) VALUES \
             ({id},'{name}',8,{x},-40,4,0,NOW(),6,60,{},{},7,6,5,4)",
            self.race, self.class
        ));
        let corpse = sql(&format!(
            "SELECT MAX(id) FROM character_corpses WHERE charid={id}"
        ));
        let rows: Vec<String> = load
            .rows
            .iter()
            .filter(|(slot, ..)| *slot < 2000)
            .map(|(slot, item, charges)| format!("({corpse},{slot},{item},{charges})"))
            .collect();
        println!("== {name}: corpse {corpse} holds {} things", rows.len());
        sql(&format!(
            "INSERT INTO character_corpse_items (corpse_id,equip_slot,item_id,charges) VALUES {}",
            rows.join(",")
        ));
    }

    /// Whether the client shows what the server has stored; tells what does
    /// not agree.
    fn agrees(&mut self, player: &mut Player, when: &str) -> bool {
        // The server stores a move as it makes it; the client files one as
        // settled two seconds after it.
        player.until("", 6.0, |player| {
            (!player.world.inventory_moves_pending()).then_some(())
        });
        player.rest(0.7);
        for attempt in 0..3 {
            if !player.alive() {
                return true;
            }
            let (server, client) = (stored(&self.id), shown(player));
            let (purse, wallet) = (stored_coins(&self.id), shown_coins(player));
            if server == client && purse == wallet {
                self.tally.count(format!("agreed {when}"));
                return true;
            }
            if attempt < 2 {
                player.rest(1.5);
                continue;
            }
            self.faults += 1;
            player.say(&format!("!! DIFFERENT {when}"));
            let keys: std::collections::BTreeSet<_> =
                server.keys().chain(client.keys()).copied().collect();
            for key in keys {
                if server.get(&key) != client.get(&key) {
                    println!(
                        "   {} slot {key}: client {:?}, server {:?}",
                        self.name,
                        client.get(&key),
                        server.get(&key)
                    );
                }
            }
            if purse != wallet {
                println!("   {} coins: client {wallet}, server {purse}", self.name);
            }
            self.history(player);
        }
        false
    }

    fn history(&self, player: &Player) {
        for line in &player.asked {
            println!("   {} did {line}", self.name);
        }
    }

    /// Every place a click can put something down in now.
    fn places(player: &Player) -> Vec<InventorySlot> {
        let items = player.world.inventory().items();
        let mut all: Vec<InventorySlot> = (1..=29).map(InventorySlot).collect();
        let bank = player.world.banker_in_reach().is_some();
        if bank {
            all.extend((2000..=2007).map(InventorySlot));
        }
        for parent in (22..=29).chain(if bank { 2000..=2007 } else { 1..=0 }) {
            if let Some(bag) = items.get(&InventorySlot(parent)) {
                all.extend((0..bag.bag_slots).filter_map(|cell| bag.slot.child(cell)));
            }
        }
        all
    }

    /// One click in the inventory or the bank, as the window makes it.
    fn click(&mut self, player: &mut Player) {
        let (from, to, quantity) = {
            let inventory = player.world.inventory();
            if !inventory.received() || inventory.stale() {
                self.tally.count("waited for the inventory");
                player.rest(0.2);
                return;
            }
            let items = inventory.items();
            if let Some(item) = items.get(&CURSOR) {
                let places = Self::places(player);
                let wanted = self.dice.below(100);
                let fitting: Vec<InventorySlot> = places
                    .iter()
                    .copied()
                    .filter(|place| match wanted {
                        0..=29 => place.is_equipment() && item.details.slots >> place.0 & 1 == 1,
                        30..=49 => {
                            item.stack_count.is_some()
                                && items
                                    .get(place)
                                    .is_some_and(|other| other.details.id == item.details.id)
                        }
                        50..=79 => !place.is_equipment() && !items.contains_key(place),
                        _ => true,
                    })
                    .collect();
                let from = if fitting.is_empty() {
                    &places
                } else {
                    &fitting
                };
                let Some(to) = self.dice.pick(from).copied() else {
                    return;
                };
                let quantity = match items.get(&to) {
                    Some(other)
                        if other.details.id == item.details.id && item.stack_count.is_some() =>
                    {
                        let free = other
                            .rules
                            .stack_size
                            .saturating_sub(other.stack_count.unwrap_or(0));
                        match NonZeroU32::new(item.stack_count.unwrap_or(0).min(free)) {
                            Some(count) => MoveQuantity::Count(count),
                            None => return,
                        }
                    }
                    _ => MoveQuantity::Whole,
                };
                (CURSOR, to, quantity)
            } else {
                let bank = player.world.banker_in_reach().is_some();
                let held: Vec<&InventoryItem> = items
                    .values()
                    .filter(|item| {
                        item.slot.is_equipment()
                            || item.slot.is_carried()
                            || (bank && item.slot.is_personal_bank())
                    })
                    .collect();
                let Some(item) = self.dice.pick(&held) else {
                    return;
                };
                let count = item.stack_count.unwrap_or(1);
                let quantity = if count > 1 && self.dice.chance(45) {
                    NonZeroU32::new(1 + self.dice.below(count as usize) as u32)
                        .map_or(MoveQuantity::Whole, MoveQuantity::Count)
                } else {
                    MoveQuantity::Whole
                };
                (item.slot, CURSOR, quantity)
            }
        };
        match player.move_item(from, to, quantity) {
            Ok(()) => self.tally.count("moved"),
            Err(error) => self.tally.count(format!("client: {error}")),
        }
    }

    /// One click on a coin box, or the bank's Change.
    fn coins(&mut self, player: &mut Player) {
        let bank = player.world.banker_in_reach().is_some();
        let held = player.world.coins_in(CoinPlace::Cursor).and_then(|coins| {
            Coin::ALL
                .into_iter()
                .find(|coin| coins.of(*coin) > 0)
                .map(|coin| (coin, coins.of(coin)))
        });
        let place = if bank && self.dice.chance(50) {
            CoinPlace::Bank
        } else {
            CoinPlace::Purse
        };
        let kind = Coin::ALL[self.dice.below(4)];
        let transfer = if let Some((coin, amount)) = held {
            CoinTransfer {
                from: CoinPlace::Cursor,
                to: place,
                coin,
                into: kind,
                amount,
            }
        } else {
            if bank && self.dice.chance(8) {
                let stamp = player.stamp();
                player.send(ClientCommand::Coins(stamp.on(CoinCommand::Change)));
                self.tally.count("changed coins");
                player.rest(1.2);
                return;
            }
            let most = player
                .world
                .coins_in(place)
                .map_or(0, |coins| coins.of(kind));
            if most == 0 {
                return;
            }
            CoinTransfer {
                from: place,
                to: CoinPlace::Cursor,
                coin: kind,
                into: kind,
                amount: 1 + self.dice.below(most as usize) as u32,
            }
        };
        let before = shown_coins(player);
        let stamp = player.stamp();
        player.send(ClientCommand::Coins(
            stamp.on(CoinCommand::Move { transfer }),
        ));
        self.tally.count("moved coins");
        if player
            .until("", 1.5, |player| {
                (shown_coins(player) != before).then_some(())
            })
            .is_none()
        {
            self.tally.count("coins stayed");
        }
    }

    /// Opens the shop beside, buys and sells a few things, and closes it.
    fn shop(&mut self, player: &mut Player) {
        let Some(merchant_id) = self.open_shop(player) else {
            return;
        };
        let own_id = player.own();
        for _ in 0..1 + self.dice.below(5) {
            let rate = player.world.merchant().map_or(1.0, |open| open.rate);
            let goods = if self.dice.chance(50) {
                let stock: Vec<u32> = player
                    .world
                    .merchant()
                    .map(|open| open.stock.keys().copied().collect())
                    .unwrap_or_default();
                self.dice.pick(&stock).map(|slot| Goods::Ware(*slot))
            } else {
                let items = player.world.inventory().items();
                let held: Vec<i32> = items
                    .values()
                    .filter(|item| {
                        item.slot.is_carried()
                            && !eq_client_core::no_drop::is_no_drop(item)
                            && !holds_items(item, items)
                    })
                    .map(|item| item.slot.0)
                    .collect();
                self.dice.pick(&held).map(|slot| Goods::Carried(*slot))
            };
            let Some(goods) = goods else { continue };
            let limit = player.world.trade_limit(goods, |price| {
                (f64::from(price) * f64::from(rate)).ceil() as u32
            });
            let limit = match limit {
                Ok(limit) => limit,
                Err(refused) => {
                    self.tally.count(format!("client: trade {refused:?}"));
                    continue;
                }
            };
            let quantity = 1 + self.dice.below(limit as usize) as u32;
            let command = match goods {
                Goods::Ware(slot) => MerchantCommand::Buy {
                    merchant_id,
                    own_id,
                    slot,
                    quantity,
                },
                Goods::Carried(slot) => MerchantCommand::Sell {
                    merchant_id,
                    own_id,
                    slot,
                    quantity,
                },
            };
            let stamp = player.stamp();
            player.send(ClientCommand::Merchant(stamp.on(command)));
            player.world.asked(
                stamp,
                Request::Trade {
                    merchant_id,
                    goods,
                    quantity,
                },
            );
            self.tally.count(match goods {
                Goods::Ware(_) => "bought",
                Goods::Carried(_) => "sold",
            });
            if player
                .until("", 8.0, |player| {
                    (!player.world.trade_pending()).then_some(())
                })
                .is_none()
            {
                self.tally.count("a trade stayed pending");
                player.say("!! a trade stayed pending");
                self.history(player);
                break;
            }
            player.rest(0.2);
        }
        Self::close_shop(player, merchant_id);
    }

    /// Puts down whatever the cursor holds.
    fn free_hand(&mut self, player: &mut Player) -> bool {
        for _ in 0..60 {
            if !player.alive() {
                return false;
            }
            let coins = player
                .world
                .coins_in(CoinPlace::Cursor)
                .is_some_and(|coins| !coins.is_empty());
            if coins {
                self.coins(player);
            } else if player.world.inventory().items().contains_key(&CURSOR) {
                self.click(player);
                player.rest(0.1);
            } else {
                return true;
            }
        }
        self.tally.count("the hand stayed full");
        false
    }

    /// Whether the server complained in the chat since the last look.
    fn complaints(&mut self, player: &mut Player) -> bool {
        let lines = std::mem::take(&mut player.chat);
        let mut any = false;
        for line in lines {
            if [
                "esynchron",
                "llegal use",
                "not a GM",
                "Could not",
                "Error",
                "esync",
            ]
            .iter()
            .any(|sign| line.contains(sign))
            {
                any = true;
                self.tally.count(format!("server: {line}"));
            }
        }
        if any {
            self.faults += 1;
            player.say("!! the server complained");
            self.history(player);
            player.asked.clear();
            player.rest(2.5);
        }
        any
    }

    fn enter(&self) -> Result<Player> {
        for attempt in 1..=4 {
            let mut player = Player::login(&self.account, self.name)?;
            match player.select(None, true) {
                Ok(()) => return Ok(player),
                Err(error) => {
                    player.say(&format!("no way in, attempt {attempt}: {error}"));
                    player.stop();
                    std::thread::sleep(Duration::from_secs(12));
                }
            }
        }
        bail!("no way in")
    }

    /// Camps and comes back; half the time the same session enters again.
    fn anew(&mut self, mut player: Player) -> Result<Player> {
        player.camp();
        if self.dice.chance(50) || player.select(None, true).is_err() {
            player.stop();
            std::thread::sleep(Duration::from_secs(1));
            player = self.enter()?;
        }
        self.agrees(&mut player, "after a new login");
        self.knows(&mut player, "after a new login");
        Ok(player)
    }

    fn play(&mut self, end: Instant, helper: &Sender<chores::Ask>) -> Result<()> {
        self.prepare().context("prepare")?;
        let mut player = self.enter()?;
        player.say(&format!(
            "banker near: {}, shows {} things, coins {}",
            player.world.banker_in_reach().is_some(),
            shown(&player).len(),
            shown_coins(&player)
        ));
        self.agrees(&mut player, "at the first login");
        self.knows(&mut player, "at the first login");
        for which in self.scenes.iter().copied() {
            if !player.alive() {
                break;
            }
            let usable = match which {
                0..=2 => self.arrivals(&mut player, which),
                _ => self.losses(&mut player, which, helper),
            };
            if !usable {
                player = self.anew(player)?;
            }
        }
        while Instant::now() < end {
            for _ in 0..8 + self.dice.below(25) {
                if !player.alive() {
                    break;
                }
                match self.dice.below(100) {
                    0..=3 => {
                        if self.free_hand(&mut player) {
                            self.shop(&mut player);
                        }
                    }
                    4..=5 => self.eat(&mut player),
                    6 => self.destroy(&mut player),
                    7..=8 => self.drop_and_take(&mut player),
                    9 => self.plunder(&mut player, helper),
                    10..=17 => {
                        if self.free_hand(&mut player) {
                            self.coins(&mut player);
                            if self.dice.chance(70) {
                                self.coins(&mut player);
                            }
                        }
                    }
                    _ => {
                        let coins = player
                            .world
                            .coins_in(CoinPlace::Cursor)
                            .is_some_and(|coins| !coins.is_empty());
                        if coins {
                            self.coins(&mut player);
                        } else {
                            self.click(&mut player);
                        }
                    }
                }
                // Mostly as fast as a hand clicks, sometimes faster.
                let pause = match self.dice.below(10) {
                    0..=3 => 0.02,
                    4..=8 => 0.05 + self.dice.below(250) as f32 / 1000.0,
                    _ => 2.3,
                };
                player.rest(pause);
                player.pump();
                self.complaints(&mut player);
            }
            if let Some(end) = player.ended.clone() {
                self.faults += 1;
                self.tally.count(format!("thrown out: {end}"));
                player.say("!! thrown out");
                self.history(&player);
                player.stop();
                std::thread::sleep(Duration::from_secs(15));
                player = self.enter()?;
                self.agrees(&mut player, "after being thrown out");
                continue;
            }
            if self.dice.chance(12) {
                self.study(&mut player);
            }
            if self.dice.chance(7) {
                self.die(&mut player, helper);
            }
            let agrees = self.agrees(&mut player, "while playing");
            if !agrees || self.dice.chance(4) {
                player = self.anew(player)?;
            }
        }
        self.free_hand(&mut player);
        self.agrees(&mut player, "at the end");
        self.tally.0.insert(
            "inventory went stale (last session)".into(),
            player.went_stale,
        );
        player.camp();
        player.stop();
        Ok(())
    }
}

fn main() {
    let seconds = std::env::var("LAB_SECONDS")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(600);
    let seed: u64 = std::env::var("LAB_SEED")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(1);
    let number = |name: &str, usual: usize| {
        std::env::var(name)
            .ok()
            .and_then(|text| text.parse().ok())
            .unwrap_or(usual)
    };
    let (alone, pairs) = (number("LAB_ALONE", 8), number("LAB_PAIRS", 3));
    println!("[{:8.3}] playing {seconds} s with seed {seed}", clock());
    // For the packets recorded beside it.
    println!(
        "clock zero at unix {:.3}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |now| now.as_secs_f64())
            - f64::from(clock())
    );
    let table = Arc::new(goods::table());
    println!("{} items to choose from", table.len());
    let _ = spells::BOOK.set(spells::Book::load());
    // Only makes the characters, for the whole client to play.
    let prepare = std::env::var_os("LAB_PREPARE").is_some();
    let end = Instant::now() + Duration::from_secs(seconds);
    let report = Arc::new(Mutex::new(Vec::new()));
    let cast = |at: usize, table| {
        let (name, race, class, stat) = CAST[at];
        Actor {
            account: format!("lab{name}").to_lowercase(),
            name,
            id: String::new(),
            race,
            class,
            stat,
            dice: Dice::new(seed * 1000 + at as u64),
            tally: Tally::default(),
            faults: 0,
            table,
            levels: BTreeMap::new(),
            deleted: std::collections::BTreeSet::new(),
            scenes: match at {
                1..=2 => &[0, 1, 2, 9],
                3 => &[0, 1, 2],
                4 => &[8],
                5..=6 => &[3, 4, 7],
                7 => &[5],
                8 => &[6],
                _ => &[],
            },
        }
    };
    let told = |actor: &Actor, result: &Result<()>| {
        let mut lines = vec![format!(
            "== {}: {} faults, ended {result:?}",
            actor.name, actor.faults
        )];
        lines.extend(
            actor
                .tally
                .0
                .iter()
                .map(|(what, count)| format!("   {} {count:6} {what}", actor.name)),
        );
        report.lock().unwrap().push(lines.join("\n"));
    };
    if prepare {
        for at in 1..=alone.min(CAST.len() - 1) {
            let mut actor = cast(at, table.as_slice());
            let result = actor.prepare();
            println!("{} prepared: {result:?}", actor.name);
        }
        return;
    }
    if std::env::var_os("LAB_TOUR").is_some() {
        let mut master = cast(0, table.as_slice());
        let mut both = [cast(12, table.as_slice()), cast(1, table.as_slice())];
        let result = (|| {
            for actor in &mut both {
                actor.prepare()?;
            }
            tour::pack(&both);
            let master = chores::master(&mut master)?;
            let (one, two) = (both[0].enter()?, both[1].enter()?);
            anyhow::Ok((one, two, master))
        })();
        match result {
            Ok((one, two, master)) => tour::Tour {
                cast: both,
                one,
                two,
                master,
            }
            .go(),
            Err(error) => println!("no tour: {error:#}"),
        }
        return;
    }
    // Six who form groups and leave them.
    if std::env::var_os("LAB_GROUPS").is_some() {
        let mut master = cast(0, table.as_slice());
        let mut six: Vec<Actor> = (1..=6).map(|at| cast(at, table.as_slice())).collect();
        let result = (|| {
            for actor in &mut six {
                actor.prepare()?;
                sql(&format!(
                    "UPDATE account SET status=255 WHERE name='{}'",
                    actor.account
                ));
            }
            let master = chores::master(&mut master)?;
            let players = six.iter().map(Actor::enter).collect::<Result<Vec<_>>>()?;
            anyhow::Ok((players, master))
        })();
        match result {
            Ok((players, master)) => parties::Parties {
                cast: six,
                players,
                master,
                story: std::collections::VecDeque::new(),
            }
            .go(end),
            Err(error) => println!("no groups: {error:#}"),
        }
        return;
    }
    // Eight who cast, walk about or use their abilities, with two game
    // masters who bring them opponents and trouble.
    let casters = std::env::var_os("LAB_SPELLS").is_some();
    let walkers = std::env::var_os("LAB_WALKS").is_some();
    if casters || walkers || std::env::var_os("LAB_SKILLS").is_some() {
        let halves: [(usize, [usize; 4]); 2] = if casters {
            [(0, [9, 2, 10, 7]), (1, [13, 5, 3, 12])]
        } else if walkers {
            [(0, [8, 7, 4, 1]), (9, [14, 6, 12, 2])]
        } else {
            [(0, [1, 6, 8, 4]), (9, [3, 7, 5, 11])]
        };
        std::thread::scope(|scope| {
            let (table, cast, told) = (&table, &cast, &told);
            for (half, (at, players)) in halves.into_iter().enumerate() {
                let (helper, asks) = channel();
                scope.spawn(move || {
                    let mut actor = cast(at, table.as_slice());
                    let result = chores::help(&mut actor, &asks);
                    told(&actor, &result);
                });
                for (nth, who) in players.into_iter().enumerate() {
                    let helper = helper.clone();
                    scope.spawn(move || {
                        std::thread::sleep(Duration::from_millis(
                            900 * (2 * nth + half + 1) as u64,
                        ));
                        let mut actor = cast(who, table.as_slice());
                        let result = if casters {
                            actor.cast_about(end, &helper)
                        } else if walkers {
                            actor.walk_about(end, &helper)
                        } else {
                            actor.practise_abilities(end, &helper)
                        };
                        told(&actor, &result);
                    });
                }
            }
        });
        println!("\n== REPORT");
        for lines in report.lock().unwrap().iter() {
            println!("{lines}");
        }
        return;
    }
    // Seven who travel and seven who camp, for a bad line; or fourteen game
    // masters who camp again and again.
    let camps = std::env::var_os("LAB_CAMPS").is_some();
    if camps || std::env::var_os("LAB_ROUGH").is_some() {
        let all = Mutex::new(rough::Log::default());
        std::thread::scope(|scope| {
            let (table, cast, all) = (&table, &cast, &all);
            for at in 1..CAST.len() {
                scope.spawn(move || {
                    std::thread::sleep(Duration::from_millis(900 * at as u64));
                    let mut actor = cast(at, table.as_slice());
                    let result = if at % 2 == 1 && !camps {
                        rough::travel(&mut actor, end)
                    } else {
                        rough::camp(&mut actor, end, camps)
                    };
                    match result {
                        Ok(log) => all.lock().unwrap().add(log),
                        Err(error) => println!("{} gave up: {error:#}", actor.name),
                    }
                });
            }
        });
        all.lock().unwrap().tell();
        return;
    }
    std::thread::scope(|scope| {
        let (table, cast, told) = (&table, &cast, &told);
        let (helper, asks) = channel();
        scope.spawn(move || {
            let mut actor = cast(0, table.as_slice());
            let result = chores::help(&mut actor, &asks);
            told(&actor, &result);
        });
        for at in 1..=alone.min(CAST.len() - 1) {
            let helper = helper.clone();
            scope.spawn(move || {
                std::thread::sleep(Duration::from_millis(700 * at as u64));
                let mut actor = cast(at, table.as_slice());
                let result = actor.play(end, &helper);
                told(&actor, &result);
            });
        }
        for pair in 0..pairs {
            let first = 1 + alone + 2 * pair;
            if first + 1 >= CAST.len() {
                break;
            }
            scope.spawn(move || {
                std::thread::sleep(Duration::from_millis(700 * first as u64));
                let mut one = cast(first, table.as_slice());
                let mut two = cast(first + 1, table.as_slice());
                let result = pairs::play(&mut one, &mut two, end);
                told(&one, &result);
                told(&two, &result);
            });
        }
    });
    println!("\n== REPORT");
    for lines in report.lock().unwrap().iter() {
        println!("{lines}");
    }
    println!(
        "== events the server noted:\n{}",
        sql(
            "SELECT character_id,event_type_name,event_data FROM player_event_logs WHERE event_type_name LIKE '%HACK%' OR event_type_name LIKE '%Hack%' LIMIT 60"
        )
    );
}
