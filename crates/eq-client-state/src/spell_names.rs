//! The installed client's spells, with the client's words for them.
use bevy::prelude::*;
use eq_client_core::world::SpellTiming;

/// The installed spell data answers the world's questions about spells.
impl eq_client_core::world::SpellCatalog for SpellNames {
    fn begin_spell(&self, spell: u32) -> Option<eq_client_core::world::BeginSpell<'_>> {
        let record = self.spell(spell)?;
        Some(eq_client_core::world::BeginSpell {
            name: record.name.as_deref()?,
            bard_text: record.other_cast_text.as_deref(),
            affect_index: record.cast_affect_index?,
        })
    }

    fn impact(&self, spell: u32) -> Option<eq_client_core::world::SpellImpact<'_>> {
        let definition = self.spell(spell)?;
        Some(eq_client_core::world::SpellImpact {
            on_you: definition.on_you.as_deref(),
            on_other: definition.on_other.as_deref(),
            discipline: definition.discipline(),
        })
    }

    fn target_animation(&self, spell: u32) -> Option<u16> {
        self.spell(spell)?.target_animation
    }

    fn cast_duration(&self, spell: u32) -> Option<std::time::Duration> {
        self.spell(spell)?
            .cast_ms
            .map(|ms| std::time::Duration::from_millis(u64::from(ms)))
    }
    fn timing(&self, spell: u32) -> Option<SpellTiming> {
        Self::timing(self, spell)
    }

    fn instant_effect(&self, spell: u32) -> bool {
        Self::instant_effect(self, spell)
    }

    fn buff_band(&self, spell: u32) -> Option<eq_client_core::buffs::Band> {
        let definition = self.spell(spell)?;
        let (short, last) = definition.buff_band?;
        Some(eq_client_core::buffs::Band {
            beneficial: definition.beneficial?,
            short: short || (!last && !self.0.has_short_buff_flags && short_bard_pulse(definition)),
            last,
        })
    }

    fn effect_ids(&self, spell: u32) -> Option<[u32; 12]> {
        Some(self.mechanics(spell)?.effects.map(|slot| slot.id))
    }

    fn placement_effects(
        &self,
        spell: u32,
    ) -> Option<[eq_client_core::buffs::placement::Effect; 12]> {
        Some(
            self.mechanics(spell)?
                .effects
                .map(|slot| eq_client_core::buffs::placement::Effect {
                    id: slot.id,
                    base: slot.base,
                    formula: slot.formula,
                    max: slot.maximum,
                }),
        )
    }

    fn bard_level(&self, spell: u32) -> Option<bool> {
        const BARD: u32 = 8;
        // The class level the program tests (0x44e755(8)): 255 for none.
        self.installed_scribe_level(spell, BARD)
            .map(|level| level != u8::MAX)
    }

    fn target_type(&self, spell: u32) -> Option<u32> {
        self.spell(spell)?.target_type
    }

    fn feigns(&self, spell: u32) -> bool {
        const FEIGN: u32 = 74;
        self.mechanics(spell)
            .is_some_and(|mechanics| mechanics.effects.iter().any(|effect| effect.id == FEIGN))
    }
}

/// A discipline's spell record, as [`SpellNames::discipline`] reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisciplineSpell {
    /// Field 1, the spell's name, which lines and the typed word use.
    pub name: String,
    /// Field 168, the discipline flag (spell +0x1c4).
    pub flagged: bool,
    /// Fields 104-119, the level each class gets it at; 255 for none.
    pub class_levels: [Option<u8>; 16],
    /// Field 167, its reuse timer slot (spell +0x1c0).
    pub timer: u32,
    /// A duration (field 16) and target type 6: such a discipline waits
    /// for the discipline slot to be free (0x4bb039).
    pub timed_self: bool,
}

/// The installed client's spells, with the client's words for them.
#[derive(Resource)]
pub struct SpellNames(crate::spell_provider::Provider);

// Some Titanium spell tables leave the entire short-window column clear.
// Estimate the first window only when the whole short column is empty.
// In the local EQEmu spell table, beneficial Bard pulses through level
// 70 use the short band except movement speed and invulnerability.
// Titanium itself uses flags. A received slot always wins this estimate.
fn short_bard_pulse(spell: &eq_client_assets::spells::Definition) -> bool {
    const BARD: usize = 7;
    spell.beneficial == Some(true)
        && matches!(spell.class_levels[BARD], Some(1..=70))
        && spell
            .class_levels
            .iter()
            .enumerate()
            .all(|(index, level)| index == BARD || *level == Some(u8::MAX))
        && spell.mana == Some(0)
        && spell
            .timing
            .is_some_and(|t| t.recast_ms == 0 && t.recovery_ms == 0)
        && spell.mechanics.as_ref().is_some_and(|data| {
            data.duration_formula == 5
                && data.duration_cap == 3
                && data.effects.iter().any(|effect| effect.id != 254)
                && !data.effects.iter().any(|effect| {
                    // Speed and Divine Aura stay long. A damaging HP pulse
                    // conflicts with the beneficial flag.
                    matches!(effect.id, 3 | 40) || (effect.id == 0 && effect.base <= 0)
                })
        })
}

impl Default for SpellNames {
    fn default() -> Self {
        Self::from_definitions(std::sync::Arc::default())
    }
}

impl SpellNames {
    /// The given spell definitions, read under the installed client's own
    /// spell tables until a server binds others.
    pub fn from_definitions(
        definitions: std::sync::Arc<eq_client_assets::spells::Definitions>,
    ) -> Self {
        use eq_client_core::spell_tables::{Binding, Policy};
        Self(crate::spell_provider::Provider::new(
            Binding::new(Policy::Installed),
            definitions,
        ))
    }

    /// Uses the spell tables `binding` names; a change starts over.
    pub fn bind(&mut self, binding: eq_client_core::spell_tables::Binding) {
        self.0.bind(binding);
    }

    /// True only on the first failure transition in this provider lifetime.
    pub fn receive(&mut self, fact: &eq_client_core::spell_tables::Envelope) -> bool {
        self.0.receive(fact)
    }

    /// Whether spell mechanics can be read now.
    pub fn ready(&self) -> bool {
        self.0.ready()
    }
    /// Loads labels and timing from the user's installation; assets are never bundled.
    pub fn load(config: &crate::ViewerConfig) -> Self {
        let layout = config.installed_client.spell_file();
        Self::from_definitions(
            config
                .eq_directory
                .as_deref()
                .and_then(|path| eq_client_assets::spells::Definitions::read(path, &layout).ok())
                .unwrap_or_default()
                .into(),
        )
    }

    /// Spells from the text of a spell file.
    #[cfg(any(test, feature = "testing"))]
    pub fn parse(text: &str) -> Self {
        Self::parse_for(text, eq_client_assets::ui::InstalledClient::Titanium)
    }

    /// Synthetic spell data through the same generation layout as loading.
    #[cfg(any(test, feature = "testing"))]
    pub fn parse_for(text: &str, client: eq_client_assets::ui::InstalledClient) -> Self {
        Self::from_definitions(
            eq_client_assets::spells::Definitions::parse(text, &client.spell_file()).into(),
        )
    }

    /// The spell with this id, while mechanics can be read.
    pub fn spell(&self, id: u32) -> Option<&eq_client_assets::spells::Definition> {
        self.0.get(id)
    }

    /// The level this class casts the spell at, 255 for a class that
    /// can't, from the installed spell table only.
    pub fn class_level(&self, id: u32, class: u32) -> Option<u8> {
        self.installed_scribe_level(id, class)
    }

    /// Class requirements are known only for the installed spell table.
    pub fn installed_scribe_level(&self, id: u32, class: u32) -> Option<u8> {
        if !matches!(
            self.0.readiness(),
            crate::spell_provider::Readiness::Installed
        ) {
            return None;
        }
        let index = usize::try_from(class.checked_sub(1)?).ok()?;
        self.spell(id)?.class_levels.get(index).copied().flatten()
    }

    /// Read R49-21b's song test for an item's spell, from the installed
    /// spell data: the player's class has a level for it that is neither 0
    /// nor 255. `None` without installed definitions or without this
    /// spell's class levels in them, where the session falls back to its
    /// memorized test (6.542).
    ///
    /// This legacy item/song classification remains level-only. The verified
    /// input exception additionally requires the installed discipline flag
    /// to be known clear; see `installed_bard_cast_exempt`.
    pub fn installed_class_spell(&self, id: u32, class: u32) -> Option<bool> {
        if !matches!(
            self.0.readiness(),
            crate::spell_provider::Readiness::Installed
        ) {
            return None;
        }
        let index = usize::try_from(class.checked_sub(1)?).ok()?;
        let level = (*self.spell(id)?.class_levels.get(index)?)?;
        Some(level != 0 && level != u8::MAX)
    }

    /// The installed spell qualifies for the input-specific class-8 exception.
    /// The caller must also verify the actor's class. Missing metadata grants
    /// no exemption and does not change the legacy item/song classifier.
    pub fn installed_bard_cast_exempt(&self, id: u32) -> bool {
        self.installed_class_spell(id, 8) == Some(true)
            && self
                .spell(id)
                .and_then(eq_client_assets::spells::Definition::discipline)
                == Some(false)
    }

    /// Group from an installed definition. Replayed definitions have no
    /// verified mapping for this field.
    pub fn linked_timer(&self, id: u32) -> Option<u32> {
        if !matches!(
            self.0.readiness(),
            crate::spell_provider::Readiness::Installed
        ) {
            return None;
        }
        self.spell(id)?.linked_timer
    }

    /// What Titanium's 0x4bb39d reads of a discipline's spell record (reads
    /// R48 and R48b c): its name, flag, class levels, timer slot and whether
    /// it is timed and self-targeted. Only the installed spell table gives
    /// these, so a replayed or Mac-era table gives none.
    pub fn discipline(&self, id: u32) -> Option<DisciplineSpell> {
        if !matches!(
            self.0.readiness(),
            crate::spell_provider::Readiness::Installed
        ) {
            return None;
        }
        let spell = self.spell(id)?;
        Some(DisciplineSpell {
            name: spell.name.clone()?,
            flagged: spell.discipline()?,
            class_levels: spell.class_levels,
            timer: spell.discipline_timer?,
            timed_self: spell.timed_self()?,
        })
    }

    /// A discipline's reuse timer slot. No replay changes it, so it can be
    /// read on every server.
    pub fn discipline_timer(&self, id: u32) -> Option<u32> {
        self.0.text(id)?.discipline_timer
    }

    /// The spells that cost no mana and that this class gets, lowest number
    /// first: each one's number, its name and the level the class gets it
    /// at. A server that takes disciplines by name picks from these.
    pub fn free_spells(&self, class: u32) -> impl Iterator<Item = (u32, &str, u8)> {
        let class = class
            .checked_sub(1)
            .and_then(|class| usize::try_from(class).ok());
        self.0.table().filter_map(move |(id, spell)| {
            let level = (*spell.class_levels.get(class?)?)?;
            (spell.mana == Some(0) && level != u8::MAX).then_some((
                id,
                spell.name.as_deref()?,
                level,
            ))
        })
    }

    /// What the cast start's target rules read of the spell; None where its
    /// table gives no target type. A field the table leaves out counts as
    /// clear, so it refuses nothing.
    pub fn aim(&self, id: u32) -> Option<eq_client_core::world::SpellAim> {
        /// `EQEmu`'s name for it is temporary pets.
        const CALLS_PETS: u32 = 152;
        let spell = self.spell(id)?;
        Some(eq_client_core::world::SpellAim {
            target_type: spell.target_type?,
            discipline: spell.discipline().unwrap_or(false),
            never_on_caster: spell.never_on_caster.unwrap_or(false),
            calls_pets: spell
                .mechanics
                .as_ref()
                .is_some_and(|data| data.effects.iter().any(|effect| effect.id == CALLS_PETS)),
        })
    }

    /// The spell's recovery and recast times.
    pub fn timing(&self, id: u32) -> Option<SpellTiming> {
        self.spell(id)?.timing.map(|timing| SpellTiming {
            recovery_ms: timing.recovery_ms,
            recast_ms: timing.recast_ms,
        })
    }

    /// Looks up local mechanics by the server's exact spell ID, never by display name.
    pub fn mechanics(&self, id: u32) -> Option<&eq_client_assets::spells::Mechanics> {
        self.spell(id)?.mechanics.as_ref()
    }

    /// Only an explicit zero duration is an instant effect; unknown rules stay unresolved.
    pub fn instant_effect(&self, id: u32) -> bool {
        self.mechanics(id)
            .is_some_and(eq_client_assets::spells::Mechanics::instant)
    }

    /// The particle effect the installed client draws for a spell.
    pub fn effect(&self, id: u32) -> Option<u32> {
        self.spell(id)?.effect
    }

    /// What the client says when the spell fades from the player.
    pub fn fades(&self, id: u32) -> Option<&str> {
        self.0.text(id)?.fades.as_deref()
    }

    /// Effective mana cost after the selected policy's complete replay. Only
    /// tests read it: no cast is held back for mana here, as the program
    /// holds back none (read R49-34 g).
    #[cfg(any(test, feature = "testing"))]
    pub fn mana(&self, id: u32) -> Option<u32> {
        self.spell(id)?.mana
    }

    /// Whether the ready provider can identify an absent buff definition for display.
    pub fn missing_buff_definition(&self, id: u32) -> bool {
        self.0.missing_buff_definition(id)
    }

    /// The spell's icon in the installed client's spell icons.
    pub fn icon(&self, id: u32) -> Option<u32> {
        self.spell(id)?.icon
    }

    /// Which of the book's two occupied-slot backgrounds the spell uses.
    pub fn beneficial(&self, id: u32) -> Option<bool> {
        self.spell(id)?.beneficial
    }

    /// The spell's cell in the skin's gem icons.
    pub fn gem_icon(&self, id: u32) -> Option<u32> {
        self.spell(id)?.gem_icon
    }

    /// The colour, as ARGB, that tints a gem's background while it holds
    /// the spell, where the installed data gives one.
    pub fn gem_tint(&self, id: u32) -> Option<u32> {
        self.spell(id)?.gem_tint
    }

    /// The tint field's value as the spell file gives it, before it
    /// resolves to a colour.
    pub fn gem_tint_field(&self, id: u32) -> Option<u32> {
        self.spell(id)?.gem_tint_field
    }

    /// The motion a spell's caster plays while casting, as the servers'
    /// animation number, from the installed spell data.
    pub fn casting_animation(&self, id: u32) -> Option<u16> {
        self.spell(id)?.casting_animation
    }

    /// The spell's name, or "Spell N" where the installation has none.
    pub fn label(&self, id: u32) -> String {
        self.0
            .text(id)
            .and_then(|spell| spell.name.clone())
            .unwrap_or_else(|| format!("Spell {id}"))
    }

    /// Effective local values; other server adjustments can still apply.
    pub fn details(&self, id: u32) -> String {
        let Some(spell) = self.spell(id) else {
            use crate::spell_provider::Readiness;
            match self.0.readiness() {
                Readiness::AwaitingRegistration => return "Awaiting spell registration".into(),
                Readiness::AwaitingReplay => return "Awaiting this zone's spell replay".into(),
                Readiness::Unavailable(_) => return "Server spell data unavailable".into(),
                Readiness::Installed | Readiness::Ready { .. } => (),
            }
            return "Local spell details unavailable".into();
        };
        let basis = if matches!(
            self.0.readiness(),
            crate::spell_provider::Readiness::Installed
        ) {
            "Base"
        } else {
            "Effective"
        };
        format!(
            "{basis}: {} mana | {}s cast | {} range",
            spell
                .mana
                .map_or_else(|| "--".into(), |value| value.to_string()),
            spell.cast_ms.map_or_else(
                || "--".into(),
                |value| format!("{:.1}", f64::from(value) / 1000.0)
            ),
            spell
                .range
                .map_or_else(|| "--".into(), |value| format!("{value:.0}"))
        )
    }
}

#[cfg(test)]
mod tests {
    use super::SpellNames;
    use eq_client_core::world::SpellAim;

    /// Spell 73's line of the installed table, with these fields set.
    fn spells(fields: &[(usize, &str)]) -> SpellNames {
        let mut line = vec!["0"; 183];
        line[0] = "73";
        line[1] = "Synthetic spell";
        for (field, value) in fields {
            line[*field] = value;
        }
        SpellNames::parse(&line.join("^"))
    }

    #[test]
    fn the_aim_reads_the_target_type_both_flags_and_the_pet_call() {
        let plain = SpellAim {
            target_type: 13,
            ..SpellAim::default()
        };
        assert_eq!(spells(&[(98, "13")]).aim(73), Some(plain));
        // Field 150 whatever its sign, field 168, and effect 152 in any slot.
        let kept_off = SpellAim {
            never_on_caster: true,
            ..plain
        };
        assert_eq!(spells(&[(98, "13"), (150, "-1")]).aim(73), Some(kept_off));
        let discipline = SpellAim {
            discipline: true,
            ..plain
        };
        assert_eq!(spells(&[(98, "13"), (168, "1")]).aim(73), Some(discipline));
        let pets = SpellAim {
            calls_pets: true,
            ..plain
        };
        for slot in [86, 91, 97] {
            let names = spells(&[(98, "13"), (slot, "152")]);
            assert_eq!(names.aim(73), Some(pets), "slot {slot}");
        }
        // Its neighbour is not it, and a spell the table lacks has no aim.
        assert_eq!(spells(&[(98, "13"), (86, "153")]).aim(73), Some(plain));
        assert_eq!(spells(&[(98, "13")]).aim(74), None);
        assert_eq!(SpellNames::default().aim(73), None);
    }
}
