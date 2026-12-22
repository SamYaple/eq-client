use super::*;
use crate::rules::{SpellScribeSelector, WorldRules};

fn enter(world: &mut ClientWorld, id: u64, profile_type: Option<u32>) {
    let mut event = entered_on(world.generation(), id);
    if let WorldEvent::Entered { player, .. } = &mut event {
        player.titanium_profile_type = profile_type;
    }
    game(world, event);
}

#[test]
fn spellscribe_keeps_raw_world_rules_but_replaces_profile_guard_at_each_admission() {
    let mut world = ClientWorld::default();
    world.carry_as(crate::GameDialect::Titanium);
    assert_eq!(world.spell_scribe_eligibility(), None);
    enter(&mut world, 1, Some(0));
    assert_eq!(world.spell_scribe_eligibility(), None);
    for raw in [0, 1, u32::MAX, 0] {
        game(
            &mut world,
            WorldEvent::Rules(WorldRules {
                spell_scribe_selector: Some(SpellScribeSelector(raw)),
                ..WorldRules::default()
            }),
        );
        assert_eq!(world.spell_scribe_eligibility(), Some(raw != 0));
    }
    game(
        &mut world,
        WorldEvent::Rules(WorldRules {
            spell_scribe_selector: Some(SpellScribeSelector(1)),
            ..WorldRules::default()
        }),
    );
    connection(&mut world, false, false);
    enter(&mut world, 2, Some(1));
    assert_eq!(world.spell_scribe_eligibility(), Some(false));
    enter(&mut world, 3, None);
    assert_eq!(world.spell_scribe_eligibility(), None);
    enter(&mut world, 4, Some(0));
    game(&mut world, WorldEvent::Rules(WorldRules::default()));
    assert_eq!(world.spell_scribe_eligibility(), Some(true));
    world.restart();
    enter(&mut world, 5, Some(0));
    assert_eq!(world.spell_scribe_eligibility(), None);
}

#[test]
fn spellscribe_does_not_apply_titanium_guards_to_other_generations() {
    for dialect in [crate::GameDialect::EqMac, crate::GameDialect::Rof2] {
        let mut world = ClientWorld::default();
        world.carry_as(dialect);
        enter(&mut world, 1, Some(0));
        game(
            &mut world,
            WorldEvent::Rules(WorldRules {
                spell_scribe_selector: Some(SpellScribeSelector(1)),
                ..WorldRules::default()
            }),
        );
        assert_eq!(world.spell_scribe_eligibility(), None);
    }
}

#[test]
fn spellscribe_invalidation_is_current_titanium_admission_and_exact_spawn_only() {
    for dialect in [
        crate::GameDialect::Titanium,
        crate::GameDialect::EqMac,
        crate::GameDialect::Rof2,
    ] {
        let mut world = ClientWorld::default();
        world.carry_as(dialect);
        enter(&mut world, 5, Some(0));
        connection(&mut world, true, false);
        for (session_id, event) in [(4, 9), (5, 0), (5, 8), (5, 0x1_0009)] {
            game(
                &mut world,
                WorldEvent::ProfileTypeInvalidated(eq_network_game::stamp::Admitted {
                    session_id,
                    event,
                }),
            );
            assert_eq!(world.player().unwrap().titanium_profile_type, Some(0));
        }
        game(
            &mut world,
            WorldEvent::Appearance {
                spawn_id: 9,
                change: eq_network_game::appearance::AppearanceChange::Size(6.0),
            },
        );
        assert_eq!(world.player().unwrap().titanium_profile_type, Some(0));
        game(
            &mut world,
            WorldEvent::ProfileTypeInvalidated(eq_network_game::stamp::Admitted {
                session_id: 5,
                event: 9,
            }),
        );
        assert_eq!(
            world.player().unwrap().titanium_profile_type,
            if dialect == crate::GameDialect::Titanium {
                None
            } else {
                Some(0)
            }
        );
        enter(&mut world, 6, Some(0));
        connection(&mut world, true, false);
        game(
            &mut world,
            WorldEvent::ProfileTypeInvalidated(eq_network_game::stamp::Admitted {
                session_id: 5,
                event: 9,
            }),
        );
        assert_eq!(world.player().unwrap().titanium_profile_type, Some(0));
    }
}
