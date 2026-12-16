use super::*;
use eq_client_core::stamp::Stamp;
use eq_client_core::stamp::Stamped;

fn model_with_radius(radius: Option<f32>) -> Model {
    Model {
        primitives: Vec::new(),
        collision: Vec::new(),
        pick: Vec::new(),
        radius,
    }
}

#[test]
fn a_door_model_measures_its_riders_by_its_authored_radius() {
    let far = [[[0.0, 0.0, 0.0], [30.0, 0.0, 0.0], [0.0, 40.0, 0.0]]];
    // The sprite's own radius wins over the geometry's 40.
    assert_eq!(model_radius(Some(7.5), &far), Some(7.5));
    // Without one, as an EQG model, the farthest solid point.
    assert_eq!(model_radius(None, &far), Some(40.0));
    assert_eq!(model_radius(None, &[]), None);
}

#[test]
fn a_doors_rider_radius_takes_the_programs_scale() {
    let mut door = sliding_door();
    door.open_type = 59;
    let model = model_with_radius(Some(20.0));
    let radius = |door: &Door| rider_radius(Some(&model), door);
    door.size = 150;
    assert!((radius(&door) - 30.0).abs() < 1e-4);
    // A size of 0, 255 or below 0 counts as 100 (0x48f826).
    for size in [0, 255, 0x8000, 0xffff] {
        door.size = size;
        assert_eq!(radius(&door), 20.0, "{size}");
    }
    // Types 50 and 54, and 57 at its base, are built at scale 1.
    door.size = 300;
    for open_type in [50, 54, 57] {
        door.open_type = open_type;
        assert_eq!(radius(&door), 20.0, "{open_type}");
    }
    door.open_type = 53;
    assert!((radius(&door) - 60.0).abs() < 1e-4);
    // With no model drawn, or one without geometry, the program's 100.
    assert_eq!(rider_radius(None, &door), 100.0);
    assert_eq!(rider_radius(Some(&model_with_radius(None)), &door), 100.0);
    assert_eq!(rider_reach(rider_radius(None, &door)), 310.0);
}

/// A world admitted in session 3 with one door of model TEST at size
/// 150, and that model at radius 8.
fn told_world(generation: GameDialect) -> (super::super::online::OnlineState, Models) {
    let mut state = super::super::online::OnlineState::new(true);
    crate::online::testing::generation(&mut state, generation);
    crate::online::testing::enter(&mut state, 3, crate::online::testing::player(1), None);
    let mut bytes = [0u8; 80];
    bytes[..4].copy_from_slice(b"TEST");
    bytes[52] = 150;
    let update = eq_client_core::doors::decode(0x4c24, &bytes)
        .unwrap()
        .unwrap();
    crate::online::testing::doors(&mut state, &update, std::time::Instant::now());
    let mut models = Models::default();
    models.0.insert("TEST".into(), model_with_radius(Some(8.0)));
    (state, models)
}

#[test]
fn a_refusal_that_cannot_clear_is_tried_once_and_a_passing_one_again() {
    use crate::outbox::Refusal;
    let (state, models) = told_world(GameDialect::Titanium);
    let frames = |refusal: Refusal| {
        let mut told = None;
        let mut posts = 0;
        for _ in 0..3 {
            tell_radii(state.world(), &models, &mut told, |_| {
                posts += 1;
                Err(refusal)
            });
        }
        posts
    };
    let unavailable = Refusal::Unavailable(eq_client_core::Capability::Doors);
    assert_eq!(frames(unavailable), 1);
    assert_eq!(frames(Refusal::Ended), 1);
    assert_eq!(frames(Refusal::NotAdmitted), 3);
    assert_eq!(frames(Refusal::Busy), 3);
    // A list told stays told: no post on the frames after it.
    let mut told = None;
    let mut posts = 0;
    for _ in 0..3 {
        tell_radii(state.world(), &models, &mut told, |_| {
            posts += 1;
            Ok(())
        });
    }
    assert_eq!(posts, 1);
    // EQMac's session keeps no lifts, so nothing is told there.
    let (mac, models) = told_world(GameDialect::EqMac);
    let mut told = None;
    tell_radii(mac.world(), &models, &mut told, |_| panic!("told EQMac"));
    assert_eq!(told, None);
}

#[test]
fn the_session_hears_the_rider_radius_its_lifts_measure_by() {
    let mut state = super::super::online::OnlineState::new(true);
    crate::online::testing::enter(&mut state, 3, crate::online::testing::player(1), None);
    let mut bytes = [0u8; 80];
    bytes[..4].copy_from_slice(b"TEST");
    bytes[52] = 150;
    let update = eq_client_core::doors::decode(0x4c24, &bytes)
        .unwrap()
        .unwrap();
    crate::online::testing::doors(&mut state, &update, std::time::Instant::now());
    let mut models = Models::default();
    models.0.insert("TEST".into(), model_with_radius(Some(8.0)));
    let (sender, receiver) = std::sync::mpsc::sync_channel(4);
    let mut app = App::new();
    app.insert_resource(state)
        .insert_resource(models)
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .add_systems(Update, report_radii);
    app.update();
    // A stamp's time is the moment of the report, so the admission and
    // the radii are compared.
    let heard = |receiver: &std::sync::mpsc::Receiver<ClientCommand>| {
        let ClientCommand::Door(Stamped { stamp, command }) = receiver.try_recv().unwrap() else {
            panic!("expected the door radii");
        };
        (stamp.session_id, command)
    };
    let expected = |radius| {
        let radii = vec![DoorRadius {
            door_id: 0,
            model: "TEST".into(),
            radius,
        }];
        (3, DoorCommand::Radii { radii })
    };
    assert_eq!(heard(&receiver), expected(12.0));
    // Once for a list that doesn't change.
    app.update();
    assert!(receiver.try_recv().is_err());
    // Again when a model's radius does.
    app.world_mut()
        .resource_mut::<Models>()
        .0
        .insert("TEST".into(), model_with_radius(Some(10.0)));
    app.update();
    assert_eq!(heard(&receiver), expected(15.0));
}
#[test]
fn door_collision_follows_the_visible_hinge_pose() {
    use eq_client_core::movement::CollisionWorld;
    let model = Model {
        primitives: Vec::new(),
        collision: vec![
            [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 10.0, 0.0]],
            [[0.0, 0.0, 0.0], [4.0, 10.0, 0.0], [0.0, 10.0, 0.0]],
        ],
        pick: Vec::new(),
        radius: None,
    };
    let mut world = CollisionWorld::new([
        [[-20.0, 0.0, -20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, 20.0]],
    ])
    .unwrap();
    // Include translation and scale: collision must match the mesh, not just its raw vertices.
    let closed = Transform::from_translation(Vec3::new(3.0, 0.0, 5.0)).with_scale(Vec3::splat(1.5));
    let start = Vec3::new(6.0, 0.0, 3.0);
    let movement = Vec3::Z * 4.0;
    world.set_obstacles(vec![collider(&model, &closed).unwrap()]);
    assert!(world.step(start, movement, 6.0).z < 4.6);
    let open = closed.with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
    world.set_obstacles(vec![collider(&model, &open).unwrap()]);
    assert!(world.step(start, movement, 6.0).distance(start + movement) < 0.001);
    world.set_obstacles(vec![collider(&model, &closed).unwrap()]);
    assert!(world.step(start, movement, 6.0).z < 4.6);
}

#[test]
fn a_click_point_lies_on_the_door_as_drawn_mid_swing() {
    // A square door, 4 wide and 10 tall, in its model's z = 0 plane.
    let source = eq_client_assets::ZoneModel {
        name: "TEST".into(),
        primitives: vec![eq_client_assets::ZonePrimitive {
            positions: vec![
                [0.0, 0.0, 0.0],
                [4.0, 0.0, 0.0],
                [4.0, 10.0, 0.0],
                [0.0, 10.0, 0.0],
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            normals: Vec::new(),
            texture_coordinates: Vec::new(),
            texture: None,
            material_mode: eq_client_assets::MaterialMode::Opaque,
            light: Vec::new(),
        }],
        materials: vec![eq_client_assets::ObjectMaterial {
            double_sided: true,
            animation: None,
        }],
        collision: Vec::new(),
        no_hit_collision: Vec::new(),
        vertex_count: None,
        radius: None,
    };
    let mut models = Models::default();
    models.0.insert(
        "TEST".into(),
        Model {
            primitives: Vec::new(),
            collision: Vec::new(),
            pick: PickMesh::from_model(&source),
            radius: None,
        },
    );
    let mut definition = sliding_door();
    definition.open_type = 0;
    let entity = DoorEntity {
        id: definition.id,
        model: "TEST".into(),
        swing: 0.0,
        slide: 0.0,
        definition: definition.clone(),
        collider: None,
    };
    // A ray from in front of the door, at one unit up and one across.
    let ray = Ray3d::new(Vec3::new(1.0, 1.0, 20.0), Dir3::NEG_Z);
    let shut = posed(&definition, 0.0, Vec3::ZERO);
    let (distance, point) = hit_point(ray, &entity, &shut, Visibility::Inherited, &models).unwrap();
    assert!((distance - 20.0).abs() < 1e-4);
    assert!(point.distance(Vec3::new(1.0, 1.0, 0.0)) < 1e-4);
    // Swung an eighth of a turn, the same ray meets the door further back,
    // on its drawn face: the point is on the model's plane in the pose
    // drawn, not where the shut door stood.
    let swung = posed(&definition, QUARTER_TURN / 2.0, Vec3::ZERO);
    let (_, point) = hit_point(ray, &entity, &swung, Visibility::Inherited, &models).unwrap();
    let local = swung.to_matrix().inverse().transform_point3(point);
    assert!(local.z.abs() < 1e-4, "{local}");
    assert!(point.z < -0.5, "{point}");
    // A hidden door is never hit.
    assert!(hit_point(ray, &entity, &shut, Visibility::Hidden, &models).is_none());
}

#[test]
fn ordinary_slide_routes_use_the_drawn_passage_fraction() {
    let door = sliding_door();
    assert!(route_usable(&door, GameDialect::Titanium));
    assert!(!route_usable(&door, GameDialect::EqMac));
    assert!(!route_usable(&door, GameDialect::Rof2));
    assert_eq!(
        passage_fraction(&door, GameDialect::Titanium, 0.0, 0.0),
        Some(0.0)
    );
    assert_eq!(
        passage_fraction(&door, GameDialect::Titanium, 0.0, 5.0),
        Some(0.5)
    );
    assert_eq!(
        passage_fraction(&door, GameDialect::Titanium, 0.0, 10.0),
        Some(1.0)
    );
    for open_type in [9, 54, 58, 78, 79, 80, 81, 120, 255] {
        let other = Door {
            open_type,
            ..door.clone()
        };
        assert!(!route_usable(&other, GameDialect::Titanium), "{open_type}");
        assert_eq!(
            passage_fraction(&other, GameDialect::Titanium, 0.0, 10.0),
            None
        );
    }
}
fn sliding_door() -> Door {
    Door {
        id: 23,
        model: "TEST".into(),
        position: default(),
        incline: 0,
        size: 100,
        open_type: 15,
        state_at_spawn: 0,
        invert_state: 0,
        parameter: 0,
        action: None,
    }
}

#[test]
fn type_15_slide_keeps_its_titanium_axis_and_waits_on_unknown_actions() {
    let mut door = sliding_door();
    door.state_at_spawn = 1;
    for (heading, expected) in [
        (0.0, Vec3::Z),
        (128.0, Vec3::X),
        (256.0, Vec3::NEG_Z),
        (384.0, Vec3::NEG_X),
        (64.0, Vec3::Z),
    ] {
        door.position.heading = heading;
        let (_, offset) = slide_pose(&door, GameDialect::Titanium, None, 0.0);
        assert_eq!(offset, expected * 10.0);
    }
    assert_eq!(
        slide_pose(&door, GameDialect::EqMac, Some(4.0), 0.1),
        (0.0, Vec3::ZERO)
    );
    door.state_at_spawn = 255;
    assert_eq!(
        slide_pose(&door, GameDialect::Titanium, None, 0.0),
        (0.0, Vec3::ZERO)
    );
    door.action = Some(255);
    assert_eq!(
        slide_pose(&door, GameDialect::Titanium, Some(4.0), 0.1),
        (4.0, Vec3::Z * 4.0)
    );
    door.action = Some(3);
    let (closing, _) = slide_pose(&door, GameDialect::Titanium, Some(4.0), 0.05);
    assert!((closing - 3.65).abs() < 0.0001);
}

#[test]
fn received_type_15_actions_slide_the_drawn_picked_and_solid_door_together() {
    use crate::online::{OnlineState, testing};
    use eq_client_core::{doors::DoorUpdate, movement::CollisionWorld};
    use std::time::{Duration, Instant};

    let mut state = OnlineState::new(true);
    testing::generation(&mut state, GameDialect::Titanium);
    testing::admit(&mut state, 11, testing::player(1));
    let now = Instant::now();
    testing::doors(&mut state, &DoorUpdate::Spawn(vec![sliding_door()]), now);
    let triangle = [[0.0, 0.0, -2.0], [0.0, 4.0, 0.0], [0.0, 0.0, 2.0]];
    let models = Models(BTreeMap::from([(
        "TEST".into(),
        Model {
            primitives: vec![(Handle::default(), Handle::default())],
            collision: vec![triangle],
            pick: vec![PickMesh {
                positions: triangle.to_vec(),
                indices: vec![0, 1, 2],
                double_sided: true,
            }],
            radius: None,
        },
    )]));
    let terrain =
        CollisionWorld::new([[[0.0, 0.0, 0.0], [0.0, 0.0, 5.0], [5.0, 0.0, 0.0]]]).unwrap();
    let mut app = App::new();
    app.insert_resource(state)
        .insert_resource(models)
        .insert_resource(super::super::Collision(Some(terrain)))
        .init_resource::<Time>()
        .init_resource::<Hinges>()
        .init_resource::<LiftReach>()
        .add_systems(Update, reconcile);
    app.update();
    let mut query = app.world_mut().query::<(&DoorEntity, &Transform)>();
    let mut observe = |app: &App, z| {
        let world = app.world();
        let (door, transform) = query.single(world).unwrap();
        let ray = Ray3d::new(Vec3::new(-5.0, 1.0, z), Dir3::X);
        let model_hit = hit(
            ray,
            door,
            transform,
            Visibility::Inherited,
            world.resource(),
        );
        let collision_hit = world
            .resource::<super::super::Collision>()
            .0
            .as_ref()
            .unwrap()
            .ray_distance(ray.origin, *ray.direction, 20.0);
        (
            transform.translation,
            model_hit.is_some(),
            collision_hit.is_some(),
        )
    };
    assert_eq!(observe(&app, 0.0), (Vec3::ZERO, true, true));
    assert_eq!(observe(&app, 10.0), (Vec3::ZERO, false, false));
    assert_eq!(app.world().resource::<Hinges>().0.get(&23), Some(&0.0));
    let advance = |app: &mut App| {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(100));
        app.update();
    };
    let move_door = |app: &mut App, action| {
        testing::doors(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            &DoorUpdate::Move { id: 23, action },
            now,
        );
        advance(app);
    };
    move_door(&mut app, 2);
    assert!((observe(&app, 0.0).0 - Vec3::Z * 0.7).length() < 0.0001);
    for _ in 0..14 {
        advance(&mut app);
    }
    let opened = Vec3::Z * 10.0;
    assert_eq!(observe(&app, 0.0), (opened, false, false));
    assert_eq!(observe(&app, 10.0), (opened, true, true));
    assert_eq!(app.world().resource::<Hinges>().0.get(&23), Some(&1.0));
    move_door(&mut app, 3);
    for _ in 0..14 {
        advance(&mut app);
    }
    assert_eq!(observe(&app, 0.0), (Vec3::ZERO, true, true));
    assert_eq!(observe(&app, 10.0), (Vec3::ZERO, false, false));
    assert_eq!(app.world().resource::<Hinges>().0.get(&23), Some(&0.0));
}

#[test]
fn a_titanium_hinge_spawned_opening_swings_open_at_the_programs_rate() {
    let mut door = sliding_door();
    door.open_type = 0;
    // Read R49-28b: spawn states 1 and 2 both swing open from the base.
    for state in [1, 2] {
        door.state_at_spawn = state;
        assert_eq!(
            hinge_target(&door, GameDialect::Titanium),
            Some(QUARTER_TURN)
        );
        assert_eq!(hinge_target(&door, GameDialect::Rof2), Some(QUARTER_TURN));
    }
    // EQMac keeps its own reading of the received state.
    door.state_at_spawn = 2;
    assert_eq!(hinge_target(&door, GameDialect::EqMac), None);
    door.state_at_spawn = 3;
    assert_eq!(hinge_target(&door, GameDialect::Titanium), Some(0.0));
    // 8 a step of ms x 0.02: a quarter turn in 0.8 s, not sooner.
    let mut swing = 0.0;
    for _ in 0..7 {
        swing = advance_hinge(swing, QUARTER_TURN, 0.1);
    }
    assert!(swing < QUARTER_TURN);
    assert_eq!(advance_hinge(swing, QUARTER_TURN, 0.1), QUARTER_TURN);
}

#[test]
fn a_route_may_open_only_a_hinged_door_open_or_shut() {
    let mut door = eq_client_core::doors::Door {
        id: 1,
        model: "DOOR".into(),
        position: default(),
        incline: 0,
        size: 100,
        open_type: 5,
        state_at_spawn: 0,
        invert_state: 0,
        parameter: 0,
        action: None,
    };
    assert!(swings(&door, GameDialect::Titanium));
    door.action = Some(2);
    assert!(
        swings(&door, GameDialect::Titanium),
        "open now, shut again later"
    );
    door.action = Some(3);
    assert!(swings(&door, GameDialect::Titanium));
    for open_type in [9, 15, 58, 255] {
        assert!(!swings(
            &eq_client_core::doors::Door {
                open_type,
                ..door.clone()
            },
            GameDialect::Titanium
        ));
    }
    assert!(!swings(
        &eq_client_core::doors::Door {
            incline: 90,
            ..door
        },
        GameDialect::Titanium
    ));
}

#[test]
fn hinge_endpoints_reverse_without_overshooting_and_unknown_types_stay_unknown() {
    let bytes = [0u8; 80];
    let eq_client_core::doors::DoorUpdate::Spawn(mut doors) =
        eq_client_core::doors::decode(0x4c24, &bytes)
            .unwrap()
            .unwrap()
    else {
        panic!("spawn")
    };
    let door = &mut doors[0];
    assert_eq!(hinge_target(door, GameDialect::Titanium), Some(0.0));
    let shut_action = door.action;
    door.action = Some(2);
    let swing = hinge_target(door, GameDialect::Titanium).unwrap();
    assert_eq!(swing, QUARTER_TURN);
    door.open_type = 5;
    assert_eq!(hinge_target(door, GameDialect::Titanium), Some(-swing));
    // A door first drawn while the server holds it open is drawn at its
    // open pose, so a walk reads its hinge as fully swung, whichever way
    // it turns; one drawn shut reads 0.
    for open_type in [0, 5] {
        door.open_type = open_type;
        let open = open_swing(door).unwrap();
        assert_eq!(
            hinge_fraction(hinge_target(door, GameDialect::Titanium).unwrap(), open),
            1.0
        );
        let shut = eq_client_core::doors::Door {
            action: shut_action,
            ..door.clone()
        };
        assert_eq!(
            hinge_fraction(hinge_target(&shut, GameDialect::Titanium).unwrap(), open),
            0.0
        );
    }
    door.open_type = 5;
    let partway = advance_hinge(0.0, swing, 0.1);
    assert!(partway > 0.0 && partway < swing);
    assert_eq!(advance_hinge(partway, 0.0, 0.1), 0.0);
    assert_eq!(advance_hinge(0.0, swing, 5.0), partway);
    let mut turned = 0.0;
    for _ in 0..10 {
        turned = advance_hinge(turned, swing, 0.1);
    }
    assert_eq!(turned, swing);
    door.action = Some(255);
    assert_eq!(hinge_target(door, GameDialect::Titanium), None);
    door.action = Some(2);
    door.open_type = 59;
    assert_eq!(hinge_target(door, GameDialect::Titanium), None);
    door.open_type = 5;
    door.incline = 1;
    assert_eq!(hinge_target(door, GameDialect::Titanium), None);
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "Keep the ordered integration scenario and its assertions together"
)]
fn nearby_doors_reuse_meshes_and_disappear_on_disconnect_or_model_change() {
    let mut state = super::super::online::OnlineState::new(true);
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
    app.insert_resource(super::super::Collision(Some(
        eq_client_core::movement::CollisionWorld::new([
            [[-20.0, 0.0, -20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
            [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, 20.0]],
        ])
        .unwrap(),
    )));
    let (sender, receiver) = std::sync::mpsc::sync_channel(4);
    app.init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<super::super::chat::ChatState>()
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .add_systems(Update, super::super::interact::input);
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
        open_swing(&drawn.definition).map(|open| hinge_fraction(drawn.swing, open))
    );
    assert!(open_swing(&drawn.definition).is_some(), "a hinged door");
    let ground = |app: &App| {
        app.world()
            .resource::<super::super::Collision>()
            .0
            .as_ref()
            .unwrap()
            .ground(Vec3::ZERO, 0.8, 1.5)
            .unwrap()
    };
    let obstacles = |app: &App| {
        app.world()
            .resource::<super::super::Collision>()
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
            .resource::<super::super::online::OnlineState>()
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
        &mut app
            .world_mut()
            .resource_mut::<super::super::online::OnlineState>(),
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
        &mut app
            .world_mut()
            .resource_mut::<super::super::online::OnlineState>(),
        &update,
        std::time::Instant::now(),
    );
    app.update();
    assert_eq!(roots.iter(app.world()).count(), 1);
    crate::online::testing::place_axis(
        &mut app
            .world_mut()
            .resource_mut::<super::super::online::OnlineState>(),
        |position| position.x = 241.0,
    );
    app.update();
    assert_eq!(roots.iter(app.world()).count(), 0);
    crate::online::testing::place_axis(
        &mut app
            .world_mut()
            .resource_mut::<super::super::online::OnlineState>(),
        |position| position.x = 0.0,
    );
    app.update();
    assert_eq!(roots.iter(app.world()).count(), 1);
    crate::online::testing::connect(
        &mut app
            .world_mut()
            .resource_mut::<super::super::online::OnlineState>(),
        false,
    );
    app.update();
    assert_eq!(roots.iter(app.world()).count(), 0);
    crate::online::testing::connect(
        &mut app
            .world_mut()
            .resource_mut::<super::super::online::OnlineState>(),
        true,
    );
    app.update();
    assert_eq!(roots.iter(app.world()).count(), 1);
    crate::online::testing::doors(
        &mut app
            .world_mut()
            .resource_mut::<super::super::online::OnlineState>(),
        &eq_client_core::doors::DoorUpdate::RemoveAll,
        std::time::Instant::now(),
    );
    app.update();
    assert_eq!(roots.iter(app.world()).count(), 0);
    assert!(
        nearest(
            app.world().resource::<super::super::online::OnlineState>(),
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
    let mut state = super::super::online::OnlineState::new(true);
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
        .resource::<super::super::online::OnlineState>()
        .world()
        .doors()
        .entries()[&0];
    assert_eq!(door.active_endpoint(), Some(false));
}

#[test]
fn model_identifiers_and_door_axes_do_not_use_character_facing_offset() {
    assert_eq!(model_key(" door01_ACTORDEF "), "DOOR01");
    assert_eq!(model_key("door01"), "DOOR01");
    let mut bytes = [0u8; 80];
    for (offset, value) in [(32, 12f32), (36, -7.0), (40, 3.0), (44, 128.0)] {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    bytes[52] = 150;
    let eq_client_core::doors::DoorUpdate::Spawn(doors) =
        eq_client_core::doors::decode(0x4c24, &bytes)
            .unwrap()
            .unwrap()
    else {
        panic!("door table")
    };
    let transform = placement(&doors[0]);
    // EQ's X runs along the renderer's -Z.
    assert_eq!(transform.translation, Vec3::new(12.0, 3.0, 7.0));
    assert_eq!(transform.scale, Vec3::splat(1.5));
    // A model's +X faces its heading: 128 is west, the world's +X.
    assert!((transform.rotation * Vec3::X - Vec3::NEG_Z).length() < 0.0001);
    // An open door turns a quarter further round.
    let open = posed(&doors[0], QUARTER_TURN, Vec3::ZERO);
    assert!((open.rotation * Vec3::X - Vec3::NEG_X).length() < 0.0001);
}
