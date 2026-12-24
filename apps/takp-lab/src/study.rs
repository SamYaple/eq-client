//! The spellbook and the gems: spells moved, deleted, memorized and
//! forgotten at random, and compared with what the server has stored.
use crate::{Actor, player::Player, player::sql};
use eq_client_core::{BookActionStatus, ClientCommand, Posture, PostureCommand, SpellbookCommand};
use std::collections::BTreeMap;

fn stored(table: &str, id: &str) -> BTreeMap<u32, u32> {
    sql(&format!(
        "SELECT slot_id,spell_id FROM {table} WHERE id={id} ORDER BY slot_id"
    ))
    .lines()
    .filter_map(|line| {
        let (slot, spell) = line.split_once('\t')?;
        Some((slot.parse().ok()?, spell.parse().ok()?))
    })
    .collect()
}

fn shown(slots: &[Option<u32>]) -> BTreeMap<u32, u32> {
    slots
        .iter()
        .enumerate()
        .filter_map(|(slot, spell)| Some((slot as u32, (*spell)?)))
        .collect()
}

impl Actor<'_> {
    /// Writes spells this class can learn into random places of the book.
    pub fn learn(&mut self) {
        let rows = sql(&format!(
            "SELECT id,classes{0} FROM spells_new WHERE classes{0} BETWEEN 1 AND 60 ORDER BY id",
            self.class
        ));
        let spells: Vec<(u32, u8)> = rows
            .lines()
            .filter_map(|line| {
                let (id, level) = line.split_once('\t')?;
                Some((id.parse().ok()?, level.parse().ok()?))
            })
            .collect();
        println!("== {} can learn {} spells", self.name, spells.len());
        let mut book = BTreeMap::new();
        for _ in 0..40 {
            if let Some((spell, level)) = self.dice.pick(&spells).copied()
                && !book.values().any(|known| *known == spell)
            {
                book.insert(self.dice.below(90), spell);
                self.levels.insert(spell, level);
            }
        }
        let id = &self.id;
        for table in ["character_spells", "character_memmed_spells"] {
            sql(&format!("DELETE FROM {table} WHERE id={id}"));
        }
        if !book.is_empty() {
            let rows: Vec<String> = book
                .iter()
                .map(|(slot, spell)| format!("({id},{slot},{spell})"))
                .collect();
            sql(&format!(
                "INSERT INTO character_spells (id,slot_id,spell_id) VALUES {}",
                rows.join(",")
            ));
        }
    }

    fn sit(&mut self, player: &mut Player, posture: Posture) {
        let (spawn_id, stamp) = (player.own(), player.stamp());
        player.send(ClientCommand::Posture(
            stamp.on(PostureCommand::Set { spawn_id, posture }),
        ));
        player.rest(0.4);
    }

    /// Whether book and gems are the server's.
    pub fn knows(&mut self, player: &mut Player, when: &str) -> bool {
        for attempt in 0..3 {
            if !player.alive() {
                return true;
            }
            let Some(book) = player.world.spell_book() else {
                return true;
            };
            let (book, gems) = (shown(book.slots()), shown(&player.world.gems()));
            let kept = stored("character_spells", &self.id);
            let ready = stored("character_memmed_spells", &self.id);
            if book == kept && gems == ready {
                self.tally.count(format!("spells agreed {when}"));
                return true;
            }
            if attempt < 2 {
                player.rest(1.0);
                continue;
            }
            self.faults += 1;
            player.say(&format!("!! SPELLS DIFFER {when}"));
            for (what, client, server) in [("book", &book, &kept), ("gem", &gems, &ready)] {
                for slot in client
                    .keys()
                    .chain(server.keys())
                    .collect::<std::collections::BTreeSet<_>>()
                {
                    if client.get(slot) != server.get(slot) {
                        println!(
                            "   {} {what} {slot}: client {:?}, server {:?}",
                            self.name,
                            client.get(slot),
                            server.get(slot)
                        );
                    }
                }
            }
            self.history(player);
        }
        false
    }

    /// Sits down with the book and changes a few things in it.
    pub fn study(&mut self, player: &mut Player) {
        if player
            .world
            .spell_book()
            .is_none_or(|book| book.slots().iter().all(Option::is_none))
        {
            return;
        }
        self.sit(player, Posture::Sitting);
        for _ in 0..2 + self.dice.below(6) {
            if !player.alive() {
                return;
            }
            let Some(book) = player.world.spell_book() else {
                return;
            };
            let slots: Vec<Option<u32>> = book.slots().to_vec();
            let known: Vec<(u16, u32)> = slots
                .iter()
                .enumerate()
                .filter_map(|(slot, spell)| Some((slot as u16, (*spell)?)))
                .collect();
            let gems = player.world.gems();
            let Some((from, from_spell)) = self.dice.pick(&known).copied() else {
                return;
            };
            let (command, what) = match self.dice.below(100) {
                0..=39 => {
                    let to = self.dice.below(100) as u16;
                    // The server forgets a deleted spell only in its
                    // database, so one moved there would bring it back.
                    if to == from || self.deleted.contains(&to) {
                        continue;
                    }
                    let command = SpellbookCommand::Swap {
                        from,
                        to,
                        from_spell,
                        to_spell: slots.get(usize::from(to)).copied().flatten(),
                    };
                    (command, "moved a spell")
                }
                40..=49 => {
                    self.deleted.insert(from);
                    let command = SpellbookCommand::Delete {
                        slot: from,
                        spell_id: from_spell,
                    };
                    (command, "deleted a spell")
                }
                50..=79 => (
                    SpellbookCommand::Memorize {
                        gem: self.dice.below(8) as u8,
                        spell_id: from_spell,
                        // The session's own delay; the whole client polls.
                        preparation: None,
                    },
                    "memorized a spell",
                ),
                _ => {
                    let filled: Vec<(u8, u32)> = gems
                        .iter()
                        .enumerate()
                        .filter_map(|(gem, spell)| Some((gem as u8, (*spell)?)))
                        .collect();
                    let Some((gem, spell_id)) = self.dice.pick(&filled).copied() else {
                        continue;
                    };
                    (SpellbookCommand::Forget { gem, spell_id }, "forgot a spell")
                }
            };
            let stamp = player.stamp();
            player.send(ClientCommand::Spellbook(stamp.on(command)));
            self.tally.count(what);
            player.rest(0.3);
            if player
                .until("", 30.0, |player| {
                    (!matches!(
                        player.world.book_action_status(),
                        Some(
                            BookActionStatus::Preparing
                                | BookActionStatus::Submitted
                                | BookActionStatus::AwaitingReply
                                | BookActionStatus::Unconfirmed
                        )
                    ))
                    .then_some(())
                })
                .is_none()
            {
                self.tally.count("a book action stayed pending");
                player.say(&format!(
                    "!! a book action stayed pending: {:?}",
                    player.world.book_action_status()
                ));
            }
            if let Some(status) = player.world.book_action_status() {
                let status = format!("{what}: {status:?}");
                self.tally.count(status);
            }
        }
        self.sit(player, Posture::Standing);
        self.knows(player, "after studying");
    }
}
