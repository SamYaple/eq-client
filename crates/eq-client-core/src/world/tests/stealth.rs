use super::*;
use crate::abilities::Ability;
use eq_network_game::appearance::AppearanceChange;
use std::time::Duration;

fn used(id: u64) -> WorldEvent {
    WorldEvent::AbilityAnswer(Admitted {
        session_id: id,
        event: AbilityAnswer::Used {
            ability: Ability::Hide,
            ready_in: Duration::from_secs(30),
            string_id: None,
        },
    })
}

fn result(world: &mut ClientWorld, id: u32) -> Changes {
    world.apply(
        &WorldUpdate::ServerMessage {
            string_id: id,
            arguments: Vec::new(),
            message_type: Some(273),
        },
        Instant::now(),
        &NoSpells,
    )
}

fn sneaking(id: u16, on: bool) -> WorldEvent {
    WorldEvent::Appearance {
        spawn_id: id,
        change: AppearanceChange::Sneaking(on),
    }
}

#[test]
fn titanium_cancels_only_active_stealth_buttons_in_native_message_order() {
    for (hide, sneak, expected) in [
        (false, false, vec![]),
        (true, false, vec![12337]),
        (false, true, vec![12338]),
        (true, true, vec![12337, 12338]),
    ] {
        let mut world = admitted();
        world.carry_as(crate::GameDialect::Titanium);
        if hide {
            game(&mut world, used(1));
        }
        game(&mut world, sneaking(9, sneak));
        game(&mut world, sneaking(5, true));
        assert_eq!(world.stealth_button_down(Ability::Hide), hide);
        assert_eq!(world.stealth_button_down(Ability::Sneak), sneak);
        let changes = game(&mut world, WorldEvent::HideAndSneakEnded);
        let ids: Vec<_> = changes
            .notices
            .iter()
            .map(|notice| match notice {
                Notice::ServerString {
                    id,
                    message_type: Some(273),
                    arguments,
                } if arguments.is_empty() => *id,
                _ => panic!("unexpected cancel notice: {notice:?}"),
            })
            .collect();
        assert_eq!(ids, expected);
        assert!(!world.stealth_button_down(Ability::Hide));
        assert!(!world.stealth_button_down(Ability::Sneak));
        assert!(world.spawn(5).unwrap().state.appearance.sneaking);
        assert_eq!(
            world.ability_wait(Ability::Hide, Instant::now()).is_some(),
            hide
        );
        assert_eq!(game(&mut world, WorldEvent::HideAndSneakEnded).notices, []);
    }
}

#[test]
fn failed_or_stale_hide_is_silent_and_cancel_preserves_spell_invisibility() {
    let mut world = admitted();
    world.carry_as(crate::GameDialect::Titanium);
    game(&mut world, WorldEvent::Spawns(vec![spawn(9)]));
    game(
        &mut world,
        WorldEvent::Visibility {
            spawn_id: 9,
            state: crate::vision::Invisibility::Titanium(1),
        },
    );
    assert!(!world.stealth_button_down(Ability::Hide));
    game(&mut world, used(99));
    assert!(!world.stealth_button_down(Ability::Hide));
    game(&mut world, used(1));
    result(&mut world, 345);
    assert_eq!(game(&mut world, WorldEvent::HideAndSneakEnded).notices, []);
    assert!(world.spawn(9).unwrap().state.invisible);
    result(&mut world, 346);
    assert!(!world.stealth_button_down(Ability::Hide));
    game(&mut world, used(1));
    assert!(world.stealth_button_down(Ability::Hide));
    game(&mut world, entered(2));
    assert!(!world.stealth_button_down(Ability::Hide));
}

#[test]
fn other_generations_preserve_their_own_visibility_and_feedback() {
    for generation in [crate::GameDialect::EqMac, crate::GameDialect::Rof2] {
        let mut world = admitted();
        world.carry_as(generation);
        game(&mut world, sneaking(9, true));
        game(&mut world, used(1));
        let changes = game(&mut world, WorldEvent::HideAndSneakEnded);
        assert_eq!(changes.unshown, Some("HideAndSneakEnded"));
        assert_eq!(changes.notices, []);
        assert!(world.player.as_ref().unwrap().appearance.sneaking);
    }
}

#[test]
fn stealth_cancel_uses_the_own_sneak_state_at_receipt() {
    use crate::combat::{Damage, DamageOutcome};
    // On EQEmu a damaging swing broadcasts Sneak off before sending its cancel.
    // A separate cancel can arrive while Sneak is still on. The hit itself
    // is not a reason to clear Sneak, and another spawn cannot clear ours.
    for (off_spawn, expected) in [(9, vec![12337]), (5, vec![12337, 12338])] {
        let mut world = admitted();
        world.carry_as(crate::GameDialect::Titanium);
        game(&mut world, sneaking(9, true));
        game(&mut world, sneaking(5, true));
        game(&mut world, used(1));
        result(&mut world, 346);
        assert_eq!(game(&mut world, sneaking(off_spawn, false)).notices, []);
        let damage = Damage {
            target_id: 5,
            source_id: 9,
            kind: 1,
            spell_id: None,
            outcome: DamageOutcome::Hit(5),
            push: None,
        };
        assert!(matches!(
            game(&mut world, WorldEvent::Damage(damage))
                .notices
                .as_slice(),
            [Notice::Damage { .. }]
        ));
        let notices = game(&mut world, WorldEvent::HideAndSneakEnded).notices;
        let expected: Vec<_> = expected
            .into_iter()
            .map(|id| Notice::ServerString {
                id,
                arguments: Vec::new(),
                message_type: Some(273),
            })
            .collect();
        assert_eq!(notices, expected);
        assert!(!world.player().unwrap().appearance.sneaking);
        assert_eq!(
            world.spawn(5).unwrap().state.appearance.sneaking,
            off_spawn != 5
        );
        assert_eq!(game(&mut world, WorldEvent::HideAndSneakEnded).notices, []);
    }
}

fn hide_line(id: u32) -> Notice {
    Notice::ServerString {
        id,
        arguments: Vec::new(),
        message_type: Some(270),
    }
}

fn walk(session_id: u64, position: WorldPosition, refused: bool) -> WorldEvent {
    WorldEvent::MotionAnswer(Admitted {
        session_id,
        event: MotionAnswer::Sent {
            created: Instant::now(),
            position,
            refused: refused.then(|| "blocked".to_owned()),
        },
    })
}

fn placed(spawn_id: u16, position: WorldPosition) -> WorldEvent {
    WorldEvent::Position {
        spawn_id,
        position,
        velocity: [0.0; 3],
        forward: 0.0,
        turn: 0.0,
    }
}

#[test]
fn sent_hide_begins_once_and_only_own_accepted_movement_breaks_it() {
    let mut world = admitted();
    world.carry_as(crate::GameDialect::Titanium);
    assert_eq!(game(&mut world, used(99)).notices, []);
    assert_eq!(game(&mut world, used(1)).notices, [hide_line(12425)]);
    result(&mut world, 346);
    let moved = WorldPosition {
        x: -1.0,
        ..WorldPosition::default()
    };
    assert_eq!(game(&mut world, placed(5, moved)).notices, []);
    assert!(game(&mut world, walk(2, moved, false)).ignored());
    assert_eq!(game(&mut world, walk(1, moved, true)).notices, []);
    assert!(world.stealth_button_down(Ability::Hide));
    assert_eq!(
        game(&mut world, walk(1, moved, false)).notices,
        [hide_line(12682)]
    );
    assert!(!world.stealth_button_down(Ability::Hide));
    assert!(world.ability_wait(Ability::Hide, Instant::now()).is_some());
    assert_eq!(game(&mut world, placed(9, moved)).notices, []);
    assert_eq!(game(&mut world, WorldEvent::HideAndSneakEnded).notices, []);
}

#[test]
fn a_late_hide_success_prints_without_rearming_movement_after_a_break() {
    let mut world = admitted();
    world.carry_as(crate::GameDialect::Titanium);
    let start = WorldPosition::default();
    let moved = WorldPosition { x: 2.0, ..start };
    game(&mut world, placed(9, start));
    assert_eq!(game(&mut world, used(1)).notices, [hide_line(12425)]);
    assert_eq!(
        game(&mut world, walk(1, moved, false)).notices,
        [hide_line(12682)]
    );
    assert!(!world.stealth_button_down(Ability::Hide));
    assert_eq!(
        result(&mut world, 346).notices,
        [Notice::ServerString {
            id: 346,
            arguments: Vec::new(),
            message_type: Some(273),
        }]
    );
    let selected = world.stealth_button_down(Ability::Hide);
    assert_eq!(game(&mut world, walk(1, start, false)).notices, []);
    assert!(!selected);
    assert!(world.ability_wait(Ability::Hide, Instant::now()).is_some());

    assert_eq!(game(&mut world, used(1)).notices, [hide_line(12425)]);
    assert_eq!(
        game(&mut world, walk(1, moved, false)).notices,
        [hide_line(12682)]
    );
}

#[test]
fn hide_compares_truncated_coordinates_to_the_original_position() {
    let mut world = admitted();
    world.carry_as(crate::GameDialect::Titanium);
    let origin = WorldPosition {
        x: -0.9,
        y: 2.1,
        z: -3.8,
        heading: 0.0,
    };
    game(&mut world, placed(9, origin));
    for (x, y, z) in [
        (1.0, 2.1, -3.8),
        (-0.9, 1.99, -3.8),
        (-0.9, 2.1, 3.0),
        (-0.9, 2.1, -9.0),
    ] {
        game(&mut world, used(1));
        for height in [-8.99, 2.99] {
            let near = WorldPosition {
                x: 0.9,
                y: 2.99,
                z: height,
                heading: 256.0,
            };
            assert_eq!(game(&mut world, walk(1, near, false)).notices, []);
        }
        // A success line must not move the original reference point.
        result(&mut world, 346);
        let away = WorldPosition { x, y, z, ..origin };
        assert_eq!(
            game(&mut world, placed(9, away)).notices,
            [hide_line(12682)]
        );
        assert_eq!(game(&mut world, placed(9, origin)).notices, []);
    }
}

#[test]
fn moving_while_sneaking_preserves_rogue_hide_and_never_cancels_sneak() {
    for class in [9, 1] {
        let mut world = ClientWorld::default();
        world.carry_as(crate::GameDialect::Titanium);
        let mut entry = entered(1);
        let WorldEvent::Entered { player, .. } = &mut entry else {
            unreachable!()
        };
        player.class = Some(class);
        game(&mut world, entry);
        connection(&mut world, true, false);
        game(&mut world, sneaking(9, true));
        game(&mut world, used(1));
        let moved = WorldPosition {
            y: 2.0,
            ..WorldPosition::default()
        };
        let change = game(&mut world, walk(1, moved, false));
        if class == 9 {
            assert_eq!(change.notices, []);
        } else {
            assert_eq!(change.notices, [hide_line(12682)]);
        }
        assert_eq!(world.stealth_button_down(Ability::Hide), class == 9);
        assert!(world.stealth_button_down(Ability::Sneak));
    }
}

#[test]
fn failed_cancelled_and_out_of_zone_hide_never_gain_movement_feedback() {
    let moved = WorldPosition {
        y: 2.0,
        ..WorldPosition::default()
    };
    for generation in [crate::GameDialect::EqMac, crate::GameDialect::Rof2] {
        let mut world = admitted();
        world.carry_as(generation);
        assert_eq!(game(&mut world, used(1)).notices, []);
        assert_eq!(game(&mut world, walk(1, moved, false)).notices, []);
    }
    let mut world = admitted();
    world.carry_as(crate::GameDialect::Titanium);
    game(&mut world, used(1));
    result(&mut world, 345);
    assert_eq!(game(&mut world, walk(1, moved, false)).notices, []);
    game(&mut world, used(1));
    game(&mut world, WorldEvent::HideAndSneakEnded);
    assert_eq!(
        game(&mut world, placed(9, WorldPosition::default())).notices,
        []
    );
    game(&mut world, used(1));
    game(&mut world, entered(2));
    connection(&mut world, true, false);
    assert_eq!(game(&mut world, walk(2, moved, false)).notices, []);
}
