use crate::online::{OnlineState, testing};
use crate::spellbook::SpellNames;
use eq_client_core::{
    BaseAttributes, GameDialect, ItemHitPoints, WorldEvent,
    alternate_advancement::{AdvancementAnswer, Effect, Rank, Selection, Update},
    inventory::{InventoryItem, InventorySlot, InventoryUpdate},
    stamp::Admitted,
};

fn aa(online: &mut OnlineState, updates: Vec<Update>) {
    testing::news(
        online,
        [WorldEvent::AdvancementAnswer(Admitted {
            session_id: 1,
            event: AdvancementAnswer::Updated { updates },
        })],
    );
}

fn rank(value: i32, limit: i32) -> Rank {
    Rank {
        id: 42,
        required_level: 51,
        classes: 1 << 3,
        sequence: 42,
        rank: 1,
        hotkey_sid: 0,
        hotkey_sid2: 0,
        title_sid: 0,
        desc_sid: 0,
        cost: 1,
        prereq_skill: 0,
        prereq_minpoints: 0,
        kind: 0,
        spellid: -1,
        spell_type: 0,
        spell_refresh: 0,
        max_level: 1,
        last_id: -1,
        next_id: -1,
        cost2: 0,
        effects: vec![Effect {
            id: 7,
            value,
            limit,
            slot: 1,
        }],
    }
}

fn state(stamina: i32, level: u8, drunk: u32) -> OnlineState {
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.level = level;
    player.class = Some(3);
    player.intoxication = Some(drunk);
    player.base_attributes = Some(BaseAttributes {
        stamina,
        ..Default::default()
    });
    testing::admit(&mut online, 1, player);
    testing::inventory(&mut online, InventoryUpdate::Snapshot(Vec::new()));
    testing::buffs(&mut online, std::collections::BTreeMap::default());
    aa(&mut online, vec![Update::Selections(Some(Vec::new()))]);
    online
}

fn shown(online: &OnlineState, names: &SpellNames, kind: u32) -> String {
    super::label_text(online.world(), None, None, kind, names)
}

fn equipped(stamina: i32, hp: i32) -> InventoryItem {
    let mut item = crate::preview::items().remove(0);
    item.slot = InventorySlot(13);
    item.bag_slots = 0;
    item.details.slots = 1 << 13;
    item.details.classes = u32::MAX;
    item.details.races = u32::MAX;
    item.details.bonuses = Some(eq_client_core::ItemBonuses {
        stamina,
        hit_points: hp,
        ..Default::default()
    });
    item.details.equipment = Some(eq_client_core::EquipmentRules {
        required_level: 0,
        recommended_level: 0,
        worn: None,
    });
    item
}

#[test]
fn inventory_stamina_uses_received_aa_effects_once_and_rechecks_their_identity() {
    let mut online = state(80, 55, 0);
    let names = SpellNames::default();
    assert_eq!(shown(&online, &names, 6), "80");
    aa(
        &mut online,
        vec![Update::Selections(Some(vec![Selection {
            id: 42,
            value: 99,
        }]))],
    );
    assert_eq!(
        shown(&online, &names, 6),
        "~80",
        "missing selected definition is not silently zero AA"
    );
    aa(
        &mut online,
        vec![Update::Definition {
            id: 42,
            rank: Some(rank(2, 0)),
        }],
    );
    assert_eq!(
        shown(&online, &names, 6),
        "82",
        "selection value does not multiply an exact rank"
    );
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
    let mut wrong_class = rank(2, 0);
    wrong_class.classes = 1 << 2;
    aa(
        &mut online,
        vec![Update::Definition {
            id: 42,
            rank: Some(wrong_class),
        }],
    );
    assert_eq!(shown(&online, &names, 6), "80");
    aa(&mut online, vec![Update::Selections(Some(Vec::new()))]);
    assert_eq!(shown(&online, &names, 6), "80");
    testing::connect(&mut online, false);
    assert_eq!(shown(&online, &names, 6), "~80");
}

#[test]
fn inventory_stamina_combines_equipment_drunk_and_native_level_caps() {
    let names = SpellNames::default();
    for (base, level, drunk, item, expected) in [
        (80, 55, 0, 5, "85"),
        (80, 55, 55, 0, "80"),
        (80, 55, 56, 0, "81"),
        (254, 60, 0, 5, "255"),
        (254, 61, 0, 10, "260"),
        (-20, 55, 0, 0, "1"),
    ] {
        let mut online = state(base, level, drunk);
        testing::inventory(
            &mut online,
            InventoryUpdate::Snapshot(vec![equipped(item, 0)]),
        );
        assert_eq!(shown(&online, &names, 6), expected);
    }
    let mut online = state(255, 61, 0);
    let mut cap = rank(10, 1);
    cap.effects[0].id = 262;
    aa(
        &mut online,
        vec![
            Update::Selections(Some(vec![Selection { id: 42, value: 1 }])),
            Update::Definition {
                id: 42,
                rank: Some(cap),
            },
        ],
    );
    testing::inventory(
        &mut online,
        InventoryUpdate::Snapshot(vec![equipped(20, 0)]),
    );
    assert_eq!(shown(&online, &names, 6), "270");
}

#[test]
fn inventory_hp_labels_retain_reported_maximum_through_aa_and_resource_updates() {
    for item_hp in [0, 200] {
        let mut online = state(80, 55, 0);
        let names = SpellNames::default();
        testing::inventory(
            &mut online,
            InventoryUpdate::Snapshot(vec![equipped(0, item_hp)]),
        );
        for current in [1685, 0, -3, 1685] {
            testing::news(
                &mut online,
                [WorldEvent::HitPoints {
                    spawn_id: 7,
                    current: current - item_hp,
                    maximum: 1685 - item_hp,
                    items: ItemHitPoints::LeftOut,
                }],
            );
            aa(
                &mut online,
                vec![
                    Update::Selections(Some(vec![Selection { id: 42, value: 1 }])),
                    Update::Definition {
                        id: 42,
                        rank: Some(rank(2, 0)),
                    },
                ],
            );
            testing::resources(&mut online, 1237, 1155);
            assert_eq!(shown(&online, &names, 17), current.to_string());
            assert_eq!(shown(&online, &names, 18), "1685");
            assert_eq!(shown(&online, &names, 6), "82");
        }
    }
}

fn spell_names(effect: u32, amount: i32, formula: u32) -> SpellNames {
    let mut fields = vec!["0".to_owned(); 210];
    fields[0] = "43".into();
    fields[1] = "Synthetic stat effect".into();
    for id in &mut fields[86..98] {
        *id = "254".into();
    }
    fields[20] = amount.to_string();
    fields[70] = formula.to_string();
    fields[86] = effect.to_string();
    SpellNames::parse(&fields.join("^"))
}

#[test]
fn inventory_stamina_uses_received_buff_membership_and_worn_effects() {
    let mut online = state(80, 55, 0);
    let names = spell_names(159, 5, 100);
    let mut item = equipped(3, 0);
    item.details.equipment.as_mut().unwrap().worn = Some(eq_client_core::items::WornEffect {
        effect_type: 2,
        spell_id: 43,
        level: 55,
        level2: 0,
    });
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item]));
    let buff = eq_client_core::Buff {
        spell_id: 43,
        caster_level: 55,
        bard_modifier: 10,
        effect_type: 2,
        duration_ticks: 10,
        counters: 0,
        caster_id: 7,
    };
    testing::buffs(&mut online, [(0, buff.clone())].into());
    assert_eq!(shown(&online, &names, 6), "93");
    testing::buffs(
        &mut online,
        [(
            0,
            eq_client_core::Buff {
                effect_type: 4,
                ..buff
            },
        )]
        .into(),
    );
    assert_eq!(shown(&online, &names, 6), "83");
    testing::buffs(&mut online, std::collections::BTreeMap::default());
    assert_eq!(shown(&online, &names, 6), "88");
    assert_eq!(shown(&online, &spell_names(7, 5, 9999), 6), "~83");
}

#[test]
fn other_dialects_keep_base_stamina_and_titanium_requires_current_inputs() {
    let names = SpellNames::default();
    let mut online = state(80, 55, 0);
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![equipped(5, 0)]));
    assert_eq!(shown(&online, &names, 6), "85");
    for generation in [GameDialect::EqMac, GameDialect::Rof2] {
        let mut world = eq_client_core::world::ClientWorld::default();
        world.carry_as(generation);
        let mut other = OnlineState::new(true);
        testing::set_world(&mut other, world);
        let player = online.world().player().unwrap().clone();
        testing::admit(&mut other, 1, player);
        assert_eq!(shown(&other, &names, 6), "80");
    }
    aa(&mut online, vec![Update::Unknown]);
    assert_eq!(shown(&online, &names, 6), "~85");
}

#[path = "presentation_stamina_landings.rs"]
mod landings;

#[path = "presentation_stamina_estimates.rs"]
mod estimates;

#[path = "presentation_stamina_self_landing.rs"]
mod self_landing;

#[path = "presentation_attributes.rs"]
mod attributes;
