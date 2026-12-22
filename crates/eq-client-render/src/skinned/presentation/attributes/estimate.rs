//! UI-only partial sum. Missing values are omitted, never asserted to be zero.
//! The caller marks every result with `~`; HP, movement and profile use none of it.
use super::{Attribute, Bonuses, SpellNames};
use eq_client_core::{
    PlayerState, buffs::Carried, inventory::InventorySlot, resources, world::ClientWorld,
};

pub(super) fn known(
    world: &ClientWorld,
    names: &SpellNames,
    player: &PlayerState,
    of: Attribute,
) -> i64 {
    let mut bonuses = Bonuses::new(of);
    let inventory = world.worker_inventory();
    add_equipment(world, names, player, &mut bonuses);
    bonuses.amount += food(inventory, u16::from(player.level), of);
    add_aa(world, player, &mut bonuses);
    add_buffs(world, names, &mut bonuses);
    let base = player
        .base_attributes
        .map_or(0, |base| i64::from(of.base(&base)));
    let sum = base + bonuses.amount;
    let mut value = player
        .intoxication
        .map_or(sum, |drunk| of.after_drink(sum, drunk));
    if of == Attribute::Agility {
        value = super::agility_left(world, names, player.level, value).unwrap_or(value);
    }
    let cap = match player.level {
        0 => i64::MAX, // Unknown level cannot establish an upper cap.
        1..=60 => 255,
        level => (i64::from(level) * 5 - 45 + bonuses.cap).max(1),
    };
    // Even without profile attributes, the native final floor is established.
    value.clamp(1, cap)
}

fn add_equipment(
    world: &ClientWorld,
    names: &SpellNames,
    player: &PlayerState,
    bonuses: &mut Bonuses,
) {
    let inventory = world.worker_inventory();
    if !inventory.received()
        || inventory.stale()
        || inventory.equipment_history_uncertain()
        || player.level == 0
    {
        return;
    }
    let Some(class) = player.class.filter(|class| (1..=16).contains(class)) else {
        return;
    };
    for (&slot, item) in inventory
        .items()
        .range(InventorySlot(0)..=InventorySlot(20))
    {
        let Ok(bit) = u32::try_from(slot.0) else {
            continue;
        };
        if item.is_unreadable()
            || item.augmented()
            || item.slot != slot
            || item.bag_slots != 0
            || item.details.slots & (1 << bit) == 0
            || resources::usable_by(&item.details, class, player.race) != Some(true)
        {
            continue;
        }
        let Some(scaled) =
            resources::eqemu_equipment_by_level(&item.details, u16::from(player.level))
        else {
            continue;
        };
        bonuses.amount += i64::from(bonuses.of.of(&scaled.bonuses));
        if let Some(worn) = scaled
            .worn
            .and_then(|worn| Carried::worn(&worn, u16::from(player.level)))
        {
            // The evaluator retains known terms and reports incompleteness;
            // every path through this module is already explicitly estimated.
            let _ = bonuses.spell(names, &worn, world.generation());
        }
    }
}

fn food(inventory: &eq_client_core::inventory::Inventory, level: u16, of: Attribute) -> i64 {
    if !inventory.received() || inventory.stale() {
        return 0;
    }
    if crate::speed::stat_meal_moving(inventory, |item| of.of(item)) {
        return 0;
    }
    // A food's worn-effect behavior remains unread; do not add it here.
    crate::speed::meals(inventory)
        .filter_map(|item| resources::eqemu_equipment_by_level(&item.details, level))
        .map(|scaled| i64::from(of.of(&scaled.bonuses)))
        .sum()
}

fn add_aa(world: &ClientWorld, player: &PlayerState, bonuses: &mut Bonuses) {
    let Some(class) = player.class.filter(|class| (1..=16).contains(class)) else {
        return;
    };
    if player.level == 0 {
        return;
    }
    let state = world.alternate_advancement();
    let Some(selected) = state.selections() else {
        return;
    };
    let mut seen = std::collections::BTreeSet::new();
    for selection in selected {
        if selection.id == 0 || !seen.insert(selection.id) {
            continue;
        }
        let Some(rank) = state.definition(selection.id) else {
            continue;
        };
        // Same eligibility as State::effects: exact selected ID, never the
        // selection value as a multiplier or unselected catalog ranks.
        if rank.classes & (1 << class) == 0 || rank.required_level > u32::from(player.level) {
            continue;
        }
        for effect in &rank.effects {
            bonuses.add(effect.id, i64::from(effect.value), effect.limit);
        }
    }
}

fn add_buffs(world: &ClientWorld, names: &SpellNames, bonuses: &mut Bonuses) {
    // Raw landing values cannot replace an unresolved native record choice.
    let known = world.buffs().summed().into_iter().flatten();
    for carried in known.filter(Carried::settled) {
        let _ = bonuses.spell(names, &carried, world.generation());
    }
}
