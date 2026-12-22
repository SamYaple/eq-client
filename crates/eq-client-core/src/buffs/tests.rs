use super::*;
use crate::stamp::Stamp;

mod server_order;

#[test]
fn cancellation_revision_tracks_received_slots_and_preserves_late_fade_replacements() {
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::from([(3, buff(42))]), 25, now());
    assert_eq!(state.revision(), 1);
    let request = Stamp {
        session_id: 5,
        created: now(),
    }
    .on(cancel::Request {
        revision: state.revision(),
        slot: 3,
        spell_id: 42,
        beneficial: Some(true),
        cancellable: Some(true),
        placement: cancel::Placement::Received,
    });
    assert!(
        request
            .command
            .check(state.revision(), state.slots())
            .is_ok()
    );
    state.cancellation_news(
        request
            .command
            .update(request.stamp.session_id, cancel::Progress::Submitted),
    );
    assert_eq!(state.slots().unwrap()[&3].spell_id, 42);
    state.apply(update(3, 43, true), now());
    assert_eq!(state.revision(), 2);
    assert!(
        request
            .command
            .check(state.revision(), state.slots())
            .is_err()
    );
    state.apply(update(3, 42, false), now());
    assert_eq!(state.slots().unwrap()[&3].spell_id, 43);
    state.apply(update(3, u32::MAX, false), now());
    assert_eq!(state.slots().unwrap()[&3].spell_id, 43);
    state.observe_effect(effect(43), &Landing::default(), now());
    assert!(state.slots().unwrap().is_empty());
    assert_eq!(
        state.revision(),
        4,
        "Unslotted landings do not invent slot revisions"
    );
    state.clear();
    assert_eq!(state.revision(), 0);
    assert!(state.cancellation().is_none());
}

#[test]
fn the_long_window_shows_the_tables_slots_and_the_short_one_those_after() {
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::from([(3, buff(42)), (25, buff(43))]), 25, now());
    let spell =
        |state: &BuffTracker, window, button| state.in_window(window, button).map(Shown::spell_id);
    assert_eq!(spell(&state, EffectWindow::Long, 3), Some(42));
    assert_eq!(spell(&state, EffectWindow::Short, 0), Some(43));
    // A long window's button past the table shows nothing.
    assert_eq!(spell(&state, EffectWindow::Long, 25), None);
    assert!(state.has_short());
    state.apply(update(25, 43, false), now());
    assert!(!state.has_short());
    // Effects without a slot take the empty buttons, as they landed.
    state.observe_effect(effect(51), &Landing::default(), now());
    state.observe_effect(effect(50), &Landing::default(), now());
    assert_eq!(spell(&state, EffectWindow::Long, 0), Some(51));
    assert_eq!(spell(&state, EffectWindow::Long, 1), Some(50));
    assert_eq!(spell(&state, EffectWindow::Long, 2), None);
    assert_eq!(spell(&state, EffectWindow::Long, 3), Some(42));
    // A fade frees the button for the next.
    state.apply(update(9, 51, false), now());
    assert_eq!(spell(&state, EffectWindow::Long, 0), Some(50));
}

fn now() -> Instant {
    Instant::now()
}

#[test]
fn invisibility_drops_in_the_programs_order_with_each_state_change_first() {
    use crate::InvisibilityStep::{Fade, State};
    // Slot 0 a versus-undead buff, slot 2 an invisibility buff, slot 4
    // effect 94 alone, slot 6 an unrelated buff, slot 8 a spell the
    // installed data lacks.
    let slots = BTreeMap::from([
        (0, buff(28)),
        (2, buff(12)),
        (4, buff(94)),
        (6, buff(5)),
        (8, buff(999)),
    ]);
    let effects = |spell| (spell != 999).then(|| vec![spell, 254]);
    assert_eq!(
        invisibility_drop(&slots, &[94, 12, 28, 29], effects),
        [
            Fade {
                slot: 4,
                spell_id: 94
            },
            // Invisible until the 12 goes; then versus undead.
            State(3),
            Fade {
                slot: 2,
                spell_id: 12
            },
            State(0),
            Fade {
                slot: 0,
                spell_id: 28
            },
        ]
    );
    // Nothing to drop, nothing sent.
    assert_eq!(
        invisibility_drop(&BTreeMap::from([(6, buff(5))]), &[94, 12, 28, 29], effects),
        []
    );
}

fn buff(spell_id: u32) -> Buff {
    Buff {
        spell_id,
        caster_level: 1,
        effect_type: 2,
        bard_modifier: 10,
        duration_ticks: 10,
        counters: 0,
        caster_id: 7,
    }
}

fn effect(spell_id: u16) -> SpellEffect {
    SpellEffect {
        spell_id,
        caster_level: 1,
        effect_flag: 4,
        instrument_modifier: 10,
        target_id: 7,
        caster_id: 7,
        spell_level: 1,
        push: None,
    }
}

fn update(slot: u32, spell_id: u32, present: bool) -> BuffUpdate {
    BuffUpdate {
        applies: eq_network_game::buffs::Applies::Received,
        record_type: 0,
        entity_id: 7,
        slot,
        spell_id,
        buff: present.then(|| buff(spell_id)),
    }
}

#[test]
fn replacement_fade_then_action_then_slot_has_one_active_buff() {
    let mut state = BuffTracker::empty_snapshot();
    state.apply(update(3, 42, true), now());
    state.apply(update(3, 42, false), now());
    // EQEmu follows its identified fade with an empty-slot fade.
    state.apply(update(3, u32::MAX, false), now());
    state.observe_effect(effect(43), &Landing::default(), now());
    assert!(state.slots().unwrap().is_empty());
    assert_eq!(state.effects().len(), 1);
    state.apply(update(3, 43, true), now());
    assert!(state.effects().is_empty());
    assert_eq!(state.slots().unwrap(), &BTreeMap::from([(3, buff(43))]));
}

#[test]
fn unslotted_fades_and_refreshes_do_not_leave_duplicate_icons() {
    let mut state = BuffTracker::empty_snapshot();
    state.apply(update(3, 42, true), now());
    state.observe_effect(effect(42), &Landing::default(), now());
    state.observe_effect(effect(42), &Landing::default(), now());
    assert!(state.slots().unwrap().is_empty());
    assert_eq!(state.effects().len(), 1);
    state.apply(update(3, 42, false), now());
    state.apply(update(3, 42, false), now());
    assert!(state.effects().is_empty());
}

#[test]
fn a_fade_naming_no_slot_the_table_holds_removes_the_buff_of_its_spell() {
    // TAKP's admission table, and its fade of spell 42, which names no
    // slot.
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::from([(2, buff(42)), (5, buff(43))]), 15, now());
    state.apply(update(u32::MAX, 42, false), now());
    assert_eq!(state.slots().unwrap(), &BTreeMap::from([(5, buff(43))]));
    assert_eq!(state.time_left(2, now()), None);
    // A fade of a slot the table holds still removes that slot alone.
    state.replace_snapshot(BTreeMap::from([(2, buff(42)), (5, buff(42))]), 15, now());
    state.apply(update(5, 42, false), now());
    assert_eq!(state.slots().unwrap(), &BTreeMap::from([(2, buff(42))]));
    // An empty-slot fade names no spell anything holds.
    state.apply(update(5, u32::MAX, false), now());
    assert_eq!(state.slots().unwrap(), &BTreeMap::from([(2, buff(42))]));
}

#[test]
fn observed_p99_self_recast_leaves_one_unslotted_effect() {
    let mut state = BuffTracker::empty_snapshot();
    let mut begin = effect(42);
    begin.effect_flag = 0;
    // First cast: begin action, then landed action; no slot update followed.
    state.observe_effect(begin.clone(), &Landing::default(), now());
    state.observe_effect(effect(42), &Landing::default(), now());
    // Recast: begin action, identified fade of slot 0, empty-slot fade, landed action.
    state.observe_effect(begin, &Landing::default(), now());
    state.apply(update(0, 42, false), now());
    assert!(state.effects().is_empty());
    state.apply(update(0, u32::MAX, false), now());
    state.observe_effect(effect(42), &Landing::default(), now());
    assert!(state.slots().unwrap().is_empty());
    assert_eq!(state.effects().keys().copied().collect::<Vec<_>>(), [42]);
}

#[test]
fn a_buff_counts_down_from_when_it_was_given_or_landed() {
    let start = Instant::now();
    let later = |seconds| start + Duration::from_secs(seconds);
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::from([(3, buff(42))]), 25, start);
    // Ten ticks given at the start leave a minute, then less.
    assert_eq!(state.time_left(3, start), Some(TimeLeft::About(TICK * 10)));
    assert_eq!(
        state.time_left(3, later(45)),
        Some(TimeLeft::About(Duration::from_secs(15)))
    );
    assert_eq!(
        state.time_left(3, later(90)),
        Some(TimeLeft::About(Duration::ZERO))
    );
    // The server giving the slot again starts it over.
    state.apply(update(3, 42, true), later(30));
    assert_eq!(
        state.time_left(3, later(30)),
        Some(TimeLeft::About(TICK * 10))
    );
    // A negative count has no end.
    let mut lasting = buff(43);
    lasting.duration_ticks = -1;
    state.apply(
        BuffUpdate {
            buff: Some(lasting),
            ..update(4, 43, true)
        },
        later(30),
    );
    assert_eq!(state.time_left(4, later(9000)), Some(TimeLeft::Lasting));
    state.apply(update(4, 43, false), later(31));
    assert_eq!(state.time_left(4, later(31)), None);
    // An effect without a slot keeps when it last landed.
    state.observe_effect(effect(50), &Landing::default(), later(10));
    state.observe_effect(effect(50), &Landing::default(), later(20));
    assert_eq!(state.landed(50), Some(later(20)));
    state.apply(update(9, 50, false), later(21));
    assert_eq!(state.landed(50), None);
    // A refresh of a slotted spell drops the slot's count with it.
    state.observe_effect(effect(42), &Landing::default(), later(40));
    assert_eq!(state.time_left(3, later(40)), None);
    assert_eq!(state.landed(42), Some(later(40)));
}

#[test]
fn received_duration_reads_keep_raw_ticks_and_only_received_news_renews_age() {
    let start = Instant::now();
    let later = |seconds| start + Duration::from_secs(seconds);
    let mut state = BuffTracker::default();
    let records = BTreeMap::from([(3, buff(42))]);
    state.replace_snapshot(records.clone(), 25, start);
    let first = state.received_duration(3, later(10)).unwrap();
    assert_eq!(first.duration_ticks, 10);
    assert_eq!(first.observation_age, Duration::from_secs(10));
    assert_eq!(first.estimated_remaining, Some(Duration::from_secs(50)));
    let second = state.received_duration(3, later(20)).unwrap();
    assert_eq!(second.duration_ticks, first.duration_ticks);
    assert_eq!(second.observation_age, Duration::from_secs(20));
    assert_eq!(second.estimated_remaining, Some(Duration::from_secs(40)));

    // A new received snapshot is new evidence even when its bytes agree.
    state.replace_snapshot(records, 25, later(25));
    assert_eq!(
        state
            .received_duration(3, later(30))
            .unwrap()
            .observation_age,
        Duration::from_secs(5)
    );
    // A full real-slot correction moves the record and renews its age.
    // An unrelated spell does not renew the old slot's duration.
    for (at, spell, record_type, applies) in [
        (31, 43, 2, Applies::BySpell),
        (32, 42, 4, Applies::BySpell),
        (35, 42, 2, Applies::BySpell),
        (40, 42, 2, Applies::BySlot),
        (45, 42, 2, Applies::Received),
    ] {
        let mut record = buff(spell);
        record.effect_type = record_type;
        state.apply(
            BuffUpdate {
                slot: if applies == Applies::BySpell { 9 } else { 3 },
                applies,
                record_type,
                buff: Some(record),
                ..update(3, spell, true)
            },
            later(at),
        );
        let expected_age = if at == 31 { at - 25 } else { 0 };
        let slot = if matches!(at, 32 | 35) { 9 } else { 3 };
        assert_eq!(
            state
                .received_duration(slot, later(at))
                .unwrap()
                .observation_age,
            Duration::from_secs(expected_age)
        );
    }
    state.apply(update(3, 42, false), later(46));
    assert_eq!(state.received_duration(3, later(46)), None);
    state.clear();
    assert_eq!(state.received_duration(3, later(47)), None);
}

#[test]
fn received_duration_needs_explicit_records_and_preserves_special_ticks() {
    let start = Instant::now();
    let mut state = BuffTracker::default();
    let mut special = buff(43);
    special.duration_ticks = -1;
    state.replace_snapshot(BTreeMap::from([(3, buff(42)), (4, special)]), 25, start);
    let received = state.received_duration(4, start).unwrap();
    assert_eq!(received.duration_ticks, -1);
    assert_eq!(received.estimated_remaining, None);
    // A landing invalidates the received assignment and its duration.
    state.observe_effect(effect(42), &lands(NORMAL), start);
    assert_eq!(state.slot_of(42), Some(3));
    assert_eq!(state.received_duration(3, start), None);
    // The full record now establishes a received slot, unlike the landing.
    state.apply(titanium(Applies::BySpell, 3, 42, Some(buff(42))), start);
    assert_eq!(
        state.received_duration(3, start).unwrap().duration_ticks,
        10
    );
}

#[test]
fn new_admission_discards_old_effects_and_preserves_snapshot_holes() {
    let mut state = BuffTracker::empty_snapshot();
    state.observe_effect(effect(42), &Landing::default(), now());
    state.clear();
    assert!(state.slots().is_none());
    assert!(state.effects().is_empty());
    state.replace_snapshot(BTreeMap::from([(6, buff(43))]), 25, now());
    assert_eq!(
        state.slots().unwrap().keys().copied().collect::<Vec<_>>(),
        [6]
    );
    let mut non_buff = effect(44);
    non_buff.effect_flag = 0;
    state.observe_effect(non_buff, &Landing::default(), now());
    assert!(state.effects().is_empty());
}

const NORMAL: Option<Band> = Some(Band {
    beneficial: false,
    short: false,
    last: false,
});

/// A spell's facts with these effects at the front, the rest blank.
fn facts(id: u32, band: Option<Band>, front: &[placement::Effect]) -> placement::Spell {
    let mut effects = [placement::Effect::default(); 12];
    effects[..front.len()].copy_from_slice(front);
    placement::Spell {
        id,
        band,
        bard: Some(false),
        effects: Some(effects),
        level: None,
    }
}

/// The spell ids these tests hold.
const HELD: std::ops::Range<u32> = 1..1000;

/// A landing in `band` with nothing for step 4 to compare, among held
/// normal spells with nothing to compare either.
fn lands(band: Option<Band>) -> Landing {
    Landing {
        spell: facts(0, band, &[]),
        held: HELD.map(|id| (id, facts(id, NORMAL, &[]))).collect(),
        finder: crate::GameDialect::Titanium.buff_placement(),
        ..Landing::default()
    }
}

/// A normal landing that conflicts with every held spell at effect 1,
/// with a value that can't be worked out (formula 123 is random).
fn conflicting() -> Landing {
    let held = placement::Effect {
        id: 1,
        base: 5,
        ..placement::Effect::default()
    };
    let random = placement::Effect {
        formula: 123,
        max: 20,
        ..held
    };
    Landing {
        spell: facts(0, NORMAL, &[random]),
        held: HELD.map(|id| (id, facts(id, NORMAL, &[held]))).collect(),
        ..lands(NORMAL)
    }
}

/// A normal landing worth `new` at effect 1 over held spells worth
/// `held` there (formula 100 adds nothing to the base).
fn stronger(new: i32, held: i32) -> Landing {
    let at = |base| placement::Effect {
        id: 1,
        base,
        ..placement::Effect::default()
    };
    Landing {
        spell: facts(0, NORMAL, &[at(new)]),
        held: HELD
            .map(|id| (id, facts(id, NORMAL, &[at(held)])))
            .collect(),
        ..lands(NORMAL)
    }
}

/// A Titanium update as its action word says the program applies it.
fn titanium(applies: Applies, slot: u32, spell_id: u32, record: Option<Buff>) -> BuffUpdate {
    BuffUpdate {
        applies,
        record_type: record.as_ref().map_or(2, |buff| buff.effect_type),
        entity_id: 7,
        slot,
        spell_id,
        buff: record,
    }
}

fn spells(state: &BuffTracker) -> Vec<u32> {
    let mut spells: Vec<u32> = state.spells().collect();
    spells.sort_unstable();
    spells
}

#[test]
fn modelled_slots_keep_their_place_when_an_earlier_buff_fades() {
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::new(), 25, now());
    state.observe_effect(effect(50), &lands(NORMAL), now());
    state.observe_effect(effect(51), &lands(NORMAL), now());
    assert_eq!(state.modelled(), &BTreeMap::from([(0, 50), (1, 51)]));
    // The server's fade pair for slot 0.
    assert!(!state.apply(update(0, 50, false), now()));
    assert!(!state.apply(update(0, u32::MAX, false), now()));
    assert_eq!(state.in_window(EffectWindow::Long, 0), None);
    assert!(matches!(
        state.in_window(EffectWindow::Long, 1),
        Some(Shown::Modelled(1, effect)) if effect.spell_id == 51
    ));
    // The next landing takes the lowest empty slot.
    state.observe_effect(effect(52), &lands(NORMAL), now());
    assert_eq!(state.slot_of(52), Some(0));
    assert_eq!(state.slot_mismatches(), 0);
}

#[test]
fn placement_treats_received_slots_as_held_and_a_refresh_keeps_its_slot() {
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::from([(0, buff(43)), (2, buff(45))]), 25, now());
    state.observe_effect(effect(44), &lands(NORMAL), now());
    assert_eq!(state.slot_of(44), Some(1));
    // A refresh of the received 43 takes over its slot.
    state.observe_effect(effect(43), &lands(NORMAL), now());
    assert_eq!(state.slot_of(43), Some(0));
    assert_eq!(
        state.slots().unwrap().keys().copied().collect::<Vec<_>>(),
        [2]
    );
    assert_eq!(spells(&state), [43, 44, 45]);
    state.observe_effect(effect(46), &lands(NORMAL), now());
    assert_eq!(state.slot_of(46), Some(3));
    // A received record for a modelled spell's own slot takes it over.
    assert!(!state.apply(update(3, 46, true), now()));
    assert_eq!(state.slot_of(46), None);
    assert_eq!(state.slots().unwrap()[&3].spell_id, 46);
}

#[test]
fn songs_are_modelled_into_the_short_window_and_unknown_bands_stay_unplaced() {
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::new(), 25, now());
    let song = Some(Band {
        beneficial: true,
        short: true,
        last: false,
    });
    assert!(!state.has_short());
    state.observe_effect(effect(700), &lands(song), now());
    assert_eq!(state.slot_of(700), Some(25));
    // A modelled song opens the short window.
    assert!(state.has_short());
    assert!(matches!(
        state.in_window(EffectWindow::Short, 0),
        Some(Shown::Modelled(25, effect)) if effect.spell_id == 700
    ));
    state.observe_effect(effect(50), &lands(None), now());
    assert_eq!(
        state.unplaced_reason(50),
        Some(NoSlot::Unplaceable(placement::Unplaced::SpellFieldsUnknown))
    );
    assert!(matches!(
        state.in_window(EffectWindow::Long, 0),
        Some(Shown::Unplaced(effect)) if effect.spell_id == 50
    ));
}

#[test]
fn unplaced_effects_fill_only_free_buttons_in_their_own_window() {
    use EffectWindow::{Long, Short};

    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::from([(0, buff(10)), (25, buff(11))]), 25, now());
    let short = lands(Some(Band {
        beneficial: true,
        short: true,
        last: false,
    }));
    state.observe_effect(effect(12), &short, now());
    assert_eq!(state.slot_of(12), Some(26));

    // Unknown occupancy keeps the later effects unslotted in both bands.
    state.observe_effect(effect(13), &lands(None), now());
    for spell in [14, 15, 14] {
        state.observe_effect(effect(spell), &short, now());
        assert_eq!(state.unplaced_reason(spell), Some(NoSlot::OccupancyUnknown));
    }
    assert_eq!(state.revision(), 1);
    assert_eq!(state.unslotted().count(), 3);
    assert!(matches!(state.in_window(Long, 0), Some(Shown::Slot(0, _))));
    assert!(matches!(
        state.in_window(Short, 0),
        Some(Shown::Slot(25, _))
    ));
    assert!(matches!(
        state.in_window(Short, 1),
        Some(Shown::Modelled(26, _))
    ));
    for (window, button, id) in [(Long, 1, 13), (Short, 2, 14), (Short, 3, 15)] {
        assert!(matches!(state.in_window(window, button),
            Some(Shown::Unplaced(effect)) if effect.spell_id == id));
        assert_eq!(state.slot_of(id), None);
        assert!(state.modelled_record(id).is_none());
    }
    assert_eq!(state.in_window(Long, 2), None);
    assert_eq!(state.in_window(Short, 4), None);
    assert_eq!(state.in_window(Short, u32::MAX), None);
    // A received long slot overrides the short display hint immediately.
    state.apply(titanium(Applies::BySpell, 4, 14, Some(buff(14))), now());
    assert_eq!(state.unplaced_reason(14), None);
    assert!(matches!(state.in_window(Long, 4), Some(Shown::Slot(4, b)) if b.spell_id == 14));
    assert!(matches!(state.in_window(Short, 2), Some(Shown::Unplaced(e)) if e.spell_id == 15));
    assert_eq!(state.in_window(Short, 3), None);
}

#[test]
fn an_unplaced_short_effect_opens_only_until_a_fade_correction_or_new_admission() {
    let short = lands(Some(Band {
        beneficial: true,
        short: true,
        last: false,
    }));
    let mut state = BuffTracker::default();
    for update in [
        Some(titanium(Applies::FadeBySpell, 25, 52, None)),
        Some(titanium(Applies::BySpell, 2, 52, Some(buff(52)))),
        None,
    ] {
        state.replace_snapshot(BTreeMap::new(), 25, now());
        state.observe_effect(effect(51), &lands(None), now());
        state.observe_effect(effect(52), &short, now());
        assert!(state.has_short());
        if let Some(update) = update {
            state.apply(update, now());
        } else {
            state.replace_snapshot(BTreeMap::new(), 25, now());
        }
        assert!(!state.has_short());
        assert_eq!(state.in_window(EffectWindow::Short, 0), None);
        assert_eq!(state.unplaced_reason(52), None);
    }
}

#[test]
fn a_short_flag_alone_cannot_move_an_unplaced_effect_to_songs() {
    for (beneficial, finder) in [(false, true), (true, false)] {
        let mut state = BuffTracker::default();
        state.replace_snapshot(BTreeMap::new(), 25, now());
        state.observe_effect(effect(51), &lands(None), now());
        let mut landing = lands(Some(Band {
            beneficial,
            short: true,
            last: false,
        }));
        if !finder {
            landing.finder = None;
        }
        state.observe_effect(effect(52), &landing, now());
        assert!(!state.has_short());
        assert!(matches!(state.in_window(EffectWindow::Long, 1),
            Some(Shown::Unplaced(effect)) if effect.spell_id == 52));
    }
}

#[test]
fn a_recast_after_its_fade_takes_the_lowest_empty_slot_as_the_program_does() {
    // R20 (f): A in 0, B in 1; A fades; B is recast, and the server's
    // fade of B comes first. The program puts B in 0.
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::new(), 25, now());
    state.observe_effect(effect(50), &lands(NORMAL), now());
    state.observe_effect(effect(51), &lands(NORMAL), now());
    state.apply(update(0, 50, false), now());
    state.apply(update(0, u32::MAX, false), now());
    state.apply(update(1, 51, false), now());
    state.apply(update(1, u32::MAX, false), now());
    state.observe_effect(effect(51), &lands(NORMAL), now());
    assert_eq!(state.modelled(), &BTreeMap::from([(0, 51)]));
    assert_eq!(state.slot_mismatches(), 0);
    // A held effect-148 spell leaves a landing unplaced.
    state.observe_effect(
        effect(52),
        &Landing {
            blocker: Some(true),
            ..lands(NORMAL)
        },
        now(),
    );
    assert_eq!(
        state.unplaced_reason(52),
        Some(NoSlot::Unplaceable(placement::Unplaced::Blocked))
    );
}

#[test]
fn a_titanium_fade_ends_its_spell_wherever_it_is_held_and_its_empty_half_does_nothing() {
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::from([(4, buff(60))]), 25, now());
    state.observe_effect(effect(50), &lands(NORMAL), now());
    state.observe_effect(effect(51), &lands(NORMAL), now());
    // Modelled 50 in 0, but the server held it in 5.
    assert!(state.apply(titanium(Applies::FadeBySpell, 5, 50, None), now()));
    assert_eq!(spells(&state), [51, 60]);
    // The empty half of the pair, for the slot 51 is modelled in.
    assert!(!state.apply(titanium(Applies::FadeBySpell, 1, u32::MAX, None), now()));
    assert_eq!(state.slot_of(51), Some(1));
    // A received slot's own fade, where it is held: no mismatch.
    state.apply(titanium(Applies::FadeBySpell, 4, 60, None), now());
    assert_eq!(spells(&state), [51]);
    assert_eq!(state.slot_mismatches(), 1);
    // An unslotted landing ends on its fade, as ever (A1).
    state.observe_effect(effect(52), &Landing::default(), now());
    assert_eq!(state.slot_of(52), None);
    state.apply(titanium(Applies::FadeBySpell, 9, 52, None), now());
    assert_eq!(spells(&state), [51]);
}

#[test]
fn a_real_slot_fade_corrects_type_mismatch_while_unknown_slot_keeps_native_matching() {
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::new(), 25, now());
    let typed = |record_type| Landing {
        record_type,
        ..lands(NORMAL)
    };
    state.observe_effect(effect(50), &typed(Some(4)), now());
    state.observe_effect(effect(51), &typed(Some(2)), now());
    state.observe_effect(effect(52), &typed(None), now());
    assert_eq!(state.modelled_record(50).unwrap().effect_type, 4);
    // Deliberate server-order policy corrects the native type mismatch.
    assert!(state.apply(titanium(Applies::FadeBySpell, 0, 50, None), now()));
    assert_eq!(state.slot_of(50), None);
    // Against a type-2 record, or one whose type is unknown, it goes.
    state.apply(titanium(Applies::FadeBySpell, 1, 51, None), now());
    state.apply(titanium(Applies::FadeBySpell, 2, 52, None), now());
    assert_eq!(spells(&state), [] as [u32; 0]);
    assert_eq!(state.slot_mismatches(), 1);
    // A received type-4 record stays for a type-2 fade too.
    let mut inverse = buff(60);
    inverse.effect_type = 4;
    state.replace_snapshot(BTreeMap::from([(0, inverse)]), 25, now());
    state.apply(titanium(Applies::FadeBySpell, u32::MAX, 60, None), now());
    assert_eq!(spells(&state), [60]);
    assert_eq!(state.slot_mismatches(), 1);
}

#[test]
fn a_real_slot_update_by_spell_corrects_location_and_missing_membership() {
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::from([(0, buff(61)), (3, buff(60))]), 25, now());
    state.observe_effect(effect(50), &lands(NORMAL), now());
    assert_eq!(state.slot_of(50), Some(1));
    // The duration correction names the server's slot, 4.
    let mut corrected = buff(50);
    corrected.duration_ticks = 99;
    assert!(state.apply(
        titanium(Applies::BySpell, 4, 50, Some(corrected.clone())),
        now()
    ));
    assert_eq!(state.slot_of(50), None);
    assert_eq!(state.slots().unwrap()[&4], corrected);
    assert!(state.received_duration(4, now()).is_some());
    // A received record is updated in its own slot.
    let mut received = buff(60);
    received.duration_ticks = 5;
    state.apply(
        titanium(Applies::BySpell, 3, 60, Some(received.clone())),
        now(),
    );
    assert_eq!(state.slots().unwrap()[&3], received);
    // A missing spell is restored from its explicit server record.
    state.apply(titanium(Applies::BySpell, 8, 70, Some(buff(70))), now());
    assert_eq!(state.slots().unwrap()[&8].spell_id, 70);
    assert_eq!(state.slot_mismatches(), 2);
}

#[test]
fn a_slot_write_puts_the_record_there_as_it_stands() {
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::from([(2, buff(60))]), 25, now());
    state.observe_effect(effect(50), &lands(NORMAL), now());
    // Over the modelled 50 in 0.
    state.apply(titanium(Applies::BySlot, 0, 61, Some(buff(61))), now());
    assert_eq!(spells(&state), [60, 61]);
    // The same spell in a second slot: held twice, as in the program.
    state.apply(titanium(Applies::BySlot, 5, 60, Some(buff(60))), now());
    assert_eq!(spells(&state), [60, 60, 61]);
    // An empty record empties the slot.
    state.apply(titanium(Applies::BySlot, 2, u32::MAX, None), now());
    assert_eq!(spells(&state), [60, 61]);
    assert_eq!(
        state.slots().unwrap().keys().copied().collect::<Vec<_>>(),
        [0, 5]
    );
    // Over a modelled 50 in 0, the write of 50 itself contradicts
    // nothing.
    assert_eq!(state.slot_mismatches(), 1);
    state.observe_effect(effect(50), &lands(NORMAL), now());
    assert_eq!(state.slot_of(50), Some(1));
    state.apply(titanium(Applies::BySlot, 1, 50, Some(buff(50))), now());
    assert_eq!(state.slot_mismatches(), 1);
    assert_eq!(spells(&state), [50, 60, 61]);
}

#[test]
fn a_slot_write_ends_the_unslotted_copy_of_its_spell() {
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::new(), 25, now());
    state.observe_effect(effect(50), &lands(None), now());
    assert_eq!(state.slot_of(50), None);
    state.apply(titanium(Applies::BySlot, 4, 50, Some(buff(50))), now());
    // One icon, in the slot written.
    assert_eq!(spells(&state), [50]);
    assert!(state.effects().is_empty());
    assert_eq!(state.slots().unwrap()[&4].spell_id, 50);
    assert_eq!(state.slot_mismatches(), 0);
}

#[test]
fn while_a_landing_is_held_without_a_slot_no_new_one_is_modelled() {
    // (i) 50 in 0; 51 could replace it, so the program has it in 0, in
    // 1 or nowhere; 52 could then be in 1 or 2.
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::new(), 25, now());
    state.observe_effect(effect(50), &lands(NORMAL), now());
    state.observe_effect(effect(51), &conflicting(), now());
    state.observe_effect(effect(52), &lands(NORMAL), now());
    assert_eq!(state.unplaced_reason(52), Some(NoSlot::OccupancyUnknown));
    assert_eq!(state.slot_of(52), None);
    // A refresh of a spell with a slot keeps it.
    state.observe_effect(effect(50), &lands(NORMAL), now());
    assert_eq!(state.slot_of(50), Some(0));
    // (ii) A spell held without a slot landing again, as a song pulses:
    // step 3 keeps it where the program has it, which is unknown.
    state.observe_effect(effect(51), &lands(NORMAL), now());
    assert_eq!(state.slot_of(51), None);
    assert_eq!(state.unplaced_reason(51), Some(NoSlot::OccupancyUnknown));
    assert_eq!(
        state
            .unslotted()
            .map(|(effect, why)| (effect.spell_id, why))
            .collect::<Vec<_>>(),
        [
            (51, Some(NoSlot::OccupancyUnknown)),
            (52, Some(NoSlot::OccupancyUnknown))
        ]
    );
    // Once nothing is held without a slot, placement resumes.
    state.apply(titanium(Applies::FadeBySpell, 1, 51, None), now());
    state.apply(titanium(Applies::FadeBySpell, 2, 52, None), now());
    state.observe_effect(effect(53), &lands(NORMAL), now());
    assert_eq!(state.slot_of(53), Some(1));
    // The next zone-in gives every slot, and the uncertainty ends.
    state.observe_effect(effect(54), &conflicting(), now());
    state.replace_snapshot(BTreeMap::from([(0, buff(50))]), 25, now());
    state.observe_effect(effect(55), &lands(NORMAL), now());
    assert_eq!(state.slot_of(55), Some(1));
}

#[test]
fn a_sixteenth_normal_landing_stays_unslotted_and_shown() {
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::new(), 25, now());
    for spell in 100..115 {
        state.observe_effect(effect(spell), &lands(NORMAL), now());
    }
    assert_eq!(state.modelled().len(), 15);
    assert_eq!(state.modelled().keys().max(), Some(&14));
    state.observe_effect(effect(115), &lands(NORMAL), now());
    assert_eq!(state.slot_of(115), None);
    assert_eq!(
        state.unplaced_reason(115),
        Some(NoSlot::Unplaceable(placement::Unplaced::TopUnknown))
    );
    // It takes the long window's first free button, past the fifteen.
    assert!(matches!(
        state.in_window(EffectWindow::Long, 15),
        Some(Shown::Unplaced(effect)) if effect.spell_id == 115
    ));
    // A later landing waits until the next zone-in; the fifteen keep
    // their slots on a refresh.
    state.observe_effect(effect(116), &lands(NORMAL), now());
    assert_eq!(state.unplaced_reason(116), Some(NoSlot::OccupancyUnknown));
    state.observe_effect(effect(100), &lands(NORMAL), now());
    assert_eq!(state.slot_of(100), Some(0));
    assert_eq!(state.slot_mismatches(), 0);
}

#[test]
fn a_generation_without_a_read_finder_models_no_slot() {
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::from([(0, buff(43))]), 15, now());
    let mac = Landing {
        finder: crate::GameDialect::EqMac.buff_placement(),
        ..lands(NORMAL)
    };
    state.observe_effect(effect(278), &mac, now());
    assert_eq!(state.slot_of(278), None);
    assert_eq!(state.unplaced_reason(278), Some(NoSlot::NoFinder));
    // A refresh of a received buff drops its record, as before.
    state.observe_effect(effect(43), &mac, now());
    assert_eq!(state.slot_of(43), None);
    assert!(state.slots().unwrap().is_empty());
    assert_eq!(state.effects().len(), 2);
}

#[test]
fn environmental_records_withhold_ambiguous_refreshes_until_received_slot() {
    let mut old = buff(50);
    old.caster_level = 40;
    let known = Landing {
        caster_level: Some(40),
        record_type: Some(4),
        keeps_record: Some(false),
        blocker: Some(false),
        ..lands(NORMAL)
    };
    for incoming in [
        Landing {
            caster_level: None,
            ..known.clone()
        },
        Landing {
            keeps_record: None,
            ..known.clone()
        },
        Landing {
            blocker: Some(true),
            ..known.clone()
        },
        Landing {
            blocker: None,
            ..known.clone()
        },
    ] {
        let mut state = BuffTracker::default();
        state.replace_snapshot(BTreeMap::from([(0, old.clone())]), 25, now());
        state.observe_effect(effect(50), &incoming, now());
        assert!(state.modelled_effect_record(50).is_none());
        // A later apparent refusal cannot resolve an earlier ambiguous choice.
        state.observe_effect(
            effect(50),
            &Landing {
                keeps_record: Some(true),
                ..known.clone()
            },
            now(),
        );
        assert!(state.modelled_effect_record(50).is_none());
        state.apply(titanium(Applies::BySpell, 0, 50, Some(old.clone())), now());
        assert!(state.modelled_effect_record(50).is_none());
        state.apply(titanium(Applies::BySlot, 0, 50, Some(old.clone())), now());
        state.observe_effect(
            effect(50),
            &Landing {
                caster_level: Some(20),
                ..known.clone()
            },
            now(),
        );
        assert_eq!(state.modelled_effect_record(50), Some(&old));
        assert!(state.received_duration(0, now()).is_none());
    }
    // An unreceived old model's zero fallback is not a known caster level.
    let mut state = BuffTracker::empty_snapshot();
    state.observe_effect(
        effect(50),
        &Landing {
            caster_level: None,
            ..known.clone()
        },
        now(),
    );
    state.observe_effect(effect(50), &known, now());
    assert!(state.modelled_effect_record(50).is_none());
}

#[test]
fn explicit_real_slot_records_replace_unknown_model_creation_and_type() {
    let known = Landing {
        caster_level: Some(40),
        record_type: Some(2),
        keeps_record: Some(false),
        blocker: Some(false),
        ..lands(NORMAL)
    };
    let mut correction = buff(50);
    correction.caster_level = 40;
    for incoming in [
        Landing {
            caster_level: None,
            ..known.clone()
        },
        Landing {
            record_type: None,
            ..known.clone()
        },
    ] {
        let mut state = BuffTracker::empty_snapshot();
        state.observe_effect(effect(50), &incoming, now());
        assert!(state.modelled_effect_record(50).is_none());
        state.apply(
            titanium(Applies::BySpell, 0, 50, Some(correction.clone())),
            now(),
        );
        assert!(state.modelled_effect_record(50).is_none());
        assert!(state.received_duration(0, now()).is_some());
    }
}

#[test]
fn environmental_records_preserve_proven_refusals_and_apply_known_equal_refreshes() {
    let mut old = buff(50);
    old.caster_level = 40;
    let equal = Landing {
        caster_level: Some(40),
        record_type: Some(4),
        keeps_record: Some(false),
        blocker: Some(false),
        ..lands(NORMAL)
    };
    for incoming in [
        Landing {
            caster_level: Some(20),
            keeps_record: None,
            ..equal.clone()
        },
        Landing {
            caster_level: None,
            keeps_record: Some(true),
            ..equal.clone()
        },
    ] {
        let mut state = BuffTracker::default();
        state.replace_snapshot(BTreeMap::from([(0, old.clone())]), 25, now());
        state.observe_effect(effect(50), &incoming, now());
        assert_eq!(state.modelled_effect_record(50), Some(&old));
    }
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::from([(0, old)]), 25, now());
    state.observe_effect(effect(50), &equal, now());
    let refreshed = state.modelled_effect_record(50).unwrap();
    assert_eq!((refreshed.caster_level, refreshed.effect_type), (40, 4));
    assert!(state.received_duration(0, now()).is_none());
}

#[test]
fn a_refresh_step_3_refuses_keeps_the_old_record() {
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::new(), 25, now());
    let level = |caster_level| Landing {
        caster_level: Some(caster_level),
        ..lands(NORMAL)
    };
    state.observe_effect(effect(50), &level(40), now());
    // A lower caster's refresh keeps the stored level.
    state.observe_effect(effect(50), &level(20), now());
    assert_eq!(state.modelled_record(50).unwrap().caster_level, 40);
    // A higher one's writes its own.
    state.observe_effect(effect(50), &level(50), now());
    assert_eq!(state.modelled_record(50).unwrap().caster_level, 50);
    // Effects 0x43, 0x65 and 0x71 refuse any refresh.
    let kept = Landing {
        keeps_record: Some(true),
        ..level(60)
    };
    state.observe_effect(effect(50), &kept, now());
    assert_eq!(state.modelled_record(50).unwrap().caster_level, 50);
    assert_eq!(state.slot_of(50), Some(0));
}

#[test]
fn a_landing_whose_step_4_value_is_unknown_is_left_unplaced() {
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::new(), 25, now());
    state.observe_effect(effect(50), &lands(NORMAL), now());
    state.observe_effect(effect(51), &conflicting(), now());
    assert_eq!(
        state.unplaced_reason(51),
        Some(NoSlot::Unplaceable(placement::Unplaced::ValueUnknown))
    );
    // A refresh keeps its own slot: step 3 comes first.
    state.observe_effect(effect(50), &conflicting(), now());
    assert_eq!(state.slot_of(50), Some(0));
}

#[test]
fn a_stronger_landing_replaces_a_received_buff_as_a_prediction() {
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::from([(0, buff(40))]), 25, now());
    state.observe_effect(effect(41), &stronger(10, 5), now());
    // Step 4 replaces 40 in its own slot (R49-22e).
    assert_eq!(state.slot_of(41), Some(0));
    assert!(!state.slots().unwrap().contains_key(&0));
    // The fade confirms 40's removal but cannot establish the different
    // current occupant's slot; preserve the landing and block its click-off.
    state.apply(titanium(Applies::FadeBySpell, 0, 40, None), now());
    assert_eq!(state.take_disagreements(), []);
    assert_eq!(state.slot_mismatches(), 1);
    assert!(!state.cancellation_slot_known(0));
}

#[test]
fn the_server_still_holding_a_replaced_buff_is_a_logged_disagreement() {
    // 6.612 T1: the server's word wins, and the wrong prediction is
    // reported with its rule and both spells.
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::from([(0, buff(40))]), 25, now());
    state.observe_effect(effect(41), &stronger(10, 5), now());
    state.apply(titanium(Applies::BySlot, 1, 40, Some(buff(40))), now());
    assert_eq!(
        state.take_disagreements(),
        [Disagreement {
            removed: 40,
            landed: 41,
            rule: Some(placement::Rule::Replaced),
        }]
    );
    assert_eq!(state.take_disagreements(), []);
    // So does the next zone-in's table still holding it.
    state.replace_snapshot(BTreeMap::from([(0, buff(40))]), 25, now());
    state.observe_effect(effect(42), &stronger(10, 5), now());
    state.replace_snapshot(BTreeMap::from([(3, buff(40))]), 25, now());
    assert_eq!(state.take_disagreements().len(), 1);
}

#[test]
fn a_weaker_landing_is_refused_and_the_held_buff_kept() {
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::from([(0, buff(40))]), 25, now());
    state.observe_effect(effect(41), &stronger(5, 10), now());
    assert_eq!(state.slot_of(41), None);
    assert_eq!(
        state.unplaced_reason(41),
        Some(NoSlot::Unplaceable(placement::Unplaced::Refused(
            placement::Rule::Weaker
        )))
    );
    assert_eq!(state.slots().unwrap()[&0].spell_id, 40);
}

/// What a landing adds to a sum is its modelled record while that is proven
/// and no slot counts the spell; otherwise its own numbers, unsettled.
#[test]
fn a_landing_adds_to_a_sum_by_its_proven_record_alone() {
    let proven = Landing {
        blocker: Some(false),
        record_type: Some(2),
        caster_level: Some(9),
        ..lands(NORMAL)
    };
    let summed = |state: &BuffTracker| {
        let landed = state.landings().next().expect("the landing");
        let summed = landed.summed();
        (summed.settled(), summed.level())
    };
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::new(), 25, now());
    state.observe_effect(effect(50), &proven, now());
    assert_eq!(summed(&state), (true, 9));
    // Written into another slot than the modelled one, it is held twice.
    let elsewhere = BuffUpdate {
        applies: Applies::BySlot,
        ..update(3, 50, true)
    };
    state.apply(elsewhere, now());
    assert_eq!(summed(&state), (false, 1));

    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::new(), 25, now());
    let unknown = Landing {
        caster_level: None,
        ..proven
    };
    state.observe_effect(effect(50), &unknown, now());
    assert_eq!(summed(&state), (false, 1));
}
