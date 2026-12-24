//! What gear adds to the hit points: the library's count, and the server's.
use crate::{
    Actor, CURSOR,
    chores::{Ask, ask},
    player::Player,
    player::sql,
};
use eq_client_core::inventory::{
    InventorySlot, InventoryUpdate, MoveQuantity, UnsettledItem, Wearer, takp_item_hit_points,
};
use std::sync::mpsc::Sender;

/// The one worn effect that adds hit points, and how many.
const DISCIPLINE: (u32, i64) = (2072, 150);

/// The levels the dresser is raised to, one after the other.
const LEVELS: [u8; 14] = [1, 4, 9, 14, 20, 26, 33, 39, 45, 49, 52, 55, 58, 60];

impl Actor<'_> {
    /// Compares the library's count of what the gear adds with the server's
    /// last report, which at full health leaves out just that.
    pub fn weigh_gear(&mut self, player: &Player, when: &str) {
        let (Some((current, maximum)), Some(level)) = (
            player.reported,
            player.world.player().map(|player| player.level),
        ) else {
            self.tally.count("no report of the hit points");
            return;
        };
        let mut inventory = player.world.inventory().clone();
        // The server has had every move by now.
        inventory.apply(InventoryUpdate::Settled);
        let wearer = Wearer {
            level,
            race: self.race,
            class: self.class,
        };
        let count = takp_item_hit_points(&inventory, wearer, |spell, _| {
            Some(if spell == DISCIPLINE.0 {
                DISCIPLINE.1
            } else {
                0
            })
        });
        let adds = i64::from(maximum) - i64::from(current);
        for unsettled in &count.unsettled {
            self.tally.count(match unsettled {
                UnsettledItem::Inventory => "gear unsettled: the inventory",
                UnsettledItem::WornEffect { .. } => "gear unsettled: a worn effect",
                UnsettledItem::RequiredLevel { .. } => "gear above the level",
            });
        }
        if count.hit_points == adds {
            self.tally.count(format!("gear agreed {when}"));
            if adds != 0 {
                self.tally.count("gear agreed and added something");
            }
            return;
        }
        self.faults += 1;
        self.tally.count("GEAR DIFFERS");
        player.say(&format!(
            "!! GEAR DIFFERS {when} at level {level}: server {maximum} - {current} = {adds}, client {} {:?}",
            count.hit_points, count.unsettled
        ));
        let worn: Vec<String> = inventory
            .items()
            .range(InventorySlot(0)..=InventorySlot(340))
            .filter(|(slot, item)| slot.0 <= 21 || [14, 15].contains(&item.rules.item_type))
            .map(|(slot, item)| format!("{}:{}", slot.0, item.details.id))
            .collect();
        println!("   {} wears {}", self.name, worn.join(" "));
        let ids: Vec<&str> = worn
            .iter()
            .filter_map(|one| one.split_once(':').map(|(_, id)| id))
            .collect();
        println!(
            "{}",
            sql(&format!(
                "SELECT id,Name,hp,reqlevel,reclevel,worneffect,worntype,itemtype,classes,races,slots \
                 FROM items WHERE hp<>0 AND id IN ({})",
                if ids.is_empty() {
                    "0".into()
                } else {
                    ids.join(",")
                }
            ))
        );
    }

    /// Puts something on, or takes something off.
    fn dress(&mut self, player: &mut Player) {
        let found = {
            let items = player.world.inventory().items();
            let free: Vec<InventorySlot> = Self::places(player)
                .into_iter()
                .filter(|slot| slot.is_carried() && !slot.is_equipment())
                .filter(|slot| !items.contains_key(slot))
                .collect();
            if self.dice.chance(35) {
                let worn: Vec<InventorySlot> = (1..=20)
                    .map(InventorySlot)
                    .filter(|slot| items.contains_key(slot))
                    .collect();
                self.dice
                    .pick(&worn)
                    .copied()
                    .zip(self.dice.pick(&free).copied())
            } else {
                let fitting: Vec<(InventorySlot, InventorySlot)> = items
                    .values()
                    .filter(|item| item.slot.is_carried() && !item.slot.is_equipment())
                    .flat_map(|item| {
                        (1..=20)
                            .filter(move |slot| item.details.slots >> slot & 1 == 1)
                            .map(move |slot| (item.slot, InventorySlot(slot)))
                    })
                    .filter(|(_, slot)| !items.contains_key(slot))
                    .collect();
                self.dice.pick(&fitting).copied()
            }
        };
        let Some((from, to)) = found else { return };
        for (from, to) in [(from, CURSOR), (CURSOR, to)] {
            if let Err(error) = player.move_item(from, to, MoveQuantity::Whole) {
                self.tally.count(format!("dressing, client: {error}"));
                self.free_hand(player);
                return;
            }
            player.rest(0.3);
        }
        self.tally.count("dressed");
    }

    /// Rises through the levels, changing clothes, and compares the count at
    /// each step.
    pub fn dressing(&mut self, player: &mut Player, helper: &Sender<Ask>) {
        for level in LEVELS {
            if !player.alive() || player.world.inventory().stale() {
                return;
            }
            let own = player.own();
            let mut lines = vec!["#set hp_full".into()];
            if player.world.player().is_some_and(|own| own.level < level) {
                lines.insert(0, format!("#set level {level}"));
            }
            ask(helper, Some(own), lines);
            player.rest(1.2);
            self.weigh_gear(player, "at a new level");
            for _ in 0..4 {
                self.dress(player);
            }
            player.rest(2.5);
            ask(helper, Some(own), vec!["#set hp_full".into()]);
            player.rest(1.2);
            self.weigh_gear(player, "in new clothes");
        }
        self.agrees(player, "after dressing");
    }
}
