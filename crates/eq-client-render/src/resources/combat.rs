//! The armor class and the attack the inventory prints (`EQType`s 22 and 23),
//! as Titanium `eqgame.exe` works them out at every draw (0x559396, 0x559eb4;
//! program read of 2026-12-22). They are for show: the server fights by its
//! own.
//!
//! Left out: tribute items' armor class, the leadership abilities that raise
//! attack, and the one advancement that lets worn attack pass its cap (effect
//! 0x982).
use super::{
    Number, SkillCaps,
    attributes::{Attribute, Terms, berserk, cut, parts, real, whole},
};
use crate::spellbook::SpellNames;
use eq_client_core::{
    PlayerState, hazards::TitaniumEnvironment, inventory::InventorySlot, items::SkillModifier,
    resources::eqemu_current_equipment, skills::RESET, world::ClientWorld,
};

const DEFENSE: u32 = 15;
const OFFENSE: u32 = 33;
const HAND_TO_HAND: u32 = 28;
const ARCHERY: u32 = 7;
const THROWING: u32 = 51;

const PRIMARY: InventorySlot = InventorySlot(13);

/// The effect that lowers one skill. How much isn't worked out here.
const REDUCE_SKILL: Attribute = Attribute::Effect(122);

/// What both numbers need, gathered once.
struct Inputs<'a> {
    world: &'a ClientWorld,
    names: &'a SpellNames,
    caps: Option<&'a SkillCaps>,
    player: &'a PlayerState,
    modifiers: Vec<SkillModifier>,
    known: bool,
}

impl<'a> Inputs<'a> {
    fn new(
        world: &'a ClientWorld,
        names: &'a SpellNames,
        caps: Option<&'a SkillCaps>,
        player: &'a PlayerState,
    ) -> Self {
        let worn = eqemu_current_equipment(
            world.worker_inventory(),
            player.class.unwrap_or_default(),
            player.race,
            u16::from(player.level),
        );
        let mut inputs = Self {
            world,
            names,
            caps,
            player,
            modifiers: worn
                .items
                .iter()
                .filter_map(|(_, item)| item.bonuses.skill_modifier)
                .collect(),
            known: player.skills.is_some()
                && player.class.is_some()
                && player.intoxication.is_some()
                && player.titanium_environment.is_some(),
        };
        inputs.known &= inputs.sum(REDUCE_SKILL).0 == 0;
        inputs
    }

    fn sum(&mut self, of: Attribute) -> (i64, Terms) {
        let (value, terms, known) = parts(self.world, self.names, self.player, of);
        self.known &= known;
        (value, terms)
    }

    /// A skill as the program's sums take it (0x41ace9): the player's own,
    /// held to the program's cap for the class and level, with the best worn
    /// item's share of it. `EQEmu` allows a Rogue more hand to hand than the
    /// program counts.
    fn skill(&mut self, skill: u32) -> i64 {
        let own = usize::try_from(skill)
            .ok()
            .and_then(|skill| self.player.skills.as_ref()?.get(skill).copied())
            .filter(|value| *value < RESET)
            .map_or(0, i64::from);
        let class = self.player.class.unwrap_or_default();
        let cap = self
            .caps
            .and_then(|caps| caps.cap(class, skill, self.player.level));
        self.known &= cap.is_some();
        let own = cap.map_or(own, |cap| own.min(i64::from(cap)));
        own + best_share(&self.modifiers, skill, own)
    }

    fn profile(&self, add: impl Fn(&TitaniumEnvironment) -> i32) -> i64 {
        self.player
            .titanium_environment
            .as_ref()
            .map_or(0, |profile| i64::from(add(profile)))
    }

    /// The skill of what the player strikes with, None for an item without
    /// one.
    fn weapon(&mut self) -> Option<u32> {
        let Some(item) = self.world.worker_inventory().items().get(&PRIMARY) else {
            return Some(HAND_TO_HAND);
        };
        match item.rules.titanium_item_class {
            Some(0) if !item.is_unreadable() => weapon_skill(item.rules.item_type),
            Some(_) => Some(HAND_TO_HAND),
            None => {
                self.known = false;
                Some(HAND_TO_HAND)
            }
        }
    }

    fn drunk(&self) -> i64 {
        self.player.intoxication.map_or(0, i64::from)
    }
}

/// The most any one item adds to a skill (0x5e3210).
fn best_share(modifiers: &[SkillModifier], skill: u32, own: i64) -> i64 {
    modifiers
        .iter()
        .filter(|modifier| u32::try_from(modifier.skill) == Ok(skill))
        .map(|modifier| {
            let share = i64::from(modifier.percent) * own / 100;
            if modifier.limit > 0 {
                share.min(i64::from(modifier.limit))
            } else {
                share
            }
        })
        .max()
        .unwrap_or(0)
}

/// The skill an item type is swung by (0x479d99).
const fn weapon_skill(item_type: u8) -> Option<u32> {
    Some(match item_type {
        0 => 1,
        1 => 3,
        2 | 35 => 36,
        3 => 0,
        4 => 2,
        5 | 6 | 27 | 28 => ARCHERY,
        7 | 19 => THROWING,
        9 => return None,
        10 => DEFENSE,
        _ => HAND_TO_HAND,
    })
}

/// Drink above 40 clouds a fight's sums (0x41b016, 0x41eab3). None below it.
fn clouded(sum: i64, drunk: i64) -> Option<i64> {
    (drunk / 2 > 20).then(|| cut(sum, (real(110 - drunk / 2) * 0.01).min(1.0)))
}

/// What the armor class is worked out from.
#[derive(Clone, Copy, Default)]
struct Armor {
    class: u32,
    race: u32,
    level: i64,
    /// The worn items' and the profile's.
    items: i64,
    /// Effect 1's sum.
    spells: i64,
    avoidance: i64,
    defense: i64,
    agility: i64,
    weight: i64,
    drunk: i64,
}

impl Armor {
    /// 0x559396.
    fn shown(&self) -> i64 {
        (self.mitigation() + self.avoided()) * 1000 / 847
    }

    /// 0x41e800, without the cap below level 50, which the label leaves out.
    fn mitigation(&self) -> i64 {
        let cloth = matches!(self.class, 11..=14);
        let worn = if cloth {
            self.items
        } else {
            self.items * 4 / 3
        };
        let trained = (worn + self.trained()).max(0);
        let with_skill = trained
            + if cloth {
                self.defense / 2 + self.spells / 3
            } else {
                self.defense / 3 + self.spells / 4
            };
        let nimble = if self.agility > 70 {
            self.agility / 20
        } else {
            0
        };
        (with_skill + nimble).max(0)
    }

    /// What the class and the race add (0x417f8e).
    fn trained(&self) -> i64 {
        let level = self.level;
        let quick = match self.agility {
            ..=75 => 0,
            76..=79 => 1,
            80..=84 => 2,
            85..=89 => 3,
            90..=99 => 4,
            _ => 5,
        };
        let class = match self.class {
            7 => self.monk(),
            9 if level > 29 => ((level - 26) * quick / 4).min(12),
            15 if level > 10 => ((level - 6) * quick / 5).min(16),
            _ => 0,
        };
        let scales = if self.race == 128 {
            level.clamp(10, 35)
        } else {
            0
        };
        class + scales
    }

    /// A Monk's bonus fades with the load and turns into a loss. In what
    /// precision the program rounds is inferred.
    fn monk(&self) -> i64 {
        let (limit, light) = match self.level {
            ..=14 => (30, 14),
            15..=29 => (32, 15),
            30..=44 => (34, 16),
            45..=50 => (36, 17),
            51..=54 => (38, 18),
            55..=59 => (40, 20),
            60..=61 => (45, 24),
            62..=63 => (47, 24),
            64 => (50, 24),
            _ => (53, 24),
        };
        let full = real(self.level + 5);
        let mut bonus = 0;
        if self.weight < limit - 1 {
            let kept = if self.weight > light {
                (100.0 - (real(self.weight - light) * 6.667).min(100.0)) * 0.01
            } else {
                1.0
            };
            bonus += whole(full * kept.max(0.0) * 4.0 / 3.0);
        }
        if self.weight > limit + 1 {
            let lost = (real(self.weight - limit + 10) * 0.01).min(1.0);
            bonus -= whole(full * 4.0 / 3.0 * lost);
        }
        bonus
    }

    /// 0x41b016.
    fn avoided(&self) -> i64 {
        let sum =
            agile(self.agility, self.level) + self.defense * 400 / 225 + self.avoidance.min(100);
        clouded(sum, self.drunk).unwrap_or(sum).max(1)
    }
}

/// What agility adds to avoidance (0x418424).
fn agile(agility: i64, level: i64) -> i64 {
    let short = (200 - agility).max(0) / 5;
    match agility {
        ..=39 => (agility - 40) * 25 / 40,
        40..=60 => 0,
        61..=74 => (28 - short) * 2 / 3,
        _ => {
            let most = match level {
                ..=6 => 35,
                7..=19 => 55,
                20..=39 => 70,
                _ => 80,
            };
            (most - short) * 2 / 3
        }
    }
}

/// What the attack is worked out from.
#[derive(Clone, Copy, Default)]
struct Attack {
    ranger: bool,
    level: i64,
    berserk: bool,
    offense: i64,
    /// The skill of what the player strikes with, 0 without one.
    weapon: i64,
    /// Strength, or dexterity for bows and thrown weapons.
    attribute: i64,
    /// Effect 2 from buffs and advancement.
    spells: i64,
    /// The items' attack and worn effect 2, within their cap.
    worn: i64,
    /// The profile's.
    profile: i64,
    drunk: i64,
}

impl Attack {
    /// 0x559eb4.
    fn shown(&self) -> i64 {
        (self.offence() + self.strike()) * 1000 / 744
    }

    /// 0x41eab3.
    fn offence(&self) -> i64 {
        let sum = self.offense + 7 + self.weapon;
        clouded(sum, self.drunk)
            .unwrap_or_else(|| sum + if self.berserk { self.level * 2 / 5 } else { 0 })
            .max(1)
    }

    /// 0x41ebb3.
    fn strike(&self) -> i64 {
        let strong = if self.attribute > 74 {
            (2 * self.attribute - 150) / 3
        } else {
            0
        };
        let hunter = if self.ranger && self.level > 54 {
            4 * self.level - 216
        } else {
            0
        };
        (self.weapon + strong + self.spells + self.worn + hunter + self.profile).max(1)
    }
}

/// The armor class. Its colour counts only what buffs and worn spells add
/// (effects 1 and 55), so an item's own armor class leaves it grey.
pub(super) fn armor_class(
    world: &ClientWorld,
    names: &SpellNames,
    caps: Option<&SkillCaps>,
    player: &PlayerState,
) -> Number {
    let mut inputs = Inputs::new(world, names, caps, player);
    let (spells, lent) = inputs.sum(Attribute::Effect(1));
    let runes = inputs.sum(Attribute::Effect(55)).1;
    let weight = if player.class == Some(7) {
        let weight = super::attributes::weight(world, names);
        inputs.known &= weight.is_some_and(|weight| !weight.forecasted);
        weight.map_or(0, |weight| i64::from(weight.whole))
    } else {
        0
    };
    let armor = Armor {
        class: player.class.unwrap_or_default(),
        race: crate::breath::shown_race(world, player),
        level: i64::from(player.level),
        items: inputs.sum(Attribute::ItemArmor).0
            + inputs.profile(|profile| profile.base_armor_class),
        spells,
        avoidance: inputs.sum(Attribute::Avoidance).0,
        defense: inputs.skill(DEFENSE),
        agility: inputs.sum(Attribute::Agility).0,
        weight,
        drunk: inputs.drunk(),
    };
    let value = armor.shown();
    Number {
        value,
        known: inputs.known,
        plain: value - lent.lent() - runes.lent(),
    }
}

/// The attack. Its colour counts only what buffs and worn spells add.
pub(super) fn attack(
    world: &ClientWorld,
    names: &SpellNames,
    caps: Option<&SkillCaps>,
    player: &PlayerState,
) -> Number {
    let mut inputs = Inputs::new(world, names, caps, player);
    let added = inputs.sum(Attribute::AddedAttack).1;
    let cap = inputs.sum(Attribute::Effect(341)).0 + 250;
    let weapon = inputs.weapon();
    let attribute = match weapon {
        Some(ARCHERY | THROWING) => Attribute::Dexterity,
        _ => Attribute::Strength,
    };
    let attack = Attack {
        ranger: player.class == Some(4),
        level: i64::from(player.level),
        berserk: berserk(world, player).is_some(),
        offense: inputs.skill(OFFENSE),
        weapon: weapon.map_or(0, |skill| inputs.skill(skill)),
        attribute: inputs.sum(attribute).0,
        spells: added.buffs + added.advancement,
        worn: (added.items + added.worn).min(cap),
        profile: inputs.profile(|profile| profile.base_attack),
        drunk: inputs.drunk(),
    };
    let value = attack.shown();
    Number {
        value,
        known: inputs.known,
        plain: value - added.lent(),
    }
}

#[cfg(test)]
mod tests;
