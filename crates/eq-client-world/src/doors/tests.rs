use super::*;
use eq_client_core::stamp::Stamped;

/// A hinged door's swing: a quarter turn, in EQ heading units.
const QUARTER_TURN: f32 = eq_client_core::FULL_TURN / 4.0;

/// Where a door first drawn now stands turned.
fn stands(door: &Door, generation: GameDialect) -> f32 {
    turned(door, generation, None, None, 0.0)
}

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
fn told_world(generation: GameDialect) -> (crate::online::OnlineState, Models) {
    let mut state = crate::online::OnlineState::new(true);
    eq_client_state::online::testing::generation(&mut state, generation);
    eq_client_state::online::testing::enter(
        &mut state,
        3,
        eq_client_state::online::testing::player(1),
        None,
    );
    let mut bytes = [0u8; 80];
    bytes[..4].copy_from_slice(b"TEST");
    bytes[52] = 150;
    let update = eq_client_core::doors::decode(0x4c24, &bytes)
        .unwrap()
        .unwrap();
    eq_client_state::online::testing::doors(&mut state, &update, std::time::Instant::now());
    let mut models = Models::default();
    models.0.insert("TEST".into(), model_with_radius(Some(8.0)));
    (state, models)
}

#[test]
fn a_refusal_that_cannot_clear_is_tried_once_and_a_passing_one_again() {
    use eq_client_state::outbox::Refusal;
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
    let mut state = crate::online::OnlineState::new(true);
    eq_client_state::online::testing::enter(
        &mut state,
        3,
        eq_client_state::online::testing::player(1),
        None,
    );
    let mut bytes = [0u8; 80];
    bytes[..4].copy_from_slice(b"TEST");
    bytes[52] = 150;
    let update = eq_client_core::doors::decode(0x4c24, &bytes)
        .unwrap()
        .unwrap();
    eq_client_state::online::testing::doors(&mut state, &update, std::time::Instant::now());
    let mut models = Models::default();
    models.0.insert("TEST".into(), model_with_radius(Some(8.0)));
    let (sender, receiver) = std::sync::mpsc::sync_channel(4);
    let mut app = App::new();
    app.insert_resource(state)
        .insert_resource(models)
        .insert_resource(eq_client_state::outbox::Outbox::new(Some(sender)))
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
        turned: 0.0,
        slide: 0.0,
        definition: definition.clone(),
        collider: None,
        bridge: None,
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
fn a_route_opens_every_door_that_moves_out_of_the_way() {
    let of = |open_type| Door {
        open_type,
        ..sliding_door()
    };
    let usable =
        |door: &Door, generation| route_usable(door, Solidity::of(door.open_type, 0), generation);
    // A slide, a portcullis that rises, one that sinks, and both at once.
    for (open_type, slide, rise) in [
        (15, 10.0, None),
        (12, 8.0, None),
        (17, 10.0, None),
        (26, 22.0, None),
        (65, 0.0, Some(10.0)),
        (120, 0.0, Some(-10.0)),
        (78, 22.0, Some(22.0)),
    ] {
        let door = of(open_type);
        assert!(usable(&door, GameDialect::Titanium), "{open_type}");
        assert!(!usable(&door, GameDialect::EqMac));
        assert!(!usable(&door, GameDialect::Rof2));
        let part = |of: f32| {
            let moved = (slide * of, rise.map(|rise: f32| rise * of));
            passage_fraction(&door, GameDialect::Titanium, 0.0, moved)
        };
        for at in [0.0, 0.5, 1.0] {
            assert_eq!(part(at), Some(at), "{open_type}");
        }
    }
    // It is open once every motion of its own is done.
    let both = passage_fraction(&of(78), GameDialect::Titanium, 0.0, (22.0, Some(5.5)));
    assert_eq!(both, Some(0.25));
    // One that is a floor in its zone still slides away.
    assert!(route_usable(
        &of(26),
        Solidity::of(26, 212),
        GameDialect::Titanium
    ));
    // A drawbridge is lowered and walked over; a lever or a pendulum tips too
    // and opens no way.
    for (open_type, bridge) in [
        (30, true),
        (35, true),
        (36, true),
        (40, false),
        (130, false),
    ] {
        let door = of(open_type);
        let usable = usable(&door, GameDialect::Titanium);
        assert_eq!(usable, bridge, "{open_type}");
    }
    // A lift carries the player, a button gives by a unit, and the rest
    // don't move in any way known.
    assert!(!usable(&of(59), GameDialect::Titanium));
    assert!(!usable(&of(45), GameDialect::Titanium) && !usable(&of(109), GameDialect::Titanium));
    for open_type in [9, 54, 58, 255] {
        let door = of(open_type);
        assert!(!usable(&door, GameDialect::Titanium), "{open_type}");
        let fraction = passage_fraction(&door, GameDialect::Titanium, 0.0, (10.0, None));
        assert_eq!(fraction, None);
    }
}

#[test]
fn a_drawbridge_is_known_lying_down_while_it_still_stands_up() {
    use eq_client_core::movement::CollisionWorld;
    // A leaf 20 tall over its foot, 10 wide, facing the model's +X.
    let model = Model {
        primitives: Vec::new(),
        collision: vec![
            [[0.0, 0.0, -5.0], [0.0, 20.0, -5.0], [0.0, 20.0, 5.0]],
            [[0.0, 0.0, -5.0], [0.0, 20.0, 5.0], [0.0, 0.0, 5.0]],
        ],
        pick: Vec::new(),
        radius: None,
    };
    let door = Door {
        open_type: 30,
        ..sliding_door()
    };
    let of = |door: &Door, generation| lowered(door, Solidity::BOTH, generation, &model);
    let lying = of(&door, GameDialect::Titanium).unwrap();
    let mut world = CollisionWorld::new([[[0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]]]).unwrap();
    world.set_door_obstacles(vec![(door.id, Arc::clone(&lying))]);
    let (_, low, high) = world.door_bounds()[0];
    assert!((high - low).abs_diff_eq(Vec3::new(20.0, 0.0, 10.0), 1e-3));
    let open = turn_of(&door, GameDialect::Titanium).unwrap().by;
    let drawn = posed(&door, open, Vec3::ZERO).transform_point(Vec3::Y * 20.0);
    assert!(drawn.x.abs() > 19.9 && drawn.y.abs() < 1e-3, "{drawn}");
    assert!((low - drawn).x.abs() < 1e-3 || (high - drawn).x.abs() < 1e-3);
    // Neither a door that slides nor a client with other rules has one.
    assert!(of(&sliding_door(), GameDialect::Titanium).is_none());
    assert!(of(&door, GameDialect::EqMac).is_none());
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
    use crate::online::OnlineState;
    use eq_client_core::{doors::DoorUpdate, movement::CollisionWorld};
    use eq_client_state::online::testing;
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
        .insert_resource(crate::scene_collision::Collision(Some(terrain)))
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
            .resource::<crate::scene_collision::Collision>()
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
        assert_eq!(stands(&door, GameDialect::Titanium), QUARTER_TURN);
        assert_eq!(stands(&door, GameDialect::Rof2), QUARTER_TURN);
    }
    // 8 a step of ms x 0.02: a quarter turn in 0.8 s, not sooner.
    let frame = |at| turned(&door, GameDialect::Titanium, None, Some(at), 0.1);
    let swing = (0..7).fold(0.0, |at, _| frame(at));
    assert!(swing < QUARTER_TURN);
    assert_eq!(frame(swing), QUARTER_TURN);
    // EQMac keeps its own reading of the received state.
    door.state_at_spawn = 2;
    assert!(!swings(&door, GameDialect::EqMac));
    assert_eq!(stands(&door, GameDialect::EqMac), 0.0);
    door.state_at_spawn = 3;
    assert_eq!(stands(&door, GameDialect::Titanium), 0.0);
}

#[test]
fn a_drawbridge_falls_across_the_gap_it_faces_and_rises_slower() {
    let mut door = sliding_door();
    door.open_type = 30;
    let end = |door: &Door, turned: f32| posed(door, turned, Vec3::ZERO).rotation * Vec3::Y;
    let near = |a: Vec3, b: Vec3| assert!((a - b).length() < 1e-4, "{a} {b}");
    // Its model stands up, and its top comes down on the side it faces.
    for heading in [0.0, 128.0, 300.0] {
        door.position.heading = heading;
        let faces = Quat::from_rotation_y(eq_client_core::static_yaw(heading)) * Vec3::X;
        near(end(&door, 0.0), Vec3::Y);
        near(end(&door, stands(&door, GameDialect::Titanium)), Vec3::Y);
        near(end(&door, -QUARTER_TURN), faces);
        near(end(&door, -64.0), (faces + Vec3::Y).normalize());
        // One placed tipped starts from there: 64 leans back.
        door.incline = 64;
        near(end(&door, 0.0), (Vec3::Y - faces).normalize());
        near(end(&door, -64.0), Vec3::Y);
        door.incline = 0;
    }
    // Down at 200 a second and up at 80; the Mac era's rule isn't known.
    let frame = |door: &Door, at| turned(door, GameDialect::Titanium, None, Some(at), 0.1);
    door.action = Some(2);
    assert_eq!(stands(&door, GameDialect::Titanium), -QUARTER_TURN);
    assert_eq!(stands(&door, GameDialect::EqMac), 0.0);
    assert!((frame(&door, 0.0) + 20.0).abs() < 1e-3);
    door.action = Some(3);
    assert!((frame(&door, -QUARTER_TURN) + 120.0).abs() < 1e-3);
    assert!(!swings(&door, GameDialect::Titanium), "no hinge");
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
    // One placed tipped swings all the same; the Mac era's isn't known to.
    let tipped = eq_client_core::doors::Door {
        incline: 90,
        ..door.clone()
    };
    door.action = Some(2);
    assert!(swings(&door, GameDialect::EqMac));
    assert!(swings(&tipped, GameDialect::Titanium));
    assert!(!swings(&tipped, GameDialect::EqMac));
}

#[test]
fn hinge_endpoints_reverse_without_overshooting_and_unknown_actions_hold() {
    let bytes = [0u8; 80];
    let eq_client_core::doors::DoorUpdate::Spawn(mut doors) =
        eq_client_core::doors::decode(0x4c24, &bytes)
            .unwrap()
            .unwrap()
    else {
        panic!("spawn")
    };
    let door = &mut doors[0];
    assert_eq!(stands(door, GameDialect::Titanium), 0.0);
    let shut_action = door.action;
    door.action = Some(2);
    let swing = stands(door, GameDialect::Titanium);
    assert_eq!(swing, QUARTER_TURN);
    // A door first drawn while the server holds it open is drawn at its
    // open pose, so a walk reads its hinge as fully swung, whichever way
    // it turns; one drawn shut reads 0.
    let part = |door: &Door| {
        let turned = stands(door, GameDialect::Titanium);
        passage_fraction(door, GameDialect::Titanium, turned, (0.0, None))
    };
    for (open_type, open) in [(0, swing), (5, -swing)] {
        door.open_type = open_type;
        assert_eq!(stands(door, GameDialect::Titanium), open);
        assert_eq!(part(door), Some(1.0));
        let shut = eq_client_core::doors::Door {
            action: shut_action,
            ..door.clone()
        };
        assert_eq!(part(&shut), Some(0.0));
    }
    door.open_type = 0;
    let turn = Turn::of(door).unwrap();
    let partway = advance_turn(0.0, &turn, true, 0.1);
    assert!(partway > 0.0 && partway < swing);
    assert_eq!(advance_turn(partway, &turn, false, 0.1), 0.0);
    assert_eq!(advance_turn(0.0, &turn, true, 5.0), partway);
    let opened = (0..10).fold(0.0, |at, _| advance_turn(at, &turn, true, 0.1));
    assert_eq!(opened, swing);
    // An action nobody knows leaves it where it stands.
    door.action = Some(255);
    assert_eq!(
        turned(door, GameDialect::Titanium, None, Some(partway), 0.1),
        partway
    );
    assert!(!swings(door, GameDialect::Titanium));
    door.action = Some(2);
    door.open_type = 59;
    assert_eq!(stands(door, GameDialect::Titanium), 0.0);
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
