//! The five resist totals, which the inventory prints (`EQType`s 12 to 16)
//! and a liquid hazard is weighed against: fire for lava, cold for Velious
//! water.
//!
//! Titanium `eqgame.exe` works each total out once a tick and stores it for
//! the labels and the liquid routine 0x41d4ba. The bases are 0x418756 for
//! fire, 0x4188ef cold, 0x418608 magic, 0x418c4f poison and 0x418a40
//! disease, the totals 0x4187e4, 0x41897d, 0x4186ae, 0x418d1c and 0x418aef
//! (read R49-3c and the inventory read of 2026-12-22). Each adds its own
//! effect and effect 111 over buffs and alternate advancement (0x4106a3), a
//! class term (magic at 0x41873f, for one), and the items' own resists
//! (0x41b6b7). A label's colour goes by the base and advancement alone, so a
//! class term shows as lent. The cap that follows,
//! 0x4bb05d (read R49-3d), counts in the inventory ([`shown`]) and isn't
//! applied to a hazard: an amount reaches its floor of 10 at 120, so a cap of
//! 500 or more never changes it. Fire's cap matters only in the base-200
//! zones and isn't modelled there yet (checklist 6.491d).
//!
//! The routine always reports by the total it has, and so does this: a
//! contributor that can't be read here is left out, never the report. The
//! program knows every contributor, so [`Total::left_out`] is
//! labelled departure `unread-resist-left-out` in the amount, which the
//! caller counts (checklist 6.632).
use super::{Unavailable, modifiers::race};
use crate::{resources::Number, spellbook::SpellNames};
use eq_client_core::{
    GameDialect, ItemBonuses, PlayerState,
    buffs::Carried,
    hazards::TitaniumEnvironment,
    resources::{eqemu_current_equipment, eqemu_equipped_modifiers},
    world::ClientWorld,
};

/// The effect that makes the player invulnerable. With it the program
/// applies and sends nothing (0x41c905).
const DIVINE_AURA: u32 = 40;
/// The effect that raises every resist.
const ALL_RESISTS: u32 = 111;
/// The effect that raises one resist's cap.
const RESIST_CAP: u32 = 262;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Resist {
    Fire,
    Cold,
    Magic,
    Poison,
    Disease,
}

impl Resist {
    /// The resist a label's `EQType` shows.
    pub(crate) const fn labelled(kind: u32) -> Option<Self> {
        Some(match kind {
            12 => Self::Poison,
            13 => Self::Disease,
            14 => Self::Fire,
            15 => Self::Cold,
            16 => Self::Magic,
            _ => return None,
        })
    }

    const fn raised_by(self, effect: u32) -> bool {
        effect == ALL_RESISTS
            || effect
                == match self {
                    Self::Fire => 46,
                    Self::Cold => 47,
                    Self::Poison => 48,
                    Self::Disease => 49,
                    Self::Magic => 50,
                }
    }

    /// Its number among the caps effect 262 raises.
    const fn cap(self) -> i32 {
        match self {
            Self::Magic => 7,
            Self::Cold => 8,
            Self::Fire => 9,
            Self::Poison => 10,
            Self::Disease => 11,
        }
    }

    fn of(self, bonuses: &ItemBonuses) -> Option<i64> {
        match self {
            Self::Fire => bonuses.fire_resistance,
            Self::Cold => bonuses.cold_resistance,
            Self::Magic => bonuses.magic_resistance,
            Self::Poison => bonuses.poison_resistance,
            Self::Disease => bonuses.disease_resistance,
        }
        .map(i64::from)
    }

    /// The profile's value under the racial rule, which a Monk's levels past
    /// 50 raise for poison and disease.
    fn base(self, player: &PlayerState, race: u32, profile: TitaniumEnvironment) -> i64 {
        let monk = if player.class == Some(7) {
            (i64::from(player.level) - 50).max(0)
        } else {
            0
        };
        match self {
            Self::Fire => match race {
                9 => 5,
                128 => i64::from(profile.base_fire_resistance) + 5,
                _ => i64::from(profile.base_fire_resistance),
            },
            Self::Cold => match race {
                2 => 35,
                128 => i64::from(profile.base_cold_resistance) - 10,
                _ => i64::from(profile.base_cold_resistance),
            },
            Self::Magic => match race {
                3 | 8 | 330 => 30,
                _ => i64::from(profile.base_magic_resistance),
            },
            Self::Poison => {
                monk + match race {
                    8 | 11 => 20,
                    330 => 30,
                    _ => i64::from(profile.base_poison_resistance),
                }
            }
            Self::Disease => {
                monk + match race {
                    3 => 10,
                    11 => 20,
                    _ => i64::from(profile.base_disease_resistance),
                }
            }
        }
    }

    /// What the total adds for the class. A term of 4 or 8 gains a point a
    /// level past 49.
    fn class_term(self, player: &PlayerState) -> i64 {
        let level = i64::from(player.level);
        let schooled = |term: i64| term + (level - 49).max(0);
        match (self, player.class.unwrap_or_default()) {
            (Self::Magic, 1 | 16) => level / 2,
            (Self::Fire, 7) | (Self::Poison, 9) | (Self::Disease, 3) => schooled(8),
            (Self::Fire, 4)
            | (Self::Cold, 4 | 15)
            | (Self::Poison, 5)
            | (Self::Disease, 5 | 15) => schooled(4),
            _ => 0,
        }
    }

    /// What selected alternate advancement adds, None until all of it is
    /// known.
    fn advancement(
        self,
        world: &ClientWorld,
        player: &PlayerState,
        profile: TitaniumEnvironment,
    ) -> Option<Total> {
        let mut total = Total::default();
        if profile.has_alternate_advancement {
            let effects = world
                .alternate_advancement()
                .effects(player.class?, player.level)?;
            for effect in effects {
                let value = i64::from(effect.value);
                if self.raised_by(effect.id) {
                    total.amount += value;
                } else if effect.id == RESIST_CAP && effect.limit == self.cap() {
                    total.cap += value;
                }
            }
        }
        Some(total)
    }
}

/// The resist as the inventory prints it, within its cap: 500, or above level
/// 65 five times the level and 35. It has no floor. None before a profile that
/// carries it.
pub(crate) fn shown(world: &ClientWorld, spells: &SpellNames, resist: Resist) -> Option<Number> {
    let player = world.player()?;
    let profile = player.titanium_environment?;
    let total = total(world, spells, (player, profile), resist);
    let level = u16::from(player.level);
    let cap = if level > 65 {
        (i64::from(level) + 35) * 5
    } else {
        500
    };
    let inventory = world.worker_inventory();
    // A total for the server goes by what is worn now. A printed one is sure
    // only where the server has confirmed it, as an attribute's is.
    let confirmed = world.connected()
        && world.session_id().is_some()
        && player.class.is_some_and(|class| {
            eqemu_equipped_modifiers(inventory, class, player.race, level).is_ok()
        })
        && !crate::speed::stat_meal_moving(inventory, |item| {
            i32::from(resist.of(item).is_none_or(|value| value != 0))
        });
    let advancement = match resist {
        // The program leaves advancement out of poison's alone.
        Resist::Poison => 0,
        _ => resist
            .advancement(world, player, profile)
            .map_or(0, |total| total.amount),
    };
    Some(Number {
        value: total.amount.min(cap + total.cap),
        known: confirmed && total.left_out.is_none(),
        plain: resist.base(player, race(world, player), profile) + advancement,
    })
}

/// A resist total, as far as its contributors can be read.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Total {
    pub(super) amount: i64,
    /// What raises its cap.
    cap: i64,
    /// Whether Divine Aura turns every hazard into nothing.
    pub(super) invulnerable: bool,
    /// Why a contributor isn't in the amount: the first one found.
    pub(super) left_out: Option<Unavailable>,
}

impl Total {
    fn leave_out(&mut self, why: Unavailable) {
        self.left_out.get_or_insert(why);
    }

    fn add(&mut self, amount: Option<i64>, otherwise: Unavailable) {
        match amount {
            Some(amount) => self.amount += amount,
            None => self.leave_out(otherwise),
        }
    }

    fn merge(&mut self, other: Self) {
        self.amount += other.amount;
        self.cap += other.cap;
        self.invulnerable |= other.invulnerable;
        if let Some(why) = other.left_out {
            self.leave_out(why);
        }
    }
}

/// What one carried spell adds.
fn spell(spells: &SpellNames, carried: &Carried, dialect: GameDialect, resist: Resist) -> Total {
    let mut total = Total::default();
    let Some(mechanics) = spells.mechanics(carried.spell()) else {
        total.leave_out(Unavailable::Effects);
        return total;
    };
    for effect in &mechanics.effects {
        if effect.id == DIVINE_AURA {
            // What it does in a record that counts another way is unread.
            if carried.as_written() {
                total.invulnerable = true;
            } else {
                total.leave_out(Unavailable::Effects);
            }
        } else if effect.id == RESIST_CAP && effect.limit == resist.cap() {
            let amount = carried.amount(dialect, effect.id, effect.formula, |level| {
                effect.base_magnitude(level)
            });
            total.cap += amount.unwrap_or_default();
        } else if resist.raised_by(effect.id) {
            let amount = carried.amount(dialect, effect.id, effect.formula, |level| {
                effect.base_magnitude(level)
            });
            total.add(amount, Unavailable::Effects);
        }
    }
    total
}

/// The total for the player now.
pub(super) fn total(
    world: &ClientWorld,
    spells: &SpellNames,
    (player, profile): (&PlayerState, TitaniumEnvironment),
    resist: Resist,
) -> Total {
    let dialect = world.generation();
    let level = u16::from(player.level);
    let mut total = Total {
        amount: resist.base(player, race(world, player), profile) + resist.class_term(player),
        ..Total::default()
    };
    match resist.advancement(world, player, profile) {
        Some(advancement) => total.merge(advancement),
        None => total.leave_out(Unavailable::AlternateAdvancement),
    }
    let inventory = world.worker_inventory();
    let worn = eqemu_current_equipment(
        inventory,
        player.class.unwrap_or_default(),
        player.race,
        level,
    );
    if !worn.complete {
        total.leave_out(Unavailable::Equipment);
    }
    for (_, item) in worn.items {
        total.add(resist.of(&item.bonuses), Unavailable::Equipment);
        if let Some(worn) = item.worn {
            match Carried::worn(&worn, level) {
                Some(worn) => total.merge(spell(spells, &worn, dialect, resist)),
                None => total.leave_out(Unavailable::Effects),
            }
        }
    }
    for item in crate::speed::meals(inventory) {
        let meal = eq_client_core::resources::eqemu_equipment_by_level(&item.details, level);
        total.add(
            meal.as_ref().and_then(|meal| resist.of(&meal.bonuses)),
            Unavailable::Food,
        );
        if meal.is_some_and(|meal| meal.worn.is_some()) {
            total.leave_out(Unavailable::Food);
        }
    }
    let buffs = world.buffs();
    let pvp = world.pvp_rule();
    match buffs.carried() {
        Some(carried) => {
            for buff in carried {
                total.merge(spell(spells, &buff.under_pvp_rule(pvp), dialect, resist));
            }
        }
        None => total.leave_out(Unavailable::BuffSlots),
    }
    for landing in buffs.landings().filter(|landing| !landing.slotted) {
        // A landing in a proven slot counts as its record does. Any other
        // may have replaced a buff already counted, so its resist is left out.
        let carried = landing.summed();
        let mut landed = spell(spells, &carried.under_pvp_rule(pvp), dialect, resist);
        if !carried.settled() && landed.amount != 0 {
            landed.amount = 0;
            landed.leave_out(Unavailable::UnslottedModifier);
        }
        total.merge(landed);
    }
    total
}

#[cfg(test)]
mod tests {
    use super::super::aa_tests::{rank, receive, selected};
    use super::*;
    use crate::online::{OnlineState, testing};
    use eq_client_core::{Buff, SpellEffect, WorldEvent, inventory::InventoryUpdate};
    use std::collections::BTreeMap;

    const FIRE_BUFF: u32 = 40;
    const ALL_BUFF: u32 = 41;
    const AURA: u32 = 42;
    const UNKNOWN: u32 = 99;

    /// A synthetic spell with one fixed effect.
    fn spell_line(id: u32, effect: u32, base: i32) -> String {
        let mut fields = vec!["0".to_owned(); 183];
        fields[0] = id.to_string();
        fields[1] = "Synthetic effect".into();
        fields[20] = base.to_string();
        fields[70] = "100".into();
        fields[86] = effect.to_string();
        fields.join("^")
    }

    fn spells() -> SpellNames {
        SpellNames::parse(
            &[
                spell_line(FIRE_BUFF, 46, 15),
                spell_line(ALL_BUFF, ALL_RESISTS, 20),
                spell_line(AURA, DIVINE_AURA, 1),
            ]
            .join("\n"),
        )
    }

    fn online(advancement: bool, buffs: &[(u32, u8)]) -> OnlineState {
        let mut online = OnlineState::new(true);
        let mut player = testing::player(7);
        player.race = 1;
        player.class = Some(2);
        player.level = 28;
        player.titanium_environment = Some(TitaniumEnvironment {
            zone_id: 27,
            base_fire_resistance: 25,
            base_cold_resistance: 30,
            base_magic_resistance: 25,
            base_disease_resistance: 15,
            base_poison_resistance: 15,
            base_armor_class: 0,
            base_attack: 0,
            has_alternate_advancement: advancement,
        });
        testing::admit(&mut online, 5, player);
        testing::inventory(&mut online, InventoryUpdate::Snapshot(Vec::new()));
        testing::buffs(
            &mut online,
            buffs
                .iter()
                .zip(0..)
                .map(|(&(spell_id, bard_modifier), slot)| {
                    (
                        slot,
                        Buff {
                            spell_id,
                            caster_level: 20,
                            effect_type: 2,
                            bard_modifier,
                            duration_ticks: 10,
                            counters: 0,
                            caster_id: 7,
                        },
                    )
                })
                .collect::<BTreeMap<_, _>>(),
        );
        online
    }

    fn read(online: &OnlineState, resist: Resist) -> Total {
        let world = online.world();
        let player = world.player().unwrap();
        let profile = player.titanium_environment.unwrap();
        total(world, &spells(), (player, profile), resist)
    }

    fn known(amount: i64) -> Total {
        Total {
            amount,
            ..Total::default()
        }
    }

    fn missing(amount: i64, why: Unavailable) -> Total {
        Total {
            left_out: Some(why),
            ..known(amount)
        }
    }

    #[test]
    fn buffs_count_at_their_instruments_strength_and_an_unknown_one_is_left_out() {
        let buffed = online(false, &[(FIRE_BUFF, 10), (ALL_BUFF, 10)]);
        assert_eq!(read(&buffed, Resist::Fire), known(60));
        assert_eq!(read(&buffed, Resist::Cold), known(50));
        // A song played at twice its strength counts twice.
        let song = online(false, &[(FIRE_BUFF, 20)]);
        assert_eq!(read(&song, Resist::Fire), known(55));
        let unknown = online(false, &[(UNKNOWN, 10), (FIRE_BUFF, 10)]);
        assert_eq!(
            read(&unknown, Resist::Fire),
            missing(40, Unavailable::Effects)
        );
        let aura = online(false, &[(AURA, 10)]);
        assert!(read(&aura, Resist::Fire).invulnerable);
    }

    #[test]
    fn alternate_advancement_counts_once_known_and_never_empties_the_total() {
        let mut online = online(true, &[]);
        let waiting = missing(25, Unavailable::AlternateAdvancement);
        assert_eq!(read(&online, Resist::Fire), waiting);
        receive(&mut online, 5, selected(&[42]));
        assert_eq!(read(&online, Resist::Fire), waiting);
        receive(&mut online, 5, rank(42, &[(46, 5), (111, 2), (47, 9)]));
        assert_eq!(read(&online, Resist::Fire), known(32));
        assert_eq!(read(&online, Resist::Cold), known(41));
    }

    #[test]
    fn a_landing_without_a_slot_is_left_out_until_it_has_one() {
        let mut online = online(false, &[]);
        testing::news(
            &mut online,
            [WorldEvent::SpellEffect(SpellEffect {
                spell_id: u16::try_from(FIRE_BUFF).unwrap(),
                caster_level: 1,
                effect_flag: 4,
                instrument_modifier: 10,
                target_id: 7,
                caster_id: 7,
                spell_level: 1,
                push: None,
            })],
        );
        assert_eq!(
            read(&online, Resist::Fire),
            missing(25, Unavailable::UnslottedModifier)
        );
        assert_eq!(read(&online, Resist::Cold), known(30));
    }

    #[test]
    fn an_inventory_not_received_leaves_the_base_to_report_by() {
        let mut online = online(false, &[]);
        let player = online.world().player().unwrap().clone();
        testing::admit(&mut online, 6, player);
        assert_eq!(
            read(&online, Resist::Fire),
            missing(25, Unavailable::Equipment)
        );
    }

    /// The label's number for a character with nothing on, by race, class and
    /// level, and what the class adds, which counts as lent.
    fn bare(race: u32, class: u32, level: u8) -> [(i64, i64); 5] {
        let mut online = online(false, &[]);
        let mut player = online.world().player().unwrap().clone();
        (player.race, player.class, player.level) = (race, Some(class), level);
        player
            .titanium_environment
            .as_mut()
            .unwrap()
            .base_cold_resistance = 25;
        testing::admit(&mut online, 6, player);
        [16, 14, 15, 12, 13].map(|kind| {
            let resist = Resist::labelled(kind).unwrap();
            let number = shown(online.world(), &spells(), resist).unwrap();
            (number.value, number.value - number.plain)
        })
    }

    /// Magic, fire, cold, poison and disease, by the program's rules on a
    /// stock server's 25, 25, 25, 15 and 15.
    #[test]
    fn each_race_and_class_has_its_own_resists() {
        for (race, class, level, wanted, added) in [
            // A Human Warrior gains half their level in magic.
            (1, 1, 50, [50, 25, 25, 15, 15], [25, 0, 0, 0, 0]),
            (2, 16, 51, [50, 25, 35, 15, 15], [25, 0, 0, 0, 0]),
            // A Halfling Rogue's poison is 20, and 14 at level 55.
            (11, 9, 55, [25, 25, 25, 34, 20], [0, 0, 0, 14, 0]),
            (11, 9, 49, [25, 25, 25, 28, 20], [0, 0, 0, 8, 0]),
            (128, 7, 49, [25, 38, 15, 15, 15], [0, 8, 0, 0, 0]),
            // A Monk's levels are in the base of poison and disease.
            (128, 7, 60, [25, 49, 15, 25, 25], [0, 19, 0, 0, 0]),
            (8, 3, 50, [30, 25, 25, 20, 24], [0, 0, 0, 0, 9]),
            (3, 11, 60, [30, 25, 25, 15, 10], [0, 0, 0, 0, 0]),
            (9, 5, 50, [25, 5, 25, 20, 20], [0, 0, 0, 5, 5]),
            (330, 6, 60, [30, 25, 25, 30, 15], [0, 0, 0, 0, 0]),
            (4, 4, 51, [25, 31, 31, 15, 15], [0, 6, 6, 0, 0]),
            (9, 15, 60, [25, 5, 40, 15, 30], [0, 0, 15, 0, 15]),
        ] {
            let bare = bare(race, class, level);
            let row = format!("{race} {class} {level}");
            assert_eq!(bare.map(|(value, _)| value), wanted, "{row}");
            assert_eq!(bare.map(|(_, added)| added), added, "{row}");
        }
    }

    #[test]
    fn a_shown_resist_is_capped_and_can_fall_below_zero() {
        let names = SpellNames::parse(
            &[
                spell_line(FIRE_BUFF, 46, 600),
                spell_line(ALL_BUFF, 46, -90),
            ]
            .join("\n"),
        );
        for (spell, level, wanted) in [
            (FIRE_BUFF, 50, 500),
            (FIRE_BUFF, 65, 500),
            (FIRE_BUFF, 70, 525),
            (ALL_BUFF, 50, -65),
        ] {
            let mut online = online(false, &[(spell, 10)]);
            let mut player = online.world().player().unwrap().clone();
            player.level = level;
            let buffs = online.world().buffs().slots().unwrap().clone();
            testing::admit(&mut online, 5, player);
            testing::inventory(&mut online, InventoryUpdate::Snapshot(Vec::new()));
            testing::buffs(&mut online, buffs);
            let number = shown(online.world(), &names, Resist::Fire).unwrap();
            assert_eq!((number.value, number.plain), (wanted, 25), "level {level}");
        }
    }
}
