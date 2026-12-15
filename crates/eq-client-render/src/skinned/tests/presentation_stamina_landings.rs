//! Real landing/catalog/slot-update routes; no fabricated received membership.
use super::*;
use eq_client_core::{
    Buff, BuffUpdate, SpellEffect,
    buffs::{Applies, NoSlot, cancel},
};
use std::time::Instant;

pub(super) fn row(id: u16, base: i32, formula: u32, maximum: i32, target: u32) -> String {
    let mut fields = vec!["0".to_owned(); 210];
    fields[0] = id.to_string();
    fields[1] = "Synthetic stamina landing".into();
    fields[16] = "3".into();
    fields[17] = "360".into();
    fields[20] = base.to_string();
    fields[44] = maximum.to_string();
    fields[70] = formula.to_string();
    fields[83] = "1".into();
    for value in &mut fields[86..98] {
        *value = "254".into();
    }
    fields[86] = "7".into();
    fields[98] = target.to_string();
    for value in &mut fields[104..120] {
        *value = "255".into();
    }
    fields[106] = "1".into();
    fields.join("^")
}

pub(super) fn caster(online: &mut OnlineState, id: u16, level: u8, class: Option<u8>) {
    let player = online.world().player().unwrap().clone();
    testing::spawns(
        online,
        vec![eq_client_core::SpawnState {
            spawn_id: id,
            class,
            level,
            name: "Synthetic caster".into(),
            kind: eq_client_core::SpawnKind::Player,
            body_type: None,
            race: player.race,
            gender: player.gender,
            position: player.position,
            velocity: [0.0; 3],
            forward: 0.0,
            walk_speed: player.walk_speed,
            run_speed: player.run_speed,
            size: player.size,
            invisible: false,
            appearance: player.appearance,
            listing: player.listing,
            name_parts: player.name_parts,
            pet_owner: None,
            hp_percent: None,
            posture: player.posture,
        }],
    );
}

pub(super) fn fixture() -> OnlineState {
    let mut online = state(80, 55, 0);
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
    testing::news(&mut online, [WorldEvent::BuffSnapshot(vec![None; 25])]);
    caster(&mut online, 9, 55, Some(3));
    online
}

pub(super) fn land(
    online: &mut OnlineState,
    names: &SpellNames,
    spell_id: u16,
    caster_id: u16,
    flag: u8,
) {
    testing::news_with(
        online,
        [WorldEvent::SpellEffect(SpellEffect {
            spell_id,
            caster_id,
            target_id: 7,
            effect_flag: flag,
            // Native numeric records use the caster spawn and constant modifier10.
            caster_level: 1,
            instrument_modifier: 37,
            spell_level: 1,
            push: None,
        })],
        names,
    );
}

fn update(online: &mut OnlineState, applies: Applies, slot: u32, id: u32, buff: Option<Buff>) {
    testing::news(
        online,
        [WorldEvent::Buff(BuffUpdate {
            applies,
            entity_id: 7,
            slot,
            spell_id: id,
            record_type: buff.as_ref().map_or(2, |record| record.effect_type),
            buff,
        })],
    );
}

#[test]
fn landed_279_updates_inventory_stamina_before_reentry_and_fades_back() {
    let names = SpellNames::parse(&row(279, 8, 101, 15, 5));
    let mut online = fixture();
    assert_eq!(shown(&online, &names, 6), "82");
    land(&mut online, &names, 279, 9, 4);
    assert_eq!(online.world().buffs().slots().unwrap().len(), 0);
    assert_eq!(online.world().buffs().slot_of(279), Some(0));
    let record = online.world().buffs().modelled_effect_record(279).unwrap();
    assert_eq!(
        (
            record.caster_level,
            record.bard_modifier,
            record.effect_type
        ),
        (55, 10, 2)
    );
    assert!(
        online
            .world()
            .buffs()
            .received_duration(0, Instant::now())
            .is_none()
    );
    assert_eq!(shown(&online, &names, 6), "97");
    update(&mut online, Applies::FadeBySpell, 0, 279, None);
    assert_eq!(shown(&online, &names, 6), "82");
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

#[test]
fn refresh_keeps_the_native_record_and_counts_the_landing_once() {
    let names = SpellNames::parse(&row(279, 8, 101, 15, 5));
    let mut online = fixture();
    land(&mut online, &names, 279, 9, 4);
    caster(&mut online, 9, 10, Some(3));
    land(&mut online, &names, 279, 9, 4);
    assert_eq!(
        online
            .world()
            .buffs()
            .modelled_effect_record(279)
            .unwrap()
            .caster_level,
        55
    );
    assert_eq!(shown(&online, &names, 6), "97");
    caster(&mut online, 9, 60, Some(3));
    land(&mut online, &names, 279, 9, 4);
    assert_eq!(
        online
            .world()
            .buffs()
            .modelled_effect_record(279)
            .unwrap()
            .caster_level,
        60
    );
    assert_eq!(shown(&online, &names, 6), "97");
}

#[test]
fn a_received_copy_does_not_add_the_same_landing_twice() {
    let names = SpellNames::parse(&row(279, 8, 101, 15, 5));
    let mut online = fixture();
    land(&mut online, &names, 279, 9, 4);
    let record = online
        .world()
        .buffs()
        .modelled_effect_record(279)
        .unwrap()
        .clone();
    update(&mut online, Applies::BySlot, 5, 279, Some(record.clone()));
    assert!(online.world().buffs().modelled_effect_record(279).is_some());
    assert_eq!(shown(&online, &names, 6), "97");
    update(&mut online, Applies::BySlot, 0, 279, Some(record));
    assert!(online.world().buffs().effects().is_empty());
    // The explicit second received slot is separate membership; remove it.
    update(&mut online, Applies::BySlot, 5, u32::MAX, None);
    assert_eq!(shown(&online, &names, 6), "97");
}

#[test]
fn a_superseding_landing_and_late_old_fade_do_not_retain_the_old_bonus() {
    let names = SpellNames::parse(&format!(
        "{}\n{}",
        row(279, 8, 101, 15, 5),
        row(280, 20, 100, 0, 5)
    ));
    let mut online = fixture();
    land(&mut online, &names, 279, 9, 4);
    land(&mut online, &names, 280, 9, 4);
    assert!(!online.world().buffs().effects().contains_key(&279));
    assert_eq!(online.world().buffs().slot_of(280), Some(0));
    assert_eq!(shown(&online, &names, 6), "102");
    update(&mut online, Applies::FadeBySpell, 0, 279, None);
    assert_eq!(shown(&online, &names, 6), "102");
    update(&mut online, Applies::FadeBySpell, 0, 280, None);
    assert_eq!(shown(&online, &names, 6), "82");
}

#[test]
fn pending_and_ambiguous_observations_do_not_invent_a_stamina_total() {
    let names = SpellNames::parse(&row(279, 8, 101, 15, 5));
    let mut online = fixture();
    land(&mut online, &names, 279, 9, 0);
    assert_eq!(shown(&online, &names, 6), "82");
    land(&mut online, &names, 279, 9, 4);
    for progress in [cancel::Progress::Submitted, cancel::Progress::Unresolved] {
        testing::news(
            &mut online,
            [WorldEvent::BuffCancellation(cancel::Update {
                session_id: 1,
                revision: 1,
                slot: 0,
                spell_id: 279,
                progress,
            })],
        );
        assert_eq!(shown(&online, &names, 6), "97");
    }
    let mut unknown = fixture();
    caster(&mut unknown, 9, 55, None);
    land(&mut unknown, &names, 279, 9, 4);
    assert!(
        unknown
            .world()
            .buffs()
            .modelled_effect_record(279)
            .is_none()
    );
    assert_eq!(shown(&unknown, &names, 6), "~82");
    let mut blocked = fixture();
    land(&mut blocked, &names, 9999, 9, 4);
    land(&mut blocked, &names, 279, 9, 4);
    assert_eq!(
        blocked.world().buffs().unplaced_reason(279),
        Some(NoSlot::OccupancyUnknown)
    );
    assert_eq!(shown(&blocked, &names, 6), "~82");
}

#[test]
fn modelled_reverse_and_unknown_formula_records_keep_their_existing_semantics() {
    let mut online = fixture();
    caster(&mut online, 7, 55, Some(3));
    let names = SpellNames::parse(&row(279, 15, 100, 0, 13));
    land(&mut online, &names, 279, 7, 4);
    assert_eq!(
        online
            .world()
            .buffs()
            .modelled_effect_record(279)
            .unwrap()
            .effect_type,
        4
    );
    assert_eq!(shown(&online, &names, 6), "67");
    let mut unknown = fixture();
    let unknown_formula = SpellNames::parse(&row(279, 15, 9999, 0, 5));
    land(&mut unknown, &unknown_formula, 279, 9, 4);
    assert_eq!(shown(&unknown, &unknown_formula, 6), "~82");
}

#[test]
fn a_new_admission_cannot_retain_the_previous_landings_bonus() {
    let names = SpellNames::parse(&row(279, 8, 101, 15, 5));
    let mut online = fixture();
    land(&mut online, &names, 279, 9, 4);
    assert_eq!(shown(&online, &names, 6), "97");
    let player = online.world().player().unwrap().clone();
    testing::admit(&mut online, 2, player);
    assert!(online.world().buffs().effects().is_empty());
    testing::inventory(&mut online, InventoryUpdate::Snapshot(Vec::new()));
    testing::news(&mut online, [WorldEvent::BuffSnapshot(vec![None; 25])]);
    assert_eq!(
        shown(&online, &names, 6),
        "~80",
        "AA from the old admission is not current"
    );
    testing::news(
        &mut online,
        [WorldEvent::AdvancementAnswer(Admitted {
            session_id: 2,
            event: AdvancementAnswer::Updated {
                updates: vec![
                    Update::Selections(Some(vec![Selection { id: 42, value: 1 }])),
                    Update::Definition {
                        id: 42,
                        rank: Some(rank(2, 0)),
                    },
                ],
            },
        })],
    );
    assert_eq!(shown(&online, &names, 6), "82");
}
