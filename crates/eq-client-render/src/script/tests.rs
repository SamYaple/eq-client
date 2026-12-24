use crate::controls_base::Button;
use eq_client_core::confirmations::DuelCommand;
use eq_client_core::exchange::TradeCommand;
use eq_client_core::inventory::InventoryCommand;
use eq_client_core::movement::MotionCommand;
use eq_client_core::{
    loot::LootCommand,
    stamp::{Stamp, Stamped},
};
use eq_client_core::{stamp::Admitted, targets::TargetAnswer};
mod background_pointer;
mod bazaar;
mod exchange_buttons;
mod preview_wheel;
mod private;
mod semantic;
mod spell_scribe;
mod travel;
mod world_input;
use super::*;
use eq_client_assets::ui::InstalledClient;

#[test]
fn an_aa_step_posts_one_command_for_this_admission() {
    use eq_client_core::ClientCommand;
    use parse::AaRequest;
    let mut online = crate::online::OnlineState::new(true);
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let outbox = crate::outbox::Outbox::new(Some(tx));
    let now = std::time::Instant::now();
    // Before admission nothing leaves.
    assert!(aa_request(AaRequest::Activate(42), None, &outbox, &mut online, now).is_err());
    assert!(rx.try_recv().is_err());
    crate::online::testing::admit(&mut online, 3, crate::online::testing::player(7));
    for (request, expected) in [
        (
            AaRequest::Activate(42),
            AdvancementCommand::Activate {
                rank_id: 42,
                target: None,
            },
        ),
        (
            AaRequest::Split(0),
            AdvancementCommand::SetSplit { percentage: 0 },
        ),
    ] {
        assert_eq!(
            aa_request(request, Some(3), &outbox, &mut online, now),
            Ok(None)
        );
        // A stamp's time is the moment of the step, so the admission and
        // what was asked are compared.
        let ClientCommand::Advancement(Stamped { stamp, command }) = rx.try_recv().unwrap() else {
            panic!("expected an advancement command: {expected:?}");
        };
        assert_eq!((stamp.session_id, command), (3, expected));
        // One command: the step neither repeats nor waits.
        assert!(rx.try_recv().is_err());
    }
    // A step written for an admission that has ended sends nothing.
    assert!(aa_request(AaRequest::Activate(42), Some(2), &outbox, &mut online, now).is_err());
    assert!(rx.try_recv().is_err());
}

#[test]
fn a_read_only_aa_window_never_grants_script_train_activate_or_split() {
    for (mask, gm) in [(Some(4), Some(false)), (Some(0), Some(true))] {
        let mut online = crate::online::OnlineState::new(true);
        let mut own = crate::online::testing::player(7);
        own.titanium_profile_expansions = mask.map(eq_client_core::rules::Expansions);
        own.titanium_aa_game_master = gm;
        crate::online::testing::news(
            &mut online,
            [eq_client_core::WorldEvent::Entered {
                capabilities: Vec::new(),
                choices: Vec::new(),
                session_id: 9,
                zone: "fixture".into(),
                player: Box::new(own),
                far_clip: None,
                server: eq_client_core::server_rules::Server::EqEmu,
                zone_id: 0,
            }],
        );
        crate::online::testing::connect(&mut online, true);
        assert!(crate::purchases::aa_window_available(online.world()));
        assert!(!crate::purchases::aa_available(online.world()));
        let (sender, receiver) = std::sync::mpsc::sync_channel(4);
        let outbox = crate::outbox::Outbox::new(Some(sender));
        for request in [
            parse::AaRequest::Train(11),
            parse::AaRequest::Activate(11),
            parse::AaRequest::Split(25),
        ] {
            let now = std::time::Instant::now();
            assert!(aa_request(request, Some(9), &outbox, &mut online, now).is_err());
            assert!(receiver.try_recv().is_err());
        }
    }
}

#[test]
fn station_steps_require_the_station_offer_even_when_carried_combines_are_offered() {
    use eq_client_core::{
        Capability, WorldEvent,
        ground::{GroundObject, ObjectUpdate},
    };
    let mut online = crate::online::OnlineState::new(true);
    let player = crate::online::testing::player(7);
    crate::online::testing::admit(&mut online, 1, player.clone());
    crate::online::testing::news(
        &mut online,
        [WorldEvent::Entered {
            capabilities: vec![Capability::Tradeskills],
            choices: Vec::new(),
            session_id: 2,
            zone: "qeytoqrg".into(),
            player: Box::new(player),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    crate::online::testing::objects(
        &mut online,
        &ObjectUpdate::Spawn(GroundObject {
            drop_id: 72,
            model: "FORGE".into(),
            object_type: 17,
            position: default(),
        }),
    );
    assert!(online.world().can(Capability::Tradeskills));
    assert_eq!(nearest_station(&online, 17), None);
}

/// Scripts name the starting city by its Titanium number: Titanium sends
/// it as written, the Mac-era generation sends its own value for the same
/// city, and a number naming no city goes out unchanged.
#[test]
fn a_scripts_starting_city_is_sent_as_the_generation_sends_it() {
    use eq_client_core::creation::{NewCharacter, Rules};
    // A human paladin of Rodcet Nife, from Qeynos (Titanium city 1).
    let qeynos = |start_zone| {
        NewCharacter::with_points_in("Scripted", (1, 3, 0), (212, start_zone), 0).unwrap()
    };
    assert_eq!(start_zone_for(Rules::Titanium, &qeynos(1), 0), 1);
    let mac = Rules::EqMac
        .cities(1, 3, 212, 0)
        .into_iter()
        .find(|city| city.name == "Qeynos")
        .expect("the Mac-era rules offer Qeynos to this paladin")
        .start_zone;
    assert_ne!(mac, 1);
    assert_eq!(start_zone_for(Rules::EqMac, &qeynos(1), 0), mac);
    assert_eq!(start_zone_for(Rules::EqMac, &qeynos(77), 0), 77);
}

/// A flat floor at height 0, 40 across, as a collision world and its
/// triangles.
fn flat_floor() -> (eq_client_core::movement::CollisionWorld, Vec<[[f32; 3]; 3]>) {
    let (a, b, c, d) = (
        [-20.0, 0.0, -20.0],
        [-20.0, 0.0, 20.0],
        [20.0, 0.0, 20.0],
        [20.0, 0.0, -20.0],
    );
    let triangles = vec![[a, b, c], [a, c, d]];
    let world = eq_client_core::movement::CollisionWorld::new(triangles.iter().copied()).unwrap();
    (world, triangles)
}

/// A human of size 6, as both clients draw one.
const HUMAN: crate::entities::Drawn = crate::entities::Drawn {
    size: 6.0,
    scale: 1.2,
};

#[test]
fn target_goals_keep_their_reported_floor_under_and_on_a_platform() {
    let collision =
        eq_client_core::movement::CollisionWorld::new([0.0, 53.0].into_iter().flat_map(|y| {
            [
                [[-20.0, y, -20.0], [20.0, y, 20.0], [20.0, y, -20.0]],
                [[-20.0, y, -20.0], [-20.0, y, 20.0], [20.0, y, 20.0]],
            ]
        }))
        .unwrap();
    for y in [0.0, 53.0] {
        let reported = Vec3::new(0.0, y + HUMAN.feet(), 0.0);
        let goal = spawn_goal(Some(&collision), reported, HUMAN);
        assert!(
            (goal.y - y).abs() < 1e-3,
            "wrong target floor: {reported:?} -> {goal:?}"
        );
    }
}

#[test]
fn drop_permission_changes_in_the_driver_and_resets_on_stop_and_replacement() {
    let (mut app, _) = background(vec![
        Step::WithDrops(true),
        Step::Wait(Duration::from_millis(30)),
        Step::WithDrops(false),
        Step::Wait(Duration::from_millis(30)),
    ]);
    let (mut saw_true, mut saw_false) = (false, false);
    for ms in (0..200).step_by(10) {
        frame_at(&mut app, ms);
        if let Some(script) = app.world().get_resource::<Script>() {
            saw_true |= script.allow_drops;
            saw_false |= saw_true && !script.allow_drops;
        }
    }
    assert!(
        saw_true && saw_false,
        "the explicit permission command never ran"
    );
    app.insert_resource(Script::new(vec![
        Step::WithDrops(true),
        Step::Walk(1.0, Duration::from_secs(1)),
    ]));
    let old_identity = std::sync::Arc::clone(&app.world().resource::<Script>().progress.identity);
    let mut failed = false;
    for ms in (200..500).step_by(10) {
        frame_at(&mut app, ms);
        if let Some(script) = app.world().get_resource::<Script>()
            && script.status().phase() == Phase::Failed
        {
            assert!(!script.allow_drops);
            assert!(!script.acts.contains(&FORWARD));
            failed = true;
            break;
        }
    }
    assert!(failed, "the body/collision refusal never stopped the run");
    app.world_mut()
        .resource_mut::<crate::motion::Controls>()
        .sample
        .script_drop_refused = Some((
        old_identity,
        std::time::Instant::now(),
        "old run drop refusal",
    ));
    app.insert_resource(Script::new(vec![Step::Wait(Duration::from_secs(1))]));
    for ms in (500..600).step_by(10) {
        frame_at(&mut app, ms);
        let script = app.world().resource::<Script>();
        assert!(!script.allow_drops);
        assert_ne!(
            script.status().phase(),
            Phase::Failed,
            "stale refusal stopped a replacement run"
        );
    }
}

#[test]
fn a_walk_to_a_target_aims_at_its_soles_on_the_floor_not_its_middle() {
    use eq_client_core::movement::navmesh::{NavMesh, Settings};
    use eq_client_core::movement::{Route, RouteStep};
    let (world, triangles) = flat_floor();
    // A human of size 6, reported at its middle: 0.625 x 6 over its
    // soles; and one the server reports a little high.
    let offset = HUMAN.feet();
    for over in [0.0, 0.3] {
        let reported = Vec3::new(5.0, offset + over, 2.0);
        let goal = spawn_goal(Some(&world), reported, HUMAN);
        assert!(goal.y.abs() < 1e-3, "{over}: {goal}");
        assert_eq!((goal.x, goal.z), (5.0, 2.0));
    }
    // The mesh finds floor under the soles and none within its reach of
    // the middle.
    let reported = Vec3::new(5.0, offset, 2.0);
    let goal = spawn_goal(Some(&world), reported, HUMAN);
    let (mesh, _) = NavMesh::build(
        &triangles,
        &Settings::walker(6.0),
        2,
        &std::sync::atomic::AtomicBool::new(false),
    )
    .unwrap();
    assert!(mesh.locate(goal).is_some());
    assert!(mesh.locate(reported).is_none());
    // Feet on that floor within reach across have arrived at it.
    let feet = Vec3::new(5.5, 0.0, 2.0);
    let mut route = Route::new(feet, goal, 1.0, 6.0);
    assert_eq!(
        route.next(&world, feet, goal, 100, Duration::ZERO),
        RouteStep::Arrived
    );
}

#[test]
fn with_no_floors_a_target_s_goal_is_its_drawn_soles() {
    let reported = Vec3::new(1.0, 10.0, -3.0);
    let goal = spawn_goal(None, reported, HUMAN);
    let lowered = reported.y - HUMAN.feet();
    assert!((goal.y - lowered).abs() < 1e-6);
    assert_eq!((goal.x, goal.z), (1.0, -3.0));
}

#[test]
fn a_walk_aims_at_a_target_s_soles_and_at_an_object_s_base() {
    use eq_client_core::{WorldEvent, world_position};
    let (world, _) = flat_floor();
    let mut online = super::super::online::OnlineState::new(true);
    super::super::online::testing::admit(&mut online, 1, super::super::online::testing::player(1));
    let offset = HUMAN.feet();
    let mut npc = super::super::online::testing::pet(9, 0);
    npc.pet_owner = None;
    npc.race = 1;
    npc.size = 6.0;
    npc.position = world_position([4.0, offset, 1.0], 0.0);
    super::super::online::testing::news(&mut online, [WorldEvent::Spawns(vec![npc])]);
    online.select_target(Some(9));
    let body = super::super::PlayerBody {
        feet_offset: 3.0,
        height: 6.0,
        size: 6.0,
    };
    let (_, goal) = walk_ends(
        &online,
        InstalledClient::Titanium,
        body,
        None,
        None,
        Some(&world),
        None,
    )
    .unwrap();
    assert!(goal.y.abs() < 1e-3, "{goal}");
    assert!(
        (goal.x - 4.0).abs() < 1e-3 && (goal.z - 1.0).abs() < 1e-3,
        "{goal}"
    );
    // An object's position is its base: the walk aims there unchanged.
    let base = world_position([-6.0, 0.4, 3.0], 0.0);
    super::super::online::testing::news(
        &mut online,
        [WorldEvent::Objects(
            eq_client_core::ground::ObjectUpdate::Spawn(eq_client_core::ground::GroundObject {
                drop_id: 40,
                model: "IT63_ACTORDEF".into(),
                position: base,
                object_type: 15,
            }),
        )],
    );
    let (_, goal) = walk_ends(
        &online,
        InstalledClient::Titanium,
        body,
        Some(40),
        None,
        Some(&world),
        None,
    )
    .unwrap();
    assert_eq!(
        goal,
        Vec3::from_array(eq_client_core::render_position(base))
    );
}

#[test]
fn a_menu_entry_click_opens_the_closed_menu_first_and_waits_for_it_once() {
    let entry = Step::Click(ClickTarget::Toggle("inventory"));
    let actions = Step::HoldClick(ClickTarget::ActionsWindow, Duration::from_millis(300));
    let button = Step::Click(ClickTarget::Button("selector", "EQButton"));
    let released_at = Duration::from_secs(40);
    let menu = Some("EQButton");
    for step in [&entry, &actions] {
        let (target, _) = entry_target(step).unwrap();
        let opener = "EQButton";
        let clicking = Some(MenuOpening::Clicking { target, opener });
        let released = Some(MenuOpening::Released {
            target,
            opener,
            since: released_at,
        });
        assert_eq!(
            opens_menu_first(step, menu, None, Duration::ZERO),
            Ok(MenuWait::OpenFirst("EQButton"))
        );
        // Queuing or waiting for the pointer never spends response time.
        assert_eq!(
            opens_menu_first(step, menu, clicking, released_at),
            Ok(MenuWait::Opening)
        );
        assert_eq!(
            opens_menu_first(step, menu, released, released_at),
            Ok(MenuWait::Opening)
        );
        assert_eq!(
            opens_menu_first(
                step,
                menu,
                released,
                released_at + Duration::from_millis(999)
            ),
            Ok(MenuWait::Opening)
        );
        assert_eq!(
            opens_menu_first(step, menu, released, released_at + MENU_OPEN_WAIT),
            Err("the EQ menu did not open for the click".into())
        );
        assert_eq!(
            opens_menu_first(step, None, released, released_at + MENU_OPEN_WAIT),
            Ok(MenuWait::Go)
        );
        // The menu open, its submenu is next, with a time of its own.
        assert_eq!(
            opens_menu_first(
                step,
                Some("EQM_Actions"),
                released,
                released_at + MENU_OPEN_WAIT
            ),
            Ok(MenuWait::OpenFirst("EQM_Actions"))
        );
    }
    // A different entry does not inherit another entry's old deadline.
    let another = Some(MenuOpening::Released {
        target: ClickTarget::ActionsWindow,
        opener: "EQButton",
        since: Duration::ZERO,
    });
    assert_eq!(
        opens_menu_first(&entry, menu, another, released_at),
        Ok(MenuWait::OpenFirst("EQButton"))
    );
    assert_eq!(
        opens_menu_first(&button, menu, None, released_at),
        Ok(MenuWait::Go)
    );
    assert_eq!(
        opens_menu_first(&Step::Wait(Duration::ZERO), menu, another, released_at),
        Ok(MenuWait::Go)
    );
}

#[test]
fn a_create_step_waits_for_the_worlds_answer_and_fails_on_a_refusal() {
    use eq_client_core::{
        WorldEvent, WorldUpdate,
        creation::CreationOutcome,
        world::{ClientWorld, NoSpells},
    };
    let mut world = ClientWorld::default();
    let answer = |world: &mut ClientWorld, name: &str, outcome| {
        world.apply(
            &WorldUpdate::Game(WorldEvent::CharacterCreation {
                name: name.into(),
                outcome,
            }),
            std::time::Instant::now(),
            &NoSpells,
        );
    };
    // No answer yet, then a refusal: the step fails, naming it.
    assert_eq!(answered(&world, None, "Testcleric", false), Ok(false));
    answer(&mut world, "Testcleric", CreationOutcome::CreationRefused);
    assert_eq!(
        answered(&world, None, "Testcleric", false),
        Err("character creation refused: CreationRefused".into())
    );
    // A `create_refused` step passes on that same refusal.
    assert_eq!(answered(&world, None, "Testcleric", true), Ok(true));
    // A later step waits past the answer it saw sent, and past another
    // name's, then finishes on its own character's creation.
    let before = world.creation().map(|last| last.count);
    assert_eq!(answered(&world, before, "Testcleric", false), Ok(false));
    answer(&mut world, "Othername", CreationOutcome::Created);
    assert_eq!(answered(&world, before, "Testcleric", false), Ok(false));
    answer(&mut world, "Testcleric", CreationOutcome::Created);
    assert_eq!(answered(&world, before, "Testcleric", false), Ok(true));
    // A `create_refused` step fails when the character is created.
    assert_eq!(
        answered(&world, before, "Testcleric", true),
        Err("character Testcleric was created where a refusal was expected".into())
    );
}

#[test]
fn a_chase_aims_where_its_target_is_drawn_and_ends_only_on_death_leaving_or_time() {
    use eq_client_core::{SpawnKind, WorldEvent, WorldPosition};
    let at = Duration::from_millis;
    let mut online = super::super::online::OnlineState::new(true);
    super::super::online::testing::admit(&mut online, 1, super::super::online::testing::player(1));
    let mut gnoll = super::super::online::testing::pet(9, 0);
    gnoll.pet_owner = None;
    gnoll.kind = SpawnKind::Npc;
    gnoll.position = WorldPosition {
        x: 10.0,
        y: 0.0,
        z: 0.0,
        heading: 128.0,
    };
    gnoll.velocity = [0.0; 3];
    gnoll.forward = 0.5;
    super::super::online::testing::news(&mut online, [WorldEvent::Spawns(vec![gnoll.clone()])]);
    let limit = at(90_000);
    let mut seen = None;
    let aim = |chase: Result<Chase, &'static str>| match chase {
        Ok(Chase::Aim(aim)) => aim.x,
        other => panic!("expected an aim, got {other:?}"),
    };
    // The aim carries the last report on as the generation's program
    // does, from when it was first seen: an NPC with an input of 0.5,
    // facing +X, at 11.64 a second once it settles.
    let world = online.world();
    let expected = eq_client_core::entities::carried(world.generation(), &gnoll, at(500)).x;
    assert!((aim(chase(world, Some(9), &mut seen, at(1_000), limit)) - 10.0).abs() < 1e-3);
    let half = aim(chase(world, Some(9), &mut seen, at(1_500), limit));
    assert!((half - expected).abs() < 1e-3 && half > 14.5, "{half}");
    // Beyond the distance the player runs; within it, it stands and the
    // chase goes on, never ending merely on reaching the target.
    assert!(runs(Some(12.0), 10.0));
    assert!(!runs(Some(8.0), 10.0));
    assert!(!runs(None, 10.0));
    assert!(matches!(
        chase(world, Some(9), &mut seen, at(2_000), limit),
        Ok(Chase::Aim(_))
    ));
    // Out of time with the target alive ends the chase.
    assert_eq!(
        chase(world, Some(9), &mut seen, limit, limit),
        Ok(Chase::OutOfTime)
    );
    // Its corpse, or its leaving the zone, ends it before the limit.
    let mut corpse = gnoll.clone();
    corpse.kind = SpawnKind::NpcCorpse;
    super::super::online::testing::news(&mut online, [WorldEvent::Spawns(vec![corpse])]);
    assert_eq!(
        chase(online.world(), Some(9), &mut seen, at(3_000), limit),
        Ok(Chase::Caught)
    );
    super::super::online::testing::news(&mut online, [WorldEvent::Despawn(9)]);
    assert_eq!(
        chase(online.world(), Some(9), &mut seen, at(3_000), limit),
        Ok(Chase::Caught)
    );
    assert_eq!(
        chase(online.world(), None, &mut seen, at(3_000), limit),
        Err("chase needs a target")
    );
}

#[test]
fn a_walk_sends_for_a_lift_only_when_it_stands_at_its_other_end() {
    use super::doors::{LiftAction, LiftSeen, LiftWait};
    use eq_client_core::movement::LiftEnd;
    let at = Duration::from_secs;
    let seen = |open, returns, movers: &[u8]| LiftSeen {
        open,
        returns,
        travel: at(8),
        movers: movers.to_vec(),
    };
    let wait = || LiftWait::new(LiftEnd { id: 9, open: true });

    // Each way to move it is tried in turn, with time to answer.
    let mut tried = wait();
    let away = seen(Some(false), false, &[9, 4]);
    assert_eq!(tried.act(&away, at(0)), LiftAction::Use(9));
    assert_eq!(tried.act(&away, at(1)), LiftAction::Wait);
    assert_eq!(tried.act(&away, at(20)), LiftAction::Use(4));
    // On its way it is left alone, until it should long have been there.
    let coming = seen(Some(true), false, &[9, 4]);
    assert_eq!(tried.act(&coming, at(21)), LiftAction::Wait);
    assert_eq!(tried.act(&coming, at(28)), LiftAction::Wait);
    assert!(matches!(
        tried.act(&coming, at(60)),
        LiftAction::Refuse("timed out waiting for a way across the lift")
    ));

    let mut dead = wait();
    for (n, door) in [9, 4, 9, 4].into_iter().enumerate() {
        assert_eq!(dead.act(&away, at(n as u64 * 20)), LiftAction::Use(door));
    }
    assert_eq!(
        dead.act(&away, at(100)),
        LiftAction::Refuse("it did not come")
    );

    // One that comes back by itself is waited for, whatever is in reach.
    for movers in [&[][..], &[9]] {
        assert_eq!(
            wait().act(&seen(Some(false), true, movers), at(0)),
            LiftAction::Wait
        );
    }
    assert_eq!(
        wait().act(&seen(Some(false), false, &[]), at(0)),
        LiftAction::Refuse("nothing that moves it is in reach")
    );
    assert_eq!(
        wait().act(&seen(None, false, &[9]), at(0)),
        LiftAction::Refuse("where it stands is unknown")
    );
}

#[test]
fn a_walk_reaches_a_wide_door_from_the_middle_of_its_leaf() {
    use crate::online::testing;
    use eq_client_core::doors::{Door, DoorUpdate};
    use eq_client_core::movement::{CollisionMesh, CollisionWorld};
    // A leaf 24 wide whose own place is its left edge, and the player five
    // before the far end of it.
    let place = Vec3::new(0.0, 0.0, 10.0);
    let feet = Vec3::new(23.0, 0.0, 5.0);
    let at = |place: Vec3| eq_client_core::world_position(place.to_array(), 0.0);
    let mut online = crate::online::OnlineState::new(true);
    let mut player = testing::player(7);
    (player.position, player.size) = (at(feet), 0.0);
    testing::admit(&mut online, 1, player);
    let door = Door {
        id: 4,
        model: "WIDE".into(),
        position: at(place),
        incline: 0,
        size: 100,
        open_type: 5,
        state_at_spawn: 0,
        invert_state: 0,
        parameter: 0,
        action: None,
    };
    testing::doors(
        &mut online,
        &DoorUpdate::Spawn(vec![door]),
        std::time::Instant::now(),
    );
    let quad = |z: f32| {
        [
            [[0.0, -5.0, z], [24.0, -5.0, z], [24.0, 15.0, z]],
            [[0.0, -5.0, z], [24.0, 15.0, z], [0.0, 15.0, z]],
        ]
    };
    let mut world = CollisionWorld::new(quad(50.0)).unwrap();
    // Without a collider there is only its own place to go by.
    assert_eq!(leaf(&world, &online, 4), Some(place));
    assert!(!crate::doors::reaches(4, place, &online));
    world.set_door_obstacles(vec![(
        4,
        std::sync::Arc::new(CollisionMesh::new(quad(10.0)).unwrap()),
    )]);
    let near = leaf(&world, &online, 4).unwrap();
    assert!(near.distance(Vec3::new(23.0, 0.0, 10.0)) < 1e-3, "{near}");
    assert!(crate::doors::reaches(4, near, &online));
    assert_eq!(leaf(&world, &online, 5), None);
}

#[test]
fn a_walk_clicks_a_shut_door_once_then_waits_for_it_to_swing_open() {
    let at = Duration::from_secs;
    let mut wait = DoorWait::new(4);
    assert_eq!(
        wait.act(Some(false), Some(0.0), true, at(10)),
        DoorAction::Click
    );
    // No second click while the server's answer is on its way: a click toggles.
    assert_eq!(
        wait.act(Some(false), Some(0.0), true, at(11)),
        DoorAction::Wait
    );
    // Opening: never clicked, only waited on until the swing ends.
    assert_eq!(
        wait.act(Some(true), Some(0.4), true, at(12)),
        DoorAction::Wait
    );
    assert_eq!(wait.asked, Some(at(10)));
}

#[test]
fn a_door_that_does_not_open_or_still_blocks_is_given_up() {
    let at = Duration::from_millis;
    let mut locked = DoorWait::new(4);
    assert_eq!(
        locked.act(Some(false), Some(0.0), true, at(0)),
        DoorAction::Click
    );
    assert_eq!(
        locked.act(Some(false), Some(0.0), true, at(2_999)),
        DoorAction::Wait
    );
    assert_eq!(
        locked.act(Some(false), Some(0.0), true, at(3_000)),
        DoorAction::Refuse("it did not open")
    );
    let mut stuck = DoorWait::new(4);
    stuck.act(Some(false), Some(0.0), true, at(0));
    assert_eq!(
        stuck.act(Some(true), Some(0.2), true, at(100)),
        DoorAction::Wait
    );
    // Swung open but in the way: one search around it first.
    assert_eq!(
        stuck.act(Some(true), Some(1.0), true, at(600)),
        DoorAction::Reroute
    );
    assert_eq!(
        stuck.act(Some(true), Some(1.0), true, at(900)),
        DoorAction::Wait
    );
    // Still across the way after that: the door is a wall.
    assert_eq!(
        stuck.act(Some(true), Some(1.0), true, at(2_400)),
        DoorAction::Refuse("it opened but still blocks the way")
    );
    let mut slow = DoorWait::new(4);
    slow.act(Some(false), Some(0.0), true, at(0));
    slow.act(Some(true), Some(0.0), true, at(100));
    assert_eq!(
        slow.act(Some(true), Some(0.9), true, at(5_000)),
        DoorAction::Wait,
        "a tall gate still on its way up"
    );
    assert_eq!(
        slow.act(Some(true), Some(0.9), true, at(6_800)),
        DoorAction::Refuse("it never finished opening")
    );
    assert_eq!(
        DoorWait::new(4).act(Some(false), Some(0.0), false, at(0)),
        DoorAction::Refuse("it is out of reach")
    );
    assert_eq!(
        DoorWait::new(4).act(None, Some(0.0), true, at(0)),
        DoorAction::Refuse("its state is unknown")
    );
}

#[test]
fn a_walk_that_turns_back_to_a_locked_door_does_not_ask_it_again() {
    let at = Duration::from_millis;
    let mut wait = DoorWait::new(4);
    assert_eq!(wait.leave(Some(false)), None, "never asked");
    wait.act(Some(false), Some(0.0), true, at(0));
    assert_eq!(wait.leave(Some(true)), None, "it opened");
    // The way leads off for a moment and back again.
    let mut again = wait.leave(Some(false)).unwrap();
    assert_eq!(
        again.act(Some(false), Some(0.0), true, at(2_000)),
        DoorAction::Wait
    );
    assert_eq!(
        again.act(Some(false), Some(0.0), true, at(3_000)),
        DoorAction::Refuse("it did not open")
    );
}

#[test]
fn a_door_that_shuts_again_is_clicked_once_more_then_given_up() {
    let at = Duration::from_millis;
    let mut wait = DoorWait::new(4);
    assert_eq!(
        wait.act(Some(false), Some(0.0), true, at(0)),
        DoorAction::Click
    );
    assert_eq!(
        wait.act(Some(true), Some(0.8), true, at(500)),
        DoorAction::Wait
    );
    // Shut again before the walker got through.
    assert_eq!(
        wait.act(Some(false), Some(0.6), true, at(900)),
        DoorAction::Click
    );
    assert_eq!(
        wait.act(Some(true), Some(0.8), true, at(1_400)),
        DoorAction::Wait
    );
    assert_eq!(
        wait.act(Some(false), Some(0.6), true, at(1_800)),
        DoorAction::Refuse("it shut again")
    );
}

#[test]
fn a_door_that_shuts_again_gets_its_own_step_round_its_leaf_once_reopened() {
    let at = Duration::from_millis;
    let mut wait = DoorWait::new(4);
    assert_eq!(
        wait.act(Some(false), Some(0.0), true, at(0)),
        DoorAction::Click
    );
    assert_eq!(
        wait.act(Some(true), Some(0.8), true, at(500)),
        DoorAction::Wait
    );
    assert_eq!(
        wait.act(Some(true), Some(1.0), true, at(1_100)),
        DoorAction::Reroute
    );
    assert_eq!(
        wait.act(Some(false), Some(1.0), true, at(1_300)),
        DoorAction::Click
    );
    assert_eq!(
        wait.act(Some(true), Some(0.8), true, at(1_500)),
        DoorAction::Wait
    );
    assert_eq!(
        wait.act(Some(true), Some(1.0), true, at(2_100)),
        DoorAction::Reroute
    );
}

#[test]
fn a_door_drawn_open_slowly_is_searched_round_only_once_its_leaf_stands_open() {
    // Slow frames: each draws at most a tenth of a second of swing, so a
    // quarter turn in 0.8 s takes eight of them, whatever time passes
    // between them.
    let frame = Duration::from_millis(250);
    let mut wait = DoorWait::new(4);
    assert_eq!(
        wait.act(Some(false), Some(0.0), true, Duration::ZERO),
        DoorAction::Click
    );
    let turn = eq_client_core::doors::titanium::Turn {
        axis: eq_client_core::doors::titanium::TurnAxis::Heading,
        by: 128.0,
        open_speed: 160.0,
        close_speed: 160.0,
    };
    let mut swing = 0.0;
    let mut now = Duration::ZERO;
    let mut rerouted_at = None;
    // Within the swing's bound: past it, a leaf still across the way
    // after the search round it makes the door a wall.
    for _ in 0..8 {
        now += frame;
        swing = super::super::doors::advance_turn(swing, &turn, true, frame.as_secs_f32());
        let hinge = swing / turn.by;
        match wait.act(Some(true), Some(hinge), true, now) {
            DoorAction::Reroute => {
                assert!(rerouted_at.is_none(), "one search round the leaf");
                assert_eq!(hinge, 1.0, "searched round a leaf still swinging");
                rerouted_at = Some(now);
            }
            DoorAction::Wait => (),
            other => panic!("{other:?} at {now:?}"),
        }
    }
    assert_eq!(rerouted_at, Some(frame * 8));
}

#[test]
fn an_object_walk_goes_on_only_within_its_range() {
    // Within range it is done, whatever the route says.
    assert_eq!(object_walk_end(12.0, 12.0, false, false), Ok(true));
    assert_eq!(object_walk_end(3.0, 12.0, true, true), Ok(true));
    // Short of it, it walks on until the route ends or time runs out,
    // and either stops the script.
    assert_eq!(object_walk_end(30.0, 12.0, false, false), Ok(false));
    assert_eq!(
        object_walk_end(18.34, 12.0, true, false),
        Err("walk object ended 18.3 from its object; no walkable path reaches it".to_owned())
    );
    assert_eq!(
        object_walk_end(30.0, 12.0, false, true),
        Err("walk object ran out of time".to_owned())
    );
}

#[test]
fn headroom_bank_route_waits_for_auto_duck_then_follows_with_ducked_height() {
    use crate::online::testing;
    use eq_client_core::{
        PostureState, WorldEvent,
        movement::{CollisionWorld, Route},
        world_position,
    };
    let (mut app, _) = background(Vec::new());
    let body = crate::PlayerBody {
        feet_offset: 3.75,
        height: 6.677_319_5,
        size: 6.0,
    };
    let from = Vec3::new(0.0, 2.0, -5.0);
    let goal = Vec3::new(0.0, 4.0, 8.0);
    let mut faces = vec![
        [[-20.0, 2.0, -20.0], [-20.0, 2.0, 20.0], [20.0, 2.0, 20.0]],
        [[-20.0, 2.0, -20.0], [20.0, 2.0, 20.0], [20.0, 2.0, -20.0]],
    ];
    let mut roof = faces.clone();
    for face in &mut roof {
        for vertex in face.iter_mut() {
            vertex[1] = 12.0;
        }
        face.swap(1, 2);
    }
    faces.extend(roof);
    // Last two-unit bank step onto floor4 under underside12. The
    // approach fits standing; the top requires the permitted Duck.
    faces.extend([
        [[-20.0, 4.0, 0.0], [-20.0, 4.0, 20.0], [20.0, 4.0, 20.0]],
        [[-20.0, 4.0, 0.0], [20.0, 4.0, 20.0], [20.0, 4.0, 0.0]],
        [[-20.0, 2.0, 0.0], [-20.0, 4.0, 0.0], [20.0, 4.0, 0.0]],
        [[-20.0, 2.0, 0.0], [20.0, 4.0, 0.0], [20.0, 2.0, 0.0]],
    ]);
    app.insert_resource(crate::Collision(Some(CollisionWorld::new(faces).unwrap())));
    let origin = from + Vec3::Y * body.feet_offset;
    app.world_mut()
        .spawn((crate::Player, body, Transform::from_translation(origin)));
    {
        let mut online = app.world_mut().resource_mut::<crate::online::OnlineState>();
        let mut player = testing::player(7);
        // This fixture observes Duck without running the physical turn owner.
        player.position = world_position(origin.to_array(), eq_client_core::world_heading(0.0));
        testing::admit(&mut online, 1, player);
        let mut banker = testing::pet(9, 0);
        banker.pet_owner = None;
        banker.position = world_position((goal + Vec3::Y * 3.75).to_array(), 0.0);
        testing::news(
            &mut online,
            [
                WorldEvent::Spawns(vec![banker]),
                WorldEvent::Posture {
                    spawn_id: 7,
                    posture: PostureState::Standing,
                },
            ],
        );
        online.select_target(Some(9));
    }
    let mut script = Script::new(Vec::new()).offline_preview(true);
    script.current = Some((Step::Walk(1.0, Duration::from_secs(30)), Duration::ZERO));
    script.route = Some(Route::new(from, goal, 1.0, body.height));
    script.acts = vec![FORWARD];
    app.insert_resource(script);
    {
        let mut controls = app.world_mut().resource_mut::<crate::motion::Controls>();
        controls.vertical.headroom_refused = true;
        controls.vertical.headroom_retry = true; // emitted only by an armed standing refusal
        controls.sample.last_sent = Some(std::time::Instant::now());
    }
    // Waiting for an observed posture is not the route's three-second
    // steering stall. This tests the real script driver, without a game.
    for ms in [100, 1_000, 2_000, 3_000, 4_000] {
        frame_at(&mut app, ms);
        assert_eq!(
            app.world().resource::<Script>().status().phase(),
            Phase::Running
        );
    }
    testing::news(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        [WorldEvent::Posture {
            spawn_id: 7,
            posture: PostureState::Ducking,
        }],
    );
    frame_at(&mut app, 4_100);
    let script = app.world().resource::<Script>();
    assert_eq!(script.status().phase(), Phase::Running);
    assert!(script.route.as_ref().unwrap().height() < body.height);
    assert!(script.acts.contains(&FORWARD));
    // The same route must stop if its ducked proposal is also refused.
    app.world_mut()
        .resource_mut::<crate::motion::Controls>()
        .vertical
        .headroom_retry = false;
    frame_at(&mut app, 4_200);
    assert_eq!(
        app.world().resource::<Script>().status().phase(),
        Phase::Failed
    );
}

#[test]
fn a_zone_wait_ends_once_the_loading_screen_has_lifted() {
    let mut online = crate::online::OnlineState::new(true);
    let zone = Step::WaitZone("qeytoqrg".into());
    assert!(!arrived(&zone, &online, false));
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(7));
    // The zone is admitted, but the cover is still up.
    assert!(!arrived(&zone, &online, true));
    assert!(!arrived(&Step::WaitOnline, &online, true));
    assert!(arrived(&zone, &online, false));
    assert!(arrived(&Step::WaitOnline, &online, false));
    assert!(!arrived(&Step::WaitZone("qeynos2".into()), &online, false));
}

#[test]
fn done_is_a_window_body_button_that_closes_it() {
    use super::super::skinned::{Closes, TitleBox};
    use super::super::trade::Action;
    use super::super::windows::WindowId;
    let bank = Closes(WindowId::Bank);
    let container = Closes(WindowId::WorldContainer);
    assert!(done_button("bank", Some(&bank), None, None));
    assert!(done_button("world-container", Some(&container), None, None));
    // Another window's Done, or a button that does something else.
    assert!(!done_button("bank", Some(&container), None, None));
    assert!(!done_button("bank", None, Some(&Action::BuyChosen), None));
    assert!(!done_button("bank", None, None, None));
    // The loot and merchant windows' Done end the loot or the shopping.
    assert!(done_button("loot", None, Some(&Action::EndLoot), None));
    assert!(done_button("merchant", None, Some(&Action::EndShop), None));
    assert!(!done_button("loot", None, Some(&Action::EndShop), None));
    // The title bar's close box is `close_box`'s.
    let close_box = TitleBox {
        window: WindowId::Bank,
        close: true,
    };
    assert!(!done_button("bank", Some(&bank), None, Some(&close_box)));
    let close_box = TitleBox {
        window: WindowId::Loot,
        close: true,
    };
    assert!(!done_button(
        "loot",
        None,
        Some(&Action::EndLoot),
        Some(&close_box)
    ));
}

/// Keys for [`scripted_keyboard`]'s system to press (true) or release.
#[derive(Resource, Default)]
struct Queued(Vec<(KeyCode, bool)>);

/// A chat app whose line is open, with a system pressing and releasing
/// the queued keys through the keyboard a script's steps press.
fn scripted_keyboard() -> App {
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(1));
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    app.init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<Queued>()
        .init_resource::<crate::chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .insert_resource(crate::slash_commands::all())
        .init_resource::<crate::windows::pointer::Wheel>()
        .add_message::<bevy::input::keyboard::KeyboardInput>()
        .insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(None))
        .add_systems(
            Update,
            (
                |mut queued: ResMut<Queued>, mut keyboard: Keyboard| {
                    for (key, down) in queued.0.drain(..) {
                        if down {
                            keyboard.press(key);
                        } else {
                            keyboard.release(key);
                        }
                    }
                },
                crate::chat::input.in_set(crate::keys::Keyboard::Line),
            )
                .chain(),
        );
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    app
}

fn run_keys(app: &mut App, keys: &[(KeyCode, bool)]) {
    app.world_mut().resource_mut::<Queued>().0 = keys.to_vec();
    app.update();
}

#[test]
fn a_scripted_escape_closes_the_chat_line_as_a_real_one_does() {
    let mut app = scripted_keyboard();
    run_keys(&mut app, &[(KeyCode::Escape, true)]);
    let typing = app.world().resource::<crate::keys::Typing>();
    assert!(!typing.composing && typing.escape_taken());
}

#[test]
fn a_scripts_enter_never_submits_a_social_command_and_the_players_does() {
    for scripted in [false, true] {
        let mut app = scripted_keyboard();
        let command = [
            KeyCode::Slash,
            KeyCode::KeyS,
            KeyCode::KeyO,
            KeyCode::KeyC,
            KeyCode::KeyI,
            KeyCode::KeyA,
            KeyCode::KeyL,
            KeyCode::Space,
            KeyCode::KeyC,
            KeyCode::KeyA,
            KeyCode::KeyN,
            KeyCode::KeyC,
            KeyCode::KeyE,
            KeyCode::KeyL,
        ];
        let keys: Vec<_> = command
            .into_iter()
            .flat_map(|key| [(key, true), (key, false)])
            .collect();
        run_keys(&mut app, &keys);
        run_keys(
            &mut app,
            &[(KeyCode::Escape, true), (KeyCode::Escape, false)],
        );
        assert_eq!(
            app.world().resource::<crate::chat::ChatState>().draft(),
            "/social cancel"
        );
        assert!(!app.world().resource::<crate::keys::Typing>().composing);
        app.world_mut()
            .resource_mut::<crate::outbox::Outbox>()
            .issue_for(if scripted {
                Issuer::Script(Some(1))
            } else {
                Issuer::Player
            });
        // Enter opens the line again, and Enter submits it.
        for _ in 0..2 {
            run_keys(&mut app, &[(KeyCode::Enter, true), (KeyCode::Enter, false)]);
        }
        let cancelled = crate::chat::commands::testing::waiting::<crate::socials::Queued>(&app)
            .is_some_and(|queued| matches!(queued.request, crate::socials::Request::Cancel));
        assert_eq!(cancelled, !scripted);
    }
}

#[test]
fn chat_input_report_observes_scripted_enter_and_escape_results() {
    let mut app = scripted_keyboard();
    let report = |app: &App| {
        app.world()
            .resource::<crate::chat::ChatState>()
            .input_report(Some(app.world().resource::<crate::keys::Typing>()))
    };
    run_keys(&mut app, &[(KeyCode::Escape, true)]);
    assert_eq!(report(&app)["composing"], false);
    run_keys(
        &mut app,
        &[(KeyCode::Escape, false), (KeyCode::Enter, true)],
    );
    assert_eq!(
        report(&app),
        serde_json::json!({
            "composing": true,
            "composition_window": {"kind": "main"},
            "owner_window": {"kind": "main"},
            "tell_recipient": null,
            "other_text_input_active": false,
        })
    );
    run_keys(
        &mut app,
        &[(KeyCode::Enter, false), (KeyCode::Escape, true)],
    );
    assert_eq!(report(&app)["composing"], false);
    assert_eq!(report(&app)["composition_window"], serde_json::Value::Null);
}

#[test]
fn scripted_keys_type_what_a_us_keyboard_types() {
    let mut app = scripted_keyboard();
    let draft = |app: &App| {
        app.world()
            .resource::<crate::chat::ChatState>()
            .draft()
            .to_owned()
    };
    // Shift makes the next letter upper case; a held key types once.
    run_keys(
        &mut app,
        &[
            (KeyCode::ShiftLeft, true),
            (KeyCode::KeyH, true),
            (KeyCode::KeyH, true),
            (KeyCode::ShiftLeft, false),
            (KeyCode::KeyH, false),
            (KeyCode::KeyI, true),
            (KeyCode::KeyI, false),
            (KeyCode::Space, true),
            (KeyCode::Digit2, true),
            (KeyCode::Slash, true),
        ],
    );
    assert_eq!(draft(&app), "Hi 2/");
    // A Ctrl chord types nothing.
    run_keys(
        &mut app,
        &[(KeyCode::ControlLeft, true), (KeyCode::KeyA, true)],
    );
    assert_eq!(draft(&app), "Hi 2/");
    run_keys(
        &mut app,
        &[(KeyCode::ControlLeft, false), (KeyCode::KeyA, false)],
    );
    run_keys(&mut app, &[(KeyCode::Backspace, true)]);
    assert_eq!(draft(&app), "Hi 2");
}

#[test]
fn a_skin_button_is_pressed_by_its_name_unless_it_is_greyed() {
    use crate::outbox::Needs;
    use crate::skinned::SkinId;
    use crate::windows::WindowId;
    #[derive(Resource, Default)]
    struct Reached(Vec<Result<bool, String>>);
    let mut app = App::new();
    app.init_resource::<Reached>();
    for (id, needs) in [("FakeDone", Needs::Nothing), ("FakeGrey", Needs::Missing)] {
        app.world_mut().spawn((
            Node::default(),
            Button,
            InheritedVisibility::VISIBLE,
            SkinId {
                window: WindowId::Bank,
                id: id.into(),
            },
            needs,
        ));
    }
    app.add_systems(
        Update,
        |buttons: Buttons,
         layout: Layout,
         needs: Query<&Needs>,
         skins: Query<&SkinId>,
         mut reached: ResMut<Reached>| {
            let world = crate::online::OnlineState::new(true);
            for target in [
                ClickTarget::Button("bank", "FakeDone"),
                ClickTarget::Button("bank", "FakeGrey"),
                ClickTarget::Button("bank", "FakeNone"),
                ClickTarget::Button("merchant", "FakeDone"),
            ] {
                let found = reach(target, &buttons, &layout, &needs, world.world());
                reached.0.push(
                    found.map(|entity| skins.get(entity).is_ok_and(|skin| skin.id == "FakeDone")),
                );
            }
        },
    );
    app.update();
    let reached = &app.world().resource::<Reached>().0;
    assert_eq!(reached[0], Ok(true));
    assert_eq!(
        reached[1],
        Err(format!(
            "that button is greyed out: {}",
            crate::outbox::MISSING
        ))
    );
    // No such button, or none in that window.
    assert_eq!(reached[2], Err("click target is not visible".into()));
    assert_eq!(reached[3], Err("click target is not visible".into()));
}

#[test]
fn a_spellbook_edit_button_is_pressed_by_its_action_unless_it_is_greyed() {
    use crate::book_delete::Action;
    use crate::outbox::Needs;
    #[derive(Resource, Default)]
    struct Reached(Vec<Result<Action, String>>);
    let mut app = App::new();
    app.init_resource::<Reached>();
    for (action, needs) in [
        (Action::Earlier, Needs::Nothing),
        (Action::Later, Needs::Nothing),
        (Action::Confirm, Needs::Nothing),
        (Action::Cancel, Needs::Nothing),
        // Withheld, as P99 withholds deleting spells.
        (Action::Select, Needs::Missing),
    ] {
        app.world_mut().spawn((
            Node::default(),
            Button,
            InheritedVisibility::VISIBLE,
            action,
            needs,
        ));
    }
    app.add_systems(
        Update,
        |buttons: Buttons,
         layout: Layout,
         needs: Query<&Needs>,
         actions: Query<&Action>,
         mut reached: ResMut<Reached>| {
            let world = crate::online::OnlineState::new(true);
            for edit in [
                BookEdit::Earlier,
                BookEdit::Later,
                BookEdit::Confirm,
                BookEdit::Cancel,
                BookEdit::Delete,
            ] {
                let found = reach(
                    ClickTarget::BookEdit(edit),
                    &buttons,
                    &layout,
                    &needs,
                    world.world(),
                );
                reached
                    .0
                    .push(found.map(|entity| *actions.get(entity).unwrap()));
            }
        },
    );
    app.update();
    let reached = &app.world().resource::<Reached>().0;
    assert_eq!(
        reached[..4],
        [
            Ok(Action::Earlier),
            Ok(Action::Later),
            Ok(Action::Confirm),
            Ok(Action::Cancel)
        ]
    );
    assert_eq!(
        reached[4],
        Err(format!(
            "that button is greyed out: {}",
            crate::outbox::MISSING
        ))
    );
}

/// A zone with the player (7) and three gnolls (9 to 11) in it, and a
/// gnoll's death.
fn gnolls() -> (
    crate::online::OnlineState,
    impl Fn(u32) -> eq_client_core::WorldEvent,
) {
    use crate::online::testing;
    let mut online = crate::online::OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    for spawn_id in 9..=11 {
        let mut gnoll = testing::pet(spawn_id, 7);
        gnoll.pet_owner = None;
        testing::spawn_entry(&mut online, spawn_id, gnoll);
    }
    let death = |spawn_id| {
        eq_client_core::WorldEvent::Death(eq_client_core::Death {
            spawn_id,
            killer_id: 7,
            corpse_id: spawn_id,
            bind_zone_id: 0,
            corpse_name: None,
        })
    };
    (online, death)
}

#[test]
fn a_death_wait_ends_once_its_target_is_a_corpse_or_gone() {
    use crate::online::testing;
    let (mut online, death) = gnolls();
    let (soon, limit) = (Duration::from_secs(1), Duration::from_secs(90));
    assert_eq!(fallen(online.world(), Some(9), soon, limit), Ok(false));
    // Another spawn's death leaves it waiting.
    testing::news(&mut online, [death(10)]);
    assert_eq!(fallen(online.world(), Some(9), soon, limit), Ok(false));
    // The target's own does not: its corpse keeps its spawn ID.
    testing::news(&mut online, [death(9)]);
    assert_eq!(fallen(online.world(), Some(9), soon, limit), Ok(true));
    // A target that leaves the zone ends it too.
    assert_eq!(fallen(online.world(), Some(11), soon, limit), Ok(false));
    testing::news(&mut online, [eq_client_core::WorldEvent::Despawn(11)]);
    assert_eq!(fallen(online.world(), Some(11), soon, limit), Ok(true));
}

#[test]
fn a_death_wait_stops_without_a_target_or_once_its_time_is_up() {
    let (online, _) = gnolls();
    let limit = Duration::from_secs(90);
    // Nothing targeted as it started: it stops at once.
    assert_eq!(
        fallen(online.world(), None, Duration::ZERO, limit),
        Err("wait_dead needs a target")
    );
    // Still fighting at the limit, it waits; past it, it stops.
    assert_eq!(fallen(online.world(), Some(9), limit, limit), Ok(false));
    assert_eq!(
        fallen(
            online.world(),
            Some(9),
            limit + Duration::from_millis(1),
            limit
        ),
        Err("the target did not die in time")
    );
}

/// What typing `#line` sends, as `gm_request` answers it.
#[allow(
    clippy::unnecessary_wraps,
    reason = "compared with gm_request's result as it is"
)]
fn typed(line: &str) -> Result<eq_client_core::ClientCommand, String> {
    Ok(eq_client_core::ClientCommand::SendChat(
        eq_client_core::OutboundChat::Say(format!("#{line}")),
    ))
}

#[test]
fn any_gm_line_goes_as_typed_on_any_session_and_generation() {
    use crate::online::{OnlineState, testing as session};
    use eq_client_core::GameDialect;
    let mut online = OnlineState::new(true);
    session::admit(&mut online, 1, session::player(7));
    let lines = [
        "summon",
        "show zone_status",
        "set invulnerable on",
        "stun 8000",
        "setlanguage 28 20",
        "traindisc 52 55",
        "guild rename 3 Other",
        "spawn ScriptFixture 60 1 0 200",
        "spawn ScriptFixture 60 1 0 200 2 1 0 0 0 3",
        "depop 1",
        "depopzone",
        "givemoney 0 0 5 0",
    ];
    for generation in [GameDialect::Titanium, GameDialect::EqMac, GameDialect::Rof2] {
        session::generation(&mut online, generation);
        for line in lines {
            for local in [false, true] {
                assert_eq!(
                    gm_request(line, local, online.world()),
                    typed(line),
                    "{line} {generation:?} {local}"
                );
            }
        }
    }
    // Spaces collapse as the words do; only what the chat line cannot
    // take is refused.
    assert_eq!(
        gm_request("  show   buffs ", false, online.world()),
        typed("show buffs")
    );
    assert!(gm_request("", false, online.world()).is_err());
    assert!(gm_request("#summon", false, online.world()).is_err());
    assert!(gm_request("bell\u{7}", false, online.world()).is_err());
    assert_eq!(
        gm_request("emote caf\u{e9}", false, online.world()),
        typed("emote caf\u{e9}")
    );
    let longest = "x".repeat(eq_client_core::chat::MAX_TEXT - 1);
    assert_eq!(gm_request(&longest, false, online.world()), typed(&longest));
    assert!(gm_request(&format!("{longest}x"), false, online.world()).is_err());
}

#[test]
fn the_depop_helper_runs_only_locally_for_the_reconciled_current_npc() {
    use crate::online::{OnlineState, testing as session};
    use eq_client_core::{ClientCommand, SpawnKind, WorldEvent, targets::TargetState};

    let mut online = OnlineState::new(true);
    session::admit(&mut online, 1, session::player(7));
    let mut npc = session::pet(8, 0);
    npc.kind = SpawnKind::Npc;
    npc.pet_owner = None;
    let mut corpse = npc.clone();
    corpse.kind = SpawnKind::NpcCorpse;
    corpse.spawn_id = 9;
    session::spawns(&mut online, vec![npc.clone(), corpse]);
    let target = |spawn_id, revision| {
        WorldEvent::TargetAnswer(Admitted {
            session_id: 1,
            event: TargetAnswer::Changed {
                request_id: 0,
                state: TargetState {
                    revision,
                    spawn_id: Some(spawn_id),
                    available: true,
                },
            },
        })
    };
    for (spawn_id, revision) in [(7, 1), (9, 2)] {
        session::news(&mut online, [target(spawn_id, revision)]);
        // No NPC chosen: the line goes as typed, and the server answers.
        assert_eq!(gm_request("depop", true, online.world()), typed("depop"));
    }
    session::news(&mut online, [target(8, 3)]);
    assert!(matches!(
        gm_request("depop", true, online.world()),
        Ok(ClientCommand::Target(Stamped {
            stamp: Stamp { session_id: 1, .. },
            command: TargetCommand::DepopLocalNpc {
                target: TargetState {
                    revision: 3,
                    spawn_id: Some(8),
                    available: true
                },
                ..
            }
        }))
    ));
    // Off a local session the helper never runs: the line goes as typed.
    assert_eq!(gm_request("depop", false, online.world()), typed("depop"));
    assert_eq!(
        gm_request("depop 1", true, online.world()),
        typed("depop 1")
    );
    assert_eq!(
        gm_request("depopzone", true, online.world()),
        typed("depopzone")
    );
    session::generation(&mut online, eq_client_core::GameDialect::EqMac);
    assert_eq!(gm_request("depop", true, online.world()), typed("depop"));
    session::generation(&mut online, eq_client_core::GameDialect::Titanium);

    // A reused spawn ID cannot inherit the original selection.
    session::news(
        &mut online,
        [WorldEvent::Despawn(8), WorldEvent::Spawns(vec![npc])],
    );
    assert_eq!(gm_request("depop", true, online.world()), typed("depop"));
    online.select_target(Some(8));
    assert_eq!(gm_request("depop", true, online.world()), typed("depop"));
}

#[test]
fn scripted_clicks_reach_only_buttons_in_open_windows() {
    use bevy::ecs::system::SystemState;
    let mut world = World::new();
    let button = |world: &mut World, display| {
        let frame = world
            .spawn(Node {
                display,
                ..default()
            })
            .id();
        world
            .spawn((
                Node::default(),
                Interaction::None,
                InheritedVisibility::VISIBLE,
                super::super::give::GiveButton,
                ChildOf(frame),
            ))
            .id()
    };
    let closed = button(&mut world, Display::None);
    let mut state =
        SystemState::<(Commands, Buttons, Layout, Pointers, pointer::Aim)>::new(&mut world);
    let (_, buttons, layout, ..) = state.get_mut(&mut world).unwrap();
    assert_eq!(find(ClickTarget::Give, &buttons, &layout), None);
    let open = button(&mut world, Display::Flex);
    let (mut commands, mut buttons, layout, mut pointers, aim) = state.get_mut(&mut world).unwrap();
    assert_eq!(find(ClickTarget::Give, &buttons, &layout), Some(open));
    press(
        &mut commands,
        (open, marked(MouseButton::Left, ClickTarget::Give)),
        &aim,
        &mut buttons,
        &mut pointers,
    );
    state.apply(&mut world);
    assert_eq!(world.get::<Interaction>(open), Some(&Interaction::Pressed));
    assert!(
        world
            .get::<super::super::tooltip::ScriptPressed>(open)
            .is_some()
    );
    assert_eq!(world.get::<Interaction>(closed), Some(&Interaction::None));
}

#[test]
fn scripted_loot_buttons_reach_the_normal_request_with_both_destinations() {
    use crate::online::{OnlineState, testing};
    use eq_client_core::{
        ClientCommand, Coins, WorldEvent,
        loot::{LootResponse, LootUpdate},
    };
    for (auto, own) in [(false, false), (true, false), (false, true), (true, true)] {
        let target = ClickTarget::Trade(TradeClick::Take(0));
        let click = if auto {
            Step::RightClick(target)
        } else {
            Step::Click(target)
        };
        let (mut app, _) = background(vec![
            Step::Press(vec![KeyCode::KeyL]),
            Step::Wait(Duration::from_millis(100)),
            click,
            Step::Wait(Duration::from_secs(2)),
        ]);
        let online = scripted_loot_world(own);
        let rx = scripted_loot_input(&mut app, online);
        frame_at(&mut app, 0);
        assert!(matches!(
            rx.try_recv(),
            Ok(ClientCommand::Looting(Stamped {
                command: LootCommand::Open { corpse_id: 9, .. },
                ..
            }))
        ));
        let mut item = crate::preview::items().remove(0);
        item.details.flags.clear();
        if own {
            item.details.flags.push("NO DROP".into());
        }
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [
                WorldEvent::Loot(LootUpdate::Opened {
                    response: LootResponse::Normal,
                    coins: Coins::default(),
                }),
                WorldEvent::Loot(LootUpdate::Item {
                    place: 0,
                    item: Box::new(item),
                }),
                WorldEvent::Loot(LootUpdate::Listed { corpse_id: 9 }),
            ],
        );
        for ms in [10, 120, 250, 400, 550, 700, 850, 1000] {
            frame_at(&mut app, ms);
            assert_eq!(
                app.world().resource::<crate::confirm::Asked>().question(),
                None
            );
        }
        assert!(matches!(
            rx.try_recv(),
            Ok(ClientCommand::Looting(Stamped { command: LootCommand::Take { corpse_id: 9, own_id: 7, place: 0, auto: sent, .. }, .. })) if sent == auto
        ));
        assert!(
            rx.try_recv().is_err(),
            "one scripted gesture queues one request"
        );
        assert!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .loot()
                .unwrap()
                .items
                .contains_key(&0)
        );
    }
}

fn scripted_loot_world(own: bool) -> crate::online::OnlineState {
    use crate::online::{OnlineState, testing};
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 5, testing::player(7));
    testing::inventory(
        &mut online,
        eq_client_core::inventory::InventoryUpdate::Snapshot(Vec::new()),
    );
    let mut corpse = testing::pet(9, 7);
    corpse.kind = eq_client_core::SpawnKind::NpcCorpse;
    corpse.name = if own {
        "eXaMpLe's_corpse679"
    } else {
        "Test corpse"
    }
    .into();
    testing::spawns(&mut online, vec![corpse]);
    online.select_target(Some(9));
    online
}

#[test]
fn scripted_loot_confirmation_answers_while_the_question_is_open() {
    for auto in [false, true] {
        for accept in [false, true] {
            let target = ClickTarget::Trade(TradeClick::Take(0));
            let (mut app, _) = background(vec![
                Step::Press(vec![KeyCode::KeyL]),
                Step::Wait(Duration::from_millis(100)),
                if auto {
                    Step::RightClick(target)
                } else {
                    Step::Click(target)
                },
                Step::Wait(Duration::from_millis(400)),
                Step::Click(ClickTarget::Answer(accept)),
            ]);
            let rx = scripted_loot_input(&mut app, scripted_loot_world(false));
            app.add_systems(
                Update,
                (crate::confirm::buttons, crate::confirm::window)
                    .chain()
                    .after(guard_scope)
                    .before(crate::trade::no_drop::confirm),
            );
            let dialog = app
                .world_mut()
                .spawn(Node {
                    display: Display::None,
                    ..default()
                })
                .id();
            app.world_mut().spawn((
                Button,
                crate::confirm::AnswerButton(accept),
                ChildOf(dialog),
                laid_out(Vec2::new(600.0, 360.0), 40.0, 20),
            ));
            frame_at(&mut app, 0);
            assert!(matches!(
                rx.try_recv(),
                Ok(eq_client_core::ClientCommand::Looting(Stamped {
                    command: LootCommand::Open { .. },
                    ..
                }))
            ));
            scripted_loot_listing(&mut app, 0, true);
            let mut saw_question = false;
            for ms in (10..=1600).step_by(10) {
                let visible = app
                    .world()
                    .resource::<crate::confirm::Asked>()
                    .question()
                    .is_some();
                saw_question |= visible;
                app.world_mut().get_mut::<Node>(dialog).unwrap().display = if visible {
                    Display::Flex
                } else {
                    Display::None
                };
                frame_at(&mut app, ms);
            }
            assert!(
                saw_question,
                "another corpse must ask before the scripted answer"
            );
            assert_eq!(
                app.world().resource::<crate::confirm::Asked>().question(),
                None
            );
            if accept {
                assert!(
                    matches!(rx.try_recv(), Ok(eq_client_core::ClientCommand::Looting(Stamped { command: LootCommand::Take { auto: sent, .. }, .. })) if sent==auto)
                );
            }
            assert!(rx.try_recv().is_err(), "No sends nothing; Yes sends once");
            assert!(
                app.world()
                    .resource::<crate::online::OnlineState>()
                    .world()
                    .loot()
                    .unwrap()
                    .items
                    .contains_key(&0)
            );
        }
    }
}

#[test]
fn script_loot_explains_an_occupied_cursor_for_both_buttons_on_a_listed_item() {
    use eq_client_core::inventory::{InventorySlot, InventoryUpdate};
    for click in ["click", "right_click"] {
        let steps = parse::parse(
            &format!("press(\"L\")\nwait(100)\n{click}(\"loot\", 0)\nwait(500)"),
            Path::new("synthetic"),
        )
        .unwrap();
        let (mut app, _) = background(steps);
        let rx = scripted_loot_input(&mut app, scripted_loot_world(false));
        frame_at(&mut app, 0);
        assert!(matches!(
            rx.try_recv(),
            Ok(eq_client_core::ClientCommand::Looting(Stamped {
                command: LootCommand::Open { .. },
                ..
            }))
        ));
        scripted_loot_listing(&mut app, 0, false);
        let mut held = crate::preview::items().remove(0);
        held.slot = InventorySlot::CURSOR;
        crate::online::testing::inventory(
            &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
            InventoryUpdate::Snapshot(vec![held]),
        );
        for ms in (10..=1000).step_by(10) {
            frame_at(&mut app, ms);
        }
        let lines = app
            .world()
            .resource::<crate::chat::ChatState>()
            .history
            .lines(eq_client_core::chat::ChatTab::System);
        assert_eq!(
            lines
                .iter()
                .filter(|(_, line)| line.message.text == "Your cursor must be empty to loot.")
                .count(),
            1,
            "{click}"
        );
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn script_right_click_on_row_one_ignores_an_empty_row_zero_hover() {
    for competing_hover in [false, true] {
        let steps = parse::parse(
            "press(\"L\")\nwait(100)\nright_click(\"loot\", 1)\nwait(1000)",
            Path::new("synthetic"),
        )
        .unwrap();
        let (mut app, _) = background(steps);
        let rx = scripted_loot_input(&mut app, scripted_loot_world(false));
        app.world_mut().spawn((
            Button,
            crate::trade::Action::Take {
                place: 1,
                auto: false,
            },
            Node::default(),
            Interaction::None,
            laid_out(Vec2::new(300.0, 200.0), 50.0, 10),
        ));
        frame_at(&mut app, 0);
        assert!(matches!(
            rx.try_recv(),
            Ok(eq_client_core::ClientCommand::Looting(Stamped {
                command: LootCommand::Open { corpse_id: 9, .. },
                ..
            }))
        ));
        // The first pickup's server result left only row one populated.
        scripted_loot_listing(&mut app, 1, false);
        if competing_hover {
            let world = app.world_mut();
            let mut controls = world.query::<(&crate::trade::Action, &mut Interaction)>();
            for (action, mut interaction) in controls.iter_mut(world) {
                if matches!(action, crate::trade::Action::Take { place: 0, .. }) {
                    *interaction = Interaction::Hovered;
                }
            }
        }
        for ms in (10..=1500).step_by(10) {
            frame_at(&mut app, ms);
        }
        assert!(matches!(
            rx.try_recv(),
            Ok(eq_client_core::ClientCommand::Looting(Stamped {
                command: LootCommand::Take {
                    place: 1,
                    auto: true,
                    ..
                },
                ..
            }))
        ));
        assert!(rx.try_recv().is_err());
        let world = app.world().resource::<crate::online::OnlineState>().world();
        assert!(world.loot().unwrap().items.contains_key(&1));
        assert!(
            !world
                .inventory()
                .items()
                .contains_key(&eq_client_core::inventory::InventorySlot::CURSOR)
        );
    }
}

fn scripted_loot_listing(app: &mut App, place: u16, no_drop: bool) {
    use eq_client_core::{
        Coins, WorldEvent,
        loot::{LootResponse, LootUpdate},
    };
    let mut item = crate::preview::items().remove(0);
    item.details.flags = if no_drop {
        vec!["NO DROP".into()]
    } else {
        Vec::new()
    };
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        [
            WorldEvent::Loot(LootUpdate::Opened {
                response: LootResponse::Normal,
                coins: Coins::default(),
            }),
            WorldEvent::Loot(LootUpdate::Item {
                place,
                item: Box::new(item),
            }),
            WorldEvent::Loot(LootUpdate::Listed { corpse_id: 9 }),
        ],
    );
}

fn scripted_loot_input(
    app: &mut App,
    online: crate::online::OnlineState,
) -> std::sync::mpsc::Receiver<eq_client_core::ClientCommand> {
    let (tx, rx) = std::sync::mpsc::sync_channel(8);
    app.insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(Some(tx)))
        .init_resource::<crate::confirm::Asked>()
        .add_systems(
            Update,
            (
                crate::online::carry_as,
                crate::trade::input,
                crate::trade::no_drop::confirm,
            )
                .chain(),
        );
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = eq_client_assets::ui::InstalledClient::Titanium;
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .loot_no_drop = eq_client_core::no_drop::LootNoDrop::Ask;
    crate::keys::testing::install(app);
    // Direct looting has no native default. Bind the key that the fixture presses.
    crate::keys::testing::bind(
        app,
        crate::keys::Act::Loot,
        crate::keys::Chord::key(KeyCode::KeyL),
    );
    app.world_mut().spawn((
        Button,
        crate::trade::Action::Take {
            place: 0,
            auto: false,
        },
        Interaction::None,
        Node::default(),
        laid_out(Vec2::new(200.0, 200.0), 50.0, 10),
    ));
    rx
}

#[test]
fn scripted_drop_click_uses_the_inventory_button_and_ordinary_confirmation() {
    drop_script(false, r#"click("answer", "yes")"#, DropAnswer::Click(true));
}

#[test]
fn script_world_click_runs_the_scene_release_and_default_confirmation() {
    drop_script(true, r#"click("answer", "yes")"#, DropAnswer::Click(true));
}

#[test]
fn scripted_drop_answer_no_keeps_the_cursor_on_the_first_click() {
    for world in [false, true] {
        drop_script(world, r#"click("answer", "no")"#, DropAnswer::Click(false));
    }
}

#[test]
fn scripted_drop_answers_by_screen_id_reach_the_same_buttons() {
    for world in [false, true] {
        for (id, yes) in [("No_Button", false), ("Yes_Button", true)] {
            drop_script(
                world,
                &format!(r#"click("button", "confirmation", "{id}")"#),
                DropAnswer::Click(yes),
            );
        }
    }
}

#[test]
fn scripted_drop_xml_piece_name_misses_a_visible_question() {
    drop_script(
        true,
        r#"click("button", "confirmation", "CD_No_Button")"#,
        DropAnswer::WrongName,
    );
}

#[test]
fn scripted_drop_answer_no_misses_an_expired_question() {
    drop_script(true, r#"click("answer", "no")"#, DropAnswer::Expired);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DropAnswer {
    Click(bool),
    StillDrawn,
    ExpiredAtRelease,
    WrongName,
    Expired,
    Ineligible,
}

#[test]
fn scripted_drop_no_fails_if_the_owner_expired_or_the_dialog_stays_visible() {
    for issue in [DropAnswer::ExpiredAtRelease, DropAnswer::StillDrawn] {
        drop_script(false, r#"click("answer", "no")"#, issue);
    }
}

fn drop_script(world_gesture: bool, answer: &str, expected: DropAnswer) {
    cursor_script(world_gesture, answer, expected, CursorItem::Single);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CursorItem {
    Single,
    VerifiedStack,
    NoDropStack,
}

#[test]
fn scripted_drop_world_release_asks_only_for_a_verified_cursor_stack() {
    for (item, expected) in [
        (CursorItem::VerifiedStack, DropAnswer::Click(false)),
        (CursorItem::NoDropStack, DropAnswer::Ineligible),
    ] {
        cursor_script(true, r#"click("answer", "no")"#, expected, item);
    }
}

fn cursor_script(world_gesture: bool, answer: &str, expected: DropAnswer, cursor: CursorItem) {
    use crate::{
        confirm::Question,
        online::{OnlineState, testing},
    };
    use eq_client_core::inventory::{InventorySlot, InventoryUpdate};

    let start = if world_gesture {
        r#"click("world", 7, 400, 300)"#
    } else {
        r#"click("drop")"#
    };
    let wait = if expected == DropAnswer::Expired {
        20_500
    } else {
        100
    };
    let source = format!("{start}\nwait({wait})\n{answer}\n");
    let program = Program::parse(&source, Path::new(".")).unwrap();
    let (mut app, _) = background(Vec::new());
    app.insert_resource(Script::from_program(program));
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 7, testing::player(9));
    testing::empty_carried_coins(&mut online);
    let mut item = crate::preview::items().remove(0);
    item.slot = InventorySlot::CURSOR;
    item.bag_slots = 0;
    item.stack_count = None;
    item.rules.ground_drop_serial = std::num::NonZeroU32::new(17);
    if cursor != CursorItem::Single {
        item.stack_count = Some(19);
        item.rules.stack_size = 20;
        item.details.flags.clear();
        if cursor == CursorItem::NoDropStack {
            // Titanium withholds the droppable instance serial for NO DROP items.
            item.details.flags.push("NO DROP".into());
            item.rules.ground_drop_serial = None;
        }
    }
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item.clone()]));
    let revision = online.world().inventory().revision();
    match cursor {
        CursorItem::NoDropStack => {
            let error = online.world().prepare_cursor_drop().unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("not a verified droppable instance")
            );
        }
        CursorItem::VerifiedStack => assert!(online.world().prepare_cursor_drop().is_ok()),
        CursorItem::Single => {}
    }
    let (sender, receiver) = std::sync::mpsc::sync_channel(4);
    app.insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(Some(sender)));
    drop_input(&mut app, world_gesture);
    let prompt = Question::DropItem {
        request_id: 1,
        session_id: 7,
        revision,
        item_id: item.details.id,
    };
    run_drop_answer(&mut app, prompt, expected, &receiver);
    let world = app.world().resource::<OnlineState>().world();
    assert_eq!(
        world.inventory().items().get(&InventorySlot::CURSOR),
        Some(&item)
    );
    assert_eq!(world.inventory().revision(), revision);
    assert_eq!(
        app.world()
            .resource::<crate::inventory::InventoryState>()
            .cursor_drop_hidden(world),
        expected == DropAnswer::Click(true)
    );
    if expected != DropAnswer::Click(true) {
        assert!(receiver.try_recv().is_err());
        return;
    }
    let eq_client_core::ClientCommand::Inventory(Stamped {
        stamp,
        command: InventoryCommand::Drop(request),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected one confirmed drop");
    };
    assert_eq!(request.revision, revision);
    assert_eq!(
        (stamp.session_id, request.own_id, request.item),
        (7, 9, item)
    );
    assert!(receiver.try_recv().is_err());
}

fn drop_input(app: &mut App, world_gesture: bool) {
    use crate::{
        inventory::ground_drop::{DropButton, input},
        windows::{Shown, WindowId},
    };

    app.init_resource::<crate::confirm::Asked>().add_systems(
        Update,
        (
            crate::confirm::settle,
            crate::confirm::buttons,
            input,
            crate::confirm::window,
        )
            .chain()
            .after(guard_scope),
    );
    if world_gesture {
        app.init_resource::<crate::entities::NearbyEntities>()
            .add_systems(
                Update,
                (crate::target::input, crate::target::aim)
                    .chain()
                    .before(input),
            );
        let mut camera = Camera::default();
        camera.computed.clip_from_view = bevy::math::proj::perspective_infinite_reverse(
            std::f32::consts::FRAC_PI_4,
            4.0 / 3.0,
            0.1,
        );
        camera.computed.target_info = Some(bevy::camera::RenderTargetInfo {
            physical_size: UVec2::new(800, 600),
            scale_factor: 1.0,
        });
        app.world_mut().spawn((
            camera,
            GlobalTransform::from_translation(Vec3::new(0.0, 0.0, 10.0)),
            crate::OrbitCamera {
                focus: Vec3::ZERO,
                radius: 10.0,
                yaw: 0.0,
                pitch: 0.0,
                pulled: None,
                view: default(),
                look: 0.0,
            },
        ));
    } else {
        app.world_mut()
            .resource_mut::<Shown>()
            .open(WindowId::Inventory);
        app.world_mut().spawn((
            Button,
            DropButton,
            laid_out(Vec2::new(240.0, 360.0), 40.0, 1),
        ));
    }
}

fn run_drop_answer(
    app: &mut App,
    prompt: crate::confirm::Question,
    expected: DropAnswer,
    receiver: &std::sync::mpsc::Receiver<eq_client_core::ClientCommand>,
) {
    use crate::{
        clicks::LeftButton,
        confirm::{AnswerButton, Asked},
        real_clock::TestNow,
        skinned::SkinId,
        windows::{Shown, WindowId},
    };

    let dialog = app.world_mut().spawn(Node::default()).id();
    let buttons = [(true, "Yes_Button", 600.0), (false, "No_Button", 700.0)].map(|(yes, id, x)| {
        let entity = app
            .world_mut()
            .spawn((
                Button,
                AnswerButton(yes),
                SkinId {
                    window: WindowId::Confirmation,
                    id: id.into(),
                },
                ChildOf(dialog),
                laid_out(Vec2::new(x, 360.0), 40.0, 2),
            ))
            .id();
        (entity, yes)
    });
    let startup = app.world().resource::<Time<Real>>().startup();
    let expired = expected == DropAnswer::Expired;
    let skip = if expired { 20_000 } else { 0 };
    let showing = |app: &App| {
        let shown = app.world().resource::<Shown>();
        shown.is_open(WindowId::Confirmation)
    };
    let mut asked = false;
    let mut checked_piece = false;
    let mut pressed = None;
    let mut clicked = None;
    for ms in (0..=1_500).step_by(10) {
        let before = app.world().resource::<Asked>().question();
        let visible = showing(app);
        app.world_mut().get_mut::<Node>(dialog).unwrap().display =
            if visible || (clicked.is_some() && expected == DropAnswer::StillDrawn) {
                Display::Flex
            } else {
                Display::None
            };
        // Skip idle frames inside the long wait. Both clocks pass the real drop deadline.
        let at = if ms >= 600 { ms + skip } else { ms };
        // Advance only the owner clock after a genuine press. Withdrawal on
        // expiry must not count as accepting No.
        let owner_at = if pressed.is_some() && expected == DropAnswer::ExpiredAtRelease {
            at + 21_000
        } else {
            at
        };
        app.insert_resource(TestNow(startup + Duration::from_millis(owner_at)));
        checked_piece |= drop_answer_frame(app, at, prompt);
        let after = app.world().resource::<Asked>().question();
        if ms == 600 && expired {
            assert_eq!((before, after), (Some(prompt), None));
            assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Running);
        }
        if after.is_some() {
            assert_eq!(after, Some(prompt));
            asked = true;
            assert!(receiver.try_recv().is_err());
        }
        for (entity, yes) in buttons {
            if interaction(app, entity) == Interaction::Pressed {
                assert!(visible);
                assert_eq!((before, after), (Some(prompt), Some(prompt)));
                assert!(pressed.replace(yes).is_none());
            }
            if app.world().resource::<LeftButton>().clicked(entity) {
                assert!(visible);
                assert_eq!((before, after), (Some(prompt), None));
                assert_eq!(pressed, Some(yes));
                assert!(clicked.replace(yes).is_none());
            }
        }
    }
    assert_eq!(asked, expected != DropAnswer::Ineligible);
    check_drop_outcome(
        app.world().resource::<RunStatus>(),
        expected,
        pressed,
        clicked,
    );
    assert_eq!(checked_piece, expected == DropAnswer::WrongName);
    assert!(!app.world().contains_resource::<Script>());
    // Only the question no step answered still waits, for the player.
    let waits = expected == DropAnswer::WrongName;
    let owner = app.world().resource::<Asked>();
    assert_eq!(owner.question(), waits.then_some(prompt));
    assert!(!owner.answered());
    assert_eq!(showing(app), waits);
}

fn check_drop_outcome(
    status: &RunStatus,
    expected: DropAnswer,
    pressed: Option<bool>,
    clicked: Option<bool>,
) {
    match expected {
        DropAnswer::Click(yes) => {
            assert_eq!(status.phase(), Phase::Completed);
            assert_eq!((pressed, clicked), (Some(yes), Some(yes)));
            check_answer_receipt(status, yes);
            assert_eq!(
                status
                    .events()
                    .iter()
                    .filter(|e| e.message == "Drop declined and cursor retained")
                    .count(),
                usize::from(!yes)
            );
        }
        DropAnswer::ExpiredAtRelease | DropAnswer::StillDrawn => {
            assert_eq!((pressed, clicked), (Some(false), Some(false)));
            check_answer_receipt(status, false);
            assert_eq!(status.phase(), Phase::Failed);
            let reason = if expected == DropAnswer::StillDrawn {
                "drop confirmation remained visible"
            } else {
                "drop owner did not accept No"
            };
            let last = &status.events().back().unwrap().message;
            assert!(last.contains(reason), "{last}");
        }
        DropAnswer::WrongName | DropAnswer::Expired | DropAnswer::Ineligible => {
            assert_eq!(status.phase(), Phase::Failed);
            assert_eq!(status.line(), Some(3));
            let event = status.events().back().unwrap();
            assert!(event.message.contains("click target is not visible"));
            assert_eq!((pressed, clicked), (None, None));
        }
    }
}

/// On the XML-name attempt, check the actual lookup immediately before the driver
/// runs.
fn drop_answer_frame(app: &mut App, at: u64, prompt: crate::confirm::Question) -> bool {
    use crate::{
        confirm::Asked,
        keys::Keys,
        windows::{Shown, WindowId},
    };
    use bevy::ecs::system::SystemState;

    let piece = ClickTarget::Button("confirmation", "CD_No_Button");
    let attempting = app.world().get_resource::<Script>().is_some_and(|script| {
        matches!(script.current.as_ref(), Some((Step::Click(target), _)) if *target == piece)
    });
    if !attempting {
        frame_at(app, at);
        return false;
    }

    assert_eq!(app.world().resource::<Asked>().question(), Some(prompt));
    assert!(
        app.world()
            .resource::<Shown>()
            .is_open(WindowId::Confirmation)
    );
    let mut state =
        SystemState::<(Buttons, Layout, Keys, Query<&Window, With<PrimaryWindow>>)>::new(
            app.world_mut(),
        );
    let (buttons, layout, keys, windows) = state.get_mut(app.world_mut()).unwrap();
    assert!(!windows.single().unwrap().focused);
    assert!(keys.has_keyboard());
    let no = find(ClickTarget::Answer(false), &buttons, &layout).unwrap();
    let named = ClickTarget::Button("confirmation", "No_Button");
    assert_eq!(find(named, &buttons, &layout), Some(no));
    assert_eq!(find(piece, &buttons, &layout), None);

    frame_at(app, at);
    // The failed background script relinquishes input. The question it left
    // unanswered stays, though the window is behind others.
    let script = app.world().resource::<Script>();
    assert_eq!(script.status().phase(), Phase::Failed);
    assert!(!script.owns_input);
    assert_eq!(app.world().resource::<Asked>().question(), Some(prompt));
    assert!(
        app.world()
            .resource::<Shown>()
            .is_open(WindowId::Confirmation)
    );
    true
}

/// The normal script driver, tracker and confirmation owner. Only the
/// geometry and the initial question are supplied by the fixture.
fn pressed_answer(yes: bool) -> (App, Entity) {
    press_dialog(
        yes,
        crate::online::OnlineState::new(false),
        crate::confirm::Question::BugReport,
    )
}

fn press_dialog(
    yes: bool,
    online: crate::online::OnlineState,
    question: crate::confirm::Question,
) -> (App, Entity) {
    use crate::confirm::{AnswerButton, Asked};
    let (mut app, _) = background(vec![Step::Click(ClickTarget::Answer(yes))]);
    app.insert_resource(online)
        .init_resource::<Asked>()
        .add_systems(Update, crate::confirm::buttons.after(guard_scope));
    app.world_mut().resource_mut::<Asked>().put(question);
    app.world_mut()
        .resource_mut::<crate::windows::Shown>()
        .open(crate::windows::WindowId::Confirmation);
    let entity = app
        .world_mut()
        .spawn((
            Button,
            AnswerButton(yes),
            laid_out(Vec2::new(600.0, 360.0), 40.0, 2),
        ))
        .id();
    for ms in [0, 10, 260] {
        frame_at(&mut app, ms);
    }
    assert_eq!(interaction(&app, entity), Interaction::Pressed);
    assert!(
        app.world()
            .resource::<ButtonInput<MouseButton>>()
            .just_pressed(MouseButton::Left)
    );
    assert!(
        !app.world()
            .resource::<crate::clicks::LeftButton>()
            .clicked(entity)
    );
    assert_eq!(app.world().resource::<Asked>().question(), Some(question));
    (app, entity)
}

#[test]
fn scripted_answer_delivery_requires_the_original_cursor_revision() {
    use crate::online::{OnlineState, testing};
    use eq_client_core::inventory::{InventorySlot, InventoryUpdate};

    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 7, testing::player(9));
    let mut item = crate::preview::items().remove(0);
    item.slot = InventorySlot::CURSOR;
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item.clone()]));
    let revision = online.world().inventory().revision();
    let question = crate::confirm::Question::DestroyItem {
        session_id: 7,
        choice: online.world().choose_item(InventorySlot::CURSOR).unwrap(),
        item_id: item.details.id,
    };
    let (mut app, entity) = press_dialog(true, online, question);
    // The same displayed item ID does not restore the old permission.
    {
        let mut current = app.world_mut().resource_mut::<OnlineState>();
        testing::inventory(&mut current, InventoryUpdate::Snapshot(vec![item]));
        assert_ne!(current.world().inventory().revision(), revision);
    }
    missed_answer(&mut app, entity, question, "confirmation question changed");
}

fn check_answer_receipt(status: &RunStatus, yes: bool) {
    let expected = if yes {
        "Confirmation click delivered: Yes"
    } else {
        "Confirmation click delivered: No"
    };
    assert_eq!(answer_receipts(status), [expected]);
}

fn answer_receipts(status: &RunStatus) -> Vec<&str> {
    status
        .events()
        .iter()
        .map(|event| event.message.as_str())
        .filter(|message| message.starts_with("Confirmation click delivered: "))
        .collect()
}

#[test]
fn scripted_answer_delivery_requires_a_real_click_and_a_separate_owner_result() {
    use crate::confirm::{Answer, Asked, Question};
    for yes in [false, true] {
        let (mut app, entity) = pressed_answer(yes);
        frame_at(&mut app, 270);
        assert!(
            app.world()
                .resource::<crate::clicks::LeftButton>()
                .clicked(entity)
        );
        assert_eq!(
            app.world_mut()
                .resource_mut::<Asked>()
                .answer(Question::BugReport),
            Some(if yes { Answer::Yes } else { Answer::No })
        );
        for ms in [280, 300, 500] {
            frame_at(&mut app, ms);
            assert!(
                !app.world()
                    .resource::<crate::clicks::LeftButton>()
                    .clicked(entity)
            );
            assert!(!app.world().resource::<Asked>().answered());
        }
        let status = app.world().resource::<RunStatus>();
        assert_eq!(status.phase(), Phase::Completed);
        check_answer_receipt(status, yes);
    }
}

fn missed_answer(app: &mut App, entity: Entity, question: crate::confirm::Question, reason: &str) {
    use crate::confirm::Asked;
    for ms in [270, 280, 500] {
        frame_at(app, ms);
        assert!(
            !app.world()
                .resource::<crate::clicks::LeftButton>()
                .clicked(entity)
        );
        assert!(
            !app.world()
                .resource::<ButtonInput<MouseButton>>()
                .pressed(MouseButton::Left)
        );
        let asked = app.world().resource::<Asked>();
        assert_eq!(asked.question(), Some(question));
        assert!(!asked.answered());
    }
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Failed);
    assert!(status.events().back().unwrap().message.contains(reason));
    assert_eq!(answer_receipts(status), [] as [&str; 0]);
}

#[test]
fn scripted_answer_delivery_fails_when_covered_or_replaced_after_the_press() {
    use crate::confirm::{AnswerButton, Question};
    for covered in [true, false] {
        let (mut app, entity) = pressed_answer(false);
        if covered {
            app.world_mut().spawn((
                Node::default(),
                bevy::ui::FocusPolicy::Block,
                laid_out(Vec2::new(600.0, 360.0), 40.0, 3),
            ));
        } else {
            app.world_mut().despawn(entity);
            app.world_mut().spawn((
                Button,
                AnswerButton(false),
                laid_out(Vec2::new(600.0, 360.0), 40.0, 2),
            ));
        }
        missed_answer(
            &mut app,
            entity,
            Question::BugReport,
            "confirmation target changed",
        );
    }
}

#[test]
fn scripted_answer_delivery_rechecks_the_question_after_receive_before_answering() {
    use crate::confirm::{Asked, Question};
    let (mut app, entity) = pressed_answer(true);
    app.add_systems(
        Update,
        (|mut asked: ResMut<Asked>| {
            if asked.question() == Some(Question::BugReport) {
                asked.withdraw(Question::BugReport);
                asked.put(Question::GuildDisband);
            }
        })
        .before(guard_scope),
    );
    missed_answer(
        &mut app,
        entity,
        Question::GuildDisband,
        "confirmation question changed",
    );
}

#[test]
fn scripted_answer_delivery_does_not_treat_an_untracked_no_as_refusal() {
    let (mut app, entity) = pressed_answer(false);
    // Keep the geometry and pointer intact but withdraw the real press.
    app.world_mut()
        .resource_mut::<crate::clicks::LeftButton>()
        .claim(entity);
    missed_answer(
        &mut app,
        entity,
        crate::confirm::Question::BugReport,
        "confirmation click was not delivered",
    );
}

/// The confirmation dialog, its Yes or its No laid out as the skin draws it
/// (with its skin id).
fn confirmation(app: &mut App, yes: bool) {
    use crate::{
        confirm::{AnswerButton, Asked, QuestionText},
        skinned::SkinId,
        windows::{Shown, WindowId},
    };

    app.init_resource::<Asked>()
        .init_resource::<crate::chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .insert_resource(crate::slash_commands::all())
        .init_resource::<crate::spellbook::SpellNames>()
        .add_systems(
            Update,
            (
                crate::confirm::buttons,
                crate::confirm::window,
                crate::confirm::show,
            )
                .chain()
                .after(guard_scope),
        );
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Confirmation);
    let dialog = app.world_mut().spawn(Node::default()).id();
    app.world_mut()
        .spawn((QuestionText, Text::default(), ChildOf(dialog)));
    app.world_mut().spawn((
        Button,
        AnswerButton(yes),
        SkinId {
            window: WindowId::Confirmation,
            id: if yes { "Yes_Button" } else { "No_Button" }.into(),
        },
        ChildOf(dialog),
        laid_out(Vec2::new(600.0, 360.0), 40.0, 2),
    ));
}

/// A duel question shown, its Yes laid out as the skin draws it (with
/// its skin id), and a script running one step at it: the script
/// accepts as the player's click does, once, and the question closes.
fn a_script_step_accepts_a_duel(step: Step) {
    use crate::online::{OnlineState, testing};
    use eq_client_core::{
        WorldEvent,
        confirmations::{ConsentId, ConsentKind},
        socials::DuelQuestion,
    };

    let (mut app, _) = background(vec![step]);
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 7, testing::player(9));
    let id = ConsentId {
        session_id: 7,
        kind: ConsentKind::Duel,
        sequence: 1,
    };
    testing::news(
        &mut online,
        [WorldEvent::DuelOffer(DuelQuestion { id, challenger: 5 })],
    );
    let (sender, receiver) = std::sync::mpsc::sync_channel(4);
    app.insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(Some(sender)));
    confirmation(&mut app, true);
    for ms in (0..=1_000).step_by(10) {
        frame_at(&mut app, ms);
    }
    check_answer_receipt(app.world().resource::<RunStatus>(), true);
    // The Yes went out once, as the player's own click sends it.
    let sent: Vec<_> = receiver.try_iter().collect();
    assert!(
        matches!(
            sent.as_slice(),
            [eq_client_core::ClientCommand::Duel(Stamped { stamp: Stamp { session_id: 7, .. }, command: DuelCommand::Answer { offer_id, accept: true } })] if *offer_id == id
        ),
        "{sent:?}"
    );
    assert!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .duel()
            .is_none()
    );
}

#[test]
fn a_script_can_accept_a_duel() {
    a_script_step_accepts_a_duel(Step::Click(ClickTarget::Answer(true)));
}

/// Named by its skin id, the Yes is the same control.
#[test]
fn a_script_can_accept_a_duel_by_the_buttons_skin_id() {
    a_script_step_accepts_a_duel(Step::Click(ClickTarget::Button(
        "confirmation",
        "Yes_Button",
    )));
}

/// A held click presses a control as a click does.
#[test]
fn a_script_can_accept_a_duel_with_a_held_click() {
    a_script_step_accepts_a_duel(Step::HoldClick(
        ClickTarget::Answer(true),
        Duration::from_millis(200),
    ));
}

#[test]
fn scripted_drop_click_cannot_open_confirmation_when_capability_is_withheld() {
    use crate::{
        confirm::Asked,
        inventory::ground_drop::{DropButton, input},
        online::{OnlineState, testing},
        windows::{Shown, WindowId},
    };
    use eq_client_core::{
        Capability, WorldEvent,
        inventory::{InventorySlot, InventoryUpdate},
    };

    let (mut app, _) = background(vec![Step::Click(ClickTarget::Drop)]);
    let mut online = OnlineState::new(true);
    testing::news(
        &mut online,
        [WorldEvent::Entered {
            capabilities: Capability::ALL
                .into_iter()
                .filter(|capability| *capability != Capability::GroundDropping)
                .collect(),
            choices: vec![],
            session_id: 7,
            zone: "fixture".into(),
            player: Box::new(testing::player(9)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    testing::connect(&mut online, true);
    testing::empty_carried_coins(&mut online);
    let mut item = crate::preview::items().remove(0);
    item.slot = InventorySlot::CURSOR;
    item.bag_slots = 0;
    item.stack_count = None;
    item.rules.ground_drop_serial = std::num::NonZeroU32::new(17);
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item]));
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    app.insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .init_resource::<Asked>()
        .add_systems(Update, input);
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Inventory);
    let button = app
        .world_mut()
        .spawn((
            Button,
            DropButton,
            laid_out(Vec2::new(240.0, 360.0), 40.0, 1),
        ))
        .id();

    for ms in (0..=1_500).step_by(10) {
        frame_at(&mut app, ms);
        assert!(app.world().resource::<Asked>().question().is_none());
    }
    assert_eq!(
        app.world().get::<Node>(button).unwrap().display,
        Display::None
    );
    assert!(receiver.try_recv().is_err());
}

/// An offline app driving `steps`, with the real pointer outside its
/// window and the script pointer's arrow, on a clock the test sets.
fn pointing(steps: Vec<Step>) -> App {
    let mut app = crate::testing::app();
    app.insert_resource(Time::<Real>::new(std::time::Instant::now()))
        .init_resource::<crate::windows::Moves>()
        .add_message::<bevy::input::keyboard::KeyboardInput>()
        .add_message::<bevy::window::WindowFocused>()
        .add_message::<AppExit>()
        .insert_resource(Script::new(steps).offline_preview(true))
        .add_systems(Startup, pointer::spawn)
        .add_systems(Update, (drive, pointer::draw).chain());
    app
}

/// Production `PreUpdate` input/drive/click order, without any OS window or
/// network connection. The script has public-session input permissions.
pub(super) fn background(steps: Vec<Step>) -> (App, Entity) {
    let mut app = crate::testing::app();
    app.insert_resource(Time::<Real>::new(std::time::Instant::now()))
        .init_resource::<crate::windows::Moves>()
        .add_message::<bevy::input::keyboard::KeyboardInput>()
        .add_message::<bevy::input::keyboard::KeyboardFocusLost>()
        .add_message::<bevy::input::mouse::MouseButtonInput>()
        .add_message::<bevy::input::mouse::MouseWheel>()
        .add_message::<bevy::input::mouse::MouseMotion>()
        .add_message::<bevy::window::WindowFocused>()
        .add_message::<AppExit>()
        .init_resource::<SeenKeys>()
        .add_systems(
            PreUpdate,
            (
                bevy::input::keyboard::keyboard_input_system,
                bevy::input::mouse::mouse_button_input_system,
            )
                .in_set(bevy::input::InputSystems),
        )
        .add_systems(Update, collect_keys);
    app.add_systems(
        PreUpdate,
        crate::keys::release_on_focus_loss
            .after(bevy::input::InputSystems)
            .before(drive),
    );
    crate::install_script(&mut app, (None, None), true);
    app.insert_resource(Script::new(steps));
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    app.world_mut().get_mut::<Window>(window).unwrap().focused = false;
    (app, window)
}

#[derive(Default, Resource)]
struct SeenKeys(Vec<bevy::input::keyboard::KeyboardInput>);

fn collect_keys(
    mut events: MessageReader<bevy::input::keyboard::KeyboardInput>,
    mut seen: ResMut<SeenKeys>,
) {
    seen.0.extend(events.read().cloned());
}

pub(super) fn native_key(app: &mut App, window: Entity, key_code: KeyCode, pressed: bool) {
    use bevy::input::{ButtonState, keyboard::KeyboardInput};
    let state = if pressed {
        ButtonState::Pressed
    } else {
        ButtonState::Released
    };
    let (logical_key, text) = parse::typed(key_code, false, false);
    app.world_mut().write_message(KeyboardInput {
        key_code,
        logical_key,
        state,
        text: text.filter(|_| pressed).map(Into::into),
        repeat: false,
        window,
    });
}

fn set_focus(app: &mut App, window: Entity, focused: bool) {
    app.world_mut().get_mut::<Window>(window).unwrap().focused = focused;
    app.world_mut()
        .write_message(bevy::window::WindowFocused { window, focused });
}

fn pressed_give() -> (App, Entity, Entity) {
    let (mut app, window) = background(vec![Step::HoldClick(
        ClickTarget::Give,
        Duration::from_secs(2),
    )]);
    let (give, _) = give_and_attack(&mut app);
    for ms in [0, 10, 260] {
        frame_at(&mut app, ms);
    }
    assert_eq!(interaction(&app, give), Interaction::Pressed);
    assert!(
        app.world()
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Left)
    );
    (app, window, give)
}

#[test]
fn background_runs_use_public_permissions_and_do_not_repeat_held_input() {
    use bevy::ecs::system::RunSystemOnce;
    let (mut app, window) = background(vec![Step::Hold(
        vec![KeyCode::KeyW],
        Duration::from_millis(100),
    )]);
    set_focus(&mut app, window, true);
    frame_at(&mut app, 0);
    assert!(app.world().resource::<Script>().owns_input);
    assert!(!app.world().resource::<Script>().local);
    assert!(!app.world().resource::<Script>().offline);
    assert!(app.world().resource::<Script>().background_owns_input());
    assert!(
        app.world_mut()
            .run_system_once(|keys: crate::keys::Keys| keys.has_keyboard())
            .unwrap()
    );
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Middle);
    set_focus(&mut app, window, false);
    app.world_mut()
        .write_message(bevy::input::keyboard::KeyboardFocusLost);
    frame_at(&mut app, 20);
    let keys = app.world().resource::<ButtonInput<KeyCode>>();
    assert!(keys.pressed(KeyCode::KeyW));
    assert!(!keys.just_pressed(KeyCode::KeyW));
    assert!(
        !app.world()
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Middle)
    );
    set_focus(&mut app, window, true);
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(Some(Vec2::new(10.0, 10.0)));
    for ms in [40, 100, 110] {
        frame_at(&mut app, ms);
    }
    assert!(!app.world().contains_resource::<Script>());
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed
    );
    let events = &app.world().resource::<SeenKeys>().0;
    assert_eq!(
        events
            .iter()
            .filter(|event| event.state.is_pressed())
            .count(),
        1
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| !event.state.is_pressed())
            .count(),
        1
    );
}

#[test]
fn a_run_that_fails_stops_autorun_once_and_a_relatched_autorun_stays_on() {
    // The real status copy (`observe`) rewrites the status every frame
    // while the finished run stays loaded; the stop acts only when the
    // run first reads Failed.
    let autorun = |app: &App| app.world().resource::<crate::motion::Controls>().autorun();
    let (mut app, _) = background(Vec::new());
    app.init_resource::<crate::motion::Controls>().add_systems(
        Update,
        crate::motion::stop_autorun_after_failed_script.after(observe),
    );
    // Nothing to hover: the run fails there.
    app.insert_resource(Script::new(vec![
        Step::Wait(Duration::from_millis(15)),
        Step::Hover(ClickTarget::Give),
    ]));
    app.world_mut()
        .resource_mut::<crate::motion::Controls>()
        .set_autorun(true);
    frame_at(&mut app, 0);
    frame_at(&mut app, 10);
    assert!(autorun(&app), "the run is under way");
    for ms in 20..30 {
        frame_at(&mut app, ms);
        if app.world().resource::<RunStatus>().phase() == Phase::Failed {
            break;
        }
    }
    assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Failed);
    assert!(
        app.world().get_resource::<Script>().is_some(),
        "the run stays loaded"
    );
    assert!(!autorun(&app), "a failed run takes the latch off");
    app.world_mut()
        .resource_mut::<crate::motion::Controls>()
        .set_autorun(true);
    for ms in (30..=200).step_by(10) {
        frame_at(&mut app, ms);
    }
    assert!(autorun(&app), "the player's latch after the run stays on");
    // A run that completes leaves the latch.
    app.insert_resource(Script::new(vec![Step::Wait(Duration::from_millis(10))]));
    for ms in (210..=400).step_by(10) {
        frame_at(&mut app, ms);
    }
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed
    );
    assert!(autorun(&app), "a completed run leaves the latch");
}

#[test]
fn a_public_run_holds_its_keys_through_a_loss_of_focus() {
    let (mut app, window) = background(vec![Step::Hold(
        vec![KeyCode::KeyW],
        Duration::from_secs(1),
    )]);
    for (ms, focused) in [(0, false), (10, true), (20, false), (30, false)] {
        set_focus(&mut app, window, focused);
        frame_at(&mut app, ms);
        assert_eq!(
            app.world().resource::<RunStatus>().phase(),
            Phase::Running,
            "{ms}"
        );
        assert!(
            app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyW),
            "{ms}"
        );
    }
}

#[test]
fn background_waits_for_native_ownership_and_rechecks_before_the_first_action() {
    let (mut app, window) = background(vec![Step::Press(vec![KeyCode::KeyA])]);
    set_focus(&mut app, window, true);
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(Some(Vec2::new(10.0, 10.0)));
    native_key(&mut app, window, KeyCode::KeyW, true);
    frame_at(&mut app, 0);
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::WaitingForInput
    );
    assert!(!app.world().resource::<Script>().background_owns_input());
    frame_at(&mut app, 10);
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::WaitingForInput
    );
    native_key(&mut app, window, KeyCode::KeyW, false);
    frame_at(&mut app, 20);
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::WaitingForInput
    );
    frame_at(&mut app, 30);
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyA)
    );
    frame_at(&mut app, 40);
    assert!(
        !app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyA)
    );
    assert_eq!(
        app.world()
            .resource::<SeenKeys>()
            .0
            .iter()
            .filter(|e| e.key_code == KeyCode::KeyA && e.state.is_pressed())
            .count(),
        1
    );
}

#[test]
fn background_held_native_key_allows_wait_report_and_target_push_in_order() {
    use crate::online::testing as session;
    use eq_client_core::{ClientCommand, OutboundChat};

    let (mut app, window) = background(vec![
        Step::Wait(Duration::from_millis(2500)),
        Step::Report("deadline".into()),
        Step::Gm("push 25 0".into()),
        Step::Press(vec![KeyCode::KeyA]),
        Step::Report("after press".into()),
    ]);
    let mut online = crate::online::OnlineState::new(true);
    session::admit(&mut online, 7, session::player(2));
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    app.insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(Some(tx)));
    let expect_report = |id| {
        assert!(matches!(rx.try_recv(), Ok(ClientCommand::Motion(Stamped {
            command: MotionCommand::PacketSnapshot { request_id },
            ..
        })) if request_id == id));
    };
    set_focus(&mut app, window, true);
    frame_at(&mut app, 0);
    native_key(&mut app, window, KeyCode::KeyD, true);
    frame_at(&mut app, 2499);
    let run = app.world().resource::<Script>();
    assert!(matches!(run.current, Some((Step::Wait(_), Duration::ZERO))));
    assert!(!run.background_owns_input());
    assert!(
        run.social_dispatch(
            &run.progress.identity,
            app.world().resource::<crate::online::OnlineState>()
        )
        .is_none()
    );
    frame_at(&mut app, 2500);
    let run = app.world().resource::<Script>();
    assert!(run.current.is_none());
    assert!(matches!(
        run.steps.front().map(|next| &next.step),
        Some(Step::Gm(_))
    ));
    expect_report(1);
    frame_at(&mut app, 2501);
    assert_eq!(
        rx.try_recv().unwrap(),
        ClientCommand::SendChat(OutboundChat::Say("#push 25 0".into()))
    );
    for ms in [2502, 10_400] {
        frame_at(&mut app, ms);
        let run = app.world().resource::<Script>();
        assert_eq!(run.progress.phase, Phase::WaitingForInput);
        assert_eq!(run.steps.len(), 2);
        assert!(!run.background_owns_input());
        assert!(
            app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyD)
        );
    }
    native_key(&mut app, window, KeyCode::KeyD, false);
    frame_at(&mut app, 10_401);
    assert_eq!(
        app.world().resource::<Script>().progress.phase,
        Phase::WaitingForInput
    );
    for ms in [10_402, 10_403, 10_404] {
        frame_at(&mut app, ms);
    }
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed
    );
    assert_eq!(
        app.world()
            .resource::<SeenKeys>()
            .0
            .iter()
            .filter(|event| event.key_code == KeyCode::KeyA && event.state.is_pressed())
            .count(),
        1
    );
    expect_report(2);
    assert!(rx.try_recv().is_err());
}

#[test]
fn background_native_activity_allows_new_observations_but_queues_aliases() {
    for action in [
        Step::Slash("/cast 1".into()),
        Step::Gm("goto 0 0 0".into()),
        Step::Social("play 1".into()),
    ] {
        let (mut app, window) = background(vec![Step::WaitSelect, action, Step::ForgetText]);
        native_key(&mut app, window, KeyCode::KeyD, true);
        frame_at(&mut app, 0);
        assert!(matches!(
            app.world().resource::<Script>().current,
            Some((Step::WaitSelect, _))
        ));
        app.world_mut()
            .resource_mut::<crate::online::OnlineState>()
            .selection = Some(crate::character_select::Selection::new(1, Vec::new()));
        frame_at(&mut app, 1);
        let run = app.world().resource::<Script>();
        assert_eq!(run.progress.phase, Phase::WaitingForInput);
        assert_eq!(run.steps.len(), 2);
        assert!(!run.background_owns_input());
    }
}

#[test]
fn background_single_step_executes_a_deferred_language_action_once() {
    let source = "press(\"A\")\nif True:\n    report(\"later\")\n";
    let program = Program::parse(source, std::path::Path::new(".")).unwrap();
    let (mut app, window) = background(Vec::new());
    let mut run = Script::from_program(program);
    assert!(run.language.is_some());
    run.mode = RunMode::OneStep;
    app.insert_resource(run);
    native_key(&mut app, window, KeyCode::KeyD, true);
    frame_at(&mut app, 0);
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::WaitingForInput
    );
    native_key(&mut app, window, KeyCode::KeyD, false);
    frame_at(&mut app, 10);
    frame_at(&mut app, 20);
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyA)
    );
    frame_at(&mut app, 30);
    assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Paused);
    assert_eq!(app.world().resource::<RunStatus>().started_steps, 1);
}

#[test]
fn passive_background_observation_keeps_wait_select_and_reports_running() {
    for (focused, pointer) in [(true, false), (false, true), (true, true)] {
        let (mut app, window) = background(vec![
            Step::WaitSelect,
            Step::Report("observed selection".into()),
            Step::Wait(Duration::from_millis(10)),
        ]);
        set_focus(&mut app, window, focused);
        if pointer {
            app.world_mut()
                .get_mut::<Window>(window)
                .unwrap()
                .set_cursor_position(Some(Vec2::new(10.0, 10.0)));
        }
        for ms in [0, 10] {
            frame_at(&mut app, ms);
            let script = app.world().resource::<Script>();
            assert!(script.background_owns_input());
            assert!(matches!(script.current, Some((Step::WaitSelect, _))));
            assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Running);
        }
        // Only actual selection state satisfies the wait, even while watched.
        app.world_mut()
            .resource_mut::<crate::online::OnlineState>()
            .selection = Some(crate::character_select::Selection::new(1, Vec::new()));
        for ms in [20, 30, 40, 50, 60] {
            frame_at(&mut app, ms);
        }
        assert!(!app.world().contains_resource::<Script>());
        assert_eq!(
            app.world().resource::<RunStatus>().phase(),
            Phase::Completed
        );
        assert_eq!(
            app.world()
                .resource::<SeenKeys>()
                .0
                .iter()
                .filter(|event| event.state.is_pressed())
                .count(),
            0
        );
    }
}

#[test]
fn a_paused_background_run_yields_its_pointer_until_explicitly_resumed() {
    let (mut app, window) = background(vec![
        Step::Wait(Duration::from_millis(10)),
        Step::Press(vec![KeyCode::KeyA]),
    ]);
    frame_at(&mut app, 0);
    app.world_mut()
        .resource_mut::<RunControl>()
        .request(Request::Pause);
    frame_at(&mut app, 10);
    frame_at(&mut app, 20);
    assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Paused);
    assert!(!app.world().resource::<Script>().background_owns_input());
    set_focus(&mut app, window, true);
    frame_at(&mut app, 30);
    assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Paused);
    app.world_mut()
        .resource_mut::<RunControl>()
        .request(Request::Resume);
    frame_at(&mut app, 40);
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyA)
    );
}

#[test]
fn native_same_key_survives_background_cancellation_without_a_synthetic_release() {
    let (mut app, window) = background(vec![Step::Hold(
        vec![KeyCode::KeyW],
        Duration::from_secs(1),
    )]);
    frame_at(&mut app, 0);
    set_focus(&mut app, window, true);
    native_key(&mut app, window, KeyCode::KeyW, true);
    frame_at(&mut app, 10);
    assert!(!app.world().contains_resource::<Script>());
    assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Failed);
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW)
    );
    assert!(
        app.world()
            .resource::<SeenKeys>()
            .0
            .iter()
            .all(|event| event.state.is_pressed())
    );
    native_key(&mut app, window, KeyCode::KeyW, false);
    frame_at(&mut app, 20);
    assert!(
        !app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW)
    );
}

#[test]
fn background_yields_to_wheel_input_and_other_app_windows() {
    use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
    let (mut app, window) = background(vec![Step::Hold(
        vec![KeyCode::KeyW],
        Duration::from_secs(1),
    )]);
    frame_at(&mut app, 0);
    app.world_mut().write_message(MouseWheel {
        unit: MouseScrollUnit::Line,
        x: 0.0,
        y: 1.0,
        window,
        phase: bevy::input::touch::TouchPhase::Moved,
    });
    frame_at(&mut app, 10);
    assert!(!app.world().contains_resource::<Script>());
    assert!(
        !app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW)
    );

    let (mut app, _) = background(vec![Step::Press(vec![KeyCode::KeyA])]);
    let other = app.world_mut().spawn(Window::default()).id();
    native_key(&mut app, other, KeyCode::KeyW, true);
    frame_at(&mut app, 0);
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::WaitingForInput
    );
    assert!(
        !app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyA)
    );
}

#[test]
fn passive_focus_and_pointer_observation_preserve_a_background_mouse_hold() {
    for pointer_return in [false, true] {
        let (mut app, window, give) = pressed_give();
        if pointer_return {
            app.world_mut()
                .get_mut::<Window>(window)
                .unwrap()
                .set_cursor_position(Some(Vec2::new(10.0, 10.0)));
        } else {
            set_focus(&mut app, window, true);
        }
        frame_at(&mut app, 270);
        assert!(app.world().contains_resource::<Script>());
        assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Running);
        assert!(
            app.world()
                .resource::<ButtonInput<MouseButton>>()
                .pressed(MouseButton::Left)
        );
        assert_eq!(interaction(&app, give), Interaction::Pressed);
        assert!(
            !app.world()
                .resource::<crate::clicks::LeftButton>()
                .clicked(give)
        );
    }
}

#[test]
fn a_native_same_button_press_is_preserved_when_the_script_yields() {
    let (mut app, window, give) = pressed_give();
    app.world_mut()
        .write_message(bevy::input::mouse::MouseButtonInput {
            button: MouseButton::Left,
            state: bevy::input::ButtonState::Pressed,
            window,
        });
    frame_at(&mut app, 270);
    assert!(!app.world().contains_resource::<Script>());
    assert!(
        app.world()
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Left)
    );
    assert_eq!(interaction(&app, give), Interaction::None);
    assert!(
        !app.world()
            .resource::<crate::clicks::LeftButton>()
            .clicked(give)
    );
}

#[test]
fn stop_runtime_limit_and_session_loss_cancel_background_mouse_presses() {
    use crate::online::testing as session;
    use eq_client_core::world::Link;
    for cause in ["stop", "runtime", "session"] {
        let (mut app, _, give) = pressed_give();
        let ms = match cause {
            "stop" => {
                app.world_mut()
                    .resource_mut::<RunControl>()
                    .request(Request::Stop);
                270
            }
            "runtime" => {
                u64::try_from(eq_client_script::length::DEFAULT_RUNTIME.as_millis()).unwrap() + 1
            }
            _ => {
                let mut online = app.world_mut().resource_mut::<crate::online::OnlineState>();
                online.enabled = true;
                session::admit(&mut online, 1, session::player(7));
                app.world_mut().resource_mut::<Script>().session = RunSession::Admitted;
                session::link(
                    &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
                    Link::Ended,
                );
                270
            }
        };
        frame_at(&mut app, ms);
        assert!(!app.world().contains_resource::<Script>());
        assert!(
            !app.world()
                .resource::<ButtonInput<MouseButton>>()
                .pressed(MouseButton::Left),
            "{cause}"
        );
        assert!(
            !app.world()
                .resource::<crate::clicks::LeftButton>()
                .clicked(give),
            "{cause}"
        );
        assert_eq!(interaction(&app, give), Interaction::None, "{cause}");
    }
}

#[test]
fn background_clicks_keep_real_geometry_and_coverage_checks() {
    let (mut app, _) = background(vec![Step::Click(ClickTarget::Give)]);
    let (give, _) = give_and_attack(&mut app);
    app.world_mut()
        .spawn((Button, laid_out(Vec2::new(240.0, 360.0), 100.0, 10)));
    for ms in [0, 10, 260, 270] {
        frame_at(&mut app, ms);
    }
    assert_ne!(interaction(&app, give), Interaction::Pressed);
    assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Failed);
    assert!(
        !app.world()
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Left)
    );
}

#[test]
fn viewer_factory_separates_local_and_offline_permissions() {
    for online in [false, true] {
        let run = Script::for_viewer(
            Program::parse("wait(10)", Path::new(".")).unwrap(),
            &crate::ViewerConfig::default(),
            online,
        );
        assert!(!run.local);
        assert_eq!(run.offline, !online);
        assert!(!run.owns_input);
    }
}

/// Runs a frame `ms` into the run.
pub(super) fn frame_at(app: &mut App, ms: u64) {
    let mut time = app.world_mut().resource_mut::<Time<Real>>();
    let startup = time.startup();
    time.update_with_instant(startup + Duration::from_millis(ms));
    app.update();
}

#[test]
fn pausing_and_single_stepping_release_input_between_actions() {
    let mut app = pointing(vec![
        Step::Hold(vec![KeyCode::KeyW], Duration::from_millis(100)),
        Step::Press(vec![KeyCode::KeyA]),
        Step::Wait(Duration::from_millis(10)),
    ]);
    app.init_resource::<RunControl>()
        .init_resource::<RunStatus>()
        .add_systems(Update, observe.after(drive));
    frame_at(&mut app, 0);
    app.world_mut()
        .resource_mut::<RunControl>()
        .request(Request::Pause);
    frame_at(&mut app, 50);
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW)
    );
    assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Pausing);
    frame_at(&mut app, 100);
    assert!(
        !app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW)
    );
    assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Paused);
    assert_eq!(app.world().resource::<RunStatus>().progress(), (1, 3));

    app.world_mut()
        .resource_mut::<RunControl>()
        .request(Request::Step);
    frame_at(&mut app, 5_000);
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyA)
    );
    frame_at(&mut app, 5_010);
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Paused);
    assert_eq!(status.progress(), (2, 3));
    assert_eq!(status.elapsed(), Duration::from_millis(110));
    assert!(
        !app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyA)
    );

    app.world_mut()
        .resource_mut::<RunControl>()
        .request(Request::Stop);
    frame_at(&mut app, 5_020);
    assert!(!app.world().contains_resource::<Script>());
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Stopped);
    assert_eq!(status.progress(), (2, 3));
}

#[test]
fn terminal_disconnect_releases_a_hold_but_zoning_does_not_end_the_run() {
    use crate::online::testing as session;
    use eq_client_core::world::Link;

    let mut app = pointing(vec![
        Step::Hold(vec![KeyCode::KeyW], Duration::from_secs(10)),
        Step::Press(vec![KeyCode::KeyA]),
    ]);
    {
        let mut online = app.world_mut().resource_mut::<crate::online::OnlineState>();
        online.enabled = true;
        session::admit(&mut online, 1, session::player(7));
    }
    frame_at(&mut app, 0);
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW)
    );
    session::link(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        Link::Zoning,
    );
    frame_at(&mut app, 10);
    assert!(app.world().contains_resource::<Script>());
    session::link(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        Link::Ended,
    );
    frame_at(&mut app, 20);
    assert!(!app.world().contains_resource::<Script>());
    let keys = app.world().resource::<ButtonInput<KeyCode>>();
    assert!(!keys.pressed(KeyCode::KeyW));
    assert!(!keys.pressed(KeyCode::KeyA));
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Failed);
    assert_eq!(status.events().back().unwrap().message, "Session ended");
}

/// A run of `source` offline at the player's chosen length.
fn lengthened(source: &str, length: RunLength) -> App {
    let mut app = pointing(Vec::new());
    app.init_resource::<RunControl>()
        .init_resource::<RunStatus>()
        .add_systems(Update, observe.after(drive));
    let program = Program::parse(source, Path::new(".")).unwrap();
    app.insert_resource(
        Script::from_program(program)
            .offline_preview(true)
            .run_length(length),
    );
    app
}

#[test]
fn the_players_length_sets_the_time_cap() {
    let minute = 60_000;
    for (length, stopped_by) in [
        (RunLength::Default, Some(15)),
        (RunLength::Minutes(30), Some(30)),
        (RunLength::Unlimited, None),
    ] {
        let mut app = lengthened("while True:\n    pass\n", length);
        let mut stopped = None;
        for minutes in [0, 14, 16, 29, 31, 24 * 60, 7 * 24 * 60] {
            frame_at(&mut app, minutes * minute);
            if stopped.is_none() && !app.world().contains_resource::<Script>() {
                stopped = Some(minutes);
            }
        }
        match stopped_by {
            Some(cap) => {
                // Stopped by the first frame past its cap.
                let first_past = [0, 14, 16, 29, 31].into_iter().find(|m| *m > cap);
                assert_eq!(stopped, first_past, "{length:?}");
                let status = app.world().resource::<RunStatus>();
                assert_eq!(
                    status.events().back().unwrap().message,
                    "maximum runtime reached",
                    "{length:?}"
                );
            }
            None => assert_eq!(stopped, None, "{length:?}"),
        }
    }
}

#[test]
fn stop_ends_an_unlimited_spin_next_frame_and_releases_held_keys() {
    // A loop with no cap runs one statement a frame, past the default's
    // 5,000, so the client keeps drawing; Stop still lands.
    let mut app = lengthened("while True:\n    pass\n", RunLength::Unlimited);
    for frame in 0..5_200 {
        frame_at(&mut app, frame * 16);
    }
    let statements = app
        .world()
        .resource::<Script>()
        .status()
        .flow()
        .unwrap()
        .statements();
    assert!(statements > 5_000, "{statements}");
    app.world_mut()
        .resource_mut::<RunControl>()
        .request(Request::Stop);
    frame_at(&mut app, 5_200 * 16);
    assert!(!app.world().contains_resource::<Script>());
    // A held key is let go when Stop lands, at any length.
    let mut app = lengthened(
        "hold(\"W\", 10000)\nwhile True:\n    pass\n",
        RunLength::Unlimited,
    );
    frame_at(&mut app, 0);
    frame_at(&mut app, 100);
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW)
    );
    app.world_mut()
        .resource_mut::<RunControl>()
        .request(Request::Stop);
    frame_at(&mut app, 200);
    assert!(!app.world().contains_resource::<Script>());
    assert!(
        !app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW)
    );
}

#[test]
fn a_source_error_retains_its_line_after_the_executor_is_removed() {
    let mut app = pointing(Vec::new());
    let program = Program::parse("# needs a target\n\nface()\n", Path::new(".")).unwrap();
    app.insert_resource(Script::from_program(program).offline_preview(true));
    frame_at(&mut app, 0);
    assert_eq!(
        app.world().resource::<Script>().status().phase(),
        Phase::Failed
    );
    frame_at(&mut app, 10);
    assert!(!app.world().contains_resource::<Script>());
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.line(), Some(3));
    assert_eq!(status.phase(), Phase::Failed);
    assert!(status.events().back().unwrap().message.contains("target"));
}

const GIVE_TARGET: u16 = 42;

fn give_app(
    capacity: usize,
) -> (
    App,
    std::sync::mpsc::Receiver<eq_client_core::ClientCommand>,
) {
    use crate::online::{OnlineState, testing as session};
    use eq_client_core::inventory::{InventorySlot, InventoryUpdate};

    let mut app = pointing(Vec::new());
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    set_focus(&mut app, window, true);
    let program = Program::parse("give()\nreport(\"after give\")\n", Path::new(".")).unwrap();
    let mut online = OnlineState::new(true);
    session::admit(&mut online, 9, session::player(7));
    session::spawns(&mut online, vec![session::pet(GIVE_TARGET, 99)]);
    online.select_target(Some(GIVE_TARGET));
    let mut item = crate::preview::items().into_iter().next().unwrap();
    item.slot = InventorySlot::CURSOR;
    session::inventory(&mut online, InventoryUpdate::Snapshot(vec![item]));
    let (tx, rx) = std::sync::mpsc::sync_channel(capacity);
    app.insert_resource(Script::from_program(program))
        .insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(Some(tx)));
    (app, rx)
}

fn assert_give_stops(app: &mut App, reason: &str) {
    frame_at(app, 0);
    frame_at(app, 10);
    assert!(!app.world().contains_resource::<Script>());
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Failed);
    assert_eq!(status.line(), Some(1));
    assert_eq!(status.progress(), (0, 2));
    assert_eq!(status.events().back().unwrap().message, reason);
}

#[test]
fn scripted_give_stops_before_the_next_line_when_the_offer_is_inapplicable() {
    use crate::{
        online::{OnlineState, testing as session},
        outbox::{Outbox, Refusal},
    };
    use eq_client_core::{WorldEvent, exchange::ExchangeUpdate, inventory::InventoryUpdate};

    type Setup = fn(&mut OnlineState);
    let cases: [(Setup, &str); 5] = [
        (|online| online.select_target(None), "give needs a target"),
        (
            |online| session::inventory(online, InventoryUpdate::Snapshot(Vec::new())),
            "give needs an item or coins on the cursor",
        ),
        (
            |online| online.select_target(Some(7)),
            "give needs an NPC or another player",
        ),
        (
            |online| session::spawns(online, vec![session::pet(GIVE_TARGET, 100)]),
            "give target is no longer available",
        ),
        (
            |online| {
                online.offer_trade(GIVE_TARGET);
                session::news(
                    online,
                    [WorldEvent::Exchange(ExchangeUpdate::Opened {
                        with: u32::from(GIVE_TARGET),
                    })],
                );
                assert!(online.world().exchange().unwrap().open);
            },
            "give cannot start while an exchange is pending or open",
        ),
    ];
    for (setup, reason) in cases {
        let (mut app, rx) = give_app(1);
        setup(&mut app.world_mut().resource_mut::<OnlineState>());
        assert_give_stops(&mut app, reason);
        assert!(rx.try_recv().is_err());
        assert_eq!(
            app.world().resource::<Outbox>().take_refused(),
            Vec::<Refusal>::new()
        );
    }
}

#[test]
fn scripted_give_reports_a_full_or_closed_queue_only_in_the_script_result() {
    use crate::{chat::ChatState, online::OnlineState, outbox::Refusal};
    use bevy::ecs::system::RunSystemOnce;
    use eq_client_core::chat::ChatTab;

    for refusal in [Refusal::Busy, Refusal::Ended] {
        // A rendezvous channel is full until a receiver waits for a send.
        let (mut app, rx) = give_app(0);
        let rx = (refusal == Refusal::Busy).then_some(rx);
        assert_give_stops(&mut app, refusal.text());
        assert!(rx.is_none_or(|rx| rx.try_recv().is_err()));
        app.world_mut()
            .run_system_once(crate::chat::refusals::show)
            .unwrap();
        assert!(
            !app.world()
                .resource::<ChatState>()
                .history
                .lines(ChatTab::All)
                .iter()
                .any(|(_, line)| line.message.text == refusal.text())
        );
        assert!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .exchange()
                .is_none()
        );
    }
}

#[test]
fn scripted_give_queues_one_offer_and_advances_before_the_server_answers() {
    use eq_client_core::{ClientCommand, inventory::InventorySlot};

    let (mut app, rx) = give_app(2);
    frame_at(&mut app, 0);
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Trade(Stamped {
            stamp: Stamp { session_id: 9, .. },
            command: TradeCommand::Offer {
                with_id: GIVE_TARGET,
                ..
            }
        })
    ));
    frame_at(&mut app, 10);
    frame_at(&mut app, 20);
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Completed);
    assert_eq!(status.progress(), (2, 2));
    let world = app.world().resource::<crate::online::OnlineState>().world();
    let exchange = world.exchange().unwrap();
    assert_eq!(exchange.with, GIVE_TARGET);
    assert!(!exchange.open);
    assert!(
        world
            .inventory()
            .items()
            .contains_key(&InventorySlot::CURSOR)
    );
    // The following Report reads a counter boundary; it cannot repeat
    // the offer, send a move or wait for the trade server's answer.
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Motion(Stamped {
            stamp: Stamp { session_id: 9, .. },
            command: MotionCommand::PacketSnapshot { request_id: 1 }
        }))
    ));
    assert!(rx.try_recv().is_err());
}

/// A node laid out square around `middle`, `side` across and `stack`
/// high in the stack.
pub(super) fn laid_out(middle: Vec2, side: f32, stack: u32) -> impl Bundle {
    (
        InheritedVisibility::VISIBLE,
        ComputedNode {
            size: Vec2::splat(side),
            ..default()
        },
        UiGlobalTransform::from_xy(middle.x, middle.y),
        bevy::ui::ComputedStackIndex(stack),
    )
}

/// The give button, at the window's left, and the attack button, between
/// it and the window's middle, where the script pointer starts.
fn give_and_attack(app: &mut App) -> (Entity, Entity) {
    let give = app
        .world_mut()
        .spawn((
            Button,
            super::super::give::GiveButton,
            laid_out(Vec2::new(240.0, 360.0), 40.0, 1),
        ))
        .id();
    let attack = app
        .world_mut()
        .spawn((
            Button,
            super::super::skinned::AttackButton,
            laid_out(Vec2::new(440.0, 360.0), 60.0, 2),
        ))
        .id();
    (give, attack)
}

fn interaction(app: &App, entity: Entity) -> Interaction {
    *app.world().get::<Interaction>(entity).unwrap()
}

#[test]
fn a_map_control_click_presses_the_row_it_names() {
    use crate::map::{Control, MapControl, MarkerAction};
    use crate::online::testing as session;
    let online = || {
        let mut online = crate::online::OnlineState::new(true);
        session::admit(&mut online, 7, session::player(7));
        session::spawns(&mut online, vec![session::pet(42, 7)]);
        online
    };
    let (admission, revision) = {
        let online = online();
        let world = online.world();
        (
            world.session_id().unwrap(),
            world.spawn(42).unwrap().revision,
        )
    };
    let rows = |app: &mut App| {
        let other = app
            .world_mut()
            .spawn((
                Button,
                Control::Remove("a gnoll".into()),
                laid_out(Vec2::new(240.0, 300.0), 40.0, 1),
            ))
            .id();
        let wanted = app
            .world_mut()
            .spawn((
                Button,
                Control::Remove("a rare guard".into()),
                laid_out(Vec2::new(240.0, 360.0), 40.0, 1),
            ))
            .id();
        let marker = app
            .world_mut()
            .spawn((
                Button,
                MarkerAction::Select(42),
                laid_out(Vec2::new(500.0, 200.0), 12.0, 1),
            ))
            .id();
        (other, wanted, marker)
    };
    for (control, pressed) in [
        (MapControl::RemoveWatch("a rare guard"), 1),
        (
            MapControl::Marker {
                admission,
                id: 42,
                revision,
            },
            2,
        ),
    ] {
        let mut app = pointing(vec![
            Step::Click(ClickTarget::MapControl(control)),
            Step::Wait(Duration::from_secs(1)),
        ]);
        app.insert_resource(online());
        let (other, wanted, marker) = rows(&mut app);
        let mut ms = 0;
        while ![other, wanted, marker]
            .iter()
            .any(|entity| interaction(&app, *entity) == Interaction::Pressed)
        {
            assert!(ms < 1000, "{control:?}");
            frame_at(&mut app, ms);
            ms += 16;
        }
        let entities = [other, wanted, marker];
        for (index, entity) in entities.iter().enumerate() {
            assert_eq!(
                interaction(&app, *entity) == Interaction::Pressed,
                index == pressed,
                "{control:?}"
            );
        }
    }
}

#[test]
fn a_map_pack_click_presses_only_the_switch_with_that_exact_id() {
    use crate::map::Control;
    use crate::online::testing as session;

    let mut online = crate::online::OnlineState::new(true);
    session::admit(&mut online, 7, session::player(7));
    let admission = online.world().session_id();
    let mut app = pointing(Vec::new());
    let [watch, other, wanted] = [
        (260.0, Control::Remove("Atlas-HD.4".into())),
        (
            320.0,
            Control::Pack {
                id: "atlas-hd.4".into(),
                admission,
            },
        ),
        (
            380.0,
            Control::Pack {
                id: "Atlas-HD.4".into(),
                admission,
            },
        ),
    ]
    .map(|(y, control)| {
        app.world_mut()
            .spawn((Button, control, laid_out(Vec2::new(240.0, y), 40.0, 1)))
            .id()
    });
    let program = Program::parse(
        "click(\"map_pack\", \"Atlas-HD.4\")\nwait(1000)",
        Path::new("."),
    )
    .unwrap();
    app.insert_resource(online)
        .insert_resource(Script::from_program(program).offline_preview(true));
    let mut pressed = false;
    for ms in (0..1000).step_by(16) {
        frame_at(&mut app, ms);
        assert_ne!(interaction(&app, watch), Interaction::Pressed);
        assert_ne!(interaction(&app, other), Interaction::Pressed);
        if interaction(&app, wanted) == Interaction::Pressed {
            pressed = true;
        } else if pressed {
            return;
        }
    }
    panic!("the named switch never received a press and release");
}

#[test]
fn the_reported_markers_leave_out_a_spawn_the_map_cannot_place() {
    use crate::online::testing as session;
    let mut online = crate::online::OnlineState::new(true);
    session::admit(&mut online, 7, session::player(7));
    let mut lost = session::pet(43, 7);
    lost.position.x = f32::NAN;
    session::spawns(&mut online, vec![session::pet(42, 7), lost]);
    let (count, listed) = report::map_markers(&online, None);
    assert_eq!(count, 1);
    assert_eq!(
        listed.iter().map(|(_, id, _)| *id).collect::<Vec<_>>(),
        [42]
    );
}

#[test]
fn a_map_marker_reported_before_its_spawn_changed_is_refused() {
    use crate::map::{MapControl, MarkerAction};
    use crate::online::testing as session;
    let online = || {
        let mut online = crate::online::OnlineState::new(true);
        session::admit(&mut online, 7, session::player(7));
        session::spawns(&mut online, vec![session::pet(42, 7)]);
        online
    };
    let (admission, revision) = {
        let online = online();
        let world = online.world();
        (
            world.session_id().unwrap(),
            world.spawn(42).unwrap().revision,
        )
    };
    for (marker, reason) in [
        (
            MapControl::Marker {
                admission,
                id: 42,
                revision: revision + 1,
            },
            "that spawn is gone or has changed",
        ),
        (
            MapControl::Marker {
                admission: admission + 1,
                id: 42,
                revision,
            },
            "that marker was reported in another admission",
        ),
    ] {
        let mut app = pointing(vec![Step::Click(ClickTarget::MapControl(marker))]);
        app.insert_resource(online())
            .init_resource::<RunStatus>()
            .add_systems(Update, observe.after(drive));
        let shown = app
            .world_mut()
            .spawn((
                Button,
                MarkerAction::Select(42),
                laid_out(Vec2::new(500.0, 200.0), 12.0, 1),
            ))
            .id();
        for ms in [0, 16, 32, 48] {
            frame_at(&mut app, ms);
        }
        let status = app.world().resource::<RunStatus>();
        assert_eq!(status.phase(), Phase::Failed);
        assert_eq!(
            status.events().back().map(|event| event.message.as_str()),
            Some(reason)
        );
        assert_eq!(interaction(&app, shown), Interaction::None);
    }
}

#[test]
fn a_script_stops_before_pressing_an_unavailable_run_speed_slider() {
    use crate::{
        online::{OnlineState, testing},
        options::OptionsState,
        outbox::{Needs, UNAVAILABLE},
        skinned::{SkinSlider, slide},
    };
    use bevy::ui::RelativeCursorPosition;
    use eq_client_core::{WorldEvent, options::Level};

    let mut online = OnlineState::new(true);
    testing::news(
        &mut online,
        [WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 9,
            zone: "qeytoqrg".into(),
            player: Box::new(testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    testing::connect(&mut online, true);
    let level = Level::RunSpeed;
    let capability = level.needs().unwrap();
    assert_eq!(online.world().session_id(), Some(9));
    assert!(!online.world().can(capability));
    let program = Program::parse(
        "click(\"slider\", \"run_boost\", 100)\nreport(\"after click\")\n",
        Path::new("."),
    )
    .unwrap();
    let mut app = pointing(Vec::new());
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    set_focus(&mut app, window, true);
    app.insert_resource(online)
        .insert_resource(Script::from_program(program))
        .add_systems(Update, slide.after(drive));
    app.world_mut()
        .resource_mut::<OptionsState>()
        .options
        .set_level(level, 120);
    let slider = app
        .world_mut()
        .spawn((
            Button,
            SkinSlider::test_level(level),
            Needs::Capability(capability),
            RelativeCursorPosition::default(),
            laid_out(Vec2::new(240.0, 360.0), 80.0, 1),
        ))
        .id();
    for ms in [0, 10, 260, 270, 280, 290] {
        frame_at(&mut app, ms);
        assert_ne!(interaction(&app, slider), Interaction::Pressed);
    }
    assert!(!app.world().contains_resource::<Script>());
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Failed);
    assert_eq!(status.line(), Some(1));
    assert_eq!(status.progress(), (0, 2));
    assert_eq!(
        status.events().back().unwrap().message,
        format!("that slider is greyed out: {UNAVAILABLE}")
    );
    assert_eq!(
        app.world().resource::<OptionsState>().options.level(level),
        120
    );
}

#[test]
fn scripts_set_each_combat_color_through_the_ordinary_slider_input() {
    use crate::{
        options::OptionsState,
        skinned::{SkinSlider, slide},
    };
    use bevy::ui::RelativeCursorPosition;
    use eq_client_core::options::Level;
    // The ends count too: each must land on the control, not beside it.
    for (level, percent) in [
        Level::CombatTextOutgoingRed,
        Level::CombatTextOutgoingGreen,
        Level::CombatTextOutgoingBlue,
        Level::CombatTextIncomingRed,
        Level::CombatTextIncomingGreen,
        Level::CombatTextIncomingBlue,
    ]
    .into_iter()
    .flat_map(|level| [0, 67, 100].map(|percent| (level, percent)))
    {
        let program = Program::parse(
            &format!("click(\"slider\", \"{}\", {percent})\n", level.key()),
            Path::new("."),
        )
        .unwrap();
        let mut app = pointing(Vec::new());
        let window = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        set_focus(&mut app, window, true);
        let mut online = crate::online::OnlineState::new(true);
        crate::online::testing::admit(&mut online, 9, crate::online::testing::player(7));
        crate::online::testing::connect(&mut online, true);
        app.insert_resource(online)
            .insert_resource(Script::from_program(program))
            .add_systems(Update, slide.after(drive));
        app.world_mut().spawn((
            Button,
            crate::options_windows::color_picker::ScriptChannel,
            SkinSlider::channel(level),
            RelativeCursorPosition::default(),
            laid_out(Vec2::new(240.0, 360.0), 80.0, 1),
        ));
        for ms in (0..=2_000).step_by(10) {
            frame_at(&mut app, ms);
        }
        assert_eq!(
            app.world().resource::<RunStatus>().phase(),
            Phase::Completed
        );
        assert_eq!(
            app.world().resource::<OptionsState>().options.level(level),
            percent
        );
    }
}

/// The interface scale each time a script's one line changed it, from
/// `start`, and whether the run completed.
fn scale_script(line: &str, start: u16) -> (Vec<u16>, Phase) {
    use crate::{
        options::OptionsState,
        skinned::{SkinSlider, slide},
    };
    use bevy::ui::RelativeCursorPosition;
    use eq_client_core::options::Level;

    /// The interface scale each frame the options changed.
    #[derive(Resource, Default)]
    struct Changes(Vec<u16>);
    fn count(state: Res<OptionsState>, mut changes: ResMut<Changes>) {
        if state.is_changed() && !state.is_added() {
            changes.0.push(state.options.level(Level::UiScale));
        }
    }

    let program = Program::parse(&format!("{line}\nreport(\"after\")\n"), Path::new(".")).unwrap();
    let mut app = pointing(Vec::new());
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    set_focus(&mut app, window, true);
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::news(
        &mut online,
        [eq_client_core::WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 9,
            zone: "qeytoqrg".into(),
            player: Box::new(crate::online::testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    crate::online::testing::connect(&mut online, true);
    app.insert_resource(online)
        .insert_resource(Script::from_program(program))
        .init_resource::<Changes>()
        .add_systems(Update, (slide, count).chain().after(drive));
    app.world_mut()
        .resource_mut::<OptionsState>()
        .options
        .set_level(Level::UiScale, start);
    app.world_mut().spawn((
        Button,
        SkinSlider::test_level(Level::UiScale),
        RelativeCursorPosition::default(),
        laid_out(Vec2::new(240.0, 360.0), 80.0, 1),
    ));
    for ms in (0..=2_000).step_by(10) {
        frame_at(&mut app, ms);
    }
    (
        app.world().resource::<Changes>().0.clone(),
        app.world().resource::<RunStatus>().phase(),
    )
}

#[test]
fn a_scripts_click_reaches_both_ends_of_a_slider() {
    use crate::{
        inventory::{
            InventoryState,
            quantity::{self, AmountSlider},
        },
        online::{OnlineState, testing},
        options::OptionsState,
        skinned::{SkinSlider, slide},
    };
    use bevy::ui::RelativeCursorPosition;
    use eq_client_core::{WorldEvent, inventory::InventoryUpdate, options::Level};

    let picked = |app: &App| {
        app.world()
            .resource::<InventoryState>()
            .picked()
            .map_or(0, |(amount, _)| u16::try_from(amount).unwrap())
    };
    for (name, sets, low, high) in [
        ("ui_scale", Some(Level::UiScale), 50, 200),
        ("run_boost", Some(Level::RunSpeed), 100, 140),
        ("quantity", None, 1, 20),
    ] {
        let value = |app: &App| match sets {
            Some(level) => app.world().resource::<OptionsState>().options.level(level),
            None => picked(app),
        };
        for (percent, expected) in [(0, low), (100, high)] {
            let mut online = OnlineState::new(true);
            testing::news(
                &mut online,
                [WorldEvent::Entered {
                    capabilities: Level::RunSpeed.needs().into_iter().collect(),
                    choices: Vec::new(),
                    session_id: 9,
                    zone: "qeytoqrg".into(),
                    player: Box::new(testing::player(7)),
                    far_clip: None,
                    server: eq_client_core::stand_in_server(eq_client_core::GameDialect::default()),
                    zone_id: 0,
                }],
            );
            testing::connect(&mut online, true);
            let mut stack = crate::preview::items().remove(0);
            stack.stack_count = Some(20);
            let slot = stack.slot;
            testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![stack]));
            let (mut app, _) = background(Vec::new());
            let line = format!("click(\"slider\", \"{name}\", {percent})");
            app.insert_resource(Script::from_program(
                Program::parse(&line, Path::new(".")).unwrap(),
            ))
            .add_systems(Update, (slide, quantity::slide).chain());
            let world = app.world_mut();
            world
                .resource_mut::<InventoryState>()
                .select_split(slot, online.world());
            // Neither end is where the slider starts.
            world.resource_mut::<InventoryState>().slide_amount(0.5);
            if let Some(level) = sets {
                world
                    .resource_mut::<OptionsState>()
                    .options
                    .set_level(level, level.at(0.5));
            }
            app.insert_resource(online);
            let mut slider = app.world_mut().spawn((
                Button,
                SkinSlider::test(sets),
                RelativeCursorPosition::default(),
                laid_out(Vec2::new(240.0, 360.0), 80.0, 1),
            ));
            if sets.is_none() {
                slider.insert(AmountSlider);
            }
            assert!(value(&app) != low && value(&app) != high, "{name}");
            for ms in (0..=600).step_by(10) {
                frame_at(&mut app, ms);
            }
            assert_eq!(
                app.world().resource::<RunStatus>().phase(),
                Phase::Completed,
                "{line}"
            );
            assert_eq!(value(&app), expected, "{line}");
        }
    }
}

#[test]
fn a_scripts_click_on_the_interface_scale_sets_it_once() {
    assert_eq!(
        scale_script("click(\"slider\", \"ui_scale\", 67)", 100),
        (vec![150], Phase::Completed)
    );
}

#[test]
fn a_scripts_right_click_on_the_interface_scale_returns_it_to_100() {
    assert_eq!(
        scale_script("right_click(\"slider\", \"ui_scale\", 50)", 50),
        (vec![100], Phase::Completed)
    );
}

#[test]
fn a_scripts_held_click_on_the_interface_scale_sets_it_as_it_lets_go() {
    assert_eq!(
        scale_script("hold_click(800, \"slider\", \"ui_scale\", 0)", 100),
        (vec![50], Phase::Completed)
    );
}

fn script_pointer(app: &App) -> Option<Vec2> {
    app.world().get_resource::<ScriptPointer>().map(|at| at.0)
}

/// The next command, which must be an inventory move.
fn sent_move(
    commands: &std::sync::mpsc::Receiver<eq_client_core::ClientCommand>,
    what: &str,
) -> eq_client_core::inventory::InventoryMove {
    match commands.try_recv().unwrap() {
        eq_client_core::ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Move(sent),
            ..
        }) => sent,
        other => panic!("expected {what}: {other:?}"),
    }
}

#[test]
fn inventory_script_click_queues_from_projection_before_worker_feedback() {
    use crate::online::testing;
    use bevy::ecs::system::RunSystemOnce;
    use eq_client_core::inventory::{InventorySlot, InventoryUpdate};
    let mut online = crate::online::OnlineState::new(true);
    testing::admit(&mut online, 7, testing::player(7));
    testing::inventory(
        &mut online,
        InventoryUpdate::Snapshot(
            crate::preview::items()
                .into_iter()
                .filter(|item| item.slot != InventorySlot::CURSOR)
                .collect(),
        ),
    );
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = pointing(vec![Step::Click(ClickTarget::Slot(24))]);
    app.insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(Some(tx)));
    let first = app
        .world_mut()
        .spawn((
            Button,
            Interaction::Pressed,
            crate::inventory::SlotButton(InventorySlot(251)),
            crate::clicks::OnPress,
        ))
        .id();
    // This setup deliberately picks the whole stack; plain clicks now
    // open the quantity picker before any move can be posted.
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ShiftLeft);
    app.world_mut()
        .run_system_once(crate::inventory::input)
        .unwrap();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(KeyCode::ShiftLeft);
    app.world_mut().despawn(first);
    let first = sent_move(&rx, "first move");
    assert_eq!(
        first.quantity,
        eq_client_core::inventory::MoveQuantity::Whole
    );
    assert!(
        app.world()
            .resource::<crate::online::OnlineState>()
            .world()
            .inventory_moves_pending()
    );
    let target = app
        .world_mut()
        .spawn((
            Button,
            crate::inventory::SlotButton(InventorySlot(24)),
            laid_out(Vec2::new(640.0, 360.0), 40.0, 1),
        ))
        .id();
    let mut pressed = false;
    for ms in (0..=1000).step_by(10) {
        frame_at(&mut app, ms);
        if interaction(&app, target) == Interaction::Pressed {
            pressed = true;
            break;
        }
    }
    assert!(pressed, "the script must not wait for worker feedback");
    app.world_mut()
        .run_system_once(crate::inventory::input)
        .unwrap();
    let second = sent_move(&rx, "second move before any worker reply");
    assert_eq!(
        (second.from, second.to),
        (InventorySlot::CURSOR, InventorySlot(24))
    );
    assert_eq!(second.revision, first.revision + 1);
    assert_eq!(
        second.sequence.unwrap().after,
        Some(first.sequence.unwrap().id)
    );
    let online = app.world().resource::<crate::online::OnlineState>();
    assert!(
        online
            .world()
            .inventory()
            .items()
            .contains_key(&InventorySlot(24))
    );
    assert!(
        !online
            .world()
            .inventory()
            .items()
            .contains_key(&InventorySlot::CURSOR)
    );
    assert!(online.world().inventory().predicted());
    assert!(online.world().inventory_moves_pending());
}

#[test]
fn a_click_glides_the_pointer_hovering_what_it_crosses_then_presses_its_control() {
    let mut app = pointing(vec![Step::Click(ClickTarget::Give)]);
    let (give, attack) = give_and_attack(&mut app);
    let arrow = |app: &mut App| {
        let world = app.world_mut();
        let mut arrows = world.query_filtered::<&Node, With<pointer::PointerArt>>();
        let node = arrows.single(world).unwrap();
        (node.display, node.left, node.top)
    };
    // The step starts; the glide begins on the next frame, from the
    // window's middle.
    frame_at(&mut app, 0);
    frame_at(&mut app, 0);
    assert_eq!(script_pointer(&app), Some(Vec2::new(640.0, 360.0)));
    // Halfway through its time the pointer is halfway there, over the
    // attack button, which it hovers; nothing is pressed yet.
    frame_at(&mut app, 125);
    let halfway = script_pointer(&app).unwrap();
    assert!(
        halfway.distance(Vec2::new(440.0, 360.0)) < 0.01,
        "{halfway}"
    );
    assert_eq!(interaction(&app, attack), Interaction::Hovered);
    assert_eq!(interaction(&app, give), Interaction::None);
    assert!(
        !app.world()
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Left)
    );
    assert_eq!(arrow(&mut app).0, Display::Flex);
    // Once it has left the attack button, that button's hover clears.
    frame_at(&mut app, 200);
    assert!(script_pointer(&app).unwrap().x < 410.0);
    assert_eq!(interaction(&app, attack), Interaction::None);
    // At the end of the glide the pointer rests on the give button's
    // middle and the click presses it.
    frame_at(&mut app, 250);
    assert_eq!(script_pointer(&app), Some(Vec2::new(240.0, 360.0)));
    assert_eq!(interaction(&app, give), Interaction::Pressed);
    assert_eq!(interaction(&app, attack), Interaction::None);
    assert!(
        app.world()
            .get::<super::super::tooltip::ScriptPressed>(give)
            .is_some()
    );
    assert!(
        app.world()
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Left)
    );
    assert_eq!(arrow(&mut app), (Display::Flex, px(240), px(360)));
    // The click is let go, the script ends, and the arrow is hidden and
    // the script pointer forgotten.
    frame_at(&mut app, 266);
    frame_at(&mut app, 282);
    frame_at(&mut app, 298);
    assert!(app.world().get_resource::<Script>().is_none());
    assert_eq!(script_pointer(&app), None);
    assert_eq!(arrow(&mut app).0, Display::None);
}

#[test]
fn a_modified_click_holds_its_keys_from_the_press_until_after_the_release() {
    let mut app = pointing(vec![
        Step::ClickWith {
            keys: vec![KeyCode::AltLeft],
            target: ClickTarget::Give,
            right: true,
        },
        Step::Wait(Duration::from_secs(1)),
    ]);
    let (give, _) = give_and_attack(&mut app);
    let held = |app: &App| {
        (
            app.world()
                .resource::<ButtonInput<MouseButton>>()
                .pressed(MouseButton::Right),
            app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::AltLeft),
        )
    };
    for ms in [0, 0, 125] {
        frame_at(&mut app, ms);
        assert_eq!(held(&app), (false, false), "{ms}");
    }
    // The press: the button and the modifier go down together.
    frame_at(&mut app, 250);
    assert_eq!(interaction(&app, give), Interaction::Hovered);
    assert_eq!(held(&app), (true, true));
    // The release: the button goes up first, as a person lets go,
    // so a control that acts on the release still reads Alt.
    frame_at(&mut app, 266);
    assert_eq!(held(&app), (false, true));
    // The modifier goes up the frame after, and the next step runs.
    frame_at(&mut app, 282);
    assert_eq!(held(&app), (false, false));
    frame_at(&mut app, 298);
    assert!(matches!(
        app.world().resource::<Script>().current,
        Some((Step::Wait(_), _))
    ));
}

#[test]
fn a_run_stopped_during_a_modified_click_lets_its_keys_go() {
    for stop_at in [270, 286] {
        let (mut app, _) = background(vec![
            Step::ClickWith {
                keys: vec![KeyCode::ShiftLeft, KeyCode::ControlLeft],
                target: ClickTarget::Give,
                right: false,
            },
            Step::Wait(Duration::from_secs(1)),
        ]);
        let (give, _) = give_and_attack(&mut app);
        for ms in [0, 10, 260] {
            frame_at(&mut app, ms);
        }
        assert_eq!(interaction(&app, give), Interaction::Pressed);
        if stop_at == 286 {
            // Between the button's release and the modifiers'.
            frame_at(&mut app, 270);
        }
        app.world_mut()
            .resource_mut::<RunControl>()
            .request(Request::Stop);
        frame_at(&mut app, stop_at);
        assert!(!app.world().contains_resource::<Script>(), "{stop_at}");
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(
            !keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ControlLeft]),
            "{stop_at}"
        );
        assert!(
            !app.world()
                .resource::<ButtonInput<MouseButton>>()
                .pressed(MouseButton::Left),
            "{stop_at}"
        );
    }
}

/// What a stand-in scene saw of a script's scene click each frame:
/// where its pointer was, and whether the left button went down or up.
#[derive(Default, Resource)]
struct SceneSeen(Vec<(Vec2, bool, bool)>);

/// Plays the scene's side of a scene click: aims at (100, 100) and
/// takes each press there (checklist 6.587).
fn stand_in_scene(
    mut scene: ResMut<crate::target::ScenePointer>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut seen: ResMut<SceneSeen>,
) {
    let (down, up) = (
        mouse.just_pressed(MouseButton::Left),
        mouse.just_released(MouseButton::Left),
    );
    // A frame's presses are new only that frame, as Bevy's input has it.
    mouse.clear();
    let Some(request) = scene.request.take() else {
        return;
    };
    if let Some(at) = request.at {
        seen.0.push((at, down, up));
        scene.acted |= down;
    }
    scene.aim = Some(Ok(Vec2::new(100.0, 100.0)));
}

/// A pointing app with a spawn 42 (revision as admitted) and door 0 in
/// an admitted world, and the stand-in scene; the admission is returned.
fn scene_app(steps: impl FnOnce(u64, u64) -> Vec<Step>) -> App {
    use crate::online::testing as session;
    let mut online = crate::online::OnlineState::new(true);
    session::admit(&mut online, 7, session::player(7));
    session::spawns(&mut online, vec![session::pet(42, 7)]);
    let admission = online.world().session_id().unwrap();
    let revision = online.world().spawn(42).unwrap().revision;
    let mut app = pointing(steps(admission, revision));
    app.insert_resource(online)
        .init_resource::<crate::target::ScenePointer>()
        .init_resource::<SceneSeen>()
        .add_systems(Update, (lease_scene, stand_in_scene).chain().after(drive));
    app
}

fn stop_reason(app: &App) -> Option<String> {
    app.world()
        .get_resource::<RunStatus>()
        .filter(|status| status.phase() == Phase::Failed)
        .and_then(|status| status.events().back())
        .map(|event| event.message.clone())
}

#[test]
fn a_spawn_click_glides_to_where_the_scene_names_it_presses_and_lets_go() {
    let mut app = scene_app(|admission, revision| {
        vec![
            Step::Click(ClickTarget::Spawn {
                admission,
                id: 42,
                revision,
            }),
            Step::Wait(Duration::from_secs(1)),
        ]
    });
    for ms in (0..=400).step_by(16) {
        frame_at(&mut app, ms);
    }
    let seen = &app.world().resource::<SceneSeen>().0;
    // One press and one release, both where the scene aimed.
    let presses: Vec<_> = seen.iter().filter(|(_, down, _)| *down).collect();
    assert_eq!(presses.len(), 1, "{seen:?}");
    assert_eq!(presses[0].0, Vec2::new(100.0, 100.0));
    assert_eq!(seen.iter().filter(|(_, _, up)| *up).count(), 1, "{seen:?}");
    assert_eq!(script_pointer(&app), Some(Vec2::new(100.0, 100.0)));
    assert!(matches!(
        app.world().resource::<Script>().current,
        Some((Step::Wait(_), _))
    ));
    // Done: the scene reads the real pointer again.
    let scene = app.world().resource::<crate::target::ScenePointer>();
    assert!(scene.request.is_none() && scene.aim.is_none());
}

#[test]
fn a_door_click_presses_twice_on_one_point() {
    let mut app = scene_app(|admission, _| {
        vec![
            Step::Click(ClickTarget::Door { admission, id: 0 }),
            Step::Wait(Duration::from_secs(1)),
        ]
    });
    crate::online::testing::doors(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        &eq_client_core::doors::decode(0x4c24, &{
            let mut bytes = [0u8; 80];
            bytes[..4].copy_from_slice(b"TEST");
            bytes
        })
        .unwrap()
        .unwrap(),
        std::time::Instant::now(),
    );
    for ms in (0..=400).step_by(16) {
        frame_at(&mut app, ms);
    }
    let seen = &app.world().resource::<SceneSeen>().0;
    let presses: Vec<_> = seen.iter().filter(|(_, down, _)| *down).collect();
    assert_eq!(presses.len(), 2, "{seen:?}");
    assert_eq!(presses[0].0, presses[1].0);
    assert_eq!(seen.iter().filter(|(_, _, up)| *up).count(), 2, "{seen:?}");
    assert!(stop_reason(&app).is_none());
}

#[test]
fn a_stale_scene_target_stops_before_the_pointer_moves() {
    for (target, reason) in [
        (
            |admission, revision| ClickTarget::Spawn {
                admission: admission + 1,
                id: 42,
                revision,
            },
            "that scene target was reported in another admission",
        ),
        (
            |admission, revision| ClickTarget::Spawn {
                admission,
                id: 42,
                revision: revision + 1,
            },
            "that spawn is gone or has changed",
        ),
        (
            |admission, _| ClickTarget::Object {
                admission,
                drop_id: 9,
            },
            "that object is not in this zone's list",
        ),
        (
            |admission, _| ClickTarget::Door { admission, id: 3 },
            "that door is not in this zone's list",
        ),
    ] as [(fn(u64, u64) -> ClickTarget, &str); 4]
    {
        let mut app =
            scene_app(|admission, revision| vec![Step::Click(target(admission, revision))]);
        app.init_resource::<RunStatus>()
            .add_systems(Update, observe.after(drive));
        for ms in [0, 16, 32, 48] {
            frame_at(&mut app, ms);
        }
        assert_eq!(stop_reason(&app).as_deref(), Some(reason));
        assert_eq!(app.world().resource::<SceneSeen>().0, []);
        assert!(
            !app.world()
                .resource::<ButtonInput<MouseButton>>()
                .pressed(MouseButton::Left)
        );
    }
}

#[test]
fn a_refused_press_stops_the_run_and_a_stop_hands_the_scene_back() {
    let mut app = scene_app(|admission, revision| {
        vec![Step::Click(ClickTarget::Spawn {
            admission,
            id: 42,
            revision,
        })]
    });
    app.init_resource::<RunStatus>()
        .add_systems(Update, observe.after(drive));
    let mut ms = 0;
    while app
        .world()
        .resource::<SceneSeen>()
        .0
        .iter()
        .all(|(_, down, _)| !down)
    {
        assert!(ms < 1000);
        frame_at(&mut app, ms);
        ms += 16;
    }
    // The scene's pick named something else on the press.
    {
        let mut scene = app
            .world_mut()
            .resource_mut::<crate::target::ScenePointer>();
        scene.acted = false;
        scene.refused = Some("that spawn is covered or off screen from here".into());
    }
    frame_at(&mut app, ms);
    assert_eq!(
        stop_reason(&app).as_deref(),
        Some("that spawn is covered or off screen from here")
    );
    frame_at(&mut app, ms + 16);
    let scene = app.world().resource::<crate::target::ScenePointer>();
    assert!(scene.request.is_none() && scene.refused.is_none() && !scene.acted);
    assert!(
        !app.world()
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Left)
    );
}

#[test]
fn a_spawn_replaced_mid_glide_stops_the_click_and_nothing_is_pressed() {
    let mut app = scene_app(|admission, revision| {
        vec![Step::Click(ClickTarget::Spawn {
            admission,
            id: 42,
            revision,
        })]
    });
    app.init_resource::<RunStatus>()
        .add_systems(Update, observe.after(drive));
    for ms in [0, 16, 32, 48, 64] {
        frame_at(&mut app, ms);
    }
    assert!(app.world().resource::<Script>().scene.is_some());
    // The spawn leaves and its id comes back on another.
    {
        let mut online = app.world_mut().resource_mut::<crate::online::OnlineState>();
        let before = online.world().spawn(42).unwrap().revision;
        crate::online::testing::spawns(&mut online, vec![crate::online::testing::pet(42, 7)]);
        assert_ne!(online.world().spawn(42).unwrap().revision, before);
    }
    for ms in (80..=400).step_by(16) {
        frame_at(&mut app, ms);
    }
    assert_eq!(
        stop_reason(&app).as_deref(),
        Some("that spawn is gone or has changed")
    );
    let seen = &app.world().resource::<SceneSeen>().0;
    assert!(seen.iter().all(|(_, down, _)| !down), "{seen:?}");
}

/// Whether a frame the stand-in scene saw is one of a kind.
type Sight = fn(&(Vec2, bool, bool)) -> bool;

/// The server's word that the object is gone ends a click that has not
/// pressed yet, and is what a click that has pressed asked for.
#[test]
fn an_object_that_leaves_the_ground_ends_only_a_click_that_has_not_pressed() {
    use eq_client_core::ground::{GroundObject, ObjectUpdate};
    let frames = |app: &App, is: Sight| {
        app.world()
            .resource::<SceneSeen>()
            .0
            .iter()
            .filter(|seen| is(seen))
            .count()
    };
    // When it leaves: as the pointer glides, or after the press or release.
    let moments: [(&str, Sight); 3] = [
        ("glide", |_| true),
        ("press", |(_, down, _)| *down),
        ("release", |(_, _, up)| *up),
    ];
    for (moment, seen) in moments {
        let mut app = scene_app(|admission, _| {
            vec![
                Step::Click(ClickTarget::Object {
                    admission,
                    drop_id: 72,
                }),
                Step::Wait(Duration::from_secs(1)),
            ]
        });
        app.init_resource::<RunStatus>()
            .add_systems(Update, observe.after(drive));
        let tell = |app: &mut App, update: ObjectUpdate| {
            let mut online = app.world_mut().resource_mut::<crate::online::OnlineState>();
            crate::online::testing::objects(&mut online, &update);
        };
        tell(
            &mut app,
            ObjectUpdate::Spawn(GroundObject {
                drop_id: 72,
                model: "IT36_ACTORDEF".into(),
                object_type: 13,
                position: default(),
            }),
        );
        let mut ms = 0;
        while frames(&app, seen) == 0 {
            assert!(ms < 1000, "{moment}");
            frame_at(&mut app, ms);
            ms += 16;
        }
        tell(
            &mut app,
            ObjectUpdate::Remove {
                drop_id: 72,
                taken_by: Some(7),
            },
        );
        for _ in 0..4 {
            frame_at(&mut app, ms);
            ms += 16;
        }
        let pressed = moment != "glide";
        assert_eq!(
            stop_reason(&app).as_deref(),
            (!pressed).then_some("that object is not in this zone's list"),
            "{moment}"
        );
        assert_eq!(
            frames(&app, |(_, down, _)| *down),
            usize::from(pressed),
            "{moment}"
        );
        if pressed {
            assert_eq!(frames(&app, |(_, _, up)| *up), 1, "{moment}");
            assert!(matches!(
                app.world().resource::<Script>().current,
                Some((Step::Wait(_), _))
            ));
        }
        assert!(
            !app.world()
                .resource::<ButtonInput<MouseButton>>()
                .pressed(MouseButton::Left)
        );
    }
}

#[test]
fn a_run_stopped_mid_glide_hands_the_scene_its_real_pointer() {
    let mut app = scene_app(|admission, revision| {
        vec![Step::ClickWith {
            keys: vec![KeyCode::ShiftLeft],
            target: ClickTarget::Spawn {
                admission,
                id: 42,
                revision,
            },
            right: true,
        }]
    });
    app.init_resource::<RunControl>();
    for ms in [0, 16, 32, 48, 64] {
        frame_at(&mut app, ms);
    }
    assert!(app.world().resource::<Script>().scene.is_some());
    app.world_mut()
        .resource_mut::<RunControl>()
        .request(Request::Stop);
    frame_at(&mut app, 80);
    frame_at(&mut app, 96);
    assert!(!app.world().contains_resource::<Script>());
    let scene = app.world().resource::<crate::target::ScenePointer>();
    assert!(scene.request.is_none() && scene.aim.is_none());
}

#[test]
fn a_run_stopped_with_the_button_down_lets_go_of_it_and_its_keys() {
    let mut app = scene_app(|admission, revision| {
        vec![Step::ClickWith {
            keys: vec![KeyCode::ShiftLeft],
            target: ClickTarget::Spawn {
                admission,
                id: 42,
                revision,
            },
            right: true,
        }]
    });
    app.init_resource::<RunControl>();
    let mut ms = 0;
    while !app
        .world()
        .resource::<ButtonInput<MouseButton>>()
        .pressed(MouseButton::Right)
    {
        assert!(ms < 1000);
        frame_at(&mut app, ms);
        ms += 16;
    }
    // Pressed: the button and Shift are down.
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::ShiftLeft)
    );
    app.world_mut()
        .resource_mut::<RunControl>()
        .request(Request::Stop);
    frame_at(&mut app, ms);
    frame_at(&mut app, ms + 16);
    assert!(!app.world().contains_resource::<Script>());
    assert!(
        !app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::ShiftLeft)
    );
    assert!(
        !app.world()
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Right)
    );
    let scene = app.world().resource::<crate::target::ScenePointer>();
    assert!(scene.request.is_none() && scene.aim.is_none() && !scene.acted);
}

#[test]
fn a_hover_glides_there_hovering_what_it_crosses_and_rests_on_its_control() {
    let mut app = pointing(vec![
        Step::Hover(ClickTarget::Give),
        Step::Wait(Duration::from_secs(1)),
    ]);
    let (give, attack) = give_and_attack(&mut app);
    frame_at(&mut app, 0);
    frame_at(&mut app, 0);
    frame_at(&mut app, 125);
    assert_eq!(interaction(&app, attack), Interaction::Hovered);
    assert_eq!(interaction(&app, give), Interaction::None);
    frame_at(&mut app, 250);
    assert_eq!(script_pointer(&app), Some(Vec2::new(240.0, 360.0)));
    assert_eq!(interaction(&app, attack), Interaction::None);
    assert_eq!(interaction(&app, give), Interaction::Hovered);
    // The hover stays on it as a hover step's does.
    frame_at(&mut app, 400);
    assert_eq!(app.world().resource::<Script>().hovering, Some(give));
    assert_eq!(interaction(&app, give), Interaction::Hovered);
}

#[test]
fn a_hover_shows_its_tooltip_at_the_scripts_pointer_not_the_players() {
    let mut app = pointing(vec![
        Step::Hover(ClickTarget::Give),
        Step::Wait(Duration::from_secs(2)),
    ]);
    app.add_systems(Startup, crate::tooltip::spawn)
        .add_systems(Update, crate::tooltip::show.after(drive));
    let (give, _) = give_and_attack(&mut app);
    app.world_mut()
        .entity_mut(give)
        .insert(crate::tooltip::Tooltip("Give".into()));
    app.world_mut()
        .query_filtered::<&mut Window, With<PrimaryWindow>>()
        .single_mut(app.world_mut())
        .unwrap()
        .set_cursor_position(Some(Vec2::new(20.0, 30.0)));
    for at in [0, 0, 250, 400, 1000] {
        frame_at(&mut app, at);
    }
    assert_eq!(script_pointer(&app), Some(Vec2::new(240.0, 360.0)));
    let tip = app
        .world_mut()
        .query_filtered::<&Node, With<crate::tooltip::TooltipBox>>()
        .single(app.world())
        .unwrap();
    assert_eq!(tip.display, Display::Flex);
    assert_eq!((tip.left, tip.top), (px(254), px(378)));
}

#[test]
fn a_hover_ends_as_the_window_under_it_closes() {
    let mut app = pointing(vec![
        Step::Hover(ClickTarget::Give),
        Step::Wait(Duration::from_secs(1)),
    ]);
    let (give, _) = give_and_attack(&mut app);
    for at in [0, 0, 250, 400] {
        frame_at(&mut app, at);
    }
    assert_eq!(interaction(&app, give), Interaction::Hovered);
    // The window closes: its node, above the control, leaves the layout.
    let window = app
        .world_mut()
        .spawn(Node {
            display: Display::None,
            ..default()
        })
        .add_child(give)
        .id();
    frame_at(&mut app, 450);
    assert_eq!(interaction(&app, give), Interaction::None);
    // It opens again: the pointer no longer rests there.
    app.world_mut().get_mut::<Node>(window).unwrap().display = Display::Flex;
    frame_at(&mut app, 500);
    assert_eq!(interaction(&app, give), Interaction::None);
}

#[test]
fn a_window_click_prefers_the_menu_entry_over_the_same_action_in_the_hud() {
    for covered in [false, true] {
        let mut app = pointing(vec![Step::Click(ClickTarget::Toggle("spellbook"))]);
        app.insert_resource(crate::windows::menu::Menu::showing(
            crate::windows::WindowId::Spellbook,
        ));
        let spawn = |app: &mut App, at, stack| {
            app.world_mut()
                .spawn((
                    Button,
                    crate::windows::SelectorButton(crate::windows::WindowId::Spellbook),
                    laid_out(at, 40.0, stack),
                ))
                .id()
        };
        let hud = spawn(&mut app, Vec2::new(80.0, 80.0), 1);
        let menu = spawn(&mut app, Vec2::new(400.0, 300.0), 10);
        // The menu's outside-click shield legitimately covers the HUD copy.
        app.world_mut()
            .spawn((Button, laid_out(Vec2::new(250.0, 250.0), 600.0, 5)));
        if covered {
            app.world_mut().spawn((
                Node::default(),
                bevy::ui::FocusPolicy::Block,
                laid_out(Vec2::new(400.0, 300.0), 40.0, 11),
            ));
        }
        for ms in [0, 0, 125, 250] {
            frame_at(&mut app, ms);
        }
        assert_eq!(interaction(&app, hud), Interaction::None);
        assert_eq!(
            interaction(&app, menu),
            if covered {
                Interaction::None
            } else {
                Interaction::Pressed
            }
        );
        if !covered {
            assert_eq!(script_pointer(&app), Some(Vec2::new(400.0, 300.0)));
        }
    }
}

#[test]
fn a_click_lands_on_the_part_of_a_half_covered_control_that_shows() {
    // Another window's strip lies over the button's middle and lower half,
    // as a player's layout can leave it; its top still shows.
    let mut app = pointing(vec![Step::Click(ClickTarget::Give)]);
    let (give, _) = give_and_attack(&mut app);
    app.world_mut().spawn((
        Node::default(),
        bevy::ui::FocusPolicy::Block,
        laid_out(Vec2::new(240.0, 372.0), 30.0, 9),
    ));
    for ms in [0, 0, 125, 250] {
        frame_at(&mut app, ms);
    }
    assert_eq!(script_pointer(&app), Some(Vec2::new(240.0, 350.0)));
    assert_eq!(interaction(&app, give), Interaction::Pressed);
}

#[test]
fn a_click_stops_on_a_covered_target_but_not_under_its_own_tooltip() {
    // The tooltip its glide raises lies over the control and is ignored,
    // even were it to block the pointer.
    let mut app = pointing(vec![Step::Click(ClickTarget::Give)]);
    let (give, _) = give_and_attack(&mut app);
    app.world_mut().spawn((
        Node::default(),
        super::super::tooltip::TooltipBox,
        bevy::ui::FocusPolicy::Block,
        laid_out(Vec2::new(240.0, 360.0), 200.0, 9),
    ));
    for ms in [0, 0, 125, 250] {
        frame_at(&mut app, ms);
    }
    assert_eq!(interaction(&app, give), Interaction::Pressed);
    // A window over the control takes the pointer: the script stops
    // rather than press what it cannot reach.
    let mut app = pointing(vec![
        Step::Click(ClickTarget::Give),
        Step::Wait(Duration::from_secs(1)),
    ]);
    let (give, _) = give_and_attack(&mut app);
    app.world_mut().spawn((
        Node::default(),
        bevy::ui::FocusPolicy::Block,
        laid_out(Vec2::new(250.0, 360.0), 80.0, 5),
    ));
    for ms in [0, 0, 125, 250] {
        frame_at(&mut app, ms);
    }
    assert_eq!(interaction(&app, give), Interaction::None);
    assert!(
        !app.world()
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Left)
    );
    let script = app.world().resource::<Script>();
    assert!(script.current.is_none() && script.steps.is_empty());
}

#[test]
fn a_hover_stops_on_a_covered_target_rather_than_rest_where_it_does_not_point() {
    let mut app = pointing(vec![
        Step::Hover(ClickTarget::Give),
        Step::Wait(Duration::from_secs(1)),
    ]);
    let (give, _) = give_and_attack(&mut app);
    // A window over the control takes the pointer as the glide ends.
    app.world_mut().spawn((
        Node::default(),
        bevy::ui::FocusPolicy::Block,
        laid_out(Vec2::new(250.0, 360.0), 80.0, 5),
    ));
    for ms in [0, 0, 125, 250] {
        frame_at(&mut app, ms);
    }
    assert_eq!(interaction(&app, give), Interaction::None);
    let script = app.world().resource::<Script>();
    assert_eq!(script.hovering, None);
    assert!(script.current.is_none() && script.steps.is_empty());
}

/// Where a row of [`merchant_list`] lies with its list unscrolled.
#[derive(Component)]
struct Unscrolled(Vec2);

/// A merchant's list of `rows` wares, 18 rows of 20 pixels showing, and
/// as much content to scroll as `content` rows fill, in an app driving
/// `steps` that scrolls it as the wheel does and lays out its rows
/// where its scroll puts them.
fn merchant_list(steps: Vec<Step>, rows: u32, content: u32) -> (App, Entity, Vec<Entity>) {
    /// Lays the rows out where the list's scroll puts them, as the UI's
    /// layout does after the lists have taken the wheel.
    fn lay_out(
        lists: Query<&ScrollPosition, With<crate::trade::MerchantRows>>,
        mut rows: Query<(&Unscrolled, &mut UiGlobalTransform)>,
    ) {
        let scrolled = lists.single().map_or(0.0, |position| position.y);
        for (unscrolled, mut transform) in &mut rows {
            *transform = UiGlobalTransform::from_xy(unscrolled.0.x, unscrolled.0.y - scrolled);
        }
    }
    let mut app = pointing(steps);
    world_input_resources(&mut app);
    app.add_message::<bevy::input::mouse::MouseWheel>()
        .add_systems(
            Update,
            (
                world_input,
                crate::windows::pointer::wheel,
                crate::windows::pointer::scroll,
                lay_out,
            )
                .chain()
                .after(drive),
        );
    // The list spans 540 to 740 across and 120 to 480 down.
    #[allow(clippy::cast_precision_loss, reason = "a handful of rows")]
    let list = app
        .world_mut()
        .spawn((
            crate::trade::MerchantRows::new(Vec::new()),
            crate::windows::pointer::TakesWheel,
            ScrollPosition::default(),
            Node {
                overflow: Overflow::scroll_y(),
                ..default()
            },
            InheritedVisibility::VISIBLE,
            ComputedNode {
                size: Vec2::new(200.0, 360.0),
                content_size: Vec2::new(200.0, 20.0 * content as f32),
                inverse_scale_factor: 1.0,
                ..default()
            },
            UiGlobalTransform::from_xy(640.0, 300.0),
            bevy::ui::ComputedStackIndex(1),
        ))
        .id();
    #[allow(clippy::cast_precision_loss, reason = "a handful of rows")]
    let rows = (0..rows)
        .map(|slot| {
            let middle = Vec2::new(640.0, 130.0 + 20.0 * slot as f32);
            app.world_mut()
                .spawn((
                    Button,
                    crate::trade::Action::Choose(slot),
                    Node::default(),
                    Unscrolled(middle),
                    InheritedVisibility::VISIBLE,
                    ComputedNode {
                        size: Vec2::new(200.0, 20.0),
                        ..default()
                    },
                    UiGlobalTransform::from_xy(middle.x, middle.y),
                    bevy::ui::ComputedStackIndex(2),
                    ChildOf(list),
                ))
                .id()
        })
        .collect();
    (app, list, rows)
}

fn scrolled(app: &App, list: Entity) -> f32 {
    app.world().get::<ScrollPosition>(list).unwrap().y
}

fn stopped(app: &App) -> bool {
    let script = app.world().resource::<Script>();
    script.current.is_none() && script.steps.is_empty()
}

#[test]
fn a_move_holds_its_command_and_a_face_turns_until_the_server_has_the_heading() {
    let admitted = |app: &mut App, heading: f32| {
        let mut player = crate::online::testing::player(1);
        player.position.heading = heading;
        let mut online = app.world_mut().resource_mut::<crate::online::OnlineState>();
        crate::online::testing::admit(&mut online, 1, player);
    };
    let mut app = pointing(vec![
        Step::Move(MoveCommand::Forward, Duration::from_millis(500)),
        Step::FaceHeading(128.0),
        Step::Wait(Duration::from_secs(1)),
    ]);
    admitted(&mut app, 120.0);
    frame_at(&mut app, 0);
    // The step holds the command itself and no key, so it moves the same
    // under every key table, the Titanium program's included.
    assert_eq!(app.world().resource::<Script>().acts(), [Act::Forward]);
    assert_eq!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .get_pressed()
            .count(),
        0
    );
    for ms in [600, 610, 620] {
        frame_at(&mut app, ms);
    }
    let script = app.world().resource::<Script>();
    assert_eq!(script.acts(), &[] as &[Act]);
    assert_eq!(script.facing(), Some(128.0));
    assert!(matches!(script.current, Some((Step::FaceHeading(_), _))));
    // Once the server has the heading, the next step runs and the
    // facing is the player's again.
    admitted(&mut app, 127.8);
    frame_at(&mut app, 700);
    frame_at(&mut app, 710);
    let script = app.world().resource::<Script>();
    assert_eq!(script.facing(), None);
    assert!(matches!(script.current, Some((Step::Wait(_), _))));
    // A heading the server never takes stops the script in time.
    let mut app = pointing(vec![Step::FaceHeading(128.0)]);
    admitted(&mut app, 0.0);
    frame_at(&mut app, 0);
    frame_at(&mut app, 4_000);
    assert!(!stopped(&app));
    frame_at(&mut app, 5_100);
    assert!(stopped(&app));
}

#[test]
fn a_click_on_a_row_scrolled_out_of_view_turns_the_wheel_until_it_shows() {
    let (mut app, list, rows) = merchant_list(
        vec![
            Step::Click(ClickTarget::Trade(TradeClick::Choose(28))),
            Step::Wait(Duration::from_secs(1)),
        ],
        30,
        30,
    );
    // The pointer glides first to the list's bottom edge, under the row.
    for ms in [0, 0, 125] {
        frame_at(&mut app, ms);
    }
    assert_eq!(scrolled(&app, list), 0.0);
    frame_at(&mut app, 250);
    assert_eq!(script_pointer(&app), Some(Vec2::new(640.0, 476.0)));
    // Then the wheel turns down a notch a frame until the row shows
    // whole, the list scrolled as far as it goes.
    let mut seen = vec![scrolled(&app, list)];
    let mut ms = 250;
    while interaction(&app, rows[28]) != Interaction::Pressed && ms < 2000 {
        ms += 16;
        frame_at(&mut app, ms);
        seen.push(scrolled(&app, list));
    }
    assert_eq!(
        interaction(&app, rows[28]),
        Interaction::Pressed,
        "{seen:?}"
    );
    let notches: Vec<_> = seen.iter().copied().filter(|y| *y > 0.0).collect();
    assert_eq!(notches.first(), Some(&24.0));
    assert!(notches.windows(2).all(|pair| pair[1] - pair[0] <= 24.0));
    assert_eq!(scrolled(&app, list), 240.0);
    // The row is clicked where it now shows, wholly inside the list.
    assert_eq!(script_pointer(&app), Some(Vec2::new(640.0, 450.0)));
    assert!(
        app.world()
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Left)
    );
    // The row gets its release before the next instruction starts.
    frame_at(&mut app, ms + 16);
    assert!(
        app.world()
            .resource::<ButtonInput<MouseButton>>()
            .just_released(MouseButton::Left)
    );
    let script = app.world().resource::<Script>();
    assert!(script.current.is_none());
    assert!(script.scrolling.is_none());
    frame_at(&mut app, ms + 32);
    let script = app.world().resource::<Script>();
    assert!(matches!(script.current, Some((Step::Wait(_), _))));
    assert!(script.scrolling.is_none());
}

#[test]
fn a_click_on_a_row_in_view_scrolls_nothing() {
    let (mut app, list, rows) = merchant_list(
        vec![Step::Click(ClickTarget::Trade(TradeClick::Choose(3)))],
        30,
        30,
    );
    for ms in [0, 0, 125, 250] {
        frame_at(&mut app, ms);
    }
    assert_eq!(interaction(&app, rows[3]), Interaction::Pressed);
    assert_eq!(script_pointer(&app), Some(Vec2::new(640.0, 190.0)));
    assert_eq!(scrolled(&app, list), 0.0);
}

#[test]
fn a_row_the_list_cannot_scroll_to_stops_the_script() {
    // The list's content ends with what shows: the wheel moves nothing.
    let (mut app, list, rows) = merchant_list(
        vec![
            Step::Click(ClickTarget::Trade(TradeClick::Choose(28))),
            Step::Wait(Duration::from_secs(1)),
        ],
        30,
        18,
    );
    for ms in [0, 0, 125, 250, 266] {
        frame_at(&mut app, ms);
    }
    assert!(stopped(&app));
    assert_eq!(scrolled(&app, list), 0.0);
    assert_eq!(interaction(&app, rows[28]), Interaction::None);
    // It stopped at the list's edge, never gliding to the row.
    assert_eq!(script_pointer(&app), Some(Vec2::new(640.0, 476.0)));
    assert!(app.world().resource::<Script>().scrolling.is_none());
}

#[test]
fn following_queues_only_complete_appended_lines() {
    let path = std::env::temp_dir().join(format!("eq-client-follow-{}.txt", std::process::id()));
    std::fs::write(&path, "wait(10)\n").unwrap();
    let mut script = Script::following(Vec::new(), path.clone(), 8);
    script.poll(Duration::ZERO);
    assert!(script.steps.is_empty());
    std::fs::write(&path, "wait(10)\nreport(\"a\")\nwait(2)").unwrap();
    script.poll(Duration::from_secs(1));
    assert_eq!(
        script.steps.front().map(|queued| &queued.step),
        Some(&Step::Report("a".into()))
    );
    assert_eq!(script.steps.front().unwrap().line, Some(2));
    // An invalid batch is skipped whole; later batches still run.
    std::fs::write(&path, "wait(10)\nreport(\"a\")\nwait(20)\nbogus\n").unwrap();
    script.poll(Duration::from_secs(2));
    assert_eq!(script.steps.len(), 1);
    std::fs::write(&path, "wait(10)\nreport(\"a\")\nwait(20)\nbogus\nquit()\n").unwrap();
    script.poll(Duration::from_secs(3));
    assert_eq!(
        script.steps.back().map(|queued| &queued.step),
        Some(&Step::Quit)
    );
    assert_eq!(script.steps.back().unwrap().line, Some(5));
    let _ = std::fs::remove_file(&path);
}

fn structured_preview(source: &str) -> App {
    let program = Program::parse(source, std::path::Path::new(".")).unwrap();
    let mut app = pointing(Vec::new());
    app.insert_resource(Script::from_program(program).offline_preview(true))
        .init_resource::<RunControl>()
        .init_resource::<RunStatus>()
        .add_systems(Update, observe.after(drive));
    app
}

#[test]
fn structured_runs_dispatch_only_the_taken_branch_and_pace_repeated_actions() {
    let mut app = structured_preview(
        "n: int = 0\nfor _ in range(2):\n    n = n + 1\n    if n == 1:\n        press(\"A\")\n    else:\n        press(\"B\")\n",
    );
    for ms in [0, 10, 20, 30, 40] {
        frame_at(&mut app, ms);
    }
    let status = app.world().resource::<RunStatus>();
    let flow = status.flow().unwrap();
    assert_eq!(flow.loops(), [(2, 1, Some(2))]);
    assert_eq!(flow.branch(), Some((4, true)));
    assert_eq!(flow.variables(), ["n: int = 1"]);
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyA)
    );

    for ms in [50, 60, 70, 80, 139] {
        frame_at(&mut app, ms);
    }
    let keys = app.world().resource::<ButtonInput<KeyCode>>();
    assert!(!keys.pressed(KeyCode::KeyA));
    assert!(!keys.pressed(KeyCode::KeyB));
    frame_at(&mut app, 140);
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyB)
    );
    frame_at(&mut app, 150);
    frame_at(&mut app, 160);
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Completed);
    assert_eq!(status.progress(), (2, 2));
    let flow = status.flow().unwrap();
    assert_eq!(flow.branch(), Some((4, false)));
    assert_eq!(flow.variables(), ["n: int = 2"]);
    assert_eq!(flow.loops(), []);
}

fn debugging(source: &str, dots: &[usize], run_to: Option<usize>) -> App {
    let program = Program::parse(source, std::path::Path::new(".")).unwrap();
    let statements = program.statement_lines();
    for dot in dots {
        assert!(statements.contains(dot), "line {dot} takes no dot");
    }
    let mut app = pointing(Vec::new());
    app.insert_resource(
        Script::from_program(program)
            .offline_preview(true)
            .with_breakpoints(dots.iter().copied().collect(), run_to),
    )
    .init_resource::<RunControl>()
    .init_resource::<RunStatus>()
    .add_systems(Update, observe.after(drive));
    app
}

/// Runs to the end, answering each pause with `answer`, and gives each
/// pause's line and why it paused.
fn pauses(app: &mut App, mut answer: impl FnMut(usize) -> Request) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for ms in 0..2_000 {
        frame_at(app, ms * 10);
        if !app.world().contains_resource::<Script>() {
            assert_eq!(
                app.world().resource::<RunStatus>().phase(),
                Phase::Completed
            );
            return found;
        }
        let status = app.world().resource::<RunStatus>();
        if status.phase() == Phase::Paused {
            let line = status.line().unwrap();
            let why = status.events().back().unwrap().message.clone();
            found.push((line, why));
            let request = answer(found.len());
            app.world_mut()
                .resource_mut::<RunControl>()
                .request(request);
        }
    }
    panic!("the run did not finish: {found:?}");
}

fn lines(found: &[(usize, String)]) -> Vec<usize> {
    found.iter().map(|(line, _)| *line).collect()
}

#[test]
fn breakpoints_pause_before_each_kind_of_statement_every_time_it_is_reached() {
    let source = "n: int = 0\n\
            for i in range(2):\n\
            \x20   if i == 0:\n\
            \x20       n += 1\n\
            \x20   elif n == 9:\n\
            \x20       pass\n\
            \x20   else:\n\
            \x20       n += 2\n\
            while n < 5, limit=10:\n\
            \x20   n += 1\n\
            \x20   if n == 5:\n\
            \x20       break\n\
            \x20   continue\n\
            report(\"done\")\n";
    let mut app = debugging(source, &[1, 2, 3, 5, 7, 9, 12, 13, 14], None);
    let found = pauses(&mut app, |_| Request::Resume);
    // The for header pauses on each pass and on the check that ends it.
    // elif and else pause only when the branches before them were false.
    assert_eq!(lines(&found), [1, 2, 3, 2, 3, 5, 7, 2, 9, 13, 9, 12, 14]);
    assert!(
        found
            .iter()
            .all(|(_, why)| why.starts_with("Paused at breakpoint, line"))
    );
}

#[test]
fn an_else_pauses_once_on_entry_even_when_its_branch_starts_with_a_loop() {
    let source = "if False:\n    pass\nelse:\n    for _ in range(3):\n        wait(1)\n";
    let mut app = debugging(source, &[3], None);
    assert_eq!(lines(&pauses(&mut app, |_| Request::Resume)), [3]);
    // An else that holds only pass takes a dot too.
    let source = "if False:\n    wait(1)\nelse:\n    pass\nwait(1)\n";
    let mut app = debugging(source, &[3], None);
    assert_eq!(lines(&pauses(&mut app, |_| Request::Resume)), [3]);
    // A taken if never enters its else.
    let source = "if True:\n    wait(1)\nelse:\n    pass\n";
    let mut app = debugging(source, &[3], None);
    assert_eq!(
        lines(&pauses(&mut app, |_| Request::Resume)),
        Vec::<usize>::new()
    );
}

#[test]
fn breakpoints_in_an_action_only_script_pause_on_their_lines() {
    let source = "wait(1)\n# a comment\npress(\"A\")\nwait(1)\n";
    let program = Program::parse(source, std::path::Path::new(".")).unwrap();
    assert_eq!(program.statement_lines(), [1, 3, 4].into_iter().collect());
    let mut app = debugging(source, &[3, 4], None);
    assert_eq!(lines(&pauses(&mut app, |_| Request::Resume)), [3, 4]);
    // Step from a breakpoint runs that line and pauses before the next.
    let mut app = debugging(source, &[3], None);
    let found = pauses(&mut app, |count| {
        if count == 1 {
            Request::Step
        } else {
            Request::Resume
        }
    });
    // The pause between actions shows the statement that runs next.
    assert_eq!(lines(&found), [3, 4]);
    assert_eq!(found[1].1, "Paused between actions");
}

#[test]
fn step_out_leaves_the_innermost_block_by_any_way_out() {
    // From an if branch, then from the loop around it.
    let source = "for i in range(3):\n    if i == 0:\n        wait(1)\n        wait(1)\n    wait(1)\nreport(\"after\")\n";
    let mut app = debugging(source, &[3], None);
    let found = pauses(&mut app, |_| Request::StepOut);
    assert_eq!(lines(&found), [3, 5, 6]);
    assert_eq!(found[1].1, "Stepped out of block, line 5");
    // A break leaves both the if and the loop without the if's own end.
    let source =
        "for i in range(3):\n    if i == 1:\n        break\n    wait(1)\nreport(\"after\")\n";
    let mut app = debugging(source, &[3], None);
    assert_eq!(lines(&pauses(&mut app, |_| Request::StepOut)), [3, 5]);
    // A while nested in a for: out of the while only.
    let source =
        "n: int = 0\nfor i in range(2):\n    while n < 2, limit=5:\n        n += 1\n    wait(1)\n";
    let mut app = debugging(source, &[], Some(4));
    assert_eq!(lines(&pauses(&mut app, |_| Request::StepOut)), [4, 5]);
    // A breakpoint met on the way out pauses there and ends the Step out.
    let source = "for i in range(2):\n    wait(1)\n    wait(1)\nwait(1)\n";
    let mut app = debugging(source, &[2], None);
    let found = pauses(&mut app, |count| {
        if count == 1 {
            Request::StepOut
        } else {
            Request::Resume
        }
    });
    assert_eq!(lines(&found), [2, 2]);
    // With no block around it, Step out runs to the end.
    let source = "wait(1)\nwait(1)\nwait(1)\n";
    let mut app = debugging(source, &[1], None);
    assert_eq!(lines(&pauses(&mut app, |_| Request::StepOut)), [1]);
}

const CALLS: &str = "def inner():\n    wait(1)\n    wait(1)\ndef outer():\n    inner()\n    wait(1)\nouter()\nwait(1)\n";

#[test]
fn step_over_into_and_out_follow_calls() {
    // Step over a call runs all of it and pauses after it.
    let mut app = debugging(CALLS, &[7], None);
    let found = pauses(&mut app, |_| Request::Step);
    assert_eq!(lines(&found), [7, 8]);
    assert_eq!(found[1].1, "Stepped over call, line 8");
    // Step into goes through every statement, into each call and back.
    let mut app = debugging(CALLS, &[7], None);
    assert_eq!(
        lines(&pauses(&mut app, |_| Request::StepInto)),
        [7, 5, 2, 3, 6, 8]
    );
    // Step out from inside a call pauses back in its caller, a level at
    // a time, and at the top level runs on to the end.
    let mut app = debugging(CALLS, &[2], None);
    let found = pauses(&mut app, |_| Request::StepOut);
    assert_eq!(lines(&found), [2, 6, 8]);
    assert_eq!(found[1].1, "Stepped out of call, line 6");
    // A breakpoint inside a call stepped over still pauses there.
    let mut app = debugging(CALLS, &[3, 5], None);
    let found = pauses(&mut app, |count| {
        if count == 1 {
            Request::Step
        } else {
            Request::Resume
        }
    });
    assert_eq!(lines(&found), [5, 3]);
}

#[test]
fn a_dot_on_a_def_line_pauses_on_every_call_and_shows_the_call_stack() {
    let source = "def inner():\n    wait(1)\ndef outer():\n    inner()\n    inner()\nouter()\n";
    let mut app = debugging(source, &[1], None);
    let mut stacks = Vec::new();
    for ms in 0..2_000 {
        frame_at(&mut app, ms * 10);
        if !app.world().contains_resource::<Script>() {
            break;
        }
        let status = app.world().resource::<RunStatus>();
        if status.phase() == Phase::Paused {
            stacks.push((status.line(), status.flow().unwrap().calls().to_vec()));
            app.world_mut()
                .resource_mut::<RunControl>()
                .request(Request::Resume);
        }
    }
    let call = |name: &str, line: usize| (name.to_owned(), line);
    assert_eq!(
        stacks,
        [
            (Some(1), vec![call("outer", 4), call("inner", 1)]),
            (Some(1), vec![call("outer", 5), call("inner", 1)]),
        ]
    );
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed
    );
}

#[test]
fn recursive_calls_step_over_and_out_by_depth() {
    let source =
        "def tour(n: int):\n    if n > 0:\n        tour(n - 1)\n    wait(1)\ntour(2)\nwait(1)\n";
    // Over the outermost recursive call: the inner ones run inside it.
    let mut app = debugging(source, &[5], None);
    assert_eq!(lines(&pauses(&mut app, |_| Request::Step)), [5, 6]);
    // Out of the deepest call returns one level, to the wait after the
    // call in the call above.
    let mut app = debugging(source, &[], Some(4));
    let found = pauses(&mut app, |_| Request::StepOut);
    assert_eq!(lines(&found), [4, 4, 4, 6]);
    assert!(
        found[1..3]
            .iter()
            .all(|(_, why)| why.starts_with("Stepped out of call"))
    );
}

#[test]
fn run_to_cursor_pauses_once_and_time_paused_is_not_counted() {
    let source = "for i in range(3):\n    wait(1)\n    wait(1)\n";
    let mut app = debugging(source, &[], Some(3));
    let found = pauses(&mut app, |_| Request::Resume);
    assert_eq!(found, [(3, "Paused at cursor, line 3".to_owned())]);
    // From a pause, Run to cursor resumes to the line asked for.
    let mut app = debugging(source, &[2], None);
    let found = pauses(&mut app, |count| {
        if count == 1 {
            Request::RunTo(3)
        } else {
            Request::Resume
        }
    });
    assert_eq!(lines(&found), [2, 3, 2, 2]);

    let mut app = debugging("wait(1)\nwait(1)\n", &[2], None);
    frame_at(&mut app, 0);
    frame_at(&mut app, 10);
    frame_at(&mut app, 20);
    assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Paused);
    frame_at(&mut app, 600_000);
    app.world_mut()
        .resource_mut::<RunControl>()
        .request(Request::Resume);
    frame_at(&mut app, 600_010);
    frame_at(&mut app, 600_020);
    let status = app.world().resource::<RunStatus>();
    assert!(
        status.elapsed() < Duration::from_secs(1),
        "{:?}",
        status.elapsed()
    );
}

#[test]
fn dots_changed_while_paused_apply_when_the_run_continues() {
    let source = "for i in range(3):\n    wait(1)\n    wait(1)\n";
    let mut app = debugging(source, &[2], None);
    let mut found = Vec::new();
    for ms in 0..2_000 {
        frame_at(&mut app, ms * 10);
        if !app.world().contains_resource::<Script>() {
            break;
        }
        let status = app.world().resource::<RunStatus>();
        if status.phase() == Phase::Paused {
            found.push(status.line().unwrap());
            let mut control = app.world_mut().resource_mut::<RunControl>();
            if found.len() == 1 {
                // The dot moved from line 2 to line 3 in the editor.
                control.set_breakpoints([3].into());
            }
            control.request(Request::Resume);
        }
    }
    assert_eq!(found, [2, 3, 3, 3]);
    assert_eq!(
        app.world().resource::<RunStatus>().breakpoints(),
        &[3].into()
    );
}

#[test]
fn dots_changed_while_paused_show_before_the_run_continues() {
    let source = "wait(1)\nwait(1)\nwait(1)\n";
    let mut app = debugging(source, &[1], None);
    let mut ms = 0;
    while app.world().resource::<RunStatus>().phase() != Phase::Paused {
        frame_at(&mut app, ms);
        ms += 10;
        assert!(ms < 20_000, "never paused");
    }
    app.world_mut()
        .resource_mut::<RunControl>()
        .set_breakpoints([1, 3].into());
    frame_at(&mut app, ms);
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Paused);
    assert_eq!(status.breakpoints(), &[1, 3].into());
}

#[test]
fn run_to_cursor_pauses_on_else_and_def_lines() {
    // An else line is entered by its edge.
    let source = "if False:\n    wait(1)\nelse:\n    wait(1)\nwait(1)\n";
    let mut app = debugging(source, &[], Some(3));
    let found = pauses(&mut app, |_| Request::Resume);
    assert_eq!(found, [(3, "Paused at cursor, line 3".to_owned())]);
    // So is a def line, on its call.
    let source = "def f():\n    wait(1)\nf()\nwait(1)\n";
    let mut app = debugging(source, &[], Some(1));
    let found = pauses(&mut app, |_| Request::Resume);
    assert_eq!(found, [(1, "Paused at cursor, line 1".to_owned())]);
    // From a pause too, and only once.
    let source = "def f():\n    wait(1)\nf()\nf()\n";
    let mut app = debugging(source, &[3], None);
    let found = pauses(&mut app, |count| {
        if count == 1 {
            Request::RunTo(1)
        } else {
            Request::Resume
        }
    });
    assert_eq!(lines(&found), [3, 1]);
}

#[test]
fn run_to_cursor_on_the_paused_line_runs_until_it_comes_round_again() {
    let source = "for i in range(2):\n    wait(1)\nwait(1)\n";
    let mut app = debugging(source, &[2], None);
    let found = pauses(&mut app, |count| {
        if count == 1 {
            Request::RunTo(2)
        } else {
            Request::Resume
        }
    });
    assert_eq!(
        found,
        [
            (2, "Paused at breakpoint, line 2".to_owned()),
            (2, "Paused at cursor, line 2".to_owned()),
        ]
    );
    // The same after a pause between actions, from Step.
    let source = "for i in range(2):\n    wait(1)\n    wait(1)\n";
    let mut app = debugging(source, &[2], None);
    let found = pauses(&mut app, |count| match count {
        1 => Request::Step,
        2 => Request::RunTo(3),
        _ => Request::Resume,
    });
    assert_eq!(
        found,
        [
            (2, "Paused at breakpoint, line 2".to_owned()),
            (3, "Paused between actions".to_owned()),
            (2, "Paused at breakpoint, line 2".to_owned()),
            (3, "Paused at cursor, line 3".to_owned()),
        ]
    );
}

#[test]
fn a_loop_without_actions_can_pause_step_and_stop() {
    let mut app =
        structured_preview("while True, limit=100:\n    for _ in range(100):\n        pass\n");
    frame_at(&mut app, 0);
    app.world_mut()
        .resource_mut::<RunControl>()
        .request(Request::Pause);
    frame_at(&mut app, 1);
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Paused);
    assert_eq!(status.flow().unwrap().statements(), 1);

    app.world_mut()
        .resource_mut::<RunControl>()
        .request(Request::Step);
    frame_at(&mut app, 2);
    frame_at(&mut app, 3);
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Paused);
    assert_eq!(
        status.flow().unwrap().loops(),
        [(1, 1, Some(100)), (2, 1, Some(100))]
    );
    assert_eq!(status.flow().unwrap().statements(), 2);

    app.world_mut()
        .resource_mut::<RunControl>()
        .request(Request::Stop);
    frame_at(&mut app, 4);
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Stopped);
    assert_eq!(status.flow().unwrap().statements(), 2);
    assert!(!app.world().contains_resource::<Script>());
}

#[test]
fn a_condition_with_unknown_state_stops_on_its_line() {
    let mut app = structured_preview(
        "# offline\nif player.mana == 0:\n    report(\"empty\")\nelse:\n    report(\"present\")",
    );
    frame_at(&mut app, 0);
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Failed);
    assert_eq!(status.line(), Some(2));
    assert_eq!(status.progress().0, 0);
    assert!(
        status
            .events()
            .back()
            .unwrap()
            .message
            .contains("condition is unknown")
    );
}

#[test]
fn follow_rejects_a_structured_append_before_any_branch_action_can_escape() {
    let path =
        std::env::temp_dir().join(format!("eq-client-flow-follow-{}.txt", std::process::id()));
    std::fs::write(&path, "wait(10)\nif False:\n").unwrap();
    let mut script = Script::following(Vec::new(), path.clone(), 8);
    script.poll(Duration::ZERO);
    assert_eq!(script.status().phase(), Phase::Failed);
    assert_eq!(script.status().line(), Some(2));
    assert!(script.steps.is_empty());
    std::fs::write(&path, "wait(10)\nif False:\n    quit()\n").unwrap();
    script.poll(Duration::from_secs(1));
    assert!(script.steps.is_empty());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn follow_stops_on_a_bom_prefixed_header_before_the_next_batch() {
    let path = std::env::temp_dir().join(format!(
        "eq-client-bom-flow-follow-{}.txt",
        std::process::id()
    ));
    let prefix = "wait(10)\n";
    let header = "\u{feff}\u{feff}if False:";
    std::fs::write(&path, format!("{prefix}{header}")).unwrap();
    let mut script = Script::following(Vec::new(), path.clone(), prefix.len());
    script.poll(Duration::ZERO);
    assert!(script.steps.is_empty());
    assert!(script.follow.is_some());

    std::fs::write(&path, format!("{prefix}{header}\n")).unwrap();
    script.poll(Duration::from_secs(1));
    assert_eq!(script.status().phase(), Phase::Failed);
    assert_eq!(script.status().line(), Some(2));
    assert!(script.follow.is_none());

    std::fs::write(&path, format!("{prefix}{header}\n    quit()\n")).unwrap();
    script.poll(Duration::from_secs(2));
    assert!(script.steps.is_empty());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn camera_heading_makes_w_walk_along_that_heading() {
    for heading in [0.0_f32, 100.0, 256.0, 400.0] {
        let yaw = super::super::behind(eq_client_core::render_heading(heading));
        let walk = super::super::camera_relative_direction(0.0, 1.0, yaw);
        let expected = eq_client_core::world_heading(walk.x.atan2(walk.z));
        let error = (expected - heading).rem_euclid(512.0);
        assert!(error.min(512.0 - error) < 0.01, "{heading} -> {expected}");
    }
}

#[test]
fn a_run_counts_actions_with_expression_arguments_among_its_action_lines() {
    let program = Program::parse(
        "for i in range(2):\n    click(\"pack\", i + 1)\nwait(1)\n",
        std::path::Path::new("."),
    )
    .unwrap();
    assert_eq!(Script::from_program(program).status().progress(), (0, 2));
}

#[test]
fn wait_text_waits_for_a_line_after_the_run_starts_and_forget_text_drops_it() {
    use eq_client_core::chat::{ChannelName, ChatLine, Message, Source};
    let line = |text: &str| ChatLine {
        channel: ChannelName::Say,
        message_type: None,
        tongue: None,
        sender: None,
        target: None,
        message: Message {
            message: None,
            message_hex: None,
            text: text.into(),
            item_links: Vec::new(),
        },
        source: Source::Server,
    };
    let mut app = structured_preview(
        "before: bool = seen_text(\"worn off\")\nwait_text(\"worn off\", 5000)\nafter: bool = seen_text(\"WORN OFF\")\nforget_text()\ngone: bool = seen_text(\"worn off\")\n",
    );
    // A line from before the run is never news to it.
    app.world_mut()
        .resource_mut::<crate::chat::ChatState>()
        .history
        .push(line("Your Root spell has worn off."));
    for ms in (0..200).step_by(10) {
        frame_at(&mut app, ms);
    }
    let status = app.world().resource::<RunStatus>();
    assert_ne!(status.phase(), Phase::Completed);
    app.world_mut()
        .resource_mut::<crate::chat::ChatState>()
        .history
        .push(line("Your Root spell has worn off."));
    for ms in (200..400).step_by(10) {
        frame_at(&mut app, ms);
    }
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Completed, "{:?}", status.events());
    let flow = status.flow().unwrap();
    assert_eq!(
        flow.variables(),
        [
            "before: bool = false",
            "after: bool = true",
            "gone: bool = false"
        ]
    );
}

#[test]
fn a_window_the_menu_does_not_list_ends_the_script_without_opening_the_menu() {
    // The Alarm window opens itself; the menu has no entry for it. The
    // script stops at once and leaves the menu closed.
    let mut app = pointing(vec![
        Step::Click(ClickTarget::Toggle("alarm")),
        Step::Wait(Duration::from_secs(1)),
    ]);
    for ms in [0, 0, 125, 250] {
        frame_at(&mut app, ms);
    }
    assert!(!app.world().resource::<crate::windows::menu::Menu>().open);
    assert_eq!(
        stop_reason(&app).as_deref(),
        Some("the EQ menu does not list the alarm window")
    );
}

/// A world with this Sacrifice question asked.
fn sacrifice_asked(app: &mut App, sequence: u64) {
    use eq_client_core::confirmations::{ConsentId, ConsentKind, ConsentOffer, sacrifice};
    let body = [581u32, 7, 0]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        [eq_client_core::WorldEvent::SacrificeQuestion(
            ConsentOffer {
                id: ConsentId {
                    session_id: 1,
                    kind: ConsentKind::Sacrifice,
                    sequence,
                },
                offer: sacrifice(&body).unwrap(),
                expires_at: std::time::Instant::now() + Duration::from_secs(3600),
            },
        )],
    );
}

/// An app whose script answers the first Sacrifice question it was asked.
fn answering_sacrifice(
    accept: bool,
) -> (
    App,
    std::sync::mpsc::Receiver<eq_client_core::ClientCommand>,
) {
    let source = format!(
        "answer_sacrifice(1, 1, {})",
        if accept { "True" } else { "False" }
    );
    let steps = eq_client_script::parse::parse(&source, std::path::Path::new(".")).unwrap();
    let (mut app, _) = background(steps);
    let (tx, rx) = std::sync::mpsc::sync_channel(8);
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::enter_with(
        &mut online,
        1,
        crate::online::testing::player(7),
        None,
        vec![eq_client_core::Capability::Sacrifice],
    );
    app.insert_resource(crate::outbox::Outbox::new(Some(tx)))
        .insert_resource(online);
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = InstalledClient::Titanium;
    confirmation(&mut app, accept);
    sacrifice_asked(&mut app, 1);
    (app, rx)
}

#[test]
fn a_script_answers_the_sacrifice_question_it_names_with_the_dialogs_button() {
    use eq_client_core::confirmations::ConsentCommand;
    for accept in [false, true] {
        let (mut app, rx) = answering_sacrifice(accept);
        for ms in (0..=1_000).step_by(10) {
            frame_at(&mut app, ms);
        }
        check_answer_receipt(app.world().resource::<RunStatus>(), accept);
        let sent: Vec<_> = rx.try_iter().collect();
        assert!(
            matches!(
                sent.as_slice(),
                [eq_client_core::ClientCommand::Consent(Stamped {
                    command: ConsentCommand::Sacrifice { offer_id, accept: chosen },
                    ..
                })] if offer_id.sequence == 1 && *chosen == accept
            ),
            "{sent:?}"
        );
        assert!(
            app.world()
                .resource::<crate::online::OnlineState>()
                .world()
                .sacrifice()
                .is_none()
        );
    }
}

/// A question that takes its place, even from the same caster, doesn't get
/// the answer: neither before the script starts nor while its pointer is on
/// the way.
#[test]
fn a_script_never_answers_a_sacrifice_question_it_does_not_name() {
    for replaced_at in [0, 100] {
        let (mut app, rx) = answering_sacrifice(true);
        for ms in (0..=1_000).step_by(10) {
            if ms == replaced_at {
                sacrifice_asked(&mut app, 2);
            }
            frame_at(&mut app, ms);
        }
        assert_eq!(
            stop_reason(&app).as_deref(),
            Some("The Sacrifice question is no longer current")
        );
        assert!(rx.try_recv().is_err());
    }
}

/// `popup` presses the button of the dialog it names.
#[test]
fn a_script_presses_the_button_of_the_server_dialog_it_names() {
    use crate::{dialogs, online::testing};
    use eq_client_core::{
        ClientCommand, WorldEvent,
        confirmations::AnswerCommand,
        popups::{Popup, PopupAction, PopupOffer},
    };
    for (named, sends) in [(9, true), (8, false)] {
        let source = format!("popup(5, {named}, \"no\")");
        let steps = eq_client_script::parse::parse(&source, std::path::Path::new(".")).unwrap();
        let (mut app, _) = background(steps);
        let (tx, rx) = std::sync::mpsc::sync_channel(8);
        let mut online = crate::online::OnlineState::new(true);
        testing::admit(&mut online, 5, testing::player(7));
        testing::news(
            &mut online,
            [WorldEvent::PopupOpened(PopupOffer {
                session_id: 5,
                serial: 9,
                expires_at: None,
                popup: Popup {
                    title: "Question".into(),
                    text: "Yes or no?".into(),
                    buttons: 1,
                    duration: None,
                    popup_id: 10,
                    negative_id: 11,
                    timeout_id: 0,
                },
            })],
        );
        app.insert_resource(crate::outbox::Outbox::new(Some(tx)))
            .insert_resource(online)
            .init_resource::<crate::chat::ChatState>()
            .init_resource::<eq_client_state::asks::Asks>()
            .insert_resource(crate::slash_commands::all())
            .add_systems(Update, dialogs::buttons.after(guard_scope));
        app.world_mut()
            .resource_mut::<crate::windows::Shown>()
            .open(crate::windows::WindowId::ServerDialog);
        for (action, x) in [
            (PopupAction::Positive, 500.0),
            (PopupAction::Negative, 600.0),
        ] {
            let button = dialogs::answers(5, 9, action);
            app.world_mut()
                .spawn((Button, button, laid_out(Vec2::new(x, 360.0), 40.0, 2)));
        }
        for ms in (0..=1_000).step_by(10) {
            frame_at(&mut app, ms);
        }
        let sent: Vec<_> = rx.try_iter().collect();
        if sends {
            assert_eq!(stop_reason(&app), None);
            assert!(
                matches!(
                    sent.as_slice(),
                    [ClientCommand::Answer(Stamped {
                        command: AnswerCommand::Popup {
                            serial: 9,
                            action: PopupAction::Negative
                        },
                        ..
                    })]
                ),
                "{sent:?}"
            );
        } else {
            assert_eq!(sent, []);
            assert_eq!(
                stop_reason(&app).as_deref(),
                Some("that server dialog or its button is not showing")
            );
        }
    }
}

#[test]
fn viewport_slash_changes_the_same_local_state_and_world_aim_stays_inside_it() {
    use bevy::{
        camera::{ComputedCameraValues, RenderTargetInfo},
        ecs::system::RunSystemOnce,
    };
    let (mut app, _) = background(vec![Step::Slash("/viewport 100 120 400 300".into())]);
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 7, crate::online::testing::player(9));
    app.insert_resource(online);
    app.add_systems(Update, crate::view_words::answer);
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    app.insert_resource(crate::outbox::Outbox::new(Some(tx)));
    for ms in [0, 1, 10, 20] {
        frame_at(&mut app, ms);
    }
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed
    );
    let size = app
        .world_mut()
        .query_filtered::<&Window, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap()
        .physical_size();
    assert_eq!(
        app.world_mut()
            .resource_mut::<crate::viewport::State>()
            .command("", size, std::time::Instant::now())
            .as_deref(),
        Some("x=100 y=120 w=400 h=300")
    );
    assert!(rx.try_recv().is_err());
    let main = app
        .world_mut()
        .spawn((
            Camera {
                viewport: Some(bevy::camera::Viewport {
                    physical_position: UVec2::new(100, 120),
                    physical_size: UVec2::new(400, 300),
                    ..default()
                }),
                computed: ComputedCameraValues {
                    target_info: Some(RenderTargetInfo {
                        physical_size: UVec2::new(1280, 720),
                        scale_factor: 1.0,
                    }),
                    ..default()
                },
                ..default()
            },
            crate::OrbitCamera {
                focus: Vec3::ZERO,
                radius: 10.0,
                yaw: 0.0,
                pitch: 0.0,
                pulled: None,
                view: default(),
                look: 0.0,
            },
        ))
        .id();
    assert_eq!(
        app.world_mut()
            .run_system_once(|aim: pointer::Aim| aim.world_at())
            .unwrap(),
        Some(Vec2::new(300.0, 270.0))
    );
    app.world_mut().get_mut::<Camera>(main).unwrap().is_active = false;
    assert_eq!(
        app.world_mut()
            .run_system_once(|aim: pointer::Aim| aim.world_at())
            .unwrap(),
        None
    );
}

#[derive(Clone, Copy, Debug)]
enum LootGemPhase {
    Queued,
    Pending,
    Released,
    Began,
}

fn loot_gem_answer(app: &mut App, event: eq_client_core::CastAnswer) {
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        [eq_client_core::WorldEvent::CastAnswer(Admitted {
            session_id: 5,
            event,
        })],
    );
}

fn loot_gem_settled(app: &mut App, request_id: u64) {
    loot_gem_answer(
        app,
        eq_client_core::CastAnswer::ProducerSettled {
            producer: eq_client_core::CastProducerKey::Gem { request_id },
            outcome: eq_client_core::CastProducerOutcome::StatePublished,
        },
    );
}

fn loot_gem_began(app: &mut App) {
    crate::online::testing::spell(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        eq_client_core::SpellUpdate::Began {
            caster_id: 7,
            spell_id: 14,
            duration_ms: 10000,
        },
    );
}

fn loot_gem_world(enabled: bool) -> crate::online::OnlineState {
    use crate::online::{OnlineState, testing};
    let mut online = OnlineState::new(true);
    testing::generation(&mut online, eq_client_core::GameDialect::Titanium);
    let mut player = testing::player(7);
    player.class = Some(2);
    player.memorized_spells[0] = Some(14);
    player.spell_refresh_ms = Some([0; 8]);
    testing::admit(&mut online, 5, player);
    testing::casting_options(&mut online, enabled);
    testing::inventory(
        &mut online,
        eq_client_core::inventory::InventoryUpdate::Snapshot(Vec::new()),
    );
    let mut corpse = testing::pet(9, 7);
    corpse.kind = eq_client_core::SpawnKind::NpcCorpse;
    corpse.name = "Test corpse".into();
    testing::spawns(&mut online, vec![corpse]);
    online.select_target(Some(9));
    online
}

// The original cast samples remain relative to the real gem submission,
// after the ordinary Loot and Target Self keys establish their owners.
const LOOT_GEM_AT: u64 = 250;

fn scripted_gem_loot_setup(
    enabled: bool,
    auto: bool,
) -> (
    App,
    std::sync::mpsc::Receiver<eq_client_core::ClientCommand>,
) {
    use eq_client_core::{ClientCommand, targets::TargetCommand};
    let target = ClickTarget::Trade(TradeClick::Take(0));
    let (mut app, _) = background(vec![
        Step::Press(vec![KeyCode::KeyL]),
        Step::Wait(Duration::from_millis(100)),
        Step::Press(vec![KeyCode::F1]),
        Step::Wait(Duration::from_millis(100)),
        Step::Press(vec![KeyCode::KeyG]),
        Step::Wait(Duration::from_millis(100)),
        if auto {
            Step::RightClick(target)
        } else {
            Step::Click(target)
        },
        Step::Wait(Duration::from_secs(2)),
    ]);
    let rx = scripted_loot_input(&mut app, loot_gem_world(enabled));
    // Match target selection and the production trade-before-HUD edge;
    // neither the loot window nor the gem hold is injected by the fixture.
    app.init_resource::<crate::entities::NearbyEntities>()
        .add_systems(Update, crate::target::input.before(crate::trade::input))
        .add_systems(
            Update,
            crate::hud::actions.after(crate::trade::no_drop::confirm),
        );
    for (act, key) in [(Act::TargetSelf, KeyCode::F1), (Act::Gem(0), KeyCode::KeyG)] {
        crate::keys::testing::bind(&mut app, act, crate::keys::Chord::key(key));
    }
    frame_at(&mut app, 0);
    let opened = rx.try_recv().unwrap();
    assert!(
        matches!(
            opened,
            ClientCommand::Looting(Stamped {
                stamp: Stamp { session_id: 5, .. },
                command: LootCommand::Open { corpse_id: 9 },
            })
        ),
        "the Loot key must establish the real window: {opened:?}"
    );
    assert!(
        app.world()
            .resource::<crate::online::OnlineState>()
            .world()
            .loot()
            .is_some()
    );
    assert!(rx.try_recv().is_err());
    scripted_loot_listing(&mut app, 0, false);
    frame_at(&mut app, 10);
    assert!(rx.try_recv().is_err());
    frame_at(&mut app, 120);
    let selected = rx.try_recv().unwrap();
    assert!(
        matches!(
            selected,
            ClientCommand::Target(Stamped {
                stamp: Stamp { session_id: 5, .. },
                command: TargetCommand::Select {
                    spawn_id: Some(7),
                    ..
                },
            })
        ),
        "Target Self must restore the gem's real target: {selected:?}"
    );
    assert_eq!(
        app.world()
            .resource::<crate::online::OnlineState>()
            .world()
            .target()
            .selected,
        Some(7)
    );
    assert!(rx.try_recv().is_err());
    frame_at(&mut app, 130);
    assert!(rx.try_recv().is_err());
    (app, rx)
}

fn loot_gem_frame(app: &mut App, ms: u64) {
    frame_at(app, LOOT_GEM_AT + ms);
}

fn gem_take_observation(app: &App, ms: u64, button: MouseButton) -> (String, usize, usize) {
    let world = app.world();
    let script = world.resource::<Script>();
    let mouse = world.resource::<ButtonInput<MouseButton>>();
    let online = world.resource::<crate::online::OnlineState>().world();
    let cell = script.pressed.map(|entity| {
        (
            entity,
            world.get::<crate::trade::Action>(entity),
            world.get::<Interaction>(entity),
            world.get::<crate::tooltip::ScriptPressed>(entity).is_some(),
        )
    });
    let pressed = mouse.just_pressed(button);
    let released = mouse.just_released(button);
    let trace = format!(
        "gem+{ms}: step={:?} owner={} pointer={:?} cell={cell:?} clicked={:?} mouse={}/{pressed}/{released} window={} ability_pending={} cursor={} casting={:?} options={:?} loot={:?}",
        script.current,
        script.background_owns_input(),
        world.get_resource::<ScriptPointer>(),
        script.clicked,
        mouse.pressed(button),
        world
            .resource::<crate::online::OnlineState>()
            .world()
            .loot()
            .is_some(),
        online.ability_reply_pending(),
        online
            .inventory()
            .items()
            .contains_key(&eq_client_core::inventory::InventorySlot::CURSOR),
        online.casting(),
        online.casting_options_result(),
        online
            .loot()
            .map(|loot| (loot.corpse_id, loot.items.contains_key(&0))),
    );
    if pressed {
        assert_eq!(script.clicked, Some(button), "{trace}");
        let shown = if button == MouseButton::Left {
            Interaction::Pressed
        } else {
            Interaction::Hovered
        };
        assert!(
            matches!(
                cell,
                Some((
                    _,
                    Some(crate::trade::Action::Take { place: 0, .. }),
                    Some(interaction),
                    true
                )) if *interaction == shown
            ),
            "a real press must reach the original Take cell: {trace}"
        );
    }
    (trace, usize::from(pressed), usize::from(released))
}

fn scripted_gem_take_phase(enabled: bool, auto: bool, phase: LootGemPhase) {
    use eq_client_core::ClientCommand;
    let (mut app, rx) = scripted_gem_loot_setup(enabled, auto);
    loot_gem_frame(&mut app, 0);
    let gem = rx.try_recv().unwrap();
    let ClientCommand::Casting(Stamped {
        stamp: Stamp { session_id: 5, .. },
        command:
            eq_client_core::CastCommand::Spell {
                request_id,
                gem: 0,
                spell_id: 14,
                target_id: 7,
            },
    }) = gem
    else {
        panic!("the real scripted key must submit first: {gem:?}");
    };
    assert!(rx.try_recv().is_err());
    if !matches!(phase, LootGemPhase::Queued) {
        loot_gem_answer(
            &mut app,
            eq_client_core::CastAnswer::Pending {
                spell_id: Some(14),
                gem: Some(0),
            },
        );
    }
    loot_gem_frame(&mut app, 10);
    if matches!(phase, LootGemPhase::Released | LootGemPhase::Began) {
        loot_gem_answer(
            &mut app,
            eq_client_core::CastAnswer::Pending {
                spell_id: None,
                gem: None,
            },
        );
    }
    loot_gem_frame(&mut app, 20);
    if matches!(phase, LootGemPhase::Began) {
        loot_gem_began(&mut app);
        loot_gem_settled(&mut app, request_id);
    }
    let button = if auto {
        MouseButton::Right
    } else {
        MouseButton::Left
    };
    let mut trace = Vec::new();
    let (mut presses, mut releases) = (0, 0);
    for ms in [30, 120, 250, 400, 550, 700, 850, 1000] {
        loot_gem_frame(&mut app, ms);
        let (row, row_presses, row_releases) = gem_take_observation(&app, ms, button);
        trace.push(row);
        presses += row_presses;
        releases += row_releases;
    }
    let commands: Vec<_> = rx.try_iter().collect();
    let evidence = format!(
        "enabled={enabled} auto={auto} phase={phase:?} commands={commands:?}\n{}",
        trace.join("\n")
    );
    assert_eq!(
        (presses, releases),
        (1, 1),
        "one actual gesture: {evidence}"
    );
    if enabled && matches!(phase, LootGemPhase::Began) {
        assert!(
            matches!(commands.as_slice(), [ClientCommand::Looting(Stamped {
            stamp: Stamp { session_id: 5, .. },
            command: LootCommand::Take { corpse_id: 9, own_id: 7, place: 0, auto: sent },
        })] if *sent == auto),
            "only the fresh post-Began take: {evidence}"
        );
    } else {
        assert!(commands.is_empty(), "{evidence}");
        finish_refused_gem_take(&mut app, &rx, enabled, phase, request_id);
    }
}

fn finish_refused_gem_take(
    app: &mut App,
    rx: &std::sync::mpsc::Receiver<eq_client_core::ClientCommand>,
    enabled: bool,
    phase: LootGemPhase,
    request_id: u64,
) {
    if matches!(phase, LootGemPhase::Queued) {
        loot_gem_answer(
            app,
            eq_client_core::CastAnswer::Pending {
                spell_id: Some(14),
                gem: Some(0),
            },
        );
    }
    loot_gem_frame(app, 1050);
    if matches!(phase, LootGemPhase::Queued | LootGemPhase::Pending) {
        loot_gem_answer(
            app,
            eq_client_core::CastAnswer::Pending {
                spell_id: None,
                gem: None,
            },
        );
    }
    loot_gem_frame(app, 1075);
    loot_gem_began(app);
    if !matches!(phase, LootGemPhase::Began) {
        loot_gem_settled(app, request_id);
    }
    loot_gem_frame(app, 1100);
    assert_eq!(
        app.world()
            .resource::<crate::online::OnlineState>()
            .world()
            .casting()
            .holds_courtesy(),
        !enabled,
        "the real decision must clear the independent submission hold"
    );
    crate::online::testing::spell(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        eq_client_core::SpellUpdate::Interrupted {
            caster_id: 7,
            message_id: 0,
            caster_name: None,
        },
    );
    for ms in [1300, 1600] {
        loot_gem_frame(app, ms);
    }
    assert!(
        !app.world()
            .resource::<crate::online::OnlineState>()
            .world()
            .casting()
            .holds_courtesy()
    );
    assert!(
        rx.try_recv().is_err(),
        "a refused script click cannot replay after the hold clears"
    );
    assert!(
        app.world()
            .resource::<crate::confirm::Asked>()
            .question()
            .is_none()
    );
}

#[test]
fn scripted_trade_take_waits_for_real_gem_decisions_without_replay() {
    let mut failed = Vec::new();
    for enabled in [false, true] {
        for auto in [false, true] {
            for phase in [
                LootGemPhase::Queued,
                LootGemPhase::Pending,
                LootGemPhase::Released,
                LootGemPhase::Began,
            ] {
                // Keep every assertion and panic output, but still measure all
                // sixteen independent fixtures when an earlier variant fails.
                if std::panic::catch_unwind(|| scripted_gem_take_phase(enabled, auto, phase))
                    .is_err()
                {
                    failed.push((enabled, auto, phase));
                }
            }
        }
    }
    assert!(
        failed.is_empty(),
        "failed scripted Take variants: {failed:?}"
    );
}

fn slot_click_app(
    steps: Vec<Step>,
) -> (
    App,
    std::sync::mpsc::Receiver<eq_client_core::ClientCommand>,
) {
    use eq_client_core::inventory::{ClickEffect, ClickKind, InventorySlot, InventoryUpdate};
    let mut online = loot_gem_world(false);
    let mut item = crate::preview::items().remove(0);
    item.slot = InventorySlot(25);
    item.rules.titanium_link_hash = Some(0x1234_abcd);
    item.bag_slots = 0;
    item.book = None;
    item.rules.item_type = 0;
    item.charges = 5;
    item.activation.maximum_charges = 5;
    item.activation.effect = Some(ClickEffect {
        spell_id: 1253,
        kind: ClickKind::Click,
        required_level: 1,
        effect_level: 1,
        cast_time_ms: 4000,
        recast_delay_seconds: 0,
        recast_type: 0,
    });
    crate::online::testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item]));
    let (mut app, _) = background(steps);
    let rx = scripted_loot_input(&mut app, online);
    app.add_systems(
        Update,
        (crate::hud::hotbar::carry::route, crate::inventory::input)
            .chain()
            .before(crate::trade::input),
    );
    crate::keys::testing::bind(&mut app, Act::Loot, crate::keys::Chord::ctrl(KeyCode::KeyY));
    app.world_mut().spawn((
        Button,
        // Both slot layouts route left presses through hotbar pickup. Without
        // Pickable, OnPress mistakes a scripted right press for a pickup.
        crate::inventory::SlotButton(InventorySlot(25)),
        crate::hud::hotbar::Pickable(crate::hud::hotbar::Source::Item(InventorySlot(25))),
        Interaction::None,
        Node::default(),
        laid_out(Vec2::new(640.0, 360.0), 40.0, 12),
    ));
    (app, rx)
}

fn item_then_loot(gap: &str) {
    use eq_client_core::ClientCommand;
    let source = format!("right_click(\"slot\", 25)\n{gap}hold(\"CTRL+Y\", 60)\nwait(2000)");
    let (mut app, rx) = slot_click_app(parse::parse(&source, Path::new("synthetic")).unwrap());
    let mut presses = Vec::new();
    let mut releases = Vec::new();
    let mut chords = Vec::new();
    for ms in (0..=1000).step_by(10) {
        frame_at(&mut app, ms);
        let mouse = app.world().resource::<ButtonInput<MouseButton>>();
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        let ctrl = keys.pressed(KeyCode::ControlLeft);
        if mouse.just_pressed(MouseButton::Right) {
            presses.push(ms);
        }
        if mouse.just_released(MouseButton::Right) {
            releases.push((ms, ctrl));
        }
        if keys.just_pressed(KeyCode::KeyY) && ctrl {
            chords.push(ms);
        }
    }
    let sent: Vec<_> = rx.try_iter().collect();
    let composing = app.world().resource::<crate::keys::Typing>().composing;
    let draft = app.world().resource::<crate::chat::ChatState>().draft();
    let loot = app
        .world()
        .resource::<crate::online::OnlineState>()
        .world()
        .loot()
        .is_some();
    let trace = format!(
        "presses={presses:?} releases={releases:?} chords={chords:?} composing={composing} draft={draft:?} loot={loot} sent={sent:?}"
    );
    assert_eq!(
        (presses.len(), releases.len(), chords.len()),
        (1, 1, 1),
        "{trace}"
    );
    let (release_ms, ctrl) = releases[0];
    assert!(
        presses[0] < release_ms && release_ms < chords[0] && !ctrl,
        "{trace}"
    );
    assert!(!composing && draft.is_empty() && !loot, "{trace}");
    assert!(
        matches!(sent.as_slice(), [ClientCommand::Inventory(Stamped {
        stamp: Stamp { session_id: 5, .. },
        command: InventoryCommand::Use(request),
    })] if request.slot.0 == 25 && request.target_id == 9),
        "{trace}"
    );
    assert!(
        app.world()
            .resource::<crate::online::OnlineState>()
            .world()
            .casting()
            .holds_courtesy()
    );
}

#[test]
fn scripted_slot_release_precedes_the_next_loot_chord() {
    item_then_loot("");
}

#[test]
fn scripted_slot_release_with_an_explicit_wait_still_casts_once() {
    item_then_loot("wait(20)\n");
}

#[test]
fn scripted_slot_release_keeps_an_intentional_control_click_for_chat() {
    let (mut app, rx) = slot_click_app(vec![
        Step::ClickWith {
            keys: vec![KeyCode::ControlLeft],
            target: ClickTarget::Slot(25),
            right: true,
        },
        Step::Wait(Duration::from_secs(2)),
    ]);
    for ms in (0..=1000).step_by(10) {
        frame_at(&mut app, ms);
    }
    assert!(app.world().resource::<crate::keys::Typing>().composing);
    assert_ne!(app.world().resource::<crate::chat::ChatState>().draft(), "");
    assert!(rx.try_recv().is_err());
}

#[test]
fn a_plain_left_release_precedes_the_next_shift_chord() {
    let source = "click(\"give\")\nhold(\"SHIFT+Y\", 60)";
    let mut app = pointing(parse::parse(source, Path::new("synthetic")).unwrap());
    let (give, _) = give_and_attack(&mut app);
    let chord = |app: &App| {
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        (
            keys.pressed(KeyCode::ShiftLeft),
            keys.pressed(KeyCode::KeyY),
        )
    };

    // Glide from the middle of the window to the Give button.
    for ms in [0, 0, 125, 250] {
        frame_at(&mut app, ms);
    }
    assert_eq!(interaction(&app, give), Interaction::Pressed);
    assert!(
        app.world()
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Left)
    );
    assert_eq!(chord(&app), (false, false));

    frame_at(&mut app, 266);
    assert_eq!(interaction(&app, give), Interaction::Hovered);
    assert!(
        app.world()
            .resource::<ButtonInput<MouseButton>>()
            .just_released(MouseButton::Left)
    );
    assert_eq!(chord(&app), (false, false));

    frame_at(&mut app, 282);
    assert_eq!(chord(&app), (true, true));
    frame_at(&mut app, 350);
    assert_eq!(chord(&app), (false, false));
}

fn scripted_map(source: &str) -> App {
    use crate::{
        map,
        windows::{Shown, WindowId},
    };
    use eq_client_assets::maps::{MapLabel, MapLayer, ZoneMap};
    let steps = parse::parse(source, Path::new("synthetic")).unwrap();
    let (mut app, _) = background(steps);
    app.add_message::<bevy::window::WindowEvent>()
        .add_systems(Update, (map::buttons, map::navigate, map::draw).chain());
    let label = |x, layer, text: &str| MapLabel {
        at: [x, 0., 0.],
        layer: MapLayer::Local(layer),
        text: text.into(),
        color: [1, 2, 3],
        size: 1,
    };
    app.insert_resource(map::MapView::with_test_map(ZoneMap {
        labels: vec![
            label(-20., 1, "Bank"),
            label(30., 10, "Layer Ten Mark"),
            label(15., 4, "Duplicate"),
            label(18., 10, "Duplicate"),
            label(-20., 4, "Behind"),
            label(200., 1, "Outside"),
        ],
        ..default()
    }));
    let world = app.world_mut();
    world.resource_mut::<Shown>().open(WindowId::Map);
    world.spawn((
        map::MapCanvas,
        ImageNode::default(),
        laid_out(Vec2::new(380., 300.), 300., 1),
    ));
    for (i, id) in (0_u8..).zip([
        "MVW_ToolbarButton",
        "MVW_Layer1Button",
        "MVW_Layer2ActiveButton",
        "MTW_RemoveLabelButton",
    ]) {
        let window = if id.starts_with("MTW_") {
            WindowId::MapToolbar
        } else {
            WindowId::Map
        };
        world.spawn((
            Button,
            crate::skinned::SkinId {
                window,
                id: id.into(),
            },
            map::button_for_screen(id).unwrap(),
            laid_out(Vec2::new(100., 100. + 50. * f32::from(i)), 30., 2),
        ));
    }
    app
}

fn play_map(app: &mut App) -> Vec<MapButton> {
    let mut presses = Vec::new();
    for ms in (0..=4000).step_by(16) {
        frame_at(app, ms);
        let world = app.world_mut();
        if world
            .resource::<ButtonInput<MouseButton>>()
            .just_pressed(MouseButton::Left)
        {
            let mut buttons = world.query::<(&MapButton, &Interaction)>();
            presses.extend(
                buttons
                    .iter(world)
                    .filter_map(|(b, i)| (*i == Interaction::Pressed).then_some(*b)),
            );
        }
        if !world.contains_resource::<Script>() {
            break;
        }
    }
    presses
}

#[test]
fn map_layers_click_only_for_changes_and_toolbar_uses_its_skin_name() {
    let mut app = scripted_map(
        r#"click("map", "toolbar")
click("map_layer", 1, "hidden")
click("map_layer", 1, "hidden")
click("map_layer", 2, "active")
click("map_layer", 1, "visible")
click("button", "map-toolbar", "MTW_RemoveLabelButton")
"#,
    );
    assert_eq!(
        play_map(&mut app),
        [
            MapButton::Toolbar,
            MapButton::Layer(1),
            MapButton::ActiveLayer(2),
            MapButton::Layer(1),
            MapButton::RemoveLabel
        ]
    );
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed
    );
    assert!(
        app.world()
            .resource::<crate::windows::Shown>()
            .displayed(crate::windows::WindowId::MapToolbar)
    );
    let view = app.world().resource::<crate::map::MapView>();
    assert_eq!(view.checked(MapButton::Layer(1)), Some(true));
    assert_eq!(view.checked(MapButton::ActiveLayer(2)), Some(true));
}

#[test]
fn map_label_click_uses_the_background_pointer_and_preserves_extra_labels() {
    let mut app = scripted_map(
        r#"click("button", "map", "MVW_ToolbarButton")
click("map_label", "Layer", "Ten", "Mark")
click("map", "remove_label")
"#,
    );
    assert_eq!(
        play_map(&mut app),
        [MapButton::Toolbar, MapButton::RemoveLabel]
    );
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed
    );
    let (_, label) = app
        .world()
        .resource::<crate::map::MapView>()
        .selected_label()
        .unwrap();
    assert_eq!(
        (label.layer, label.text.as_str()),
        (
            eq_client_assets::maps::MapLayer::Local(10),
            "Layer Ten Mark"
        )
    );
}

#[test]
fn map_label_click_refuses_hidden_missing_covered_and_closed_toolbar() {
    let open = "click(\"map\", \"toolbar\")";
    let missing = "the map label is missing, hidden or ambiguous";
    for (setup, name, covered, reason) in [
        ("", "Bank", false, "open the map toolbar to select a label"),
        (open, "Gone", false, missing),
        (open, "Duplicate", false, missing),
        (open, "Behind", false, missing),
        (open, "Outside", false, missing),
        (
            "click(\"map\", \"toolbar\")\nclick(\"map_layer\", 1, \"hidden\")",
            "Bank",
            false,
            missing,
        ),
        (open, "Bank", true, "the click target is covered"),
    ] {
        let mut app = scripted_map(&format!("{setup}\nclick(\"map_label\", \"{name}\")\n"));
        if covered {
            app.world_mut()
                .spawn((Button, laid_out(Vec2::new(380., 300.), 300., 3)));
        }
        play_map(&mut app);
        let status = app.world().resource::<RunStatus>();
        assert_eq!(status.phase(), Phase::Failed, "{name}");
        assert_eq!(
            status.events().back().map(|event| event.message.as_str()),
            Some(reason),
            "{name}"
        );
        assert!(!app.world().contains_resource::<Script>());
        assert!(
            app.world()
                .resource::<crate::map::MapView>()
                .selected_label()
                .is_none()
        );
    }
}

#[test]
fn health_clicks_find_the_exact_open_script_control() {
    use bevy::ecs::system::SystemState;
    let mut world = World::new();
    let mut state =
        SystemState::<(Commands, Buttons, Layout, Pointers, pointer::Aim)>::new(&mut world);
    for member in [None, Some(0), Some(4)] {
        for name in [true, false] {
            let target = ClickTarget::Health { member, name };
            let (_, buttons, layout, ..) = state.get_mut(&mut world).unwrap();
            assert_eq!(find(target, &buttons, &layout), None);
            let button = world
                .spawn((
                    Node::default(),
                    Interaction::None,
                    InheritedVisibility::VISIBLE,
                    crate::target::health::Health(member),
                    Named(target),
                ))
                .id();
            let (mut commands, mut buttons, layout, mut pointers, aim) =
                state.get_mut(&mut world).unwrap();
            assert_eq!(find(target, &buttons, &layout), Some(button));
            press(
                &mut commands,
                (button, marked(MouseButton::Left, target)),
                &aim,
                &mut buttons,
                &mut pointers,
            );
            state.apply(&mut world);
            assert_eq!(
                world.get::<Interaction>(button),
                Some(&Interaction::Pressed)
            );
            world.get_mut::<Node>(button).unwrap().display = Display::None;
            let (_, buttons, layout, ..) = state.get_mut(&mut world).unwrap();
            assert_eq!(find(target, &buttons, &layout), None);
        }
    }
}
