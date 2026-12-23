//! What the client adds up for the player: each attribute as it is in force,
//! which Titanium's `EQType`s 5 to 11 print and its maxima are worked out from,
//! and what is added straight to the maxima, the armor class and the attack.
use crate::spellbook::SpellNames;
use eq_client_core::{
    BaseAttributes, GameDialect, ItemBonuses, PlayerState, buffs::Carried, world::ClientWorld,
};

mod estimate;

/// The effect that raises every attribute.
const ALL_ATTRIBUTES: u32 = 159;
/// The effect that raises one attribute's cap, or every one's.
const ATTRIBUTE_CAP: u32 = 262;

/// One of the sums.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Attribute {
    Strength,
    Stamina,
    Dexterity,
    Agility,
    Wisdom,
    Intelligence,
    Charisma,
    /// What is added to the maximum mana that the attributes give.
    AddedMana,
    /// What is added to the maximum endurance that the attributes give.
    AddedEndurance,
    /// The worn items' armor class. A meal's doesn't count (0x41e800).
    ItemArmor,
    /// The items' avoidance.
    Avoidance,
    /// What is added to the attack: effect 2 and the items' own.
    AddedAttack,
    /// What one effect adds up to.
    Effect(u32),
}

impl Attribute {
    /// The attribute a label's `EQType` shows.
    pub(crate) const fn labelled(kind: u32) -> Option<Self> {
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
    /// effect 262 raises, where it has either.
    const fn effects(self) -> (Option<u32>, Option<i32>) {
        match self {
            Self::Strength => (Some(4), Some(0)),
            Self::Stamina => (Some(7), Some(1)),
            Self::Dexterity => (Some(5), Some(3)),
            Self::Agility => (Some(6), Some(2)),
            Self::Wisdom => (Some(9), Some(4)),
            Self::Intelligence => (Some(8), Some(5)),
            Self::Charisma => (Some(10), Some(6)),
            Self::AddedMana => (Some(97), None),
            Self::AddedEndurance => (Some(190), None),
            Self::AddedAttack => (Some(2), None),
            Self::Effect(id) => (Some(id), None),
            Self::ItemArmor | Self::Avoidance => (None, None),
        }
    }

    pub(crate) const fn base(self, base: &BaseAttributes) -> i32 {
        match self {
            Self::Strength => base.strength,
            Self::Stamina => base.stamina,
            Self::Dexterity => base.dexterity,
            Self::Agility => base.agility,
            Self::Wisdom => base.wisdom,
            Self::Intelligence => base.intelligence,
            Self::Charisma => base.charisma,
            _ => 0,
        }
    }

    /// Whether food and drink count toward it.
    const fn fed(self) -> bool {
        !matches!(self, Self::ItemArmor | Self::Effect(_))
    }

    // A Titanium item with numbers at all has every one of them.
    fn of(self, item: &ItemBonuses) -> i32 {
        match self {
            Self::Strength => item.strength,
            Self::Stamina => item.stamina,
            Self::Dexterity => item.dexterity,
            Self::Agility => item.agility,
            Self::Wisdom => item.wisdom,
            Self::Intelligence => item.intelligence,
            Self::Charisma => item.charisma,
            Self::AddedMana => item.mana,
            Self::AddedEndurance => item.endurance,
            Self::ItemArmor => item.armor_class.unwrap_or_default(),
            Self::Avoidance => item.avoidance.unwrap_or_default(),
            Self::AddedAttack => item.attack.unwrap_or_default(),
            Self::Effect(_) => 0,
        }
    }

    /// The sum once drink has changed it (strength 0x418ebf, stamina 0x418f95,
    /// dexterity 0x419081, agility 0x41ba05, intelligence 0x41911e, wisdom
    /// 0x4191e4), and a warrior's berserk strength, which drink takes the
    /// place of. The program multiplies intelligence and wisdom by a fraction
    /// in double precision and cuts the result toward zero, so a whole one can
    /// come out one lower.
    fn after_drink(self, sum: i64, drunk: u32, berserk: Option<u8>) -> i64 {
        let steps = if drunk > 55 {
            (i64::from(drunk) - 40) / 16
        } else {
            0
        };
        match self {
            Self::Strength if drunk < 56 => {
                sum + berserk.map_or(0, |level| i64::from(level / 10) + 9)
            }
            Self::Strength | Self::Stamina => sum + steps,
            Self::Dexterity | Self::Agility => sum - steps,
            Self::Wisdom | Self::Intelligence if drunk > 0 => {
                cut(sum, (1.0 - f64::from(drunk) * 0.005).max(0.2))
            }
            _ => sum,
        }
    }
}

/// A sum of a few thousand at most, for the program's floating point steps.
pub(super) fn real(sum: i64) -> f64 {
    f64::from(i32::try_from(sum).unwrap_or(if sum < 0 { i32::MIN } else { i32::MAX }))
}

/// A result cut toward zero, as the program does.
#[expect(
    clippy::cast_possible_truncation,
    reason = "sums of a few thousand, cut as the program does"
)]
pub(super) const fn whole(result: f64) -> i64 {
    result as i64
}

/// A sum times a fraction, cut toward zero.
pub(super) fn cut(sum: i64, fraction: f64) -> i64 {
    whole(real(sum) * fraction)
}

/// The level of a warrior the server says is berserk.
pub(super) fn berserk(world: &ClientWorld, player: &PlayerState) -> Option<u8> {
    world.berserk().then_some(player.level)
}

/// What the player's effects take off a load, in percent (0x41bb06).
const LIGHTENED: Attribute = Attribute::Effect(221);

/// The weight the inventory shows, as far as its inputs are known.
pub(crate) fn weight(
    world: &ClientWorld,
    names: &SpellNames,
) -> Option<eq_client_core::inventory::DisplayWeight> {
    let lightened = world
        .player()
        .map_or(0, |player| value(world, names, player, LIGHTENED).0);
    world.display_weight(lightened).ok()
}

/// The Bazaar and the Barter hall, where a load doesn't slow (0x5f6d00,
/// 0x5f6cc0).
const MARKETS: [u16; 2] = [151, 346];

/// A sum of agility as low health and weight over strength leave it, in
/// `EQType` 8 alone (0x4193c5), cut toward zero. None where an input is
/// unknown. One state that lowers the health rule to level 1 (0x7864) isn't
/// decoded.
fn agility_left(world: &ClientWorld, names: &SpellNames, level: u8, sum: i64) -> Option<i64> {
    let (health, maximum) = world.titanium_hit_points()?;
    let healthy = if level <= 3 {
        1.0
    } else if health * 5 < maximum && health < 50 {
        0.5
    } else if health * 100 < maximum * 33 && health < 100 {
        0.75
    } else {
        1.0
    };
    let strength = total(world, names, Attribute::Strength)?.0;
    let lightened = total(world, names, LIGHTENED)?.0;
    let weight = i64::from(world.display_weight(lightened).ok()?.whole);
    let market = world
        .zone_number()
        .is_some_and(|zone| MARKETS.contains(&zone));
    Some(loaded(sum, healthy, (weight, strength), market))
}

/// Agility under a load: weight takes half of what it is over strength by, as
/// a part of strength. The program keeps the factor in single precision, so a
/// whole result can come out one lower.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a factor from 0 to 1, rounded as the program does"
)]
fn loaded(sum: i64, healthy: f64, (weight, strength): (i64, i64), market: bool) -> i64 {
    let factor = if weight <= strength {
        healthy
    } else if market {
        1.0
    } else {
        (healthy - real(weight - strength) / real(2 * strength)).max(0.0)
    };
    cut(sum, f64::from(factor as f32))
}

/// What a sum is made of, by where it comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Terms {
    /// The items' own numbers, a meal's among them.
    pub(crate) items: i64,
    /// The worn items' passive spells.
    pub(crate) worn: i64,
    pub(crate) advancement: i64,
    pub(crate) buffs: i64,
}

impl Terms {
    const fn sum(self) -> i64 {
        self.items + self.advancement + self.lent()
    }

    /// What buffs and worn spells add, which the program can tell from
    /// advancement (0x4106a3's tables).
    pub(crate) const fn lent(self) -> i64 {
        self.worn + self.buffs
    }
}

/// Where an effect comes from.
#[derive(Clone, Copy)]
enum Source {
    Worn,
    Advancement,
    Buff,
}

/// What is added to one attribute, and to its cap.
struct Bonuses {
    of: Attribute,
    terms: Terms,
    cap: i64,
}

impl Bonuses {
    const fn new(of: Attribute) -> Self {
        Self {
            of,
            terms: Terms {
                items: 0,
                worn: 0,
                advancement: 0,
                buffs: 0,
            },
            cap: 0,
        }
    }

    /// Whether an effect changes the attribute.
    const fn raises(&self, id: u32) -> bool {
        let (own, cap) = self.of.effects();
        matches!(own, Some(own) if own == id) || id == ALL_ATTRIBUTES && cap.is_some()
    }

    /// Whether an effect changes its cap.
    const fn raises_cap(&self, id: u32, limit: i32) -> bool {
        match self.of.effects().1 {
            Some(own) => id == ATTRIBUTE_CAP && (limit == -1 || limit == own),
            None => false,
        }
    }

    /// The whole sum within its cap, where it has one.
    fn capped(&self, sum: i64, level: u8) -> i64 {
        let cap = match level {
            _ if self.of.effects().1.is_none() => return sum,
            0 => i64::MAX, // Unknown level cannot establish an upper cap.
            1..=60 => 255,
            level => (i64::from(level) * 5 - 45 + self.cap).max(1),
        };
        sum.clamp(1, cap)
    }

    const fn add(&mut self, source: Source, id: u32, value: i64, limit: i32) {
        if self.raises(id) {
            *match source {
                Source::Worn => &mut self.terms.worn,
                Source::Advancement => &mut self.terms.advancement,
                Source::Buff => &mut self.terms.buffs,
            } += value;
        } else if self.raises_cap(id, limit) {
            self.cap += value;
        }
    }

    // Retain evaluable terms for the marked UI estimate, while returning None
    // unless every relevant term resolves for the complete calculation.
    fn spell(
        &mut self,
        source: Source,
        names: &SpellNames,
        carried: &Carried,
        dialect: GameDialect,
    ) -> Option<()> {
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
                    self.add(source, effect.id, value, effect.limit);
                }
                _ => complete = false,
            }
        }
        complete.then_some(())
    }
}

/// The sum now, and whether every contributing value is known.
pub(crate) fn value(
    world: &ClientWorld,
    names: &SpellNames,
    player: &PlayerState,
    of: Attribute,
) -> (i64, bool) {
    let (value, _, known) = parts(world, names, player, of);
    (value, known)
}

/// The sum now, what it is made of and whether every contributing value is
/// known.
pub(super) fn parts(
    world: &ClientWorld,
    names: &SpellNames,
    player: &PlayerState,
    of: Attribute,
) -> (i64, Terms, bool) {
    if let Some((value, terms)) = total(world, names, of) {
        return (value, terms, true);
    }
    let (value, terms) = estimate::known(world, names, player, of);
    (value, terms, false)
}

/// Calculates the sum only when all contributing values are known. A move the
/// server has yet to answer leaves none unknown: the program adds up the items
/// it holds (0x4212b3).
fn total(world: &ClientWorld, names: &SpellNames, of: Attribute) -> Option<(i64, Terms)> {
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
    let worn = eq_client_core::resources::eqemu_current_equipment(
        inventory,
        class,
        player.race,
        u16::from(level),
    );
    if inventory.stale() || !worn.complete {
        return None;
    }
    let mut bonuses = Bonuses::new(of);
    let (fed, exact) = crate::speed::meal_stat(inventory, u16::from(level), |item| of.of(item))?;
    if !exact {
        return None;
    }
    if of.fed() {
        bonuses.terms.items = fed;
    }
    for (_, item) in worn.items {
        bonuses.terms.items += i64::from(of.of(&item.bonuses));
        if let Some(worn) = item.worn {
            let worn = Carried::worn(&worn, u16::from(level))?;
            bonuses.spell(Source::Worn, names, &worn, world.generation())?;
        }
    }
    for effect in world.alternate_advancement().effects(class, level)? {
        bonuses.add(
            Source::Advancement,
            effect.id,
            i64::from(effect.value),
            effect.limit,
        );
    }
    for carried in world.buffs().summed()? {
        // A proven native model has already selected the record's level, type
        // and refresh choice, so its value needs no received slot. Any other
        // landing may replace a contributor, so only one that adds nothing
        // leaves the total known.
        bonuses.spell(Source::Buff, names, &carried, world.generation())?;
    }
    let sum = i64::from(of.base(&player.base_attributes?)) + bonuses.terms.sum();
    let mut value = of.after_drink(sum, player.intoxication?, berserk(world, player));
    if of == Attribute::Agility {
        value = agility_left(world, names, level, value)?;
    }
    Some((bonuses.capped(value, level), bonuses.terms))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drink_multiplies_intelligence_and_wisdom_in_double_precision() {
        for (sum, drunk, wanted) in [(90, 60, 62), (75, 64, 50), (100, 0, 100), (100, 200, 20)] {
            for of in [Attribute::Intelligence, Attribute::Wisdom] {
                assert_eq!(of.after_drink(sum, drunk, None), wanted, "{sum} at {drunk}");
            }
        }
    }

    #[test]
    fn a_load_takes_agility_in_single_precision_but_not_in_the_markets() {
        for (sum, healthy, load, market, wanted) in [
            (100, 1.0, (100, 100), false, 100),
            (100, 1.0, (110, 100), false, 94),
            (60, 1.0, (22, 20), false, 56),
            (100, 1.0, (150, 100), false, 75),
            (100, 0.5, (150, 100), false, 25),
            (100, 1.0, (400, 100), false, 0),
            // The Bazaar's factor of one takes low health's place too, and
            // only over the limit.
            (100, 0.5, (150, 100), true, 100),
            (100, 0.5, (100, 100), true, 50),
        ] {
            assert_eq!(loaded(sum, healthy, load, market), wanted, "{sum} {load:?}");
        }
    }
}
