//! What each spell on the player adds, by [`Carried`]'s one rule: speed,
//! strength, stamina, breath, resists and mana all read from here.
use super::BuffTracker;
pub use eq_network_game::buffs::{Carried, total_with};

/// A landed effect the server has given no slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Landed {
    /// As its action gave it.
    pub received: Carried,
    /// The record the program would hold for it, where the client can prove
    /// which ([`BuffTracker::modelled_effect_record`]).
    pub modelled: Option<Carried>,
    /// Whether a server slot holds the same spell, so that only a total that
    /// takes the strongest term may count both.
    pub slotted: bool,
}

impl Landed {
    /// What it adds to a sum: the record the program would hold, where that is
    /// proven and no slot counts the spell already. `EQEmu` tells of a landing
    /// by its action alone, so this is all there is until the player zones.
    /// Otherwise the action's own numbers, which are not
    /// [`settled`](Carried::settled): it may replace a buff already counted.
    #[must_use]
    pub fn summed(&self) -> Carried {
        self.modelled
            .filter(|_| !self.slotted)
            .unwrap_or(self.received)
    }
}

impl BuffTracker {
    /// The buffs in the server's slots; None before any snapshot. A spell held
    /// in two slots counts in both, as in the program's cache (0x41002f), which
    /// never compares spells.
    pub fn carried(&self) -> Option<impl Iterator<Item = Carried> + '_> {
        Some(self.slots()?.values().map(Carried::record))
    }

    /// Everything on the player that a sum counts, once each: the buffs in the
    /// server's slots, then the landings no slot holds, by [`Landed::summed`].
    /// None before any snapshot.
    pub fn summed(&self) -> Option<impl Iterator<Item = Carried> + '_> {
        let landed = self.landings().filter(|landing| !landing.slotted);
        Some(
            self.carried()?
                .chain(landed.map(|landing| landing.summed())),
        )
    }

    /// The landed effects the server has given no slot.
    pub fn landings(&self) -> impl Iterator<Item = Landed> + '_ {
        self.effects().values().map(|effect| {
            let modelled = self
                .modelled_effect_record(effect.spell_id)
                .map(Carried::record);
            Landed {
                received: Carried::landing(effect, modelled.as_ref()),
                modelled,
                slotted: self.slots().is_some_and(|slots| {
                    slots
                        .values()
                        .any(|buff| buff.spell_id == u32::from(effect.spell_id))
                }),
            }
        })
    }
}
