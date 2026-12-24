//! Things the server takes by itself: the parts of a combine, an item that
//! is used up, and a life.
use crate::{Actor, CURSOR, chores::Ask, chores::ask, player::Player, player::sql};
use eq_client_core::{
    ClientCommand, SpawnKind,
    combat::CombatCommand,
    inventory::{InventorySlot, MoveQuantity},
    targets::TargetCommand,
    tradeskills::ContainerCommand,
};
use std::sync::mpsc::Sender;

/// A mixing bowl, a chip of granite, and the granite powder three chips make
/// in it without fail.
const BOWL: u32 = 17906;
const CHIP: u32 = 21708;
const POWDER: u32 = 29517;
/// `WhirlBolt`: 200 points a tick, which nobody resists.
const POISON: u32 = 825;

/// Gives a character the bowl and its parts, in the first four pack slots.
pub fn lay_out_kit(id: &str) {
    sql(&format!(
        "DELETE FROM character_inventory WHERE id={id} \
         AND (slotid BETWEEN 22 AND 25 OR slotid BETWEEN 250 AND 289)"
    ));
    sql(&format!(
        "INSERT INTO character_inventory (id,slotid,itemid,charges) VALUES \
         ({id},22,{BOWL},1),({id},23,{CHIP},1),({id},24,{CHIP},1),({id},25,{CHIP},1)"
    ));
}

/// Fills every carried place that is still free.
pub fn fill_up(id: &str) {
    let filler = sql(
        "SELECT id FROM items WHERE stackable=0 AND itemclass=0 AND size=0 \
         AND maxcharges=0 AND LEFT(lore,1) NOT IN ('*','~') AND gmflag=0 AND minstatus=0 \
         AND itemtype NOT IN (14,15) AND clickeffect<=0 AND Name<>'' ORDER BY id LIMIT 1",
    );
    let held = sql(&format!(
        "SELECT ci.slotid,IF(i.itemclass=1,i.bagslots,0) FROM character_inventory ci \
         JOIN items i ON i.id=ci.itemid WHERE ci.id={id}"
    ));
    let held: std::collections::BTreeMap<i32, i32> = held
        .lines()
        .filter_map(|line| {
            let (slot, cells) = line.split_once('\t')?;
            Some((slot.parse().ok()?, cells.parse().ok()?))
        })
        .collect();
    let rows: Vec<String> = (22..=29)
        .chain((22..=29).flat_map(|at| {
            let cells = held.get(&at).copied().unwrap_or(0);
            (0..cells).map(move |cell| 250 + (at - 22) * 10 + cell)
        }))
        .filter(|slot| !held.contains_key(slot))
        .map(|slot| format!("({id},{slot},{filler},1)"))
        .collect();
    println!("== {} places filled with {filler}", rows.len());
    if !rows.is_empty() {
        sql(&format!(
            "INSERT INTO character_inventory (id,slotid,itemid,charges) VALUES {}",
            rows.join(",")
        ));
    }
}

impl Actor<'_> {
    /// Moves one thing by way of the cursor, at a hand's pace.
    pub fn carry(&mut self, player: &mut Player, from: InventorySlot, to: InventorySlot) -> bool {
        for (from, to) in [(from, CURSOR), (CURSOR, to)] {
            if let Err(error) = player.move_item(from, to, MoveQuantity::Whole) {
                self.tally.count(format!("scene, client: {error}"));
                return false;
            }
            player.rest(0.4);
        }
        true
    }

    /// Puts three parts into the kit and combines them.
    fn combine(&mut self, player: &mut Player) {
        let kit = InventorySlot(22);
        for (cell, from) in [23, 24, 25].into_iter().enumerate() {
            let Some(to) = kit.child(cell as u8) else {
                return;
            };
            if !self.carry(player, InventorySlot(from), to) {
                return;
            }
        }
        player.rest(2.5);
        let stamp = player.stamp();
        player.send(ClientCommand::Container(
            stamp.on(ContainerCommand::Combine { container: kit }),
        ));
        player.rest(3.0);
        let made = player
            .world
            .inventory()
            .items()
            .values()
            .any(|item| item.details.id == POWDER);
        println!("SCENE {}: made the powder: {made}", self.name);
        self.scene(player, "combined in a carried kit");
    }

    /// Moves something to another place, where the server then takes it.
    fn used_up(&mut self, player: &mut Player, helper: &Sender<Ask>) {
        let found = {
            let items = player.world.inventory().items();
            let from = (22..=29).map(InventorySlot).find(|slot| {
                items
                    .get(slot)
                    .is_some_and(|item| item.bag_slots == 0 && item.details.id != CHIP)
            });
            let to = (22..=29)
                .map(InventorySlot)
                .find(|slot| !items.contains_key(slot));
            from.zip(to)
                .and_then(|(from, to)| Some((from, to, items.get(&from)?.details.id)))
        };
        let Some((from, to, item)) = found else {
            self.tally.count("scene: nothing to use up");
            return;
        };
        if !self.carry(player, from, to) {
            return;
        }
        player.rest(2.5);
        ask(
            helper,
            Some(player.own()),
            vec![format!("#nukeitem {item}")],
        );
        player.rest(1.5);
        self.scene(player, "a moved item was used up");
    }

    /// Whether the client notices this character's death within `seconds`.
    fn notices(&mut self, player: &mut Player, how: &str, admissions: usize, seconds: f32) -> bool {
        let began = std::time::Instant::now();
        let noticed = player
            .until("", seconds, |player| {
                (player.world.is_dead() || player.admissions > admissions).then_some(())
            })
            .is_some();
        let corpses = sql(&format!(
            "SELECT COUNT(*) FROM character_corpses WHERE charid={}",
            self.id
        ));
        let what = if noticed { "noticed" } else { "NOT NOTICED" };
        println!(
            "SCENE {}: {how}: {what} after {:.1} s, session {:?}, corpses {corpses}",
            self.name,
            began.elapsed().as_secs_f32(),
            player.ended
        );
        self.tally.count(format!("scene {how}: {what}"));
        noticed
    }

    /// Dies of a poison's tick, which the server tells everybody but the one
    /// who dies.
    fn poisoned(&mut self, player: &mut Player, helper: &Sender<Ask>) {
        let kind = sql("SELECT id FROM npc_types WHERE level BETWEEN 1 AND 5 \
             AND loottable_id=0 AND race=60 AND bodytype NOT IN (10,11,33,60,65,66,67) \
             ORDER BY id LIMIT 1");
        let own = player.own();
        player.loud = true;
        let admissions = player.admissions;
        ask(helper, Some(own), vec!["#set hp 60".into()]);
        let caster = ask(
            helper,
            None,
            vec![
                format!("#npctypespawn {kind}"),
                format!("#npccast {own} {POISON}"),
            ],
        );
        self.notices(player, "died of poison", admissions, 45.0);
        player.loud = false;
        ask(helper, caster, vec!["#kill".into()]);
    }

    /// Lies unconscious until the last point of blood is gone. The server
    /// leaves this death to the client's word.
    fn bleeds(&mut self, player: &mut Player, helper: &Sender<Ask>) {
        let own = player.own();
        player.loud = true;
        let admissions = player.admissions;
        ask(helper, Some(own), vec!["#set hp -7".into()]);
        let noticed = self.notices(player, "bled out", admissions, 60.0);
        player.loud = false;
        if !noticed && player.alive() {
            ask(helper, Some(own), vec!["#damage 32000".into()]);
            self.notices(player, "a blow after bleeding", admissions, 20.0);
        }
    }

    /// Takes several of the same from a corpse, one after the other, by way
    /// of the cursor.
    fn handful(&mut self, player: &mut Player, helper: &Sender<Ask>) {
        if !self.free_hand(player) {
            return;
        }
        let kind = sql("SELECT id FROM npc_types WHERE level BETWEEN 1 AND 5 \
             AND loottable_id=0 AND race=60 AND bodytype NOT IN (10,11,33,60,65,66,67) \
             ORDER BY id LIMIT 1");
        let mut lines = vec![format!("#npctypespawn {kind}")];
        lines.extend([CHIP, CHIP, CHIP].map(|chip| format!("#npcloot add {chip}")));
        let Some(corpse_id) = ask(helper, None, lines) else {
            self.tally.count("scene: no NPC to loot");
            return;
        };
        if self.slay(player, corpse_id) && player.world.spawn(corpse_id).is_some() {
            self.loot(player, corpse_id, Some(false));
            self.scene(player, "looted the same by hand");
        }
    }

    /// Buys with every place taken: the goods go onto the empty cursor.
    fn full_hands(&mut self, player: &mut Player) {
        let from = {
            let items = player.world.inventory().items();
            (22..=29)
                .map(InventorySlot)
                .find(|slot| items.get(slot).is_some_and(|item| item.bag_slots == 0))
        };
        let Some(from) = from else {
            self.tally.count("scene: only bags");
            return;
        };
        // Up and down again, so that a move has emptied the cursor.
        if !self.carry(player, from, from) {
            return;
        }
        player.rest(2.5);
        let Some(shop) = self.open_shop(player) else {
            return;
        };
        if let Some(ware) = Self::ware(player, true) {
            self.buy(player, shop, ware, 3);
            let held = player.world.inventory().items().contains_key(&CURSOR);
            println!("SCENE {}: bought onto the cursor: {held}", self.name);
            self.scene(player, "bought with every place taken");
        }
        Self::close_shop(player, shop);
        self.free_hand(player);
    }

    /// The scenes in which the server takes something, and the others that
    /// need the game master. False if the inventory is no longer usable.
    pub fn losses(&mut self, player: &mut Player, which: usize, helper: &Sender<Ask>) -> bool {
        let admissions = player.admissions;
        match which {
            3 => self.combine(player),
            4 => self.used_up(player, helper),
            5 => self.poisoned(player, helper),
            6 => self.bleeds(player, helper),
            7 => self.dressing(player, helper),
            8 => self.full_hands(player),
            _ => self.handful(player, helper),
        }
        if player.alive() && player.world.is_dead() {
            if let Err(error) = player.settled(admissions) {
                player.say(&format!("!! did not come back: {error}"));
            }
        }
        !player.alive() || !player.world.inventory().stale()
    }

    /// Fights this creature until it lies there as a corpse.
    pub fn slay(&mut self, player: &mut Player, spawn_id: u16) -> bool {
        if player
            .until("", 5.0, |player| {
                player.world.spawn(spawn_id).is_some().then_some(())
            })
            .is_none()
        {
            self.tally.count("the NPC was not seen");
            return false;
        }
        let request_id = player.world.next_target_request();
        player.world.select_target(Some(spawn_id));
        let stamp = player.stamp();
        player.send(ClientCommand::Target(stamp.on(TargetCommand::Select {
            request_id,
            spawn_id: Some(spawn_id),
            expected_pet: None,
        })));
        player.rest(0.3);
        let fight = |player: &mut Player, enabled| {
            let stamp = player.stamp();
            player.send(ClientCommand::Combat(
                stamp.on(CombatCommand::AutoAttack { enabled }),
            ));
        };
        fight(player, true);
        let slain = player
            .until("", 40.0, |player| {
                player
                    .world
                    .spawn(spawn_id)
                    .is_none_or(|spawn| spawn.state.kind == SpawnKind::NpcCorpse)
                    .then_some(())
            })
            .is_some();
        fight(player, false);
        if !slain {
            self.tally.count("the NPC would not die");
        }
        slain
    }
}
