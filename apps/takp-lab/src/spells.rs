//! Casting: gems pressed at random and disturbed in every way a cast can be,
//! and the client then compared with the server: whether the cast is over,
//! the gem comes back, and buffs, mana and posture are the server's.
use crate::{
    Actor,
    chores::{self, Ask},
    player::{Player, short, sql},
    walks::aside,
};
use anyhow::Result;
use eq_client_core::{
    CastCommand, CastProducerKey, ClientCommand, Posture, PostureCommand, PostureState, SpawnKind,
    SpellbookCommand,
    buffs::placement::Effect,
    world::{SpellCatalog, SpellTiming},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{OnceLock, mpsc::Sender},
    time::{Duration, Instant},
};

pub static BOOK: OnceLock<Book> = OnceLock::new();

/// What the client reads of one spell in its installed file.
pub struct Facts {
    pub name: String,
    recovery: u32,
    recast: u32,
    pub cast: u32,
    formula: u32,
    duration: u32,
    pub good: bool,
    target: u32,
    song: bool,
    effects: [Effect; 12],
}

impl Facts {
    /// Whether the caster stays where they are: no gate, port or bind.
    fn stays(&self) -> bool {
        const AWAY: [u32; 10] = [25, 26, 81, 82, 83, 88, 95, 104, 145, 205];
        !self.effects.iter().any(|effect| AWAY.contains(&effect.id))
    }
}

/// The server's own spells, as the client's installed file has them.
pub struct Book(BTreeMap<u32, Facts>);

impl Book {
    pub fn load() -> Self {
        let list = |prefix: &str| {
            (1..=12)
                .map(|number| format!("{prefix}{number}"))
                .collect::<Vec<_>>()
                .join(",")
        };
        let rows = sql(&format!(
            "SELECT id,recovery_time,recast_time,cast_time,buffdurationformula,buffduration,\
             goodEffect,{},{},{},{},name,targettype,classes8 FROM spells_new",
            list("effect_base_value"),
            list("max"),
            list("formula"),
            list("effectid")
        ));
        let mut all = BTreeMap::new();
        for line in rows.lines() {
            let cells: Vec<&str> = line.split('\t').collect();
            if cells.len() < 58 {
                continue;
            }
            let number = |at: usize| cells[at].parse::<i64>().unwrap_or(0);
            all.insert(
                number(0) as u32,
                Facts {
                    name: cells[55].to_owned(),
                    recovery: number(1) as u32,
                    recast: number(2) as u32,
                    cast: number(3) as u32,
                    formula: number(4) as u32,
                    duration: number(5) as u32,
                    good: number(6) != 0,
                    target: number(56) as u32,
                    song: number(57) != 255,
                    effects: std::array::from_fn(|slot| Effect {
                        base: number(7 + slot) as i32,
                        max: number(19 + slot) as i32,
                        formula: number(31 + slot) as u32,
                        id: number(43 + slot) as u32,
                    }),
                },
            );
        }
        println!("{} spells", all.len());
        Self(all)
    }

    /// How much faster these spells make the character, in percent, as the
    /// client works it out: a root holds, else the strongest snare counts,
    /// else the fastest gain. All cast at level 60.
    pub fn pace(&self, spells: impl Iterator<Item = u32>) -> i16 {
        const MOVEMENT: u32 = 3;
        const ROOT: u32 = 99;
        let (mut gain, mut loss) = (0, 0);
        for effect in spells
            .filter_map(|spell| self.0.get(&spell))
            .flat_map(|facts| &facts.effects)
        {
            if effect.id == ROOT {
                return -1000;
            }
            if effect.id != MOVEMENT {
                continue;
            }
            let more = match effect.formula {
                101 => 30,
                102..=105 => 60 * (effect.formula as i32 - 101),
                _ => 0,
            };
            let most = if effect.max == 0 {
                i32::MAX
            } else {
                effect.max.abs()
            };
            let much = (effect.base.abs() + more).min(most);
            if effect.base < 0 {
                loss = loss.min(-much);
            } else {
                gain = gain.max(much);
            }
        }
        (if loss < 0 { loss.max(-999) } else { gain }) as i16
    }

    pub fn name(&self, spell: u32) -> &str {
        self.0.get(&spell).map_or("?", |facts| facts.name.as_str())
    }
}

impl SpellCatalog for Book {
    fn timing(&self, spell: u32) -> Option<SpellTiming> {
        self.0.get(&spell).map(|facts| SpellTiming {
            recovery_ms: facts.recovery,
            recast_ms: facts.recast,
        })
    }

    fn cast_duration(&self, spell: u32) -> Option<Duration> {
        self.0
            .get(&spell)
            .map(|facts| Duration::from_millis(u64::from(facts.cast)))
    }

    fn instant_effect(&self, spell: u32) -> bool {
        self.0
            .get(&spell)
            .is_some_and(|facts| facts.formula == 0 && facts.duration == 0)
    }

    fn effect_ids(&self, spell: u32) -> Option<[u32; 12]> {
        self.0
            .get(&spell)
            .map(|facts| facts.effects.map(|effect| effect.id))
    }

    fn placement_effects(&self, spell: u32) -> Option<[Effect; 12]> {
        self.0.get(&spell).map(|facts| facts.effects)
    }

    fn bard_level(&self, spell: u32) -> Option<bool> {
        self.0.get(&spell).map(|facts| facts.song)
    }

    fn target_type(&self, spell: u32) -> Option<u32> {
        self.0.get(&spell).map(|facts| facts.target)
    }

    fn feigns(&self, spell: u32) -> bool {
        self.0
            .get(&spell)
            .is_some_and(|facts| facts.effects.iter().any(|effect| effect.id == 74))
    }
}

/// What an enemy casts at the player: stuns, a mesmerization, a fear, two
/// charms, a root, blindness, and a statue's sleep. All land easily.
const TROUBLE: [u32; 9] = [2047, 3624, 2839, 3001, 2838, 3906, 3165, 3166, 3961];

/// A banker beside the players, who casts what the game master says.
const TROUBLEMAKER: &str = "Soris_Silverfield";

/// Buffs in the server's list, by their place.
pub fn listed(words: &[String]) -> BTreeMap<u32, u32> {
    words
        .iter()
        .filter_map(|line| {
            let (before, after) = line.split_once(":   spellid: ")?;
            let slot = before.rsplit(|c: char| !c.is_ascii_digit()).next()?;
            Some((slot.parse().ok()?, after.split(' ').next()?.parse().ok()?))
        })
        .collect()
}

/// The buffs the client shows, and the places it knows.
pub fn shown(player: &Player) -> (BTreeMap<u32, u32>, BTreeSet<u32>) {
    let buffs = player.world.buffs();
    let mut places: BTreeMap<u32, u32> = buffs
        .slots()
        .map(|slots| {
            slots
                .iter()
                .map(|(slot, buff)| (*slot, buff.spell_id))
                .collect()
        })
        .unwrap_or_default();
    places.extend(
        buffs
            .modelled()
            .iter()
            .map(|(slot, spell)| (*slot, u32::from(*spell))),
    );
    (places, buffs.spells().collect())
}

pub fn set_posture(player: &mut Player, posture: Posture) {
    let (spawn_id, stamp) = (player.own(), player.stamp());
    player.send(ClientCommand::Posture(
        stamp.on(PostureCommand::Set { spawn_id, posture }),
    ));
}

/// A few steps to the side and back.
pub fn stroll(player: &mut Player, far: f32) {
    aside(player, far);
    aside(player, -far);
}

/// `#Guard_Helminth`, level 35 with 2,512 hit points: no faction, no loot, no
/// spells and no immunities, strong enough to live a while.
pub const FOE: u32 = 45_005;

impl Actor<'_> {
    /// Eight spells this class can cast, and what they use up.
    fn fill_gems(&mut self, book: &Book) {
        let known: Vec<u32> = sql(&format!(
            "SELECT id FROM spells_new WHERE classes{} BETWEEN 1 AND 60 AND cast_time<=9000 \
             AND not_player_spell=0 ORDER BY id",
            self.class
        ))
        .lines()
        .filter_map(|id| id.parse().ok())
        .filter(|id| book.0.get(id).is_some_and(Facts::stays))
        .collect();
        let mut chosen = BTreeSet::new();
        for _ in 0..400 {
            let Some(id) = self.dice.pick(&known).copied() else {
                break;
            };
            // Half of them slow enough to be disturbed.
            let slow = book.0.get(&id).is_some_and(|facts| facts.cast >= 2_000);
            if chosen.len() < 8 && (slow || chosen.len() >= 4 || self.class == 8) {
                chosen.insert(id);
            }
        }
        let id = &self.id;
        let rows: Vec<String> = chosen
            .iter()
            .enumerate()
            .map(|(slot, spell)| format!("({id},{slot},{spell})"))
            .collect();
        for table in ["character_spells", "character_memmed_spells"] {
            sql(&format!("DELETE FROM {table} WHERE id={id}"));
            sql(&format!(
                "INSERT INTO {table} (id,slot_id,spell_id) VALUES {}",
                rows.join(",")
            ));
        }
        println!(
            "== {} has the spells {:?}",
            self.name,
            chosen
                .iter()
                .map(|spell| format!("{spell} {}", book.name(*spell)))
                .collect::<Vec<_>>()
        );
        // What they use up, now and then left out.
        let list = chosen
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let needed = sql(&format!(
            "SELECT DISTINCT i.id,IF(i.stackable=1,LEAST(i.stacksize,20),1) FROM spells_new s \
             JOIN items i ON i.id IN (s.components1,s.components2,s.components3,s.components4) \
             WHERE s.id IN ({list})"
        ));
        sql(&format!(
            "DELETE FROM character_inventory WHERE id={id} AND (slotid BETWEEN 22 AND 29 OR slotid BETWEEN 250 AND 329)"
        ));
        for (at, row) in needed.lines().take(8).enumerate() {
            let Some((item, count)) = row.split_once('\t') else {
                continue;
            };
            if self.dice.chance(80) {
                sql(&format!(
                    "INSERT INTO character_inventory (id,slotid,itemid,charges) VALUES ({id},{},{item},{count})",
                    22 + at
                ));
            }
        }
    }

    fn fault(&mut self, player: &Player, what: &str) {
        self.faults += 1;
        player.say(&format!("!! {what}"));
        for line in player.seen.iter().rev().take(16).rev() {
            println!("   {} saw {line}", self.name);
        }
        for line in player.asked.iter().rev().take(6).rev() {
            println!("   {} did {line}", self.name);
        }
    }

    /// Whether the client says that nothing is being cast.
    fn idle(player: &Player) -> bool {
        !player.world.casting().holds_actions()
    }

    /// Presses one gem and disturbs it. False if something stayed behind.
    fn one_cast(&mut self, player: &mut Player, helper: &Sender<Ask>, prey: Option<u16>) -> bool {
        let Some(book) = BOOK.get() else { return false };
        let gems = |player: &Player| -> Vec<(u8, u32)> {
            let gems = player.world.gems();
            let known = gems.iter().enumerate();
            known
                .filter_map(|(gem, spell)| Some((gem as u8, (*spell)?)))
                .collect()
        };
        if gems(player).is_empty() {
            // A death that was over before anybody looked.
            self.gems_again(player, helper);
        }
        let gems = gems(player);
        let Some((gem, spell)) = self.dice.pick(&gems).copied() else {
            self.fault(player, "NO GEMS LEFT");
            return false;
        };
        let Some(facts) = book.0.get(&spell) else {
            return true;
        };
        let own = player.own();
        let target = match (self.dice.below(100), prey) {
            (0..=84, Some(prey)) if !facts.good => prey,
            (85..=94, Some(prey)) => prey,
            _ => own,
        };
        if player
            .world
            .target_intent()
            .and_then(|state| state.spawn_id)
            != Some(target)
        {
            crate::tour::select(player, target);
        }
        // Another cast's end, this gem's return, and the end of a stun.
        let ready = player.until("", 14.0, |player| {
            let casting = player.world.casting();
            (casting.cast.is_none()
                && casting.pending.is_none()
                && !player.world.is_stunned()
                && casting
                    .gem_cast_wait(gem, spell, None, Instant::now())
                    .is_some_and(|wait| wait.is_zero()))
            .then_some(())
        });
        if !player.alive() || player.world.is_dead() {
            return true;
        }
        if ready.is_none() {
            let casting = player.world.casting();
            let wait = casting.gem_cast_wait(gem, spell, None, Instant::now());
            let long = wait.is_some_and(|wait| wait > Duration::from_secs(4));
            if !long || casting.cast.is_some() || casting.pending.is_some() {
                let state = format!(
                    "NOT READY after 14 s: {spell} {} cast {:?} pending {:?} singing {:?} stunned {} wait {wait:?}",
                    facts.name,
                    casting.cast,
                    casting.pending,
                    casting.singing,
                    player.world.is_stunned()
                );
                self.fault(player, &state);
                return false;
            }
            self.tally.count("a gem with a long way back");
            return true;
        }
        if player.world.posture(own) != Some(PostureState::Standing) {
            set_posture(player, Posture::Standing);
            let up = player.until("", 3.0, |player| {
                (player.world.posture(own) == Some(PostureState::Standing)).then_some(())
            });
            if up.is_none() && player.alive() && !player.world.is_dead() {
                let posture = player.world.posture(own);
                self.tally.count(format!("would not stand: {posture:?}"));
                player.rest(2.0);
                return true;
            }
        }
        player.seen.clear();
        let Some(request_id) = player.world.reserve_cast_producer_id() else {
            self.tally.count("no number for a cast");
            return true;
        };
        let (session, stamp) = (player.session(), player.stamp());
        player.send(ClientCommand::Casting(stamp.on(CastCommand::Spell {
            request_id,
            gem,
            spell_id: spell,
            target_id: target,
        })));
        player
            .world
            .queued_cast_producer(session, CastProducerKey::Gem { request_id });
        let lasts = facts.cast as f32 / 1000.0;
        player.rest(lasts * self.dice.below(90) as f32 / 100.0);
        let trouble = self.disturb(player, helper);
        let over = player.until("", lasts + 6.0, |player| Self::idle(player).then_some(()));
        if !player.alive() || player.world.is_dead() {
            self.tally.count("died or left while casting");
            return true;
        }
        if player.world.casting().singing.is_some() {
            player.rest(self.dice.below(130) as f32 / 10.0);
            let stamp = player.stamp();
            player.send(ClientCommand::Casting(stamp.on(CastCommand::StopSong)));
            let quiet = player.until("", 4.0, |player| {
                player.world.casting().singing.is_none().then_some(())
            });
            if quiet.is_none() && player.alive() && !player.world.is_dead() {
                self.fault(player, &format!("SONG WOULD NOT STOP: {spell}"));
                return false;
            }
        }
        let ended = Self::ending(player, own);
        self.tally.count(format!("{trouble}: {ended}"));
        if over.is_none() && !Self::idle(player) {
            let casting = player.world.casting();
            let state = format!(
                "CAST STUCK: {spell} {} at {target} with {trouble}: cast {:?} pending {:?}",
                facts.name, casting.cast, casting.pending
            );
            self.fault(player, &state);
            return false;
        }
        true
    }

    /// How the last cast ended, in the session's own words.
    fn ending(player: &Player, own: u16) -> String {
        let number = |text: &str, key: &str| {
            text.split_once(key).map(|(_, rest)| {
                rest.chars()
                    .take_while(char::is_ascii_digit)
                    .collect::<String>()
            })
        };
        let mine = format!("caster_id: {own},");
        let mut began = false;
        for text in &player.seen {
            if text.contains("Refused") && !text.starts_with("Target") {
                return short(text, 220);
            }
            if text.starts_with("Spell(Began") && text.contains(&mine) {
                began = true;
            }
            if text.starts_with("notice CastInterrupted") {
                return format!(
                    "line {}{}",
                    number(text, "string_id: ").unwrap_or_default(),
                    if began { "" } else { ", never began" }
                );
            }
        }
        if began { "went on" } else { "never began" }.to_owned()
    }

    /// One of the things that come between a caster and their spell.
    fn disturb(&mut self, player: &mut Player, helper: &Sender<Ask>) -> &'static str {
        let own = player.own();
        match self.dice.below(100) {
            0..=29 => "undisturbed",
            30..=41 => {
                let far = 1.0 + self.dice.below(8) as f32;
                stroll(player, far);
                "walked"
            }
            42..=48 => {
                set_posture(player, Posture::Sitting);
                "sat down"
            }
            49..=55 => {
                set_posture(player, Posture::Ducking);
                "ducked"
            }
            56..=62 => {
                let stamp = player.stamp();
                player.send(ClientCommand::Casting(stamp.on(CastCommand::Stop)));
                "stopped it"
            }
            63..=69 => {
                chores::through(player, helper, Some(own), vec!["#damage 40".into()]);
                "was hit"
            }
            70..=76 => {
                crate::tour::select(player, own);
                "took themselves as the target"
            }
            _ => {
                let maker = player
                    .world
                    .spawns()
                    .values()
                    .find(|spawn| spawn.state.name.starts_with(TROUBLEMAKER))
                    .map(|spawn| spawn.state.spawn_id);
                let Some(maker) = maker else {
                    return "found no troublemaker";
                };
                let spell = self.dice.pick(&TROUBLE).copied().unwrap_or(2047);
                chores::through(
                    player,
                    helper,
                    Some(maker),
                    vec![format!("#npccast {own} {spell}")],
                );
                self.recover(player, helper, spell);
                "an enemy's spell"
            }
        }
    }

    /// Waits until the server has the spell no more, and sees whether the
    /// client is as free as the server says.
    fn recover(&mut self, player: &mut Player, helper: &Sender<Ask>, spell: u32) {
        let own = player.own();
        let name = BOOK.get().map_or("?", |book| book.name(spell)).to_owned();
        player.rest(3.5);
        let mut held = false;
        for _ in 0..14 {
            if !player.alive() || player.world.is_dead() {
                return;
            }
            let answer = chores::through(player, helper, Some(own), vec!["#show buffs".into()]);
            if !listed(&answer.words).values().any(|other| *other == spell) {
                break;
            }
            held = true;
            player.rest(4.0);
        }
        self.tally.count(format!(
            "enemy: {spell} {name} {}",
            if held { "held" } else { "at once or resisted" }
        ));
        player.rest(2.0);
        if player.world.is_stunned() {
            self.fault(player, &format!("STILL STUNNED after {spell} {name}"));
        }
    }

    /// Whether buffs, mana and posture are the server's, once all is quiet.
    fn quiet(&mut self, player: &mut Player, helper: &Sender<Ask>) {
        let mut last = Vec::new();
        for attempt in 0..3 {
            player.until("", 12.0, |player| Self::idle(player).then_some(()));
            player.rest(if attempt == 0 { 1.0 } else { 7.0 });
            if !player.alive() || player.world.is_dead() {
                return;
            }
            let own = player.own();
            let answer = chores::through(
                player,
                helper,
                Some(own),
                vec!["?posture".into(), "#show buffs".into(), "#save".into()],
            );
            player.rest(0.8);
            let server = listed(&answer.words);
            let (places, all) = shown(player);
            last.clear();
            let theirs: BTreeSet<u32> = server.values().copied().collect();
            let book = BOOK.get();
            let named = |spells: Vec<u32>| {
                spells
                    .iter()
                    .map(|spell| format!("{spell} {}", book.map_or("?", |book| book.name(*spell))))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            if theirs != all {
                last.push(format!(
                    "BUFFS DIFFER: only the server has [{}], only the client has [{}]",
                    named(theirs.difference(&all).copied().collect()),
                    named(all.difference(&theirs).copied().collect())
                ));
            }
            for (slot, spell) in &places {
                if server.get(slot) != Some(spell) && theirs.contains(spell) {
                    last.push(format!(
                        "BUFF PLACE DIFFERS: the client has {spell} at {slot}, the server has {:?}",
                        server
                            .iter()
                            .filter(|(_, id)| *id == spell)
                            .collect::<Vec<_>>()
                    ));
                }
            }
            let mana = sql(&format!(
                "SELECT mana FROM character_data WHERE id={}",
                self.id
            ))
            .parse::<i64>()
            .unwrap_or(0);
            let seen = player.world.vitals().mana.map_or(0, i64::from);
            if (mana - seen).abs() > 120 {
                last.push(format!("MANA DIFFERS: client {seen}, server {mana}"));
            }
            let posture = format!("{:?}", player.world.posture(own));
            if answer.words.first().is_some_and(|other| *other != posture) {
                last.push(format!(
                    "POSTURE DIFFERS: client {posture}, the game master sees {:?}",
                    answer.words.first()
                ));
            }
            if last.is_empty() {
                self.tally.count("agreed at rest");
                return;
            }
        }
        for line in &last {
            self.fault(player, line);
        }
    }

    /// A death takes the memorized spells away; the player memorizes them
    /// again from the book.
    fn gems_again(&mut self, player: &mut Player) {
        let shown = player.world.gems().iter().flatten().count();
        self.tally
            .count(format!("came back from a death with {shown} gems"));
        let kept: Vec<(u8, u32)> = sql(&format!(
            "SELECT slot_id,spell_id FROM character_spells WHERE id={} AND slot_id<8",
            self.id
        ))
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter_map(|(slot, spell)| Some((slot.parse().ok()?, spell.parse().ok()?)))
        .collect();
        set_posture(player, Posture::Sitting);
        player.rest(0.5);
        for (gem, spell_id) in kept {
            let stamp = player.stamp();
            player.send(ClientCommand::Spellbook(stamp.on(
                SpellbookCommand::Memorize {
                    gem,
                    spell_id,
                    // The session's own delay; the whole client polls.
                    preparation: None,
                },
            )));
            let there = player.until("", 30.0, |player| {
                (player.world.gems().get(usize::from(gem)).copied().flatten() == Some(spell_id))
                    .then_some(())
            });
            if there.is_none() {
                self.fault(player, &format!("GEM {gem} WITHOUT ITS SPELL {spell_id}"));
            }
        }
        set_posture(player, Posture::Standing);
        player.rest(0.5);
    }

    pub fn cast_about(&mut self, end: Instant, helper: &Sender<Ask>) -> Result<()> {
        self.prepare()?;
        if let Some(book) = BOOK.get() {
            self.fill_gems(book);
        }
        let mut player = self.enter()?;
        player.listening = true;
        let mut prey: Option<u16> = None;
        let mut rounds = 0;
        while Instant::now() < end {
            if let Some(why) = player.ended.clone() {
                self.tally.count(format!("thrown out: {why}"));
                self.fault(&player, "THROWN OUT");
                player.stop();
                std::thread::sleep(Duration::from_secs(15));
                player = self.enter()?;
                player.listening = true;
                continue;
            }
            player.pump();
            if player.world.is_dead() || !player.world.in_world() {
                self.tally.count("died");
                let back = player.until("", 90.0, |player| {
                    (player.world.in_world() && !player.world.is_dead()).then_some(())
                });
                if back.is_none() && player.alive() {
                    self.fault(&player, "NOT BACK 90 s after a death");
                }
                player.rest(2.0);
                self.gems_again(&mut player);
                continue;
            }
            let there = prey.is_some_and(|id| {
                player
                    .world
                    .spawn(id)
                    .is_some_and(|spawn| spawn.state.kind == SpawnKind::Npc)
            });
            if !there {
                prey = chores::through(
                    &mut player,
                    helper,
                    None,
                    vec![format!("#npctypespawn {FOE}")],
                )
                .target;
                player.rest(1.0);
            }
            let low = player.world.vitals().mana.is_some_and(|mana| mana < 500);
            let hurt = player.reported.is_some_and(|(now, most)| now * 2 < most);
            if (low && self.dice.chance(60)) || hurt {
                let own = player.own();
                chores::through(
                    &mut player,
                    helper,
                    Some(own),
                    vec!["#set mana_full".into(), "#set hp_full".into()],
                );
            }
            rounds += 1;
            let clean = self.one_cast(&mut player, helper, prey);
            if rounds % 5 == 0 || !clean {
                self.quiet(&mut player, helper);
            }
        }
        self.tally.0.insert("casts asked for".into(), rounds);
        player.camp();
        player.stop();
        Ok(())
    }
}
