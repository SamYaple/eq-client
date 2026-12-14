//! Nearby casting lines on Titanium. Own casts have a separate presentation path.
use super::{ClientWorld, Notice, SpellCatalog};
use crate::SpawnKind;
use eq_network_game::filters::FilterCategory;

/// The installed fields read by the other-caster begin handler.
pub struct BeginSpell<'a> {
    /// The spell's displayed name, used by a GM observer.
    pub name: &'a str,
    /// Text appended to a Bard's name, preserving the installed spacing.
    pub bard_text: Option<&'a str>,
    /// Spell field 123. Values 61 through 64 take an animation-only path.
    pub affect_index: u32,
}

/// What the observer knows when another visible actor starts a spell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtherCastBegin {
    /// The caster's received name.
    pub caster: String,
    /// Installed Bard wording; ordinary casting uses a localized generic line.
    pub bard_text: Option<String>,
    /// An identified spell for the GM observer's suffix.
    pub gm_spell: Option<String>,
    /// Native category for this observer and caster.
    pub filter: FilterCategory,
    /// Whether the caster belongs to the observer's group.
    pub grouped: bool,
    /// Native chat message type, including the distinct pet type.
    pub color: u32,
}

impl ClientWorld {
    pub(super) fn other_cast_begin(
        &self,
        caster: u16,
        spell: u16,
        catalog: &dyn SpellCatalog,
    ) -> Option<Notice> {
        if !crate::generations::dialect(self.generation).tells_others_cast_begin {
            return None;
        }
        let player = self.player.as_ref()?;
        if !self.connected
            || self.transfers.pending()
            || caster == player.spawn_id
            || !(1..10_000).contains(&spell)
        {
            return None;
        }
        let spawn = &self.zone.spawns.get(&caster)?.state;
        let record = catalog.begin_spell(u32::from(spell))?;
        if (61..=64).contains(&record.affect_index) {
            return None;
        }
        let grouped = spawn.kind == SpawnKind::Player
            && self.group().is_some_and(|group| {
                group
                    .members
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(&spawn.name))
            });
        let pet = spawn.kind == SpawnKind::Npc && spawn.pet_owner.is_some_and(|owner| owner != 0);
        let gm = player.appearance.titanium_gm.is_some_and(|flag| flag != 0)
            || player.listing.game_master;
        let bard = spawn.class? == 8;
        let bard_text = if bard {
            Some(
                record
                    .bard_text
                    .filter(|text| gm || !text.is_empty())?
                    .to_owned(),
            )
        } else {
            None
        };
        let filter = if bard {
            FilterCategory::BardSongs
        } else if grouped || spawn.kind == SpawnKind::Player {
            FilterCategory::PcSpells
        } else if pet {
            FilterCategory::PetSpells
        } else {
            FilterCategory::NpcSpells
        };
        Some(Notice::OtherCastBegan(OtherCastBegin {
            caster: spawn.name.clone(),
            bard_text,
            grouped,
            filter,
            color: if pet { 336 } else { 288 },
            gm_spell: gm.then(|| record.name.to_owned()),
        }))
    }
}
