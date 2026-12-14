//! The character's server filters: which kinds of message the player asks
//! the server not to send ([`eq_network_game::filters`]). The session sends
//! them at zone-in and, where the generation's client sends a change at
//! once, then too.
//!
//! The Titanium client keeps 28 filters (eqgame.exe table 0x66cd78, read
//! R49-2, recording checklist 6.494b and c), each under its own key in
//! `eqclient.ini` `[Options]` (`Channel00` to `Channel09`, `BadWord`,
//! `PCSpells` and the rest), as the index of the choice its Options row
//! shows. This client keeps the same keys and indices, but per character in
//! the character's options file: that is this client's choice, as the
//! original keeps one set per install. An index outside a row's choices
//! gives the row's default, as the original's (0x60cac0) does.

use std::fmt::Write as _;

use eq_network_game::{
    GameDialect,
    filters::{FilterCategory, FilterMode, ServerFilters},
};

/// A mode for every kind, kept by value with the other options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChatFilters([FilterMode; FilterCategory::ALL.len()]);

impl Default for ChatFilters {
    /// Each kind's default: the packet the client sends today.
    fn default() -> Self {
        Self(FilterCategory::ALL.map(FilterCategory::default_mode))
    }
}

/// The Titanium client's ini key for each kind, in [`FilterCategory::ALL`]'s
/// order, which is the program's table order.
const KEYS: [&str; FilterCategory::ALL.len()] = [
    "Channel00",
    "Channel01",
    "Channel02",
    "Channel03",
    "Channel04",
    "Channel05",
    "BadWord",
    "PCSpells",
    "NPCSpells",
    "BardSongs",
    "CriticalSpells",
    "CriticalMelee",
    "SpellDamage",
    "Channel06",
    "Channel07",
    "Channel08",
    "Channel09",
    "HideDamageShield",
    "DotDamage",
    "PetAttacks",
    "PetMisses",
    "FocusEffects",
    "PetSpells",
    "HealOverTimeSpells",
    "ItemSpeech",
    "Strikethrough",
    "Stun",
    "SwarmPetDeath",
];

/// A kind's choices in the Titanium client's own order, so a mode's place
/// is the index a file keeps.
fn choices(category: FilterCategory) -> Vec<FilterMode> {
    category.modes(GameDialect::Titanium)
}

/// Where a kind sits in [`FilterCategory::ALL`].
fn place(category: FilterCategory) -> usize {
    FilterCategory::ALL
        .iter()
        .position(|listed| *listed == category)
        .unwrap_or_default()
}

impl ChatFilters {
    /// The mode for a kind.
    #[must_use]
    pub fn get(&self, category: FilterCategory) -> FilterMode {
        self.0[place(category)]
    }

    /// Sets the mode for a kind.
    pub fn set(&mut self, category: FilterCategory, mode: FilterMode) {
        self.0[place(category)] = mode;
    }

    /// The kinds the generation's packet has a word for and the Options
    /// page has a row for, each with the modes it can say, in the program's
    /// order; none for a generation that sends no filters yet. Swarm pets'
    /// deaths have no row in the original's Options window, so none here:
    /// the file keeps the kind and the packet sends it.
    #[must_use]
    pub fn kinds(dialect: GameDialect) -> Vec<(FilterCategory, Vec<FilterMode>)> {
        FilterCategory::ALL
            .into_iter()
            .filter(|category| has_row(*category))
            .map(|category| (category, category.modes(dialect)))
            .filter(|(_, modes)| !modes.is_empty())
            .collect()
    }

    /// The next mode the generation's word can say for this kind after the
    /// current one, as a page's click steps it; `None` where the packet has
    /// no word for the kind.
    #[must_use]
    pub fn next(&self, category: FilterCategory, dialect: GameDialect) -> Option<FilterMode> {
        let modes = category.modes(dialect);
        let now = modes.iter().position(|mode| *mode == self.get(category));
        let next = now.map_or(0, |now| (now + 1) % modes.len());
        modes.get(next).copied()
    }

    /// The set the session is told for the generation: a mode its word
    /// cannot say goes back to the kind's default.
    #[must_use]
    pub fn for_session(&self, dialect: GameDialect) -> ServerFilters {
        let mut filters = ServerFilters::default();
        for category in FilterCategory::ALL {
            filters.set(category, self.get(category));
        }
        filters.fitted(dialect)
    }

    /// Reads one options-file line's kind and index, if its key is one of
    /// the original's. An index outside the row's choices, or a value that is
    /// no index, gives the row's default.
    pub fn read(&mut self, key: &str, value: &str) -> bool {
        let Some(place) = KEYS.iter().position(|known| *known == key) else {
            return false;
        };
        let category = FilterCategory::ALL[place];
        let mode = value
            .trim()
            .parse::<usize>()
            .ok()
            .and_then(|index| choices(category).get(index).copied())
            .unwrap_or_else(|| category.default_mode());
        self.set(category, mode);
        true
    }

    /// The options-file lines, one per kind, each the original's key and
    /// the index of the kind's choice.
    #[must_use]
    pub fn text(&self) -> String {
        let mut text = String::new();
        for (place, category) in FilterCategory::ALL.into_iter().enumerate() {
            let index = choices(category)
                .iter()
                .position(|mode| *mode == self.get(category))
                .unwrap_or_default();
            let _ = writeln!(text, "{} = {index}", KEYS[place]);
        }
        text
    }
}

/// Whether the generation's program hides a notice's line itself, by the
/// player's filters, beside asking the server not to send it.
///
/// Titanium's program tests the same 28 values before it prints some lines
/// (read R49-2 d, through 0x60ca90). The melee display (0x4a6627,
/// 0x4a67c5) separates bystander attacks from the player's pet. Pet rows
/// also request server-side filtering. Stun is filter 26 (0x41790e).
/// Begin-cast (0x49b867), spell impact, song stop and interruption each
/// select their own speaker, group and pet rules below.
// TODO(6.494, C2): BadWord's chat-text sites (0x454c12 and the rest): the
// bad-word mask, once the list's source is read.
// TODO(6.494, C2): the group index's site (0x4602a0), once its use is read.
///
/// `EQMac`'s and `RoF2`'s programs are unread, so they hide nothing here.
#[must_use]
pub fn hidden_locally(
    filters: &ChatFilters,
    dialect: GameDialect,
    notice: &crate::world::Notice,
) -> bool {
    crate::generations::dialect(dialect).hides_filtered_notices && titanium_hides(filters, notice)
}

/// Titanium's local tests, for the lines this client prints.
fn titanium_hides(filters: &ChatFilters, notice: &crate::world::Notice) -> bool {
    use crate::combat::{DamageOutcome, SPELL_DAMAGE_KIND};
    use crate::world::{InterruptPrint, Notice, OtherCaster};
    match notice {
        Notice::SpellImpact { filter, .. } => {
            use crate::world::SpellImpactFilter;
            match filter {
                SpellImpactFilter::Own => false,
                SpellImpactFilter::OwnBard => {
                    filters.get(FilterCategory::BardSongs) == FilterMode::Hide
                }
                SpellImpactFilter::Bard => !matches!(
                    filters.get(FilterCategory::BardSongs),
                    FilterMode::Show | FilterMode::GroupOnly
                ),
                SpellImpactFilter::Grouped => !matches!(
                    filters.get(FilterCategory::PcSpells),
                    FilterMode::Show | FilterMode::GroupOnly
                ),
                SpellImpactFilter::Player => {
                    filters.get(FilterCategory::PcSpells) != FilterMode::Show
                }
                SpellImpactFilter::Npc => {
                    filters.get(FilterCategory::NpcSpells) != FilterMode::Show
                }
            }
        }
        Notice::OtherCastBegan(begin) => match filters.get(begin.filter) {
            FilterMode::Show => false,
            FilterMode::GroupOnly => !begin.grouped,
            FilterMode::MineOnly | FilterMode::Hide => true,
        },
        Notice::Stun(_) => filters.get(FilterCategory::Stuns) == FilterMode::Hide,
        Notice::OtherHazard {
            kind: 0xf3..=0xfa, ..
        } => filters.get(FilterCategory::DamageShields) == FilterMode::Hide,
        Notice::Damage {
            damage,
            own_id,
            own_pet,
            ..
        } if damage.kind < SPELL_DAMAGE_KIND => {
            let hit = match damage.outcome {
                DamageOutcome::Hit(_) => true,
                DamageOutcome::Miss
                | DamageOutcome::Block
                | DamageOutcome::Parry
                | DamageOutcome::Riposte
                | DamageOutcome::Dodge
                | DamageOutcome::Invulnerable
                | DamageOutcome::Rune => false,
                _ => return false,
            };
            let row = if damage.source_id == *own_id {
                return false;
            } else if damage.target_id == *own_id {
                if hit {
                    return false;
                }
                FilterCategory::MissedMe
            } else {
                match (*own_pet, hit) {
                    (true, true) => FilterCategory::PetHits,
                    (true, false) => FilterCategory::PetMisses,
                    (false, true) => FilterCategory::OthersHits,
                    (false, false) => FilterCategory::OthersMisses,
                }
            };
            filters.get(row) == FilterMode::Hide
        }
        // The song stop's line (0x40f06d, read R49-21) and a Bard's own
        // interruption (`OP_InterruptCast`'s print tail 0x45e233, read
        // R49-51) hide only where filter 9's value is 1 (off), which read
        // R49-48 e finds at the row's last option. That the options run in
        // the Options window's order, so that it is Hide, is inferred: the
        // labels' string ids are unread, and the read maps them by index.
        Notice::SongStopped { .. }
        | Notice::CastInterrupted {
            print: InterruptPrint::TitaniumBard,
            ..
        } => filters.get(FilterCategory::BardSongs) == FilterMode::Hide,
        // Another caster's interruption (0x45e233, read R49-51b, values
        // R49-48 e): a group member's shows at show all and group only,
        // anyone else's at show all only, by option index in the Options
        // window's order (inferred, as above).
        Notice::OtherCastInterrupted {
            print: InterruptPrint::TitaniumOther(caster),
            ..
        } => {
            let shows = |category, grouped| match filters.get(category) {
                FilterMode::Show => true,
                FilterMode::GroupOnly => grouped,
                FilterMode::MineOnly | FilterMode::Hide => false,
            };
            match *caster {
                OtherCaster::Bard { grouped } => !shows(FilterCategory::BardSongs, grouped),
                OtherCaster::Player { grouped } => !shows(FilterCategory::PcSpells, grouped),
                OtherCaster::Npc => !shows(FilterCategory::NpcSpells, false),
                OtherCaster::Unknown => false,
            }
        }
        _ => false,
    }
}

/// The kinds the original's Options window has a row for, in its order.
pub fn rows() -> impl Iterator<Item = FilterCategory> {
    FilterCategory::ALL
        .into_iter()
        .filter(|category| has_row(*category))
}

/// Whether the original's Options window has a row for the kind: every kind
/// but swarm pets' deaths, which it keeps with no row.
#[must_use]
pub const fn has_row(category: FilterCategory) -> bool {
    !matches!(category, FilterCategory::SwarmPetDeath)
}

/// A mode's words on a page.
#[must_use]
pub const fn mode_words(mode: FilterMode) -> &'static str {
    match mode {
        FilterMode::Show => "Show",
        FilterMode::Hide => "Hide",
        FilterMode::MineOnly => "Mine only",
        FilterMode::GroupOnly => "Group only",
    }
}

/// A kind's words on a page: this client's own, as the original's row
/// labels are its own strings.
#[must_use]
pub const fn kind_words(category: FilterCategory) -> &'static str {
    match category {
        FilterCategory::GuildChat => "Guild chat",
        FilterCategory::Socials => "Socials",
        FilterCategory::GroupChat => "Group chat",
        FilterCategory::Shouts => "Shouts",
        FilterCategory::Auctions => "Auctions",
        FilterCategory::Ooc => "Out of character",
        FilterCategory::BadWords => "Bad words",
        FilterCategory::PcSpells => "Players' spells",
        FilterCategory::NpcSpells => "Creatures' spells",
        FilterCategory::BardSongs => "Bard songs",
        FilterCategory::SpellCrits => "Critical spells",
        FilterCategory::MeleeCrits => "Critical hits",
        FilterCategory::SpellDamage => "Spell damage",
        FilterCategory::MyMisses => "My misses",
        FilterCategory::OthersMisses => "Others' misses",
        FilterCategory::OthersHits => "Others' hits",
        FilterCategory::MissedMe => "Attacks that miss me",
        FilterCategory::DamageShields => "Damage shields",
        FilterCategory::DamageOverTime => "Damage over time",
        FilterCategory::PetHits => "Pet hits",
        FilterCategory::PetMisses => "Pet misses",
        FilterCategory::FocusEffects => "Focus effects",
        FilterCategory::PetSpells => "Pet spells",
        FilterCategory::HealOverTime => "Heals over time",
        FilterCategory::ItemSpeech => "Item speech",
        FilterCategory::Strikethrough => "Strikethrough",
        FilterCategory::Stuns => "Stuns",
        FilterCategory::SwarmPetDeath => "Swarm pet deaths",
    }
}

#[cfg(test)]
mod tests;
