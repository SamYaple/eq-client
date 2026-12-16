use super::OnlineState;
use eq_client_core::{
    CastAnswer, PlayerState, SpawnState, WorldEvent, WorldPosition, WorldUpdate, stamp::Admitted,
    world::NoSpells,
};
use std::time::Instant;

/// Puts a world a test built in place of the session's.
pub(crate) fn set_world(state: &mut OnlineState, world: eq_client_core::world::ClientWorld) {
    state.world = world;
}

/// Selects the native generation before synthetic admission/door news.
pub(crate) fn generation(state: &mut OnlineState, generation: eq_client_core::GameDialect) {
    state.world.carry_as(generation);
}

pub(crate) fn empty_carried_coins(state: &mut OnlineState) {
    use eq_client_core::Coins;
    news(
        state,
        [
            WorldEvent::Coins(Coins::default()),
            WorldEvent::CoinsElsewhere {
                cursor: Coins::default(),
                bank: Coins::default(),
                given: Coins::default(),
                offered: Coins::default(),
            },
        ],
    );
}

/// Applies one update as the session's receiver hands it over.
pub(crate) fn apply(state: &mut OnlineState, update: &WorldUpdate) {
    let changes = state.world.apply(update, Instant::now(), &NoSpells);
    state.observe_server_placement(&changes);
}

/// The answer to a movement sample created at `created`.
pub(crate) fn motion_sent(
    session_id: u64,
    created: Instant,
    position: WorldPosition,
    refused: Option<String>,
) -> WorldEvent {
    WorldEvent::MotionAnswer(Admitted {
        session_id,
        event: eq_client_core::movement::MotionAnswer::Sent {
            created,
            position,
            refused,
        },
    })
}

/// Applies session news to the world.
pub(crate) fn news(state: &mut OnlineState, events: impl IntoIterator<Item = WorldEvent>) {
    news_at(state, events, Instant::now());
}

/// Applies session news to the world with this spell data, as the
/// receiver does with the loaded spell file.
pub(crate) fn news_with(
    state: &mut OnlineState,
    events: impl IntoIterator<Item = WorldEvent>,
    spells: &dyn eq_client_core::world::SpellCatalog,
) {
    for event in events {
        let changes = state
            .world
            .apply(&WorldUpdate::Game(event), Instant::now(), spells);
        state.observe_server_placement(&changes);
    }
}

/// Applies session news to the world as if it arrived at `now`.
pub(crate) fn news_at(
    state: &mut OnlineState,
    events: impl IntoIterator<Item = WorldEvent>,
    now: Instant,
) {
    for event in events {
        let changes = state.world.apply(&WorldUpdate::Game(event), now, &NoSpells);
        state.observe_server_placement(&changes);
    }
}

/// A level 1 human player with this spawn ID, at the origin.
pub(crate) fn player(spawn_id: u16) -> PlayerState {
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

/// Apply the session's admitted count, including stale admissions in tests.
pub(crate) fn pending_asks(state: &mut OnlineState, session_id: u64, count: u32) {
    news(
        state,
        [WorldEvent::AbilityAnswer(Admitted {
            session_id,
            event: eq_client_core::abilities::AbilityAnswer::PendingAsks { count },
        })],
    );
}

/// Connects or disconnects the session without ending it.
pub(crate) fn connect(state: &mut OnlineState, connected: bool) {
    link(
        state,
        if connected {
            eq_client_core::world::Link::Connected
        } else {
            eq_client_core::world::Link::Entering
        },
    );
}

/// Puts the session's connection where this says, such as ended.
pub(crate) fn link(state: &mut OnlineState, link: eq_client_core::world::Link) {
    state
        .world
        .apply(&WorldUpdate::Connection(link), Instant::now(), &NoSpells);
}

/// Starts loading the admitted zone's scene in the background, as zone
/// entry does; it fails once the returned sender sends or drops.
pub(crate) fn hold_scene(state: &mut OnlineState) -> std::sync::mpsc::Sender<()> {
    let (release, wait) = std::sync::mpsc::channel();
    state
        .loading
        .start(state.world.session_id().unwrap_or_default(), move || {
            let _ = wait.recv();
            Err("Synthetic scene".into())
        });
    release
}

/// Takes the background load's result if it is done, as receiving the
/// next batch does; says whether it was.
pub(crate) fn take_scene(state: &mut OnlineState) -> bool {
    state.loading.poll(state.world.session_id()).is_some()
}

/// Admits this player in this session, connected.
pub(crate) fn admit(state: &mut OnlineState, session_id: u64, player: PlayerState) {
    enter(state, session_id, player, None);
}

/// Admits this player in this session, connected, in a zone with this far clip.
pub(crate) fn enter(
    state: &mut OnlineState,
    session_id: u64,
    player: PlayerState,
    far_clip: Option<f32>,
) {
    enter_with(
        state,
        session_id,
        player,
        far_clip,
        eq_client_core::Capability::ALL.to_vec(),
    );
}

/// Admits this player in this session, connected, with the capabilities
/// a server type's session lists.
pub(crate) fn enter_with(
    state: &mut OnlineState,
    session_id: u64,
    player: PlayerState,
    far_clip: Option<f32>,
    capabilities: Vec<eq_client_core::Capability>,
) {
    state.plan_inventory_as(Some(eq_client_core::inventory::MoveRules::EqEmu));
    news(
        state,
        [WorldEvent::Entered {
            capabilities,
            choices: Vec::new(),
            session_id,
            zone: "qeytoqrg".into(),
            player: Box::new(player),
            far_clip,
            spell_landing_flag: None,
            zone_id: 0,
        }],
    );
    connect(state, true);
}

/// Puts spawns in the zone.
pub(crate) fn spawns(state: &mut OnlineState, spawns: Vec<SpawnState>) {
    news(state, [WorldEvent::Spawns(spawns)]);
}

/// Puts one spawn in the zone under its own spawn ID.
pub(crate) fn spawn_entry(state: &mut OnlineState, spawn_id: u16, spawn: SpawnState) {
    assert_eq!(spawn.spawn_id, spawn_id, "a spawn is kept under its own ID");
    spawns(state, vec![spawn]);
}

/// Applies a door update as if it arrived at `now`.
pub(crate) fn doors(
    state: &mut OnlineState,
    update: &eq_client_core::doors::DoorUpdate,
    now: Instant,
) {
    news_at(state, [WorldEvent::Doors(update.clone())], now);
}

/// Applies a ground-object update.
pub(crate) fn objects(state: &mut OnlineState, update: &eq_client_core::ground::ObjectUpdate) {
    news(state, [WorldEvent::Objects(update.clone())]);
}

/// Moves the player as a server correction would, changing what `change` does.
pub(crate) fn place_axis(state: &mut OnlineState, change: impl FnOnce(&mut WorldPosition)) {
    let mut position = state.world.player().expect("an admitted player").position;
    change(&mut position);
    place(state, position);
}

/// Puts the player where the server says.
pub(crate) fn place(state: &mut OnlineState, position: WorldPosition) {
    let spawn_id = state.world.player().expect("an admitted player").spawn_id;
    news(
        state,
        [WorldEvent::Position {
            spawn_id,
            position,
            velocity: [0.0; 3],
            forward: 0.0,
            turn: 0.0,
        }],
    );
}

/// Sets the player's mana and endurance, as a resource report would.
pub(crate) fn resources(state: &mut OnlineState, mana: u32, endurance: u32) {
    news(state, [WorldEvent::Resources { mana, endurance }]);
}

/// Gives the player these buffs in their server slots.
pub(crate) fn buffs(
    state: &mut OnlineState,
    slots: std::collections::BTreeMap<u32, eq_client_core::Buff>,
) {
    let size = slots.keys().max().map_or(0, |slot| *slot as usize + 1);
    let mut table = vec![None; size];
    for (slot, buff) in slots {
        table[slot as usize] = Some(buff);
    }
    news(state, [WorldEvent::BuffSnapshot(table)]);
}

/// Reports a change to the player's inventory.
pub(crate) fn inventory(
    state: &mut OnlineState,
    update: eq_client_core::inventory::InventoryUpdate,
) {
    news(state, [WorldEvent::Inventory(update)]);
}

/// Gives the player this spellbook.
pub(crate) fn book(state: &mut OnlineState, book: eq_client_core::SpellBook) {
    news(state, [WorldEvent::SpellBook(book)]);
}

/// Reports how the spellbook change in flight stands.
pub(crate) fn book_action(state: &mut OnlineState, status: eq_client_core::BookActionStatus) {
    news(state, [WorldEvent::BookAction(status)]);
}

/// Delivers a book result to both the world and the outgoing queue.
pub(crate) fn book_news(
    state: &mut OnlineState,
    outbox: &crate::outbox::Outbox,
    event: WorldEvent,
) {
    outbox.book_news(&event, state.world.session_id());
    news(state, [event]);
}

/// Reports a spell notice.
pub(crate) fn spell(state: &mut OnlineState, update: eq_client_core::SpellUpdate) {
    news(state, [WorldEvent::Spell(update)]);
}

/// Holds a cast request for this spell until it is answered.
pub(crate) fn pending_cast(state: &mut OnlineState, spell_id: Option<u32>) {
    let session_id = state.world.session_id().expect("an admission");
    news(
        state,
        [WorldEvent::CastAnswer(Admitted {
            session_id,
            event: CastAnswer::Pending {
                spell_id,
                gem: None,
            },
        })],
    );
}

/// Settle a real proposed local casting choice; never set policy optimistically.
pub(crate) fn casting_options(state: &mut OnlineState, enabled: bool) {
    let now = std::time::Instant::now();
    let Some(command) = state.casting_options_request(enabled, now) else {
        return;
    };
    state.casting_options_submitted(&command, now);
    let eq_client_core::CastCommand::SetOptions { request_id, .. } = command else {
        panic!("a casting choice");
    };
    let session_id = state.world().session_id().unwrap();
    news(
        state,
        [WorldEvent::CastAnswer(Admitted {
            session_id,
            event: CastAnswer::OptionsApplied {
                request_id,
                options: eq_client_core::CastingOptions {
                    act_while_casting: enabled,
                },
            },
        })],
    );
}
