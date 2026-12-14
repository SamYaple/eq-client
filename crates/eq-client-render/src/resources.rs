//! Explicitly approximate Titanium capacities, invalidated when inputs are incomplete.
use super::{ViewerSettings, hud::HudState, online::OnlineState, spellbook::SpellNames};
use bevy::prelude::*;

/// Recomputes from current admission data; never carries a maximum across a disconnect.
pub(super) fn update(
    settings: Res<ViewerSettings>,
    online: Res<OnlineState>,
    names: Res<SpellNames>,
    mut hud: ResMut<HudState>,
) {
    hud.resource_estimate = if settings.0.estimate_titanium_resources
        && online.world().connected()
        && !online.world().is_dead()
        && online.world().session_id().is_some()
    {
        online
            .world()
            .player()
            .and_then(|player| estimate(player, online.world().inventory(), online.world(), &names))
    } else {
        None
    };
}

/// Supplies complete spell modifiers to the engine-independent estimator.
impl eq_client_core::resources::ResourceSpells for SpellNames {
    fn preserves_capacities(&self, spell: u32) -> bool {
        self.mechanics(spell)
            .is_some_and(eq_client_assets::spells::Mechanics::preserves_mana_and_endurance_capacity)
    }
    fn resource_bonuses(
        &self,
        spell: u32,
        level: u16,
    ) -> Option<eq_client_core::resources::ResourceBonuses> {
        let projection = self.mechanics(spell)?.resource_projection(level);
        if !projection.unresolved.is_empty() {
            return None;
        }
        let b = projection.modifiers;
        Some(eq_client_core::resources::ResourceBonuses {
            strength: b.strength,
            stamina: b.stamina,
            dexterity: b.dexterity,
            agility: b.agility,
            intelligence: b.intelligence,
            wisdom: b.wisdom,
            mana: b.mana,
            endurance: b.endurance,
        })
    }
}

/// Adapts a complete estimate to the optional pair the HUD displays.
fn estimate(
    player: &eq_client_core::PlayerState,
    inventory: &eq_client_core::inventory::Inventory,
    world: &eq_client_core::world::ClientWorld,
    names: &SpellNames,
) -> Option<(u32, u32)> {
    eq_client_core::resources::estimate_titanium(player, inventory, world, names)
        .ok()
        .map(|capacity| (capacity.mana, capacity.endurance))
}

#[cfg(test)]
mod tests;
