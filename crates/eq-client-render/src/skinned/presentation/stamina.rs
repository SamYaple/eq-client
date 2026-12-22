//! Titanium `EQType` 6 is effective STA, not the profile's base STA.
use crate::spellbook::SpellNames;
use eq_client_core::{GameDialect, buffs::Carried, world::ClientWorld};

mod estimate;

#[derive(Default)]
struct Bonuses {
    stamina: i64,
    cap: i64,
}

impl Bonuses {
    fn add(&mut self, id: u32, value: i64, limit: i32) {
        match id {
            7 | 159 => self.stamina += value,
            262 if matches!(limit, -1 | 1) => self.cap += value,
            _ => (),
        }
    }

    // Retain evaluable terms for the marked UI estimate, while returning None
    // unless every relevant term resolves for the complete calculation.
    fn spell(&mut self, names: &SpellNames, carried: &Carried, dialect: GameDialect) -> Option<()> {
        let mut complete = true;
        for effect in &names.mechanics(carried.spell())?.effects {
            if !matches!((effect.id, effect.limit), (7 | 159, _) | (262, -1 | 1)) {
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
/// independently known inputs were included, not a complete or authoritative STA.
pub(super) fn text(world: &ClientWorld, names: &SpellNames) -> String {
    let Some(player) = world.player() else {
        return String::new();
    };
    total(world, names).map_or_else(
        || format!("~{}", estimate::known(world, names, player)),
        |value| value.to_string(),
    )
}

/// Calculates display Stamina only when all contributing values are known.
pub(super) fn total(world: &ClientWorld, names: &SpellNames) -> Option<i64> {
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
    let mut bonuses = Bonuses {
        stamina: crate::speed::food_environment(inventory, u16::from(level))?.0,
        ..Bonuses::default()
    };
    for (_, item) in equipment {
        bonuses.stamina += i64::from(item.bonuses.stamina);
        if let Some(worn) = item.worn {
            let worn = Carried::worn(&worn, u16::from(level))?;
            bonuses.spell(names, &worn, world.generation())?;
        }
    }
    for effect in world.alternate_advancement().effects(class, level)? {
        bonuses.add(effect.id, i64::from(effect.value), effect.limit);
    }
    add_buffs(world, names, &mut bonuses)?;
    let drunk = player.intoxication?;
    let drunk_bonus = if drunk > 55 {
        (i64::from(drunk) - 40) / 16
    } else {
        0
    };
    let value = i64::from(player.base_attributes?.stamina) + bonuses.stamina + drunk_bonus;
    let cap = if level > 60 {
        i64::from(level) * 5 - 45 + bonuses.cap
    } else {
        255
    };
    Some(value.clamp(1, cap.max(1)))
}

fn add_buffs(world: &ClientWorld, names: &SpellNames, bonuses: &mut Bonuses) -> Option<()> {
    let dialect = world.generation();
    for buff in world.buffs().carried()? {
        bonuses.spell(names, &buff, dialect)?;
    }
    for landing in world.buffs().landings().filter(|landing| !landing.slotted) {
        // A proven native model has already selected the record's level, type
        // and refresh choice. Its numeric value does not require a received
        // slot. An unresolved landing may replace an existing contributor, so
        // only one that adds nothing leaves the total known.
        bonuses.spell(
            names,
            &landing.modelled.unwrap_or(landing.received),
            dialect,
        )?;
    }
    Some(())
}

#[cfg(test)]
#[path = "../tests/presentation_stamina.rs"]
mod tests;
