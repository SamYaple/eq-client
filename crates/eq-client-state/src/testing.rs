//! World fixtures for tests: a player, a pet, and an admission.
use eq_client_core::{
    PlayerState, SpawnState, WorldEvent, WorldPosition, WorldUpdate, world::ClientWorld,
};

/// A level 1 human player with this spawn ID, at the origin.
pub fn player(spawn_id: u16) -> PlayerState {
    PlayerState {
        name: "Example".into(),
        titanium_environment: None,
        titanium_profile_type: None,
        titanium_profile_expansions: None,
        titanium_aa_game_master: None,
        base_attributes: None,
        deity: None,
        class: Some(1),
        spawn_id,
        race: 1,
        gender: 0,
        level: 1,
        position: WorldPosition::default(),
        mana: 0,
        endurance: Some(0),
        skills: None,
        practice_points: None,
        languages: None,
        intoxication: None,
        disciplines: None,
        spell_refresh_ms: None,
        memorized_spells: [None; 8],
        size: 6.0,
        walk_speed: 0.0,
        run_speed: 0.0,
        hp_percent: Some(100),
        appearance: eq_client_core::outfit::Appearance::default(),
        listing: eq_client_core::listing::Listing::default(),
        name_parts: eq_client_core::names::NameParts::default(),
        posture: None,
    }
}

/// The player's pet: a level 1 earth elemental with this spawn ID, at
/// the origin, owned by this spawn.
pub fn pet(spawn_id: u16, owner: u16) -> SpawnState {
    SpawnState {
        body_type: None,
        class: Some(1),
        spawn_id,
        name: "Gabober000".into(),
        kind: eq_client_core::SpawnKind::Npc,
        race: 75,
        gender: 2,
        position: WorldPosition::default(),
        velocity: [0.0; 3],
        forward: 0.0,
        walk_speed: 0.0,
        run_speed: 0.0,
        size: 0.0,
        invisible: false,
        appearance: eq_client_core::outfit::Appearance::default(),
        level: 1,
        listing: eq_client_core::listing::Listing::default(),
        name_parts: eq_client_core::names::NameParts::default(),
        pet_owner: Some(owner),
        hp_percent: Some(100),
        posture: None,
    }
}

/// Admits `player` in admission `session_id` to `world`, connected, in a
/// zone that offers every capability.
pub fn enter(world: &mut ClientWorld, session_id: u64, player: PlayerState) {
    world.plan_inventory_as(Some(eq_client_core::inventory::MoveRules::EqEmu));
    for update in [
        WorldUpdate::Game(WorldEvent::Entered {
            capabilities: eq_client_core::Capability::ALL.to_vec(),
            choices: Vec::new(),
            session_id,
            zone: "qeytoqrg".into(),
            player: Box::new(player),
            far_clip: None,
            spell_landing_flag: None,
            zone_id: 0,
        }),
        WorldUpdate::Connection(eq_client_core::world::Link::Connected),
    ] {
        world.apply(
            &update,
            std::time::Instant::now(),
            &eq_client_core::world::NoSpells,
        );
    }
}
