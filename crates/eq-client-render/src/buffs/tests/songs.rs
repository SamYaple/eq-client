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
    WorldEvent::SpellEffect(SpellEffect {
        spell_id,
        target_id: 7,
        caster_id: 7,
        caster_level: 55,
        instrument_modifier: 10,
        spell_level: 55,
        effect_flag: 4,
        push: None,
    })
}

fn check_song(names: &SpellNames, spell_id: u16) {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    let mut table = vec![None; 25];
    table[0] = Some(synthetic_buff(202));
    table[2] = Some(synthetic_buff(11));
    testing::news_with(
        &mut online,
        [WorldEvent::BuffSnapshot(table), land(spell_id)],
        names,
    );
    let check = |online: &OnlineState| {
        let tracker = online.world().buffs();
        assert!(tracker.has_short());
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
fn song_inference_respects_table_flags_and_excludes_non_pulses_and_travel() {
    for change in [
        (111, "255"),
        (104, "1"),
        (83, "0"),
        (168, "1"),
        (17, "30"),
        (16, "11"),
        (19, "3"),
        (15, "1500"),
        (86, "3"),
        (87, "3"),
        (20, "-1"),
        (111, "bad"),
    ] {
        let names = SpellNames::parse(&song(&[change]));
        assert!(!names.buff_band(7000).unwrap().short, "{change:?}");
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
    assert!(!names.buff_band(717).unwrap().short);
    check_song(&names, 7);
}
