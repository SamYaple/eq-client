use super::*;
use crate::online::{OnlineState, testing};
use eq_client_core::{
    BaseAttributes, EquipmentRules, GameDialect, ItemBonuses, WorldEvent,
    inventory::{InventorySlot, InventoryUpdate},
};

/// One chosen ability, which adds 2 to strength.
fn innate_strength() -> WorldEvent {
    use eq_client_core::alternate_advancement::{
        AdvancementAnswer, Effect, Rank, Selection, Update,
    };
    let rank = Rank {
        id: 42,
        required_level: 1,
        classes: u32::MAX,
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
            id: 4,
            value: 2,
            limit: 0,
            slot: 1,
        }],
    };
    WorldEvent::AdvancementAnswer(eq_client_core::stamp::Admitted {
        session_id: 7,
        event: AdvancementAnswer::Updated {
            updates: vec![
                Update::Selections(Some(vec![Selection { id: 42, value: 1 }])),
                Update::Definition {
                    id: 42,
                    rank: Some(rank),
                },
            ],
        },
    })
}

#[test]
fn inventory_weight_labels_expose_pending_load_without_fabricating_capacity() {
    let mut online = OnlineState::new(true);
    testing::generation(&mut online, GameDialect::Titanium);
    let mut player = testing::player(1);
    player.base_attributes = Some(BaseAttributes {
        strength: 80,
        ..BaseAttributes::default()
    });
    testing::admit(&mut online, 7, player);
    testing::empty_carried_coins(&mut online);
    testing::news(&mut online, [WorldEvent::BuffSnapshot(Vec::new())]);
    let mut stack = crate::preview::items()
        .into_iter()
        .find(|item| item.details.id == 1)
        .unwrap();
    stack.slot = InventorySlot::CURSOR;
    stack.details.slots = 0;
    stack.details.weight_tenths = 100;
    stack.details.bonuses = Some(ItemBonuses::default());
    stack.details.equipment = Some(EquipmentRules::default());
    stack.stack_count = Some(2);
    stack.rules.stack_size = 20;
    let mut bag = stack.clone();
    bag.slot = InventorySlot(22);
    bag.details.id = 9999;
    bag.details.weight_tenths = 10;
    bag.stack_count = None;
    bag.bag_slots = 2;
    bag.rules.bag_weight_reduction = 50;
    let mut into = stack.clone();
    into.slot = InventorySlot(251);
    into.stack_count = Some(3);
    testing::inventory(
        &mut online,
        InventoryUpdate::Snapshot(vec![bag.clone(), stack, into.clone()]),
    );
    let names = crate::spellbook::SpellNames::default();
    let load = crate::speed::display_load(online.world(), &names);
    assert_eq!(label_text(online.world(), None, load, 24, &names), "16");
    into.stack_count = Some(5);
    testing::inventory(&mut online, InventoryUpdate::Prediction(vec![bag, into]));
    let load = crate::speed::display_load(online.world(), &names);
    assert!(load.unwrap().forecasted);
    assert_eq!(label_text(online.world(), None, load, 24, &names), "6");
    assert_eq!(label_text(online.world(), None, load, 25, &names), "80");
    // The limit counts the strength of an alternate ability, as STR does.
    assert_eq!(label_text(online.world(), None, None, 5, &names), "~80");
    testing::news(&mut online, [innate_strength()]);
    let load = crate::speed::display_load(online.world(), &names);
    assert_eq!(label_text(online.world(), None, load, 25, &names), "82");
    assert_eq!(label_text(online.world(), None, None, 5, &names), "~82");
    assert!(online.world().movement_weight().is_err());
    testing::inventory(&mut online, InventoryUpdate::Invalidated);
    let load = crate::speed::display_load(online.world(), &names);
    assert_eq!(label_text(online.world(), None, load, 24, &names), "");
    assert_eq!(label_text(online.world(), None, load, 25, &names), "");
}
