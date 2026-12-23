//! The own player need not be duplicated in the remote spawn map.
use super::landings::{land, row};
use super::{aa, shown};
use crate::online::{OnlineState, testing};
use crate::spellbook::SpellNames;
use eq_client_core::alternate_advancement::Update;
use eq_client_core::inventory::InventoryUpdate;
use eq_client_core::{BaseAttributes, BuffUpdate, SpellEffect, WorldEvent, buffs::Applies};

fn self_caster(class: Option<u32>, level: u8) -> OnlineState {
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.class = class;
    player.level = level;
    player.intoxication = Some(0);
    player.base_attributes = Some(BaseAttributes {
        stamina: 84,
        ..BaseAttributes::default()
    });
    testing::admit(&mut online, 1, player);
    testing::inventory(&mut online, InventoryUpdate::Snapshot(Vec::new()));
    testing::news(&mut online, [WorldEvent::BuffSnapshot(vec![None; 25])]);
    aa(&mut online, vec![Update::Selections(Some(Vec::new()))]);
    online
}

#[test]
fn self_landing_uses_the_admitted_non_bard_level_without_a_remote_spawn_copy() {
    let names = SpellNames::parse(&row(279, 8, 101, 15, 5));
    let mut online = self_caster(Some(3), 55);
    assert!(online.world().spawn(7).is_none());
    assert_eq!(shown(&online, &names, 6), "84");
    land(&mut online, &names, 279, 7, 0);
    assert_eq!(shown(&online, &names, 6), "84");
    // The common fixture deliberately supplies action level1/modifier37;
    // neither may replace known profile level55/native modifier10.
    land(&mut online, &names, 279, 7, 4);
    let tracker = online.world().buffs();
    assert_eq!(tracker.slots().unwrap().len(), 0);
    let record = tracker.modelled_effect_record(279).unwrap();
    assert_eq!(
        (
            record.caster_level,
            record.bard_modifier,
            record.effect_type
        ),
        (55, 10, 2)
    );
    assert_eq!(record.duration_ticks, 0);
    assert_eq!(shown(&online, &names, 6), "99");
    assert_eq!(
        online
            .world()
            .player()
            .unwrap()
            .base_attributes
            .unwrap()
            .stamina,
        84
    );
}

#[test]
fn self_refresh_received_copy_and_fade_keep_one_stamina_contribution() {
    let names = SpellNames::parse(&row(279, 8, 101, 15, 5));
    let mut online = self_caster(Some(3), 55);
    land(&mut online, &names, 279, 7, 4);
    land(&mut online, &names, 279, 7, 4);
    assert_eq!(shown(&online, &names, 6), "99");
    let record = online
        .world()
        .buffs()
        .modelled_effect_record(279)
        .unwrap()
        .clone();
    testing::news(
        &mut online,
        [WorldEvent::Buff(BuffUpdate {
            applies: Applies::BySlot,
            entity_id: 7,
            slot: 0,
            spell_id: 279,
            record_type: record.effect_type,
            buff: Some(record),
        })],
    );
    assert_eq!(shown(&online, &names, 6), "99");
    testing::news(
        &mut online,
        [WorldEvent::Buff(BuffUpdate {
            applies: Applies::FadeBySpell,
            entity_id: 7,
            slot: 0,
            spell_id: 279,
            record_type: 2,
            buff: None,
        })],
    );
    assert_eq!(shown(&online, &names, 6), "84");
}

#[test]
fn unknown_self_class_level_and_bard_adjustments_keep_the_estimate_marker() {
    let names = SpellNames::parse(&row(279, 8, 101, 15, 5));
    for (class, level) in [(None, 55), (Some(8), 55), (Some(3), 0)] {
        let mut online = self_caster(class, level);
        land(&mut online, &names, 279, 7, 4);
        assert!(online.world().buffs().modelled_effect_record(279).is_none());
        assert!(shown(&online, &names, 6).starts_with('~'));
        assert_eq!(online.world().buffs().slots().unwrap().len(), 0);
    }
}

#[test]
fn a_missing_other_caster_cannot_borrow_the_targets_level_or_packet_level() {
    let names = SpellNames::parse(&row(279, 8, 101, 15, 5));
    for caster_id in [0, 999] {
        let mut online = self_caster(Some(3), 55);
        testing::news_with(
            &mut online,
            [WorldEvent::SpellEffect(SpellEffect {
                spell_id: 279,
                caster_id,
                target_id: 7,
                effect_flag: 4,
                caster_level: 55,
                instrument_modifier: 10,
                spell_level: 55,
                push: None,
            })],
            &names,
        );
        assert!(online.world().buffs().modelled_effect_record(279).is_none());
        assert_eq!(shown(&online, &names, 6), "~84");
    }
}
