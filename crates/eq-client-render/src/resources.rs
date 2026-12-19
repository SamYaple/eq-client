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
