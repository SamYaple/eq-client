use super::*;
use crate::purchases::ADVENTURE_MERCHANT_CLASS;
use crate::services::Service;

#[test]
fn a_spawn_opens_what_its_kind_and_class_say() {
    let of = |kind, class| {
        Service::of(&SpawnState {
            kind,
            class,
            ..spawn(8)
        })
    };
    for (class, service) in [
        (Some(1), None),
        (Some(19), None),
        (Some(20), Some(Service::Guildmaster)),
        (Some(35), Some(Service::Guildmaster)),
        (Some(36), None),
        (Some(40), Some(Service::Banker)),
        (Some(41), Some(Service::Merchant)),
        (
            Some(ADVENTURE_MERCHANT_CLASS),
            Some(Service::AdventureMerchant),
        ),
        (None, None),
    ] {
        assert_eq!(of(SpawnKind::Npc, class), service, "{class:?}");
        assert_eq!(of(SpawnKind::Player, class), None, "{class:?}");
        for corpse in [SpawnKind::NpcCorpse, SpawnKind::PlayerCorpse] {
            assert_eq!(of(corpse, class), Some(Service::Corpse), "{class:?}");
        }
    }
}
