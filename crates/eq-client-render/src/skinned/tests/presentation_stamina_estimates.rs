//! Numeric UI estimates never become profile, HP or gameplay authority.
use super::landings::{caster, fixture, land, row};
use super::*;

#[test]
fn incomplete_aa_keeps_only_selected_known_rank_contributions() {
    let names = SpellNames::default();
    let mut online = fixture();
    aa(
        &mut online,
        vec![Update::Selections(Some(vec![
            Selection { id: 42, value: 99 },
            Selection { id: 77, value: 99 },
        ]))],
    );
    assert_eq!(shown(&online, &names, 6), "~82");
    aa(
        &mut online,
        vec![Update::Selections(Some(vec![Selection {
            id: 77,
            value: 1,
        }]))],
    );
    assert_eq!(
        shown(&online, &names, 6),
        "~80",
        "unselected definitions are not bonuses"
    );
    aa(&mut online, vec![Update::Selections(Some(Vec::new()))]);
    assert_eq!(shown(&online, &names, 6), "80");
}

#[test]
fn one_unknown_equipped_item_does_not_hide_known_items_aa_or_buffs() {
    let names = SpellNames::parse(&row(279, 8, 101, 15, 5));
    let known = equipped(5, 0);
    let mut unknown = equipped(200, 0);
    unknown.slot = InventorySlot(14);
    unknown.details.slots = 1 << 14;
    let mut augmented = unknown.clone();
    augmented.augments[0] = Some(77);
    let mut unread = InventoryItem::unreadable(unknown.slot, "test");
    unread.details = unknown.details.clone();
    unknown.details.bonuses = None;
    for unknown in [unknown, augmented, unread] {
        let mut online = fixture();
        testing::inventory(
            &mut online,
            InventoryUpdate::Snapshot(vec![known.clone(), unknown]),
        );
        land(&mut online, &names, 279, 9, 4);
        assert_eq!(shown(&online, &names, 6), "~102");
    }
}

#[test]
fn unknown_spell_terms_keep_independently_evaluable_terms_without_raw_landing_fallback() {
    let mut text = row(279, 15, 100, 0, 5)
        .split('^')
        .map(str::to_owned)
        .collect::<Vec<_>>();
    text[21] = "200".into();
    text[71] = "9999".into();
    text[87] = "159".into();
    let names = SpellNames::parse(&text.join("^"));
    let mut online = fixture();
    land(&mut online, &names, 279, 9, 4);
    assert_eq!(shown(&online, &names, 6), "~97");
    let mut unresolved = fixture();
    caster(&mut unresolved, 9, 55, None);
    land(&mut unresolved, &names, 279, 9, 4);
    assert_eq!(shown(&unresolved, &names, 6), "~82");
}

#[test]
fn estimates_exclude_ineligible_and_non_equipment_items() {
    let names = SpellNames::default();
    let mut online = fixture();
    let mut wrong_class = equipped(100, 0);
    wrong_class.details.classes = 1 << 1;
    let mut carried = equipped(100, 0);
    carried.slot = InventorySlot(24);
    carried.rules.item_type = 0;
    testing::inventory(
        &mut online,
        InventoryUpdate::Snapshot(vec![wrong_class, carried]),
    );
    aa(&mut online, vec![Update::Unknown]);
    assert_eq!(shown(&online, &names, 6), "~80");
}

#[test]
fn absent_inventory_and_intoxication_do_not_blank_or_invent_the_missing_terms() {
    let names = SpellNames::default();
    let mut online = fixture();
    let mut player = online.world().player().unwrap().clone();
    player.intoxication = None;
    testing::admit(&mut online, 2, player);
    assert_eq!(shown(&online, &names, 6), "~80");
    let mut player = online.world().player().unwrap().clone();
    player.base_attributes = None;
    testing::admit(&mut online, 3, player);
    assert_eq!(
        shown(&online, &names, 6),
        "~1",
        "only the native floor is available"
    );
}

#[test]
fn unknown_food_preserves_known_direct_food_without_promoting_its_worn_effect() {
    let names = SpellNames::default();
    let mut online = fixture();
    let mut food = equipped(3, 0);
    food.slot = InventorySlot(22);
    food.rules.item_type = 14;
    food.details.equipment.as_mut().unwrap().worn = Some(eq_client_core::items::WornEffect {
        effect_type: 2,
        spell_id: 9999,
        level: 55,
        level2: 0,
    });
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![food]));
    assert_eq!(shown(&online, &names, 6), "~85");
}

#[test]
fn pending_equipment_does_not_turn_a_projected_stat_into_a_known_bonus() {
    let names = SpellNames::default();
    let mut online = fixture();
    let item = equipped(5, 0);
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item.clone()]));
    assert_eq!(shown(&online, &names, 6), "87");
    testing::inventory(&mut online, InventoryUpdate::Prediction(Vec::new()));
    assert_eq!(shown(&online, &names, 6), "~82");
}

#[test]
fn unknown_stat_inputs_leave_hp_labels_and_profile_unchanged() {
    let names = SpellNames::default();
    let mut online = fixture();
    testing::news(
        &mut online,
        [WorldEvent::HitPoints {
            spawn_id: 7,
            current: 1685,
            maximum: 1685,
            items: ItemHitPoints::LeftOut,
        }],
    );
    aa(&mut online, vec![Update::Unknown]);
    assert_eq!(shown(&online, &names, 6), "~80");
    assert_eq!(shown(&online, &names, 17), "1685");
    assert_eq!(shown(&online, &names, 18), "1685");
    assert_eq!(
        online
            .world()
            .player()
            .unwrap()
            .base_attributes
            .unwrap()
            .stamina,
        80
    );
}
