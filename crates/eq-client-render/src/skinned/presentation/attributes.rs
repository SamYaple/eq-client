//! Titanium `EQType`s 5 to 11 are effective attributes, not the profile's base.
use crate::spellbook::SpellNames;
use eq_client_core::{
    BaseAttributes, GameDialect, ItemBonuses, buffs::Carried, world::ClientWorld,
};

mod estimate;

/// The effect that raises every attribute.
const ALL_ATTRIBUTES: u32 = 159;
/// The effect that raises one attribute's cap, or every one's.
const ATTRIBUTE_CAP: u32 = 262;

/// An attribute with a label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Attribute {
    Strength,
    Stamina,
    Dexterity,
    Agility,
    Wisdom,
    Intelligence,
    Charisma,
}

impl Attribute {
    /// The attribute a label's `EQType` shows.
    pub(super) const fn labelled(kind: u32) -> Option<Self> {
        Some(match kind {
            5 => Self::Strength,
            6 => Self::Stamina,
            7 => Self::Dexterity,
            8 => Self::Agility,
            9 => Self::Wisdom,
            10 => Self::Intelligence,
            11 => Self::Charisma,
            _ => return None,
        })
    }

    /// The effect that raises it alone, and its number among those whose cap
    /// effect 262 raises.
    const fn effects(self) -> (u32, i32) {
        match self {
            Self::Strength => (4, 0),
            Self::Stamina => (7, 1),
            Self::Dexterity => (5, 3),
            Self::Agility => (6, 2),
            Self::Wisdom => (9, 4),
            Self::Intelligence => (8, 5),
            Self::Charisma => (10, 6),
        }
    }

    pub(super) const fn base(self, base: &BaseAttributes) -> i32 {
        match self {
            Self::Strength => base.strength,
            Self::Stamina => base.stamina,
            Self::Dexterity => base.dexterity,
            Self::Agility => base.agility,
            Self::Wisdom => base.wisdom,
            Self::Intelligence => base.intelligence,
            Self::Charisma => base.charisma,
        }
    }

    const fn of(self, item: &ItemBonuses) -> i32 {
        match self {
            Self::Strength => item.strength,
            Self::Stamina => item.stamina,
            Self::Dexterity => item.dexterity,
            Self::Agility => item.agility,
            Self::Wisdom => item.wisdom,
            Self::Intelligence => item.intelligence,
            Self::Charisma => item.charisma,
        }
    }

    /// The sum once drink has changed it (strength 0x418ebf, stamina 0x418f95,
    /// dexterity 0x419081, agility 0x41ba05, intelligence 0x41911e, wisdom
    /// 0x4191e4). The program multiplies intelligence and wisdom by a fraction;
    /// that a whole result never rounds down there is inferred. When a sober
    /// character's strength gains level / 10 + 9 is unread.
    fn after_drink(self, sum: i64, drunk: u32) -> i64 {
        let drunk = i64::from(drunk);
        let steps = if drunk > 55 { (drunk - 40) / 16 } else { 0 };
        match self {
            Self::Strength | Self::Stamina => sum + steps,
            Self::Dexterity | Self::Agility => sum - steps,
            Self::Wisdom | Self::Intelligence => sum * (200 - drunk).max(40) / 200,
            Self::Charisma => sum,
        }
    }
}

/// A sum of agility as low health and weight over strength leave it, in
/// `EQType` 8 alone (0x4193c5), cut toward zero. None where an input is
/// unknown. Two states that waive it are unread.
fn agility_left(world: &ClientWorld, names: &SpellNames, level: u8, sum: i64) -> Option<i64> {
    let (health, maximum) = world.titanium_hit_points()?;
    let quarters = if level <= 3 {
        4
    } else if health * 5 < maximum && health < 50 {
        2
    } else if health * 100 < maximum * 33 && health < 100 {
        3
    } else {
        4
    };
    let strength = total(world, names, Attribute::Strength)?;
    let weight = i64::try_from(world.display_weight().ok()?.tenths / 10).ok()?;
    // Weight takes half of what it is over strength by, as a part of strength.
    let over = (weight - strength).max(0);
    Some(sum * (quarters * strength - 2 * over).max(0) / (4 * strength))
}

/// What is added to one attribute, and to its cap.
struct Bonuses {
    of: Attribute,
    amount: i64,
    cap: i64,
}

impl Bonuses {
    const fn new(of: Attribute) -> Self {
        Self {
            of,
            amount: 0,
            cap: 0,
        }
    }

    /// Whether an effect changes the attribute.
    const fn raises(&self, id: u32) -> bool {
        id == ALL_ATTRIBUTES || id == self.of.effects().0
    }

    /// Whether an effect changes its cap.
    const fn raises_cap(&self, id: u32, limit: i32) -> bool {
        id == ATTRIBUTE_CAP && (limit == -1 || limit == self.of.effects().1)
    }

    const fn add(&mut self, id: u32, value: i64, limit: i32) {
        if self.raises(id) {
            self.amount += value;
        } else if self.raises_cap(id, limit) {
            self.cap += value;
        }
    }

    // Retain evaluable terms for the marked UI estimate, while returning None
    // unless every relevant term resolves for the complete calculation.
    fn spell(&mut self, names: &SpellNames, carried: &Carried, dialect: GameDialect) -> Option<()> {
        let mut complete = true;
        for effect in &names.mechanics(carried.spell())?.effects {
            if !self.raises(effect.id) && !self.raises_cap(effect.id, effect.limit) {
                continue;
            }
            match carried.amount(dialect, effect.id, effect.formula, |level| {
                effect.base_magnitude(level)
            }) {
                // An unresolved landing may replace a counted contributor.
                Some(value) if value == 0 || carried.settled() => {
                    self.add(effect.id, value, effect.limit);
                }
                _ => complete = false,
            }
        }
        complete.then_some(())
    }
}

/// A present character always gets a numeric label. The marker means only
/// independently known inputs were included, not a complete or authoritative total.
pub(super) fn text(world: &ClientWorld, names: &SpellNames, of: Attribute) -> String {
    let Some(player) = world.player() else {
        return String::new();
    };
    total(world, names, of).map_or_else(
        || format!("~{}", estimate::known(world, names, player, of)),
        |value| value.to_string(),
    )
}

/// Calculates the shown attribute only when all contributing values are known.
fn total(world: &ClientWorld, names: &SpellNames, of: Attribute) -> Option<i64> {
    if !world.connected() || world.session_id().is_none() {
        return None;
    }
    let player = world.player()?;
    let level = player.level;
    if level == 0 {
        return None;
    }
    let class = player.class?;
    let inventory = world.worker_inventory();
    let equipment = eq_client_core::resources::eqemu_equipped_modifiers(
        inventory,
        class,
        player.race,
        u16::from(level),
    )
    .ok()?;
    let mut bonuses = Bonuses::new(of);
    bonuses.amount = crate::speed::known_food(inventory, u16::from(level), |item| of.of(item))?;
    for (_, item) in equipment {
        bonuses.amount += i64::from(of.of(&item.bonuses));
        if let Some(worn) = item.worn {
            let worn = Carried::worn(&worn, u16::from(level))?;
            bonuses.spell(names, &worn, world.generation())?;
        }
    }
    for effect in world.alternate_advancement().effects(class, level)? {
        bonuses.add(effect.id, i64::from(effect.value), effect.limit);
    }
    for carried in world.buffs().summed()? {
        // A proven native model has already selected the record's level, type
        // and refresh choice, so its value needs no received slot. Any other
        // landing may replace a contributor, so only one that adds nothing
        // leaves the total known.
        bonuses.spell(names, &carried, world.generation())?;
    }
    let sum = i64::from(of.base(&player.base_attributes?)) + bonuses.amount;
    let mut value = of.after_drink(sum, player.intoxication?);
    if of == Attribute::Agility {
        value = agility_left(world, names, level, value)?;
    }
    let cap = if level > 60 {
        i64::from(level) * 5 - 45 + bonuses.cap
    } else {
        255
    };
    Some(value.clamp(1, cap.max(1)))
}

#[cfg(test)]
#[path = "../tests/presentation_stamina.rs"]
mod tests;
