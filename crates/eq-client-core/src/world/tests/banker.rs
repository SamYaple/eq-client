//! Which banker the player can use, from where the world has them.
use super::*;

fn banker(id: u16, name: &str, x: f32) -> SpawnState {
    let mut banker = spawn(id);
    banker.name = name.into();
    banker.class = Some(40);
    banker.kind = crate::SpawnKind::Npc;
    banker.position = crate::WorldPosition {
        x,
        ..player(7).position
    };
    banker
}

#[test]
fn the_nearest_banker_in_reach_serves_a_living_player_in_the_world() {
    let here = player(7).position.x;
    let name = |world: &ClientWorld| world.banker_in_reach().map(|banker| banker.name.clone());
    let mut world = admitted();
    assert_eq!(name(&world), None);
    game(
        &mut world,
        WorldEvent::Spawns(vec![
            banker(30, "Far_Banker000", here + 20.0),
            banker(31, "Near_Banker000", here + 5.0),
            banker(32, "Distant_Banker000", here + 21.0),
        ]),
    );
    assert_eq!(name(&world).as_deref(), Some("Near_Banker000"));
    game(&mut world, WorldEvent::Despawn(31));
    assert_eq!(name(&world).as_deref(), Some("Far_Banker000"));
    // Only the one a unit too far is left.
    game(&mut world, WorldEvent::Despawn(30));
    assert_eq!(name(&world), None);
    game(
        &mut world,
        WorldEvent::Spawns(vec![banker(31, "Near_Banker000", here)]),
    );
    assert!(name(&world).is_some());
    world.apply(
        &WorldUpdate::Connection(Link::Ended),
        Instant::now(),
        &NoSpells,
    );
    assert_eq!(name(&world), None);
}
