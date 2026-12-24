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

impl Actor<'_> {
    /// Moves one thing by way of the cursor, at a hand's pace.
    fn carry(&mut self, player: &mut Player, from: InventorySlot, to: InventorySlot) -> bool {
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

    /// The scenes in which the server takes something. False if the
    /// inventory is no longer usable.
    pub fn losses(&mut self, player: &mut Player, which: usize, helper: &Sender<Ask>) -> bool {
        let admissions = player.admissions;
        match which {
            3 => self.combine(player),
            4 => self.used_up(player, helper),
            5 => self.poisoned(player, helper),
            _ => self.bleeds(player, helper),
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
