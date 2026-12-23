use super::*;

#[test]
fn the_filters_names_choose_their_groups_and_all_chooses_none() {
    assert_eq!(
        KeyGroup::named("Spell casting"),
        Some(KeyGroup::SpellCasting)
    );
    assert_eq!(KeyGroup::named("Hotbar 1"), Some(KeyGroup::Hotbar(1)));
    assert_eq!(KeyGroup::named("All"), None);
    // The key list keeps every act under one of the filter's groups.
    let keys = KeyMap::default();
    for (act, _) in keys.assignments() {
        let group = act.group();
        assert!(!act.command().is_empty(), "{act:?}");
        assert!(
            [
                "Movement",
                "Commands",
                "Spell casting",
                "Target",
                "Camera",
                "Chat",
                "UI",
                "Hotbar 1",
            ]
            .iter()
            .any(|name| KeyGroup::named(name) == Some(group)),
            "{act:?}"
        );
    }
}
