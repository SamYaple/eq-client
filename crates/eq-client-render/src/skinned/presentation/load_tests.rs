use super::*;
use crate::online::{OnlineState, testing};
use eq_client_core::{
    BaseAttributes, EquipmentRules, GameDialect, ItemBonuses, WorldEvent,
    inventory::{InventorySlot, InventoryUpdate},
};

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
    assert_eq!(label_text(online.world(), None, load, 24, &names), "~6");
    assert_eq!(label_text(online.world(), None, load, 25, &names), "80");
    assert!(online.world().movement_weight().is_err());
    testing::inventory(&mut online, InventoryUpdate::Invalidated);
    let load = crate::speed::display_load(online.world(), &names);
    assert_eq!(label_text(online.world(), None, load, 24, &names), "");
    assert_eq!(label_text(online.world(), None, load, 25, &names), "");
}
