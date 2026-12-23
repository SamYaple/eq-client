use super::*;
use std::time::Duration;

/// A type 0 door's own return (0x48faa5, read R1b).
const CLOSE_DELAY: Duration = Duration::from_secs(10);
/// The same of a hinged door from the action that opens it, a millisecond over:
/// it counts from the end of the swing, a quarter turn at 160 a second.
const SWUNG_CLOSE_DELAY: Duration = CLOSE_DELAY.saturating_add(Duration::from_millis(801));

fn ordinary() -> Door {
    Door {
        id: 7,
        model: "DOOR".into(),
        position: WorldPosition::default(),
        incline: 0,
        size: 100,
        open_type: 0,
        state_at_spawn: 0,
        invert_state: 0,
        parameter: 0,
        action: None,
    }
}

#[test]
fn a_titanium_door_spawned_opening_closes_its_delay_after_spawn_unless_its_rest_is_open() {
    // Read R49-28b: a hinged door spawned in state 1 or 2 opens from its
    // base and, with rest 0, goes back its 10 s after spawn.
    let now = Instant::now();
    let mut table = DoorTable::default();
    let opening = Door {
        state_at_spawn: 1,
        ..ordinary()
    };
    table.apply(&DoorUpdate::Spawn(vec![opening]), now);
    assert_eq!(titanium::endpoint(&table.entries()[&7]), Some(true));
    assert!(!table.closes_due(now + Duration::from_millis(9_999)));
    table.close_due(now + CLOSE_DELAY);
    assert_eq!(titanium::endpoint(&table.entries()[&7]), Some(false));
    // With rest 1 the return heads for the open end the door already
    // stands at: nothing visible changes.
    let mut table = DoorTable::default();
    let resting_open = Door {
        state_at_spawn: 2,
        invert_state: 1,
        ..ordinary()
    };
    table.apply(&DoorUpdate::Spawn(vec![resting_open]), now);
    assert_eq!(titanium::endpoint(&table.entries()[&7]), Some(true));
    assert!(table.closes_due(now + CLOSE_DELAY));
    table.close_due(now + CLOSE_DELAY);
    assert_eq!(titanium::endpoint(&table.entries()[&7]), Some(true));
    // A door spawned shut, or closing (state 3), with rest 0 stays put.
    for state in [0, 3] {
        let mut table = DoorTable::default();
        let shut = Door {
            state_at_spawn: state,
            ..ordinary()
        };
        table.apply(&DoorUpdate::Spawn(vec![shut]), now);
        assert_eq!(titanium::endpoint(&table.entries()[&7]), Some(false));
        assert!(!table.closes_due(now + Duration::from_secs(60)), "{state}");
    }
}

#[test]
fn titanium_never_clicks_the_open_types_its_click_routine_skips() {
    let now = Instant::now();
    let mut definition = ordinary();
    for (open_type, usable) in [
        (53, true),
        (54, false),
        (55, false),
        (56, false),
        (57, true),
    ] {
        definition.open_type = open_type;
        let mut table = DoorTable::default();
        table.apply(&DoorUpdate::Spawn(vec![definition.clone()]), now);
        assert_eq!(table.supports_use(7), usable, "open type {open_type}");
        assert_eq!(
            table
                .use_distance(7, WorldPosition::default(), now)
                .is_some(),
            usable,
            "open type {open_type}"
        );
    }
}

#[test]
fn eqmac_use_obeys_flat_reach_and_rejects_unknown_or_special_definitions() {
    let now = Instant::now();
    let mut table = DoorTable::default();
    let mut definition = ordinary();
    definition.position = WorldPosition {
        x: 20.0,
        z: 100.0,
        ..WorldPosition::default()
    };
    table.apply_for(
        &DoorUpdate::Spawn(vec![definition.clone()]),
        now,
        GameDialect::EqMac,
    );
    assert_eq!(
        table.use_distance(7, WorldPosition::default(), now),
        Some(20.0)
    );
    let mut titanium = DoorTable::default();
    titanium.apply(&DoorUpdate::Spawn(vec![definition.clone()]), now);
    assert_eq!(
        titanium.use_distance(7, WorldPosition::default(), now),
        None
    );
    for open_type in [54, 55, 56, 57, 58, 120, 255] {
        definition.open_type = open_type;
        table.apply_for(
            &DoorUpdate::Spawn(vec![definition.clone()]),
            now,
            GameDialect::EqMac,
        );
        assert!(!table.supports_use(7));
        assert_eq!(table.use_distance(7, WorldPosition::default(), now), None);
    }
    table.apply_for(&DoorUpdate::RemoveAll, now, GameDialect::EqMac);
    assert!(!table.supports_use(7));
    assert_eq!(table.hinge_fraction(7), None);
}

#[test]
fn eqmac_received_motion_and_local_return_gate_use_without_a_five_second_guess() {
    let start = Instant::now();
    let mut table = DoorTable::default();
    table.apply_for(
        &DoorUpdate::Spawn(vec![ordinary()]),
        start,
        GameDialect::EqMac,
    );
    assert_eq!(table.hinge_fraction(7), Some(0.0));
    assert!(
        table
            .use_distance(7, WorldPosition::default(), start)
            .is_some()
    );
    table.apply_for(
        &DoorUpdate::Move { id: 7, action: 2 },
        start,
        GameDialect::EqMac,
    );
    table.close_due(start + Duration::from_millis(400));
    assert_eq!(table.hinge_fraction(7), Some(0.5));
    assert_eq!(
        table.use_distance(
            7,
            WorldPosition::default(),
            start + Duration::from_millis(400)
        ),
        None
    );
    table.close_due(start + Duration::from_millis(800));
    assert_eq!(table.hinge_fraction(7), Some(1.0));
    table.close_due(start + CLOSE_DELAY);
    assert_eq!(table.entries()[&7].action, Some(2));
    let due = start + Duration::from_millis(800) + Duration::from_secs(10);
    table.close_due(due);
    assert!(!table.closes_due(due));
    table.close_due(due + Duration::from_millis(1));
    assert_eq!(table.entries()[&7].action, Some(3));
    assert_eq!(
        table.use_distance(7, WorldPosition::default(), due + Duration::from_millis(1)),
        None
    );
    table.close_due(due + Duration::from_millis(801));
    assert_eq!(table.hinge_fraction(7), Some(0.0));
    assert!(
        table
            .use_distance(
                7,
                WorldPosition::default(),
                due + Duration::from_millis(801)
            )
            .is_some()
    );
}

#[test]
fn an_unknown_action_or_replacement_cannot_reuse_an_old_usable_hinge() {
    let now = Instant::now();
    let mut table = DoorTable::default();
    table.apply_for(
        &DoorUpdate::Spawn(vec![ordinary()]),
        now,
        GameDialect::EqMac,
    );
    table.apply_for(
        &DoorUpdate::Move { id: 7, action: 251 },
        now,
        GameDialect::EqMac,
    );
    assert_eq!(table.entries()[&7].action, Some(251));
    assert_eq!(table.hinge_fraction(7), None);
    assert!(!table.supports_use(7));
    table.apply_for(
        &DoorUpdate::Spawn(vec![ordinary()]),
        now,
        GameDialect::EqMac,
    );
    assert_eq!(table.hinge_fraction(7), Some(0.0));
    assert!(table.supports_use(7));
    table.apply_for(
        &DoorUpdate::Move { id: 8, action: 2 },
        now,
        GameDialect::EqMac,
    );
    assert!(!table.entries().contains_key(&8));
    assert_eq!(table.hinge_fraction(8), None);
}

fn door(id: u8, state_at_spawn: u8, invert_state: u8) -> Door {
    let mut body = [0u8; 80];
    body[..5].copy_from_slice(b"DOOR1");
    body[60] = id;
    body[62] = state_at_spawn;
    body[63] = invert_state;
    let Some(DoorUpdate::Spawn(mut doors)) = decode(0x4c24, &body).unwrap() else {
        panic!("spawn");
    };
    doors.remove(0)
}

fn action(table: &DoorTable, id: u8) -> Option<u8> {
    table.entries()[&id].action
}

#[test]
fn an_opened_door_closes_after_the_delay_unless_the_server_closes_it_first() {
    let start = Instant::now();
    let mut table = DoorTable::default();
    table.apply(
        &DoorUpdate::Spawn(vec![door(4, 0, 0), door(5, 0, 0)]),
        start,
    );
    assert!(!table.closes_due(start + SWUNG_CLOSE_DELAY));
    table.apply(
        &DoorUpdate::Move {
            id: 4,
            action: OPEN,
        },
        start,
    );
    table.apply(
        &DoorUpdate::Move {
            id: 5,
            action: OPEN,
        },
        start,
    );
    table.apply(
        &DoorUpdate::Move {
            id: 5,
            action: CLOSE,
        },
        start,
    );
    let early = start + SWUNG_CLOSE_DELAY.saturating_sub(Duration::from_millis(2));
    assert!(!table.closes_due(early));
    table.close_due(early);
    assert_eq!(action(&table, 4), Some(OPEN));
    assert!(table.closes_due(start + SWUNG_CLOSE_DELAY));
    table.close_due(start + SWUNG_CLOSE_DELAY);
    assert_eq!(action(&table, 4), Some(CLOSE));
    assert_eq!(action(&table, 5), Some(CLOSE));
    assert!(!table.closes_due(start + SWUNG_CLOSE_DELAY * 10));
}

#[test]
fn opening_again_restarts_the_delay() {
    let start = Instant::now();
    let mut table = DoorTable::default();
    table.apply(&DoorUpdate::Spawn(vec![door(4, 0, 0)]), start);
    table.apply(
        &DoorUpdate::Move {
            id: 4,
            action: OPEN,
        },
        start,
    );
    let later = start + Duration::from_secs(3);
    table.apply(
        &DoorUpdate::Move {
            id: 4,
            action: OPEN,
        },
        later,
    );
    assert!(!table.closes_due(start + SWUNG_CLOSE_DELAY));
    assert!(table.closes_due(later + SWUNG_CLOSE_DELAY));
    let returns = table.returns_at(4).unwrap();
    assert!(returns > start + SWUNG_CLOSE_DELAY && returns <= later + SWUNG_CLOSE_DELAY);
    table.close_due(later + SWUNG_CLOSE_DELAY);
    assert_eq!(table.returns_at(4), None);
}

#[test]
fn doors_that_spawn_open_close_too_and_inverted_doors_close_their_own_way() {
    let start = Instant::now();
    let mut table = DoorTable::default();
    // Spawned opening (state 1, rest 0); opening with rest 1; shut with
    // rest 1.
    let doors = vec![door(1, 1, 0), door(2, 1, 1), door(3, 0, 1)];
    table.apply(&DoorUpdate::Spawn(doors), start);
    table.close_due(start + CLOSE_DELAY);
    assert_eq!(action(&table, 1), Some(CLOSE));
    // Its spawned state (2) isn't its rest (1), so the mover sends it
    // opening again: the open end it already heads for (read R49-28b).
    assert_eq!(action(&table, 2), Some(OPEN));
    // An inverted door's close is the plain open action.
    assert_eq!(action(&table, 3), Some(OPEN));
    assert_eq!(table.entries()[&3].active_endpoint(), Some(true));
    assert_eq!(
        table.entries()[&2].active_endpoint(),
        table.entries()[&3].active_endpoint()
    );
}

#[test]
fn removing_all_doors_cancels_their_closing() {
    let start = Instant::now();
    let mut table = DoorTable::default();
    table.apply(&DoorUpdate::Spawn(vec![door(4, 1, 0)]), start);
    table.apply(&DoorUpdate::RemoveAll, start);
    assert!(!table.closes_due(start + CLOSE_DELAY));
    table.apply(&DoorUpdate::Spawn(vec![door(4, 0, 0)]), start);
    assert!(!table.closes_due(start + CLOSE_DELAY));
}

fn lift(id: u8, parameter: u32) -> Door {
    Door {
        open_type: 59,
        parameter,
        ..door(id, 0, 0)
    }
}

#[test]
fn a_titanium_lift_rises_waits_from_arrival_and_comes_back_down_on_its_own() {
    let start = Instant::now();
    let mut table = DoorTable::default();
    table.apply(&DoorUpdate::Spawn(vec![lift(4, 90)]), start);
    assert_eq!(table.lift_offset(4, start), Some(0.0));
    table.apply(
        &DoorUpdate::Move {
            id: 4,
            action: OPEN,
        },
        start,
    );
    // 90 units at 0.45 x 20 u/s is 9 a second (eqgame.exe, read R1).
    let offset = |table: &DoorTable, at: Duration| table.lift_offset(4, start + at).unwrap();
    assert!((offset(&table, Duration::from_secs(5)) - 45.0).abs() < 0.01);
    assert!((offset(&table, Duration::from_secs(10)) - 90.0).abs() < 0.01);
    // Type 59 at 170 or less waits 20 s from its arrival at 10 s.
    assert!(!table.closes_due(start + Duration::from_secs(29)));
    assert!(table.closes_due(start + Duration::from_secs(30)));
    table.close_due(start + Duration::from_secs(30));
    assert_eq!(action(&table, 4), Some(CLOSE));
    assert!((offset(&table, Duration::from_secs(35)) - 45.0).abs() < 0.01);
    assert!(offset(&table, Duration::from_secs(40)).abs() < 0.01);
    // Over 170, it never goes back on its own.
    table.apply(&DoorUpdate::Spawn(vec![lift(4, 300)]), start);
    table.apply(
        &DoorUpdate::Move {
            id: 4,
            action: OPEN,
        },
        start,
    );
    assert!(!table.closes_due(start + Duration::from_secs(3600)));
}

#[test]
fn a_lift_opened_again_mid_return_shows_open_until_its_own_return() {
    let start = Instant::now();
    let mut table = DoorTable::default();
    table.apply(&DoorUpdate::Spawn(vec![lift(4, 90)]), start);
    let open = DoorUpdate::Move {
        id: 4,
        action: OPEN,
    };
    table.apply(&open, start);
    table.close_due(start + Duration::from_secs(30));
    // Halfway down, it is opened again: 5 s back up, then 20 s.
    let again = start + Duration::from_secs(35);
    table.apply(&open, again);
    assert!(!table.closes_due(again + Duration::from_secs(24)));
    assert!(table.closes_due(again + Duration::from_secs(25)));
    assert_eq!(action(&table, 4), Some(OPEN));
}

#[test]
fn a_raised_lift_is_in_reach_from_its_top_not_its_base() {
    let start = Instant::now();
    let mut table = DoorTable::default();
    let raised = Door {
        state_at_spawn: 1,
        ..lift(4, 69)
    };
    table.apply(&DoorUpdate::Spawn(vec![raised]), start);
    // Spawned opening, it rises its 69 at 9 a second (read R49-28b).
    let risen = start + Duration::from_secs(8);
    let at = |z: f32| WorldPosition {
        z,
        ..WorldPosition::default()
    };
    for z in [0.0, 34.5] {
        assert_eq!(table.use_distance(4, at(z), risen), None, "from {z}");
    }
    assert!(
        table
            .use_distance(4, at(69.0), risen)
            .is_some_and(|d| d < 0.01)
    );
}

#[test]
fn titanium_names_each_doors_solidity_and_eqmac_keeps_both() {
    let start = Instant::now();
    let mut table = DoorTable::default();
    let mut sinking = lift(6, 10);
    sinking.open_type = 120;
    table.apply(
        &DoorUpdate::Spawn(vec![lift(4, 90), door(5, 0, 0), sinking]),
        start,
    );
    // A type 59 lift is both; a hinged door, a type 120 platform and
    // types 60-77 are walls nobody stands on (eqgame.exe 0x490370; the
    // wall filter 0x42cdb1 takes every door, eq-network #406, 6.607).
    assert_eq!(table.solidity(4), Solidity::BOTH);
    assert!(!table.solidity(5).floor && table.solidity(5).wall);
    assert!(!table.solidity(6).floor && table.solidity(6).wall);
    let mut passage = lift(8, 0);
    passage.open_type = 60;
    table.apply(&DoorUpdate::Spawn(vec![passage]), start);
    assert!(!table.solidity(8).floor && table.solidity(8).wall);
    // Type 27 is a floor only in zone 154 (eqgame.exe 0x490370).
    let mut floor = door(7, 0, 0);
    floor.open_type = 27;
    table.apply(&DoorUpdate::Spawn(vec![floor.clone()]), start);
    assert!(!table.solidity(7).floor);
    table.set_zone(154);
    assert!(table.solidity(7).floor);
    // EQMac's rule is not read: every door stays both (checklist 6.425).
    table.apply_for(
        &DoorUpdate::Spawn(vec![lift(4, 90)]),
        start,
        GameDialect::EqMac,
    );
    assert_eq!(table.solidity(4), Solidity::BOTH);
    assert_eq!(table.lift_offset(4, start), None);
}
