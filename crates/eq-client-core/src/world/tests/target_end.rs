use super::*;
use crate::GameDialect;

fn death(id: u16) -> WorldEvent {
    WorldEvent::Death(Death {
        spawn_id: u32::from(id),
        killer_id: 9,
        corpse_id: u32::from(id),
        bind_zone_id: 0,
        corpse_name: None,
    })
}

#[test]
fn received_target_death_or_despawn_ends_attack_once_and_clears_only_that_target() {
    for dialect in [GameDialect::Titanium, GameDialect::EqMac, GameDialect::Rof2] {
        for event in [death(5), WorldEvent::Despawn(5)] {
            let mut world = admitted();
            world.generation = dialect;
            world.select_target(Some(5));
            let changes = game(&mut world, event.clone());
            assert!(changes.attack_ended, "{dialect:?} {event:?}");
            assert_eq!(world.target().selected, None);
            assert!(
                !world.target().sent,
                "the target clear uses ordinary session reconciliation"
            );
            assert!(!game(&mut world, event).attack_ended);
        }
    }
}

#[test]
fn unrelated_death_despawn_corpse_replacement_and_plain_clear_are_not_target_death() {
    for event in [death(6), WorldEvent::Despawn(6)] {
        let mut world = admitted();
        world.select_target(Some(5));
        assert!(!game(&mut world, event).attack_ended);
        assert_eq!(world.target().selected, Some(5));
    }
    let mut world = admitted();
    world.select_target(Some(5));
    let mut corpse = spawn(5);
    corpse.kind = SpawnKind::NpcCorpse;
    assert!(!game(&mut world, WorldEvent::Spawns(vec![corpse])).attack_ended);
    assert_eq!(world.target().selected, Some(5));
    world.select_target(None);
    // A plain target change has its own one-second/native exception rule;
    // this fix does not invent the currently unread character/name-list gate.
    assert!(!game(&mut world, death(5)).attack_ended);
}

#[test]
fn only_a_witnessed_titanium_conversion_clears_inherited_flight() {
    use crate::outfit::FlyMode;
    for (dialect, clears) in [
        (GameDialect::Titanium, true),
        (GameDialect::EqMac, false),
        (GameDialect::Rof2, false),
    ] {
        for (kind, corpse) in [
            (SpawnKind::Player, SpawnKind::PlayerCorpse),
            (SpawnKind::Npc, SpawnKind::NpcCorpse),
            (SpawnKind::PlayerCorpse, SpawnKind::PlayerCorpse),
            (SpawnKind::NpcCorpse, SpawnKind::NpcCorpse),
            (SpawnKind::Unknown(9), SpawnKind::Unknown(9)),
        ] {
            for mode in [
                FlyMode::Off,
                FlyMode::Flying,
                FlyMode::Levitating,
                FlyMode::Water,
                FlyMode::Floating,
                FlyMode::LevitatingWhileRunning,
                FlyMode::Other(9),
            ] {
                let mut world = admitted();
                world.carry_as(dialect);
                let mut actor = spawn(5);
                actor.kind = kind;
                actor.race = 34;
                actor.gender = 2;
                actor.position.z = 40.;
                actor.appearance.fly_mode = mode;
                game(&mut world, WorldEvent::Spawns(vec![actor.clone()]));
                let incarnation = world.spawn(5).unwrap().incarnation;
                let own = world.player().cloned();
                game(&mut world, death(5));
                let drawn = world.spawn(5).unwrap();
                let expected = if clears && kind != corpse {
                    FlyMode::Off
                } else {
                    mode
                };
                assert_eq!(
                    drawn.state.appearance.fly_mode, expected,
                    "{dialect:?} {kind:?} {mode:?}"
                );
                assert_eq!(drawn.state.kind, corpse);
                assert_eq!(drawn.state.position, actor.position);
                assert_eq!(drawn.incarnation, incarnation);
                assert_eq!(world.player(), own.as_ref());
                assert_eq!(
                    actor.appearance.fly_mode, mode,
                    "received input is unchanged"
                );
            }
        }
    }
}

#[test]
fn repeated_death_keeps_a_later_corpse_flight_update_and_the_first_death_time() {
    use crate::outfit::FlyMode;
    use eq_network_game::appearance::AppearanceChange;
    for mode in [FlyMode::Off, FlyMode::Flying, FlyMode::Other(9)] {
        let mut world = admitted();
        let mut actor = spawn(5);
        actor.appearance.fly_mode = FlyMode::Flying;
        game(&mut world, WorldEvent::Spawns(vec![actor]));
        game(&mut world, death(5));
        assert_eq!(
            world.spawn(5).unwrap().state.appearance.fly_mode,
            FlyMode::Off
        );
        let fell = world.died_at(5);
        assert!(fell.is_some());
        game(
            &mut world,
            WorldEvent::Appearance {
                spawn_id: 5,
                change: AppearanceChange::FlyMode(mode),
            },
        );
        let before = world.spawn(5).unwrap().clone();
        game(&mut world, death(5));
        let after = world.spawn(5).unwrap();
        assert_eq!(after.state.appearance.fly_mode, mode);
        assert_eq!(after.state.position, before.state.position);
        assert_eq!(after.reported, before.reported);
        assert_eq!(after.incarnation, before.incarnation);
        assert_eq!(world.died_at(5), fell);
    }
}

#[test]
fn a_fresh_corpse_summary_replaces_witnessed_death_without_inheriting_its_mode() {
    use crate::outfit::FlyMode;
    let mut world = admitted();
    game(&mut world, death(5));
    let observed = world.spawn(5).unwrap().clone();
    assert!(world.died_at(5).is_some());
    let mut summary = observed.state.clone();
    summary.appearance.fly_mode = FlyMode::Flying;
    game(&mut world, WorldEvent::Spawns(vec![summary.clone()]));
    let fresh = world.spawn(5).unwrap();
    assert_ne!(fresh.incarnation, observed.incarnation);
    assert_eq!(fresh.state.appearance.fly_mode, summary.appearance.fly_mode);
    assert_eq!(world.died_at(5), None);
    game(&mut world, death(5));
    assert_eq!(
        world.spawn(5).unwrap().state.appearance.fly_mode,
        FlyMode::Flying
    );
    assert_eq!(
        world.died_at(5),
        None,
        "a duplicate is not a witnessed living death"
    );
}
