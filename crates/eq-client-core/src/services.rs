//! What a spawn opens for the player who uses it.
//!
//! The right click, the loot and trade keys, `/loot`, auto loot and a
//! script's `interact` ask here, so one spawn offers the same thing to each.
//! Whether it may be used now, from here and by this session is each asker's
//! next question.
use crate::{Capability, SpawnKind, SpawnState, purchases::ADVENTURE_MERCHANT_CLASS};
use std::ops::RangeInclusive;

/// The NPC class that answers ordinary shop requests; servers ignore other
/// classes.
pub const MERCHANT_CLASS: u8 = 41;

/// The NPC class that keeps the player's bank.
pub const BANKER_CLASS: u8 = 40;

/// Guildmasters' classes: the warrior's 20 to the berserker's 35.
const GUILDMASTERS: RangeInclusive<u8> = 20..=35;

/// Whether an NPC of this class trains players: a guildmaster.
#[must_use]
pub fn trains(class: Option<u8>) -> bool {
    class.is_some_and(|class| GUILDMASTERS.contains(&class))
}

/// What a spawn opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    /// A corpse's belongings.
    Corpse,
    /// An ordinary merchant's shop.
    Merchant,
    /// What adventure points buy.
    AdventureMerchant,
    /// The player's own bank.
    Banker,
    /// A guildmaster's training.
    Guildmaster,
}

impl Service {
    /// What this spawn opens, if anything.
    #[must_use]
    pub fn of(spawn: &SpawnState) -> Option<Self> {
        match (spawn.kind, spawn.class) {
            (SpawnKind::NpcCorpse | SpawnKind::PlayerCorpse, _) => Some(Self::Corpse),
            (SpawnKind::Npc, Some(MERCHANT_CLASS)) => Some(Self::Merchant),
            (SpawnKind::Npc, Some(ADVENTURE_MERCHANT_CLASS)) => Some(Self::AdventureMerchant),
            (SpawnKind::Npc, Some(BANKER_CLASS)) => Some(Self::Banker),
            (SpawnKind::Npc, class) if trains(class) => Some(Self::Guildmaster),
            _ => None,
        }
    }

    /// What the session must offer for it.
    #[must_use]
    pub const fn capability(self) -> Capability {
        match self {
            Self::Corpse => Capability::Looting,
            Self::Merchant => Capability::Trading,
            Self::AdventureMerchant => Capability::PointPurchases,
            Self::Banker => Capability::Inventory,
            Self::Guildmaster => Capability::Training,
        }
    }
}
