//! Belongings drawn at random from the server's own item table.
use crate::player::{Dice, sql};
use std::collections::BTreeSet;

/// What the server's table says of an item, as far as the lab needs it.
#[derive(Clone, Debug)]
pub struct Item {
    pub id: u32,
    class: u32,
    bag_slots: i32,
    bag_size: i32,
    size: i32,
    slots: u32,
    classes: u32,
    races: u32,
    stackable: bool,
    charges: i32,
    level: u32,
    pub kind: i32,
    lore: bool,
}

pub fn table() -> Vec<Item> {
    let rows = sql(
        "SELECT id,itemclass,bagslots,bagsize,size,slots,classes,races,stackable,\
                    maxcharges,reqlevel,itemtype,LEFT(lore,1)='*' FROM items \
                    WHERE gmflag=0 AND minstatus=0 AND Name<>''",
    );
    rows.lines()
        .filter_map(|line| {
            let row: Vec<i64> = line
                .split('\t')
                .map(|cell| cell.parse().unwrap_or(0))
                .collect();
            let [
                id,
                class,
                bag_slots,
                bag_size,
                size,
                slots,
                classes,
                races,
                stackable,
                charges,
                level,
                kind,
                lore,
            ] = row[..]
            else {
                return None;
            };
            Some(Item {
                id: id as u32,
                class: class as u32,
                bag_slots: bag_slots as i32,
                bag_size: bag_size as i32,
                size: size as i32,
                slots: slots as u32,
                classes: classes as u32,
                races: races as u32,
                stackable: stackable == 1,
                charges: charges as i32,
                level: level as u32,
                kind: kind as i32,
                lore: lore != 0,
            })
        })
        .collect()
}

const fn race_bit(race: u32) -> u32 {
    match race {
        128 => 1 << 12,
        130 => 1 << 13,
        _ => 1 << (race - 1),
    }
}

/// What one character is given: slots are the server's own numbers.
pub struct Load<'a> {
    table: &'a [Item],
    race: u32,
    class: u32,
    lore: BTreeSet<u32>,
    stacks: Vec<u32>,
    pub rows: Vec<(i32, u32, i32)>,
}

impl<'a> Load<'a> {
    pub fn draw(table: &'a [Item], race: u32, class: u32, dice: &mut Dice) -> Self {
        let stackable: Vec<u32> = table
            .iter()
            .filter(|item| item.stackable && item.class == 0 && !item.lore && item.size <= 1)
            .map(|item| item.id)
            .collect();
        let stacks = (0..4)
            .filter_map(|_| dice.pick(&stackable).copied())
            .collect();
        let mut load = Self {
            table,
            race: race_bit(race),
            class: 1 << (class - 1),
            lore: BTreeSet::new(),
            stacks,
            rows: Vec::new(),
        };
        let mut two_handed = false;
        for slot in 1..=21 {
            if (slot == 14 && two_handed) || !dice.chance(75) {
                continue;
            }
            let (class, race) = (load.class, load.race);
            if let Some(item) = load.pick(dice, |item| {
                item.class == 0
                    && item.slots >> slot & 1 == 1
                    && item.classes & class != 0
                    && item.races & race != 0
                    && item.level <= 60
            }) {
                two_handed |= slot == 13 && [1, 4, 35].contains(&item.kind);
                load.put(slot, &item, dice);
            }
        }
        for (first, cells, count) in [(22, 250, 8), (2000, 2030, 8)] {
            for at in 0..count {
                if dice.chance(65) {
                    let Some(bag) = load.pick(dice, |item| item.class == 1 && item.bag_slots > 0)
                    else {
                        continue;
                    };
                    load.put(first + at, &bag, dice);
                    for cell in 0..bag.bag_slots {
                        load.fill(cells + at * 10 + cell, bag.bag_size, 60, dice);
                    }
                } else {
                    load.fill(first + at, 4, 70, dice);
                }
            }
        }
        load
    }

    fn pick(&mut self, dice: &mut Dice, fits: impl Fn(&Item) -> bool) -> Option<Item> {
        let from: Vec<&Item> = self
            .table
            .iter()
            .filter(|item| fits(item) && !self.lore.contains(&item.id))
            .collect();
        let item = (*dice.pick(&from)?).clone();
        if item.lore {
            self.lore.insert(item.id);
        }
        Some(item)
    }

    fn fill(&mut self, slot: i32, size: i32, percent: usize, dice: &mut Dice) {
        if !dice.chance(percent) {
            return;
        }
        let item = if dice.chance(35) {
            let stack = dice.pick(&self.stacks).copied();
            self.table
                .iter()
                .find(|item| Some(item.id) == stack && item.size <= size)
                .cloned()
        } else if dice.chance(8) {
            self.pick(dice, |item| item.class == 1 && item.size <= size)
        } else {
            self.pick(dice, |item| item.class != 1 && item.size <= size)
        };
        if let Some(item) = item {
            self.put(slot, &item, dice);
        }
    }

    fn put(&mut self, slot: i32, item: &Item, dice: &mut Dice) {
        let charges = if item.stackable {
            1 + dice.below(20) as i32
        } else if item.charges > 0 {
            1 + dice.below(item.charges as usize) as i32
        } else {
            1
        };
        self.rows.push((slot, item.id, charges));
    }

    /// Writes the load as character `id`'s only belongings.
    pub fn store(&self, id: &str) {
        let rows: Vec<String> = self
            .rows
            .iter()
            .map(|(slot, item, charges)| format!("({id},{slot},{item},{charges})"))
            .collect();
        sql(&format!("DELETE FROM character_inventory WHERE id={id}"));
        if !rows.is_empty() {
            sql(&format!(
                "INSERT INTO character_inventory (id,slotid,itemid,charges) VALUES {}",
                rows.join(",")
            ));
        }
    }
}
