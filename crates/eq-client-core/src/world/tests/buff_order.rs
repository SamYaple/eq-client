use super::*;
use std::time::Duration;

struct BuffFacts;

impl SpellCatalog for BuffFacts {
    fn timing(&self, _: u32) -> Option<SpellTiming> {
        None
    }
    fn instant_effect(&self, spell: u32) -> bool {
        spell == 42
    }
    fn feigns(&self, _: u32) -> bool {
        false
    }
    fn buff_band(&self, _: u32) -> Option<crate::buffs::Band> {
        Some(crate::buffs::Band::default())
    }
    fn bard_level(&self, _: u32) -> Option<bool> {
        Some(false)
    }
    fn placement_effects(&self, _: u32) -> Option<[crate::buffs::placement::Effect; 12]> {
        Some([crate::buffs::placement::Effect::default(); 12])
    }
}

#[test]
fn server_order_world_tick_and_own_nonbuff_landing_expire_hints() {
    for boundary in 0..5 {
        let mut world = admitted();
        world.carry_as(crate::GameDialect::Titanium);
        game(
            &mut world,
            WorldEvent::BuffSnapshot(vec![None, None, None, Some(buff(10))]),
        );
        game(
            &mut world,
            WorldEvent::Buff(crate::BuffUpdate {
                applies: crate::buffs::Applies::FadeBySpell,
                entity_id: 9,
                record_type: 2,
                slot: 3,
                spell_id: 42,
                buff: None,
            }),
        );
        let now = Instant::now();
        match boundary {
            0 => world.tick(now, &BuffFacts),
            1..=3 => {
                let (target, flag) = match boundary {
                    2 => (9, 0),
                    3 => (5, 4),
                    _ => (9, 4),
                };
                world.apply(
                    &WorldUpdate::Game(WorldEvent::SpellEffect(effect(target, flag))),
                    now,
                    &BuffFacts,
                );
            }
            _ => (),
        }
        world.apply(
            &WorldUpdate::Game(WorldEvent::SpellEffect(crate::SpellEffect {
                spell_id: 43,
                ..effect(9, 4)
            })),
            now + Duration::from_millis(2),
            &BuffFacts,
        );
        assert_eq!(
            world.buffs().slot_of(43),
            Some(if boundary < 3 { 0 } else { 3 }),
            "boundary {boundary}"
        );
    }
}
