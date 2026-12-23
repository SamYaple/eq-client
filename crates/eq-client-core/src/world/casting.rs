//! The player's own casting: the cast in progress, a request awaiting its
//! answer, the last interruption, and when each memorized spell can be cast
//! again.
use super::gems::{Gems, Rule};
use crate::{
    SpellUpdate,
    disciplines::{Active, Timers},
};
use std::time::{Duration, Instant};

mod options;
mod producers;

/// The Bard's class number.
pub(super) const BARD: u32 = 8;

/// How long a spell takes to come back, from the installed client's data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpellTiming {
    /// Time before any spell can be cast again.
    pub recovery_ms: u32,
    /// Time before this spell can be cast again.
    pub recast_ms: u32,
}

/// What the world needs from the installed client's spell data. The data is
/// the user's own, read where it is installed; the world never guesses it.
pub trait SpellCatalog {
    /// Installed fields selecting another caster's begin message on Titanium.
    fn begin_spell(&self, _spell: u32) -> Option<super::BeginSpell<'_>> {
        None
    }

    /// Installed impact descriptions. Known empty fields differ from unavailable data.
    fn impact(&self, _spell: u32) -> Option<super::SpellImpact<'_>> {
        None
    }

    /// The motion its damage gives a standing target, as the servers'
    /// animation number, when known.
    fn target_animation(&self, _spell: u32) -> Option<u16> {
        None
    }

    /// A spell's recovery and recast times, when known.
    fn timing(&self, spell: u32) -> Option<SpellTiming>;

    /// Applicable cast duration where known. An observed own Begin duration
    /// takes precedence for a subsequent repeat of that spell.
    fn cast_duration(&self, _spell: u32) -> Option<Duration> {
        None
    }

    /// Whether a spell's effect is over at once, leaving no buff behind.
    fn instant_effect(&self, spell: u32) -> bool;

    /// The spell fields that choose the band the Titanium program places a
    /// landing buff in; `None` where they are not known, which leaves the
    /// landing without a modelled slot.
    fn buff_band(&self, _spell: u32) -> Option<crate::buffs::Band> {
        None
    }

    /// A spell's twelve effect ids in order, where the spell data has them.
    fn effect_ids(&self, _spell: u32) -> Option<[u32; 12]> {
        None
    }

    /// A spell's twelve effects with the base, formula and max the slot
    /// finder's step 4 works their values out from (read R49-22e, 0x40f339),
    /// where the spell data has them.
    fn placement_effects(&self, _spell: u32) -> Option<[crate::buffs::placement::Effect; 12]> {
        None
    }

    /// Whether a spell has a Bard level (its Bard class level is not 255,
    /// 0x44e755(8)), where the spell data has the class levels.
    fn bard_level(&self, _spell: u32) -> Option<bool> {
        None
    }

    /// A spell's target type (Titanium field 98), where the spell data has
    /// it.
    fn target_type(&self, _spell: u32) -> Option<u32> {
        None
    }

    /// Whether any of a spell's effect slots is the feign effect (74),
    /// which the Titanium program lies the player down for when it lands on
    /// them (read R21). A spell whose effects are unknown feigns no one
    /// (recording checklist 6.455).
    fn feigns(&self, spell: u32) -> bool;
}

/// A catalog that knows no spells: nothing comes back on a timer, and every
/// lasting effect is kept.
pub struct NoSpells;

impl SpellCatalog for NoSpells {
    fn timing(&self, _spell: u32) -> Option<SpellTiming> {
        None
    }

    fn instant_effect(&self, _spell: u32) -> bool {
        false
    }

    fn feigns(&self, _spell: u32) -> bool {
        false
    }
}

/// What a spell notice did to the player's casting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastNews {
    /// A cast began.
    Began,
    /// A gem refreshed, ending the cast of its spell.
    Refreshed,
    /// The cast was interrupted.
    Interrupted,
    /// A received result ended the cast.
    Ended,
}

/// The player's own casting.
#[derive(Clone, Debug, Default)]
pub struct Casting {
    choices: options::Choices<crate::CastingOptions>,
    book_choices: options::Choices<crate::SpellbookOptions>,
    /// Only the matching local receipt or a lifecycle reset retires a press.
    producers: producers::Producers,
    /// The cast in progress: spell, when it began and how long it takes.
    pub cast: Option<(u16, Instant, Duration)>,
    /// A cast request the session has not had answered yet.
    pub pending: Option<u32>,
    /// The song a Bard is singing, as the session tells it under the
    /// Titanium program's rules (`eq_network_game::spells::CastAnswer::Singing`, read R49-21).
    /// While its own cast is the one under way, only an item's click effect
    /// waits on it ([`Casting::holds_item_use`]).
    pub singing: Option<u32>,
    /// A Bard's `/melody` list (read R49-33 c); each admission starts with
    /// none.
    pub melody: super::Melody,
    /// Whether the player's own refreshes follow the Titanium program's
    /// rule for a Bard, starting no recovery (6.642): a Bard admitted where
    /// the session offers `Capability::BardRefreshTimers`.
    pub(super) bard_refresh: bool,
    /// The request associated with the active cast. TAKP can begin a Luclin
    /// port as spell 2935 and end it naming the requested port.
    requested: Option<u32>,
    /// Request context for the ordered cast notice that follows.
    next_requested: Option<u32>,
    /// The last interruption: when, and the server's message for it.
    pub interrupted: Option<(Instant, u32)>,
    /// When each memorized spell can be cast again.
    pub(super) gems: Gems,
    /// When the admitted knight's profile or locally estimated recovery elapses.
    pub(super) knight_ready: Option<(Instant, crate::knights::ReuseSource)>,
    pub(super) discipline_timers: Timers,
    pub(super) linked_timers: Timers,
    pub(super) active_discipline: Active,
}

impl Casting {
    /// Whether the server's rules let a press go out early by the cast time
    /// ([`crate::server_rules::GemPress`]).
    /// Eligibility remains a local decision, not guaranteed server acceptance.
    #[must_use]
    pub const fn early_gem_press(&self) -> bool {
        matches!(self.gems.rule(), Rule::EarlyStart)
    }
    fn unanswered(&self) -> bool {
        self.producers.held() || self.pending.is_some()
    }

    pub(super) fn reserve_producer_id(&self) -> Option<u64> {
        self.producers.reserve()
    }

    pub(super) fn queued_producer(&self, key: crate::CastProducerKey) -> bool {
        self.producers.queued(key)
    }

    pub(super) fn producer_settled(&self, key: crate::CastProducerKey) -> bool {
        self.producers.settled(key)
    }

    /// Whether a cast is under way that holds other actions back: one
    /// awaiting the server's answer, or one in progress that isn't the
    /// song a Bard is singing. The program holds none of these actions
    /// because of a song (read R49-21d).
    #[must_use]
    pub fn holds_actions(&self) -> bool {
        self.unanswered() || self.casting_other_than_song()
    }

    /// Whether an item's click effect is held back: by whatever holds other
    /// actions, and by a Bard's song for as long as it is up, between its
    /// pulses too. The program tests for any spell held (0x51a2f5).
    #[must_use]
    pub fn holds_item_use(&self) -> bool {
        self.holds_actions() || self.singing.is_some()
    }

    fn casting_other_than_song(&self) -> bool {
        self.cast
            .is_some_and(|(spell, ..)| self.singing != Some(u32::from(spell)))
    }

    /// A gem press can ask the session to stop a song even while a local
    /// enqueue awaits its decision. A worker hold or another cast still wins.
    #[must_use]
    pub fn gem_stops_song(&self) -> bool {
        self.singing.is_some() && self.pending.is_none() && !self.casting_other_than_song()
    }

    /// Whether an approved manual action still waits for casting. An
    /// unacknowledged cast is independent of the acknowledged courtesy option.
    #[must_use]
    pub fn holds_courtesy(&self) -> bool {
        self.unanswered()
            || self
                .choices
                .effective()
                .holds_courtesy(self.holds_actions())
    }

    pub(super) const fn options_result(
        &self,
    ) -> Option<&(u64, Result<crate::CastingOptions, String>)> {
        self.choices.result()
    }

    pub(super) fn options_answered(
        &mut self,
        request_id: u64,
        result: Result<crate::CastingOptions, String>,
        now: Instant,
    ) -> bool {
        self.choices.answered(request_id, result, now)
    }

    pub(super) fn book_options_answered(
        &mut self,
        request_id: u64,
        result: Result<crate::SpellbookOptions, String>,
        now: Instant,
    ) -> bool {
        self.book_choices.answered(request_id, result, now)
    }

    pub(super) fn suspend_options(&mut self) {
        self.choices.suspend();
        self.book_choices.suspend();
    }

    /// Time left on knight recovery. A missing profile field
    /// stays unknown. Zero means the last reported wait has elapsed.
    #[must_use]
    pub fn knight_wait(&self, now: Instant) -> Option<Duration> {
        Some(self.knight_ready?.0.saturating_duration_since(now))
    }

    /// Whether the current knight timer was received or estimated locally.
    #[must_use]
    pub fn knight_reuse_source(&self) -> Option<crate::knights::ReuseSource> {
        self.knight_ready.map(|(_, source)| source)
    }

    /// Last reported active discipline. Silence preserves unknown state.
    #[must_use]
    pub const fn active_discipline(&self) -> Active {
        self.active_discipline
    }

    /// Remaining received reuse in the discipline namespace.
    #[must_use]
    pub fn discipline_wait(&self, timer: u32, now: Instant) -> Option<Duration> {
        self.discipline_timers.remaining(timer, now)
    }

    /// Remaining received reuse in the linked spell namespace.
    #[must_use]
    pub fn linked_wait(&self, timer: u32, now: Instant) -> Option<Duration> {
        self.linked_timers.remaining(timer, now)
    }

    /// The gem's painted readiness, including shared recovery and linked reuse.
    /// `None` means a received transition still needs installed spell timing.
    #[must_use]
    pub fn gem_wait(
        &self,
        gem: u8,
        spell: u32,
        linked: Option<u32>,
        now: Instant,
    ) -> Option<Duration> {
        self.gem_wait_for(gem, spell, linked, now, false)
    }

    /// The ordinary gem click's strict timer boundary. Hotkeys and scripted
    /// input use this same gate; cast completion remains the server's event.
    #[must_use]
    pub fn gem_cast_wait(
        &self,
        gem: u8,
        spell: u32,
        linked: Option<u32>,
        now: Instant,
    ) -> Option<Duration> {
        self.gem_wait_for(gem, spell, linked, now, true)
    }

    fn gem_wait_for(
        &self,
        gem: u8,
        spell: u32,
        linked: Option<u32>,
        now: Instant,
        click: bool,
    ) -> Option<Duration> {
        let linked_wait = linked
            .and_then(|group| self.linked_wait(group, now))
            .unwrap_or_default();
        Some(self.gems.wait(gem, spell, now, click)?.max(linked_wait))
    }

    /// Tracks the worker's pending request separately from any active cast.
    /// When the worker releases a request before forwarding its answer,
    /// keep the spell for the begin or result that follows.
    pub(super) fn pend(&mut self, spell_id: Option<u32>) {
        self.next_requested = match spell_id {
            Some(_) => None,
            None => self.pending.or(self.next_requested),
        };
        self.pending = spell_id;
    }

    pub(super) fn late_begin(&mut self, requested_spell: u32) {
        self.next_requested = Some(requested_spell);
    }

    /// What the notice says of when gems can be cast again. A begin says it
    /// only once its request is known.
    fn observe_gems(&mut self, gems: &[Option<u32>; 8], update: &SpellUpdate, now: Instant) {
        let holding = |slot: u32, spell| {
            u8::try_from(slot)
                .ok()
                .filter(|gem| gems.get(usize::from(*gem)) == Some(&Some(spell)))
        };
        match *update {
            SpellUpdate::Mana {
                spell_id,
                keep_casting: false,
            } => self.gems.cast_over(spell_id, now),
            SpellUpdate::Slot {
                slot,
                spell_id,
                mode: 1,
            } => {
                if let Some(gem) = holding(slot, spell_id) {
                    self.gems.memorized(gem, spell_id, now);
                }
            }
            SpellUpdate::Slot { slot, mode: 2, .. } => {
                if let Ok(gem) = u8::try_from(slot) {
                    self.gems.forgotten(gem);
                }
            }
            SpellUpdate::BarRefresh {
                slot,
                spell_id,
                reduction_ms,
            } => {
                if let Some(gem) = holding(slot, spell_id) {
                    self.gems
                        .refreshed(gem, spell_id, reduction_ms, now, self.bard_refresh);
                }
            }
            _ => (),
        }
    }

    /// Follows the player's own casts. Resource updates alone never claim
    /// that a cast succeeded. A cast ends on a result for its spell or for
    /// the spell asked for.
    pub(super) fn observe(
        &mut self,
        own_id: u16,
        gems: &[Option<u32>; 8],
        update: &SpellUpdate,
        now: Instant,
    ) -> Option<CastNews> {
        self.observe_gems(gems, update, now);
        let casting = |spell_id: u32| {
            self.cast.is_some_and(|(active, _, _)| {
                u32::from(active) == spell_id || self.requested == Some(spell_id)
            })
        };
        match *update {
            SpellUpdate::BarRefresh { slot, spell_id, .. }
                if usize::try_from(slot).ok().and_then(|slot| gems.get(slot))
                    == Some(&Some(spell_id)) =>
            {
                self.melody.refreshed();
                if casting(spell_id) {
                    self.cast = None;
                    self.requested = None;
                }
                if self.next_requested == Some(spell_id) {
                    self.next_requested = None;
                }
                Some(CastNews::Refreshed)
            }
            SpellUpdate::BarRefresh { slot, spell_id, .. } if class_refresh(slot, spell_id) => {
                let active = casting(spell_id);
                // The worker clears its pending marker before forwarding the
                // refresh. An instant cast can answer without a Begin.
                let harm_touch = crate::knights::KnightAbility::HarmTouch;
                if self.next_requested.is_some_and(|requested| {
                    requested == spell_id
                        || (harm_touch.matches_spell(requested)
                            && harm_touch.matches_spell(spell_id))
                }) {
                    self.next_requested = None;
                }
                if active {
                    self.cast = None;
                    self.requested = None;
                    Some(CastNews::Ended)
                } else {
                    None
                }
            }
            SpellUpdate::Began {
                caster_id,
                spell_id,
                duration_ms,
            } if caster_id == own_id => {
                self.interrupted = None;
                // An own begin answers the pending request even if its
                // clear notice has not been applied yet. Keep the request
                // as an alias of the spell the server actually named.
                let requested = self.next_requested.take().or_else(|| self.pending.take());
                if requested.is_some() || self.cast.is_none_or(|(active, ..)| active != spell_id) {
                    self.requested = requested;
                }
                let duration = Duration::from_millis(u64::from(duration_ms));
                self.cast = Some((spell_id, now, duration));
                self.gems
                    .began(u32::from(spell_id), self.requested, duration);
                Some(CastNews::Began)
            }
            SpellUpdate::Interrupted {
                caster_id,
                message_id,
                ..
            } if caster_id == u32::from(own_id) => {
                self.gems.abandoned();
                self.cast = None;
                self.requested = None;
                self.next_requested = None;
                self.interrupted = Some((now, message_id));
                Some(CastNews::Interrupted)
            }
            SpellUpdate::Mana {
                spell_id,
                keep_casting: false,
            } => {
                // An instant result or fizzle may arrive without a Begin.
                if self.next_requested == Some(spell_id) {
                    self.next_requested = None;
                }
                if casting(spell_id) {
                    self.cast = None;
                    self.requested = None;
                    Some(CastNews::Ended)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// Releases the identified local hold and forgets its request alias.
    pub(super) fn release_hold(&mut self, spell_id: u32) -> bool {
        let active = self.cast.map(|(spell, ..)| u32::from(spell));
        let released = self.next_requested == Some(spell_id);
        if released {
            self.next_requested = None;
        }
        if active.or(self.pending) != Some(spell_id) {
            return released;
        }
        self.cast = None;
        self.gems.abandoned();
        self.pending = self.pending.filter(|&pending| pending != spell_id);
        self.requested = None;
        true
    }

    /// Drops what was in flight: the cast, the request and the interruption.
    pub(super) fn drop_actions(&mut self) {
        self.producers.clear();
        self.gems.abandoned();
        self.melody.forget_broken_song();
        self.cast = None;
        self.pending = None;
        self.requested = None;
        self.next_requested = None;
        self.interrupted = None;
        self.active_discipline = Active::Unknown;
    }

    /// Forgets the request in flight and every timer.
    pub(super) fn reset_cooldowns(&mut self) {
        self.producers.clear();
        self.melody.forget_broken_song();
        self.pending = None;
        self.requested = None;
        self.next_requested = None;
        self.gems = Gems::new(self.gems.rule());
        self.knight_ready = None;
        self.discipline_timers = Timers::default();
        self.linked_timers = Timers::default();
        self.active_discipline = Active::Unknown;
    }
}

/// A class cast refresh is a cast result, with no gem or reuse update.
fn class_refresh(slot: u32, spell_id: u32) -> bool {
    use crate::{disciplines, knights};
    use knights::KnightAbility::{HarmTouch, LayOnHands};
    let knight = HarmTouch.matches_spell(spell_id) || LayOnHands.matches_spell(spell_id);
    if slot == u32::from(knights::CAST_SLOT) {
        return knight;
    }
    // EQEmu can translate its internal ability slot to slot 10, the slot
    // every discipline casts from (read R48); the refresh settles only the
    // cast of the spell it names.
    slot == u32::from(disciplines::CAST_SLOT)
}

#[cfg(test)]
mod tests;
