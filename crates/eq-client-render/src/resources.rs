//! Explicitly approximate Titanium maxima, worked out from what is known now.
use super::{ViewerSettings, hud::HudState, online::OnlineState, spellbook::SpellNames};
use attributes::Attribute;
use bevy::prelude::*;
use eq_client_core::{
    resources::{EffectiveAttributes, ManaAttribute, eqemu_titanium_base},
    world::ClientWorld,
};

pub(crate) mod attributes;

/// Recomputes from current admission data; never carries a maximum across a disconnect.
pub(super) fn update(
    settings: Res<ViewerSettings>,
    online: Res<OnlineState>,
    names: Res<SpellNames>,
    mut hud: ResMut<HudState>,
) {
    let world = online.world();
    let maxima = (settings.0.estimate_titanium_resources
        && world.connected()
        && !world.is_dead()
        && world.session_id().is_some())
    .then(|| maxima(world, &names))
    .flatten();
    hud.resource_estimate = maxima.map(|maxima| (maxima.mana, maxima.endurance));
    hud.resource_estimate_marked = maxima.is_some_and(|maxima| !maxima.known);
}

/// The maxima, and whether everything they are worked out from is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Maxima {
    mana: u32,
    endurance: u32,
    known: bool,
}

/// The maxima as Titanium has them: worked out from the attributes in force,
/// those its lines print, at every draw (0x4bc454, 0x416a40). The current mana
/// and endurance have no say, so a maximum that has just fallen stands beside
/// the server's last current value. None without the class or the base
/// attributes, and above level 60, where the formula is unread.
fn maxima(world: &ClientWorld, names: &SpellNames) -> Option<Maxima> {
    let player = world.player()?;
    player.base_attributes?;
    let class = player.class?;
    if player.level > 60 {
        return None;
    }
    let mut known = true;
    let mut value = |of| {
        let (value, all) = attributes::value(world, names, player, of);
        known &= all;
        value
    };
    let mut stat = |of| u32::try_from(value(of)).unwrap_or_default();
    let stats = EffectiveAttributes {
        strength: stat(Attribute::Strength),
        stamina: stat(Attribute::Stamina),
        dexterity: stat(Attribute::Dexterity),
        agility: stat(Attribute::Agility),
        intelligence: stat(Attribute::Intelligence),
        wisdom: stat(Attribute::Wisdom),
    };
    let base = eqemu_titanium_base(class, u16::from(player.level), stats)?;
    let mut maximum = |base: u64, added| {
        let sum = i64::try_from(base).ok()?.checked_add(value(added))?;
        u32::try_from(sum.max(0)).ok()
    };
    let mana = if ManaAttribute::for_class(class)? == ManaAttribute::None {
        0
    } else {
        maximum(base.mana, Attribute::AddedMana)?
    };
    let endurance = maximum(base.endurance, Attribute::AddedEndurance)?;
    Some(Maxima {
        mana,
        endurance,
        known,
    })
}

#[cfg(test)]
mod tests;
