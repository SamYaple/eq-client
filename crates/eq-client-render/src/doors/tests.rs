//! Door tests that drive the renderer's click and clock systems.
use super::*;
use bevy::prelude::*;
use eq_client_core::doors::DoorCommand;
use eq_client_core::stamp::{Stamp, Stamped};

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "Keep the ordered integration scenario and its assertions together"
)]
fn nearby_doors_reuse_meshes_and_disappear_on_disconnect_or_model_change() {
    let mut state = crate::online::OnlineState::new(true);
    crate::online::testing::admit(
        &mut state,
        11,
        eq_client_core::PlayerState {
            name: "Example".into(),
            titanium_environment: None,
            titanium_profile_type: None,
            titanium_profile_expansions: None,
            titanium_aa_game_master: None,
            base_attributes: None,
            spawn_id: 1,
            race: 1,
            class: None,
            deity: None,
            skills: None,
            practice_points: None,
            languages: None,
            intoxication: None,
            disciplines: None,
            gender: 0,
            level: 1,
            position: default(),
            mana: 0,
            endurance: None,
            spell_refresh_ms: None,
            memorized_spells: [None; 8],
            size: 6.0,
            walk_speed: 0.0,
            run_speed: 0.0,
            hp_percent: None,
            appearance: eq_client_core::outfit::Appearance::default(),
            listing: eq_client_core::listing::Listing::default(),
            name_parts: eq_client_core::names::NameParts::default(),
            posture: None,
        },
    );
    let mut bytes = [0u8; 80];
    bytes[..4].copy_from_slice(b"TEST");
    bytes[52] = 100;
    let update = eq_client_core::doors::decode(0x4c24, &bytes)
        .unwrap()
        .unwrap();
    crate::online::testing::doors(&mut state, &update, std::time::Instant::now());
    let mut models = Models::default();
    models.0.insert(
        "TEST".into(),
        Model {
            primitives: vec![(Handle::default(), Handle::default())],
            collision: vec![
                [[-10.0, 0.5, -10.0], [10.0, 0.5, 10.0], [10.0, 0.5, -10.0]],
                [[-10.0, 0.5, -10.0], [-10.0, 0.5, 10.0], [10.0, 0.5, 10.0]],
            ],
            pick: Vec::new(),
            radius: None,
        },
    );
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    app.init_resource::<Time>();
    app.insert_resource(crate::Collision(Some(
        eq_client_core::movement::CollisionWorld::new([
            [[-20.0, 0.0, -20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
            [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, 20.0]],
        ])
        .unwrap(),
    )));
    let (sender, receiver) = std::sync::mpsc::sync_channel(4);
    app.init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<crate::chat::ChatState>()
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .add_systems(Update, crate::interact::input);
    // The nearest rule answers the key only where the player keeps it;
    // the centre ray's own tests are in the scene's pick.
    let mut options = crate::options::OptionsState::default();
    options
        .options
        .qol
        .set(eq_client_core::qol::Fix::UsePicksNearest, true);
    app.insert_resource(options);
    let window = app
        .world_mut()
        .spawn((
            Window {
                focused: false,
                ..default()
            },
            bevy::window::PrimaryWindow,
        ))
        .id();
    app.insert_resource(state)
        .insert_resource(models)
        .init_resource::<Hinges>()
        .init_resource::<LiftReach>()
        .add_systems(Update, reconcile);
    app.update();
    let mut roots = app.world_mut().query::<(&DoorEntity, &Children)>();
    assert_eq!(roots.iter(app.world()).count(), 1);
    assert_eq!(roots.single(app.world()).unwrap().1.len(), 1);
    // Drawn from its first frame, so a walk knows how far it has swung.
    let (drawn, _) = roots.single(app.world()).unwrap();
    assert_eq!(
        app.world().resource::<Hinges>().0.get(&drawn.id).copied(),
        drawn.hinge_open()
    );
    assert!(drawn.hinge_open().is_some(), "a hinged door");
    let ground = |app: &App| {
        app.world()
            .resource::<crate::Collision>()
            .0
            .as_ref()
            .unwrap()
            .ground(Vec3::ZERO, 0.8, 1.5)
            .unwrap()
    };
    let obstacles = |app: &App| {
        app.world()
            .resource::<crate::Collision>()
            .0
            .as_ref()
            .unwrap()
            .obstacle_count()
    };
    // A hinged door (type 0) is a wall, never a floor (eqgame.exe
    // 0x490370), so its collider is in but nobody stands on it.
    assert_eq!(obstacles(&app), 1);
    assert!(ground(&app).abs() < 0.001);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyU);
    app.update();
    assert!(receiver.try_recv().is_err());
    app.world_mut().get_mut::<Window>(window).unwrap().focused = true;
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    app.update();
    assert!(receiver.try_recv().is_err());
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = false;
    app.update();
    assert!(matches!(
        receiver.try_recv().unwrap(),
        eq_client_core::ClientCommand::Door(Stamped {
            stamp: Stamp { session_id: 11, .. },
            command: DoorCommand::Click { door_id: 0, .. }
        })
    ));
    assert_eq!(
        app.world()
            .resource::<crate::online::OnlineState>()
            .world()
            .doors()
            .entries()[&0]
            .action,
        None
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
    assert_eq!(roots.iter(app.world()).count(), 1);
    // A changed model must not keep the previous door mesh.
    bytes[..4].copy_from_slice(b"NONE");
    crate::online::testing::doors(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        &eq_client_core::doors::decode(0x4c24, &bytes)
            .unwrap()
            .unwrap(),
        std::time::Instant::now(),
    );
    app.update();
    assert_eq!(roots.iter(app.world()).count(), 0);
    assert_eq!(obstacles(&app), 0);
    assert!(ground(&app).abs() < 0.001);
    crate::online::testing::doors(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        &update,
        std::time::Instant::now(),
    );
    app.update();
    assert_eq!(roots.iter(app.world()).count(), 1);
    crate::online::testing::place_axis(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        |position| position.x = 241.0,
    );
    app.update();
    assert_eq!(roots.iter(app.world()).count(), 0);
    crate::online::testing::place_axis(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        |position| position.x = 0.0,
    );
    app.update();
    assert_eq!(roots.iter(app.world()).count(), 1);
    crate::online::testing::connect(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        false,
    );
    app.update();
    assert_eq!(roots.iter(app.world()).count(), 0);
    crate::online::testing::connect(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        true,
    );
    app.update();
    assert_eq!(roots.iter(app.world()).count(), 1);
    crate::online::testing::doors(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        &eq_client_core::doors::DoorUpdate::RemoveAll,
        std::time::Instant::now(),
    );
    app.update();
    assert_eq!(roots.iter(app.world()).count(), 0);
    assert!(
        nearest(
            app.world().resource::<crate::online::OnlineState>(),
            std::time::Instant::now()
        )
        .is_none()
    );
    assert_eq!(obstacles(&app), 0);
    assert!(ground(&app).abs() < 0.001);
}

#[test]
fn an_opened_door_swings_shut_on_the_clients_own_timer() {
    use eq_client_core::doors::DoorUpdate;
    // Type 0 returns 10 s after the action (eqgame.exe 0x48faa5).
    let opened = std::time::Instant::now()
        .checked_sub(std::time::Duration::from_secs(10))
        .expect("the clock has run longer than the delay");
    let mut state = crate::online::OnlineState::new(true);
    let spawn = eq_client_core::doors::decode(0x4c24, &[0u8; 80])
        .unwrap()
        .unwrap();
    crate::online::testing::doors(&mut state, &spawn, opened);
    crate::online::testing::doors(&mut state, &DoorUpdate::Move { id: 0, action: 2 }, opened);
    let mut app = App::new();
    app.insert_resource(state)
        .add_systems(Update, crate::online::tick);
    app.update();
    let door = &app
        .world()
        .resource::<crate::online::OnlineState>()
        .world()
        .doors()
        .entries()[&0];
    assert_eq!(door.active_endpoint(), Some(false));
}
