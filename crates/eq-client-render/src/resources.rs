//! The inventory's numbers as Titanium adds them up, and explicitly approximate
//! maxima, worked out from what is known now.
use super::{ViewerSettings, hud::HudState, online::OnlineState, spellbook::SpellNames};
use attributes::Attribute;
use bevy::prelude::*;
use eq_client_assets::skills::SkillCaps;
use eq_client_core::{
    resources::{EffectiveAttributes, ManaAttribute, eqemu_titanium_base},
    world::ClientWorld,
};

pub(crate) mod attributes;
mod combat;
mod log;
pub(crate) mod sheet;

/// One of the inventory's numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Number {
    pub(crate) value: i64,
    /// Whether everything it is worked out from is known.
    pub(crate) known: bool,
    /// What the program compares it with to colour it: the number without
    /// what is lent to the player (0x5593bf).
    pub(crate) plain: i64,
}

impl Number {
    /// Its digits, marked while only a part of its inputs is known.
    pub(crate) fn text(self) -> String {
        let mark = if self.known { "" } else { "~" };
        format!("{mark}{}", self.value)
    }

    /// Green above the plain number, red below it, else light grey.
    pub(crate) fn ink(self) -> Color {
        match self.value.cmp(&self.plain) {
            std::cmp::Ordering::Greater => Color::srgb_u8(0, 255, 0),
            std::cmp::Ordering::Less => Color::srgb_u8(255, 0, 0),
            std::cmp::Ordering::Equal => Color::srgb_u8(192, 192, 192),
        }
    }
}

/// The number a label's `EQType` prints, where it is one that the client adds
/// up: the attributes, the resists, the armor class and the attack. None
/// without a character, for another label and for a program whose sums are
/// unread.
pub(crate) fn number(
    world: &ClientWorld,
    names: &SpellNames,
    caps: Option<&SkillCaps>,
    kind: u32,
) -> Option<Number> {
    if !crate::generations::dialect(world.generation()).attribute_text_read {
        return None;
    }
    let player = world.player()?;
    if let Some(of) = Attribute::labelled(kind) {
        let (value, terms, known) = attributes::parts(world, names, player, of);
        let base = player
            .base_attributes
            .map_or(0, |base| i64::from(of.base(&base)));
        return Some(Number {
            value,
            known,
            plain: base + terms.advancement,
        });
    }
    match kind {
        22 => Some(combat::armor_class(world, names, caps, player)),
        23 => Some(combat::attack(world, names, caps, player)),
        _ => crate::breath::resists::shown(
            world,
            names,
            crate::breath::resists::Resist::labelled(kind)?,
        ),
    }
}

/// The colour of a label with a maximum of hit points, mana or endurance, by
/// what is added to that maximum (0x5593bf). Advancement counts only for the
/// two labels that print the maximum of mana or endurance alone. None for
/// another label.
pub(crate) fn maximum_ink(world: &ClientWorld, names: &SpellNames, kind: u32) -> Option<Color> {
    let (effects, advancement) = match kind {
        18 | 70 => ([69, 0], false),
        125 => ([97, 15], true),
        128 => ([97, 15], false),
        127 => ([190, 189], true),
        129 => ([190, 189], false),
        _ => return None,
    };
    let player = world.player()?;
    let added = effects
        .map(|id| {
            let of = Attribute::Effect(id);
            let terms = attributes::parts(world, names, player, of).1;
            terms.lent() + if advancement { terms.advancement } else { 0 }
        })
        .iter()
        .sum();
    let added = Number {
        value: added,
        known: true,
        plain: 0,
    };
    Some(added.ink())
}

/// Recomputes from current admission data; never carries a maximum across a disconnect.
pub(super) fn update(
    settings: Res<ViewerSettings>,
    online: Res<OnlineState>,
    names: Res<SpellNames>,
    mut hud: ResMut<HudState>,
    mut logged: Local<Option<log::Inputs>>,
    mut worked_out: Local<sheet::Held<Option<Maxima>>>,
) {
    let world = online.world();
    let revision = sheet::Revision::of(world, &names);
    let maxima = worked_out.get(revision, || {
        log::inputs(&mut logged, world, &names);
        maxima(world, &names)
    });
    let maxima = maxima.filter(|_| {
        settings.0.estimate_titanium_resources
            && world.connected()
            && !world.is_dead()
            && world.session_id().is_some()
    });
    hud.resource_estimate = maxima.map(|maxima| (maxima.mana, maxima.endurance));
    hud.resource_estimate_marked = maxima.is_some_and(|maxima| !maxima.known);
}

/// The maxima, and whether everything they are worked out from is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Maxima {
    mana: u32,
    endurance: u32,
    known: bool,
}

/// The maxima, worked out from the attributes in force, those its lines print,
/// at every draw as Titanium does (0x4bc454, 0x416a40), but by `EQEmu`'s sum:
/// labelled departure `server-resource-maxima`. The program halves an
/// attribute's points from 200 and `EQEmu` from 199, and `EQEmu` rounds once
/// more on the way. The current mana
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
