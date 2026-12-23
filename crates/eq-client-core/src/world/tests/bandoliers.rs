use super::*;
use crate::{
    bandolier::{Bandolier, BandolierAnswer, BandolierSet, SETS},
    stamp::Admitted,
};

fn told(names: [&str; SETS]) -> WorldEvent {
    WorldEvent::Bandoliers(Box::new(names.map(|name| {
        (!name.is_empty()).then(|| BandolierSet {
            name: name.into(),
            items: [const { None }; 4],
        })
    })))
}

/// The server offers to take the player to another zone.
fn leaving() -> WorldEvent {
    WorldEvent::ZoneTransfer(crate::ZoneOffer {
        zone_id: 2,
        instance_id: 0,
        position: WorldPosition::default(),
        reason: 0,
        to_bind: false,
        solicited: true,
    })
}

/// The name of each set known, in its place.
fn known(world: &ClientWorld) -> Option<Vec<Option<&str>>> {
    world.bandolier().sets().map(|sets| {
        sets.iter()
            .map(|set| set.as_ref().map(|set| set.name.as_str()))
            .collect()
    })
}

/// The session tells the sets between the entry and the connection, at login
/// and in every later zone.
#[test]
fn the_sets_told_with_a_zone_entry_are_kept_when_the_connection_follows() {
    let mut world = ClientWorld::default();
    let early = game(&mut world, told(["Early", "", "", ""]));
    assert!(early.ignored());
    assert_eq!(*world.bandolier(), Bandolier::Untold);

    for (session_id, name) in [(1, "Melee"), (2, "Bow")] {
        game(&mut world, entered(session_id));
        assert_eq!(*world.bandolier(), Bandolier::Untold);
        assert!(!world.connected());
        assert!(!game(&mut world, told([name, "", "", ""])).ignored());
        connection(&mut world, true, false);
        assert_eq!(known(&world), Some(vec![Some(name), None, None, None]));
        assert_eq!(world.bandolier().vacant(), Some(1));

        // Zoning keeps them, and takes none until the next entry.
        game(&mut world, leaving());
        assert!(game(&mut world, told(["Late", "", "", ""])).ignored());
        assert_eq!(world.bandolier().set(0).unwrap().name, name);
    }

    game(&mut world, entered(3));
    assert!(!game(&mut world, WorldEvent::BandoliersUnknown).ignored());
    connection(&mut world, true, false);
    assert_eq!(*world.bandolier(), Bandolier::Unknown);

    // A link lost during the entry closes it.
    game(&mut world, entered(4));
    connection(&mut world, false, true);
    assert!(game(&mut world, told(["Late", "", "", ""])).ignored());
    assert_eq!(*world.bandolier(), Bandolier::Untold);
}

#[test]
fn the_newest_telling_is_every_set_until_the_admission_ends() {
    let mut world = admitted();
    assert_eq!(*world.bandolier(), Bandolier::Untold);
    assert_eq!(world.bandolier().vacant(), None);
    game(&mut world, told(["Melee", "", "Bow", ""]));
    assert_eq!(world.bandolier().vacant(), Some(1));
    let places: Vec<_> = world.bandolier().named().map(|(place, _)| place).collect();
    assert_eq!(places, [0, 2]);
    assert_eq!(
        known(&world),
        Some(vec![Some("Melee"), None, Some("Bow"), None])
    );
    assert_eq!(world.bandolier().set(2).unwrap().name, "Bow");
    assert!(world.bandolier().set(1).is_none() && world.bandolier().set(4).is_none());
    // A clear tells all four again.
    game(&mut world, told(["", "", "Bow", ""]));
    assert_eq!(known(&world), Some(vec![None, None, Some("Bow"), None]));

    game(&mut world, entered(2));
    assert_eq!(*world.bandolier(), Bandolier::Untold);
    connection(&mut world, true, false);
    game(&mut world, WorldEvent::BandoliersUnknown);
    assert_eq!(*world.bandolier(), Bandolier::Unknown);
    game(&mut world, told(["Melee", "", "", ""]));
    connection(&mut world, false, true);
    assert_eq!(*world.bandolier(), Bandolier::Untold);
}

#[test]
fn a_refusal_is_told_only_in_its_own_admission_and_changes_no_set() {
    let mut world = admitted();
    game(&mut world, told(["Melee", "", "", ""]));
    let refused = |session_id| {
        WorldEvent::BandolierAnswer(Admitted {
            session_id,
            event: BandolierAnswer::Refused {
                reason: "There is no room.".into(),
                string_id: Some(9342),
            },
        })
    };
    assert_eq!(
        game(&mut world, refused(1)).notices,
        [Notice::BandolierRefused {
            reason: "There is no room.".into(),
            string_id: Some(9342),
        }]
    );
    assert_eq!(world.bandolier().set(0).unwrap().name, "Melee");
    let stale = game(&mut world, refused(9));
    assert!(stale.ignored() && stale.notices.is_empty());
}
