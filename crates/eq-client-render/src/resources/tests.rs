use super::*;
use eq_client_core::{
    BaseAttributes, PlayerState, WorldEvent, WorldUpdate,
    inventory::InventoryUpdate,
    world::{ClientWorld, NoSpells, SpellCatalog},
};

/// Tells the world one piece of news, with this spell data to hand.
fn tell(world: &mut ClientWorld, event: WorldEvent, spells: &dyn SpellCatalog) {
    world.apply(&WorldUpdate::Game(event), std::time::Instant::now(), spells);
}

/// The player admitted, with an empty buff table.
fn admitted() -> ClientWorld {
    let mut world = ClientWorld::default();
    for event in [
        WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 1,
            zone: "qeytoqrg".into(),
            player: Box::new(player()),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        },
        WorldEvent::BuffSnapshot(Vec::new()),
    ] {
        tell(&mut world, event, &NoSpells);
    }
    world
}

fn buff(spell_id: u32, buff: Option<eq_client_core::Buff>) -> WorldEvent {
    WorldEvent::Buff(eq_client_core::BuffUpdate {
        applies: eq_client_core::buffs::Applies::Received,
        record_type: 0,
        entity_id: 7,
        slot: 0,
        spell_id,
        buff,
    })
}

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
        intoxication: None,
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

#[test]
fn harmless_stack_moves_keep_estimates_but_stat_food_and_equipment_do_not() {
    use eq_client_core::ItemBonuses;
    use eq_client_core::inventory::{Inventory, InventorySlot};
    let world = admitted();
    let names = SpellNames::default();
    let mut milk = crate::preview::items().remove(0);
    milk.slot = InventorySlot(22);
    milk.rules.item_type = 15;
    milk.details.bonuses = Some(ItemBonuses::default());
    milk.details.equipment = Some(eq_client_core::EquipmentRules::default());
    milk.stack_count = Some(5);
    for mana_bonus in [0, 10] {
        milk.details.bonuses.as_mut().unwrap().mana = mana_bonus;
        let mut inventory = Inventory::default();
        inventory.apply(InventoryUpdate::Snapshot(vec![milk.clone()]));
        let mut held = milk.clone();
        held.slot = InventorySlot::CURSOR;
        inventory.apply(InventoryUpdate::Prediction(vec![held]));
        assert_eq!(
            estimate(&player(), &inventory, &world, &names),
            (mana_bonus == 0).then_some((25, 20))
        );
        // Moving the item onward cannot erase the unresolved original food.
        inventory.apply(InventoryUpdate::Prediction(vec![]));
        assert_eq!(
            estimate(&player(), &inventory, &world, &names),
            (mana_bonus == 0).then_some((25, 20))
        );
    }
    let mut equipment = milk;
    equipment.slot = InventorySlot(0);
    let mut inventory = Inventory::default();
    inventory.apply(InventoryUpdate::Snapshot(vec![equipment]));
    inventory.apply(InventoryUpdate::Prediction(vec![]));
    assert_eq!(estimate(&player(), &inventory, &world, &names), None);
}

#[test]
fn estimates_follow_buffs_and_invalidate_missing_data() {
    let mut inventory = eq_client_core::inventory::Inventory::default();
    inventory.apply(InventoryUpdate::Snapshot(vec![]));
    let mut world = admitted();
    let mut fields = vec!["0"; 183];
    fields[0] = "42";
    fields[1] = "Synthetic wisdom";
    fields[20] = "10";
    fields[70] = "100";
    fields[86] = "9";
    let names = SpellNames::parse(&fields.join("^"));
    assert_eq!(
        estimate(&player(), &inventory, &world, &names),
        Some((25, 20))
    );
    tell(
        &mut world,
        buff(
            42,
            Some(eq_client_core::Buff {
                spell_id: 42,
                caster_level: 1,
                effect_type: 2,
                bard_modifier: 10,
                duration_ticks: 10,
                counters: 0,
                caster_id: 7,
            }),
        ),
        &NoSpells,
    );
    assert_eq!(
        estimate(&player(), &inventory, &world, &names),
        Some((27, 20))
    );
    assert_eq!(
        estimate(&player(), &inventory, &world, &SpellNames::default()),
        None
    );
    assert_eq!(
        eq_client_core::resources::estimate_titanium(
            &player(),
            &inventory,
            &world,
            &SpellNames::default(),
        ),
        Err(eq_client_core::resources::EstimateUnavailable::Spell(42))
    );
    let confirmed = world.buffs().slots().unwrap()[&0].clone();
    // A record of type 4 gives the wisdom such a spell takes.
    fields[20] = "-10";
    let drain = SpellNames::parse(&fields.join("^"));
    let mut reversed = confirmed.clone();
    reversed.effect_type = 4;
    tell(&mut world, buff(42, Some(reversed)), &NoSpells);
    assert_eq!(
        estimate(&player(), &inventory, &world, &drain),
        Some((27, 20))
    );
    tell(&mut world, buff(42, Some(confirmed.clone())), &NoSpells);
    tell(
        &mut world,
        WorldEvent::SpellEffect(eq_client_core::SpellEffect {
            target_id: 7,
            caster_id: 7,
            caster_level: 1,
            instrument_modifier: 10,
            spell_id: 42,
            spell_level: 1,
            effect_flag: 4,
            push: None,
        }),
        &NoSpells,
    );
    assert_eq!(estimate(&player(), &inventory, &world, &names), None);
    tell(&mut world, buff(42, Some(confirmed)), &NoSpells);
    assert_eq!(
        estimate(&player(), &inventory, &world, &names),
        Some((27, 20))
    );
    tell(&mut world, WorldEvent::BuffSnapshot(Vec::new()), &NoSpells);
    assert_eq!(
        estimate(&player(), &inventory, &world, &names),
        Some((25, 20))
    );
    // Mana over the maximum, as when a buff ends at full mana, hides nothing.
    tell(&mut world, WorldEvent::Mana(26), &NoSpells);
    assert_eq!(
        estimate(&player(), &inventory, &world, &names),
        Some((25, 20))
    );
    // A dropped connection forgets the buffs.
    world.apply(
        &WorldUpdate::Connection(eq_client_core::world::Link::Entering),
        std::time::Instant::now(),
        &NoSpells,
    );
    assert_eq!(estimate(&player(), &inventory, &world, &names), None);
    tell(&mut world, WorldEvent::BuffSnapshot(Vec::new()), &NoSpells);
    inventory.apply(InventoryUpdate::Invalidated);
    assert_eq!(estimate(&player(), &inventory, &world, &names), None);
}

#[test]
fn chosen_abilities_count_once_the_server_has_told_of_them() {
    use eq_client_core::alternate_advancement::{
        AdvancementAnswer, Effect, Rank, Selection, Update,
    };
    let mut inventory = eq_client_core::inventory::Inventory::default();
    inventory.apply(InventoryUpdate::Snapshot(vec![]));
    let names = SpellNames::default();
    let mut world = admitted();
    let mut answer = |update| {
        let event = WorldEvent::AdvancementAnswer(eq_client_core::stamp::Admitted {
            session_id: 1,
            event: AdvancementAnswer::Updated {
                updates: vec![update],
            },
        });
        tell(&mut world, event, &NoSpells);
        estimate(&player(), &inventory, &world, &names)
    };
    let chosen = Update::Selections(Some(vec![Selection { id: 42, value: 1 }]));
    assert_eq!(answer(chosen), Some((25, 20)));
    for (id, expected) in [
        (9, Some((27, 20))),
        (159, Some((27, 21))),
        (97, Some((35, 20))),
        (190, Some((25, 30))),
        (10, Some((25, 20))),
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
        let told = Update::Definition {
            id: 42,
            rank: Some(rank),
        };
        assert_eq!(answer(told), expected, "effect {id}");
    }
}

#[test]
fn a_proven_landing_counts_at_once_and_an_unproven_one_hides_the_estimate() {
    let mut inventory = eq_client_core::inventory::Inventory::default();
    inventory.apply(InventoryUpdate::Snapshot(vec![]));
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
    let names = SpellNames::parse(&fields.join("^"));
    let landing = |caster_id| {
        WorldEvent::SpellEffect(eq_client_core::SpellEffect {
            target_id: 7,
            caster_id,
            caster_level: 1,
            instrument_modifier: 10,
            spell_id: 42,
            spell_level: 1,
            effect_flag: 4,
            push: None,
        })
    };
    // The caster's level is known, then not.
    for (caster_id, expected) in [(7, Some((27, 20))), (999, None)] {
        let mut world = admitted();
        tell(
            &mut world,
            WorldEvent::BuffSnapshot(vec![None; 25]),
            &NoSpells,
        );
        tell(&mut world, landing(caster_id), &names);
        assert!(world.buffs().slots().unwrap().is_empty());
        assert_eq!(world.buffs().effects().len(), 1);
        assert_eq!(estimate(&player(), &inventory, &world, &names), expected);
        let fade = WorldEvent::Buff(eq_client_core::BuffUpdate {
            applies: eq_client_core::buffs::Applies::FadeBySpell,
            entity_id: 7,
            slot: 0,
            spell_id: 42,
            record_type: 2,
            buff: None,
        });
        tell(&mut world, fade, &names);
        assert_eq!(
            estimate(&player(), &inventory, &world, &names),
            Some((25, 20))
        );
    }
}

#[test]
fn harmless_effects_preserve_estimates_independently_of_duration() {
    let mut inventory = eq_client_core::inventory::Inventory::default();
    inventory.apply(InventoryUpdate::Snapshot(vec![]));
    for (primary, alternate, expected_instant) in
        [(0, 0, true), (1, 0, false), (0, 7, false), (99, 0, false)]
    {
        let mut fields = vec!["0".to_owned(); 183];
        fields[0] = "42".into();
        fields[1] = "Synthetic effect".into();
        fields[16] = primary.to_string();
        fields[181] = alternate.to_string();
        let names = SpellNames::parse(&fields.join("^"));
        let mut world = admitted();
        tell(
            &mut world,
            WorldEvent::SpellEffect(eq_client_core::SpellEffect {
                target_id: 7,
                // A caster the client doesn't know: the record is unproven.
                caster_id: 999,
                caster_level: 1,
                instrument_modifier: 10,
                spell_id: 42,
                spell_level: 1,
                effect_flag: 4,
                push: None,
            }),
            &names,
        );
        assert_eq!(world.buffs().effects().is_empty(), expected_instant);
        assert_eq!(
            estimate(&player(), &inventory, &world, &names),
            Some((25, 20))
        );
        if !expected_instant {
            // An unknown or resource-bearing existing buff could have been
            // replaced. Do not retain its old bonus or silently discard it.
            tell(
                &mut world,
                buff(
                    43,
                    Some(eq_client_core::Buff {
                        spell_id: 43,
                        caster_level: 1,
                        effect_type: 2,
                        bard_modifier: 10,
                        duration_ticks: 10,
                        counters: 0,
                        caster_id: 7,
                    }),
                ),
                &NoSpells,
            );
            assert_eq!(estimate(&player(), &inventory, &world, &names), None);
            for effect_id in ["9", "97", "190", "9999"] {
                let mut other = fields.clone();
                other[0] = "43".into();
                other[20] = "10".into();
                other[70] = "100".into();
                other[86] = effect_id.into();
                let combined =
                    SpellNames::parse(&format!("{}\n{}", fields.join("^"), other.join("^")));
                assert_eq!(estimate(&player(), &inventory, &world, &combined), None);
            }
        }
    }
}

#[test]
fn a_slotted_instrument_effect_preserves_capacity_only_when_classified_harmless() {
    let mut inventory = eq_client_core::inventory::Inventory::default();
    inventory.apply(InventoryUpdate::Snapshot(vec![]));
    let mut world = admitted();
    let mut fields = vec!["0"; 183];
    fields[0] = "42";
    fields[1] = "Synthetic song";
    fields[16] = "3";
    fields[20] = "10";
    fields[70] = "100";
    tell(
        &mut world,
        buff(
            42,
            Some(eq_client_core::Buff {
                spell_id: 42,
                caster_level: 0,
                effect_type: 2,
                bard_modifier: 22,
                duration_ticks: 3,
                counters: 0,
                caster_id: 7,
            }),
        ),
        &NoSpells,
    );
    for (effect, expected) in [("0", Some((25, 20))), ("9", None), ("9999", None)] {
        fields[86] = effect;
        let names = SpellNames::parse(&fields.join("^"));
        assert_eq!(estimate(&player(), &inventory, &world, &names), expected);
    }
}

#[test]
fn scheduled_estimate_clears_on_disconnect_and_when_rules_are_disabled() {
    let mut app = App::new();
    let mut online = OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, player());
    crate::online::testing::buffs(&mut online, std::collections::BTreeMap::new());
    crate::online::testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![]));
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
    crate::online::testing::connect(&mut app.world_mut().resource_mut::<OnlineState>(), false);
    app.update();
    assert_eq!(app.world().resource::<HudState>().resource_estimate, None);
    crate::online::testing::connect(&mut app.world_mut().resource_mut::<OnlineState>(), true);
    crate::online::testing::buffs(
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
