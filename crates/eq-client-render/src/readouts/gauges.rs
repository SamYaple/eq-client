//! What a gauge draws besides a level, by the original's numbering. Its value
//! function (0x5598bc) has a code for each, which its drawing (0x5049fe) reads.
use eq_client_core::{SpawnKind, world::ClientWorld};
use std::time::Instant;

/// How much of a gauge is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reading {
    /// None of it, not even its background (the program's -1).
    Nothing,
    /// Its background, its ends and its words, as over a corpse or without a
    /// pet (-3).
    NoLevel,
    /// All of it, with a full bar in dark red: a group member who is in
    /// another zone (-2).
    Away,
    /// All of it, filled as far as its level.
    Level,
}

/// What this gauge reads now. `estimate` is the player's most mana and
/// endurance, as the resource bars take it.
pub(crate) fn reading(
    world: &ClientWorld,
    estimate: Option<(u32, u32)>,
    kind: u32,
    now: Instant,
) -> Reading {
    let present = |there: bool, without: Reading| if there { Reading::Level } else { without };
    match kind {
        2 => present(
            estimate.is_some_and(|(mana, _)| mana > 0) || !lacks_mana(world),
            Reading::Nothing,
        ),
        6 => match world.target().selected {
            None => Reading::Nothing,
            Some(id) => present(!is_corpse(world, id), Reading::NoLevel),
        },
        7 => present(super::cast(world, now).is_some(), Reading::Nothing),
        11..=15 => match world.group_place((kind - 11) as usize) {
            None => Reading::Nothing,
            Some(name) => present(world.group_member(name).is_some(), Reading::Away),
        },
        16 => present(world.pet().is_some(), Reading::NoLevel),
        17..=21 => present(
            world.group_pet((kind - 17) as usize).is_some(),
            Reading::NoLevel,
        ),
        _ => Reading::Level,
    }
}

/// Whether the player's class never has mana: warriors, monks, rogues and the
/// classes from berserkers on.
fn lacks_mana(world: &ClientWorld) -> bool {
    world
        .player()
        .and_then(|player| player.class)
        .is_some_and(|class| matches!(class, 1 | 7 | 9 | 16..))
}

fn is_corpse(world: &ClientWorld, id: u16) -> bool {
    world.spawn(id).is_some_and(|spawn| {
        matches!(
            spawn.state.kind,
            SpawnKind::PlayerCorpse | SpawnKind::NpcCorpse
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::{OnlineState, testing};
    use eq_client_core::{SpellUpdate, WorldEvent, group::GroupUpdate};

    fn read(state: &OnlineState, kind: u32) -> Reading {
        reading(state.world(), Some((0, 100)), kind, Instant::now())
    }

    #[test]
    fn a_gauge_without_a_value_is_not_drawn() {
        let mut state = OnlineState::new(true);
        testing::admit(&mut state, 1, testing::player(7));
        for kind in [6, 7, 11, 15] {
            assert_eq!(read(&state, kind), Reading::Nothing, "{kind}");
        }
        for kind in [16, 17, 21] {
            assert_eq!(read(&state, kind), Reading::NoLevel, "{kind}");
        }
        testing::news(
            &mut state,
            [WorldEvent::Spell(SpellUpdate::Began {
                caster_id: 7,
                spell_id: 14,
                duration_ms: 60_000,
            })],
        );
        assert_eq!(read(&state, 7), Reading::Level);
        // Every other gauge shows its level.
        for kind in [1, 3, 4, 5, 8] {
            assert_eq!(read(&state, kind), Reading::Level, "{kind}");
        }
    }

    #[test]
    fn only_a_class_that_can_have_mana_has_the_mana_bar() {
        for (class, wanted) in [
            (9, Reading::Nothing),
            (1, Reading::Nothing),
            (2, Reading::Level),
        ] {
            let mut state = OnlineState::new(true);
            let mut player = testing::player(7);
            player.class = Some(class);
            testing::admit(&mut state, 1, player);
            assert_eq!(read(&state, 2), wanted, "{class}");
            let some = reading(state.world(), Some((50, 0)), 2, Instant::now());
            assert_eq!(some, Reading::Level, "{class}");
        }
    }

    #[test]
    fn a_corpse_and_a_member_in_another_zone_have_no_level() {
        let mut state = OnlineState::new(true);
        testing::admit(&mut state, 1, testing::player(7));
        for (id, kind) in [
            (8, SpawnKind::Npc),
            (9, SpawnKind::NpcCorpse),
            (10, SpawnKind::Player),
        ] {
            let mut spawn = testing::pet(id, 7);
            spawn.name = format!("Friend{id}");
            spawn.kind = kind;
            spawn.pet_owner = None;
            testing::spawn_entry(&mut state, id, spawn);
        }
        testing::news(
            &mut state,
            [WorldEvent::Group(GroupUpdate::Members {
                leader: "Friend10".into(),
                members: vec!["Friend10".into(), "Other".into()],
            })],
        );
        assert_eq!(read(&state, 11), Reading::Level);
        assert_eq!(read(&state, 12), Reading::Away);
        assert_eq!(read(&state, 13), Reading::Nothing);
        assert_eq!(read(&state, 17), Reading::NoLevel);
        testing::spawn_entry(&mut state, 11, testing::pet(11, 7));
        testing::spawn_entry(&mut state, 12, testing::pet(12, 10));
        assert_eq!(read(&state, 16), Reading::Level);
        assert_eq!(read(&state, 17), Reading::Level);
        state.select_target(Some(8));
        assert_eq!(read(&state, 6), Reading::Level);
        state.select_target(Some(9));
        assert_eq!(read(&state, 6), Reading::NoLevel);
    }
}
