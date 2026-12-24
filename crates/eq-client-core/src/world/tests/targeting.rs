//! Which spawns the player may choose, and which one a typed name picks.
use super::*;
use crate::{GameDialect, targeting::*};

const OWN: u16 = 9;

/// The player at the origin of a zone with this far clip, and these spawns.
fn zone(far_clip: Option<f32>, spawns: Vec<SpawnState>) -> ClientWorld {
    let mut world = ClientWorld::default();
    populate(&mut world, Vec::new(), far_clip, spawns);
    world
}

fn populate(
    world: &mut ClientWorld,
    offered: Vec<crate::Capability>,
    clip: Option<f32>,
    spawns: Vec<SpawnState>,
) {
    let mut event = super::entered_on(world.generation(), 1);
    if let WorldEvent::Entered {
        capabilities,
        far_clip,
        ..
    } = &mut event
    {
        *capabilities = offered;
        *far_clip = clip;
    }
    game(world, event);
    connection(world, true, false);
    game(world, WorldEvent::Spawns(spawns));
}

fn named(id: u16, name: &str, x: f32, z: f32) -> SpawnState {
    SpawnState {
        name: name.into(),
        position: WorldPosition {
            x,
            z,
            ..WorldPosition::default()
        },
        ..spawn(id)
    }
}

fn nearest(world: &ClientWorld, ids: &[u16], query: &str) -> Option<u16> {
    nearest_named(world, false, ids, query)
}

#[test]
fn titanium_full_name_in_another_case_precedes_a_nearer_prefix() {
    let world = zone(
        Some(325.0),
        vec![named(2, "Pixie001", 3.0, 0.0), named(3, "Pixie", 18.0, 0.0)],
    );
    for query in ["Pixie", "pixie", "PIXIE"] {
        assert_eq!(nearest(&world, &[2, 3], query), Some(3));
    }
    assert_eq!(nearest(&world, &[2], "pixie"), Some(2));
}

#[test]
fn titanium_prefix_keeps_the_article_and_chooses_the_nearest_in_three_dimensions() {
    let world = zone(
        Some(325.0),
        vec![
            named(2, "a_pixie001", 2.0, 12.0),
            named(3, "#a_pixie002", 5.0, 0.0),
            named(4, "a_pixie003", -5.0, 0.0),
        ],
    );
    assert_eq!(nearest(&world, &[2, 3, 4], "A piX"), Some(3));
    // Equal distances keep the caller's order.
    assert_eq!(nearest(&world, &[2, 4, 3], "a pixie"), Some(4));
    assert_eq!(nearest(&world, &[2, 3, 4], "a pixie001"), Some(2));
    assert_eq!(nearest(&world, &[2, 3, 4], "pixie"), None);
    assert_eq!(nearest(&world, &[2, 3, 4], "unicorn"), None);
}

#[test]
fn named_corpses_accept_either_possessive_spelling() {
    let corpse = |id, kind, name: &str, x| SpawnState {
        kind,
        ..named(id, name, x, 0.0)
    };
    let world = zone(
        Some(325.0),
        vec![
            corpse(2, SpawnKind::NpcCorpse, "Example`s_corpse00", 0.0),
            corpse(3, SpawnKind::PlayerCorpse, "Other's_corpse01", 0.0),
            corpse(4, SpawnKind::NpcCorpse, "Distant's_corpse00", 397.0),
        ],
    );
    for (query, id) in [
        ("Example's corpse", 2),
        ("Example`s corpse", 2),
        ("Other's corpse01", 3),
        ("Other`s corpse01", 3),
    ] {
        assert_eq!(nearest(&world, &[2, 3], query), Some(id));
        assert_eq!(nearest(&world, &[], query), None);
    }
    let eligible = targetable(&world, false, [2, 3, 4]);
    assert_eq!(nearest(&world, &eligible, "Example's corpse"), Some(2));
    assert_eq!(nearest(&world, &eligible, "Distant's corpse"), None);
}

#[test]
fn a_name_is_the_shown_or_the_full_server_name() {
    let world = zone(
        None,
        vec![
            named(2, "a_whiskered_bat002", 0.0, 0.0),
            named(3, "a_whiskered_bat005", 0.0, 0.0),
        ],
    );
    assert_eq!(nearest(&world, &[2, 3], "a whiskered bat"), Some(2));
    assert_eq!(nearest(&world, &[2, 3], "a whiskered bat005"), Some(3));
    assert_eq!(nearest(&world, &[2, 3], "a whiskered bat009"), None);
}

#[test]
fn the_players_own_full_name_needs_no_spawn_but_a_prefix_of_it_does() {
    let world = zone(None, Vec::new());
    assert_eq!(world.player().unwrap().name, "Example");
    assert_eq!(nearest(&world, &[], "EXAMPLE"), Some(OWN));
    assert_eq!(nearest(&world, &[], "exam"), None);
}

#[test]
fn takp_picks_the_shortest_cleaned_name_at_any_range() {
    let world = zone(
        None,
        vec![
            named(2, "a_bat_wing001", 2000.0, 0.0),
            named(3, "a_bat002", 3000.0, 0.0),
            named(4, "a_bat003", 4000.0, 0.0),
            SpawnState {
                invisible: true,
                ..named(5, "a_ba#004", 5000.0, 0.0)
            },
        ],
    );
    // Two names tie at the shortest; the lower spawn ID wins, and the
    // invisible, shorter one is passed over.
    assert_eq!(shortest_named(&world, "A BA"), Some(3));
    assert_eq!(shortest_named(&world, "a bat wing"), Some(2));
    // Digits in the text are dropped as they are from the names.
    assert_eq!(shortest_named(&world, "a bat003"), Some(3));
    assert_eq!(shortest_named(&world, "a cat"), None);
    // Titanium's rule picks only among the spawns it is given: an exact full
    // name first, in any case, else the nearest of the prefix matches.
    assert_eq!(nearest(&world, &[], "a bat"), None);
    assert_eq!(nearest(&world, &[2, 3, 4], "a bat003"), Some(4));
    assert_eq!(nearest(&world, &[2, 3, 4], "a bat"), Some(2));
    assert_eq!(nearest(&world, &[3, 4], "A BAT"), Some(3));
    assert_eq!(nearest(&world, &[3, 4], "A BAT003"), Some(4));
}

#[test]
fn spawns_past_the_zones_far_clip_cannot_be_targeted() {
    let zone = |far_clip| {
        zone(
            far_clip,
            vec![named(2, "a_bat", 90.0, 0.0), named(3, "a_bat", 110.0, 0.0)],
        )
    };
    assert_eq!(targetable(&zone(None), false, [2, 3]), [2, 3]);
    assert_eq!(targetable(&zone(Some(100.0)), false, [2, 3]), [2]);
}

#[test]
fn only_a_session_can_withhold_targeting() {
    let world = zone(None, vec![named(2, "a_bat", 0.0, 0.0)]);
    assert_eq!(unavailable(&world, false, 2), None);
    assert_eq!(
        unavailable(&world, true, 2),
        Some(crate::outbox::UNAVAILABLE)
    );
    assert_eq!(
        unavailable(&world, false, 3),
        Some("This entity is no longer present")
    );
    let mut offered = ClientWorld::default();
    populate(
        &mut offered,
        vec![crate::Capability::Targeting],
        None,
        vec![named(2, "a_bat", 0.0, 0.0)],
    );
    assert_eq!(unavailable(&offered, true, 2), None);
    assert_eq!(targetable(&offered, true, [2, 3]), [2]);
    assert_eq!(clickable(&offered, true, [2, 3]), [2]);
    let away = ClientWorld::default();
    assert_eq!(
        unavailable(&away, false, 2),
        Some(crate::outbox::Refusal::Away.text())
    );
}

/// A zone of the given generation holding NPCs 2 to 8 with no body type,
/// then body types 1, 11, 60, 65, 67 and 64.
fn body_type_zone(generation: GameDialect) -> ClientWorld {
    let bodies = [
        (2, None),
        (3, Some(1)),
        (4, Some(11)),
        (5, Some(60)),
        (6, Some(65)),
        (7, Some(67)),
        (8, Some(64)),
    ];
    let mut world = ClientWorld::default();
    world.carry_as(generation);
    populate(
        &mut world,
        Vec::new(),
        None,
        bodies
            .into_iter()
            .map(|(id, body_type)| SpawnState {
                body_type,
                ..spawn(id)
            })
            .collect(),
    );
    world
}

#[test]
fn titanium_refuses_the_body_types_its_target_setter_does_and_a_click_still_meets_them() {
    let world = body_type_zone(GameDialect::Titanium);
    assert_eq!(targetable(&world, false, 2..=8), [2, 3, 8]);
    assert_eq!(clickable(&world, false, 2..=8), [2, 3, 4, 5, 6, 7, 8]);
    for id in 4..=7 {
        assert_eq!(
            unavailable(&world, false, id),
            Some(REFUSED_BY_BODY),
            "{id}"
        );
        assert!(refused_by_body(&world, id), "{id}");
    }
    assert!(!refused_by_body(&world, 2) && !refused_by_body(&world, 8));
    // Interaction 0x4a7356 passes over 11, 65 and 67 only.
    assert_eq!(
        (2..=8)
            .filter(|id| !interacts(&world, *id))
            .collect::<Vec<_>>(),
        [4, 6, 7]
    );
}

#[test]
fn eqmac_refuses_what_its_servers_do_and_an_unknown_body_type_targets_as_before() {
    let world = body_type_zone(GameDialect::EqMac);
    assert_eq!(targetable(&world, false, 2..=8), [2, 3, 6, 8]);
    assert_eq!(clickable(&world, false, 2..=8), [2, 3, 4, 5, 6, 7, 8]);
    assert!((2..=8).all(|id| interacts(&world, id)));
    let titanium = body_type_zone(GameDialect::Titanium);
    assert_eq!(unavailable(&titanium, false, 2), None);
}
