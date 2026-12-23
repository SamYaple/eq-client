use super::*;

#[test]
fn every_pose_of_a_model_stays_inside_its_box() {
    let asset = CharacterAsset::testing();
    let bounds = posed_bounds(&asset);
    let (min, max) = (Vec3::from(bounds.min()), Vec3::from(bounds.max()));
    let mut poses = 0;
    for code in asset.animation_codes() {
        let length = asset.clip_seconds(code).unwrap_or_default();
        // Between the box's own samples too.
        for step in 0..=40_u8 {
            let seconds = length * f32::from(step) / 40.0;
            for pose in asset.pose(code, seconds) {
                for position in pose.positions {
                    let position = Vec3::from(position);
                    assert!(
                        position.cmpge(min).all() && position.cmple(max).all(),
                        "{code} at {seconds}: {position} outside {min}..{max}"
                    );
                }
            }
            poses += 1;
        }
    }
    assert!(poses > 40, "the testing model has clips");
    // Its lying clip moves it three units: a box from the base pose alone
    // would leave it out.
    assert!(max.x >= 3.0);
    // Drawn parts keep the box rather than Bevy's.
    let mut world = World::new();
    testing::stores(&mut world);
    let prepared = testing::prepared(&mut world);
    let root = testing::drawn(&mut world, &prepared);
    let part = world.get::<AnimatedCharacter>(root).unwrap().parts[0].entity;
    assert_eq!(world.get::<Aabb>(part).copied(), Some(bounds));
    assert!(world.get::<NoAutoAabb>(part).is_some());
}

#[test]
fn a_model_is_skinned_once_and_its_instances_share_its_meshes() {
    let mut world = World::new();
    testing::stores(&mut world);
    let prepared = testing::prepared(&mut world);
    let first = testing::drawn(&mut world, &prepared);
    let second = testing::drawn(&mut world, &prepared);
    let parts = |world: &mut World, root: Entity| {
        let character = world.get::<AnimatedCharacter>(root).unwrap();
        let joints = character.joints.clone();
        let parts: Vec<_> = character.parts.iter().map(|part| part.entity).collect();
        let meshes: Vec<_> = parts
            .iter()
            .map(|part| world.get::<Mesh3d>(*part).unwrap().0.clone())
            .collect();
        let skinned = world.get::<SkinnedMesh>(parts[0]).unwrap().joints.clone();
        (joints, meshes, skinned)
    };
    let (first_joints, first_meshes, first_skin) = parts(&mut world, first);
    let (second_joints, second_meshes, _) = parts(&mut world, second);
    // One mesh per piece, shared; each instance has joints of its own.
    assert_eq!(first_meshes, second_meshes);
    assert_eq!(world.resource::<Assets<Mesh>>().len(), 1);
    assert_eq!(first_joints.len(), 2);
    assert_eq!(first_skin, first_joints);
    assert!(
        first_joints
            .iter()
            .all(|joint| !second_joints.contains(joint))
    );
    // The mesh holds its vertices bone-local, each with its bone at full
    // weight, and the bounds the joints carry it within.
    let meshes = world.resource::<Assets<Mesh>>();
    let mesh = meshes.get(&first_meshes[0]).unwrap();
    let Some(VertexAttributeValues::Uint16x4(joints)) = mesh.attribute(Mesh::ATTRIBUTE_JOINT_INDEX)
    else {
        panic!("no joint indices");
    };
    assert_eq!(joints, &vec![[1, 0, 0, 0]; 3]);
    let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        panic!("no positions");
    };
    assert_eq!(positions[2], [0.0, 1.0, 0.0]);
    assert!(mesh.skinned_mesh_bounds().is_some());
}

#[test]
fn animation_moves_the_joints_and_leaves_the_meshes_alone() {
    let mut app = crate::testing::app();
    testing::stores(app.world_mut());
    app.init_resource::<Time>().add_systems(Update, animate);
    let prepared = testing::prepared(app.world_mut());
    let root = testing::drawn(app.world_mut(), &prepared);
    let (joint, handle) = {
        let world = app.world();
        let character = world.get::<AnimatedCharacter>(root).unwrap();
        let part = character.parts[0].entity;
        (
            character.joints[1],
            world.get::<Mesh3d>(part).unwrap().0.clone(),
        )
    };
    let positions = |app: &App| {
        app.world()
            .resource::<Assets<Mesh>>()
            .get(&handle)
            .unwrap()
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .and_then(VertexAttributeValues::as_float3)
            .unwrap()
            .to_vec()
    };
    let before = positions(&app);
    let rest = *app.world().get::<Transform>(joint).unwrap();
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_millis(100));
    app.update();
    // The stance turns the bone a tenth of its quarter turn in its first
    // tenth of a second; the mesh keeps its vertices as they were.
    let turned = *app.world().get::<Transform>(joint).unwrap();
    assert!(turned.rotation.angle_between(rest.rotation) > 0.1);
    assert_eq!(turned.translation, rest.translation);
    assert_eq!(positions(&app), before);
}

#[test]
fn another_spawn_walks_by_its_report_and_the_player_by_its_drawn_motion() {
    use crate::online::OnlineState;
    use eq_client_core::WorldEvent;
    use eq_client_state::online::testing as session;
    use std::time::Duration;

    let mut app = crate::testing::app();
    testing::stores(app.world_mut());
    app.add_systems(Update, animate);
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        session::admit(&mut online, 1, session::player(7));
        session::spawns(&mut online, vec![session::pet(5, 7)]);
    }
    let prepared = testing::prepared(app.world_mut());
    let other = testing::drawn(app.world_mut(), &prepared);
    app.world_mut()
        .entity_mut(other)
        .insert(crate::entities::RemoteEntity::new(5, None, 6.0));
    let own = testing::drawn(app.world_mut(), &prepared);
    app.world_mut().entity_mut(own).insert(crate::scene::Player);
    // Each frame carries both roots 5 units, as a boat or a lift would.
    let frame = |app: &mut App, carry: bool| {
        if carry {
            for root in [other, own] {
                app.world_mut()
                    .get_mut::<Transform>(root)
                    .unwrap()
                    .translation
                    .x += 5.0;
            }
        }
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(100));
        app.update();
    };
    let clip = |app: &App, root| app.world().get::<AnimatedCharacter>(root).unwrap().clip.0;
    let walking = |clip: &str| matches!(clip, "L01" | "L02");
    frame(&mut app, false);
    for _ in 0..3 {
        frame(&mut app, true);
    }
    // The other spawn reports no motion of its own, so it stands while
    // carried; the player still goes by its drawn motion (#536).
    assert_eq!(clip(&app, other), STANDING_CLIP);
    assert!(walking(clip(&app, own)), "{}", clip(&app, own));
    // Forward input in its report walks it, drawn still or not.
    session::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Position {
            spawn_id: 5,
            position: eq_client_core::WorldPosition::default(),
            velocity: [0.0; 3],
            forward: 0.7,
            turn: 0.0,
        }],
    );
    for _ in 0..3 {
        frame(&mut app, false);
    }
    assert!(walking(clip(&app, other)), "{}", clip(&app, other));
    assert_eq!(clip(&app, own), STANDING_CLIP);
}

#[test]
fn received_swings_sample_at_their_rate_return_to_idle_and_yield_to_death() {
    use crate::online::OnlineState;
    use eq_client_core::{Death, WorldEvent, combat::Animation};
    use eq_client_state::online::testing as session;
    use std::time::{Duration, Instant};

    let mut app = crate::testing::app();
    testing::stores(app.world_mut());
    app.add_systems(Update, animate);
    session::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        1,
        session::player(7),
    );
    // The newer controller starts a swing over that comes again.
    let newer = CharacterAsset::testing().testing_root_bone();
    let prepared = testing::prepared_from(app.world_mut(), newer);
    let root = testing::drawn(app.world_mut(), &prepared);
    app.world_mut()
        .entity_mut(root)
        .insert(crate::scene::Player);
    let advance = |app: &mut App, delta| {
        app.world_mut().resource_mut::<Time>().advance_by(delta);
        app.update();
    };
    let frame = |app: &mut App| advance(app, Duration::from_millis(100));
    let swing = |app: &mut App, speed| {
        session::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [WorldEvent::Animation(Animation {
                spawn_id: 7,
                action: 5,
                speed,
            })],
        );
    };
    // The clip it shows and, once the clip before it has faded out, the
    // pose drawn: `at` seconds into the clip.
    let pose_is = |app: &App, (clip, held): (&str, bool), at| {
        let world = app.world();
        let character = world.get::<AnimatedCharacter>(root).unwrap();
        assert_eq!(character.clip, (clip, held));
        if character.fade.is_some() {
            return;
        }
        let expected = character.asset.joints(clip, at, !held)[1];
        let joint = world.get::<Transform>(character.joints[1]).unwrap();
        assert!(joint.to_matrix().abs_diff_eq(expected, 0.0001));
    };
    let fade = |app: &App| app.world().get::<AnimatedCharacter>(root).unwrap().fade;

    frame(&mut app);
    for (speed, at) in [(0.5, 0.05), (2.0, 0.2), (0.0, 0.1)] {
        swing(&mut app, speed);
        frame(&mut app);
        pose_is(&app, ("C05", true), 0.0);
        frame(&mut app);
        // The first swing has faded in over the stance by now; the later
        // ones start the clip already showing again, with nothing to fade.
        assert_eq!(fade(&app), None);
        pose_is(&app, ("C05", true), at);
    }

    swing(&mut app, 2.0);
    for _ in 0..4 {
        frame(&mut app);
    }
    pose_is(&app, (STANDING_CLIP, false), 0.0);
    // The stance fades in over the swing's last frame, held where it was
    // drawn.
    let leaving = fade(&app).unwrap();
    assert_eq!((leaving.clip, leaving.rate), (("C05", true), 0.0));
    assert!((leaving.over - 0.175).abs() < 1e-6);

    // The previous frame just sampled idle. At 120 Hz the 19.6 ms
    // swing would be over before the next scheduled 30 Hz pose.
    let fast_frame = |app: &mut App| advance(app, Duration::from_micros(8_334));
    swing(&mut app, 25.5);
    for _ in 0..3 {
        fast_frame(&mut app);
        pose_is(&app, ("C05", true), 0.0);
    }
    fast_frame(&mut app);
    pose_is(&app, (STANDING_CLIP, false), 0.0);

    swing(&mut app, 0.5);
    fast_frame(&mut app);
    pose_is(&app, ("C05", true), 0.0);
    session::news_at(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Death(Death {
            spawn_id: 7,
            killer_id: 0,
            corpse_id: 7,
            bind_zone_id: 0,
            corpse_name: None,
        })],
        Instant::now().checked_sub(Duration::from_secs(2)).unwrap(),
    );
    fast_frame(&mut app);
    pose_is(&app, DEATH, 2.0);
    frame(&mut app);
    assert_eq!(fade(&app), None);
    pose_is(&app, DEATH, 2.0);
}

#[test]
fn a_skin_that_does_not_fit_its_mesh_is_refused() {
    fn skin(bones: &[usize]) -> eq_client_assets::characters::SkinBind<'_> {
        eq_client_assets::characters::SkinBind {
            positions: &[[0.0; 3]; 3],
            normals: &[],
            bones,
            influences: None,
        }
    }
    let mut meshes = Assets::<Mesh>::default();
    let mut mesh = Mesh::new(
        bevy::mesh::PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0_f32; 3]; 3]);
    let handle = meshes.add(mesh);
    // A bone past what a joint index holds, or too few bones, is refused.
    assert!(bind(&mut meshes.get_mut(&handle).unwrap(), skin(&[0, 70_000, 1])).is_none());
    assert!(bind(&mut meshes.get_mut(&handle).unwrap(), skin(&[0, 1])).is_none());
    assert!(bind(&mut meshes.get_mut(&handle).unwrap(), skin(&[0, 1, 1])).is_some());
}

#[test]
fn a_corpse_falls_from_its_death_or_lies_in_the_death_clips_last_frame() {
    use eq_client_core::PostureState;
    let swing = Gesture {
        clip: "C05",
        at: 0.1,
    };
    // One that arrived dead lies; one seen dying falls from its death.
    let now = std::time::Instant::now();
    let arrived = Corpse::default().lying(now);
    let (clip, pinned) = chosen_clip(
        Some(arrived),
        Some(PostureState::Standing),
        true,
        Some(swing),
        None,
    );
    assert_eq!(clip, ("D05", true));
    assert!(pinned.is_some_and(|seconds| seconds > 1000.0));
    let seen = Corpse {
        fell: now.checked_sub(std::time::Duration::from_millis(400)),
        ..Corpse::default()
    };
    assert_eq!(
        chosen_clip(Some(seen.lying(now)), None, false, None, None),
        (("D05", true), Some(0.4))
    );
    assert_eq!(
        chosen_clip(None, Some(PostureState::Sitting), false, None, None),
        (("P02", true), None)
    );
}

#[test]
fn a_body_lies_as_far_as_the_death_clips_last_frame_lays_it() {
    let mut world = World::new();
    testing::stores(&mut world);
    let prepared = testing::prepared(&mut world);
    // The test model falls back: its last frame lays it two to four
    // behind its soles, so it lies four behind them.
    let length = prepared.lying().unwrap();
    assert!((length + 4.0).abs() < 1e-4, "{length}");
}

/// The test model drawn under a root placed and turned on the floor,
/// with `lie` laying it, and the model's upright hang.
fn lain() -> (App, Entity, Transform) {
    let mut app = App::new();
    testing::stores(app.world_mut());
    app.init_resource::<eq_client_state::options::OptionsState>()
        .add_systems(Update, lie);
    let prepared = testing::prepared(app.world_mut());
    let root = testing::drawn(app.world_mut(), &prepared);
    app.world_mut().entity_mut(root).insert(
        Transform::from_xyz(4.0, 2.0, 7.0)
            .with_rotation(Quat::from_rotation_y(0.9))
            .with_scale(Vec3::splat(0.7)),
    );
    let model = app.world().get::<AnimatedCharacter>(root).unwrap().model;
    let upright = *app.world().get::<Transform>(model).unwrap();
    (app, root, upright)
}

/// The model's hang once `lie` has laid a corpse that fell then.
fn laid(app: &mut App, root: Entity, corpse: Corpse) -> Transform {
    app.world_mut().entity_mut(root).insert(corpse);
    app.update();
    let model = app.world().get::<AnimatedCharacter>(root).unwrap().model;
    *app.world().get::<Transform>(model).unwrap()
}

#[test]
fn a_corpse_seen_dying_leans_into_the_floor_as_it_falls() {
    use std::time::{Duration, Instant};
    let (mut app, root, upright) = lain();
    let tilt = eq_client_core::Tilt {
        pitch: -0.3,
        roll: 0.2,
    };
    let fell = |ago: u64| Corpse {
        fell: Instant::now().checked_sub(Duration::from_millis(ago)),
        length: Some(-4.0),
        tilt: Some(tilt),
    };
    let lean = |hung: Transform| hung.rotation * upright.rotation.inverse();
    // Just fallen it stands upright, half way through the one-second
    // death clip it leans half way, and once it lies it leans all the
    // way, as one that arrived dead does from its first frame.
    let now = lean(laid(&mut app, root, fell(0)));
    assert!(now.angle_between(Quat::IDENTITY) < 0.01, "{now}");
    let half = lean(laid(&mut app, root, fell(500)));
    assert!(
        half.angle_between(tilt.share(0.5).rotation()) < 0.02,
        "{half}"
    );
    for corpse in [
        fell(1000),
        Corpse {
            fell: None,
            ..fell(0)
        },
    ] {
        let hung = laid(&mut app, root, corpse);
        assert!(lean(hung).angle_between(tilt.rotation()) < 1e-3);
        // Its resting base stays at the same pivot as its standing soles.
        let character = app.world().get::<AnimatedCharacter>(root).unwrap();
        let soles = Vec3::Y * character.soles;
        let posed = character.asset.joints(DEATH.0, 1.0e6, false);
        let resting = Vec3::Y * character.asset.bottom(&posed).unwrap().y;
        assert!((hung.transform_point(resting) - upright.transform_point(soles)).length() < 1e-5);
    }
    // A model without a death clip, or without a floor found, stays
    // upright.
    for corpse in [
        Corpse {
            tilt: None,
            ..fell(1000)
        },
        Corpse::default(),
    ] {
        assert_eq!(laid(&mut app, root, corpse), upright);
    }
}

#[test]
fn with_the_setting_off_a_corpse_lies_level_as_before() {
    use eq_client_core::qol::Fix;
    let (mut app, root, upright) = lain();
    let corpse = Corpse {
        fell: None,
        length: Some(-4.0),
        tilt: Some(eq_client_core::Tilt {
            pitch: -0.3,
            roll: 0.2,
        }),
    };
    assert_ne!(laid(&mut app, root, corpse), upright);
    app.world_mut()
        .resource_mut::<eq_client_state::options::OptionsState>()
        .options
        .qol
        .set(Fix::CorpsesAlongGround, false);
    let level = laid(&mut app, root, corpse);
    assert_eq!(level.rotation, upright.rotation);
    assert_eq!(level.scale, upright.scale);
    assert_eq!(level.translation, upright.translation + Vec3::Y);
}

#[test]
fn on_flat_ground_a_corpse_lying_along_it_logs_the_same_soles() {
    use eq_client_core::qol::Fix;
    let (mut app, root, upright) = lain();
    let corners = [
        [-50.0, 2.0, -50.0],
        [50.0, 2.0, -50.0],
        [50.0, 2.0, 50.0],
        [-50.0, 2.0, 50.0],
    ];
    let floor = eq_client_core::movement::CollisionWorld::new([
        [corners[0], corners[2], corners[1]],
        [corners[0], corners[3], corners[2]],
    ])
    .unwrap();
    // Its soles hang at the root, on the floor, as `interpolate` finds
    // its tilt there.
    let placed = *app.world().get::<Transform>(root).unwrap();
    let length = -4.0 * 0.7;
    let tilt = eq_client_core::corpse_tilt(&floor, placed.translation, 0.9, length, 6.0);
    assert!(tilt.upright(), "{tilt:?}");
    let corpse = Corpse {
        fell: None,
        length: Some(length),
        tilt: Some(tilt),
    };
    let line = |app: &mut App, on: bool| {
        app.world_mut()
            .resource_mut::<eq_client_state::options::OptionsState>()
            .options
            .qol
            .set(Fix::CorpsesAlongGround, on);
        let hung = laid(app, root, corpse);
        assert_eq!(hung.rotation, upright.rotation);
        assert_eq!(hung.scale, upright.scale);
        assert_eq!(hung.translation, upright.translation + Vec3::Y);
        let asset = &app.world().get::<AnimatedCharacter>(root).unwrap().asset;
        let posed = asset.joints(DEATH.0, 1.0e6, false);
        let model = GlobalTransform::from(placed).mul_transform(hung);
        let soles = DrawnSoles::of(asset, &model, &posed, Some(&floor), 3.75).unwrap();
        let surface = soles.floor.unwrap();
        assert!((surface - 2.0).abs() < 0.001);
        assert!((soles.height - 2.0).abs() < 0.001);
        assert!((soles.height - surface).abs() < 0.001);
        soles.to_string()
    };
    // Both settings must agree even when roundoff formats as negative zero.
    let off = line(&mut app, false);
    assert_eq!(line(&mut app, true), off);
}

#[test]
fn a_moving_character_walks_or_runs_in_the_clip_that_moves_its_body() {
    let full = |clip: &str| clip != "missing";
    // Its pace picks the walk or the run.
    assert_eq!(paced_clip(("L01", false), false, full), ("L01", false));
    assert_eq!(paced_clip(("L01", false), true, full), ("L02", false));
    // A clip moving only the root gives way to the other, as a gnoll's
    // walk to its run.
    let root_walk = |clip: &str| clip != "L01";
    assert_eq!(paced_clip(("L01", false), false, root_walk), ("L02", false));
    let root_run = |clip: &str| clip != "L02";
    assert_eq!(paced_clip(("L01", false), true, root_run), ("L01", false));
    // A model with neither shows what it chose.
    let neither = |_: &str| false;
    assert_eq!(paced_clip(("L01", false), true, neither), ("L02", false));
    // A ducking walk with only the root's track ducks in place.
    assert_eq!(paced_clip(("L06", false), false, neither), ("L08", true));
    assert_eq!(paced_clip(("L06", false), true, full), ("L06", false));
    // Standing and the other clips are left as they are.
    assert_eq!(paced_clip(("P01", false), true, neither), ("P01", false));
    assert_eq!(paced_clip(("C05", true), true, full), ("C05", true));
}

/// Two reports of boat `id` from the network's carrier tracker, the
/// second a later position report of the same spawn.
fn boat_reports(
    id: u16,
) -> (
    eq_client_core::movement::CarrierSample,
    eq_client_core::movement::CarrierSample,
) {
    use eq_client_core::{SpawnKind, SpawnState, WorldEvent};
    let mut carriers = eq_client_core::movement::Carriers::default();
    let start = std::time::Instant::now();
    carriers.observe(
        &WorldEvent::Spawns(vec![SpawnState {
            body_type: None,
            spawn_id: id,
            race: 72,
            kind: SpawnKind::Npc,
            position: eq_client_core::WorldPosition::default(),
            class: None,
            name: String::new(),
            gender: 2,
            velocity: [0.0; 3],
            forward: 0.0,
            walk_speed: 0.0,
            run_speed: 0.0,
            size: 1.0,
            invisible: false,
            appearance: eq_client_core::outfit::Appearance::default(),
            level: 1,
            listing: eq_client_core::listing::Listing::default(),
            pet_owner: None,
            hp_percent: None,
            posture: None,
            name_parts: eq_client_core::names::NameParts::default(),
        }]),
        eq_client_core::GameDialect::Titanium,
        start,
    );
    let first = carriers.latest(id).unwrap().sample();
    carriers.observe(
        &WorldEvent::Position {
            spawn_id: id,
            position: eq_client_core::WorldPosition {
                x: 5.0,
                ..eq_client_core::WorldPosition::default()
            },
            velocity: [0.0; 3],
            forward: 0.0,
            turn: 0.0,
        },
        eq_client_core::GameDialect::Titanium,
        start + std::time::Duration::from_millis(250),
    );
    (first, carriers.latest(id).unwrap().sample())
}

/// Another spawn's report with `velocity` and `forward` input.
fn report(velocity: [f32; 3], forward: f32) -> eq_client_core::SpawnState {
    eq_client_core::SpawnState {
        body_type: None,
        spawn_id: 9,
        race: 1,
        kind: eq_client_core::SpawnKind::Player,
        position: eq_client_core::WorldPosition::default(),
        class: None,
        name: String::new(),
        gender: 0,
        velocity,
        forward,
        walk_speed: 0.0,
        run_speed: 0.0,
        size: 6.0,
        invisible: false,
        appearance: eq_client_core::outfit::Appearance::default(),
        level: 1,
        listing: eq_client_core::listing::Listing::default(),
        pet_owner: None,
        hp_percent: None,
        posture: None,
        name_parts: eq_client_core::names::NameParts::default(),
    }
}

#[test]
fn another_spawn_moves_by_its_report_not_by_where_it_is_drawn() {
    use super::Reported::{Airborne, Moving, Still};
    use super::reported;
    let reported = |state: &eq_client_core::SpawnState| reported(state, None);
    // A rider standing on a moving ferry reports no motion of its own.
    assert_eq!(reported(&report([0.0; 3], 0.0)), Still);
    // Servers that send no deltas move their spawns on the input alone.
    assert_eq!(reported(&report([0.0; 3], 0.7)), Moving);
    assert_eq!(reported(&report([0.0; 3], -0.7)), Moving);
    // The program's 0.1 a tick, 2 units a second, in any direction.
    assert_eq!(reported(&report([1.5, 1.5, 0.0], 0.0)), Moving);
    assert_eq!(reported(&report([1.4, 1.4, 0.0], 0.0)), Still);
    assert_eq!(reported(&report([1.4, 0.0, 1.5], 0.0)), Moving);
    // Still across (under 0.001 a tick): the standing jump at half the
    // strength, 0.675 a tick or 13.5 units a second, and the fall past
    // 2.25 a tick, 45 a second, down; idle in between.
    assert_eq!(reported(&report([0.0, 0.0, 1.9], 0.0)), Still);
    assert_eq!(reported(&report([0.0, 0.0, 13.0], 0.0)), Still);
    assert_eq!(reported(&report([0.0, 0.0, 13.5], 0.0)), Airborne("L04"));
    assert_eq!(reported(&report([0.0, 0.0001, 30.0], 0.0)), Airborne("L04"));
    assert_eq!(reported(&report([0.0, 0.0, -44.0], 0.0)), Still);
    assert_eq!(reported(&report([0.0, 0.0, -46.0], 0.0)), Airborne("L05"));
    // Moving across: the running jump at the full strength, 1.35 a tick or
    // 27 a second, and the fall past 3.2 a tick, 64 a second, down; the
    // walk or the run in between.
    assert_eq!(reported(&report([0.03, 0.0, -46.0], 0.0)), Moving);
    assert_eq!(reported(&report([0.03, 0.0, -65.0], 0.0)), Airborne("L05"));
    assert_eq!(reported(&report([29.0, 0.0, 26.0], 0.0)), Moving);
    assert_eq!(reported(&report([29.0, 0.0, 27.0], 0.0)), Airborne("L03"));
    assert_eq!(reported(&report([0.0, 0.0, 27.0], 0.7)), Airborne("L03"));
    let race_49 = eq_client_core::SpawnState {
        race: 0x31,
        ..report([0.0, 0.0, 30.0], 0.0)
    };
    assert_eq!(reported(&race_49), Airborne("L03"));
    assert_eq!(
        reported(&eq_client_core::SpawnState {
            velocity: [0.0, 0.0, -46.0],
            ..race_49
        }),
        Airborne("L05")
    );
    // In place of the walk or run only, and the stance where the model
    // lacks the clip.
    assert_eq!(in_the_air(("L02", false), "L04", |_| true), ("L04", true));
    assert_eq!(in_the_air(("L01", false), "L05", |_| true), ("L05", false));
    assert_eq!(
        in_the_air(("L01", false), "L04", |_| false),
        (STANDING_CLIP, false)
    );
    assert_eq!(in_the_air(("L08", true), "L04", |_| true), ("L08", true));
}

#[test]
fn a_rider_the_boat_carries_is_not_moving_but_one_walking_its_deck_is() {
    let pose = |x: f32, heading: f32| eq_client_core::WorldPosition {
        x,
        y: 0.0,
        z: 0.0,
        heading,
    };
    let on = |boat, pose, local: [f32; 3]| {
        let world = eq_client_core::movement::carrier_world(
            pose,
            eq_client_core::WorldPosition {
                x: local[0],
                y: local[1],
                z: local[2],
                heading: 0.0,
            },
        );
        Footing {
            at: Vec3::from_array(eq_client_core::render_position(world)),
            carrier: Some((boat, pose)),
            lift: None,
        }
    };
    let (first, later) = boat_reports(50);
    // Each boat report is a new sample of the same boat.
    assert_ne!(first, later);
    // The boat moves 5 and turns while the rider stands on its deck.
    let before = on(first, pose(0.0, 0.0), [3.0, 4.0, 2.0]);
    let still = on(later, pose(5.0, 20.0), [3.0, 4.0, 2.0]);
    assert!(before.at.distance_squared(still.at) > 1.0);
    assert!(moved(before, still) < 0.0001);
    // The rider walks one across the deck.
    let walked = on(later, pose(5.0, 20.0), [4.0, 4.0, 2.0]);
    assert!((moved(before, walked) - 1.0).abs() < 0.001);
    // Onto another boat, or off it, the world decides.
    let (other, _) = boat_reports(51);
    let across = on(other, pose(5.0, 20.0), [3.0, 4.0, 2.0]);
    assert!(moved(before, across) > 1.0);
    let off = Footing {
        carrier: None,
        ..still
    };
    assert!(moved(before, off) > 1.0);
}

#[test]
fn a_lift_rider_stands_when_carried_and_walks_across_the_deck() {
    let at = |lift, height| Footing {
        at: Vec3::new(3.0, height, 4.0),
        carrier: None,
        lift,
    };
    let before = at(Some(4), 50.0);
    for height in [45.0, 55.0] {
        let carried = at(Some(4), height);
        assert_eq!(moved(before, carried), 0.0);
        // Forward, back and strafe all keep their deck travel while
        // the lift rises or lowers beneath them.
        for step in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
            let walking = Footing {
                at: carried.at + step,
                ..carried
            };
            assert_eq!(moved(before, walking), 1.0);
        }
    }
    // First acquiring support, including a landing, does not mistake
    // the lift's vertical placement for a walk. Walking onto it does.
    let before = at(None, 45.0);
    let landed = at(Some(4), 50.0);
    assert_eq!(moved(before, landed), 0.0);
    assert_eq!(
        moved(
            before,
            Footing {
                at: landed.at + Vec3::X,
                ..landed
            }
        ),
        1.0
    );
    // A genuine fall has no supporting lift, including the first step
    // off a deck. Changing lifts also retains world travel.
    let falling = at(None, 45.0);
    assert_eq!(moved(at(None, 50.0), falling), 25.0);
    assert_eq!(moved(at(Some(4), 50.0), falling), 25.0);
    assert_eq!(moved(at(Some(4), 50.0), at(Some(5), 45.0)), 25.0);
}

#[test]
fn the_servers_animation_numbers_play_eqemus_documented_clips() {
    assert_eq!(action_clip(5), Some("C05"));
    assert_eq!(action_clip(8), Some("C08"));
    assert_eq!(action_clip(43), Some("T05"));
    assert_eq!(action_clip(1), Some("C01"));
    assert_eq!(action_clip(16), Some("D05"));
    assert_eq!(action_clip(26), Some("O01"));
    assert_eq!(action_clip(48), Some("S06"));
    assert_eq!(action_clip(71), Some("P08"));
    assert_eq!(action_clip(73), Some("O03"));
    for none in [0, 74, 76, u16::MAX] {
        assert_eq!(action_clip(none), None, "{none}");
    }
    // The postures this module plays agree with the table.
    for (action, posture) in [(32, "P01"), (33, "P02"), (36, "P05"), (17, "L01")] {
        assert_eq!(action_clip(action), Some(posture));
    }
}

#[test]
fn a_model_lacking_an_attack_or_gesture_plays_the_lowest_of_its_kind_it_has() {
    // A model like the Qeynos Hills gnoll's: C05, C09 and C10 its only
    // attacks, and T06 its only casting gesture.
    let gnoll = |clip: &str| ["C05", "C09", "C10", "D02", "P01", "T06"].contains(&clip);
    // Its own hand-to-hand swing, kick and bash stand in with its lowest
    // attack; the attacks it has play as they are.
    for action in [8, 1, 7, 5] {
        assert_eq!(played_clip(action, gnoll), Some("C05"), "{action}");
    }
    assert_eq!(played_clip(9, gnoll), Some("C09"));
    // Every casting gesture plays the one it has.
    for action in [42, 43, 44] {
        assert_eq!(played_clip(action, gnoll), Some("T06"), "{action}");
    }
    // Anything else it lacks, a monk's attack included, plays nothing,
    // and what it has plays.
    for action in [12, 27, 33, 39, 46, 74] {
        assert_eq!(played_clip(action, gnoll), None, "{action}");
    }
    assert_eq!(played_clip(13, gnoll), Some("D02"));
    // The lowest-numbered of a kind stands in.
    let clawed = |clip: &str| ["C02", "C03", "T05", "T06"].contains(&clip);
    assert_eq!(played_clip(8, clawed), Some("C02"));
    assert_eq!(played_clip(42, clawed), Some("T05"));
    // A model with every clip plays the table's.
    assert_eq!(played_clip(8, |_| true), Some("C08"));
    assert_eq!(played_clip(44, |_| true), Some("T06"));
    // One with no attack or gesture at all plays nothing for them.
    assert_eq!(played_clip(8, |clip| clip == "P01"), None);
    assert_eq!(played_clip(43, |clip| clip == "P01"), None);
}

#[test]
fn a_swing_plays_once_over_the_stance_and_walk_but_not_over_a_posture() {
    use eq_client_core::PostureState;
    let swing = Some(Gesture {
        clip: "C05",
        at: 0.25,
    });
    for moving in [false, true] {
        assert_eq!(
            chosen_clip(None, Some(PostureState::Standing), moving, swing, None),
            (("C05", true), Some(0.25))
        );
    }
    assert_eq!(
        chosen_clip(None, None, true, swing, None),
        (("C05", true), Some(0.25))
    );
    for (posture, shown) in [
        (PostureState::Sitting, ("P02", true)),
        (PostureState::Lying, ("D05", true)),
        (PostureState::Looting, ("P05", true)),
        (PostureState::Bandaging, ("P05", true)),
        (PostureState::Ducking, ("L08", true)),
    ] {
        assert_eq!(
            chosen_clip(None, Some(posture), false, swing, None),
            (shown, None)
        );
    }
    // With nothing to play the stance or walk shows.
    assert_eq!(
        chosen_clip(None, Some(PostureState::Standing), true, None, None),
        (("L01", false), None)
    );
}

#[test]
fn standing_up_plays_the_sit_backwards_once_from_where_the_sit_left_it() {
    use eq_client_core::PostureState;
    let sitting = SITTING_CLIP;
    let length = Some(1.0);
    // Seated (the hold long past the clip's end), it rises from the
    // clip's last frame, and runs back by each pose's step.
    let rise = rising(None, (sitting, 30.0, 0.03), length, false);
    assert_eq!(rise, Some(1.0));
    let rise = rising(rise, (sitting, 1.0, 0.25), length, false);
    assert_eq!(rise, Some(0.75));
    // Half sat, it rises from where the sit had reached.
    assert_eq!(rising(None, (sitting, 0.4, 0.03), length, false), Some(0.4));
    // It ends at the clip's start, and a standing character does not rise.
    assert_eq!(rising(Some(0.1), (sitting, 0.1, 0.25), length, false), None);
    assert_eq!(
        rising(None, ((STANDING_CLIP, false), 2.0, 0.03), length, false),
        None
    );
    // A model without the clip pops to its stance as before.
    assert_eq!(rising(None, (sitting, 30.0, 0.03), None, false), None);
    // Moving, a gesture, a posture or death ends it at once.
    assert_eq!(rising(Some(0.5), (sitting, 0.5, 0.03), length, true), None);
    // While rising the sitting clip shows at the rise's time; moving
    // cuts it to the walk.
    let standing = Some(PostureState::Standing);
    assert_eq!(
        chosen_clip(None, standing, false, None, Some(0.75)),
        (sitting, Some(0.75))
    );
    assert_eq!(
        chosen_clip(None, standing, true, None, Some(0.75)),
        (("L01", false), None)
    );
    // Sitting again mid-rise shows the sit unpinned, so it runs on from
    // the frame the rise left rather than restarting.
    assert_eq!(
        chosen_clip(None, Some(PostureState::Sitting), false, None, Some(0.75)),
        (sitting, None)
    );
}

#[test]
fn a_gesture_plays_before_a_rise() {
    use eq_client_core::PostureState;
    let swing = Some(Gesture {
        clip: "C05",
        at: 0.25,
    });
    assert_eq!(
        chosen_clip(None, Some(PostureState::Standing), false, swing, Some(0.5)),
        (("C05", true), Some(0.25))
    );
    // And a gesture's start ends the rise, so the stance follows it.
    assert_eq!(
        rising(Some(0.5), (SITTING_CLIP, 0.5, 0.03), Some(1.0), true),
        None
    );
}

#[test]
fn a_new_swing_or_completed_cast_plays_from_its_start_until_its_clip_ends() {
    let length = |clip: &str| match clip {
        "C05" => Some(0.8),
        "T05" => Some(1.2),
        _ => None,
    };
    let playing = |clip, at| Some(Gesture { clip, at });
    let follow = |swings: &mut Swings, news: &[(u64, u16)], dt| {
        let news = news.iter().map(|&(count, action)| Motion {
            count,
            action,
            speed: 1.0,
        });
        let older = Controller {
            newer: false,
            humanoid: true,
            moving: false,
        };
        swings.follow(news, dt, older, length)
    };
    // The swing already there when the character is first drawn is over.
    let mut swings = Swings::default();
    assert!(!follow(&mut swings, &[(3, 5)], 0.0));
    assert_eq!(swings.gesture(length), None);
    // A new one plays from its start.
    assert!(follow(&mut swings, &[(3, 5), (4, 5)], 0.1));
    assert_eq!(swings.gesture(length), playing("C05", 0.0));
    // It ends with its clip, and the stance shows again.
    assert!(!follow(&mut swings, &[(4, 5)], 0.5));
    assert_eq!(swings.gesture(length), playing("C05", 0.5));
    follow(&mut swings, &[(4, 5)], 0.3);
    assert_eq!(swings.gesture(length), None);
    // A completed cast plays its gesture once the same way.
    assert!(follow(&mut swings, &[(4, 5), (6, 43)], 0.1));
    assert_eq!(swings.gesture(length), playing("T05", 0.0));
    follow(&mut swings, &[(6, 43)], 1.3);
    assert_eq!(swings.gesture(length), None);
    // A model without the clip plays the lowest of its kind it has.
    follow(&mut swings, &[(7, 8)], 0.1);
    assert_eq!(swings.gesture(length), playing("C05", 0.0));
    follow(&mut swings, &[(7, 8)], 1.0);
    follow(&mut swings, &[(8, 42)], 0.1);
    assert_eq!(swings.gesture(length), playing("T05", 0.0));
    follow(&mut swings, &[(8, 42)], 1.3);
    // One with none of its kind plays nothing for it.
    assert!(!follow(&mut swings, &[(9, 13)], 0.1));
    assert_eq!(swings.gesture(length), None);
    // A character first drawn before any swing or cast plays the first.
    let mut fresh = Swings::default();
    follow(&mut fresh, &[], 0.1);
    assert!(follow(&mut fresh, &[(10, 5)], 0.1));
}

/// 0x4891e9 for the newer controller, 0x450a17 and 0x450c2f for the older.
#[test]
fn a_swing_is_never_cut_and_only_the_older_controller_keeps_one_for_after() {
    let length = |_: &str| Some(1.0);
    let clip = |swings: &Swings| {
        swings
            .gesture(length)
            .map(|gesture| (gesture.clip, gesture.at))
    };
    let motion = |count, action| Motion {
        count,
        action,
        speed: 1.0,
    };
    for newer in [false, true] {
        for moving in [false, true] {
            let mut swings = Swings::default();
            let mut follow = |news: &[Motion], dt, moving| {
                let controller = Controller {
                    newer,
                    humanoid: true,
                    moving,
                };
                swings.follow(news.iter().copied(), dt, controller, length);
                clip(&swings)
            };
            follow(&[], 0.0, false);
            // Three at once, with a hit: the first plays.
            let news = [motion(1, 5), motion(2, 3), motion(3, 4), motion(4, 13)];
            assert_eq!(follow(&news, 0.1, false), Some(("C05", 0.0)));
            assert_eq!(follow(&news, 0.5, moving), Some(("C05", 0.5)));
            // Then the last swing refused, unless the player went meanwhile.
            let after = (!newer && !moving).then_some(("C04", 0.0));
            assert_eq!(follow(&news, 0.5, false), after, "{newer} {moving}");
        }
        // An emote gives way, and the same swing starts again on the newer.
        let mut swings = Swings::default();
        let controller = Controller {
            newer,
            humanoid: true,
            moving: false,
        };
        let mut follow = |news: &[Motion], dt| {
            swings.follow(news.iter().copied(), dt, controller, length);
            clip(&swings)
        };
        follow(&[], 0.0);
        assert_eq!(follow(&[motion(1, 27)], 0.1), Some(("S01", 0.0)));
        assert_eq!(follow(&[motion(2, 5)], 0.1), Some(("C05", 0.0)));
        let again = if newer { 0.0 } else { 0.5 };
        assert_eq!(follow(&[motion(3, 5)], 0.5), Some(("C05", again)));
    }
}

#[test]
fn posture_overrides_walk_and_transition_clips_hold_their_final_pose() {
    use eq_client_core::PostureState;
    assert_eq!(
        posture_clip(Some(PostureState::Sitting), true),
        ("P02", true)
    );
    assert_eq!(
        posture_clip(Some(PostureState::Ducking), false),
        ("L08", true)
    );
    assert_eq!(
        posture_clip(Some(PostureState::Ducking), true),
        ("L06", false)
    );
    assert_eq!(
        posture_clip(Some(PostureState::Standing), true),
        ("L01", false)
    );
    assert_eq!(
        posture_clip(Some(PostureState::Unknown(999)), false),
        ("P01", false)
    );
}

#[test]
fn in_water_a_character_swims_when_moving_and_treads_otherwise() {
    let all = |_: &str| true;
    let stand = (STANDING_CLIP, false);
    let walk = ("L01", false);
    let swimming = |speed| (Water::Swimming, speed, Some(1));
    // Moving across: the swim; still, sinking or on the bottom: the
    // tread (read R43). Dry, the dry choice.
    assert_eq!(
        wet_clip(walk, swimming(13.0), stand, all),
        (SWIM_CLIP, false)
    );
    assert_eq!(
        wet_clip(stand, swimming(0.0), stand, all),
        (TREAD_CLIP, false)
    );
    assert_eq!(
        wet_clip(walk, swimming(1.0), walk, all),
        (TREAD_CLIP, false)
    );
    assert_eq!(
        wet_clip(walk, (Water::Dry, 13.0, Some(1)), stand, all),
        walk
    );
    // Ducked and still in water: ducked; three races stand still.
    assert_eq!(
        wet_clip(("L08", true), swimming(0.0), stand, all),
        ("L08", true)
    );
    assert_eq!(
        wet_clip(("L06", false), swimming(13.0), stand, all),
        (SWIM_CLIP, false)
    );
    for race in STILL_IN_WATER {
        assert_eq!(
            wet_clip(stand, (Water::Swimming, 0.0, Some(race)), stand, all),
            stand
        );
    }
    // Bobbing with the origin out and no floor under the soles: a swim
    // or tread playing goes on, a walk stays a walk.
    let wading = (Water::Wading, 13.0, Some(1));
    assert_eq!(
        wet_clip(walk, wading, (SWIM_CLIP, false), all),
        (SWIM_CLIP, false)
    );
    assert_eq!(
        wet_clip(stand, wading, (TREAD_CLIP, false), all),
        (TREAD_CLIP, false)
    );
    assert_eq!(wet_clip(walk, wading, walk, all), walk);
    // Sitting, lying and gestures keep theirs.
    for kept in [SITTING_CLIP, ("D05", true), ("C01", true)] {
        assert_eq!(wet_clip(kept, swimming(13.0), stand, all), kept);
    }
    // A model without the swim treads moving; without either, the dry
    // choice.
    let tread_only = |clip: &str| clip == TREAD_CLIP;
    assert_eq!(
        wet_clip(walk, swimming(13.0), stand, tread_only),
        (TREAD_CLIP, false)
    );
    assert_eq!(wet_clip(walk, swimming(13.0), stand, |_| false), walk);
    // The swim plays faster the faster it goes: x 1.5 at a unit a tick.
    assert!((swim_rate(0.0) - 1.0).abs() < 1e-6);
    assert!((swim_rate(20.0) - 1.5).abs() < 1e-6);
}

#[test]
fn a_swim_holds_through_a_still_frame_and_treads_once_slow_past_the_hold() {
    let all = |_: &str| true;
    let dt = 1.0 / 60.0;
    let mut left = 0.0;
    let mut shown = (STANDING_CLIP, false);
    let mut restarts = 0;
    let frame = |speed: f32, left: &mut f32, shown: &mut (&'static str, bool)| {
        let (hold, choice) = held_swim(*left, speed, dt);
        *left = hold;
        let next = wet_clip(
            ("L01", false),
            (Water::Swimming, choice, Some(1)),
            *shown,
            all,
        );
        let changed = next != *shown;
        *shown = next;
        changed
    };
    // Moving, one still frame, moving again: the swim plays on unbroken.
    for speed in [13.0, 13.0, 0.0, 13.0, 13.0] {
        if frame(speed, &mut left, &mut shown) {
            restarts += 1;
        }
    }
    assert_eq!(shown, (SWIM_CLIP, false));
    assert_eq!(restarts, 1, "only the first frame changes the clip");
    // Slow for longer than the hold: the tread.
    for _ in 0..10 {
        frame(1.0, &mut left, &mut shown);
    }
    assert_eq!(shown, (TREAD_CLIP, false));
}

#[test]
fn the_origin_decides_swimming_and_the_soles_wading() {
    use eq_client_core::movement::Liquid;
    let pool = liquid_pool(Liquid::Water);
    // The water's top is at 0; the soles hang 3 under the origin.
    assert_eq!(
        water_at(&pool, Vec3::new(0.0, -0.5, 0.0), 3.0),
        Water::Swimming
    );
    assert_eq!(
        water_at(&pool, Vec3::new(0.0, 1.0, 0.0), 3.0),
        Water::Wading
    );
    assert_eq!(water_at(&pool, Vec3::new(0.0, 4.0, 0.0), 3.0), Water::Dry);
    // Walking out on the bottom (the floor is at -12): the origin is out
    // and the soles are on the floor under the water, so it walks.
    assert_eq!(water_at(&pool, Vec3::new(0.0, 0.5, 0.0), 12.5), Water::Dry);
    assert_eq!(water_at(&pool, Vec3::new(0.0, 0.5, 0.0), 11.7), Water::Dry);
    let lava = liquid_pool(Liquid::Lava);
    assert_eq!(
        water_at(&lava, Vec3::new(0.0, -0.5, 0.0), 3.0),
        Water::Swimming
    );
}

#[test]
fn the_drawn_soles_are_the_lowest_placed_point_over_the_floor_under_it() {
    // The test model's triangle hangs from a bone a unit up, its lowest
    // edge on the bone; hung half size two under a root, it is drawn
    // at -1.5, 1.5 over a floor at -3.
    let asset = CharacterAsset::testing();
    let posed = asset.joints("", 0.0, true);
    let model =
        GlobalTransform::from(Transform::from_xyz(4.0, -2.0, 7.0).with_scale(Vec3::splat(0.5)));
    let floor = |y: f32| {
        let corners = [
            [-50.0, y, -50.0],
            [50.0, y, -50.0],
            [50.0, y, 50.0],
            [-50.0, y, 50.0],
        ];
        eq_client_core::movement::CollisionWorld::new([
            [corners[0], corners[2], corners[1]],
            [corners[0], corners[3], corners[2]],
        ])
        .unwrap()
    };
    let ground = floor(-3.0);
    let soles = DrawnSoles::of(&asset, &model, &posed, Some(&ground), 2.0).unwrap();
    assert!((soles.height + 1.5).abs() < 1e-4, "{soles:?}");
    assert!(
        soles.floor.is_some_and(|floor| (floor + 3.0).abs() < 1e-3),
        "{soles:?}"
    );
    assert_eq!(soles.to_string(), "-1.50, +1.50 from the floor at -3.00");
    // A floor beyond the reach either way is not the soles' floor.
    let far = DrawnSoles::of(&asset, &model, &posed, Some(&ground), 1.0).unwrap();
    assert_eq!(far.to_string(), "-1.50 with no floor in reach");
    let over = floor(-1.0);
    let sunk = DrawnSoles::of(&asset, &model, &posed, Some(&over), 2.0).unwrap();
    assert_eq!(sunk.to_string(), "-1.50, -0.50 from the floor at -1.00");
}

#[test]
fn the_joints_place_a_scaled_hung_model_where_its_pose_puts_it() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = App::new();
    app.add_plugins(bevy::transform::TransformPlugin);
    testing::stores(app.world_mut());
    let prepared = testing::prepared(app.world_mut());
    let feet = 1.3;
    let root = app
        .world_mut()
        .spawn(
            Transform::from_xyz(4.0, -2.0, 7.0)
                .with_rotation(Quat::from_rotation_y(0.9))
                .with_scale(Vec3::splat(0.7)),
        )
        .id();
    app.world_mut()
        .run_system_once(move |mut commands: Commands| {
            spawn_prepared(&mut commands, root, &prepared, feet);
        })
        .unwrap();
    app.update();
    let world = app.world();
    let character = world.get::<AnimatedCharacter>(root).unwrap();
    let part = character.parts[0].entity;
    let skin = world.get::<SkinnedMesh>(part).unwrap();
    let mesh = world
        .resource::<Assets<Mesh>>()
        .get(&world.get::<Mesh3d>(part).unwrap().0)
        .unwrap();
    let positions = mesh
        .attribute(Mesh::ATTRIBUTE_POSITION)
        .and_then(VertexAttributeValues::as_float3)
        .unwrap();
    let Some(VertexAttributeValues::Uint16x4(bones)) = mesh.attribute(Mesh::ATTRIBUTE_JOINT_INDEX)
    else {
        panic!("no joint indices");
    };
    // Where the GPU puts each vertex: its joint's world transform.
    let placed: Vec<Vec3> = positions
        .iter()
        .zip(bones)
        .map(|(position, bone)| {
            world
                .get::<GlobalTransform>(skin.joints[usize::from(bone[0])])
                .unwrap()
                .transform_point(Vec3::from_array(*position))
        })
        .collect();
    // Where the pose puts it, hung under the root as a mesh would be.
    let model = world.get::<GlobalTransform>(character.model).unwrap();
    let posed = &character.asset.pose("", 0.0)[0].positions;
    for (placed, posed) in placed.iter().zip(posed) {
        let expected = model.transform_point(Vec3::from_array(*posed));
        assert!((*placed - expected).length() < 1e-4, "{placed} {expected}");
    }
    // The soles sit the feet offset, scaled, under the root.
    let soles = placed.iter().map(|point| point.y).reduce(f32::min).unwrap();
    assert!((soles - (-2.0 - feet * 0.7)).abs() < 1e-4, "{soles}");
}

#[test]
fn the_players_model_carries_its_scale_under_an_unscaled_root() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = App::new();
    app.add_plugins(bevy::transform::TransformPlugin);
    testing::stores(app.world_mut());
    let prepared = testing::prepared(app.world_mut());
    let unscaled = testing::prepared(app.world_mut());
    let feet = 3.75;
    let (root, plain) = (
        app.world_mut()
            .spawn(Transform::from_xyz(4.0, -2.0, 7.0))
            .id(),
        app.world_mut()
            .spawn(Transform::from_xyz(4.0, -2.0, 7.0))
            .id(),
    );
    app.world_mut()
        .run_system_once(move |mut commands: Commands| {
            spawn(&mut commands, root, prepared.clone(), feet, 1.2);
            spawn(&mut commands, plain, unscaled.clone(), feet, 1.0);
        })
        .unwrap();
    app.update();
    let world = app.world();
    // The root stays the movement body's; the model alone is scaled.
    assert_eq!(world.get::<Transform>(root).unwrap().scale, Vec3::ONE);
    let lowest = |root: Entity| {
        let character = world.get::<AnimatedCharacter>(root).unwrap();
        let model = world.get::<GlobalTransform>(character.model).unwrap();
        assert!((model.scale() - Vec3::splat(character.scale)).length() < 1e-5);
        // The soles of its model, as it hangs.
        model.transform_point(Vec3::Y * character.soles).y
    };
    for root in [root, plain] {
        assert!((lowest(root) - (-2.0 - feet)).abs() < 1e-4);
    }
    // Its name rides over the scaled model's top.
    let top = |root: Entity| world.get::<super::super::names::Overhead>(root).unwrap().0;
    assert!(top(root) - (-feet) > (top(plain) - (-feet)) * 1.19);
}

#[test]
fn another_spawns_jump_clip_follows_the_speed_carried_since_its_report() {
    use super::Reported::{Airborne, Moving, Still};
    // A standing jump reported at take-off, 2.2275 a tick: the carried
    // speed, not the report's, decides as gravity takes it off.
    let standing = report([0.0, 0.0, 2.2275 * 20.0], 0.0);
    assert_eq!(super::reported(&standing, Some(2.2275)), Airborne("L04"));
    assert_eq!(super::reported(&standing, Some(0.7)), Airborne("L04"));
    assert_eq!(super::reported(&standing, Some(0.6)), Still);
    assert_eq!(super::reported(&standing, Some(-2.3)), Airborne("L05"));
    // Landed: stood on the floor, whatever the report said.
    assert_eq!(super::reported(&standing, Some(0.0)), Still);
    // A running jump: the running jump clip just after take-off, then the
    // run, then the fall once it drops fast enough.
    let running = report([29.0, 0.0, 2.2275 * 20.0], 0.7);
    assert_eq!(super::reported(&running, Some(2.2275)), Airborne("L03"));
    assert_eq!(super::reported(&running, Some(1.3)), Moving);
    assert_eq!(super::reported(&running, Some(-3.0)), Moving);
    assert_eq!(super::reported(&running, Some(-3.3)), Airborne("L05"));
    // A speed that is not a number leaves the report's.
    assert_eq!(super::reported(&standing, Some(f32::NAN)), Airborne("L04"));
}

#[test]
fn carrier_world_travel_never_changes_a_reported_riders_own_speed() {
    let mut rider = report([0.0; 3], 0.0);
    for world_x in [0.0, 800.0, -800.0] {
        rider.position.x = world_x;
        assert_eq!(super::reported(&rider, None), Reported::Still);
        // eqgame.exe 0x44faa3 reads this actor's velocity, not its carrier's.
        for own_x in [-1.999, 1.999] {
            rider.velocity[0] = own_x;
            assert_eq!(super::reported(&rider, None), Reported::Still);
        }
        for own_x in [-2.0, 2.0, 20.0] {
            rider.velocity[0] = own_x;
            assert_eq!(super::reported(&rider, None), Reported::Moving);
        }
        rider.velocity = [0.0; 3];
    }
}

#[test]
fn a_supported_body_gains_its_resting_height_only_once_as_it_falls() {
    use eq_client_state::real_clock::TestNow;
    use std::time::{Duration, Instant};

    let (mut app, root, upright) = lain();
    let original = *app.world().get::<Transform>(root).unwrap();
    let start = Instant::now();
    let corpse = Corpse {
        fell: Some(start),
        length: Some(-4.0),
        tilt: Some(eq_client_core::Tilt::default()),
    };
    for (ms, lift) in [(0, 0.0), (500, 0.5), (1000, 1.0), (3000, 1.0)] {
        app.insert_resource(TestNow(start + Duration::from_millis(ms)));
        let level = laid(&mut app, root, corpse);
        assert_eq!(level.translation, upright.translation + Vec3::Y * lift);
        assert_eq!(*app.world().get::<Transform>(root).unwrap(), original);
    }
    // Losing the support sample restores the ordinary hang.
    assert_eq!(
        laid(
            &mut app,
            root,
            Corpse {
                tilt: None,
                ..corpse
            }
        ),
        upright
    );
    assert_eq!(
        laid(&mut app, root, corpse).translation,
        upright.translation + Vec3::Y
    );
}

/// A flat floor 12 under a pool of `liquid` whose top is at 0.
fn liquid_pool(
    liquid: eq_client_core::movement::Liquid,
) -> eq_client_core::movement::CollisionWorld {
    let y = -12.0;
    eq_client_core::movement::CollisionWorld::new([
        [[-20.0, y, -20.0], [20.0, y, 20.0], [20.0, y, -20.0]],
        [[-20.0, y, -20.0], [-20.0, y, 20.0], [20.0, y, 20.0]],
    ])
    .unwrap()
    .with_liquids(Pool { top: 0.0, liquid })
}

/// Liquid of one kind everywhere below `top`.
struct Pool {
    top: f32,
    liquid: eq_client_core::movement::Liquid,
}

impl eq_client_core::movement::Liquids for Pool {
    fn liquid_at(&self, point: Vec3) -> Option<eq_client_core::movement::Liquid> {
        (point.y <= self.top).then_some(self.liquid)
    }
    fn passes_through(
        &self,
        from: Vec3,
        to: Vec3,
        liquid: eq_client_core::movement::Liquid,
    ) -> bool {
        liquid == self.liquid && from.y.min(to.y) <= self.top
    }
    fn first_outside(
        &self,
        from: Vec3,
        to: Vec3,
        liquid: eq_client_core::movement::Liquid,
    ) -> Option<std::ops::Range<f64>> {
        if liquid != self.liquid || from.y > self.top {
            return Some(0.0..1.0);
        }
        let (from, to, top) = (f64::from(from.y), f64::from(to.y), f64::from(self.top));
        (to > top).then_some(((from - top) / (from - to))..1.0)
    }
    fn water_surface_exit(&self, from: Vec3, to: Vec3) -> bool {
        self.liquid == eq_client_core::movement::Liquid::Water
            && from.y <= self.top
            && to.y > self.top
    }
    fn liquid_surface(
        &self,
        top: Vec3,
        bottom: f32,
    ) -> Option<(f32, eq_client_core::movement::Liquid)> {
        (top.y > self.top && bottom < self.top).then_some((self.top, self.liquid))
    }
    fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn eq_client_core::movement::Liquids>> {
        None
    }
}

#[test]
fn an_actor_of_our_own_runs_strikes_and_falls_without_a_spawn() {
    use std::time::{Duration, Instant};
    let mut app = crate::testing::app();
    testing::stores(app.world_mut());
    app.add_systems(Update, animate);
    let model = CharacterAsset::testing_animations(&["L01", "L02"]);
    let prepared = testing::prepared_from(app.world_mut(), model);
    let actors = [(); 2].map(|()| testing::drawn(app.world_mut(), &prepared));
    // One is the player's own entity, as in the scene behind the login form.
    app.world_mut()
        .entity_mut(actors[0])
        .insert(crate::scene::Player);
    for root in actors {
        app.world_mut().entity_mut(root).insert(Acting::default());
    }
    let frame = |app: &mut App, moved: f32| {
        for root in actors {
            app.world_mut()
                .get_mut::<Transform>(root)
                .unwrap()
                .translation
                .x += moved;
        }
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(100));
        app.update();
    };
    let clips = |app: &App| actors.map(|root| testing::clip(app.world(), root));
    frame(&mut app, 0.0);
    for _ in 0..3 {
        frame(&mut app, 4.0);
    }
    assert_eq!(clips(&app), ["L02"; 2]);
    for _ in 0..5 {
        frame(&mut app, 0.0);
    }
    assert!(!clips(&app).contains(&"L02"));
    let act = |app: &mut App, count| {
        for root in actors {
            app.world_mut().get_mut::<Acting>(root).unwrap().motion = Some(Motion {
                action: 5,
                speed: 1.0,
                count,
            });
        }
    };
    // Each count is one swing, which ends on its own.
    for count in 1..3 {
        act(&mut app, count);
        frame(&mut app, 0.0);
        assert_eq!(clips(&app), ["C05"; 2], "swing {count}");
        for _ in 0..15 {
            frame(&mut app, 0.0);
        }
        assert!(!clips(&app).contains(&"C05"), "swing {count}");
    }
    for root in actors {
        app.world_mut().entity_mut(root).insert(Corpse {
            fell: Some(Instant::now()),
            ..Corpse::default()
        });
    }
    frame(&mut app, 0.0);
    assert_eq!(clips(&app), ["D05"; 2]);
}
