//! The resist total a liquid hazard is weighed against: fire for lava, cold
//! for Velious water.
//!
//! Titanium `eqgame.exe` works each total out once a tick and stores it for
//! the liquid routine 0x41d4ba. Fire's base is 0x418756 and its total
//! 0x4187e4; cold's are 0x4188ef and 0x41897d (read R49-3c). Each adds its
//! own effect (46 or 47) and effect 111 over buffs and alternate
//! advancement (0x4106a3), a class term, and the items' own resists
//! (0x41b6b7). The cap that follows, 0x4bb05d kind 8 (read R49-3d), is 500
//! plus effect 262's raise at these levels, and isn't applied: an amount
//! reaches its floor of 10 at 120, so a cap of 500 or more never changes it.
//! Fire's cap matters only in the base-200 zones and isn't modelled yet
//! (checklist 6.491d).
//!
//! The routine always reports by the total it has, and so does this: a
//! contributor that can't be read here is left out, never the report. The
//! program knows every contributor, so [`Total::left_out`] is
//! labelled departure `unread-resist-left-out` in the amount, which the
//! caller counts (checklist 6.632).
use super::{Unavailable, modifiers::race};
use crate::spellbook::SpellNames;
use eq_client_core::{
    GameDialect, ItemBonuses, PlayerState, buffs::Carried, hazards::TitaniumEnvironment,
    resources::eqemu_current_equipment, world::ClientWorld,
};

/// The effect that makes the player invulnerable. With it the program
/// applies and sends nothing (0x41c905).
const DIVINE_AURA: u32 = 40;
/// The effect that raises every resist.
const ALL_RESISTS: u32 = 111;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Resist {
    Fire,
    Cold,
}

impl Resist {
    const fn raised_by(self, effect: u32) -> bool {
        effect == ALL_RESISTS
            || effect
                == match self {
                    Self::Fire => 46,
                    Self::Cold => 47,
                }
    }

    fn of(self, bonuses: &ItemBonuses) -> Option<i64> {
        match self {
            Self::Fire => bonuses.fire_resistance,
            Self::Cold => bonuses.cold_resistance,
        }
        .map(i64::from)
    }

    /// The profile's value under the racial rule, with the class term: fire's
    /// for Rangers and Monks, cold's for Rangers and Beastlords, each with a
    /// point a level past 49.
    fn base(self, player: &PlayerState, race: u32, profile: TitaniumEnvironment) -> i64 {
        let (base, class) = match self {
            Self::Fire => (
                match race {
                    9 => 5,
                    128 => i64::from(profile.base_fire_resistance) + 5,
                    _ => i64::from(profile.base_fire_resistance),
                },
                match player.class {
                    Some(4) => Some(4),
                    Some(7) => Some(8),
                    _ => None,
                },
            ),
            Self::Cold => (
                match race {
                    2 => 35,
                    128 => i64::from(profile.base_cold_resistance) - 10,
                    _ => i64::from(profile.base_cold_resistance),
                },
                match player.class {
                    Some(4 | 15) => Some(4),
                    _ => None,
                },
            ),
        };
        base + class.map_or(0, |term| term + i64::from(player.level.saturating_sub(49)))
    }
}

/// A resist total, as far as its contributors can be read.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Total {
    pub(super) amount: i64,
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
        amount: resist.base(player, race(world, player), profile),
        ..Total::default()
    };
    if profile.has_alternate_advancement {
        let effects = player
            .class
            .and_then(|class| world.alternate_advancement().effects(class, player.level));
        total.add(
            effects.map(|effects| {
                effects
                    .iter()
                    .filter(|effect| resist.raised_by(effect.id))
                    .map(|effect| i64::from(effect.value))
                    .sum()
            }),
            Unavailable::AlternateAdvancement,
        );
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
        let carried = landing.modelled.unwrap_or(landing.received);
        let mut landed = spell(spells, &carried.under_pvp_rule(pvp), dialect, resist);
        if landing.modelled.is_none() && landed.amount != 0 {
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
}
