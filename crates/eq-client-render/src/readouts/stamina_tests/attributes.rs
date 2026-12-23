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
    testing::news(
        &mut online,
        [WorldEvent::AdvancementAnswer(Admitted {
            session_id: 2,
            event: AdvancementAnswer::Updated {
                updates: vec![Update::Selections(Some(Vec::new()))],
            },
        })],
    );
    testing::empty_carried_coins(&mut online);
    health(&mut online, 1000);
    online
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
