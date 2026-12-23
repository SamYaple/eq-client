use super::*;
use crate::actions_window::{Button as ActionsButton, show as show_actions};
use crate::controls_base::Interaction;
use crate::online::testing;

fn spawn(id: u16, name: &str) -> eq_client_core::SpawnState {
    eq_client_core::SpawnState {
        name: name.into(),
        kind: SpawnKind::Npc,
        ..testing::pet(id, 0)
    }
}

fn admitted() -> OnlineState {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 7, testing::player(1));
    online
}

fn floor() -> CollisionWorld {
    CollisionWorld::new(vec![
        [[-16.0, 0.0, -12.0], [16.0, 0.0, 12.0], [16.0, 0.0, -12.0]],
        [[-16.0, 0.0, -12.0], [-16.0, 0.0, 12.0], [16.0, 0.0, 12.0]],
    ])
    .unwrap()
}

#[test]
fn local_find_uses_visible_received_names_and_refuses_ambiguous_display_names() {
    use eq_client_core::vision::Invisibility;

    let mut online = admitted();
    let mut invisible = spawn(7, "Hidden Guard");
    invisible.appearance.titanium_gm = Some(0);
    Invisibility::Titanium(1).apply(&mut invisible);
    testing::spawns(
        &mut online,
        vec![
            spawn(4, "a_bat000"),
            spawn(5, "a_bat001"),
            spawn(6, "Guard_Alrik"),
            invisible,
        ],
    );
    assert_eq!(named(online.world(), "A_BAT000").unwrap().state.spawn_id, 4);
    assert_eq!(
        named(online.world(), "Guard Alrik").unwrap().state.spawn_id,
        6
    );
    assert!(named(online.world(), "a bat").is_err());
    assert!(named(online.world(), "Guard").is_err());
    assert!(named(online.world(), "Example").is_err());
    assert!(named(online.world(), "Unknown").is_err());
    assert!(named(online.world(), "Hidden Guard").is_err());
}

#[test]
fn a_stale_find_cannot_replace_the_current_guide_and_off_clears_it() {
    let mut online = admitted();
    testing::spawns(&mut online, vec![spawn(4, "Guide")]);
    let world = online.world();
    let request = |admission, words: &str| Request {
        admission: Some(admission),
        words: words.into(),
    };
    let mut guide = Guide::default();
    let mut chat = ChatState::default();
    begin(&mut guide, world, &mut chat, &request(14, "Guide"));
    assert!(!guide.active());
    begin(&mut guide, world, &mut chat, &request(7, "Guide"));
    assert!(guide.active());
    guide.points = vec![Vec2::ZERO, Vec2::ONE];
    begin(&mut guide, world, &mut chat, &request(14, "off"));
    assert!(guide.active());
    begin(&mut guide, world, &mut chat, &request(7, "off"));
    assert!(!guide.active());
    assert_eq!(guide.points(), []);
    assert_eq!(guide.revision(), 1);
}

#[test]
fn a_find_guide_plans_supported_ground_without_a_fall_or_partial_route() {
    let floors = floor();
    let start = Vec3::new(-10.0, 0.0, 0.0);
    let goal = Vec3::new(10.0, 0.0, 0.0);
    let request = SearchRequest {
        start,
        goal,
        reach: REACH,
        goal_height: Some(MAX_GROUNDED_STEP),
        height: 6.5,
        doors: Vec::new(),
        pads: std::sync::Arc::default(),
        lifts: std::sync::Arc::default(),
        ledges: eq_client_core::movement::Ledges::default(),
        swims: None,
        ducks: None,
        body: None,
        scope: Scope::Whole,
    };
    let stop = AtomicBool::new(false);
    let path = plan(&GridNavigator, &floors, request.clone(), &stop).unwrap();
    let on_map = |point: Vec3| {
        super::super::map_point(eq_client_core::world_position(point.to_array(), 0.0))
    };
    assert_eq!(path.first(), Some(&on_map(start)));
    assert!(path.last().unwrap().distance(on_map(goal)) <= REACH);
    assert_eq!(
        plan(
            &GridNavigator,
            &floors,
            SearchRequest {
                goal: Vec3::new(10.0, 50.0, 0.0),
                ..request.clone()
            },
            &stop,
        ),
        None
    );
    stop.store(true, Ordering::Relaxed);
    assert_eq!(plan(&GridNavigator, &floors, request, &stop), None);
}

#[test]
fn actions_show_end_find_only_for_the_local_guide() {
    let mut app = App::new();
    app.insert_resource(admitted())
        .init_resource::<Guide>()
        .add_systems(Update, show_actions);
    let find = app
        .world_mut()
        .spawn((ActionsButton::Find, Visibility::Hidden))
        .id();
    let end = app
        .world_mut()
        .spawn((ActionsButton::EndFind, Visibility::Hidden))
        .id();
    let visible =
        |app: &App, entity| app.world().get::<Visibility>(entity) == Some(&Visibility::Inherited);

    app.update();
    assert!(visible(&app, find));
    assert!(!visible(&app, end));

    app.world_mut().resource_mut::<Guide>().target = Some(Target {
        admission: 7,
        zone: "qeytoqrg".into(),
        spawn: 4,
        incarnation: 5,
    });
    app.update();
    assert!(!visible(&app, find));
    assert!(visible(&app, end));

    app.world_mut().resource_mut::<Guide>().clear();
    app.update();
    assert!(visible(&app, find));
    assert!(!visible(&app, end));
}

#[test]
fn typed_find_opens_the_map_and_the_actions_end_button_clears_its_route() {
    let mut online = admitted();
    let mut target = spawn(4, "Guard_Alrik");
    target.race = 1;
    target.size = 6.0;
    target.position = eq_client_core::world_position([10.0, 3.75, 0.0], 0.0);
    testing::spawns(&mut online, vec![target]);
    let mut chat = ChatState::default();
    let mut asks = eq_client_state::asks::Asks::default();
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    let outbox = crate::outbox::Outbox::new(Some(tx));
    crate::chat::commands::testing::typed(
        "/find Guard Alrik",
        (&mut chat, &mut asks),
        &mut online,
        &outbox,
        &eq_client_core::qol::Settings::default(),
    )
    .unwrap();
    let mut app = App::new();
    crate::clicks::testing::install(&mut app);
    app.insert_resource(online)
        .insert_resource(chat)
        .insert_resource(asks)
        .insert_resource(crate::slash_commands::all())
        .insert_resource(outbox)
        .insert_resource(Collision(Some(floor())))
        .init_resource::<ViewerSettings>()
        .init_resource::<Shown>()
        .init_resource::<Guide>()
        .add_systems(
            Update,
            (crate::actions_window::press, update, show_actions).chain(),
        );
    app.world_mut().spawn((
        Player,
        Transform::from_xyz(-10.0, 3.75, 0.0),
        PlayerBody {
            feet_offset: 3.75,
            height: 6.5,
            size: 6.0,
        },
    ));
    let end = app
        .world_mut()
        .spawn((
            ActionsButton::EndFind,
            Visibility::Hidden,
            Interaction::None,
        ))
        .id();
    let lines = |app: &App| -> Vec<String> {
        let chat = &app.world().resource::<ChatState>().history;
        let told = chat.lines(eq_client_core::chat::ChatTab::All);
        told.iter()
            .map(|line| line.1.message.text.clone())
            .collect()
    };
    let mut meshes = App::new();
    crate::zone_navmesh::install(&mut meshes, true);
    let held = meshes
        .world_mut()
        .remove_resource::<crate::zone_navmesh::ZoneNavMesh>();
    let mut mesh = held.unwrap();
    mesh.hold_for_test("qeytoqrg", Vec::new());
    app.insert_resource(mesh);
    for _ in 0..3 {
        app.update();
    }
    let told = lines(&app);
    let waits = |line: &&String| line.contains("still being built");
    assert_eq!(told.iter().filter(waits).count(), 1, "{told:?}");
    app.world_mut()
        .remove_resource::<crate::zone_navmesh::ZoneNavMesh>();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.world().resource::<Guide>().points().len() < 2 {
        assert!(
            std::time::Instant::now() < deadline,
            "local route never became ready"
        );
        app.update();
        std::thread::yield_now();
    }
    assert!(app.world().resource::<Shown>().displayed(WindowId::Map));
    let told = lines(&app);
    let last = told.last().unwrap();
    assert!(last.starts_with("The map shows the route to"), "{last}");
    crate::clicks::testing::click(&mut app, end);
    assert!(!app.world().resource::<Guide>().active());
    assert_eq!(app.world().resource::<Guide>().points(), []);
    assert_eq!(
        rx.try_recv().err(),
        Some(std::sync::mpsc::TryRecvError::Empty)
    );
}
