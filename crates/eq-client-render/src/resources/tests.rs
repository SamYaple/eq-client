use super::*;
use crate::online::testing;
use eq_client_core::{
    BaseAttributes, Buff, BuffUpdate, ItemBonuses, ItemHitPoints, PlayerState, SpellEffect,
    WorldEvent,
    alternate_advancement::{AdvancementAnswer, Effect, Rank, Selection, Update as AaUpdate},
    buffs::Applies,
    inventory::{InventoryItem, InventorySlot, InventoryUpdate},
    stamp::Admitted,
};

fn player() -> PlayerState {
    PlayerState {
        name: "Example".into(),
        titanium_environment: None,
        titanium_profile_type: None,
        titanium_profile_expansions: None,
        titanium_aa_game_master: None,
        base_attributes: Some(BaseAttributes {
            strength: 75,
            stamina: 75,
            dexterity: 75,
            agility: 75,
            intelligence: 75,
            wisdom: 115,
            charisma: 75,
        }),
        deity: None,
        class: Some(2),
        spawn_id: 7,
        race: 1,
        gender: 0,
        level: 1,
        position: eq_client_core::WorldPosition::default(),
        mana: 25,
        endurance: Some(20),
        skills: None,
        practice_points: None,
        languages: None,
        intoxication: Some(0),
        disciplines: None,
        spell_refresh_ms: None,
        memorized_spells: [None; 8],
        size: 0.0,
        walk_speed: 0.0,
        run_speed: 0.0,
        hp_percent: Some(100),
        appearance: eq_client_core::outfit::Appearance::default(),
        listing: eq_client_core::listing::Listing::default(),
        name_parts: eq_client_core::names::NameParts::default(),
        posture: None,
    }
}

/// A player of whom everything is known, with nothing on.
fn known(player: PlayerState) -> OnlineState {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, player);
    testing::empty_carried_coins(&mut online);
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![]));
    testing::news(
        &mut online,
        [
            WorldEvent::BuffSnapshot(vec![None; 25]),
            WorldEvent::HitPoints {
                spawn_id: 7,
                current: 1000,
                maximum: 1000,
                items: ItemHitPoints::LeftOut,
            },
        ],
    );
    abilities(&mut online, AaUpdate::Selections(Some(vec![])));
    online
}

fn abilities(online: &mut OnlineState, update: AaUpdate) {
    testing::news(
        online,
        [WorldEvent::AdvancementAnswer(Admitted {
            session_id: 1,
            event: AdvancementAnswer::Updated {
                updates: vec![update],
            },
        })],
    );
}

/// The maximum mana and endurance, and whether they are marked.
fn shown(online: &OnlineState, names: &SpellNames) -> Option<(u32, u32, bool)> {
    maxima(online.world(), names).map(|maxima| (maxima.mana, maxima.endurance, !maxima.known))
}

/// Spell 42, a buff of ten to wisdom.
fn wisdom() -> SpellNames {
    let mut fields = vec!["0"; 183];
    fields[0] = "42";
    fields[1] = "Synthetic wisdom";
    fields[16] = "3";
    fields[17] = "360";
    fields[20] = "10";
    fields[70] = "100";
    fields[83] = "1";
    fields[86..98].fill("254");
    fields[86] = "9";
    fields[98] = "5";
    SpellNames::parse(&fields.join("^"))
}

fn buff(applies: Applies, buff: Option<Buff>) -> WorldEvent {
    WorldEvent::Buff(BuffUpdate {
        applies,
        record_type: 2,
        entity_id: 7,
        slot: 0,
        spell_id: 42,
        buff,
    })
}

fn worn(slot: i32, bonuses: ItemBonuses, weight_tenths: u32) -> InventoryItem {
    let mut item = crate::preview::items().remove(0);
    item.slot = InventorySlot(slot);
    item.bag_slots = 0;
    item.details.slots = 1 << slot;
    item.details.classes = u32::MAX;
    item.details.races = u32::MAX;
    item.details.bonuses = Some(bonuses);
    item.details.equipment = Some(eq_client_core::EquipmentRules::default());
    item.details.weight_tenths = weight_tenths;
    item
}

#[test]
fn a_buff_in_a_slot_counts_and_one_whose_spell_is_unknown_marks_the_maxima() {
    let mut online = known(player());
    let names = wisdom();
    assert_eq!(shown(&online, &names), Some((25, 20, false)));
    let record = Buff {
        spell_id: 42,
        caster_level: 1,
        effect_type: 2,
        bard_modifier: 10,
        duration_ticks: 10,
        counters: 0,
        caster_id: 7,
    };
    testing::news(&mut online, [buff(Applies::Received, Some(record))]);
    assert_eq!(shown(&online, &names), Some((27, 20, false)));
    assert_eq!(shown(&online, &SpellNames::default()), Some((25, 20, true)));
    // Mana over the maximum, as when a buff ends at full mana, changes nothing.
    testing::news(
        &mut online,
        [WorldEvent::Mana(26), buff(Applies::Received, None)],
    );
    assert_eq!(shown(&online, &names), Some((25, 20, false)));
}

#[test]
fn a_proven_landing_counts_at_once_and_an_unproven_one_marks_the_maxima() {
    let names = wisdom();
    // The caster's level is known, then not.
    for (caster_id, expected) in [(7, (27, 20, false)), (999, (25, 20, true))] {
        let mut online = known(player());
        let landing = WorldEvent::SpellEffect(SpellEffect {
            target_id: 7,
            caster_id,
            caster_level: 1,
            instrument_modifier: 10,
            spell_id: 42,
            spell_level: 1,
            effect_flag: 4,
            push: None,
        });
        testing::news_with(&mut online, [landing], &names);
        let buffs = online.world().buffs();
        assert!(buffs.slots().unwrap().is_empty());
        assert_eq!(buffs.effects().len(), 1);
        assert_eq!(shown(&online, &names), Some(expected));
        testing::news(&mut online, [buff(Applies::FadeBySpell, None)]);
        assert_eq!(shown(&online, &names), Some((25, 20, false)));
    }
}

#[test]
fn chosen_abilities_count_once_the_server_has_told_of_them() {
    let names = SpellNames::default();
    let mut online = known(player());
    abilities(
        &mut online,
        AaUpdate::Selections(Some(vec![Selection { id: 42, value: 1 }])),
    );
    assert_eq!(shown(&online, &names), Some((25, 20, true)));
    for (id, mana, endurance) in [
        (9, 27, 20),
        (159, 27, 21),
        (97, 35, 20),
        (190, 25, 30),
        (10, 25, 20),
    ] {
        let rank = Rank {
            id: 42,
            required_level: 1,
            classes: 1 << 2,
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
                id,
                value: 10,
                limit: 0,
                slot: 1,
            }],
        };
        abilities(
            &mut online,
            AaUpdate::Definition {
                id: 42,
                rank: Some(rank),
            },
        );
        assert_eq!(
            shown(&online, &names),
            Some((mana, endurance, false)),
            "effect {id}"
        );
    }
}

#[test]
fn a_load_over_strength_lowers_the_maximum_endurance_through_agility() {
    let names = SpellNames::default();
    let mut player = player();
    player.level = 60;
    let mut online = known(player);
    for (weight_tenths, endurance) in [(750, 1237), (1500, 1192), (750, 1237)] {
        let load = worn(0, ItemBonuses::default(), weight_tenths);
        testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![load]));
        assert_eq!(shown(&online, &names), Some((1516, endurance, false)));
    }
    // Off to the bank and back, before the server has answered.
    let load = worn(0, ItemBonuses::default(), 1500);
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![load.clone()]));
    for (slot, endurance) in [(30, 1192), (2000, 1237), (30, 1192)] {
        let mut load = load.clone();
        load.slot = InventorySlot(slot);
        testing::inventory(&mut online, InventoryUpdate::Prediction(vec![load]));
        assert_eq!(shown(&online, &names), Some((1516, endurance, false)));
    }
}

#[test]
fn a_moving_item_counts_in_the_maxima_where_it_is_now() {
    let names = SpellNames::default();
    let mut online = known(player());
    let bonuses = ItemBonuses {
        mana: 10,
        endurance: 5,
        ..Default::default()
    };
    let ring = worn(15, bonuses, 0);
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![ring.clone()]));
    assert_eq!(shown(&online, &names), Some((35, 25, false)));
    let mut held = ring.clone();
    held.slot = InventorySlot::CURSOR;
    testing::inventory(&mut online, InventoryUpdate::Prediction(vec![held.clone()]));
    assert_eq!(shown(&online, &names), Some((25, 20, false)));
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![held]));
    assert_eq!(shown(&online, &names), Some((25, 20, false)));
    testing::inventory(&mut online, InventoryUpdate::Prediction(vec![ring]));
    assert_eq!(shown(&online, &names), Some((35, 25, false)));
}

#[test]
fn there_are_no_maxima_without_a_class_base_attributes_or_a_read_formula() {
    let names = SpellNames::default();
    let changes: [fn(&mut PlayerState); 3] = [
        |player| player.class = None,
        |player| player.base_attributes = None,
        |player| player.level = 61,
    ];
    for change in changes {
        let mut player = player();
        change(&mut player);
        assert_eq!(shown(&known(player), &names), None);
    }
}

#[test]
fn scheduled_estimate_clears_on_disconnect_and_when_rules_are_disabled() {
    let mut app = App::new();
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, player());
    testing::buffs(&mut online, std::collections::BTreeMap::new());
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![]));
    app.insert_resource(ViewerSettings(super::super::ViewerConfig {
        estimate_titanium_resources: true,
        ..default()
    }))
    .insert_resource(online)
    .init_resource::<HudState>()
    .init_resource::<SpellNames>()
    .add_systems(Update, update);
    app.update();
    assert_eq!(
        app.world().resource::<HudState>().resource_estimate,
        Some((25, 20))
    );
    // The abilities, the coins and the hit points are still to come.
    assert!(app.world().resource::<HudState>().resource_estimate_marked);
    testing::connect(&mut app.world_mut().resource_mut::<OnlineState>(), false);
    app.update();
    assert_eq!(app.world().resource::<HudState>().resource_estimate, None);
    assert!(!app.world().resource::<HudState>().resource_estimate_marked);
    testing::connect(&mut app.world_mut().resource_mut::<OnlineState>(), true);
    testing::buffs(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        std::collections::BTreeMap::new(),
    );
    app.world_mut()
        .resource_mut::<ViewerSettings>()
        .0
        .estimate_titanium_resources = false;
    app.update();
    assert_eq!(app.world().resource::<HudState>().resource_estimate, None);
}

#[test]
fn the_logged_inputs_hold_what_the_maxima_come_from() {
    let online = known(player());
    let inputs = |online: &OnlineState| {
        log::Inputs::of(online.world(), &SpellNames::default()).map(|inputs| format!("{inputs:?}"))
    };
    let before = inputs(&online).unwrap();
    assert!(before.contains("class: Some(2), level: 1"), "{before}");
    assert!(before.contains("(115, true)"), "{before}");
    assert!(before.contains("hit_points: Some(1000)"), "{before}");

    // A level makes them differ, so it is worth a line.
    let mut risen = player();
    risen.level = 2;
    assert_ne!(inputs(&known(risen)).unwrap(), before);
    assert!(inputs(&OnlineState::new(true)).is_none());
}
