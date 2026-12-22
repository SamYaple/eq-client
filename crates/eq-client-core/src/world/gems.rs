//! When each memorized spell can be cast again, told only by the server's
//! word: the profile at admission, a memorization, or a gem's refresh.
//!
//! What was heard is kept once, whatever the server. How it is read is a
//! [`Rule`], chosen at admission: whose gem it holds, whether a press or a
//! cast locks the others, and what the cast's own length counts for.
use super::SpellCatalog;
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

/// How long the Titanium program holds every gem for its own press, unless
/// the server answers first.
const PRESS_HOLD: Duration = Duration::from_secs(10);

/// What a confirmed memorization adds to the spell's recast.
const MEMORIZED_MS: u64 = 1000;

/// Which rule says when a gem can be cast again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Rule {
    /// The Titanium program's clocks: one per gem, with a hold of its own
    /// from the press on and a recovery every gem shares.
    Program,
    /// P99's early start: one clock per spell, which the cast's own length
    /// counts toward, and neither a hold nor a shared recovery.
    EarlyStart,
    /// One clock per spell and a shared recovery, started by refreshes only.
    #[default]
    Spell,
}

/// Whose clock it is: a gem's under [`Rule::Program`], else a spell's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Gem(u8),
    Spell(u32),
}

/// What started a clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Basis {
    /// The time the profile gave.
    Profile,
    /// A refresh, with what the server took off the recast.
    Refresh(u32),
    /// A confirmed memorization.
    Memorized,
    /// The player's own press, until the server answers it.
    Press,
}

/// One gem's or spell's clock.
#[derive(Clone, Copy, Debug)]
struct Clock {
    spell: u32,
    from: Instant,
    basis: Basis,
    /// The full time, before anything is taken off it. Unknown until the
    /// spell's timing is; once known, a later table can't change it.
    full: Option<Duration>,
    /// When the gem is ready, once that is known.
    ready: Option<Instant>,
    /// A song stopped before the spell's timing was known.
    song_stopped: bool,
}

/// The wait before any gem.
#[derive(Clone, Copy, Debug)]
enum Recovery {
    Until(Instant),
    /// From a refresh of this spell, whose timing is not known yet.
    After {
        spell: u32,
        received: Instant,
    },
}

/// The cast last asked for, as far as gems care.
#[derive(Clone, Copy, Debug)]
struct Attempt {
    /// The gem pressed; none for an item, a discipline or the like.
    gem: Option<u8>,
    requested: u32,
    /// The spell the server began it as, once it did.
    actual: Option<u32>,
    completed: Option<Instant>,
    reduction: u32,
    /// Interrupted or given up: its end is not a cast.
    ended: bool,
}

impl Attempt {
    fn of(gem: Option<u8>, requested: u32) -> Self {
        Self {
            gem,
            requested,
            actual: None,
            completed: None,
            reduction: 0,
            ended: false,
        }
    }

    fn matches(&self, spell: u32) -> bool {
        self.requested == spell || self.actual == Some(spell)
    }
}

/// When the player's memorized spells can be cast again. A spell whose
/// timing is not known stays unknown rather than taking an invented delay.
#[derive(Clone, Debug, Default)]
pub(super) struct Gems {
    rule: Rule,
    clocks: BTreeMap<Key, Clock>,
    recovery: Option<Recovery>,
    attempt: Option<Attempt>,
    /// How long each spell's cast took when the server last began one.
    observed_cast: BTreeMap<u32, Duration>,
}

impl Gems {
    /// Nothing known yet, under `rule`.
    pub(super) fn new(rule: Rule) -> Self {
        Self {
            rule,
            ..Self::default()
        }
    }

    /// Starts from the profile's remaining time for each gem. Under a rule
    /// by spell, one in two gems keeps the longer time.
    pub(super) fn restore(
        rule: Rule,
        gems: &[Option<u32>; 8],
        remaining: Option<[u32; 8]>,
        now: Instant,
    ) -> Self {
        let mut state = Self::new(rule);
        for ((gem, spell), millis) in (0..).zip(gems).zip(remaining.unwrap_or_default()) {
            let Some(spell) = spell.filter(|_| millis != 0) else {
                continue;
            };
            let full = Duration::from_millis(u64::from(millis));
            let key = state.key(gem, spell);
            if state
                .clocks
                .get(&key)
                .is_none_or(|clock| clock.full < Some(full))
            {
                state.start(key, spell, Basis::Profile, now);
                if let Some(clock) = state.clocks.get_mut(&key) {
                    clock.full = Some(full);
                    clock.ready = Some(now + full);
                }
            }
        }
        state
    }

    pub(super) const fn rule(&self) -> Rule {
        self.rule
    }

    const fn key(&self, gem: u8, spell: u32) -> Key {
        match self.rule {
            Rule::Program => Key::Gem(gem),
            Rule::EarlyStart | Rule::Spell => Key::Spell(spell),
        }
    }

    fn start(&mut self, key: Key, spell: u32, basis: Basis, from: Instant) {
        self.clocks.insert(
            key,
            Clock {
                spell,
                from,
                basis,
                full: None,
                ready: None,
                song_stopped: false,
            },
        );
    }

    /// The player's cast went out, from a gem or from anything else.
    pub(super) fn submitted(&mut self, gem: Option<u8>, spell: u32, now: Instant) {
        self.attempt = Some(Attempt::of(gem, spell));
        if let (Rule::Program, Some(gem)) = (self.rule, gem) {
            let key = self.key(gem, spell);
            self.start(key, spell, Basis::Press, now);
            if let Some(clock) = self.clocks.get_mut(&key) {
                clock.full = Some(PRESS_HOLD);
                clock.ready = Some(now + PRESS_HOLD);
            }
            self.recovery = Some(Recovery::Until(now + PRESS_HOLD));
        }
    }

    /// The server began the player's cast, which `requested` asked for.
    pub(super) fn began(&mut self, spell: u32, requested: Option<u32>, duration: Duration) {
        self.observed_cast.insert(spell, duration);
        if let Some(attempt) = &mut self.attempt
            && (requested == Some(attempt.requested) || spell == attempt.requested)
        {
            attempt.actual = Some(spell);
            self.observed_cast.insert(attempt.requested, duration);
        }
    }

    /// The cast was interrupted or its wait given up: an end the server
    /// still tells of releases the press, but starts no clock.
    pub(super) fn abandoned(&mut self) {
        if let Some(attempt) = &mut self.attempt {
            attempt.ended = true;
        }
    }

    /// The server's word that a cast is over, done or not.
    pub(super) fn cast_over(&mut self, spell: u32, now: Instant) {
        match self.rule {
            Rule::Spell => (),
            // Before a begin it may be a fizzle or a refusal, which starts
            // no reuse.
            Rule::EarlyStart => {
                if self.attempt.is_some_and(|attempt| attempt.actual.is_some()) {
                    self.finished(None, spell, now, None);
                }
            }
            Rule::Program => {
                let Some(attempt) = self.attempt.take_if(|attempt| attempt.matches(spell)) else {
                    return;
                };
                if let Some(clock) = attempt
                    .gem
                    .and_then(|gem| self.clocks.get_mut(&Key::Gem(gem)))
                    .filter(|clock| clock.basis == Basis::Press && clock.spell == attempt.requested)
                {
                    clock.ready = Some(now);
                }
                self.recovery = Some(Recovery::Until(now));
            }
        }
    }

    /// The server refreshed a gem, taking `reduction` off its recast. A
    /// Bard's refresh sets the shared recovery to its own time (6.642).
    pub(super) fn refreshed(
        &mut self,
        gem: u8,
        spell: u32,
        reduction: u32,
        received: Instant,
        bard: bool,
    ) {
        if self.rule == Rule::EarlyStart {
            if !self.finished(Some(gem), spell, received, Some(reduction)) {
                self.start(
                    Key::Spell(spell),
                    spell,
                    Basis::Refresh(reduction),
                    received,
                );
            }
            return;
        }
        self.start(
            self.key(gem, spell),
            spell,
            Basis::Refresh(reduction),
            received,
        );
        self.recovery = Some(if bard {
            Recovery::Until(received)
        } else {
            Recovery::After { spell, received }
        });
        self.attempt
            .take_if(|attempt| attempt.gem == Some(gem) && attempt.requested == spell);
    }

    /// Starts the clock of the gem cast that `spell` ended, by a refresh of
    /// `gem` or by the cast's own end, and says whether there was one. Both
    /// can tell of one cast: the later moves neither its start nor its full
    /// time, nor counts its credit twice.
    fn finished(
        &mut self,
        gem: Option<u8>,
        spell: u32,
        now: Instant,
        reduction: Option<u32>,
    ) -> bool {
        let Some(attempt) = self.attempt.as_mut().filter(|attempt| {
            !attempt.ended
                && attempt.gem.is_some()
                && (gem.is_none() || attempt.gem == gem)
                && attempt.matches(spell)
        }) else {
            return false;
        };
        let told_before = attempt.completed.is_some();
        let from = *attempt.completed.get_or_insert(now);
        if let Some(reduction) = reduction {
            attempt.reduction = reduction;
        }
        let (requested, basis) = (attempt.requested, Basis::Refresh(attempt.reduction));
        let key = Key::Spell(requested);
        let full = self
            .clocks
            .get(&key)
            .filter(|clock| told_before && clock.from == from)
            .and_then(|clock| clock.full);
        self.start(key, requested, basis, from);
        if let Some(clock) = self.clocks.get_mut(&key) {
            clock.full = full;
        }
        true
    }

    /// The server confirmed a memorization.
    pub(super) fn memorized(&mut self, gem: u8, spell: u32, received: Instant) {
        if self.rule != Rule::Spell {
            self.start(self.key(gem, spell), spell, Basis::Memorized, received);
        }
    }

    /// The server emptied a gem, whose own clock goes with it.
    pub(super) fn forgotten(&mut self, gem: u8) {
        self.clocks.remove(&Key::Gem(gem));
    }

    /// A Bard's song stopped (0x40f06d, read R49-21 c, 6.542): the program
    /// ends the shared recovery and the clocks of spells with no recast.
    pub(super) fn song_stopped(&mut self, spells: &dyn SpellCatalog) {
        if self.rule == Rule::EarlyStart {
            return;
        }
        self.recovery = None;
        for clock in self.clocks.values_mut() {
            clock.song_stopped = true;
        }
        self.judge_stopped(spells);
    }

    /// Ends the clocks a song stop ends, once their spells' timing is known.
    fn judge_stopped(&mut self, spells: &dyn SpellCatalog) {
        self.clocks.retain(|_, clock| {
            if clock.song_stopped
                && let Some(timing) = spells.timing(clock.spell)
            {
                clock.song_stopped = false;
                return timing.recast_ms != 0;
            }
            true
        });
    }

    /// Works out the ends of the clocks whose spells' timing is known.
    pub(super) fn resolve(&mut self, spells: &dyn SpellCatalog) {
        self.judge_stopped(spells);
        for clock in self.clocks.values_mut() {
            let Clock { spell, basis, .. } = *clock;
            clock.full = clock.full.or_else(|| {
                let recast = u64::from(spells.timing(spell)?.recast_ms);
                Some(Duration::from_millis(match basis {
                    Basis::Memorized => recast + MEMORIZED_MS,
                    Basis::Profile | Basis::Refresh(_) | Basis::Press => recast,
                }))
            });
            let reduction = match basis {
                Basis::Refresh(reduction) => Duration::from_millis(u64::from(reduction)),
                Basis::Profile | Basis::Memorized | Basis::Press => Duration::ZERO,
            };
            let credit = match (self.rule, basis) {
                // The packet does not say what its reduction stands for, so
                // it and the cast's length count once between them.
                (Rule::EarlyStart, Basis::Profile | Basis::Refresh(_)) => self
                    .observed_cast
                    .get(&spell)
                    .copied()
                    .or_else(|| spells.cast_duration(spell))
                    .unwrap_or_default()
                    .max(reduction),
                _ => reduction,
            };
            // A press that the server answered is ready since then.
            if basis != Basis::Press {
                clock.ready = clock
                    .full
                    .map(|full| clock.from + full.saturating_sub(credit));
            }
        }
        if let Some(Recovery::After { spell, received }) = self.recovery
            && let Some(timing) = spells.timing(spell)
        {
            self.recovery = Some(Recovery::Until(
                received + Duration::from_millis(u64::from(timing.recovery_ms)),
            ));
        }
    }

    /// How long until this spell can be cast from this gem, or nothing while
    /// that is not known; by spell, a time that is not known holds nothing.
    /// The program's own end is strict for a click and its shared recovery
    /// always, while its painted gem accepts equality.
    pub(super) fn wait(&self, gem: u8, spell: u32, now: Instant, click: bool) -> Option<Duration> {
        let program = self.rule == Rule::Program;
        let unknown = (self.rule == Rule::Spell).then_some(Duration::ZERO);
        let own = match self.clocks.get(&self.key(gem, spell)) {
            Some(running) if running.spell == spell => match running.ready {
                Some(end) => Some(until(end, now, program && click)),
                None => unknown,
            },
            _ => Some(Duration::ZERO),
        }?;
        let shared = match self.recovery {
            Some(Recovery::Until(end)) => Some(until(end, now, program)),
            Some(Recovery::After { .. }) => unknown,
            None => Some(Duration::ZERO),
        }?;
        Some(own.max(shared))
    }
}

fn until(end: Instant, now: Instant, strict: bool) -> Duration {
    if strict && now == end {
        Duration::from_nanos(1)
    } else {
        end.saturating_duration_since(now)
    }
}

#[cfg(test)]
mod tests;
