//! Titanium `EQType` 6 is effective STA, not the profile's base STA.
use crate::spellbook::SpellNames;
use eq_client_core::{GameDialect, world::ClientWorld};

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

    fn record(&mut self, names: &SpellNames, buff: &eq_client_core::Buff) -> Option<()> {
        if buff.effect_type == 0 {
            return None;
        }
        self.spell(
            names,
            buff.spell_id,
            u16::from(buff.caster_level),
            u32::from(buff.bard_modifier),
            buff.effect_type == 4,
        )
    }

    // Retain evaluable terms for the marked UI estimate, while returning None
    // unless every relevant term resolves for the complete calculation.
    fn spell(
        &mut self,
        names: &SpellNames,
        id: u32,
        level: u16,
        instrument: u32,
        reverse: bool,
    ) -> Option<()> {
        let mut complete = true;
        for effect in &names.mechanics(id)?.effects {
            if !matches!(effect.id, 7 | 159 | 262) {
                continue;
            }
            if let Some(value) = amount(effect, level, instrument, reverse) {
                self.add(effect.id, value, effect.limit);
            } else {
                complete = false;
            }
        }
        complete.then_some(())
    }
}

fn amount(
    effect: &eq_client_assets::spells::Effect,
    level: u16,
    instrument: u32,
    reverse: bool,
) -> Option<i64> {
    if matches!(effect.formula, 60 | 70) || (level == 0 && !matches!(effect.formula, 0 | 100)) {
        return None;
    }
    let value = eq_client_core::buffs::scale_instrument_effect(
        GameDialect::Titanium,
        effect.base_magnitude(level)?,
        instrument,
    )?;
    Some(if reverse { -value } else { value })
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
            if worn.effect_type != 2 {
                return None;
            }
            bonuses.spell(
                names,
                worn.spell_id,
                if worn.level == 0 {
                    u16::from(level)
                } else {
                    u16::try_from(worn.level).ok()?
                },
                10,
                false,
            )?;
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
    let slots = world.buffs().slots()?;
    for buff in slots.values() {
        bonuses.record(names, buff)?;
    }
    // A proven native model has already selected the record's level, type and
    // refresh choice. Its numeric value does not require a received slot.
    for effect in world.buffs().effects().values() {
        if slots
            .values()
            .any(|buff| buff.spell_id == u32::from(effect.spell_id))
        {
            continue;
        }
        if let Some(record) = world.buffs().modelled_effect_record(effect.spell_id) {
            bonuses.record(names, record)?;
            continue;
        }
        // An unresolved landing may replace an existing contributor. Keep that
        // ambiguity separate from a model whose native record is established.
        let mut pending = Bonuses::default();
        pending.spell(
            names,
            u32::from(effect.spell_id),
            effect.caster_level,
            effect.instrument_modifier,
            false,
        )?;
        if pending.stamina != 0 || pending.cap != 0 {
            return None;
        }
    }
    Some(())
}

#[cfg(test)]
#[path = "../tests/presentation_stamina.rs"]
mod tests;
