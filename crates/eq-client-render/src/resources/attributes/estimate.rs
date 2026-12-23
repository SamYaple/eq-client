//! UI-only partial sum. Missing values are omitted, never asserted to be zero.
//! The caller marks every result with `~`; HP, movement and profile use none of it.
use super::{Attribute, Bonuses, Source, SpellNames, Terms};
use eq_client_core::{PlayerState, buffs::Carried, resources, world::ClientWorld};

pub(super) fn known(
    world: &ClientWorld,
    names: &SpellNames,
    player: &PlayerState,
    of: Attribute,
) -> (i64, Terms) {
    let mut bonuses = Bonuses::new(of);
    let inventory = world.worker_inventory();
    add_equipment(world, names, player, &mut bonuses);
    if of.fed() {
        bonuses.terms.items += food(inventory, u16::from(player.level), of);
    }
    add_aa(world, player, &mut bonuses);
    add_buffs(world, names, &mut bonuses);
    let base = player
        .base_attributes
        .map_or(0, |base| i64::from(of.base(&base)));
    let sum = base + bonuses.terms.sum();
    let mut value = player.intoxication.map_or(sum, |drunk| {
        of.after_drink(sum, drunk, super::berserk(world, player))
    });
    if of == Attribute::Agility {
        value = super::agility_left(world, names, player.level, value).unwrap_or(value);
    }
    // Even without profile attributes, the native final floor is established.
    (bonuses.capped(value, player.level), bonuses.terms)
}

/// Counts what is worn now, whatever the server has yet to say of it: the
/// program adds up the items it holds (0x4212b3).
fn add_equipment(
    world: &ClientWorld,
    names: &SpellNames,
    player: &PlayerState,
    bonuses: &mut Bonuses,
) {
    let inventory = world.worker_inventory();
    if inventory.stale() {
        return;
    }
    let level = u16::from(player.level);
    let class = player.class.unwrap_or_default();
    let worn = resources::eqemu_current_equipment(inventory, class, player.race, level);
    for (_, item) in worn.items {
        bonuses.terms.items += i64::from(bonuses.of.of(&item.bonuses));
        if let Some(worn) = item.worn.and_then(|worn| Carried::worn(&worn, level)) {
            // The evaluator retains known terms and reports incompleteness;
            // every path through this module is already explicitly estimated.
            let _ = bonuses.spell(Source::Worn, names, &worn, world.generation());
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
            bonuses.add(
                Source::Advancement,
                effect.id,
                i64::from(effect.value),
                effect.limit,
            );
        }
    }
}

fn add_buffs(world: &ClientWorld, names: &SpellNames, bonuses: &mut Bonuses) {
    // Raw landing values cannot replace an unresolved native record choice.
    let known = world.buffs().summed().into_iter().flatten();
    for carried in known.filter(Carried::settled) {
        let _ = bonuses.spell(Source::Buff, names, &carried, world.generation());
    }
}
