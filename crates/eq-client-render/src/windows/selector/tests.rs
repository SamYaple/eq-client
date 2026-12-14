use super::*;
use crate::online::{
    OnlineState,
    testing::{admit, generation, news, player},
};
use eq_client_core::GameDialect;
use eq_client_core::{WorldEvent, rules::Expansions};

fn state(dialect: GameDialect, class: Option<u32>) -> OnlineState {
    let mut state = OnlineState::new(true);
    generation(&mut state, dialect);
    let mut own = player(7);
    own.class = class;
    admit(&mut state, 11, own);
    state
}

#[test]
fn selector_guild_needs_only_the_fifth_reported_titanium_expansion() {
    let mut state = state(GameDialect::Titanium, Some(1));
    assert!(!Gate::Guild.offered(state.world()));
    for (mask, enabled) in [
        (3, false),
        (15, false),
        (16, true),
        (32, false),
        (u32::MAX, true),
    ] {
        news(&mut state, [WorldEvent::Expansions(Expansions(mask))]);
        assert_eq!(Gate::Guild.offered(state.world()), enabled, "{mask}");
    }
}

#[test]
fn selector_combat_skills_uses_the_native_class_table_even_without_any_disciplines() {
    for class in (0..=17).map(Some).chain([None]) {
        let state = state(GameDialect::Titanium, class);
        assert_eq!(
            Gate::CombatSkills.offered(state.world()),
            matches!(class, Some(1 | 3..=5 | 7..=9 | 15..=16)),
            "{class:?}"
        );
    }
}

#[test]
fn selector_windows_preserve_other_generations_and_refuse_an_absent_character() {
    for dialect in [GameDialect::EqMac, GameDialect::Rof2] {
        let state = state(dialect, Some(12));
        assert!(Gate::Guild.offered(state.world()));
        assert!(Gate::CombatSkills.offered(state.world()));
    }
    let empty = OnlineState::new(true);
    assert!(!Gate::Guild.offered(empty.world()));
    assert!(!Gate::CombatSkills.offered(empty.world()));
    assert!(allowed(WindowId::Inventory, empty.world()));
}
