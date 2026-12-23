//! The other attributes' labels count what the stamina label counts.
use super::landings::{fixture, land, row};
use super::*;

/// Each label's `EQType`, the effect that raises it alone and its number in
/// the cap effect.
const LABELS: [(u32, u32, i32); 7] = [
    (5, 4, 0),
    (6, 7, 1),
    (7, 5, 3),
    (8, 6, 2),
    (9, 9, 4),
    (10, 8, 5),
    (11, 10, 6),
];

/// A different base and a different item bonus for every attribute.
fn dressed(level: u8, drunk: u32) -> OnlineState {
    let mut online = state(0, level, drunk);
    let mut player = online.world().player().unwrap().clone();
    player.base_attributes = Some(BaseAttributes {
        strength: 50,
        stamina: 60,
        dexterity: 70,
        agility: 80,
        wisdom: 90,
        intelligence: 100,
        charisma: 110,
    });
    testing::admit(&mut online, 2, player);
    let mut item = equipped(0, 0);
    item.details.bonuses = Some(eq_client_core::ItemBonuses {
        strength: 1,
        stamina: 2,
        dexterity: 3,
        agility: 4,
        wisdom: 5,
        intelligence: 6,
        charisma: 7,
        ..Default::default()
    });
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item]));
    testing::news(&mut online, [WorldEvent::BuffSnapshot(vec![None; 25])]);
    advance(&mut online, vec![Update::Selections(Some(Vec::new()))]);
    testing::empty_carried_coins(&mut online);
    health(&mut online, 1000);
    online
}

/// Advancement news in [`dressed`]'s admission.
fn advance(online: &mut OnlineState, updates: Vec<Update>) {
    let news = Admitted {
        session_id: 2,
        event: AdvancementAnswer::Updated { updates },
    };
    testing::news(online, [WorldEvent::AdvancementAnswer(news)]);
}

/// The spell of [`row`] with another effect.
fn raising(effect: u32, amount: i32) -> SpellNames {
    let row = row(279, amount, 100, 0, 5);
    let mut fields: Vec<_> = row.split('^').map(str::to_owned).collect();
    fields[86] = effect.to_string();
    SpellNames::parse(&fields.join("^"))
}

fn all(online: &OnlineState, names: &SpellNames) -> Vec<String> {
    LABELS
        .iter()
        .map(|&(kind, ..)| shown(online, names, kind))
        .collect()
}

/// The inventory preview's pictures stand for a real character's window, so
/// none of its numbers is a guess.
#[test]
fn the_inventory_previews_character_has_every_number_known() {
    let mut online = OnlineState::new(false);
    testing::admit(
        &mut online,
        1,
        crate::preview::character(eq_client_core::WorldPosition::default()),
    );
    testing::connect(&mut online, true);
    testing::news(&mut online, crate::preview::standing(1, true));
    let names = SpellNames::default();
    assert_eq!(
        all(&online, &names),
        ["98", "100", "75", "80", "75", "75", "75"]
    );
    let world = online.world();
    let load = crate::speed::display_load(world, &names);
    let rest = [17, 18, 70, 24, 25]
        .map(|kind| crate::readouts::read_label(world, None, load, kind, &names));
    assert_eq!(rest, ["214", "268", "214/268", "7", "98"]);
    // The resists, 25 and 15 before a Warrior's magic and the sword's 5, then
    // the armor class and the attack.
    let sums = [12, 13, 14, 15, 16, 22, 23].map(|kind| shown(&online, &names, kind));
    assert_eq!(sums, ["15", "15", "25", "25", "36", "187", "274"]);
}

#[test]
fn a_landed_strength_buff_raises_the_strength_line_at_once_and_its_fade_lowers_it() {
    let names = raising(4, 67);
    let mut online = fixture();
    let mut item = equipped(0, 0);
    item.details.bonuses.as_mut().unwrap().strength = 33;
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item]));
    assert_eq!(shown(&online, &names, 5), "33");
    land(&mut online, &names, 279, 9, 4);
    assert!(online.world().buffs().slots().unwrap().is_empty());
    assert_eq!(shown(&online, &names, 5), "100");
    testing::news(
        &mut online,
        [WorldEvent::Buff(eq_client_core::BuffUpdate {
            applies: eq_client_core::buffs::Applies::FadeBySpell,
            entity_id: 7,
            slot: 0,
            spell_id: 279,
            record_type: 2,
            buff: None,
        })],
    );
    assert_eq!(shown(&online, &names, 5), "33");
}

#[test]
fn every_attribute_counts_its_own_gear_and_effects() {
    let worn = ["51", "62", "73", "84", "95", "106", "117"];
    let held = |online: &mut OnlineState| {
        let buff = eq_client_core::Buff {
            spell_id: 279,
            caster_level: 55,
            bard_modifier: 10,
            effect_type: 2,
            duration_ticks: 10,
            counters: 0,
            caster_id: 7,
        };
        testing::buffs(online, [(0, buff)].into());
    };
    let mut online = dressed(55, 0);
    assert_eq!(all(&online, &SpellNames::default()), worn);
    held(&mut online);
    assert_eq!(
        all(&online, &raising(159, 10)),
        ["61", "72", "83", "94", "105", "116", "127"]
    );
    for (place, (_, effect, _)) in LABELS.into_iter().enumerate() {
        let mut wanted = worn.map(str::to_owned);
        wanted[place] = (worn[place].parse::<i32>().unwrap() + 10).to_string();
        assert_eq!(all(&online, &raising(effect, 10)), wanted);
    }
}

#[test]
fn a_raised_cap_counts_for_its_own_attribute() {
    for (kind, effect, number) in LABELS {
        for (limit, wanted) in [(number, "270"), (-1, "270"), (7, "260")] {
            let mut online = dressed(61, 0);
            let mut raise = rank(500, 0);
            raise.effects[0].id = effect;
            raise.effects.push(Effect {
                id: 262,
                value: 10,
                limit,
                slot: 2,
            });
            testing::news(
                &mut online,
                [WorldEvent::AdvancementAnswer(Admitted {
                    session_id: 2,
                    event: AdvancementAnswer::Updated {
                        updates: vec![
                            Update::Selections(Some(vec![Selection { id: 42, value: 1 }])),
                            Update::Definition {
                                id: 42,
                                rank: Some(raise),
                            },
                        ],
                    },
                })],
            );
            assert_eq!(shown(&online, &SpellNames::default(), kind), wanted);
        }
    }
}

fn health(online: &mut OnlineState, current: i32) {
    testing::news(
        online,
        [WorldEvent::HitPoints {
            spawn_id: 7,
            current,
            maximum: 1000,
            items: ItemHitPoints::LeftOut,
        }],
    );
}

#[test]
fn drink_changes_each_attribute_as_the_program_does() {
    let names = SpellNames::default();
    for (drunk, wanted) in [
        (0, ["51", "62", "73", "84", "95", "106", "117"]),
        (55, ["51", "62", "73", "84", "68", "76", "117"]),
        (56, ["52", "63", "72", "83", "68", "76", "117"]),
        (200, ["61", "72", "63", "74", "19", "21", "117"]),
    ] {
        assert_eq!(all(&dressed(55, drunk), &names), wanted, "drunk {drunk}");
    }
}

#[test]
fn a_berserk_warriors_strength_rises_until_drink_takes_its_place() {
    let names = SpellNames::default();
    for (drunk, calm, raging) in [(0, "51", "65"), (55, "51", "65"), (56, "52", "52")] {
        let mut online = dressed(55, drunk);
        testing::news(&mut online, [WorldEvent::Berserk(true)]);
        assert_eq!(shown(&online, &names, 5), raging);
        assert_eq!(
            shown(&online, &names, 6),
            if drunk == 56 { "63" } else { "62" }
        );
        testing::news(&mut online, [WorldEvent::Berserk(false)]);
        assert_eq!(shown(&online, &names, 5), calm);
    }
}

#[test]
fn coin_purses_and_a_lightening_spell_take_weight_off() {
    let mut online = dressed(55, 0);
    let whole = |online: &OnlineState, names: &SpellNames| {
        crate::speed::display_load(online.world(), names)
            .unwrap()
            .weight
    };
    testing::news(
        &mut online,
        [WorldEvent::Coins(eq_client_core::Coins {
            copper: 4000,
            ..Default::default()
        })],
    );
    let sword = equipped(0, 0);
    assert_eq!(whole(&online, &SpellNames::default()), 101);
    let mut purse = equipped(0, 0);
    purse.slot = InventorySlot(23);
    purse.details.id = 17205;
    purse.details.weight_tenths = 0;
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![sword, purse]));
    assert_eq!(whole(&online, &SpellNames::default()), 51);
    let buff = eq_client_core::Buff {
        spell_id: 279,
        caster_level: 55,
        bard_modifier: 10,
        effect_type: 2,
        duration_ticks: 10,
        counters: 0,
        caster_id: 7,
    };
    testing::buffs(&mut online, [(0, buff)].into());
    assert_eq!(whole(&online, &raising(221, 10)), 45);
}

#[test]
fn a_number_is_green_above_what_the_player_has_of_their_own_and_red_below() {
    use crate::resources::number;
    use bevy::color::Color;
    let grey = Color::srgb_u8(192, 192, 192);
    let green = Color::srgb_u8(0, 255, 0);
    let red = Color::srgb_u8(255, 0, 0);
    let ink = |online: &OnlineState, names: &SpellNames, kind| {
        number(online.world(), names, None, kind).unwrap().ink()
    };
    let none = SpellNames::default();
    // The item raises strength; without it strength is the profile's own.
    let mut online = dressed(55, 0);
    assert_eq!(ink(&online, &none, 5), green);
    testing::inventory(&mut online, InventoryUpdate::Snapshot(Vec::new()));
    assert_eq!(ink(&online, &none, 5), grey);
    // Drink lowers agility, and what it raises is green.
    let mut drunk = dressed(55, 100);
    testing::inventory(&mut drunk, InventoryUpdate::Snapshot(Vec::new()));
    assert_eq!(ink(&drunk, &none, 8), red);
    assert_eq!(ink(&drunk, &none, 6), green);
    // Attack is raised by a buff, not by the item's own.
    assert_eq!(ink(&online, &none, 23), grey);
    let buff = eq_client_core::Buff {
        spell_id: 279,
        caster_level: 55,
        bard_modifier: 10,
        effect_type: 2,
        duration_ticks: 10,
        counters: 0,
        caster_id: 7,
    };
    testing::buffs(&mut online, [(0, buff)].into());
    assert_eq!(ink(&online, &raising(2, 30), 23), green);
    assert_eq!(ink(&online, &raising(1, 30), 22), green);
    // Each maximum's labels follow the effects that raise that maximum.
    let maximum = |effect: Option<u32>, kind| {
        let names = effect.map_or_else(SpellNames::default, |id| raising(id, 30));
        crate::resources::maximum_ink(online.world(), &names, kind)
    };
    for (effects, kinds) in [
        ([69, 0], &[18, 70][..]),
        ([97, 15], &[125, 128]),
        ([190, 189], &[127, 129]),
    ] {
        for &kind in kinds {
            for effect in effects {
                assert_eq!(maximum(Some(effect), kind), Some(green), "{kind}");
            }
            assert_eq!(maximum(None, kind), Some(grey), "{kind}");
        }
    }
    assert_eq!(maximum(None, 17), None);
    // Advancement colours the lone maximum of mana, not the combined label.
    let mut advanced = rank(100, 0);
    advanced.effects[0].id = 97;
    let selection = Selection { id: 42, value: 1 };
    let progress = eq_client_core::alternate_advancement::Progress {
        experience: 165,
        unspent: 2,
        percentage: 100,
    };
    advance(
        &mut online,
        vec![
            Update::Selections(Some(vec![selection])),
            Update::Definition {
                id: 42,
                rank: Some(advanced),
            },
            Update::Progress(Some(progress)),
        ],
    );
    // Its experience prints as a whole number out of 330.
    assert_eq!(shown(&online, &none, 27), "50");
    for (kind, ink) in [(125, green), (128, grey), (127, grey), (129, grey)] {
        let found = crate::resources::maximum_ink(online.world(), &none, kind);
        assert_eq!(found, Some(ink), "{kind}");
    }
}

#[test]
fn hit_points_are_marked_only_where_a_worn_item_cant_be_read() {
    let doubtful = |online: &OnlineState| {
        [17, 18, 70, 19, 125].map(|kind| crate::readouts::doubtful(online.world(), false, kind))
    };
    let mut online = dressed(55, 0);
    let mut item = equipped(0, 100);
    testing::inventory(&mut online, InventoryUpdate::Prediction(vec![item.clone()]));
    assert_eq!(doubtful(&online), [false; 5]);
    item.augments[0] = Some(1);
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item]));
    assert_eq!(doubtful(&online), [true, true, false, false, false]);
}

/// A scroll and a stone of ten go to the bank and back, as on `EQEmu`, which
/// never answers a move: every number stands at once and none is marked.
#[test]
fn a_move_to_the_bank_and_back_marks_no_number() {
    let mut online = OnlineState::new(false);
    let character = crate::preview::character(eq_client_core::WorldPosition::default());
    testing::admit(&mut online, 1, character);
    testing::connect(&mut online, true);
    testing::news(&mut online, crate::preview::standing(1, true));
    let names = SpellNames::default();
    let numbers = |online: &OnlineState| {
        let load = crate::speed::display_load(online.world(), &names);
        (5..=18)
            .chain([22, 23, 24, 25])
            .map(|kind| crate::readouts::read_label(online.world(), None, load, kind, &names))
            .collect::<Vec<_>>()
    };
    let mut held: Vec<_> = online
        .world()
        .inventory()
        .items()
        .values()
        .cloned()
        .collect();
    held.retain(|item| !matches!(item.slot.0, 29 | 30));
    testing::inventory(&mut online, InventoryUpdate::Snapshot(held.clone()));
    let before = numbers(&online);
    assert_eq!(before[16], "6");
    let item = |id, tenths, slot| {
        let mut item = equipped(0, 0);
        item.details.id = id;
        item.details.weight_tenths = tenths;
        item.slot = InventorySlot(slot);
        item
    };
    for (id, tenths, carried) in [(9001, 0, "6"), (9002, 100, "16")] {
        let with = |slot| [held.clone(), vec![item(id, tenths, slot)]].concat();
        testing::inventory(&mut online, InventoryUpdate::Snapshot(with(29)));
        for (slot, weight) in [(30, carried), (2000, "6"), (30, carried), (29, carried)] {
            testing::inventory(&mut online, InventoryUpdate::Prediction(with(slot)));
            let mut wanted = before.clone();
            wanted[16] = weight.into();
            assert_eq!(numbers(&online), wanted, "item {id} in {slot}");
        }
    }
}

#[test]
fn low_health_and_weight_over_strength_lower_agility_alone() {
    let names = SpellNames::default();
    let mut online = dressed(55, 0);
    for (current, agility) in [(100, "84"), (99, "63"), (50, "63"), (49, "42")] {
        health(&mut online, current);
        assert_eq!(shown(&online, &names, 8), agility, "at {current}");
        assert_eq!(shown(&online, &names, 7), "73");
    }
    health(&mut online, 1000);
    let mut item = equipped(0, 0);
    // A quarter over the strength of 50 takes an eighth away.
    item.details.weight_tenths = 625;
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item]));
    assert_eq!(shown(&online, &names, 5), "50");
    assert_eq!(shown(&online, &names, 8), "70");
    // What isn't known of it leaves the marked sum.
    let mut unknown = online.world().player().unwrap().clone();
    unknown.hp_percent = None;
    testing::admit(&mut online, 3, unknown);
    assert!(shown(&online, &names, 8).starts_with('~'));
}

/// A level 21 Rogue as Titanium's own inventory window showed it on `EQEmu`,
/// which allows 84 in hand to hand and 130 in piercing where the program
/// counts 66 and 110.
#[test]
fn the_armor_class_and_attack_match_the_programs_own_window() {
    use crate::resources::number;
    use eq_client_assets::skills::SkillCaps;
    let mut online = state(0, 21, 0);
    let mut player = online.world().player().unwrap().clone();
    player.class = Some(9);
    player.base_attributes = Some(BaseAttributes {
        strength: 75,
        stamina: 75,
        dexterity: 115,
        agility: 85,
        wisdom: 75,
        intelligence: 75,
        charisma: 75,
    });
    let mut skills = vec![0; 100];
    for (skill, value) in [(15, 105), (28, 84), (33, 105), (36, 130)] {
        skills[skill] = value;
    }
    player.skills = Some(skills);
    // What a stock server's profile gives every character.
    player.titanium_environment =
        crate::preview::character(eq_client_core::WorldPosition::default()).titanium_environment;
    testing::admit(&mut online, 2, player);
    testing::news(&mut online, [WorldEvent::BuffSnapshot(vec![None; 25])]);
    advance(&mut online, vec![Update::Selections(Some(Vec::new()))]);
    testing::empty_carried_coins(&mut online);
    health(&mut online, 1000);
    let caps = SkillCaps::testing(|class, skill, level| match (class, skill, level) {
        (9, 28, 21) => 66,
        (9, 36, 21) => 110,
        _ => 105,
    });
    // A fishing pole, which counts as bare hands, then a dagger.
    for (item_type, attack, uncapped) in [(36, "327", "~376"), (2, "446", "~500")] {
        let mut held = equipped(0, 0);
        held.rules.titanium_item_class = Some(0);
        held.rules.item_type = item_type;
        testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![held]));
        let text = |caps, kind| {
            number(online.world(), &SpellNames::default(), caps, kind)
                .unwrap()
                .text()
        };
        assert_eq!(
            [22, 23].map(|kind| text(Some(&caps), kind)),
            ["302", attack]
        );
        // Without the program's caps the server's values count, marked.
        assert_eq!([22, 23].map(|kind| text(None, kind)), ["~302", uncapped]);
    }
}
