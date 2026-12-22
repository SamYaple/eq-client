use super::*;
use crate::online::testing;

mod appearance;
mod zero_speed;

#[test]
fn animation_reads_carried_velocity_only_for_its_current_report() {
    use eq_client_core::{GameDialect, SpawnKind, WorldPosition, movement::Carried};
    let now = std::time::Instant::now();
    let mut entity = RemoteEntity::new(5, None, 6.0);
    assert_eq!(entity.carried_velocity(now), None);
    entity.carried = Some(Carried::reported(
        GameDialect::Titanium,
        SpawnKind::Player,
        1,
        WorldPosition::default(),
        [3.0, 4.0, 0.0],
        0.7,
    ));
    entity.seen = Some(now);
    assert_eq!(entity.carried_velocity(now), Some([3.0, 4.0, 0.0]));
    assert_eq!(
        entity.carried_velocity(now + std::time::Duration::from_millis(50)),
        None
    );
}

#[test]
fn a_frozen_remote_spawn_still_plays_its_authoritative_death_pose() {
    use bevy::{ecs::system::RunSystemOnce, mesh::skinning::SkinnedMesh};
    use eq_client_core::{Death, PostureState, WorldEvent};
    use std::time::{Duration, Instant};

    let mut world = World::new();
    character::testing::stores(&mut world);
    world.init_resource::<Time>();
    world.init_resource::<crate::spellbook::SpellNames>();
    world
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(50));
    let mut online = crate::online::OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(9));
    testing::spawns(&mut online, vec![testing::pet(5, 9)]);
    testing::news(
        &mut online,
        [WorldEvent::Posture {
            spawn_id: 5,
            posture: PostureState::Frozen,
        }],
    );
    world.insert_resource(online);
    let prepared = character::testing::prepared(&mut world);
    let root = character::testing::drawn(&mut world, &prepared);
    world
        .entity_mut(root)
        .insert(RemoteEntity::new(5, None, 6.0));
    let joints = world
        .query::<&SkinnedMesh>()
        .single(&world)
        .unwrap()
        .joints
        .clone();
    let pose = |world: &World| {
        joints
            .iter()
            .map(|joint| world.get::<Transform>(*joint).unwrap().to_matrix())
            .collect::<Vec<_>>()
    };
    let before = pose(&world);
    world.run_system_once(character::animate).unwrap();
    assert_eq!(pose(&world), before, "living frozen actors keep their pose");

    let fell = Instant::now().checked_sub(Duration::from_secs(2)).unwrap();
    let mut online = world.resource_mut::<crate::online::OnlineState>();
    testing::news_at(
        &mut online,
        [WorldEvent::Death(Death {
            spawn_id: 5,
            killer_id: 9,
            corpse_id: 5,
            bind_zone_id: 0,
            corpse_name: None,
        })],
        fell,
    );
    assert_eq!(online.world().posture(5), Some(PostureState::Frozen));
    assert_eq!(
        online.world().spawn(5).unwrap().state.kind,
        SpawnKind::NpcCorpse
    );
    // Reconciliation gives the corpse the retained death time when it
    // draws its model again. Its prior posture must not block that pose.
    world.entity_mut(root).insert(character::Corpse {
        fell: Some(fell),
        ..default()
    });
    world.run_system_once(character::animate).unwrap();
    let fallen = pose(&world);
    let expected =
        eq_client_assets::characters::CharacterAsset::testing().joints("D05", 2.0, false);
    assert_ne!(fallen, before);
    assert_eq!(fallen, expected);
    // Repeated frames hold the corpse's final pose rather than restarting.
    world.run_system_once(character::animate).unwrap();
    assert_eq!(pose(&world), expected);
}

#[test]
fn spawns_load_as_far_as_the_view_could_show_one() {
    let projection = Projection::Perspective(PerspectiveProjection {
        fov: std::f32::consts::FRAC_PI_2,
        aspect_ratio: 1.0,
        far: 2400.0,
        ..default()
    });
    let player = Vec3::new(10.0, 0.0, 0.0);
    let camera = Transform::from_xyz(10.0, 30.0, 200.0).looking_at(player, Vec3::Y);
    let reach = loading_reach(2400.0, Some((&camera, &projection)), player);
    // The far plane's corner, the farthest the view shows anything, is
    // loaded, though it lies farther than the clip from the camera.
    let corner = camera.translation + 2400.0 * (*camera.forward() + *camera.right() + *camera.up())
        - *camera.forward();
    assert!(!crate::camera::past_far(&projection, &camera, corner));
    assert!(corner.distance(camera.translation) > 2400.0 * 1.7);
    assert!(corner.distance(player) <= reach, "{reach}");
    // Without a perspective view yet, to the clip.
    assert_eq!(
        loading_reach(2400.0, None, player).to_bits(),
        2400.0_f32.to_bits()
    );
}

#[test]
fn changing_pack_order_discards_a_pending_model_and_the_previous_roots() {
    let mut world = World::new();
    let mut nearby = NearbyEntities::default();
    let mut packs = ["one".to_owned(), "two".to_owned()];
    nearby.select_graphics(&mut world.commands(), &packs);
    let root = world.spawn_empty().id();
    nearby.rendered.insert(7, root);
    nearby.models.insert(("HUM", Generation::Classic), None);
    nearby.luclin = Some(LuclinModels::default());
    let reading = ("HUF", Generation::Classic);
    nearby.loading.request(reading, || None);
    nearby.settled = true;
    nearby.select_graphics(&mut world.commands(), &packs);
    world.flush();
    assert!(world.get_entity(root).is_ok());
    assert!(nearby.loading.pending(&reading) && nearby.settled);
    assert_eq!(nearby.models.len(), 1);

    packs.reverse();
    nearby.select_graphics(&mut world.commands(), &packs);
    world.flush();
    assert!(world.get_entity(root).is_err());
    assert!(nearby.models.is_empty() && nearby.rendered.is_empty());
    assert!(!nearby.loading.pending(&reading) && !nearby.settled);
    assert!(
        nearby.luclin.is_some(),
        "a texture change preserves the model choice"
    );
    nearby.models.insert(("BAT", Generation::Classic), None);
    nearby.select_graphics(&mut world.commands(), &[]);
    assert!(nearby.models.is_empty());
}

#[test]
fn a_model_is_read_in_the_look_asked_for_and_falls_back_to_classic() {
    let asset = |luclin| {
        let mut asset = CharacterAsset::testing();
        asset.set_luclin(luclin);
        Ok::<_, &str>(asset)
    };
    // Classic never tries the Luclin archive.
    let loaded = load_model(
        Generation::Classic,
        || panic!("not asked for"),
        || asset(false),
    );
    assert!(!loaded.0.unwrap().luclin() && loaded.1.is_none());
    let loaded = load_model(Generation::Luclin, || asset(true), || panic!("not needed"));
    assert!(loaded.0.unwrap().luclin() && loaded.1.is_none());
    // A missing Luclin archive draws the classic model, and says why.
    let loaded = load_model(
        Generation::Luclin,
        || Err("no globalhum_chr"),
        || asset(false),
    );
    assert!(!loaded.0.unwrap().luclin());
    assert_eq!(loaded.1.as_deref(), Some("no globalhum_chr"));
    let loaded = load_model(Generation::Luclin, || Err("none"), || Err("none"));
    assert!(loaded.0.is_none() && loaded.1.is_some());
}

#[test]
fn a_luclin_player_stands_at_the_size_and_feet_a_classic_one_does() {
    let directory = std::env::temp_dir().join(format!("luclin-draw-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&directory);
    let drawn = |luclin: bool| {
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        let mut human = testing::pet(5, 0);
        (human.kind, human.race, human.gender, human.size) = (SpawnKind::Player, 1, 0, 7.0);
        human.pet_owner = None;
        testing::spawns(&mut online, vec![human]);
        let mut app = App::new();
        character::testing::stores(app.world_mut());
        let classic = character::testing::prepared(app.world_mut());
        // A Luclin model of another height, which must not move it.
        let mut taller = CharacterAsset::testing();
        for point in &mut taller.primitives[0].positions {
            point[1] *= 3.0;
        }
        taller.set_luclin(true);
        let taller = character::testing::prepared_from(app.world_mut(), taller);
        let mut nearby = NearbyEntities::default();
        nearby
            .models
            .insert(("HUM", Generation::Classic), Some(classic));
        nearby
            .models
            .insert(("HUM", Generation::Luclin), Some(taller));
        let mut chosen = LuclinModels::NONE;
        chosen.set(1, 0, Some(luclin));
        // Human also takes Erudite's key (0x43ac64), set here so the mask
        // plays no part.
        chosen.set(3, 0, Some(luclin));
        nearby.luclin = Some(chosen);
        nearby.elapsed = 1.0;
        let config = crate::ViewerConfig {
            eq_directory: Some(directory.clone()),
            ..crate::ViewerConfig::default()
        };
        app.insert_resource(online)
            .insert_resource(crate::ViewerSettings(config))
            .init_resource::<crate::options::OptionsState>()
            .init_resource::<Time>()
            .insert_resource(nearby)
            .add_systems(Update, reconcile);
        app.update();
        let root = app.world().resource::<NearbyEntities>().rendered[&5];
        let character = app
            .world()
            .get::<character::AnimatedCharacter>(root)
            .unwrap();
        let remote = app.world().get::<RemoteEntity>(root).unwrap();
        let scale = app.world().get::<Transform>(root).unwrap().scale;
        (
            character.asset.luclin(),
            (remote.feet.map(f32::to_bits), remote.size.to_bits()),
            scale.to_array().map(f32::to_bits),
        )
    };
    let (classic, luclin) = (drawn(false), drawn(true));
    let _ = std::fs::remove_dir(&directory);
    assert!(!classic.0 && luclin.0);
    assert_eq!((classic.1, classic.2), (luclin.1, luclin.2));
}

#[test]
fn with_no_installation_no_spawn_is_still_to_come() {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    let mut app = App::new();
    app.insert_resource(online)
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()))
        .init_resource::<crate::options::OptionsState>()
        .init_resource::<Time>()
        .init_resource::<NearbyEntities>()
        .init_resource::<Assets<Image>>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .init_resource::<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>()
        .add_systems(Update, reconcile);
    app.update();
    // So the loading screen lifts as soon as the zone has laid out.
    assert!(app.world().resource::<NearbyEntities>().settled());
}

#[test]
fn models_are_read_while_the_scene_loads_and_drawn_once_it_has() {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    let spawn = |id, race| {
        let mut spawn = testing::pet(id, 0);
        (spawn.race, spawn.gender) = (race, 0);
        spawn
    };
    testing::spawns(&mut online, vec![spawn(5, 1), spawn(6, 2), spawn(8, 1)]);
    online.loading.keep_pending(1);
    let mut app = App::new();
    app.insert_resource(online)
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig {
            eq_directory: Some("no-such-installation".into()),
            ..Default::default()
        }))
        .init_resource::<crate::options::OptionsState>()
        .init_resource::<Time>()
        .init_resource::<NearbyEntities>()
        .init_resource::<Assets<Image>>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .init_resource::<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>()
        .insert_resource(crate::loading::Loading::covering_for_tests())
        .add_systems(Update, reconcile);
    let wanted = [1, 2].map(|race| (races::model(race, 0).unwrap(), Generation::Classic));
    app.update();
    let nearby = app.world().resource::<NearbyEntities>();
    assert!(wanted.iter().all(|key| nearby.loading.pending(key)));
    // The zone's header is left for the player the scene brings.
    assert!(nearby.scaled_by.is_none());
    let until = |app: &mut App, done: fn(&NearbyEntities) -> bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !done(app.world().resource::<NearbyEntities>()) {
            assert!(std::time::Instant::now() < deadline);
            app.update();
        }
    };
    until(&mut app, |nearby| nearby.models.len() == 2);
    let nearby = app.world().resource::<NearbyEntities>();
    assert!(nearby.rendered.is_empty() && !nearby.settled());

    app.world_mut().resource_mut::<OnlineState>().loading = default();
    until(&mut app, NearbyEntities::settled);
    let nearby = app.world().resource::<NearbyEntities>();
    assert!(nearby.rendered.keys().eq(&[5, 6, 8]));
}

#[test]
fn a_corpse_on_a_slope_lies_along_it() {
    use eq_client_core::WorldPosition;
    // A floor rising 0.3 a unit toward the renderer's +X, the way
    // heading 0 faces.
    let grade = 0.3_f32;
    let corner = |x: f32, z: f32| [x, grade * x, z];
    let floor = eq_client_core::movement::CollisionWorld::new([
        [
            corner(-50.0, -50.0),
            corner(50.0, 50.0),
            corner(50.0, -50.0),
        ],
        [
            corner(-50.0, -50.0),
            corner(-50.0, 50.0),
            corner(50.0, 50.0),
        ],
    ])
    .unwrap();
    let mut corpse = testing::pet(5, 0);
    corpse.pet_owner = None;
    corpse.size = 6.0;
    let feet = eq_client_core::drawn_feet_offset(corpse.size * 0.2);
    corpse.position = WorldPosition {
        z: feet,
        ..WorldPosition::default()
    };
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    testing::spawns(&mut online, vec![corpse]);
    let mut app = App::new();
    character::testing::stores(app.world_mut());
    app.insert_resource(online)
        .insert_resource(super::super::Collision(Some(floor)))
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()))
        .init_resource::<crate::options::OptionsState>()
        .init_resource::<Time>()
        .add_systems(Update, (interpolate, character::lie).chain());
    let prepared = character::testing::prepared(app.world_mut());
    let root = character::testing::drawn(app.world_mut(), &prepared);
    app.world_mut().entity_mut(root).insert((
        RemoteEntity::new(5, Some(feet), 6.0),
        character::Corpse {
            fell: None,
            length: prepared.lying(),
            tilt: None,
        },
    ));
    app.update();
    // As first drawn it finds its tilt: the slope ahead, nothing across.
    let tilt = app
        .world()
        .get::<character::Corpse>(root)
        .unwrap()
        .tilt
        .unwrap();
    assert!(
        (-tilt.pitch - grade.atan()).abs() < 1.0_f32.to_radians(),
        "{tilt:?}"
    );
    assert!(tilt.roll.abs() < 1e-4, "{tilt:?}");
    // Its model's facing, turned by its heading and tilt, runs up the
    // slope as the floor does.
    let model = app
        .world()
        .get::<character::AnimatedCharacter>(root)
        .unwrap()
        .model;
    let root_turn = app.world().get::<Transform>(root).unwrap().rotation;
    let hung = app.world().get::<Transform>(model).unwrap().rotation;
    let facing = root_turn * hung * Quat::from_rotation_y(-eq_client_core::model_yaw()) * Vec3::Z;
    let rise = facing.y.atan2(Vec2::new(facing.x, facing.z).length());
    assert!(
        (rise - grade.atan()).abs() < 1.0_f32.to_radians(),
        "{facing}"
    );
    // Without a new report it is not found again.
    app.world_mut()
        .get_mut::<character::Corpse>(root)
        .unwrap()
        .tilt = Some(eq_client_core::Tilt::default());
    app.update();
    assert_eq!(
        app.world().get::<character::Corpse>(root).unwrap().tilt,
        Some(eq_client_core::Tilt::default())
    );
}

#[test]
fn a_spawn_drawn_late_is_carried_and_its_corpse_lies_still() {
    use eq_client_core::{Death, WorldEvent, WorldPosition};
    use std::time::{Duration, Instant};
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    let mut walker = testing::pet(5, 0);
    walker.pet_owner = None;
    testing::spawns(&mut online, vec![walker]);
    let now = Instant::now();
    let reported = now.checked_sub(Duration::from_secs(2)).unwrap();
    testing::news_at(
        &mut online,
        [WorldEvent::Position {
            spawn_id: 5,
            position: WorldPosition {
                heading: 128.0,
                ..WorldPosition::default()
            },
            velocity: [4.0, 0.0, 0.0],
            forward: 0.5,
            turn: 0.0,
        }],
        reported,
    );
    let mut app = App::new();
    app.insert_resource(crate::real_clock::TestNow(now))
        .insert_resource(online)
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()))
        .init_resource::<Time>()
        .add_systems(Update, interpolate);
    let drawn = |app: &mut App| {
        let entity = app
            .world_mut()
            .spawn((RemoteEntity::new(5, None, 6.0), Transform::default()))
            .id();
        app.update();
        let at = app.world().get::<Transform>(entity).unwrap().translation;
        (entity, eq_client_core::world_position(at.to_array(), 0.0))
    };
    // Drawn two seconds after its report, it is drawn two seconds along
    // at the program's pace, 11.64 a second for an input of 0.5, not
    // back where the report put it.
    let (walking, at) = drawn(&mut app);
    assert!(at.x > 22.0 && at.x < 24.5, "{at:?}");
    app.world_mut().despawn(walking);
    // It dies; the corpse is drawn anew where the walker had got to,
    // and lies there.
    testing::news_at(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Death(Death {
            spawn_id: 5,
            killer_id: 7,
            corpse_id: 5,
            bind_zone_id: 0,
            corpse_name: None,
        })],
        now,
    );
    let (corpse, fell) = drawn(&mut app);
    assert!(fell.x > 22.0 && fell.x < 24.5, "{fell:?}");
    app.insert_resource(crate::real_clock::TestNow(now + Duration::from_millis(50)));
    app.update();
    let lies = app.world().get::<Transform>(corpse).unwrap().translation;
    let lies = eq_client_core::world_position(lies.to_array(), 0.0);
    assert!((lies.x - fell.x).abs() < 1e-4, "{fell:?} then {lies:?}");
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "a boat, a rider and a swimmer, two reports and a despawn"
)]
fn a_rider_is_carried_with_its_boat_between_reports() {
    use eq_client_core::movement::{
        Carriers, CollisionMesh, CollisionWorld, carrier_local, carrier_world,
    };
    use eq_client_core::{GameDialect, WorldEvent, WorldPosition};
    use std::time::{Duration, Instant};
    // A boat sails 40 and turns; one spawn stands on its deck and one
    // floats off its side, both last reported 2 s ago, with no motion
    // of their own. The program carries a linked rider with the boat
    // between reports (read R49-27 (d), (e), 6.611).
    let now = Instant::now();
    let reported = now.checked_sub(Duration::from_secs(2)).unwrap();
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    let mut boat = testing::pet(8, 0);
    boat.race = 72;
    boat.pet_owner = None;
    let mut rider = testing::pet(5, 0);
    rider.pet_owner = None;
    let mut swimmer = testing::pet(6, 0);
    swimmer.pet_owner = None;
    testing::spawns(&mut online, vec![boat.clone(), rider, swimmer]);
    let at_report = WorldPosition::default();
    let mut carriers = Carriers::default();
    let mut updates = carriers.observe(
        &WorldEvent::Spawns(vec![boat]),
        GameDialect::Titanium,
        reported,
    );
    let sailing = WorldEvent::Position {
        spawn_id: 8,
        position: at_report,
        velocity: [20.0, 0.0, 0.0],
        forward: 0.0,
        turn: 0.0,
    };
    updates.extend(carriers.observe(&sailing, GameDialect::Titanium, reported));
    let standing = |spawn_id, x: f32| WorldEvent::Position {
        spawn_id,
        position: WorldPosition {
            x,
            y: 0.0,
            z: 8.0,
            heading: 0.0,
        },
        velocity: [0.0; 3],
        forward: 0.0,
        turn: 0.0,
    };
    testing::news_at(
        &mut online,
        [
            sailing,
            WorldEvent::Carriers(updates),
            standing(5, 3.0),
            standing(6, 60.0),
        ],
        reported,
    );
    // The deck, 5 up, from x -20 to 20 in the world at the report,
    // over the sea floor.
    let deck = |x: f32| {
        let low = eq_client_core::render_position(WorldPosition {
            x: x - 20.0,
            y: -20.0,
            z: 5.0,
            heading: 0.0,
        });
        let high = eq_client_core::render_position(WorldPosition {
            x: x + 20.0,
            y: 20.0,
            z: 5.0,
            heading: 0.0,
        });
        [
            [low, [high[0], 5.0, low[2]], high],
            [low, high, [low[0], 5.0, high[2]]],
        ]
    };
    let mut collision = CollisionWorld::new([[
        [-500.0, -30.0, -500.0],
        [0.0, -30.0, 500.0],
        [500.0, -30.0, -500.0],
    ]])
    .unwrap();
    collision.set_spawn_obstacles(vec![(
        8,
        std::sync::Arc::new(CollisionMesh::new(deck(0.0)).unwrap()),
    )]);
    let mut app = App::new();
    app.insert_resource(crate::real_clock::TestNow(now))
        .insert_resource(online)
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()))
        .insert_resource(super::super::Collision(Some(collision)))
        .init_resource::<Time>()
        .add_systems(Update, interpolate);
    let entity = |app: &mut App, id| {
        app.world_mut()
            .spawn((RemoteEntity::new(id, Some(3.0), 6.0), Transform::default()))
            .id()
    };
    let (on_deck, off_side) = (entity(&mut app, 5), entity(&mut app, 6));
    let drawn = |app: &App, entity| {
        let at = app.world().get::<Transform>(entity).unwrap().translation;
        eq_client_core::world_position(at.to_array(), 0.0)
    };
    app.update();
    // The boat's next report puts it 40 on; the rider has no new one.
    let sailed = WorldEvent::Position {
        spawn_id: 8,
        position: WorldPosition {
            x: 40.0,
            heading: 16.0,
            ..at_report
        },
        velocity: [20.0, 0.0, 0.0],
        forward: 0.0,
        turn: 0.0,
    };
    let updates = carriers.observe(&sailed, GameDialect::Titanium, now);
    testing::news_at(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [sailed, WorldEvent::Carriers(updates)],
        now,
    );
    app.update();
    // Where the boat has carried the rider's point on its deck.
    let pose = carriers.latest(8).unwrap().pose(now);
    assert!(pose.x > 30.0, "{pose:?}");
    let local = carrier_local(
        at_report,
        WorldPosition {
            x: 3.0,
            y: 0.0,
            z: 8.0,
            heading: 0.0,
        },
    );
    let carried = carrier_world(pose, local);
    let rider = drawn(&app, on_deck);
    assert!(
        (rider.x - carried.x).abs() < 0.5 && (rider.y - carried.y).abs() < 0.5,
        "{rider:?} against {carried:?}"
    );
    // Off the side, nothing carries it.
    let swimmer = drawn(&app, off_side);
    assert!((swimmer.x - 60.0).abs() < 0.01, "{swimmer:?}");
    // The boat is gone: the rider goes on in the world from where it
    // last had it, and is not carried further.
    testing::news_at(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Carriers(carriers.observe(
            &WorldEvent::Despawn(8),
            GameDialect::Titanium,
            now,
        ))],
        now,
    );
    app.update();
    let left = drawn(&app, on_deck);
    app.insert_resource(crate::real_clock::TestNow(now + Duration::from_millis(50)));
    app.update();
    let still = drawn(&app, on_deck);
    assert!(
        (left.x - still.x).abs() < 0.01 && left.x > 30.0,
        "{left:?} then {still:?}"
    );
}

/// A standing jump as a second client saw it on the local server on 12-01
/// (reported 3.2 over the floor rising 26.2 a second, 0.3 s later 4.3 over
/// it falling 14.1 a second, and on the floor 0.82 s after that), drawn at
/// 60 frames a second for a spawn in this fly mode: how far over the floor
/// its soles are drawn each frame.
fn watched_jump(fly_mode: eq_client_core::outfit::FlyMode) -> Vec<f32> {
    use eq_client_core::{WorldEvent, WorldPosition};
    use std::time::Duration;
    let corner = |x: f32, z: f32| [x, 0.0, z];
    let floor = eq_client_core::movement::CollisionWorld::new([
        [
            corner(-50.0, -50.0),
            corner(50.0, 50.0),
            corner(50.0, -50.0),
        ],
        [
            corner(-50.0, -50.0),
            corner(-50.0, 50.0),
            corner(50.0, 50.0),
        ],
    ])
    .unwrap();
    let mut jumper = testing::pet(5, 0);
    jumper.pet_owner = None;
    jumper.kind = SpawnKind::Player;
    jumper.race = 1;
    jumper.size = 6.0;
    jumper.appearance.fly_mode = fly_mode;
    let feet = eq_client_core::drawn_feet_offset(jumper.size * 0.2);
    jumper.position.z = feet;
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    testing::spawns(&mut online, vec![jumper]);
    let mut app = App::new();
    app.insert_resource(online)
        .insert_resource(super::super::Collision(Some(floor)))
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()))
        .init_resource::<Time>()
        .add_systems(Update, interpolate);
    let entity = app
        .world_mut()
        .spawn((RemoteEntity::new(5, Some(feet), 6.0), Transform::default()))
        .id();
    let mut reports = [
        (30_u16, 3.2_f32, 26.2_f32),
        (48, 4.3, -14.1),
        (97, 0.0, 0.0),
    ]
    .into_iter()
    .peekable();
    let mut heights = Vec::new();
    for frame in 0..120_u16 {
        if let Some((_, height, speed)) = reports.next_if(|report| report.0 == frame) {
            testing::news(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                [WorldEvent::Position {
                    spawn_id: 5,
                    position: WorldPosition {
                        z: feet + height,
                        ..WorldPosition::default()
                    },
                    velocity: [0.0, 0.0, speed],
                    forward: 0.0,
                    turn: 0.0,
                }],
            );
        }
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(1.0 / 60.0));
        app.update();
        heights.push(app.world().get::<Transform>(entity).unwrap().translation.y - feet);
    }
    heights
}

#[test]
fn another_players_jump_is_drawn_up_and_down_between_its_reports() {
    use eq_client_core::outfit::FlyMode;
    let heights = watched_jump(FlyMode::Off);
    assert!(heights[..30].iter().all(|height| height.abs() < 1e-3));
    // After the first report in the air it goes on up and over, and is
    // not back on the floor when the second comes.
    let up = &heights[36..48];
    let top = up.iter().copied().fold(0.0_f32, f32::max);
    assert!(top > 4.5 && top < 6.5, "{up:?}");
    assert!(up.iter().all(|height| *height > 3.0), "{up:?}");
    // After the second it comes down onto the floor and stands there, so
    // the report from the floor has nothing to move.
    let down = &heights[54..];
    assert!(
        down.windows(2).all(|pair| pair[1] <= pair[0] + 1e-4),
        "{down:?}"
    );
    assert!(
        heights[66..].iter().all(|height| height.abs() < 1e-3),
        "{down:?}"
    );
    // One the server keeps out of gravity is drawn as before: it hangs
    // where the second report put it until the next.
    let hung = watched_jump(FlyMode::Levitating);
    assert!(
        hung[60..97].iter().all(|height| (height - 4.3).abs() < 0.3),
        "{hung:?}"
    );
}

#[test]
fn a_chasing_npc_runs_on_carried_input_when_the_report_has_no_horizontal_speed() {
    check_chase(2, [0.0; 3]);
}

#[test]
fn a_chasing_npc_runs_with_tiny_horizontal_deltas_and_on_the_old_controller_for_race_403() {
    check_chase(2, [0.01, 0.0, 0.0]);
    check_chase(403, [0.0; 3]);
}

fn check_chase(race: u32, velocity: [f32; 3]) {
    use bevy::ecs::system::RunSystemOnce;
    use eq_client_assets::ui::InstalledClient;
    use eq_client_core::{GameDialect, WorldEvent, WorldPosition, outfit::FlyMode};
    use std::time::{Duration, Instant};

    let mut online = OnlineState::new(true);
    testing::generation(&mut online, GameDialect::Titanium);
    testing::admit(&mut online, 1, testing::player(7));
    let mut npc = testing::pet(5, 0);
    npc.pet_owner = None;
    npc.race = race;
    npc.gender = 0;
    npc.size = 7.0;
    npc.appearance.fly_mode = FlyMode::Off;
    npc.walk_speed = 0.45;
    npc.run_speed = 1.25;
    testing::spawns(&mut online, vec![npc]);
    let reported = Instant::now();
    testing::news_at(
        &mut online,
        [WorldEvent::Position {
            spawn_id: 5,
            position: WorldPosition {
                heading: 128.0,
                ..default()
            },
            velocity,
            forward: 1.25,
            turn: 0.0,
        }],
        reported,
    );

    let mut world = World::new();
    world.insert_resource(online);
    world.insert_resource(ViewerSettings(crate::ViewerConfig {
        installed_client: InstalledClient::Titanium,
        ..default()
    }));
    world.init_resource::<Time>();
    world.init_resource::<crate::spellbook::SpellNames>();
    character::testing::stores(&mut world);
    let asset = CharacterAsset::testing_animations(&["L01", "L02"]);
    assert!(asset.clip_moves_body("L01") && asset.clip_moves_body("L02"));
    let prepared = character::testing::prepared_from(&mut world, asset);
    let root = character::testing::drawn(&mut world, &prepared);
    world
        .entity_mut(root)
        .insert(RemoteEntity::new(5, None, 7.0));

    // Draw one second into a chase, then advance from the same report.
    // A missing walk track must not be what selected the run.
    let mut positions = Vec::new();
    for millis in [1000, 1050] {
        world.insert_resource(crate::real_clock::TestNow(
            reported + Duration::from_millis(millis),
        ));
        world
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(50));
        world.run_system_once(interpolate).unwrap();
        world.run_system_once(character::animate).unwrap();
        let carried = world
            .get::<RemoteEntity>(root)
            .unwrap()
            .carried_velocity(reported)
            .unwrap();
        assert!((28.0..30.0).contains(&carried[0].hypot(carried[1])));
        let spawn = world.resource::<OnlineState>().world().spawn(5).unwrap();
        assert_eq!(
            spawn.state.velocity.map(f32::to_bits),
            velocity.map(f32::to_bits)
        );
        assert!((spawn.state.forward - 1.25).abs() < f32::EPSILON);
        positions.push(world.get::<Transform>(root).unwrap().translation);
        assert_eq!(character::testing::clip(&world, root), "L02");
    }
    assert!((1.4..1.5).contains(&positions[0].distance(positions[1])));
    assert!((character::testing::elapsed(&world, root) - 0.05).abs() < 0.0001);
}
