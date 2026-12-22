//! Test helpers that put a world into an online state.
use super::OnlineState;
use eq_client_core::{
    CastAnswer, PlayerState, SpawnState, WorldEvent, WorldPosition, WorldUpdate, stamp::Admitted,
    world::NoSpells,
};
use std::time::Instant;

pub use crate::testing::{pet, player};

/// Puts a world a test built in place of the session's.
pub fn set_world<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
    world: eq_client_core::world::ClientWorld,
) {
    state.world = world;
}

/// Selects the native generation before synthetic admission/door news.
pub fn generation<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
    generation: eq_client_core::GameDialect,
) {
    state.world.carry_as(generation);
}

/// Plays on by the world's rules with one of them changed.
///
/// # Panics
///
/// Before a player is admitted, when there are no rules to change.
pub fn change_rules<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
    change: impl FnOnce(&mut eq_client_core::server_rules::ServerRules),
) {
    let mut rules = state.world.rules().expect("an admitted player").clone();
    change(&mut rules);
    state.world.play_by(Box::leak(Box::new(rules)));
}

/// Empties the carried and elsewhere coins.
pub fn empty_carried_coins<S: Send + Sync + 'static>(state: &mut OnlineState<S>) {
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
pub fn apply<S: Send + Sync + 'static>(state: &mut OnlineState<S>, update: &WorldUpdate) {
    let changes = state.world.apply(update, Instant::now(), &NoSpells);
    state.observe_server_placement(&changes);
}

/// The answer to a movement sample created at `created`.
pub fn motion_sent(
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
pub fn news<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
    events: impl IntoIterator<Item = WorldEvent>,
) {
    news_at(state, events, Instant::now());
}

/// Applies session news to the world with this spell data, as the
/// receiver does with the loaded spell file.
pub fn news_with<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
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
pub fn news_at<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
    events: impl IntoIterator<Item = WorldEvent>,
    now: Instant,
) {
    for event in events {
        let changes = state.world.apply(&WorldUpdate::Game(event), now, &NoSpells);
        state.observe_server_placement(&changes);
    }
}

/// Apply the session's admitted count, including stale admissions in tests.
pub fn pending_asks<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
    session_id: u64,
    count: u32,
) {
    news(
        state,
        [WorldEvent::AbilityAnswer(Admitted {
            session_id,
            event: eq_client_core::abilities::AbilityAnswer::PendingAsks { count },
        })],
    );
}

/// Connects or disconnects the session without ending it.
pub fn connect<S: Send + Sync + 'static>(state: &mut OnlineState<S>, connected: bool) {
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
pub fn link<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
    link: eq_client_core::world::Link,
) {
    state
        .world
        .apply(&WorldUpdate::Connection(link), Instant::now(), &NoSpells);
}

/// Starts loading the admitted zone's scene in the background, as zone
/// entry does; it fails once the returned sender sends or drops.
pub fn hold_scene<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
) -> std::sync::mpsc::Sender<()> {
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
pub fn take_scene<S: Send + Sync + 'static>(state: &mut OnlineState<S>) -> bool {
    state.loading.poll(state.world.session_id()).is_some()
}

/// Admits this player in this session, connected.
pub fn admit<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
    session_id: u64,
    player: PlayerState,
) {
    enter(state, session_id, player, None);
}

/// Admits this player in this session, connected, in a zone with this far clip.
pub fn enter<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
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

/// Admits this player in this session on this server, connected.
pub fn admit_on<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
    server: eq_client_core::server_rules::Server,
    session_id: u64,
    player: PlayerState,
) {
    let capabilities = eq_client_core::Capability::ALL.to_vec();
    let entered = entered(server, (session_id, player), None, capabilities);
    news(state, [entered]);
    connect(state, true);
}

/// Admits this player in this session, connected, with the capabilities
/// a server type's session lists.
pub fn enter_with<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
    session_id: u64,
    player: PlayerState,
    far_clip: Option<f32>,
    capabilities: Vec<eq_client_core::Capability>,
) {
    let server = eq_client_core::stand_in_server(state.world.generation());
    let entered = entered(server, (session_id, player), far_clip, capabilities);
    news(state, [entered]);
    connect(state, true);
}

fn entered(
    server: eq_client_core::server_rules::Server,
    (session_id, player): (u64, PlayerState),
    far_clip: Option<f32>,
    capabilities: Vec<eq_client_core::Capability>,
) -> WorldEvent {
    WorldEvent::Entered {
        capabilities,
        choices: Vec::new(),
        session_id,
        zone: "qeytoqrg".into(),
        player: Box::new(player),
        far_clip,
        server,
        zone_id: 0,
    }
}

/// Puts spawns in the zone.
pub fn spawns<S: Send + Sync + 'static>(state: &mut OnlineState<S>, spawns: Vec<SpawnState>) {
    news(state, [WorldEvent::Spawns(spawns)]);
}

/// Puts one spawn in the zone under its own spawn ID.
///
/// # Panics
///
/// When the spawn carries another ID.
pub fn spawn_entry<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
    spawn_id: u16,
    spawn: SpawnState,
) {
    assert_eq!(spawn.spawn_id, spawn_id, "a spawn is kept under its own ID");
    spawns(state, vec![spawn]);
}

/// Applies a door update as if it arrived at `now`.
pub fn doors<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
    update: &eq_client_core::doors::DoorUpdate,
    now: Instant,
) {
    news_at(state, [WorldEvent::Doors(update.clone())], now);
}

/// Applies a ground-object update.
pub fn objects<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
    update: &eq_client_core::ground::ObjectUpdate,
) {
    news(state, [WorldEvent::Objects(update.clone())]);
}

/// Moves the player as a server correction would, changing what `change` does.
///
/// # Panics
///
/// Without an admitted player.
pub fn place_axis<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
    change: impl FnOnce(&mut WorldPosition),
) {
    let mut position = state.world.player().expect("an admitted player").position;
    change(&mut position);
    place(state, position);
}

/// Puts the player where the server says.
///
/// # Panics
///
/// Without an admitted player.
pub fn place<S: Send + Sync + 'static>(state: &mut OnlineState<S>, position: WorldPosition) {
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
pub fn resources<S: Send + Sync + 'static>(state: &mut OnlineState<S>, mana: u32, endurance: u32) {
    news(state, [WorldEvent::Resources { mana, endurance }]);
}

/// Gives the player these buffs in their server slots.
pub fn buffs<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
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
pub fn inventory<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
    update: eq_client_core::inventory::InventoryUpdate,
) {
    news(state, [WorldEvent::Inventory(update)]);
}

/// Gives the player this spellbook.
pub fn book<S: Send + Sync + 'static>(state: &mut OnlineState<S>, book: eq_client_core::SpellBook) {
    news(state, [WorldEvent::SpellBook(book)]);
}

/// Reports how the spellbook change in flight stands.
pub fn book_action<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
    status: eq_client_core::BookActionStatus,
) {
    news(state, [WorldEvent::BookAction(status)]);
}

/// Delivers a book result to both the world and the outgoing queue.
pub fn book_news<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
    outbox: &crate::outbox::Outbox,
    event: WorldEvent,
) {
    outbox.book_news(&event, state.world.session_id());
    news(state, [event]);
}

/// Reports a spell notice.
pub fn spell<S: Send + Sync + 'static>(
    state: &mut OnlineState<S>,
    update: eq_client_core::SpellUpdate,
) {
    news(state, [WorldEvent::Spell(update)]);
}

/// Holds a cast request for this spell until it is answered.
///
/// # Panics
///
/// Without an admission.
pub fn pending_cast<S: Send + Sync + 'static>(state: &mut OnlineState<S>, spell_id: Option<u32>) {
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
///
/// # Panics
///
/// When the world proposes another command, or without an admission.
pub fn casting_options<S: Send + Sync + 'static>(state: &mut OnlineState<S>, enabled: bool) {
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
