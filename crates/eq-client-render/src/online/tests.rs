mod local_notices;
mod target_end;
use super::*;
use eq_client_core::stamp::Stamped;
use eq_client_core::{CastAnswer, ZoningAnswer};

mod report_echoes;

#[test]
fn memorization_polls_only_active_admitted_preparation_with_the_update_timestamp() {
    use eq_client_core::{BookActionStatus, ClientCommand, MemorizationProgress};
    let mut state = OnlineState::new(true);
    testing::admit(&mut state, 5, testing::player(7));
    let (sender, sent) = std::sync::mpsc::sync_channel(8);
    let outbox = crate::outbox::Outbox::new(Some(sender));
    let now = std::time::Instant::now();
    poll_memorization(state.world(), &outbox, now);
    assert!(sent.try_recv().is_err());
    testing::book_action(&mut state, BookActionStatus::Preparing);
    // Preparing alone can also mean a scribe or an older caller.
    poll_memorization(state.world(), &outbox, now);
    assert!(sent.try_recv().is_err());
    testing::news(
        &mut state,
        [WorldEvent::CastAnswer(Admitted {
            session_id: 5,
            event: CastAnswer::Memorization {
                progress: Some(MemorizationProgress {
                    gem: 0,
                    spell_id: 42,
                    remaining: 92,
                    approximate: false,
                }),
            },
        })],
    );
    poll_memorization(state.world(), &outbox, now);
    assert!(
        matches!(sent.try_recv(), Ok(ClientCommand::Spellbook(Stamped { stamp: Stamp { session_id: 5, created }, command: SpellbookCommand::Poll })) if created == now)
    );
    testing::connect(&mut state, false);
    poll_memorization(state.world(), &outbox, now);
    assert!(sent.try_recv().is_err());
    testing::connect(&mut state, true);
    testing::book_action(&mut state, BookActionStatus::AwaitingReply);
    poll_memorization(state.world(), &outbox, now);
    assert!(sent.try_recv().is_err());
    testing::book_action(&mut state, BookActionStatus::Cancelled("Standing".into()));
    poll_memorization(state.world(), &outbox, now);
    assert!(sent.try_recv().is_err());
}

#[test]
fn a_reports_echo_stands_for_the_sent_line_and_a_refusal_drops_it() {
    use eq_client_core::reports::ReportKind;
    use eq_client_core::world::Notice;
    let (sender, _receiver) = std::sync::mpsc::sync_channel(4);
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(1));
    let outbox = crate::outbox::Outbox::new(Some(sender));
    let stamp = outbox.stamp(online.world()).unwrap();
    let asked = crate::reports::Asked::Petition("I am stuck".into());
    let Ok(crate::reports::Answer::Send(_, echo)) =
        crate::reports::answer(&asked, online.world(), stamp)
    else {
        panic!("a petition sends");
    };
    let mut chat = super::super::chat::ChatState::default();
    chat.report_echo
        .remember(Some(ReportKind::Petition), echo.clone());
    let sent = Notice::ReportSent(ReportKind::Petition);
    assert!(echoed(&sent, None, &mut chat));
    assert_eq!(
        chat.history
            .lines(eq_client_core::chat::ChatTab::All)
            .last()
            .map(|(_, line)| line.message.text.clone()),
        Some("Your petition was sent.".to_owned())
    );
    // Spent: the next notice says this client's own line.
    assert!(!echoed(&sent, None, &mut chat));
    chat.report_echo.remember(Some(ReportKind::Petition), echo);
    let refused = Notice::ReportRefused {
        report: ReportKind::Petition,
        reason: "Not now.".into(),
    };
    assert!(!echoed(&refused, None, &mut chat));
    assert_eq!(chat.report_echo.len(), 0);
}
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use eq_client_core::PlayerState;

mod spell_notices;

/// A feign spell's landing on the player goes to the session as one
/// `FeignLanded`, and nothing else: no auto attack off (read R21).
#[test]
fn a_feign_spell_landing_tells_the_session_once_and_leaves_attack_alone() {
    use crate::outbox::Outbox;
    use eq_client_core::{ClientCommand, SpellEffect, world::SpellTiming};
    use std::sync::mpsc;

    struct FeignFortyTwo;
    impl SpellCatalog for FeignFortyTwo {
        fn timing(&self, _spell: u32) -> Option<SpellTiming> {
            None
        }
        fn instant_effect(&self, _spell: u32) -> bool {
            false
        }
        fn feigns(&self, spell: u32) -> bool {
            spell == 42
        }
    }
    let mut state = OnlineState::new(true);
    testing::admit(&mut state, 5, testing::player(7));
    let (sender, sent) = mpsc::sync_channel(4);
    let outbox = Outbox::new(Some(sender));
    let landing = |spell_id| {
        WorldUpdate::Game(WorldEvent::SpellEffect(SpellEffect {
            target_id: 7,
            caster_id: 7,
            caster_level: 20,
            instrument_modifier: 10,
            spell_id,
            spell_level: 20,
            effect_flag: 4,
            push: None,
        }))
    };
    let (changes, ..) = apply(
        &mut state.world,
        &landing(42),
        std::time::Instant::now(),
        &FeignFortyTwo,
        Some(&outbox),
    );
    assert!(changes.feign_landed && !changes.attack_ended);
    let commands: Vec<_> = sent.try_iter().collect();
    assert!(
        matches!(
            commands[..],
            [ClientCommand::Posture(Stamped {
                stamp: Stamp { session_id: 5, .. },
                command: PostureCommand::FeignLanded { spawn_id: 7, .. }
            })]
        ),
        "{commands:?}"
    );
    // Another spell's landing says nothing.
    apply(
        &mut state.world,
        &landing(43),
        std::time::Instant::now(),
        &FeignFortyTwo,
        Some(&outbox),
    );
    assert!(sent.try_recv().is_err());
}

#[test]
fn a_resumed_admission_keeps_manual_book_ownership_until_the_worker_result() {
    use crate::outbox::{Outbox, Refusal};
    use eq_client_core::{BookActionStatus, ClientCommand, SpellBook, SpellUpdate, world::Link};
    use std::sync::mpsc;

    let mut state = OnlineState::new(true);
    let mut player = testing::player(7);
    player.memorized_spells[1] = Some(42);
    testing::admit(&mut state, 5, player);
    testing::book(&mut state, SpellBook::default());
    let (sender, sent) = mpsc::sync_channel(4);
    let outbox = Outbox::new(Some(sender));
    let forget = |stamp: crate::outbox::Stamp| {
        ClientCommand::Spellbook(stamp.on(SpellbookCommand::Forget {
            gem: 1,
            spell_id: 42,
        }))
    };
    outbox.post(state.world(), forget).unwrap();
    sent.try_recv().unwrap();
    for update in [
        WorldUpdate::Game(WorldEvent::BookAction(BookActionStatus::Submitted)),
        WorldUpdate::Connection(Link::Zoning),
        WorldUpdate::Connection(Link::Zoning),
        WorldUpdate::Connection(Link::Connected),
    ] {
        apply(
            &mut state.world,
            &update,
            std::time::Instant::now(),
            &NoSpells,
            Some(&outbox),
        );
    }
    assert_eq!(state.world().session_id(), Some(5));
    assert!(state.world().in_world());
    assert!(state.world().spell_book().is_some());
    assert_eq!(outbox.take_refused(), [Refusal::BookUnconfirmed]);

    for (slot, spell_id) in [(0, 42), (1, 73), (1, 42)] {
        assert_eq!(
            outbox.post(state.world(), forget),
            Err(Refusal::BookUnconfirmed)
        );
        assert!(matches!(sent.try_recv(), Err(mpsc::TryRecvError::Empty)));
        let update = WorldUpdate::Game(WorldEvent::Spell(SpellUpdate::Slot {
            slot,
            spell_id,
            mode: 2,
        }));
        apply(
            &mut state.world,
            &update,
            std::time::Instant::now(),
            &NoSpells,
            Some(&outbox),
        );
        assert_eq!(state.world().gem(1), (slot != 1).then_some(42));
    }

    assert_eq!(
        outbox.begin_spell_set(state.world()),
        Err(Refusal::BookUnconfirmed)
    );
    apply(
        &mut state.world,
        &WorldUpdate::Game(WorldEvent::BookAction(BookActionStatus::Confirmed)),
        std::time::Instant::now(),
        &NoSpells,
        Some(&outbox),
    );
    assert_eq!(outbox.begin_spell_set(state.world()), Ok(()));
}

#[test]
fn a_camp_to_the_desktop_ends_the_program_once_camped_and_a_plain_one_does_not() {
    use eq_client_core::{CampStatus, camp::CampTo};
    let exits = |to, status| {
        let mut state = OnlineState::new(true);
        testing::admit(&mut state, 4, testing::player(12));
        state.camp_to(to);
        let mut app = App::new();
        app.add_message::<AppExit>()
            .insert_resource(state)
            .add_systems(Update, leave);
        let mut tell = |status| {
            let mut state = app.world_mut().resource_mut::<OnlineState>();
            testing::news(&mut state, [WorldEvent::Camp(status)]);
        };
        tell(CampStatus::Preparing);
        tell(CampStatus::LoggingOut);
        app.update();
        let before = app.world().resource::<Messages<AppExit>>().len();
        let mut state = app.world_mut().resource_mut::<OnlineState>();
        testing::news(&mut state, [WorldEvent::Camp(status)]);
        app.update();
        app.update();
        (before, app.world().resource::<Messages<AppExit>>().len())
    };
    // Nothing before the camp ends; then one exit, said once.
    for status in [
        CampStatus::Camped,
        CampStatus::ClosedWithoutReply,
        CampStatus::ServerClosedWithoutReply,
    ] {
        assert_eq!(exits(CampTo::Desktop, status.clone()), (0, 1));
        assert_eq!(exits(CampTo::CharacterSelect, status), (0, 0));
    }
}

#[test]
fn news_closed_by_its_own_session_is_not_taken_for_a_vanished_one() {
    use super::super::login::{FrontEnd, Session, testing};
    use std::sync::atomic::Ordering;
    let thread = testing::Thread::default();
    let (_news, updates) = std::sync::mpsc::sync_channel(1);
    let (commands, _queue) = std::sync::mpsc::sync_channel(1);
    let (front, ..) = FrontEnd::launched(
        Box::new(testing::Fake {
            servers: vec![testing::server("Example", "someone")],
            heard: std::sync::Arc::default(),
        }),
        Some(Session {
            location_scope: None,
            spell_provider: eq_client_core::spell_tables::Binding::new(
                eq_client_core::spell_tables::Policy::Installed,
            ),
            updates,
            commands,
            worker: Box::new(thread.clone()),
        }),
    );
    // A worker that ended without closing its news, as on a panic.
    assert!(vanished(Some(&front)));
    // One whose last word did not fit in a full queue closed it itself.
    thread.closed.store(true, Ordering::SeqCst);
    assert!(!vanished(Some(&front)));
    // Without a front end there is no session to ask.
    assert!(vanished(None));
}

#[test]
fn the_session_hears_of_a_bleed_out_the_world_finds_once() {
    use eq_client_core::{ClientCommand, ItemHitPoints, inventory::InventoryUpdate};
    let (sender, queue) = std::sync::mpsc::sync_channel(4);
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    testing::news(
        &mut online,
        [
            WorldEvent::DeathThreshold(-11),
            WorldEvent::Inventory(InventoryUpdate::Snapshot(Vec::new())),
            WorldEvent::HitPoints {
                spawn_id: 7,
                current: -11,
                maximum: 100,
                items: ItemHitPoints::LeftOutOfCurrent,
            },
        ],
    );
    let mut app = App::new();
    app.insert_resource(online)
        .insert_resource(super::super::outbox::Outbox::new(Some(sender)))
        .add_systems(Update, report_bleed_out);
    app.update();
    app.update();
    let sent: Vec<_> = queue.try_iter().collect();
    assert!(
        matches!(
            sent[..],
            [ClientCommand::Vitals(Stamped {
                stamp: Stamp { session_id: 1, .. },
                command: VitalsCommand::BledOut
            })]
        ),
        "{sent:?}"
    );
    assert_eq!(
        app.world().resource::<OnlineState>().world().bled_out(),
        None
    );
}

/// Every admission and every zoning goes through the online reset, which
/// resets the controls and ends autorun: Titanium's zone setup clears the
/// autorun latch on every zone-in (read R26), and the Mac-era client
/// takes the same reset.
#[test]
fn an_admission_or_a_zoning_ends_autorun() {
    let (sender, receiver) = std::sync::mpsc::sync_channel(16);
    let mut state = OnlineState::new(true);
    testing::admit(&mut state, 1, testing::player(7));
    let mut app = App::new();
    app.insert_resource(state)
        .insert_resource(Updates(Mutex::new(Some(receiver))))
        .insert_resource(ViewerSettings(super::super::ViewerConfig::default()))
        .init_resource::<hud::HudState>()
        .init_resource::<crate::motion::Controls>()
        .init_resource::<crate::chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .init_resource::<crate::notices::Lines>()
        .init_resource::<crate::trade::TradeState>()
        .init_resource::<crate::items::ItemState>()
        .init_resource::<crate::inventory::InventoryState>()
        .init_resource::<crate::sounds::Sounds>()
        .init_resource::<Assets<Image>>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_systems(Update, receive);
    let autorun = |app: &App| app.world().resource::<crate::motion::Controls>().autorun();
    let latch = |app: &mut App| {
        app.world_mut()
            .resource_mut::<crate::motion::Controls>()
            .set_autorun(true);
    };
    latch(&mut app);
    app.update();
    assert!(autorun(&app), "nothing reset yet");
    // A zoning: the server's transfer offer.
    sender
        .try_send(WorldUpdate::Game(WorldEvent::ZoneTransfer(
            eq_client_core::ZoneOffer {
                zone_id: 2,
                instance_id: 0,
                position: eq_client_core::WorldPosition::default(),
                reason: 0,
                to_bind: false,
                solicited: true,
            },
        )))
        .unwrap();
    app.update();
    assert!(!autorun(&app), "the zoning ended autorun");
    // The new zone's admission.
    latch(&mut app);
    sender
        .try_send(WorldUpdate::Game(WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 2,
            zone: "example".into(),
            player: Box::new(testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 2,
        }))
        .unwrap();
    app.update();
    assert!(!autorun(&app), "the admission ended autorun");
}

#[test]
fn a_blocked_asset_load_keeps_applying_ordered_session_events() {
    use eq_client_core::inventory::InventoryUpdate;
    let (sender, receiver) = std::sync::mpsc::sync_channel(1024);
    let (release, wait) = std::sync::mpsc::channel();
    let mut state = OnlineState::new(true);
    testing::admit(&mut state, 1, testing::player(7));
    state.loading.start(1, move || {
        wait.recv().unwrap();
        Err("Synthetic asset read failure".into())
    });
    let mut app = App::new();
    app.insert_resource(state)
        .insert_resource(Updates(Mutex::new(Some(receiver))))
        .insert_resource(ViewerSettings(super::super::ViewerConfig::default()))
        .init_resource::<hud::HudState>()
        .init_resource::<crate::motion::Controls>()
        .init_resource::<crate::chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .init_resource::<crate::notices::Lines>()
        .init_resource::<crate::trade::TradeState>()
        .init_resource::<crate::items::ItemState>()
        .init_resource::<crate::inventory::InventoryState>()
        .init_resource::<crate::sounds::Sounds>()
        .init_resource::<Assets<Image>>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_systems(Update, receive);
    // More than the queue's capacity over multiple frames while I/O is blocked.
    // Alternating invalidation and snapshots makes reordering observable.
    for batch in 0..16 {
        for value in 0..64 {
            let mana = batch * 64 + value;
            for event in [
                WorldEvent::Inventory(InventoryUpdate::Invalidated),
                WorldEvent::Resources {
                    mana,
                    endurance: mana,
                },
                WorldEvent::Spell(eq_client_core::SpellUpdate::BookDeletion {
                    slot: 0,
                    success: true,
                }),
                WorldEvent::Inventory(InventoryUpdate::Snapshot(Vec::new())),
            ] {
                sender.try_send(WorldUpdate::Game(event)).unwrap();
            }
        }
        app.update();
        assert!(world(&app).in_world());
        assert!(!world(&app).inventory().stale());
        assert_eq!(world(&app).vitals().mana, Some(batch * 64 + 63));
    }
    release.send(()).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app
        .world()
        .resource::<crate::chat::ChatState>()
        .history
        .lines(eq_client_core::chat::ChatTab::System)
        .is_empty()
    {
        assert!(std::time::Instant::now() < deadline);
        app.update();
        std::thread::yield_now();
    }
    assert!(world(&app).in_world());
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "Keep the ordered integration scenario and its assertions together"
)]
fn a_zone_entry_batch_keeps_doors_postures_and_the_new_session() {
    use eq_client_core::doors::{Door, DoorUpdate};
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut app = App::new();
    // Admission arrives while the session still reports it is zoning.
    let state = OnlineState::new(true);
    app.insert_resource(state)
        .insert_resource(Updates(Mutex::new(Some(receiver))))
        .insert_resource(ViewerSettings(super::super::ViewerConfig::default()))
        .init_resource::<hud::HudState>()
        .init_resource::<super::super::motion::Controls>()
        .init_resource::<super::super::chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .init_resource::<crate::notices::Lines>()
        .init_resource::<super::super::trade::TradeState>()
        .init_resource::<super::super::items::ItemState>()
        .init_resource::<super::super::inventory::InventoryState>()
        .init_resource::<super::super::sounds::Sounds>()
        .init_resource::<Assets<Image>>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_systems(Update, receive);
    let player = PlayerState {
        name: "Example".into(),
        titanium_environment: None,
        titanium_profile_type: None,
        titanium_profile_expansions: None,
        titanium_aa_game_master: None,
        base_attributes: None,
        deity: None,
        class: Some(1),
        spawn_id: 9,
        race: 1,
        gender: 0,
        level: 1,
        position: eq_client_core::WorldPosition::default(),
        mana: 0,
        endurance: Some(0),
        skills: None,
        practice_points: None,
        languages: None,
        intoxication: None,
        disciplines: None,
        spell_refresh_ms: None,
        memorized_spells: [None; 8],
        size: 0.0,
        walk_speed: 0.0,
        run_speed: 0.0,
        hp_percent: Some(100),
        appearance: eq_client_core::outfit::Appearance::default(),
        listing: eq_client_core::listing::Listing::default(),
        name_parts: eq_client_core::names::NameParts::default(),
        posture: None,
    };
    let spawn = eq_client_core::SpawnState {
        body_type: None,
        class: None,
        spawn_id: 5,
        name: "a_rat".into(),
        kind: eq_client_core::SpawnKind::Npc,
        race: 1,
        gender: 0,
        position: eq_client_core::WorldPosition::default(),
        velocity: [0.0; 3],
        forward: 0.0,
        walk_speed: 0.0,
        run_speed: 0.0,
        size: 0.0,
        invisible: false,
        appearance: eq_client_core::outfit::Appearance::default(),
        level: 0,
        listing: eq_client_core::listing::Listing::default(),
        name_parts: eq_client_core::names::NameParts::default(),
        pet_owner: None,
        hp_percent: None,
        posture: None,
    };
    let door = Door {
        id: 3,
        model: "DOOR1".into(),
        position: eq_client_core::WorldPosition::default(),
        incline: 0,
        size: 100,
        open_type: 5,
        state_at_spawn: 0,
        invert_state: 0,
        parameter: 0,
        action: None,
    };
    // No installation is configured, so the zone's assets cannot load.
    for update in [
        WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 2,
            zone: "example".into(),
            player: Box::new(player),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        },
        WorldEvent::Spawns(vec![spawn]),
        WorldEvent::Posture {
            spawn_id: 5,
            posture: eq_client_core::PostureState::Sitting,
        },
        WorldEvent::Doors(DoorUpdate::Spawn(vec![door])),
    ] {
        sender.send(WorldUpdate::Game(update)).unwrap();
    }
    app.update();
    let world = &app.world().resource::<OnlineState>().world;
    assert_eq!(world.session_id(), Some(2));
    assert_eq!(world.player().map(|player| player.spawn_id), Some(9));
    assert_eq!(
        world.posture(5),
        Some(eq_client_core::PostureState::Sitting)
    );
    assert!(world.doors().entries().contains_key(&3));
}

#[test]
fn a_zone_that_fails_to_load_leaves_nothing_of_the_last_one() {
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut state = OnlineState::new(true);
    testing::admit(&mut state, 1, testing::player(7));
    let missing = std::env::temp_dir().join("no-everquest-installed-here");
    let mut app = App::new();
    // The character entering asks for the revamped zones.
    let mut own = eq_client_core::options::Options::default();
    own.qol.set(eq_client_core::qol::Fix::RevampedZones, true);
    let layout = eq_client_assets::LayoutInForce::default();
    app.insert_resource(super::super::options::OptionsState::new(&own));
    app.insert_resource(state)
        .insert_resource(Updates(Mutex::new(Some(receiver))))
        .insert_resource(ViewerSettings(super::super::ViewerConfig {
            eq_directory: Some(missing),
            zone_layout: layout.clone(),
            ..default()
        }))
        .init_resource::<hud::HudState>()
        .init_resource::<super::super::motion::Controls>()
        .init_resource::<super::super::chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .init_resource::<crate::notices::Lines>()
        .init_resource::<super::super::trade::TradeState>()
        .init_resource::<super::super::items::ItemState>()
        .init_resource::<super::super::inventory::InventoryState>()
        .init_resource::<super::super::sounds::Sounds>()
        .init_resource::<Assets<Image>>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_systems(Update, receive);
    // What the last zone left on screen.
    let old = app.world_mut().spawn(super::super::SceneEntity).id();
    app.insert_resource(super::super::TerrainSurface(vec![[Vec3::ZERO; 3]]))
        .insert_resource(super::super::SceneInfo {
            zone_name: "qeynos2".into(),
        });
    sender
        .send(WorldUpdate::Game(WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 2,
            zone: "qeytoqrg".into(),
            player: Box::new(testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }))
        .unwrap();
    app.update();
    // Only a zone that is entered says which layout the session reads.
    assert_eq!(layout.get(), eq_client_assets::ZoneLayout::Classic);
    assert!(app.world().get_entity(old).is_err());
    assert_eq!(
        app.world().resource::<super::super::TerrainSurface>().0,
        Vec::<[Vec3; 3]>::new()
    );
    assert!(
        app.world()
            .resource::<super::super::Collision>()
            .0
            .is_none()
    );
    assert_eq!(
        app.world().resource::<super::super::SceneInfo>().zone_name,
        ""
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        app.update();
        if app
            .world()
            .resource::<super::super::chat::ChatState>()
            .history
            .lines(eq_client_core::chat::ChatTab::System)
            .iter()
            .any(|(_, line)| line.message.text.contains("could not be loaded"))
        {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "missing load failure");
        std::thread::yield_now();
    }
    // The session is the new zone's all the same.
    assert_eq!(world(&app).session_id(), Some(2));
}

fn spell_provider_fixture() -> (crate::spellbook::SpellNames, Vec<WorldUpdate>) {
    use eq_client_core::spell_tables::{
        Assignment, Binding, Context, Event, Fact, Policy, SpellId, Stage, Table,
        Update as SpellUpdate,
    };
    let binding = Binding::new(Policy::Project1999);
    let mut fields = vec!["0"; 20];
    fields[0] = "1";
    fields[1] = "Source";
    fields[19] = "10";
    let source = fields.join("^");
    fields[0] = "2";
    fields[1] = "Destination";
    fields[19] = "20";
    let mut spells =
        crate::spellbook::SpellNames::parse(&format!("{source}\n{}", fields.join("^")));
    spells.bind(binding);
    let source_id = SpellId::new(1).unwrap();
    let destination_id = SpellId::new(2).unwrap();
    let facts = [
        Fact::RunStarted {
            run_id: 7,
            attempt: 1,
        },
        Fact::Table(Event::new(
            Context::new(7, 1, Stage::World),
            SpellUpdate::Table(Table::Registration(vec![source_id])),
        )),
        Fact::ZonePending { run_id: 7 },
        Fact::Table(Event::new(
            Context::new(7, 2, Stage::Zone { session_id: 2 }),
            SpellUpdate::Table(Table::Replay(vec![Assignment::new(
                destination_id,
                source_id,
            )])),
        )),
        Fact::ZoneEntered {
            run_id: 7,
            session_id: 2,
        },
    ]
    .into_iter()
    .map(|fact| WorldUpdate::SpellTable(binding.envelope(fact)))
    .collect();
    (spells, facts)
}

#[test]
fn a_new_admission_waits_while_the_players_casting_gesture_plays() {
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut state = OnlineState::new(true);
    testing::admit(&mut state, 1, testing::player(7));
    let missing = std::env::temp_dir().join("no-everquest-installed-here");
    let (spells, facts) = spell_provider_fixture();
    let mut app = App::new();
    app.insert_resource(state)
        .insert_resource(spells)
        .insert_resource(Updates(Mutex::new(Some(receiver))))
        .insert_resource(ViewerSettings(super::super::ViewerConfig {
            eq_directory: Some(missing),
            ..default()
        }))
        .insert_resource(super::super::loading::Loading::waiting_for_gesture(true))
        .init_resource::<hud::HudState>()
        .init_resource::<super::super::motion::Controls>()
        .init_resource::<super::super::chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .init_resource::<crate::notices::Lines>()
        .init_resource::<super::super::trade::TradeState>()
        .init_resource::<super::super::items::ItemState>()
        .init_resource::<super::super::inventory::InventoryState>()
        .init_resource::<super::super::sounds::Sounds>()
        .init_resource::<Assets<Image>>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_systems(Update, receive);
    // What the zone being left shows, the player's body among it.
    let old = app.world_mut().spawn(super::super::SceneEntity).id();
    let resources = |mana| {
        WorldUpdate::Game(WorldEvent::Resources {
            mana,
            endurance: mana,
        })
    };
    sender.send(resources(5)).unwrap();
    sender
        .send(WorldUpdate::Game(WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 2,
            zone: "example".into(),
            player: Box::new(testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }))
        .unwrap();
    sender.send(resources(6)).unwrap();
    // These arrive after the admission in the queue but must reach the
    // provider even while that admission is held by the casting gesture.
    for fact in facts {
        sender.send(fact).unwrap();
    }
    // The news before the admission applies; the admission and what
    // follows it wait, and the zone being left stays drawn.
    app.update();
    sender.send(resources(7)).unwrap();
    app.update();
    assert_eq!(world(&app).session_id(), Some(1));
    assert_eq!(world(&app).vitals().mana, Some(5));
    assert_eq!(
        app.world()
            .resource::<crate::spellbook::SpellNames>()
            .mana(2),
        Some(10)
    );
    assert_eq!(
        app.world()
            .resource::<crate::spellbook::SpellNames>()
            .label(2),
        "Destination"
    );
    assert!(app.world().get_entity(old).is_ok());
    // Once the gesture has played, the held news applies in its order.
    app.insert_resource(super::super::loading::Loading::waiting_for_gesture(false));
    app.update();
    assert_eq!(world(&app).session_id(), Some(2));
    assert_eq!(world(&app).vitals().mana, Some(7));
    assert!(app.world().get_entity(old).is_err());
}

#[test]
fn a_session_that_stops_during_a_held_admission_ends_once_after_it() {
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut state = OnlineState::new(true);
    testing::admit(&mut state, 1, testing::player(7));
    let mut app = App::new();
    app.insert_resource(state)
        .insert_resource(Updates(Mutex::new(Some(receiver))))
        .insert_resource(ViewerSettings(super::super::ViewerConfig::default()))
        .insert_resource(super::super::loading::Loading::waiting_for_gesture(true))
        .init_resource::<hud::HudState>()
        .init_resource::<super::super::motion::Controls>()
        .init_resource::<super::super::chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .init_resource::<crate::notices::Lines>()
        .init_resource::<super::super::trade::TradeState>()
        .init_resource::<super::super::items::ItemState>()
        .init_resource::<super::super::inventory::InventoryState>()
        .init_resource::<super::super::sounds::Sounds>()
        .init_resource::<Assets<Image>>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_systems(Update, receive);
    sender
        .send(WorldUpdate::Game(WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 2,
            zone: "example".into(),
            player: Box::new(testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }))
        .unwrap();
    drop(sender);
    // The worker is gone while the admission waits: its end is said once,
    // held behind the admission, however many frames the wait takes.
    for _ in 0..3 {
        app.update();
    }
    let state = app.world().resource::<OnlineState>();
    assert!(matches!(
        state.held[..],
        [
            WorldUpdate::Game(WorldEvent::Entered { .. }),
            WorldUpdate::Connection(eq_client_core::world::Link::Ended)
        ]
    ));
    assert!(!state.world.ended());
    // After the wait the admission applies, and the session ends.
    app.insert_resource(super::super::loading::Loading::waiting_for_gesture(false));
    app.update();
    assert_eq!(world(&app).session_id(), Some(2));
    assert!(world(&app).ended());
    app.update();
    assert!(app.world().resource::<OnlineState>().held.is_empty());
}

fn held_rules_receiver() -> (App, std::sync::mpsc::Sender<WorldUpdate>) {
    let (sender, receiver) = std::sync::mpsc::channel();
    (loading_app(receiver), sender)
}

/// An admitted session behind a loading screen that is up.
fn loading_app(receiver: std::sync::mpsc::Receiver<WorldUpdate>) -> App {
    let mut app = crate::testing::app();
    let mut state = OnlineState::new(true);
    testing::admit(&mut state, 1, testing::player(7));
    app.insert_resource(state)
        .insert_resource(Updates(Mutex::new(Some(receiver))))
        .insert_resource(crate::loading::Loading::waiting_for_gesture(true))
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_systems(Update, receive);
    app
}

#[test]
fn a_waiting_admission_takes_the_whole_backlog_in_one_frame() {
    let queue = BATCH * 4;
    let (sender, receiver) = std::sync::mpsc::sync_channel(queue);
    let mut app = loading_app(receiver);
    sender.try_send(held_entry(2)).unwrap();
    for n in 1..queue {
        sender
            .try_send(rules_update(n.try_into().unwrap()))
            .unwrap();
    }
    app.update();
    // The queue has room for all of it again: the one frame took four
    // batches, not one.
    for n in 0..queue {
        sender
            .try_send(rules_update(n.try_into().unwrap()))
            .unwrap();
    }
    // What came after the admission still waits for the zone.
    assert_eq!(world(&app).session_id(), Some(1));
}

fn rules_update(pvp: u32) -> WorldUpdate {
    WorldUpdate::Game(WorldEvent::Rules(eq_client_core::rules::WorldRules {
        pvp,
        ..default()
    }))
}

fn held_entry(session_id: u64) -> WorldUpdate {
    WorldUpdate::Game(WorldEvent::Entered {
        capabilities: Vec::new(),
        choices: Vec::new(),
        session_id,
        zone: "synthetic".into(),
        player: Box::new(testing::player(7)),
        far_clip: None,
        server: eq_client_core::server_rules::Server::EqEmu,
        zone_id: 0,
    })
}

/// An installation of one zone in both versions, neither with any ground:
/// the EQG has a single zone line, numbered 10.
fn both_versions() -> std::path::PathBuf {
    let directory =
        std::env::temp_dir().join(format!("eq-both-zone-versions-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let name = b"ATP_01_Exit\0";
    let mut descriptor = b"EQGZ".to_vec();
    for word in [1, u32::try_from(name.len()).unwrap(), 0, 0, 1, 0] {
        descriptor.extend(word.to_le_bytes());
    }
    descriptor.extend(name);
    descriptor.extend(0_u32.to_le_bytes());
    for value in [0.0_f32, 0.0, 0.0, 0.0, 0.0, 0.0, 5.0, 5.0, 5.0] {
        descriptor.extend(value.to_le_bytes());
    }
    let mut writer = libeq::pfs::PfsWriter::create(std::io::Cursor::new(Vec::new())).unwrap();
    writer.insert("synthetic.zon", &*descriptor).unwrap();
    let archive = writer.finish().unwrap().into_inner();
    std::fs::write(directory.join("synthetic.eqg"), archive).unwrap();
    eq_client_assets::testing::write_zone_lines(&directory, "synthetic", &[1]);
    directory
}

/// What the load ends in for a player who asks for the revamped zones or not,
/// once the server has listed `lines` for the session just admitted, and other
/// lines for the one before: the classic zone, or the revamped one's complaint.
fn load_told(
    installation: &std::path::Path,
    asks: bool,
    lines: u32,
) -> Result<eq_client_assets::ZoneLayout, String> {
    let (mut app, sender) = held_rules_receiver();
    app.insert_resource(crate::loading::Loading::waiting_for_gesture(false));
    let mut own = eq_client_core::options::Options::default();
    own.qol.set(eq_client_core::qol::Fix::RevampedZones, asks);
    app.insert_resource(super::super::options::OptionsState::new(&own));
    let layout = eq_client_assets::LayoutInForce::default();
    layout.set(eq_client_assets::ZoneLayout::Revamped);
    app.insert_resource(ViewerSettings(super::super::ViewerConfig {
        eq_directory: Some(installation.to_owned()),
        zone_layout: layout.clone(),
        ..default()
    }));
    let listed = |session_id, number| {
        WorldUpdate::Game(WorldEvent::ZoningAnswer(Admitted {
            session_id,
            event: eq_client_core::ZoningAnswer::LineZones {
                pads: eq_network_game::zoning::PadLines::default(),
                zones: [(number, 54)].into_iter().collect(),
            },
        }))
    };
    sender.send(held_entry(2)).unwrap();
    sender.send(listed(1, 11 - lines)).unwrap();
    sender.send(listed(2, lines)).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(9);
    loop {
        app.update();
        if layout.get() == eq_client_assets::ZoneLayout::Classic {
            return Ok(layout.get());
        }
        let chat = app.world().resource::<super::super::chat::ChatState>();
        let system = chat.history.lines(eq_client_core::chat::ChatTab::System);
        // The arrival is said before the load ends.
        let mut said = system.iter().map(|(_, line)| &line.message.text);
        if let Some(text) = said.find(|text| !text.starts_with("Arrived")) {
            return Err(text.clone());
        }
        assert!(std::time::Instant::now() < deadline, "the load never ended");
    }
}

#[test]
fn the_load_takes_the_version_whose_zone_lines_the_server_lists() {
    let installation = both_versions();
    // Against what the player asks, each time.
    let revamped = load_told(&installation, false, 10);
    let classic = load_told(&installation, true, 1);
    std::fs::remove_dir_all(&installation).unwrap();
    assert_eq!(classic, Ok(eq_client_assets::ZoneLayout::Classic));
    let complaint = revamped.unwrap_err();
    assert!(complaint.contains("could not be loaded"), "{complaint}");
}

#[test]
fn within_run_loading_keeps_held_admission_and_rules_in_order() {
    let (mut app, sender) = held_rules_receiver();
    sender.send(rules_update(1)).unwrap();
    sender.send(held_entry(2)).unwrap();
    sender.send(rules_update(4)).unwrap();
    app.update();
    assert_eq!(world(&app).session_id(), Some(1));
    assert_eq!(world(&app).pvp_rule(), 1);
    app.insert_resource(crate::loading::Loading::waiting_for_gesture(false));
    app.update();
    assert_eq!(world(&app).session_id(), Some(2));
    assert_eq!(world(&app).pvp_rule(), 4);
}

#[test]
fn restart_discards_old_held_admission_and_rules_before_new_receiver_news() {
    let (mut app, old_sender) = held_rules_receiver();
    old_sender.send(rules_update(1)).unwrap();
    old_sender.send(held_entry(2)).unwrap();
    old_sender.send(rules_update(4)).unwrap();
    app.update();
    assert_eq!(world(&app).session_id(), Some(1));
    assert_eq!(world(&app).pvp_rule(), 1);
    // FrontEnd::begin restarts the state then replaces the receiver.
    // Exercise receive's actual held batch across that same boundary.
    app.world_mut().resource_mut::<OnlineState>().restart();
    let (new_sender, receiver) = std::sync::mpsc::channel();
    *app.world().resource::<Updates>().0.lock().unwrap() = Some(receiver);
    assert!(old_sender.send(rules_update(8)).is_err());
    app.insert_resource(crate::loading::Loading::waiting_for_gesture(false));
    new_sender
        .send(WorldUpdate::Connection(
            eq_client_core::world::Link::Connected,
        ))
        .unwrap();
    app.update();
    assert_eq!(world(&app).session_id(), None);
    assert!(world(&app).player().is_none());
    assert_eq!(world(&app).pvp_rule(), 0);
    new_sender.send(rules_update(2)).unwrap();
    new_sender.send(held_entry(3)).unwrap();
    app.update();
    assert_eq!(world(&app).session_id(), Some(3));
    assert_eq!(world(&app).pvp_rule(), 2);
}

#[test]
fn a_new_admission_starts_the_windows_over() {
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut state = OnlineState::new(true);
    testing::admit(&mut state, 1, testing::player(7));
    let mut app = App::new();
    app.insert_resource(state)
        .insert_resource(Updates(Mutex::new(Some(receiver))))
        .insert_resource(ViewerSettings(super::super::ViewerConfig::default()))
        .init_resource::<hud::HudState>()
        .init_resource::<super::super::motion::Controls>()
        .init_resource::<super::super::chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .init_resource::<crate::notices::Lines>()
        .init_resource::<super::super::trade::TradeState>()
        .init_resource::<super::super::items::ItemState>()
        .init_resource::<super::super::inventory::InventoryState>()
        .init_resource::<super::super::sounds::Sounds>()
        .init_resource::<super::super::spellbook::BookSelection>()
        .init_resource::<super::super::spellbook::BookView>()
        .init_resource::<Assets<Image>>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_systems(Update, receive);
    let item = crate::preview::items().remove(0).details;
    app.world_mut()
        .resource_mut::<super::super::items::ItemState>()
        .open_received(item);
    app.world_mut()
        .resource_mut::<super::super::spellbook::BookView>()
        .page = 2;
    // Zoning keeps the item panel and the book's page.
    sender
        .send(WorldUpdate::Game(WorldEvent::ZoneTransfer(
            eq_client_core::ZoneOffer {
                zone_id: 2,
                instance_id: 0,
                position: eq_client_core::WorldPosition::default(),
                reason: 0,
                to_bind: false,
                solicited: true,
            },
        )))
        .unwrap();
    app.update();
    assert!(
        app.world()
            .resource::<super::super::items::ItemState>()
            .selected()
            .is_some()
    );
    sender
        .send(WorldUpdate::Game(WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 2,
            zone: "qeynos2".into(),
            player: Box::new(testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }))
        .unwrap();
    app.update();
    assert!(
        app.world()
            .resource::<super::super::items::ItemState>()
            .selected()
            .is_none()
    );
    assert_eq!(
        app.world()
            .resource::<super::super::spellbook::BookView>()
            .page,
        0
    );
}

fn world(app: &App) -> &ClientWorld {
    &app.world().resource::<OnlineState>().world
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "Keep the ordered integration scenario and its assertions together"
)]
fn only_own_death_disables_targeting_and_zone_entry_clears_death() {
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut app = App::new();
    let mut state = OnlineState::new(true);
    let player = PlayerState {
        name: "Example".into(),
        titanium_environment: None,
        titanium_profile_type: None,
        titanium_profile_expansions: None,
        titanium_aa_game_master: None,
        base_attributes: None,
        deity: None,
        class: Some(1),
        spawn_id: 7,
        race: 1,
        gender: 0,
        level: 1,
        position: eq_client_core::WorldPosition::default(),
        mana: 0,
        endurance: Some(0),
        skills: Some(vec![0; 100]),
        practice_points: None,
        languages: None,
        intoxication: None,
        disciplines: None,
        spell_refresh_ms: None,
        memorized_spells: [None; 8],
        size: 0.0,
        walk_speed: 0.0,
        run_speed: 0.0,
        hp_percent: Some(100),
        appearance: eq_client_core::outfit::Appearance::default(),
        listing: eq_client_core::listing::Listing::default(),
        name_parts: eq_client_core::names::NameParts::default(),
        posture: None,
    };
    let admitted = std::time::Instant::now();
    for update in [
        WorldUpdate::Game(WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 1,
            zone: "qeytoqrg".into(),
            player: Box::new(player),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }),
        WorldUpdate::Connection(eq_client_core::world::Link::Connected),
    ] {
        state.world.apply(&update, admitted, &NoSpells);
    }
    app.insert_resource(state)
        .insert_resource(Updates(Mutex::new(Some(receiver))))
        .insert_resource(ViewerSettings(super::super::ViewerConfig::default()))
        .init_resource::<hud::HudState>()
        .init_resource::<super::super::motion::Controls>()
        .init_resource::<super::super::chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .init_resource::<crate::notices::Lines>()
        .init_resource::<super::super::trade::TradeState>()
        .init_resource::<super::super::items::ItemState>()
        .init_resource::<super::super::inventory::InventoryState>()
        .init_resource::<super::super::sounds::Sounds>()
        .init_resource::<Assets<Image>>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_systems(Update, receive);
    let buff = eq_client_core::Buff {
        spell_id: 42,
        caster_level: 1,
        effect_type: 2,
        bard_modifier: 10,
        duration_ticks: 5,
        counters: 0,
        caster_id: 7,
    };
    sender
        .send(WorldUpdate::Game(WorldEvent::BuffSnapshot(vec![
            None,
            Some(buff.clone()),
        ])))
        .unwrap();
    app.update();
    assert_eq!(
        world(&app).buffs().slots().as_ref().unwrap().get(&1),
        Some(&buff)
    );
    sender
        .send(WorldUpdate::Game(WorldEvent::Buff(
            eq_client_core::BuffUpdate {
                applies: eq_client_core::buffs::Applies::Received,
                record_type: 0,
                spell_id: 42,
                entity_id: 99,
                slot: 1,
                buff: None,
            },
        )))
        .unwrap();
    app.update();
    assert_eq!(world(&app).buffs().slots().as_ref().unwrap().len(), 1);
    sender
        .send(WorldUpdate::Game(WorldEvent::Buff(
            eq_client_core::BuffUpdate {
                applies: eq_client_core::buffs::Applies::Received,
                record_type: 0,
                spell_id: 42,
                entity_id: 7,
                slot: 1,
                buff: None,
            },
        )))
        .unwrap();
    app.update();
    assert!(world(&app).buffs().slots().as_ref().unwrap().is_empty());
    let now = std::time::Instant::now();
    let mut timed_player = world(&app).player().cloned().unwrap();
    timed_player.memorized_spells[0] = Some(42);
    timed_player.spell_refresh_ms = Some([10000; 8]);
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        let mut book = eq_client_core::SpellBook::default();
        book.apply(&eq_client_core::SpellUpdate::Slot {
            slot: 0,
            spell_id: 42,
            mode: 0,
        });
        // Admitted again with the spell recovering, and its book.
        testing::news_at(
            &mut online,
            [
                WorldEvent::Entered {
                    capabilities: Vec::new(),
                    choices: Vec::new(),
                    session_id: 1,
                    zone: "qeytoqrg".into(),
                    player: Box::new(timed_player),
                    far_clip: None,
                    server: eq_client_core::server_rules::Server::EqEmu,
                    zone_id: 0,
                },
                WorldEvent::SpellBook(book),
            ],
            now,
        );
    }
    sender
        .send(WorldUpdate::Game(WorldEvent::ZoneTransfer(
            eq_client_core::ZoneOffer {
                zone_id: 9,
                instance_id: 0,
                position: eq_client_core::WorldPosition::default(),
                reason: 0,
                to_bind: false,
                solicited: true,
            },
        )))
        .unwrap();
    sender
        .send(WorldUpdate::Connection(eq_client_core::world::Link::Zoning))
        .unwrap();
    sender
        .send(WorldUpdate::Game(WorldEvent::ZoningAnswer(Admitted {
            session_id: 99,
            event: ZoningAnswer::TransferRejected {
                reason: eq_client_core::ZoneRejection::Server(-1),
            },
        })))
        .unwrap();
    app.update();
    assert!(world(&app).pending_transfer().is_some());
    assert!(!world(&app).connected());
    sender
        .send(WorldUpdate::Game(WorldEvent::ZoningAnswer(Admitted {
            session_id: 1,
            event: ZoningAnswer::TransferRejected {
                reason: eq_client_core::ZoneRejection::Server(-7),
            },
        })))
        .unwrap();
    sender
        .send(WorldUpdate::Connection(
            eq_client_core::world::Link::Connected,
        ))
        .unwrap();
    app.update();
    assert!(world(&app).connected());
    let history = &app
        .world()
        .resource::<super::super::chat::ChatState>()
        .history;
    let notices = history.lines(eq_client_core::chat::ChatTab::System);
    assert_eq!(notices.len(), 1);
    assert!(notices[0].1.message.text.contains("server code -7"));
    assert_eq!(world(&app).spell_book().unwrap().slots()[0], Some(42));
    assert_eq!(
        world(&app).casting().gem_wait(0, 42, None, now),
        Some(std::time::Duration::from_secs(10))
    );
    for (current, maximum, percent) in [(34, 34, 100), (17, 34, 50), (35, 34, 100)] {
        sender
            .send(WorldUpdate::Game(WorldEvent::HitPoints {
                spawn_id: 7,
                current,
                maximum,
                items: eq_client_core::ItemHitPoints::LeftOut,
            }))
            .unwrap();
        app.update();
        assert_eq!(world(&app).health(7), Some(percent));
        assert_eq!(
            world(&app).hit_points(),
            Some((current.unsigned_abs(), maximum.unsigned_abs()))
        );
    }
    for (success, expected) in [(false, Some(42)), (true, None)] {
        testing::book_action(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            eq_client_core::BookActionStatus::AwaitingReply,
        );
        sender
            .send(WorldUpdate::Game(WorldEvent::Spell(
                eq_client_core::SpellUpdate::BookDeletion { slot: 0, success },
            )))
            .unwrap();
        app.update();
        assert_eq!(
            world(&app).book_action(),
            Some(&eq_client_core::BookActionStatus::AwaitingReply)
        );
        // Raw slot changes are independent from the worker's matched result.
        sender
            .send(WorldUpdate::Game(WorldEvent::BookAction(if success {
                eq_client_core::BookActionStatus::Confirmed
            } else {
                eq_client_core::BookActionStatus::Rejected(
                    "Server rejected spellbook deletion".into(),
                )
            })))
            .unwrap();
        app.update();
        assert_eq!(world(&app).book_action().is_none(), success);
        assert_eq!(world(&app).spell_book().unwrap().slots()[0], expected);
    }
    sender
        .send(WorldUpdate::Game(WorldEvent::Posture {
            spawn_id: 7,
            posture: eq_client_core::PostureState::Sitting,
        }))
        .unwrap();
    sender
        .send(WorldUpdate::Game(WorldEvent::Posture {
            spawn_id: 999,
            posture: eq_client_core::PostureState::Ducking,
        }))
        .unwrap();
    app.update();
    assert_eq!(
        world(&app).posture(7),
        Some(eq_client_core::PostureState::Sitting)
    );
    assert_eq!(world(&app).posture(999), None);
    sender
        .send(WorldUpdate::Game(WorldEvent::Skill {
            skill_id: 22,
            value: 1,
        }))
        .unwrap();
    app.update();
    assert_eq!(
        world(&app).player().unwrap().skills.as_ref().unwrap()[22],
        1
    );
    for level in [2, 1] {
        sender
            .send(WorldUpdate::Game(WorldEvent::Level {
                current: level,
                previous: 3 - level,
                experience: 99,
            }))
            .unwrap();
        app.update();
        assert_eq!(world(&app).player().unwrap().level, level);
        assert_eq!(world(&app).vitals().experience, Some(99));
    }
    let mut door_packet = [0u8; 80];
    door_packet[60] = 7;
    sender
        .send(WorldUpdate::Game(WorldEvent::Doors(
            eq_client_core::doors::decode(0x4c24, &door_packet)
                .unwrap()
                .unwrap(),
        )))
        .unwrap();
    sender
        .send(WorldUpdate::Game(WorldEvent::Doors(
            eq_client_core::doors::DoorUpdate::Move { id: 7, action: 2 },
        )))
        .unwrap();
    app.update();
    assert_eq!(world(&app).doors().entries()[&7].action, Some(2));
    sender
        .send(WorldUpdate::Game(WorldEvent::CastAnswer(Admitted {
            session_id: 1,
            event: CastAnswer::Pending {
                spell_id: Some(42),
                gem: None,
            },
        })))
        .unwrap();
    sender
        .send(WorldUpdate::Game(WorldEvent::CastAnswer(Admitted {
            session_id: 2,
            event: CastAnswer::Pending {
                spell_id: None,
                gem: None,
            },
        })))
        .unwrap();
    app.update();
    assert_eq!(world(&app).casting().pending, Some(42));
    sender
        .send(WorldUpdate::Game(WorldEvent::CastAnswer(Admitted {
            session_id: 2,
            event: CastAnswer::Rejected {
                spell_id: 73,
                reason: "Old admission".into(),
                string_id: None,
            },
        })))
        .unwrap();
    app.update();
    // A refusal from an earlier admission is not said.
    assert!(
        !app.world()
            .resource::<crate::chat::ChatState>()
            .newest()
            .contains("Old admission")
    );
    sender
        .send(WorldUpdate::Game(WorldEvent::CastAnswer(Admitted {
            session_id: 1,
            event: CastAnswer::Rejected {
                spell_id: 73,
                reason: "Target unavailable".into(),
                string_id: None,
            },
        })))
        .unwrap();
    app.update();
    assert!(
        app.world()
            .resource::<crate::chat::ChatState>()
            .newest()
            .contains("Target unavailable")
    );
    assert_eq!(world(&app).casting().pending, Some(42));
    sender
        .send(WorldUpdate::Game(WorldEvent::CastAnswer(Admitted {
            session_id: 1,
            event: CastAnswer::Pending {
                spell_id: None,
                gem: None,
            },
        })))
        .unwrap();
    app.update();
    assert_eq!(world(&app).casting().pending, None);
    sender
        .send(WorldUpdate::Game(WorldEvent::CastAnswer(Admitted {
            session_id: 1,
            event: CastAnswer::Pending {
                spell_id: Some(42),
                gem: None,
            },
        })))
        .unwrap();
    let mut death = eq_client_core::Death {
        spawn_id: 8,
        killer_id: 9,
        corpse_id: 8,
        bind_zone_id: 9,
        corpse_name: None,
    };
    sender
        .send(WorldUpdate::Game(WorldEvent::BookAction(
            eq_client_core::BookActionStatus::Preparing,
        )))
        .unwrap();
    app.update();
    assert_eq!(
        world(&app).book_action(),
        Some(&eq_client_core::BookActionStatus::Preparing)
    );
    assert_eq!(
        world(&app).book_action_revision(),
        5 // Two waits, two deletion replies and one preparation notification.
    );
    sender
        .send(WorldUpdate::Game(WorldEvent::BookAction(
            eq_client_core::BookActionStatus::Preparing,
        )))
        .unwrap();
    app.update();
    assert_eq!(world(&app).book_action_revision(), 6);
    sender
        .send(WorldUpdate::Game(WorldEvent::Death(death.clone())))
        .unwrap();
    app.update();
    assert!(!world(&app).is_dead());
    app.world_mut()
        .resource_mut::<OnlineState>()
        .world
        .select_target(Some(8));
    death.spawn_id = 7;
    sender
        .send(WorldUpdate::Game(WorldEvent::Death(death)))
        .unwrap();
    app.update();
    assert!(world(&app).is_dead());
    assert_eq!(world(&app).target().selected, None);
    assert_eq!(world(&app).health(7), Some(0));
    assert_eq!(world(&app).casting().pending, None);
    sender
        .send(WorldUpdate::Game(WorldEvent::Spell(
            eq_client_core::SpellUpdate::Began {
                caster_id: 7,
                spell_id: 42,
                duration_ms: 3000,
            },
        )))
        .unwrap();
    app.update();
    assert!(world(&app).casting().cast.is_none());
    assert!(world(&app).book_action().is_none());
    sender
        .send(WorldUpdate::Game(WorldEvent::ZoningAnswer(Admitted {
            session_id: 1,
            event: ZoningAnswer::TransferRejected {
                reason: eq_client_core::ZoneRejection::Cancelled,
            },
        })))
        .unwrap();
    app.update();
    assert!(!world(&app).connected());
    let player = world(&app).player().cloned().unwrap();
    sender
        .send(WorldUpdate::Game(WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 2,
            zone: "freportw".into(),
            player: Box::new(player),
            far_clip: Some(450.0),
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }))
        .unwrap();
    app.update();
    // Asset loading is intentionally absent in this event-level test.
    assert!(!world(&app).is_dead());
    assert!(world(&app).spawns().is_empty());
    assert!(world(&app).doors().entries().is_empty());
}
#[test]
fn spawn_effect_trace_distinguishes_decoded_dispatch_from_an_unresolved_actor() {
    use bevy::ecs::system::RunSystemOnce;
    use eq_network_game::{
        effects::{LEVEL_APPEARANCE_OPCODE, SPELL_EFFECT_OPCODE},
        world::titanium_update,
    };
    let (sender, receiver) = std::sync::mpsc::sync_channel(3);
    let mut app = loading_app(receiver);
    app.world_mut().remove_resource::<crate::loading::Loading>();
    app.init_resource::<crate::spell_effects::SpellParticles>()
        .init_resource::<crate::spell_effects::level::LevelParticles>();
    let nimbus: Vec<u8> = [413_u32, 7, 7, 500, 100, 3000, 1]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    let mut level = [0_u8; 64];
    level[..4].copy_from_slice(&42_u32.to_le_bytes());
    level[4..8].copy_from_slice(&77_u32.to_le_bytes());
    for (opcode, data) in [
        (SPELL_EFFECT_OPCODE, nimbus.as_slice()),
        (LEVEL_APPEARANCE_OPCODE, level.as_slice()),
    ] {
        let event = titanium_update(opcode, data).unwrap().unwrap();
        sender.try_send(WorldUpdate::Game(event)).unwrap();
    }
    let text = crate::spell_effects::trace::capture("dispatch", || {
        app.world_mut().run_system_once(receive).unwrap();
    });
    assert_eq!(text.matches("phase=\"reduced\"").count(), 2);
    assert_eq!(text.matches("phase=\"dispatch\"").count(), 2);
    assert!(text.contains("caster_found=true target_found=true"));
    assert!(text.contains("spawn_id=42 found=false"));
}

#[test]
fn ping_times_come_with_the_news_and_a_new_session_starts_at_0() {
    let (mut app, sender) = held_rules_receiver();
    let ping = eq_client_core::PingTimes {
        master: 90,
        average: 85,
        low: 70,
        high: 120,
        last: 90,
        reliable_average: 110,
    };
    sender.send(WorldUpdate::PingTimes(ping)).unwrap();
    app.update();
    assert_eq!(app.world().resource::<OnlineState>().ping, ping);
    app.world_mut().resource_mut::<OnlineState>().restart();
    assert_eq!(
        app.world().resource::<OnlineState>().ping,
        eq_client_core::PingTimes::default()
    );
}

#[test]
fn outdated_game_files_are_told_in_a_notice_and_named_in_chat() {
    let (mut app, sender) = held_rules_receiver();
    app.init_resource::<crate::confirm::Asked>();
    let files: Vec<String> = (1..=10).map(|file| format!("file{file}.s3d")).collect();
    sender.send(WorldUpdate::FilesOutdated(files)).unwrap();
    app.update();
    let words = "You can play, but these game files are not the ones the server expects: \
                 file1.s3d, file2.s3d, file3.s3d, file4.s3d, file5.s3d, file6.s3d, file7.s3d, \
                 file8.s3d and 2 more. Update them, or the server may turn you away later.";
    assert_eq!(
        app.world().resource::<crate::confirm::Asked>().notice(),
        Some(FILES_OUTDATED)
    );
    let chat = app.world().resource::<crate::chat::ChatState>();
    assert!(
        chat.history
            .lines(eq_client_core::chat::ChatTab::System)
            .iter()
            .any(|(_, line)| line.message.text == words)
    );
}

mod prefetch {
    use super::*;

    fn offer(zone_id: u16) -> WorldEvent {
        WorldEvent::ZoneTransfer(eq_client_core::ZoneOffer {
            zone_id,
            instance_id: 0,
            position: eq_client_core::WorldPosition::default(),
            reason: 0,
            to_bind: zone_id == 0,
            solicited: true,
        })
    }

    fn cancel(session_id: u64) -> WorldEvent {
        WorldEvent::ZoningAnswer(Admitted {
            session_id,
            event: ZoningAnswer::TransferRejected {
                reason: eq_client_core::ZoneRejection::Cancelled,
            },
        })
    }

    #[test]
    fn only_a_pending_transfer_hints_a_zone_once_until_it_is_withdrawn_or_replaced() {
        use eq_client_core::world::Link;
        let mut state = OnlineState::new(true);
        testing::admit(&mut state, 5, testing::player(7));
        let original = state.world().zone().to_owned();
        let mut hint = ZoneHint::default();
        assert_eq!(hint.take(&state, false), None);
        for unknown in [0, u16::MAX] {
            testing::news(&mut state, [offer(unknown)]);
            assert_eq!(hint.take(&state, false), None);
        }
        testing::news(&mut state, [offer(2), cancel(5)]);
        assert_eq!(hint.take(&state, false), None);
        testing::news(&mut state, [offer(2), cancel(4)]);
        testing::link(&mut state, Link::Zoning);
        state.enabled = false;
        assert_eq!(hint.take(&state, false), None, "offline viewer");
        state.enabled = true;
        assert_eq!(hint.take(&state, false), Some("qeynos2"));
        assert_eq!(hint.take(&state, false), None);
        testing::news(&mut state, [offer(2)]);
        assert_eq!(hint.take(&state, false), None);
        testing::news(&mut state, [offer(4)]);
        assert_eq!(hint.take(&state, false), Some("qeytoqrg"));
        assert_eq!(state.world().zone(), original);
        assert_eq!(state.world().session_id(), Some(5));
        assert!(!state.world().in_world());
        testing::news(&mut state, [cancel(5)]);
        assert_eq!(hint.take(&state, false), None);
        testing::news(&mut state, [offer(4)]);
        assert_eq!(hint.take(&state, false), Some("qeytoqrg"));
        testing::news(&mut state, [offer(2)]);
        assert_eq!(hint.take(&state, true), None);
        testing::link(&mut state, Link::Ended);
        assert_eq!(hint.take(&state, false), None);
    }

    #[test]
    fn a_sent_enter_world_hints_the_current_lists_zone_without_needing_a_preview() {
        let listed = |selection_id| WorldEvent::CharacterSelection {
            connection_id: 3,
            selection_id,
            characters: vec![eq_client_core::CharacterChoice {
                slot: 1,
                name: "Example".into(),
                level: Some(1),
                zone_id: Some(22),
                look: None,
            }],
            creation: None,
            deletion: None,
        };
        let mut state = OnlineState::new(true);
        testing::news(&mut state, [listed(7)]);
        state.selection = Some(crate::character_select::Selection::from_list(
            state.world().characters().unwrap(),
            None,
            None,
        ));
        let mut hint = ZoneHint::default();
        assert_eq!(hint.take(&state, false), None, "only highlighted");
        let send = |state: &mut OnlineState, outbox: &crate::outbox::Outbox| {
            let (selection, world) = state.choosing();
            selection.unwrap().enter(outbox, world, |_| {
                (None, eq_client_core::exchange::PlayerTrade::Everyone)
            })
        };
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let outbox = crate::outbox::Outbox::new(Some(tx.clone()));
        tx.try_send(eq_client_core::ClientCommand::SelectCharacter {
            selection_id: 6,
            slot: 0,
            player_trade: eq_client_core::exchange::PlayerTrade::Everyone,
        })
        .unwrap();
        assert!(send(&mut state, &outbox).is_none());
        assert_eq!(hint.take(&state, false), None, "queue full");
        rx.try_recv().unwrap();
        assert!(send(&mut state, &outbox).is_some());
        assert_eq!(hint.take(&state, false), Some("ecommons"));
        assert_eq!(hint.take(&state, false), None);
        assert_eq!(state.world().session_id(), None);
        assert!(matches!(
            rx.try_recv().unwrap(),
            eq_client_core::ClientCommand::SelectCharacter {
                selection_id: 7,
                slot: 1,
                ..
            }
        ));
        assert!(rx.try_recv().is_err());

        // The presentation's old submission cannot warm on a replacement list.
        testing::news(&mut state, [listed(8)]);
        assert_eq!(ZoneHint::destination(&state), None);
    }

    #[test]
    fn receive_starts_one_read_before_admission_and_none_for_a_withdrawn_offer() {
        use eq_client_world::zone::Warmup;
        let (mut app, sender) = held_rules_receiver();
        // A file instead of an installation. The ticket exists regardless of
        // whether the worker has already finished the unsuccessful read.
        let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        app.init_resource::<Warmup>()
            .insert_resource(ViewerSettings(crate::ViewerConfig {
                eq_directory: Some(directory),
                ..default()
            }));
        let ticket = |app: &mut App| app.world_mut().resource_mut::<Warmup>().take();
        sender.send(WorldUpdate::Game(offer(2))).unwrap();
        sender.send(WorldUpdate::Game(cancel(1))).unwrap();
        app.update();
        assert!(ticket(&mut app).is_none());
        assert!(world(&app).in_world());

        sender.send(WorldUpdate::Game(offer(2))).unwrap();
        app.update();
        assert!(ticket(&mut app).is_some());
        assert_eq!(world(&app).session_id(), Some(1));
        assert!(!world(&app).in_world());
        app.update();
        assert!(ticket(&mut app).is_none(), "no repeat on the next frame");
        sender.send(WorldUpdate::Game(offer(4))).unwrap();
        app.update();
        assert!(ticket(&mut app).is_some(), "replacement destination");
    }
}
