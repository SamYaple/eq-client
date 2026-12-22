//! Admission-scoped buff state, independent of rendering and local spell assets.
use crate::{Buff, BuffUpdate, SpellEffect};
pub use eq_network_game::buffs::{
    Applies, BuffCommand, cancel,
    placement::{self, Band},
    scale_instrument_effect,
};
mod carried;
pub use carried::{Carried, Landed, total_with};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

/// How long a server tick lasts: the unit buff durations count in.
pub const TICK: Duration = Duration::from_secs(6);

/// A received slot's duration record and its separate local elapsed estimate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceivedDuration {
    /// The signed tick count in the last received record, unchanged by reads.
    pub duration_ticks: i32,
    /// Time since the core applied that record, excluding unknown transport,
    /// queue and pre-admission staging delays. Reading does not refresh it.
    pub observation_age: Duration,
    /// Local elapsed estimate for a nonnegative tick count, not current server
    /// ticks. Negative special durations have no finite estimate.
    pub estimated_remaining: Option<Duration>,
}

/// How long a buff or effect has left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeLeft {
    /// It has no set end, as a permanent buff or an aura's.
    Lasting,
    /// About this long, counted down from when it started: the server's
    /// ticks do not keep to the client's clock, so it can be a tick out.
    About(Duration),
}

impl TimeLeft {
    /// What is left at `now` of this many ticks, counted from `since`; a
    /// negative count, as a server gives a buff with no end, lasts.
    #[must_use]
    pub fn of_ticks(ticks: i64, since: Instant, now: Instant) -> Self {
        u64::try_from(ticks).map_or(Self::Lasting, |ticks| {
            let whole = Duration::from_secs(ticks.saturating_mul(TICK.as_secs()));
            Self::About(whole.saturating_sub(now.saturating_duration_since(since)))
        })
    }
}

/// The official client's two effects windows, which split the server's buff
/// slots between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EffectWindow {
    /// The lasting effects: the slots of the admission's buff table.
    Long,
    /// The short ones, such as songs: the slots the server numbers after
    /// the table's.
    Short,
}

/// What a button of an effects window shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shown<'a> {
    /// A buff in the server slot the button stands for, and that slot.
    Slot(u32, &'a Buff),
    /// An effect without a full received record, placed by the slot finder
    /// or a bounded association with a real named fade.
    Modelled(u32, &'a SpellEffect),
    /// An effect without a received or modelled slot. Its window and
    /// button are for display only.
    Unplaced(&'a SpellEffect),
}

impl Shown<'_> {
    /// The spell of the buff or effect.
    #[must_use]
    pub fn spell_id(self) -> u32 {
        match self {
            Self::Slot(_, buff) => buff.spell_id,
            Self::Modelled(_, effect) | Self::Unplaced(effect) => u32::from(effect.spell_id),
        }
    }
}

/// Why a landed effect has no modelled slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoSlot {
    /// The generation's program is unread for this, so no slot finder is
    /// ported ([`eq_network_game::GameDialect::buff_placement`]).
    NoFinder,
    /// The program's slot finder, as far as it is ported, names none.
    Unplaceable(placement::Unplaced),
    /// Another landed effect is held without a slot, so where the program's
    /// table has room is unknown until explicit records resolve occupancy.
    OccupancyUnknown,
}

/// The server's word contradicted a removal the slot finder predicted
/// (6.612 T1): it still holds the spell the landing's step 4 or step 6
/// removed. The server's word stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Disagreement {
    /// The spell predicted removed.
    pub removed: u32,
    /// The landing that removed it.
    pub landed: u16,
    /// The rule that removed it.
    pub rule: Option<placement::Rule>,
}

/// A removal the slot finder predicted, awaiting the server's word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Predicted {
    landed: u16,
    rule: Option<placement::Rule>,
}

/// What the client knows about a landing on the player, for placing it as
/// the Titanium program does (R3, R20, R49-22e).
#[derive(Clone, Debug, Default)]
pub struct Landing {
    /// The generation's slot finder, where its program is read
    /// ([`eq_network_game::GameDialect::buff_placement`]).
    pub finder: Option<placement::Finder>,
    /// What the spell data says of the landing spell: its band, Bard level
    /// and effects, and the level its values are worked out at (the
    /// caster's, where known). A field the data lacks is `None`.
    pub spell: placement::Spell,
    /// What the spell data says of each spell the player holds, by spell.
    /// A held spell missing here is known by its id alone. Each held one's
    /// level comes from its record, where the tracker holds it.
    pub held: BTreeMap<u32, placement::Spell>,
    /// Whether a held spell carries effect 148, step 2's blocker; unknown
    /// when held effect identifiers are missing and none proves a blocker.
    pub blocker: Option<bool>,
    /// The record's type byte the program writes (R20 (d)): 4 for a spell
    /// of target type 13 or 20 the caster cast on themselves, else 2;
    /// `None` where the target type is not known.
    pub record_type: Option<u8>,
    /// The caster's level as the program records it, where known.
    pub caster_level: Option<u8>,
    /// Whether the spell carries effect 0x43, 0x65 or 0x71, on which step 3
    /// refuses a refresh and keeps the old record (R20 (g)); unknown without
    /// the spell's effect identifiers.
    pub keeps_record: Option<bool>,
}

impl Landing {
    // The slot finder can lack a stacking value even when the spell's
    // display band is known. Keep the long window for unknown bands and
    // generations without a slot finder.
    fn unplaced_window(&self) -> EffectWindow {
        if self.finder.is_some()
            && self
                .spell
                .band
                .is_some_and(|band| band.beneficial && band.short)
        {
            EffectWindow::Short
        } else {
            EffectWindow::Long
        }
    }
}

/// A landing held in a modelled slot.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Model {
    /// The record the program would hold, as far as it is read (R20 (d)).
    /// Fields not read, or not known to this client, are 0.
    record: Buff,
    /// Whether the record's type byte is known; one that isn't matches any.
    type_known: bool,
    /// Whether the caster level is established rather than the UI's zero fallback.
    level_known: bool,
    /// Whether the native refresh decision selects this record unambiguously.
    choice_known: bool,
}

impl Model {
    /// Retains the display model while separately tracking a proven record choice.
    fn landed(old: Option<Self>, spell: u16, landing: &Landing) -> Self {
        let caster_level = landing.caster_level.unwrap_or(0);
        match old {
            Some(mut old)
                if landing.keeps_record == Some(true) || old.record.caster_level > caster_level =>
            {
                old.choice_known &= landing.keeps_record == Some(true)
                    || (old.level_known && landing.caster_level.is_some());
                old
            }
            old => Self {
                record: Buff {
                    spell_id: u32::from(spell),
                    caster_level,
                    effect_type: landing.record_type.unwrap_or(2),
                    // A constant 10, not the action's modifier (R20 (d)).
                    bard_modifier: 10,
                    // Duration (0x410e5a/0x40ebc3), counters and caster ID
                    // remain unread/modelled.
                    duration_ticks: 0,
                    counters: 0,
                    caster_id: 0,
                },
                type_known: landing.record_type.is_some(),
                level_known: landing.caster_level.is_some(),
                choice_known: landing.caster_level.is_some()
                    && landing.blocker == Some(false)
                    && old.as_ref().is_none_or(|old| {
                        old.choice_known
                            && old.level_known
                            && landing.caster_level.is_some()
                            && landing.keeps_record == Some(false)
                    }),
            },
        }
    }
}

/// Server slots and observed lasting effects awaiting explicit slot information.
#[derive(Clone, Debug, Default)]
pub struct BuffTracker {
    revision: u64,
    cancellation: Option<cancel::Update>,
    slots: Option<BTreeMap<u32, Buff>>,
    /// When the server last gave each slot's buff, which its ticks count
    /// down from.
    given: BTreeMap<u32, Instant>,
    effects: BTreeMap<u16, SpellEffect>,
    /// The effects without a slot, by spell, in the order they landed.
    landed: Vec<u16>,
    /// When each effect without a slot last landed.
    landed_at: BTreeMap<u16, Instant>,
    /// How many slots the admission's buff table holds: the long window's.
    long_slots: u32,
    /// The slot modelled for each landed effect that has one, by slot.
    placed: BTreeMap<u32, u16>,
    /// The record of each landed effect in a modelled slot, by spell.
    models: BTreeMap<u16, Model>,
    /// The failure and display window for each landing without a slot.
    unplaced: BTreeMap<u16, (NoSlot, EffectWindow)>,
    /// How many times in this admission the server's word disagreed with
    /// the slots as held: a fade or update naming a slot other than the
    /// one the spell is held in, an update for a spell held nowhere, or a
    /// fade that left its spell held for its type byte.
    mismatches: u32,
    /// The removals the slot finder predicted, by the spell removed, until
    /// the server's word confirms or contradicts them (6.612 T1).
    predicted: BTreeMap<u32, Predicted>,
    /// The predictions the server's word contradicted, for the caller to
    /// report.
    disagreements: Vec<Disagreement>,
    /// Real Titanium fade slots awaiting the next own landing in this receive
    /// frame. This is bounded by the generation's slot count, not a packet ACK.
    faded: BTreeSet<u32>,
    /// A fade named this slot for a different spell than its local occupant.
    /// Preserve membership, but do not allow a click-off using that ambiguity.
    uncertain: BTreeSet<u32>,
}

impl BuffTracker {
    /// Starts a new authoritative snapshot from the admission's buff table,
    /// which holds this many slots, given at `now`, discarding
    /// previous-admission effects.
    pub fn replace_snapshot(&mut self, slots: BTreeMap<u32, Buff>, long_slots: u32, now: Instant) {
        self.revision = self.revision.wrapping_add(1);
        self.cancellation = None;
        self.given = slots.keys().map(|slot| (*slot, now)).collect();
        // The zone-in's table is the server's whole word: a predicted
        // removal it still holds was wrong.
        for buff in slots.values() {
            self.contradicted(buff.spell_id);
        }
        self.predicted.clear();
        self.slots = Some(slots);
        self.long_slots = long_slots;
        self.effects.clear();
        self.landed.clear();
        self.landed_at.clear();
        self.placed.clear();
        self.models.clear();
        self.unplaced.clear();
        self.faded.clear();
        self.uncertain.clear();
        self.mismatches = 0;
    }

    /// Ends the one-receive-frame fade/landing association heuristic. A frame
    /// may drain several message batches, or stop partway through a backlog.
    pub(crate) fn end_receive_frame(&mut self) {
        self.faded.clear();
    }

    /// Whether conflicting received occupant evidence permits selecting this
    /// slot for cancellation. This does not establish spell cancellability.
    #[must_use]
    pub fn cancellation_slot_known(&self, slot: u32) -> bool {
        !self.uncertain.contains(&slot)
    }

    /// A received or modelled slot owns its button. Other effects fill
    /// empty buttons in landing order within their respective windows.
    #[must_use]
    pub fn in_window(&self, window: EffectWindow, button: u32) -> Option<Shown<'_>> {
        let slots = self.slots.as_ref()?;
        let first = match window {
            EffectWindow::Short => self.long_slots,
            EffectWindow::Long if button >= self.long_slots => return None,
            EffectWindow::Long => 0,
        };
        let slot = first.checked_add(button)?;
        if let Some(buff) = slots.get(&slot) {
            return Some(Shown::Slot(slot, buff));
        }
        if let Some(spell) = self.placed.get(&slot) {
            return self
                .effects
                .get(spell)
                .map(|effect| Shown::Modelled(slot, effect));
        }
        let mut waiting = self.landed.iter().filter(|spell| {
            self.unplaced
                .get(*spell)
                .is_some_and(|&(_, band)| band == window)
        });
        for earlier in first..slot {
            if !slots.contains_key(&earlier) && !self.placed.contains_key(&earlier) {
                waiting.next()?;
            }
        }
        self.effects.get(waiting.next()?).map(Shown::Unplaced)
    }

    /// The slot modelled for a landed effect.
    #[must_use]
    pub fn slot_of(&self, spell: u16) -> Option<u32> {
        self.placed
            .iter()
            .find(|(_, placed)| **placed == spell)
            .map(|(slot, _)| *slot)
    }

    /// Why a landed effect has no modelled slot.
    #[must_use]
    pub fn unplaced_reason(&self, spell: u16) -> Option<NoSlot> {
        self.unplaced.get(&spell).map(|&(reason, _)| reason)
    }

    /// How many times the server contradicted a modelled slot in this
    /// admission.
    #[must_use]
    pub const fn slot_mismatches(&self) -> u32 {
        self.mismatches
    }

    /// The landed effects with a modelled slot, by slot.
    #[must_use]
    pub const fn modelled(&self) -> &BTreeMap<u32, u16> {
        &self.placed
    }

    /// The record the program would hold for a landed effect in a modelled
    /// slot, as far as it is read (R20 (d)); unread fields are 0.
    #[must_use]
    pub fn modelled_record(&self, spell: u16) -> Option<&Buff> {
        self.models.get(&spell).map(|model| &model.record)
    }

    /// A native-modelled record with established type, caster level and refresh
    /// choice. Duration and unread bookkeeping remain modelled evidence.
    #[must_use]
    pub fn modelled_effect_record(&self, spell: u16) -> Option<&Buff> {
        self.models
            .get(&spell)
            .filter(|model| model.type_known && model.level_known && model.choice_known)
            .map(|model| &model.record)
    }

    /// Number of slots in the admission table, which the long window shows.
    #[must_use]
    pub const fn long_slots(&self) -> u32 {
        self.long_slots
    }

    /// Whether the short window has an effect to show, even if its slot is unknown.
    #[must_use]
    pub fn has_short(&self) -> bool {
        self.slots.as_ref().is_some_and(|slots| {
            slots.range(self.long_slots..).next().is_some()
                || self.placed.range(self.long_slots..).next().is_some()
                || self
                    .unplaced
                    .values()
                    .any(|&(_, window)| window == EffectWindow::Short)
        })
    }

    /// The landed effects without a modelled slot, in the order they
    /// landed, with why each has none (`None` before any admission table).
    pub fn unslotted(&self) -> impl Iterator<Item = (&SpellEffect, Option<NoSlot>)> + '_ {
        self.landed
            .iter()
            .filter(|spell| self.slot_of(**spell).is_none())
            .filter_map(|spell| Some((self.effects.get(spell)?, self.unplaced_reason(*spell))))
    }

    /// Creates a tracker with a known empty admission snapshot.
    #[must_use]
    pub fn empty_snapshot() -> Self {
        Self {
            slots: Some(BTreeMap::new()),
            ..Self::default()
        }
    }

    /// Clears all state on disconnect, death or a new zone admission.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Revision of received snapshots and own-player slot notifications.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// The last cancellation report, separate from received membership.
    #[must_use]
    pub const fn cancellation(&self) -> Option<&cancel::Update> {
        self.cancellation.as_ref()
    }

    /// Records an admission-filtered report without predicting membership.
    pub(crate) fn cancellation_news(&mut self, update: cancel::Update) {
        self.cancellation = Some(update);
    }

    /// Drops request progress while keeping received membership.
    pub(crate) fn clear_cancellation(&mut self) {
        self.cancellation = None;
    }

    /// Returns occupied server slots; `None` means no snapshot has arrived.
    #[must_use]
    pub fn slots(&self) -> Option<&BTreeMap<u32, Buff>> {
        self.slots.as_ref()
    }

    /// The spells of every buff the player holds: those in the server's
    /// slots, then those that landed with no slot given. What a buff does
    /// to the player (its speed, its strength) is read through this, so a
    /// buff counts whether or not the server said where it went.
    pub fn spells(&self) -> impl Iterator<Item = u32> + '_ {
        self.slots
            .iter()
            .flat_map(BTreeMap::values)
            .map(|buff| buff.spell_id)
            .chain(self.effects.keys().map(|spell| u32::from(*spell)))
    }

    /// Returns observed effects whose server slot and duration are not supplied.
    #[must_use]
    pub fn effects(&self) -> &BTreeMap<u16, SpellEffect> {
        &self.effects
    }

    /// Reads duration evidence only for an occupied received slot. Modelled
    /// records and unslotted landings supply no received-duration provenance.
    #[must_use]
    pub fn received_duration(&self, slot: u32, now: Instant) -> Option<ReceivedDuration> {
        let buff = self.slots.as_ref()?.get(&slot)?;
        let given = self.given.get(&slot)?;
        let observation_age = now.saturating_duration_since(*given);
        Some(ReceivedDuration {
            duration_ticks: buff.duration_ticks,
            observation_age,
            estimated_remaining: match TimeLeft::of_ticks(
                i64::from(buff.duration_ticks),
                *given,
                now,
            ) {
                TimeLeft::About(remaining) => Some(remaining),
                TimeLeft::Lasting => None,
            },
        })
    }

    /// How long the buff in a server slot has left at `now`: the ticks the
    /// server last gave it, counted down since.
    #[must_use]
    pub fn time_left(&self, slot: u32, now: Instant) -> Option<TimeLeft> {
        let buff = self.slots.as_ref()?.get(&slot)?;
        let given = self.given.get(&slot)?;
        Some(TimeLeft::of_ticks(
            i64::from(buff.duration_ticks),
            *given,
            now,
        ))
    }

    /// When an effect without a slot last landed, which the spell's own
    /// duration counts down from.
    #[must_use]
    pub fn landed(&self, spell: u16) -> Option<Instant> {
        self.landed_at.get(&spell).copied()
    }

    /// Records an icon-bearing action at `now`, after the caller excludes
    /// known instant spells, and models the slot the program gives it with
    /// the generation's slot finder (`landing.finder`) from what `landing`
    /// says. A refresh of a buff held in a slot keeps that slot, as the
    /// program's step 3 does, and takes the slot over from a received
    /// record, whose duration no longer holds; where step 3 refuses the
    /// refresh, the old record stays as it was. While another landed effect
    /// is held without a slot, where the program's table has room is
    /// unknown, so a new landing gets no slot: a wrong slot would go out in
    /// a click-off and could take off another buff.
    pub fn observe_effect(&mut self, effect: SpellEffect, landing: &Landing, now: Instant) {
        let faded = std::mem::take(&mut self.faded).into_iter().next();
        if !effect.took_hold() || matches!(effect.spell_id, 0 | u16::MAX) {
            return;
        }
        let spell = effect.spell_id;
        let held: BTreeMap<u32, u32> = self
            .slots
            .iter()
            .flatten()
            .map(|(slot, buff)| (*slot, buff.spell_id))
            .chain(
                self.placed
                    .iter()
                    .map(|(slot, spell)| (*slot, u32::from(*spell))),
            )
            .collect();
        let old = self.held_model(spell, &held);
        let unslotted = self
            .landed
            .iter()
            .any(|landed| self.slot_of(*landed).is_none());
        let held: BTreeMap<u32, placement::Spell> = held
            .iter()
            .map(|(slot, id)| {
                let facts = landing
                    .held
                    .get(id)
                    .copied()
                    .unwrap_or_else(|| placement::Spell::id(*id));
                let level = self.held_level(*slot, *id);
                (
                    *slot,
                    placement::Spell {
                        id: *id,
                        level,
                        ..facts
                    },
                )
            })
            .collect();
        let placed = self.slots.as_ref().map(|_| {
            let finder = landing.finder.ok_or(NoSlot::NoFinder)?;
            if let Some(placed) = faded.map(|slot| self.faded_placement(slot, spell, &held)) {
                return placed;
            }
            if old.is_none() && unslotted {
                return Err(NoSlot::OccupancyUnknown);
            }
            finder(&placement::Landing {
                held: &held,
                spell: placement::Spell {
                    id: u32::from(spell),
                    ..landing.spell
                },
                blocker: landing.blocker.unwrap_or(false),
                // Never known: worn items and alternate abilities may add
                // effect 327 (6.612 T3).
                others_add_no_slots: false,
            })
            .map_err(NoSlot::Unplaceable)
        });
        // The program removes the replaced or evicted buff before it writes
        // the landing; the client predicts it, and the server's word wins.
        if let Some(Ok(placement::Placed {
            removed: Some(removed),
            rule,
            ..
        })) = placed
        {
            self.predict_removal(removed, spell, rule);
        }
        if let Some(slots) = &mut self.slots {
            slots.retain(|_, buff| buff.spell_id != u32::from(spell));
            self.given.retain(|slot, _| slots.contains_key(slot));
        }
        self.placed.retain(|_, placed| *placed != spell);
        self.models.remove(&spell);
        self.unplaced.remove(&spell);
        match placed {
            Some(Ok(placed)) => {
                // Step 3 refuses a refresh where the stored level is above
                // the caster's, or for effects 0x43, 0x65 and 0x71, and
                // keeps the old record (R20 (g)).
                let model = Model::landed(old, spell, landing);
                self.placed.insert(placed.slot, spell);
                self.models.insert(spell, model);
            }
            Some(Err(why)) => {
                self.unplaced
                    .insert(spell, (why, landing.unplaced_window()));
            }
            None => {}
        }
        self.landed_at.insert(spell, now);
        if self.effects.insert(spell, effect).is_none() {
            self.landed.push(spell);
        }
    }

    /// The record step 3 would refresh: the spell's first slot's.
    fn held_model(&self, spell: u16, held: &BTreeMap<u32, u32>) -> Option<Model> {
        let (slot, _) = held.iter().find(|(_, held)| **held == u32::from(spell))?;
        self.slots
            .as_ref()
            .and_then(|slots| slots.get(slot))
            .map(|buff| Model {
                record: buff.clone(),
                type_known: true,
                level_known: true,
                choice_known: true,
            })
            .or_else(|| self.models.get(&spell).cloned())
    }

    fn faded_placement(
        &self,
        slot: u32,
        spell: u16,
        held: &BTreeMap<u32, placement::Spell>,
    ) -> Result<placement::Placed, NoSlot> {
        if self.uncertain.contains(&slot)
            || held
                .get(&slot)
                .is_some_and(|held| held.id != u32::from(spell))
            || self
                .landed
                .iter()
                .any(|other| *other != spell && self.slot_of(*other).is_none())
        {
            return Err(NoSlot::OccupancyUnknown);
        }
        Ok(placement::Placed {
            slot,
            removed: None,
            rule: None,
        })
    }

    /// The level a held slot's values are worked out at: its record's
    /// stored level (byte +1), where the tracker holds it.
    fn held_level(&self, slot: u32, spell: u32) -> Option<u8> {
        if let Some(buff) = self.slots.as_ref().and_then(|slots| slots.get(&slot)) {
            return Some(buff.caster_level);
        }
        let model = self.models.get(&u16::try_from(spell).ok()?)?;
        model.level_known.then_some(model.record.caster_level)
    }

    /// Drops the buff in `slot` as the slot finder predicts the program
    /// does, and remembers it until the server's word confirms it.
    fn predict_removal(&mut self, slot: u32, landed: u16, rule: Option<placement::Rule>) {
        let received = self.slots.as_mut().and_then(|slots| slots.remove(&slot));
        let removed = if let Some(buff) = received {
            self.given.remove(&slot);
            Some(buff.spell_id)
        } else if let Some(held) = self.placed.get(&slot).copied() {
            self.end_effect(held);
            Some(u32::from(held))
        } else {
            None
        };
        if let Some(removed) = removed.filter(|removed| *removed != u32::from(landed)) {
            self.predicted.insert(removed, Predicted { landed, rule });
        }
    }

    /// The server's word holds `spell`: a removal predicted for it was
    /// wrong.
    fn contradicted(&mut self, spell: u32) {
        if let Some(predicted) = self.predicted.remove(&spell) {
            self.mismatch();
            self.disagreements.push(Disagreement {
                removed: spell,
                landed: predicted.landed,
                rule: predicted.rule,
            });
        }
    }

    /// The predictions the server's word has contradicted since the last
    /// call (6.612 T1).
    pub fn take_disagreements(&mut self) -> Vec<Disagreement> {
        std::mem::take(&mut self.disagreements)
    }

    /// Removes a landed effect, wherever it is held.
    fn end_effect(&mut self, spell: u16) {
        if self.effects.remove(&spell).is_some() {
            self.landed.retain(|landed| *landed != spell);
            self.landed_at.remove(&spell);
        }
        self.unplaced.remove(&spell);
        self.models.remove(&spell);
        self.placed.retain(|_, placed| *placed != spell);
    }

    /// Applies a buff update, given at `now`, after entity filtering by the
    /// session. Real Titanium named slots deliberately take precedence over
    /// the stock program's by-spell matching placement. Returns
    /// whether it is this admission's first disagreement between the
    /// server's word and the slots as held, which the caller reports once.
    pub fn apply(&mut self, update: BuffUpdate, now: Instant) -> bool {
        self.revision = self.revision.wrapping_add(1);
        if update.applies != Applies::FadeBySpell {
            self.faded.clear();
        }
        let before = self.mismatches;
        // A record for a spell predicted removed says the server still
        // holds it; a fade of it confirms the prediction.
        if update.buff.is_some() {
            self.contradicted(update.spell_id);
        } else {
            self.predicted.remove(&update.spell_id);
        }
        match update.applies {
            Applies::Received => self.apply_received(update, now),
            Applies::FadeBySpell => self.fade_by_spell(&update),
            Applies::BySpell => self.update_by_spell(update, now),
            Applies::BySlot => self.write_slot(update, now),
        }
        before == 0 && self.mismatches > 0
    }

    fn mismatch(&mut self) {
        self.mismatches = self.mismatches.saturating_add(1);
    }

    /// The Mac-era reading: a fade removes its unslotted effect too, and one
    /// carrying the unknown-slot sentinel removes the slotted buff of its
    /// spell: TAKP fades a buff by its spell alone, as its own client finds
    /// it. Repeated empty-slot fades are harmless.
    fn apply_received(&mut self, update: BuffUpdate, now: Instant) {
        if let Ok(id) = u16::try_from(update.spell_id) {
            self.end_effect(id);
        }
        if let Some(slots) = &mut self.slots {
            if let Some(buff) = update.buff {
                slots.insert(update.slot, buff);
                self.given.insert(update.slot, now);
            } else if slots
                .get(&update.slot)
                .is_some_and(|buff| buff.spell_id == update.spell_id)
            {
                slots.remove(&update.slot);
                self.given.remove(&update.slot);
            } else if update.slot == eq_network_game::buffs::UNKNOWN_SLOT {
                slots.retain(|_, buff| buff.spell_id != update.spell_id);
                self.given.retain(|slot, _| slots.contains_key(slot));
            }
        }
    }

    /// Whether a fade or by-spell update of `record_type` reaches a slot of
    /// `held_type`: the program matches the type byte (R20 (e)).
    /// A type-4 record (target types 13 and 20 on oneself) therefore
    /// outlives a type-2 fade, as in the program: a known parity item,
    /// counted as a mismatch (recording checklist 6.459).
    fn same_type(held_type: u8, known: bool, record_type: u8) -> bool {
        held_type != 0 && (!known || held_type == record_type)
    }

    /// Intentional server-order display policy: a real named fade ends its
    /// spell independently of the native record-type matching rule.
    fn fade_in_server_order(&mut self, update: &BuffUpdate, id: u16) {
        let mut mismatch = false;
        if let Some(slots) = &mut self.slots {
            slots.retain(|slot, buff| {
                if buff.spell_id != update.spell_id {
                    return true;
                }
                mismatch |= *slot != update.slot || buff.effect_type != update.record_type;
                false
            });
            self.given.retain(|slot, _| slots.contains_key(slot));
        }
        if let Some(slot) = self.slot_of(id) {
            let model = &self.models[&id];
            mismatch |= slot != update.slot
                || !Self::same_type(
                    model.record.effect_type,
                    model.type_known,
                    update.record_type,
                );
        }
        self.end_effect(id);
        let occupied = self
            .slots
            .as_ref()
            .is_some_and(|slots| slots.contains_key(&update.slot))
            || self.placed.contains_key(&update.slot);
        if occupied {
            // The named spell disappeared, but a different local occupant's
            // actual slot is now uncertain. Do not erase or cancel it by guess.
            self.uncertain.insert(update.slot);
        } else {
            self.uncertain.remove(&update.slot);
        }
        self.faded.insert(update.slot);
        if mismatch || occupied {
            self.mismatch();
        }
    }

    /// Unlike the stock native matching loop, a full real-slot record corrects
    /// both location and membership. Explicit received evidence beats a model.
    fn correct_server_slot(&mut self, update: BuffUpdate, now: Instant) {
        let buff = update.buff.as_ref().expect("a nonempty server record");
        let elsewhere = self.slots.as_ref().is_some_and(|slots| {
            slots
                .iter()
                .any(|(slot, old)| old.spell_id == buff.spell_id && *slot != update.slot)
        }) || u16::try_from(buff.spell_id)
            .ok()
            .and_then(|id| self.slot_of(id))
            .is_some_and(|slot| slot != update.slot);
        let missing = !self.spells().any(|spell| spell == buff.spell_id);
        if let Ok(id) = u16::try_from(buff.spell_id) {
            self.end_effect(id);
        }
        if let Some(slots) = &mut self.slots {
            slots.retain(|_, old| old.spell_id != buff.spell_id);
            self.given.retain(|slot, _| slots.contains_key(slot));
        }
        // Empty old locations are no longer ambiguous; the named write below
        // separately resolves its destination even if another record was there.
        self.uncertain.retain(|slot| {
            self.slots
                .as_ref()
                .is_some_and(|slots| slots.contains_key(slot))
                || self.placed.contains_key(slot)
        });
        if elsewhere || missing {
            self.mismatch();
        }
        self.write_slot(update, now);
    }

    /// Fallback for an unidentified Titanium action-1 slot: removes every
    /// slot holding the spell with the
    /// record's type byte, and the unslotted effect of the spell. A held
    /// slot of another type stays, as in the program, and counts as a
    /// mismatch.
    fn fade_by_spell(&mut self, update: &BuffUpdate) {
        let Ok(id) = u16::try_from(update.spell_id) else {
            return;
        };
        if matches!(id, 0 | u16::MAX) {
            return;
        }
        if update.slot < placement::TITANIUM_PLAYER_SLOTS {
            self.fade_in_server_order(update, id);
            return;
        }
        let record_type = update.record_type;
        let mut elsewhere = false;
        let mut stuck = false;
        if let Some(slots) = &mut self.slots {
            slots.retain(|slot, buff| {
                if buff.spell_id != update.spell_id {
                    return true;
                }
                let goes = Self::same_type(buff.effect_type, true, record_type);
                elsewhere |= goes && *slot != update.slot;
                stuck |= !goes;
                !goes
            });
            self.given.retain(|slot, _| slots.contains_key(slot));
        }
        if let Some(slot) = self.slot_of(id) {
            let model = &self.models[&id];
            if Self::same_type(model.record.effect_type, model.type_known, record_type) {
                elsewhere |= slot != update.slot;
                self.end_effect(id);
            } else {
                stuck = true;
            }
        } else {
            // An unslotted landing ends on its fade, as ever.
            self.end_effect(id);
        }
        if elsewhere || stuck {
            self.mismatch();
        }
    }

    /// A real named slot receives the whole record. For an unidentified slot,
    /// preserve native matching by spell and record type without adding one.
    fn update_by_spell(&mut self, update: BuffUpdate, now: Instant) {
        if update.slot < placement::TITANIUM_PLAYER_SLOTS && update.buff.is_some() {
            self.correct_server_slot(update, now);
            return;
        }
        let Some(buff) = update.buff else {
            // An empty record's type byte matches no held slot.
            return;
        };
        let record_type = update.record_type;
        let mut held = false;
        let mut elsewhere = false;
        if let Some(slots) = &mut self.slots {
            for (slot, old) in slots.iter_mut() {
                if old.spell_id == buff.spell_id
                    && Self::same_type(old.effect_type, true, record_type)
                {
                    held = true;
                    elsewhere |= *slot != update.slot;
                    *old = buff.clone();
                    self.given.insert(*slot, now);
                }
            }
        }
        if let Ok(id) = u16::try_from(buff.spell_id) {
            if let Some(slot) = self.slot_of(id) {
                let model = self.models.get_mut(&id).expect("a placed effect's model");
                if Self::same_type(model.record.effect_type, model.type_known, record_type) {
                    held = true;
                    elsewhere |= slot != update.slot;
                    let proven_write = model.choice_known && model.type_known;
                    model.record = buff.clone();
                    model.type_known = true;
                    model.level_known = true;
                    // This conditional update cannot prove whether an earlier
                    // ambiguous refresh held a different record type.
                    model.choice_known = proven_write;
                    self.landed_at.insert(id, now);
                }
            } else if self.effects.contains_key(&id) {
                // Held without a slot: it stays as it is, and nothing is
                // added.
                held = true;
            }
        }
        if !held || elsewhere {
            self.mismatch();
        }
    }

    /// Titanium action 3: the record, empty or not, goes into the named slot
    /// as it stands, over whatever was held there, received or modelled.
    /// A spell modelled in another slot is then held in two, as in the
    /// program (read). A spell held without a slot ends there: where the
    /// program put its own copy is unknown, so the write is taken as its
    /// place, as before this model (inferred). Only a write over a modelled
    /// slot of another spell contradicts the model.
    fn write_slot(&mut self, update: BuffUpdate, now: Instant) {
        self.uncertain.remove(&update.slot);
        if let Some(spell) = self.placed.get(&update.slot).copied() {
            self.end_effect(spell);
            if u32::from(spell) != update.spell_id {
                self.mismatch();
            }
        }
        if let Ok(id) = u16::try_from(update.spell_id)
            && self.effects.contains_key(&id)
            && self.slot_of(id).is_none()
        {
            self.end_effect(id);
        }
        if let Some(slots) = &mut self.slots {
            if let Some(buff) = update.buff {
                slots.insert(update.slot, buff);
                self.given.insert(update.slot, now);
            } else {
                slots.remove(&update.slot);
                self.given.remove(&update.slot);
            }
        }
    }
}

/// The invisibility state the player's buffs give, as the `EQMac` program
/// numbers it: 1 invisible (effect 12), 2 versus animals (29), 3 versus
/// undead (28), 0 none. Which wins where buffs give more than one is this
/// client's reading (TAKP Batch 1 R1 did not read the recompute's order).
fn invisibility_state<'a>(spells: impl IntoIterator<Item = &'a [u32]>) -> u32 {
    let mut state = 0;
    for effects in spells {
        for (effect, value) in [(12, 1), (29, 2), (28, 3)] {
            if effects.contains(&effect) && (state == 0 || value < state) {
                state = value;
            }
        }
    }
    state
}

/// The steps of the `EQMac` program's drop of the player's invisibility
/// before a cast, a song or an item's click (from the program, TAKP Batch 1
/// R1; recording checklist item 6.163): for each spell effect in `order`,
/// each buff whose spell carries it, lowest slot first, is faded; where
/// that changes the invisibility its buffs give, the new state goes first.
/// `effects` gives a spell's effect ids, where the installed client's spell
/// data has them; a buff without them is left alone. The program's second
/// pass, for an invisibility no buff explains, is not taken: the client
/// knows the player's invisibility only from these buffs.
#[must_use]
pub fn invisibility_drop(
    slots: &BTreeMap<u32, Buff>,
    order: &[u32],
    effects: impl Fn(u32) -> Option<Vec<u32>>,
) -> Vec<crate::InvisibilityStep> {
    use crate::InvisibilityStep;
    let mut remaining: BTreeMap<u32, (u32, Vec<u32>)> = slots
        .iter()
        .filter_map(|(slot, buff)| Some((*slot, (buff.spell_id, effects(buff.spell_id)?))))
        .collect();
    let mut state = invisibility_state(remaining.values().map(|(_, ids)| ids.as_slice()));
    let mut steps = Vec::new();
    for effect in order {
        while let Some(slot) = remaining
            .iter()
            .find(|(_, (_, ids))| ids.contains(effect))
            .map(|(slot, _)| *slot)
        {
            let Some((spell_id, ids)) = remaining.remove(&slot) else {
                break;
            };
            if ids.iter().any(|id| matches!(id, 12 | 28 | 29)) {
                let now = invisibility_state(remaining.values().map(|(_, ids)| ids.as_slice()));
                if now != state {
                    state = now;
                    steps.push(InvisibilityStep::State(now));
                }
            }
            // The wire carries a 16-bit spell; a larger one is no buff the
            // servers sent.
            if let Ok(spell_id) = u16::try_from(spell_id) {
                steps.push(InvisibilityStep::Fade { slot, spell_id });
            }
        }
    }
    steps
}

#[cfg(test)]
mod tests;
