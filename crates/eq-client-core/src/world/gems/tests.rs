//! When gems can be cast again, under each rule.
use super::*;
use crate::world::{NoSpells, SpellTiming};

fn remaining(gems: &Gems, spell: u32, now: Instant) -> Duration {
    gems.wait(0, spell, now, true).unwrap()
}

struct Catalog;
impl SpellCatalog for Catalog {
    fn timing(&self, spell: u32) -> Option<SpellTiming> {
        (spell == 42 || spell == 43).then_some(SpellTiming {
            recovery_ms: 1500,
            recast_ms: 6000,
        })
    }
    fn instant_effect(&self, _: u32) -> bool {
        false
    }
    fn feigns(&self, _: u32) -> bool {
        false
    }
}

#[test]
fn profile_clocks_stay_per_slot_even_when_two_gems_hold_the_same_spell() {
    let now = Instant::now();
    let clocks = Gems::restore(
        Rule::Program,
        &[Some(42), Some(42), None, None, None, None, None, None],
        Some([2000, 6000, 0, 0, 0, 0, 0, 0]),
        now,
    );
    assert_eq!(clocks.wait(0, 42, now, true), Some(Duration::from_secs(2)));
    assert_eq!(clocks.wait(1, 42, now, true), Some(Duration::from_secs(6)));
}

#[test]
fn a_song_stop_with_late_spell_data_never_resets_a_later_submission() {
    struct Song;
    impl SpellCatalog for Song {
        fn timing(&self, _: u32) -> Option<SpellTiming> {
            Some(SpellTiming {
                recovery_ms: 0,
                recast_ms: 0,
            })
        }
        fn instant_effect(&self, _: u32) -> bool {
            false
        }
        fn feigns(&self, _: u32) -> bool {
            false
        }
    }
    let now = Instant::now();
    let mut clocks = Gems::new(Rule::Program);
    clocks.memorized(0, 42, now);
    clocks.memorized(1, 43, now);
    clocks.song_stopped(&NoSpells);
    clocks.submitted(Some(1), 43, now);
    clocks.resolve(&Song);
    assert!(!clocks.clocks.contains_key(&Key::Gem(0)));
    assert_eq!(clocks.wait(1, 43, now, true), Some(Duration::from_secs(10)));
}

#[test]
fn memorize_confirmation_locks_only_its_gem_for_full_recast_plus_one_second() {
    let now = Instant::now();
    let mut clocks = Gems::new(Rule::Program);
    clocks.memorized(1, 42, now);
    assert_eq!(clocks.wait(1, 42, now, true), None);
    clocks.resolve(&Catalog);
    assert_eq!(clocks.wait(1, 42, now, true), Some(Duration::from_secs(7)));
    assert_eq!(clocks.wait(0, 42, now, true), Some(Duration::ZERO));
    let boundary = now + Duration::from_secs(7);
    assert_eq!(clocks.wait(1, 42, boundary, false), Some(Duration::ZERO));
    assert!(clocks.wait(1, 42, boundary, true).unwrap() > Duration::ZERO);
    assert_eq!(
        clocks.wait(1, 42, boundary + Duration::from_millis(1), true),
        Some(Duration::ZERO)
    );
}

#[test]
fn refresh_uses_full_recast_reduction_and_separate_global_recovery() {
    let now = Instant::now();
    let mut clocks = Gems::new(Rule::Program);
    clocks.submitted(Some(0), 42, now);
    clocks.cast_over(42, now);
    assert!(clocks.wait(0, 42, now, true).unwrap() > Duration::ZERO);
    assert_eq!(
        clocks.wait(0, 42, now + Duration::from_nanos(1), true),
        Some(Duration::ZERO)
    );
    let received = now + Duration::from_secs(3);
    clocks.refreshed(0, 42, 2000, received, false);
    clocks.resolve(&Catalog);
    assert_eq!(
        clocks.wait(0, 42, received, true),
        Some(Duration::from_secs(4))
    );
    assert_eq!(
        clocks.wait(1, 43, received, true),
        Some(Duration::from_millis(1500))
    );
    clocks.refreshed(0, 42, u32::MAX, received, true);
    clocks.resolve(&Catalog);
    assert!(clocks.wait(1, 43, received, true).unwrap() > Duration::ZERO);
    assert_eq!(
        clocks.wait(1, 43, received + Duration::from_nanos(1), true),
        Some(Duration::ZERO)
    );
    assert!(clocks.wait(0, 42, received, true).unwrap() > Duration::ZERO);
    assert_eq!(
        clocks.wait(0, 42, received + Duration::from_millis(1), true),
        Some(Duration::ZERO)
    );
}

#[test]
fn provisional_context_does_not_let_an_old_result_clear_a_new_cast_or_refresh() {
    let now = Instant::now();
    let mut clocks = Gems::new(Rule::Program);
    clocks.submitted(Some(0), 42, now);
    assert_eq!(clocks.wait(1, 43, now, true), Some(Duration::from_secs(10)));
    clocks.submitted(Some(1), 43, now);
    clocks.cast_over(42, now);
    assert_eq!(clocks.wait(1, 43, now, true), Some(Duration::from_secs(10)));
    clocks.began(44, Some(43), Duration::ZERO);
    clocks.cast_over(44, now);
    assert_eq!(
        clocks.wait(1, 43, now + Duration::from_nanos(1), true),
        Some(Duration::ZERO)
    );
    clocks.refreshed(1, 43, 0, now, false);
    clocks.resolve(&Catalog);
    clocks.cast_over(43, now);
    assert_eq!(clocks.wait(1, 43, now, true), Some(Duration::from_secs(6)));
}

#[test]
fn delayed_catalog_is_unknown_and_uses_receive_time_without_resurrecting_replaced_slots() {
    let now = Instant::now();
    let mut clocks = Gems::new(Rule::Program);
    clocks.memorized(0, 42, now);
    clocks.resolve(&NoSpells);
    assert_eq!(clocks.wait(0, 42, now, true), None);
    clocks.resolve(&Catalog);
    assert_eq!(
        clocks.wait(0, 42, now + Duration::from_secs(2), true),
        Some(Duration::from_secs(5))
    );
    clocks.memorized(0, 42, now);
    clocks.forgotten(0);
    clocks.resolve(&Catalog);
    assert_eq!(clocks.wait(0, 43, now, true), Some(Duration::ZERO));
}

struct OneSpell;

impl SpellCatalog for OneSpell {
    fn timing(&self, spell: u32) -> Option<SpellTiming> {
        (spell == 42).then_some(SpellTiming {
            recovery_ms: 1500,
            recast_ms: 6000,
        })
    }

    fn instant_effect(&self, _spell: u32) -> bool {
        false
    }

    fn feigns(&self, _spell: u32) -> bool {
        false
    }
}

#[test]
fn admission_replaces_old_timers_and_restores_only_populated_gems() {
    let start = Instant::now();
    let mut timers = Gems::new(Rule::Spell);
    timers.refreshed(0, 99, 0, start, false);
    let gems = [Some(42), None, Some(42), Some(73), None, None, None, None];
    timers = Gems::restore(
        Rule::Spell,
        &gems,
        Some([1200, 9000, 3000, 0, 0, 0, 0, 0]),
        start,
    );
    assert_eq!(remaining(&timers, 42, start), Duration::from_secs(3));
    assert_eq!(remaining(&timers, 73, start), Duration::ZERO);
    assert_eq!(remaining(&timers, 99, start), Duration::ZERO);
    assert_eq!(
        remaining(&timers, 42, start + Duration::from_secs(2)),
        Duration::from_secs(1)
    );
    timers = Gems::restore(Rule::Spell, &gems, None, start);
    assert_eq!(remaining(&timers, 42, start), Duration::ZERO);
}

#[test]
fn server_refresh_applies_reduction_and_shared_recovery_without_guessing_missing_data() {
    let start = Instant::now();
    let mut timers = Gems::new(Rule::Spell);
    timers.refreshed(0, 42, 2000, start, false);
    timers.resolve(&OneSpell);
    assert_eq!(remaining(&timers, 42, start), Duration::from_secs(4));
    assert_eq!(remaining(&timers, 99, start), Duration::from_millis(1500));
    assert_eq!(
        remaining(&timers, 42, start + Duration::from_secs(4)),
        Duration::ZERO
    );
    timers.refreshed(0, 42, u32::MAX, start, false);
    timers.resolve(&OneSpell);
    assert_eq!(remaining(&timers, 42, start), Duration::from_millis(1500));
    let mut unknown = Gems::new(Rule::Spell);
    unknown.refreshed(0, 99, 0, start, false);
    unknown.resolve(&NoSpells);
    assert_eq!(remaining(&unknown, 99, start), Duration::ZERO);
    // Once the spell's data comes, the clock counts from the refresh.
    let mut late = Gems::new(Rule::Spell);
    late.refreshed(0, 42, 0, start, false);
    late.resolve(&NoSpells);
    late.resolve(&OneSpell);
    let second = start + Duration::from_secs(1);
    assert_eq!(remaining(&late, 42, second), Duration::from_secs(5));
}

/// Song 73 has no recast, spell 42 has one; both have a recovery.
struct Songs;

impl SpellCatalog for Songs {
    fn timing(&self, spell: u32) -> Option<SpellTiming> {
        match spell {
            73 => Some(SpellTiming {
                recovery_ms: 1500,
                recast_ms: 0,
            }),
            42 => OneSpell.timing(42),
            _ => None,
        }
    }

    fn instant_effect(&self, _spell: u32) -> bool {
        false
    }

    fn feigns(&self, _spell: u32) -> bool {
        false
    }
}

#[test]
fn a_song_stop_resets_only_the_timers_of_spells_with_no_recast() {
    let start = Instant::now();
    let gems = [Some(73), Some(42), Some(99), None, None, None, None, None];
    // The profile's timers at admission.
    let mut timers = Gems::restore(
        Rule::Spell,
        &gems,
        Some([4000, 9000, 9000, 0, 0, 0, 0, 0]),
        start,
    );
    assert_eq!(remaining(&timers, 73, start), Duration::from_secs(4));
    timers.song_stopped(&Songs);
    timers.resolve(&Songs);
    // No recast: ready at once, as the program's stop leaves it.
    assert_eq!(remaining(&timers, 73, start), Duration::ZERO);
    // A recast keeps its end; unknown timing is kept, not guessed.
    assert_eq!(remaining(&timers, 42, start), Duration::from_secs(9));
    assert_eq!(remaining(&timers, 99, start), Duration::from_secs(9));
}

#[test]
fn a_song_stop_applies_in_order_with_the_refreshes_around_it() {
    let start = Instant::now();
    // A refresh before the stop, both waiting for the timing: the stop
    // clears what the refresh started.
    let mut timers = Gems::new(Rule::Spell);
    timers.refreshed(0, 73, 0, start, false);
    timers.song_stopped(&Songs);
    timers.resolve(&Songs);
    assert_eq!(remaining(&timers, 73, start), Duration::ZERO);
    // A refresh after the stop starts its recovery again.
    timers.song_stopped(&Songs);
    timers.refreshed(0, 73, 0, start, false);
    timers.resolve(&Songs);
    assert_eq!(remaining(&timers, 73, start), Duration::from_millis(1500));
    // A stop with unknown timing still clears the shared recovery.
    timers.song_stopped(&NoSpells);
    timers.resolve(&NoSpells);
    assert_eq!(remaining(&timers, 73, start), Duration::ZERO);
}

#[test]
fn a_bards_refresh_starts_its_spells_timer_but_no_recovery() {
    let start = Instant::now();
    let mut timers = Gems::new(Rule::Spell);
    // Anyone else's refresh starts the recovery; a Bard's, under the
    // Titanium program's rule, sets it to the refresh's time.
    timers.refreshed(0, 73, 0, start, false);
    timers.resolve(&Songs);
    assert_eq!(remaining(&timers, 99, start), Duration::from_millis(1500));
    timers.refreshed(0, 73, 0, start, true);
    timers.resolve(&Songs);
    assert_eq!(remaining(&timers, 99, start), Duration::ZERO);
    assert_eq!(remaining(&timers, 73, start), Duration::ZERO);
    // The spell's own recast still runs.
    timers.refreshed(0, 42, 2000, start, true);
    timers.resolve(&Songs);
    assert_eq!(remaining(&timers, 42, start), Duration::from_secs(4));
    assert_eq!(remaining(&timers, 73, start), Duration::ZERO);
}
