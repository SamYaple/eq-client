use super::{OnlineState, SpellNames, synthetic_buff};
use crate::online::testing;
use eq_client_core::{
    BuffUpdate, SpellEffect, WorldEvent,
    buffs::{Applies, EffectWindow, Shown},
    world::SpellCatalog,
};

fn song(changes: &[(usize, &str)]) -> String {
    let mut fields = vec!["0"; 203];
    fields[0] = "7000";
    fields[1] = "Constructed song";
    fields[16] = "5";
    fields[17] = "3";
    fields[20] = "1";
    fields[83] = "1";
    fields[87..98].fill("254");
    fields[98] = "41";
    fields[104..120].fill("255");
    fields[111] = "6";
    for &(field, value) in changes {
        fields[field] = value;
    }
    fields.join("^")
}

fn land(spell_id: u16) -> WorldEvent {
    cast_by(spell_id, 7)
}

fn cast_by(spell_id: u16, caster_id: u16) -> WorldEvent {
    WorldEvent::SpellEffect(SpellEffect {
        spell_id,
        target_id: 7,
        caster_id,
        caster_level: 55,
        instrument_modifier: 10,
        spell_level: 55,
        effect_flag: 4,
        push: None,
    })
}

fn landing(
    names: &SpellNames,
    spell_id: u16,
    caster: eq_client_core::PlayerState,
    first: Option<eq_client_core::Buff>,
) -> OnlineState {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, caster);
    let mut table = vec![None; 25];
    table[0] = first;
    table[2] = Some(synthetic_buff(11));
    testing::news_with(
        &mut online,
        [WorldEvent::BuffSnapshot(table), land(spell_id)],
        names,
    );
    online
}

fn check_song(names: &SpellNames, spell_id: u16) {
    let online = landing(
        names,
        spell_id,
        testing::player(7),
        Some(synthetic_buff(202)),
    );
    check_slots(names, spell_id, online);
}

fn check_slots(names: &SpellNames, spell_id: u16, mut online: OnlineState) {
    let check = |online: &OnlineState| {
        let tracker = online.world().buffs();
        assert_eq!(tracker.slot_mismatches(), 0);
        assert!(
            tracker.has_short(),
            "spell {spell_id}, modelled {:?}, unplaced {:?}",
            tracker.slot_of(spell_id),
            tracker.unplaced_reason(spell_id)
        );
        assert_eq!(tracker.slot_of(spell_id), Some(25));
        assert!(tracker.in_window(EffectWindow::Long, 1).is_none());
        assert!(matches!(tracker.in_window(EffectWindow::Short, 0),
            Some(Shown::Modelled(25, effect)) if effect.spell_id == spell_id));
        assert!(!tracker.slots().unwrap().contains_key(&25));
    };
    check(&online);
    let update = |slot, applies, buff| {
        WorldEvent::Buff(BuffUpdate {
            entity_id: 7,
            slot,
            spell_id: u32::from(spell_id),
            record_type: 2,
            applies,
            buff,
        })
    };
    testing::news_with(
        &mut online,
        [update(25, Applies::FadeBySpell, None), land(spell_id)],
        names,
    );
    check(&online);
    testing::news_with(
        &mut online,
        [update(
            1,
            Applies::BySpell,
            Some(synthetic_buff(u32::from(spell_id))),
        )],
        names,
    );
    let tracker = online.world().buffs();
    assert_eq!(tracker.slot_of(spell_id), None);
    assert!(!tracker.has_short());
    assert!(matches!(tracker.in_window(EffectWindow::Long, 1),
        Some(Shown::Slot(1, buff)) if buff.spell_id == u32::from(spell_id)));
}

#[test]
fn regeneration_song_uses_short_window_before_first_named_update() {
    let ordinary = |id| song(&[(0, id), (111, "255"), (86, "254")]);
    let names = SpellNames::parse(&[song(&[]), ordinary("202"), ordinary("11")].join("\n"));
    check_song(&names, 7000);
}

#[test]
fn battle_song_starts_in_songs_and_accepts_the_server_slot() {
    let ordinary = |id| song(&[(0, id), (111, "255"), (86, "254")]);
    let names = SpellNames::parse(
        &[
            song(&[
                (20, "5"),
                (21, "5"),
                (22, "5"),
                (86, "1"),
                (87, "4"),
                (88, "5"),
                (111, "1"),
            ]),
            ordinary("202"),
            ordinary("11"),
        ]
        .join("\n"),
    );
    check_song(&names, 7000);
}

#[test]
fn song_inference_respects_table_flags_and_excludes_non_pulses_and_travel() {
    type Case<'a> = (&'a [(usize, &'a str)], bool);
    let cases: &[Case<'_>] = &[
        (&[], true),
        (&[(86, "1"), (87, "4"), (88, "5")], true),
        (&[(86, "11")], true),
        (&[(86, "50"), (87, "47"), (88, "46")], true),
        (&[(86, "124"), (98, "3"), (111, "70")], true),
        (&[(111, "255")], false),
        (&[(111, "71")], false),
        (&[(111, "bad")], false),
        (&[(104, "1")], false),
        (&[(83, "0")], false),
        (&[(168, "1")], false),
        (&[(17, "30")], false),
        (&[(16, "11")], false),
        (&[(19, "3")], false),
        (&[(14, "1500")], false),
        (&[(15, "1500")], false),
        (&[(86, "3")], false),
        (&[(87, "3")], false),
        (&[(86, "40")], false),
        (&[(88, "40")], false),
        (&[(86, "254")], false),
        (&[(20, "-1")], false),
    ];
    for &(changes, short) in cases {
        let names = SpellNames::parse(&song(changes));
        assert_eq!(names.buff_band(7000).unwrap().short, short, "{changes:?}");
    }
    let names = SpellNames::parse(&[song(&[]), song(&[(0, "7001"), (154, "1")])].join("\n"));
    assert!(!names.buff_band(7000).unwrap().short);
    assert!(names.buff_band(7001).unwrap().short);
    let unknown = SpellNames::parse(&song(&[(154, "bad")]));
    assert!(unknown.buff_band(7000).is_none());
}

#[test]
#[ignore = "requires an installed Titanium spell table"]
fn installed_hymn_starts_in_songs_and_travel_stays_long() {
    use eq_client_assets::spells::{Definitions, Layout};
    let path = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    let names =
        SpellNames::from_definitions(Definitions::read(&path, &Layout::TITANIUM).unwrap().into());
    for id in [717, 1749, 1750] {
        assert!(!names.buff_band(id).unwrap().short, "spell {id}");
    }
    check_song(&names, 7);
    check_installed_battle_song(&names);
    check_repeated_landing(&names, 202, 700, EffectWindow::Short);
    check_short_first(&names, 700, 202);
    super::installed_buff_frames(&path, &names);
}

fn check_installed_battle_song(names: &SpellNames) {
    use eq_client_core::buffs::{
        NoSlot,
        placement::{Rule, Unplaced},
    };

    assert!(names.buff_band(700).unwrap().short);
    // Courage and Chant both start with armor class. The admitted level-one
    // caster loses that comparison even when the action reports level 55.
    let courage = || Some(synthetic_buff(202));
    let weak = landing(names, 700, testing::player(7), courage());
    assert_eq!(
        weak.world().buffs().unplaced_reason(700),
        Some(NoSlot::Unplaceable(Unplaced::Refused(Rule::Weaker)))
    );
    let mut stronger = testing::player(7);
    stronger.level = 55;
    check_slots(names, 700, landing(names, 700, stronger, courage()));

    // The Bard's effective level for stacking is unknown. Keep that case
    // separate from an ordinary first landing without a competing effect.
    let mut bard = testing::player(7);
    bard.class = Some(8);
    bard.level = 12;
    let unknown = landing(names, 700, bard.clone(), courage());
    assert_eq!(
        unknown.world().buffs().unplaced_reason(700),
        Some(NoSlot::Unplaceable(Unplaced::ValueUnknown))
    );
    check_slots(names, 700, landing(names, 700, bard, None));
}

fn bard_and_caster() -> OnlineState {
    let mut bard = testing::player(7);
    bard.class = Some(8);
    bard.level = 12;
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, bard);
    let mut caster = testing::pet(8, 7);
    caster.pet_owner = None;
    caster.class = Some(2);
    caster.level = 55;
    testing::spawns(&mut online, vec![caster]);
    online
}

fn check_repeated_landing(names: &SpellNames, held: u16, pulse: u16, window: EffectWindow) {
    use eq_client_core::buffs::{NoSlot, placement::Unplaced};

    let mut online = bard_and_caster();
    testing::news_with(
        &mut online,
        [WorldEvent::BuffSnapshot(vec![None; 25]), cast_by(held, 8)],
        names,
    );
    assert_eq!(online.world().buffs().slot_of(held), Some(0));
    let mut windows = Vec::new();
    for reason in [
        NoSlot::Unplaceable(Unplaced::ValueUnknown),
        NoSlot::OccupancyUnknown,
    ] {
        testing::news_with(&mut online, [land(pulse)], names);
        let tracker = online.world().buffs();
        assert_eq!(tracker.unplaced_reason(pulse), Some(reason));
        assert_eq!(tracker.slot_of(pulse), None);
        assert_eq!(tracker.slot_of(held), Some(0));
        assert_eq!(tracker.slots(), Some(&std::collections::BTreeMap::new()));
        assert_eq!(tracker.unslotted().count(), 1);
        let shows = |band, button| {
            matches!(
                tracker.in_window(band, button),
                Some(Shown::Unplaced(effect)) if effect.spell_id == pulse
            )
        };
        windows.push((
            tracker.has_short(),
            shows(EffectWindow::Short, 0),
            shows(EffectWindow::Long, 1),
        ));
    }
    let short = window == EffectWindow::Short;
    assert_eq!(windows, [(short, short, !short); 2]);
}

fn check_short_first(names: &SpellNames, pulse: u16, lasting: u16) {
    let mut online = bard_and_caster();
    testing::news_with(
        &mut online,
        [
            WorldEvent::BuffSnapshot(vec![None; 25]),
            land(pulse),
            cast_by(lasting, 8),
        ],
        names,
    );
    let tracker = online.world().buffs();
    assert_eq!(tracker.slot_of(pulse), Some(25));
    assert!(matches!(tracker.in_window(EffectWindow::Short, 0),
        Some(Shown::Modelled(25, effect)) if effect.spell_id == pulse));
    assert!(matches!(tracker.in_window(EffectWindow::Long, 0),
        Some(Shown::Unplaced(effect)) if effect.spell_id == lasting));
    assert_eq!(tracker.in_window(EffectWindow::Short, 1), None);
}

#[test]
fn repeated_unplaced_effects_use_their_band_without_claiming_a_slot() {
    let names = SpellNames::parse(
        &[
            song(&[(0, "6100"), (86, "1"), (111, "255")]),
            song(&[(0, "6101"), (86, "1"), (70, "101")]),
            song(&[(0, "6102"), (86, "1"), (70, "101"), (17, "30")]),
        ]
        .join("\n"),
    );
    for (pulse, window) in [(6102, EffectWindow::Long), (6101, EffectWindow::Short)] {
        check_repeated_landing(&names, 6100, pulse, window);
    }
    check_short_first(&names, 6101, 6100);
}
