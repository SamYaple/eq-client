//! The other ways things change hands: eaten, destroyed, dropped and picked
//! up, and lost at death and fetched from one's own corpse.
use crate::{Actor, CURSOR, player::Player, player::sql};
use anyhow::Result;
use eq_client_core::{
    ClientCommand, entities::owns_corpse, food::FoodCommand, inventory::InventoryCommand,
    items::ItemCommand, loot::LootCommand, targets::TargetCommand, world::Request,
};
use std::{
    collections::BTreeMap,
    sync::mpsc::{Receiver, Sender, channel},
    time::Duration,
};

/// What the game master is asked to do: a spawn to target, the lines to say,
/// and where the answer goes.
pub type Ask = (Option<u16>, Vec<String>, Sender<Answer>);

/// The last target, and what the server said to the game master meanwhile.
#[derive(Default)]
pub struct Answer {
    pub target: Option<u16>,
    pub words: Vec<String>,
}

/// Sends the game master a request and waits until it is said.
pub fn order(helper: &Sender<Ask>, target: Option<u16>, lines: Vec<String>) -> Answer {
    let (done, wait) = channel();
    if helper.send((target, lines, done)).is_err() {
        return Answer::default();
    }
    wait.recv_timeout(Duration::from_secs(90))
        .unwrap_or_default()
}

/// The same, while the player's own session goes on.
pub fn through(
    player: &mut Player,
    helper: &Sender<Ask>,
    target: Option<u16>,
    lines: Vec<String>,
) -> Answer {
    let (done, wait) = channel();
    if helper.send((target, lines, done)).is_err() {
        return Answer::default();
    }
    player
        .until("", 60.0, |_| wait.try_recv().ok())
        .unwrap_or_default()
}

pub fn ask(helper: &Sender<Ask>, target: Option<u16>, lines: Vec<String>) -> Option<u16> {
    order(helper, target, lines).target
}

/// A weak skeleton that carries nothing.
pub fn creature() -> String {
    sql(
        "SELECT id FROM npc_types WHERE level BETWEEN 1 AND 5 AND loottable_id=0 AND race=60 \
         AND bodytype NOT IN (10,11,33,60,65,66,67) ORDER BY id LIMIT 1",
    )
}

/// Makes the game master and brings them in, a step from the others.
pub fn master(actor: &mut Actor) -> Result<Player> {
    actor.prepare()?;
    sql(&format!(
        "UPDATE account SET status=255 WHERE name='{}'",
        actor.account
    ));
    sql(&format!(
        "UPDATE character_data SET x=-237,y=-41,z=4 WHERE id={}",
        actor.id
    ));
    let mut player = actor.enter()?;
    player.speak("#hideme on");
    Ok(player)
}

/// The game master, who does what the others ask until they are gone.
pub fn help(actor: &mut Actor, asks: &Receiver<Ask>) -> Result<()> {
    let mut player = master(actor)?;
    let mut request_id = 0;
    loop {
        match asks.recv_timeout(Duration::from_millis(20)) {
            Ok((mut target, lines, done)) => {
                let mut words = Vec::new();
                for line in lines {
                    // Not for the server: how the game master sees somebody.
                    if line == "?posture" {
                        player.pump();
                        words.push(format!(
                            "{:?}",
                            target.and_then(|id| player.world.posture(id))
                        ));
                        continue;
                    }
                    if line == "?sneaking" {
                        player.pump();
                        words.push(
                            target
                                .and_then(|id| player.world.spawn(id))
                                .map(|spawn| spawn.state.appearance.sneaking.to_string())
                                .unwrap_or_default(),
                        );
                        continue;
                    }
                    // Where the client draws them, and how old the report is.
                    if line == "?view" {
                        player.pump();
                        words.push(
                            target
                                .and_then(|id| player.view(id))
                                .map(|(at, age)| {
                                    format!("{} {} {} {} {age:.2}", at.x, at.y, at.z, at.heading)
                                })
                                .unwrap_or_default(),
                        );
                        continue;
                    }
                    if line == "?place" {
                        words.push(
                            target
                                .and_then(|id| player.world.spawn(id))
                                .map(|spawn| {
                                    let at = spawn.state.position;
                                    format!("{} {} {}", at.x, at.y, at.z)
                                })
                                .unwrap_or_default(),
                        );
                        continue;
                    }
                    player.chat.clear();
                    if let Some(id) = target.filter(|_| !line.contains("spawn")) {
                        request_id = player.world.next_target_request().max(request_id + 1);
                        player.world.select_target(Some(id));
                        let stamp = player.stamp();
                        player.send(ClientCommand::Target(stamp.on(TargetCommand::Select {
                            request_id,
                            spawn_id: Some(id),
                            expected_pet: None,
                        })));
                        player.rest(0.3);
                    }
                    player.say(&format!("game master says {line} at {target:?}"));
                    let seen: Vec<u16> = player
                        .world
                        .spawns()
                        .values()
                        .map(|spawn| spawn.state.spawn_id)
                        .collect();
                    player.speak(&line);
                    if line.starts_with("#npctypespawn") {
                        target = player.until("the new NPC", 6.0, |player| {
                            player
                                .world
                                .spawns()
                                .values()
                                .map(|spawn| &spawn.state)
                                .find(|state| {
                                    state.kind == eq_client_core::SpawnKind::Npc
                                        && !seen.contains(&state.spawn_id)
                                })
                                .map(|state| state.spawn_id)
                        });
                    }
                    player.rest(0.55);
                    words.append(&mut player.chat);
                }
                let _ = done.send(Answer { target, words });
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => player.pump(),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if !player.alive() {
            player.halt();
            player = actor.enter()?;
        }
    }
    player.camp();
    Ok(())
}

/// How much of every item some characters own together, food left out.
pub fn wealth(ids: &[&str]) -> BTreeMap<u32, i64> {
    let owned: Vec<_> = ids.iter().flat_map(|id| crate::holds(id)).collect();
    let items: Vec<String> = owned.iter().map(|(_, item, _)| item.to_string()).collect();
    let stacks: BTreeMap<u32, bool> = sql(&format!(
        "SELECT id,stackable=1 FROM items WHERE itemtype NOT IN (14,15) AND id IN (0{}{})",
        if items.is_empty() { "" } else { "," },
        items.join(",")
    ))
    .lines()
    .filter_map(|line| {
        let (id, stacks) = line.split_once('\t')?;
        Some((id.parse().ok()?, stacks == "1"))
    })
    .collect();
    let mut all = BTreeMap::new();
    for (_, item, charges) in owned {
        if let Some(stacks) = stacks.get(&item) {
            *all.entry(item).or_default() += if *stacks { charges } else { 1 };
        }
    }
    all
}

/// Tells what of `before` is gone or new; true when nothing is.
pub fn kept(who: &str, before: &BTreeMap<u32, i64>, after: &BTreeMap<u32, i64>) -> bool {
    let mut kept = true;
    for id in before
        .keys()
        .chain(after.keys())
        .collect::<std::collections::BTreeSet<_>>()
    {
        let (had, has) = (
            before.get(id).copied().unwrap_or(0),
            after.get(id).copied().unwrap_or(0),
        );
        if had != has {
            kept = false;
            println!("   {who} item {id}: had {had}, has {has}");
        }
    }
    kept
}

impl Actor<'_> {
    /// Eats or drinks something from any carried slot.
    pub fn eat(&mut self, player: &mut Player) {
        let meals: Vec<_> = player
            .world
            .inventory()
            .items()
            .values()
            .filter(|item| {
                item.slot.is_carried()
                    && self
                        .table
                        .iter()
                        .any(|known| known.id == item.details.id && [14, 15].contains(&known.kind))
            })
            .map(|item| item.slot)
            .collect();
        let Some(slot) = self.dice.pick(&meals).copied() else {
            return;
        };
        let stamp = player.stamp();
        player.send(ClientCommand::Food(stamp.on(FoodCommand::Consume { slot })));
        self.tally.count("ate or drank");
        player.rest(0.5);
    }

    /// Destroys what the cursor holds, as after the window's question.
    pub fn destroy(&mut self, player: &mut Player) {
        player.until("", 4.0, |player| {
            (!player.world.cursor_destruction_waits()).then_some(())
        });
        match player.world.prepare_cursor_destruction() {
            Ok(request) => {
                player.send(ClientCommand::Inventory(
                    request.map(|request| InventoryCommand::Destroy(Box::new(request))),
                ));
                self.tally.count("destroyed");
                player.until("", 3.0, |player| {
                    (!player.world.inventory().items().contains_key(&CURSOR)).then_some(())
                });
            }
            Err(error) => self.tally.count(format!("client: destroy: {error}")),
        }
    }

    /// Drops what the cursor holds and picks it up again.
    pub fn drop_and_take(&mut self, player: &mut Player) {
        if !player.world.inventory().items().contains_key(&CURSOR) {
            return;
        }
        player.until("", 4.0, |player| {
            (!player.world.inventory_moves_pending() && player.world.inventory().moves_settled())
                .then_some(())
        });
        let before = wealth(&[&self.id]);
        let seen: Vec<u32> = player.world.objects().entries().keys().copied().collect();
        let request = match player.world.prepare_cursor_drop() {
            Ok(request) => request,
            Err(error) => {
                self.tally.count(format!("client: drop: {error}"));
                return;
            }
        };
        let item = request.command.item.details.id;
        player.send(ClientCommand::Inventory(
            request.map(|request| InventoryCommand::Drop(Box::new(request))),
        ));
        self.tally.count("dropped");
        let landed = player.until("", 5.0, |player| {
            player
                .world
                .objects()
                .entries()
                .keys()
                .copied()
                .find(|id| !seen.contains(id))
        });
        let Some(drop_id) = landed else {
            self.tally.count("a drop never lay there");
            player.say(&format!("!! the drop of {item} is not to be seen"));
            self.history(player);
            return;
        };
        player.rest(0.3);
        let stamp = player.stamp();
        player.send(ClientCommand::Item(
            stamp.on(ItemCommand::PickUp { drop_id }),
        ));
        if player
            .until("", 5.0, |player| {
                player
                    .world
                    .inventory()
                    .items()
                    .contains_key(&CURSOR)
                    .then_some(())
            })
            .is_none()
        {
            // Another character beside may have been quicker with a like one.
            self.tally.count("a drop was not picked up");
            player.say(&format!("!! {item} was not picked up"));
            self.history(player);
            return;
        }
        self.tally.count("picked up");
        player.rest(1.0);
        if !kept(self.name, &before, &wealth(&[&self.id])) {
            self.faults += 1;
            player.say("!! something changed on the ground");
            self.history(player);
        }
    }

    /// Dies of a blow of the game master's, comes back, and takes everything
    /// from the corpse.
    pub fn die(&mut self, player: &mut Player, helper: &Sender<Ask>) {
        if !self.free_hand(player) {
            return;
        }
        player.rest(2.5);
        let before = wealth(&[&self.id]);
        let coins = crate::stored_coins(&self.id);
        let admissions = player.admissions;
        self.tally.count("died");
        player.say("dies now");
        // A `#kill` counts as the player's own hand, which the server does
        // not tell them of.
        ask(helper, Some(player.own()), vec!["#damage 32000".into()]);
        if player
            .until("death", 15.0, |player| {
                (player.world.is_dead() || player.admissions > admissions).then_some(())
            })
            .is_none()
        {
            self.tally.count("did not die");
            return;
        }
        if let Err(error) = player.settled(admissions) {
            self.faults += 1;
            player.say(&format!("!! did not come back: {error}"));
            self.history(player);
            return;
        }
        player.say(&format!(
            "is back in {} with {} things",
            player.world.zone(),
            crate::shown(player).len()
        ));
        self.agrees(player, "after death");
        self.fetch(player);
        self.agrees(player, "after the corpse");
        let now = crate::stored_coins(&self.id);
        if !kept(self.name, &before, &wealth(&[&self.id])) || worth(&now) != worth(&coins) {
            self.faults += 1;
            player.say(&format!(
                "!! not everything came back; coins {coins} -> {now}"
            ));
            println!(
                "   {} corpse holds: {}",
                self.name,
                sql(&format!(
                    "SELECT GROUP_CONCAT(CONCAT(equip_slot,':',item_id,'x',charges)) FROM character_corpse_items \
                     JOIN character_corpses ON character_corpses.id=corpse_id WHERE charid={}",
                    self.id
                ))
            );
        } else {
            self.tally.count("everything came back");
        }
    }

    /// Opens every corpse of this character near and takes what it holds.
    fn fetch(&mut self, player: &mut Player) {
        let name = player.name.clone();
        let corpses: Vec<u16> = player
            .world
            .spawns()
            .values()
            .filter(|spawn| owns_corpse(&name, &spawn.state))
            .map(|spawn| spawn.state.spawn_id)
            .collect();
        if corpses.is_empty() {
            player.say("!! sees no corpse of their own");
            self.tally.count("no corpse");
        }
        for corpse_id in corpses {
            self.loot(player, corpse_id, None);
        }
    }

    /// Kills an NPC that the game master made and filled, and loots it.
    pub fn plunder(&mut self, player: &mut Player, helper: &Sender<Ask>) {
        if !self.free_hand(player) {
            return;
        }
        let kind = creature();
        let mut lines = vec![format!("#npctypespawn {kind}")];
        for _ in 0..1 + self.dice.below(4) {
            let Some(item) = self.dice.pick(self.table) else {
                return;
            };
            lines.push(format!("#npcloot add {}", item.id));
        }
        let what = lines.join(", ");
        let Some(corpse_id) = ask(helper, None, lines) else {
            self.tally.count("no NPC to loot");
            return;
        };
        self.tally.count("an NPC to loot");
        player.note(format!("loots {corpse_id} after {what}"));
        if !self.slay(player, corpse_id) {
            return;
        }
        if player.world.spawn(corpse_id).is_none() {
            self.tally.count("the NPC left no corpse");
            return;
        }
        self.loot(player, corpse_id, None);
    }

    /// Takes what this corpse holds, item by item: into the bags, to the
    /// cursor, or now this way and now that.
    pub fn loot(&mut self, player: &mut Player, corpse_id: u16, auto: Option<bool>) {
        for _ in 0..90 {
            if !player.alive() || !self.free_hand(player) {
                return;
            }
            if player
                .world
                .loot()
                .is_none_or(|loot| loot.corpse_id != corpse_id)
            {
                if player.world.spawn(corpse_id).is_none() {
                    break;
                }
                let stamp = player.stamp();
                player.send(ClientCommand::Looting(
                    stamp.on(LootCommand::Open { corpse_id }),
                ));
                player.world.asked(stamp, Request::OpenCorpse { corpse_id });
                if player
                    .until("", 6.0, |player| {
                        player
                            .world
                            .loot()
                            .is_some_and(|loot| loot.listed || !loot.items.is_empty())
                            .then_some(())
                    })
                    .is_none()
                {
                    self.tally.count("the corpse did not open");
                    player.world.close_loot();
                    player.rest(1.0);
                    break;
                }
                player.rest(0.4);
            }
            let places: Vec<u16> = player
                .world
                .loot()
                .map(|loot| loot.items.keys().copied().collect())
                .unwrap_or_default();
            let Some(place) = self.dice.pick(&places).copied() else {
                let stamp = player.stamp();
                player.send(ClientCommand::Looting(
                    stamp.on(LootCommand::End { corpse_id }),
                ));
                player.world.close_loot();
                player.rest(0.8);
                // More than one window's worth stays for the next look.
                if self.dice.chance(100) && player.world.spawn(corpse_id).is_some() {
                    let left = sql(&format!(
                        "SELECT COUNT(*) FROM character_corpse_items JOIN character_corpses \
                         ON character_corpses.id=corpse_id WHERE charid={}",
                        self.id
                    ));
                    if left != "0" {
                        continue;
                    }
                }
                break;
            };
            let auto = auto.unwrap_or_else(|| self.dice.chance(50));
            let own_id = player.own();
            let stamp = player.stamp();
            player.send(ClientCommand::Looting(stamp.on(LootCommand::Take {
                corpse_id,
                own_id,
                place,
                auto,
            })));
            player.world.asked(
                stamp,
                Request::TakeLoot {
                    corpse_id,
                    own_id,
                    place,
                    auto,
                },
            );
            self.tally.count(if auto {
                "looted into the bags"
            } else {
                "looted to the cursor"
            });
            player.until("", 4.0, |player| {
                (player
                    .world
                    .requests()
                    .get(eq_client_core::world::Asked::Loot)
                    .is_none())
                .then_some(())
            });
            player.rest(0.25);
        }
    }
}

/// Some stored coins' worth in copper.
fn worth(coins: &str) -> i64 {
    coins
        .split('\t')
        .zip([1000, 100, 10, 1].into_iter().cycle())
        .map(|(count, worth)| count.parse::<i64>().unwrap_or(0) * worth)
        .sum()
}
