//! The session's side of a movement test: the world, the zone's regions and
//! the server's placements, and the news a session tells them.
use crate::{Online, Placements, ServerPlacement};
use eq_client_assets::regions::ZoneRegions;
use eq_client_core::{
    GameDialect, PlayerState, SpawnState, WorldEvent, WorldPosition, WorldUpdate,
    world::{Changes, ClientWorld, Link, NoSpells, SpellCatalog},
};
use std::time::Instant;

/// What the session has told the client, as much of it as movement reads.
#[derive(Default)]
pub(crate) struct Session {
    /// The world as the session has it.
    pub world: ClientWorld,
    /// The zone's regions.
    pub regions: ZoneRegions,
    /// The session's own switch for online play.
    pub enabled: bool,
    /// The server's placements, as the news told them.
    pub placements: Placements,
}

impl Session {
    /// A session with nothing told yet, its switch as `enabled` says.
    pub(crate) fn new(enabled: bool) -> Self {
        Self {
            enabled,
            ..Self::default()
        }
    }

    /// The world as the session has it.
    pub(crate) const fn world(&self) -> &ClientWorld {
        &self.world
    }

    /// The server's last placement for this admission, while connected.
    pub(crate) fn server_placement(&self) -> Option<ServerPlacement> {
        self.placements.last(&self.world)
    }

    /// The count of placements and resets.
    pub(crate) const fn placement_revision(&self) -> u64 {
        self.placements.revision()
    }

    /// What a frame reads of it.
    pub(crate) fn view(&self) -> Online<'_> {
        Online {
            world: &self.world,
            regions: &self.regions,
            enabled: self.enabled,
            server_placement: self.server_placement(),
            placement_revision: self.placement_revision(),
        }
    }

    /// Applies one update at `now` and hands back what it changed.
    pub(crate) fn apply_at(
        &mut self,
        update: &WorldUpdate,
        now: Instant,
        spells: &dyn SpellCatalog,
    ) -> Changes {
        let changes = self.world.apply(update, now, spells);
        self.placements.observe(&self.world, &changes);
        changes
    }

    /// Applies one update.
    pub(crate) fn apply(&mut self, update: &WorldUpdate) {
        self.apply_at(update, Instant::now(), &NoSpells);
    }

    /// Applies session news to the world.
    pub(crate) fn news(&mut self, events: impl IntoIterator<Item = WorldEvent>) {
        self.news_at(events, Instant::now());
    }

    /// Applies session news to the world as if it arrived at `now`.
    pub(crate) fn news_at(&mut self, events: impl IntoIterator<Item = WorldEvent>, now: Instant) {
        for event in events {
            self.apply_at(&WorldUpdate::Game(event), now, &NoSpells);
        }
    }

    /// Selects the native generation before the admission.
    pub(crate) fn generation(&mut self, generation: GameDialect) {
        self.world.carry_as(generation);
    }

    /// Admits this player in this session, connected, in a zone that offers
    /// every capability.
    pub(crate) fn admit(&mut self, session_id: u64, player: PlayerState) {
        self.world
            .plan_inventory_as(Some(eq_client_core::inventory::MoveRules::EqEmu));
        self.news([WorldEvent::Entered {
            capabilities: eq_client_core::Capability::ALL.to_vec(),
            choices: Vec::new(),
            session_id,
            zone: "qeytoqrg".into(),
            player: Box::new(player),
            far_clip: None,
            spell_landing_flag: None,
            zone_id: 0,
        }]);
        self.connect(true);
    }

    /// Connects or disconnects the session without ending it.
    pub(crate) fn connect(&mut self, connected: bool) {
        self.apply(&WorldUpdate::Connection(if connected {
            Link::Connected
        } else {
            Link::Entering
        }));
    }

    /// Puts the player where the server says.
    pub(crate) fn place(&mut self, position: WorldPosition) {
        let spawn_id = self.world.player().expect("an admitted player").spawn_id;
        self.news([WorldEvent::Position {
            spawn_id,
            position,
            velocity: [0.0; 3],
            forward: 0.0,
            turn: 0.0,
        }]);
    }

    /// Puts one spawn in the zone under its own spawn ID.
    pub(crate) fn spawn_entry(&mut self, spawn_id: u16, spawn: SpawnState) {
        assert_eq!(spawn.spawn_id, spawn_id, "a spawn is kept under its own ID");
        self.news([WorldEvent::Spawns(vec![spawn])]);
    }

    /// The player selects this spawn, or nothing.
    pub(crate) fn select_target(&mut self, spawn: Option<u16>) {
        self.world.select_target(spawn);
    }
}

/// A level 1 human player with this spawn ID, 6 units tall, at the origin.
pub(crate) fn player(spawn_id: u16) -> PlayerState {
    super::player(spawn_id, WorldPosition::default())
}

/// The player's pet: a level 1 earth elemental with this spawn ID, at the
/// origin, owned by this spawn.
pub(crate) fn pet(spawn_id: u16, owner: u16) -> SpawnState {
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
