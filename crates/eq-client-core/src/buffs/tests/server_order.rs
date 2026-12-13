use super::*;

fn fade(state: &mut BuffTracker, slot: u32, spell: u32) {
    state.apply(titanium(Applies::FadeBySpell, slot, spell, None), now());
}

#[test]
fn server_order_recast_keeps_the_faded_slot_above_an_independent_hole() {
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::new(), 25, now());
    for spell in [50, 51, 52] {
        state.observe_effect(effect(spell), &lands(NORMAL), now());
    }
    fade(&mut state, 0, 50);
    state.end_receive_frame();
    fade(&mut state, 2, 52);
    // The empty second packet does not break a real fade/landing association.
    fade(&mut state, 2, u32::MAX);
    state.observe_effect(effect(52), &lands(NORMAL), now() + Duration::from_millis(2));
    assert_eq!(state.slot_of(52), Some(2));
    assert!(state.in_window(EffectWindow::Long, 0).is_none());
}

#[test]
fn server_order_overwrite_and_detrimental_eviction_use_the_lowest_real_fade() {
    for band in [
        NORMAL,
        Some(Band {
            beneficial: true,
            ..Band::default()
        }),
    ] {
        let mut state = BuffTracker::default();
        state.replace_snapshot(BTreeMap::from([(3, buff(50)), (5, buff(51))]), 25, now());
        fade(&mut state, 5, 51);
        fade(&mut state, 3, 50);
        state.observe_effect(effect(52), &lands(band), now());
        assert_eq!(state.slot_of(52), Some(3));
        assert!(state.in_window(EffectWindow::Long, 0).is_none());
        // One landing consumes all hints, rather than reserving the others.
        state.observe_effect(effect(53), &lands(NORMAL), now());
        assert_eq!(state.slot_of(53), Some(0));
    }
}

#[test]
fn server_order_expiry_reset_and_nonfade_records_bound_the_association() {
    for boundary in 0..4 {
        let mut state = BuffTracker::default();
        state.replace_snapshot(BTreeMap::from([(3, buff(50))]), 25, now());
        fade(&mut state, 3, 50);
        match boundary {
            0 => state.end_receive_frame(),
            1 => state.replace_snapshot(BTreeMap::new(), 25, now()),
            2 => {
                state.clear();
                state.replace_snapshot(BTreeMap::new(), 25, now());
            }
            _ => {
                state.apply(titanium(Applies::BySpell, 4, 51, Some(buff(51))), now());
            }
        }
        state.observe_effect(effect(52), &lands(NORMAL), now());
        assert_eq!(state.slot_of(52), Some(0));
    }
}

#[test]
fn server_order_corrected_records_recover_occupancy_and_pulses_keep_place() {
    let mut state = BuffTracker::empty_snapshot();
    state.observe_effect(effect(50), &Landing::default(), now());
    state.observe_effect(effect(51), &lands(NORMAL), now());
    assert_eq!(state.unplaced_reason(51), Some(NoSlot::OccupancyUnknown));
    for (slot, spell) in [(4, 50), (5, 51)] {
        state.apply(
            titanium(Applies::BySpell, slot, spell, Some(buff(spell))),
            now(),
        );
    }
    state.observe_effect(effect(52), &lands(NORMAL), now());
    assert_eq!(state.slot_of(52), Some(0));
    state.observe_effect(effect(50), &lands(NORMAL), now());
    assert_eq!(state.slot_of(50), Some(4));
    state.observe_effect(effect(50), &lands(NORMAL), now());
    assert_eq!(state.slot_of(50), Some(4));
}

#[test]
fn server_order_ambiguous_occupant_is_preserved_but_not_cancellable() {
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::from([(3, buff(51))]), 25, now());
    fade(&mut state, 3, 50);
    assert_eq!(state.slots().unwrap()[&3].spell_id, 51);
    assert!(!state.cancellation_slot_known(3));
    state.observe_effect(effect(52), &lands(NORMAL), now());
    assert_eq!(state.slot_of(52), None);
    assert_eq!(state.unplaced_reason(52), Some(NoSlot::OccupancyUnknown));
    assert!(!state.cancellation_slot_known(3));
    state.apply(titanium(Applies::BySpell, 3, 52, Some(buff(52))), now());
    assert_eq!(state.slots().unwrap()[&3].spell_id, 52);
    assert!(state.cancellation_slot_known(3));
}

#[test]
fn server_order_unknown_slot_and_empty_second_fade_do_not_create_hints() {
    for slot in [placement::TITANIUM_PLAYER_SLOTS, u32::MAX] {
        let mut state = BuffTracker::empty_snapshot();
        state.apply(titanium(Applies::BySpell, slot, 70, Some(buff(70))), now());
        assert!(state.slots().unwrap().is_empty());
        fade(&mut state, slot, 50);
        fade(&mut state, 3, u32::MAX);
        state.observe_effect(effect(51), &lands(NORMAL), now());
        assert_eq!(state.slot_of(51), Some(0));
    }
}

#[test]
fn server_order_song_pulse_without_fade_keeps_its_short_slot() {
    let mut state = BuffTracker::default();
    state.replace_snapshot(BTreeMap::from([(25, buff(50))]), 25, now());
    let song = lands(Some(Band {
        beneficial: true,
        short: true,
        last: false,
    }));
    for _ in 0..2 {
        state.observe_effect(effect(50), &song, now());
        assert_eq!(state.slot_of(50), Some(25));
        assert!(matches!(state.in_window(EffectWindow::Short, 0),
            Some(Shown::Modelled(25, effect)) if effect.spell_id == 50));
    }
}
