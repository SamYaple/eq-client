use super::*;
use crate::{online::testing, preview};
use eq_client_core::{
    WorldEvent, WorldPosition, WorldUpdate, ZoneOffer, ZoneRejection,
    clock::{Fog, ZoneSky},
    movement::CollisionWorld,
    world::Link,
};
use eq_client_core::{ZoningAnswer, stamp::Admitted};
use std::time::Duration;

#[test]
fn density_ramps_up_crossfades_and_finishes_clearing() {
    let mut field = Field::default();
    let camera = Transform::IDENTITY;
    field.step(1, [0.2, 0.0], FADE_SECONDS);
    let light = field.geometry(&camera, None).1.indices.len();
    assert!(light > 0);
    field.step(1, [0.9, 0.0], FADE_SECONDS);
    let heavy = field.geometry(&camera, None).1.indices.len();
    assert!(heavy > light * 3);
    let rain_travel = field.rain.travel;

    field.step(1, [0.0, 0.7], FADE_SECONDS * 0.5);
    assert!(field.rain.density > 0.0 && field.snow.density > 0.0);
    assert_ne!(field.rain.travel, rain_travel);
    field.step(1, [0.0, 0.7], FADE_SECONDS);
    assert!(field.rain.density <= 0.0 && field.snow.density > 0.0);
    field.step(1, [0.0, 0.0], FADE_SECONDS);
    assert_eq!(field.geometry(&camera, None).1.indices, Vec::<u32>::new());
}

#[test]
fn new_admission_drops_the_old_layer_even_if_weather_arrives_immediately() {
    let mut field = Field::default();
    field.step(1, [1.0, 0.0], FADE_SECONDS);
    field.step(2, [0.0, 1.0], FADE_SECONDS * 0.5);
    assert!(field.rain.density <= 0.0 && field.snow.density > 0.0);
}

#[test]
fn camera_relative_geometry_has_a_fixed_budget_and_valid_vertices() {
    let mut field = Field::default();
    field.step(1, [1.0, 1.0], 30.0);
    let camera = Transform::from_xyz(-13_000.0, 7.0, 8_000.0)
        .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2));
    let (_, quads) = field.geometry(&camera, None);
    let limit = usize::from(RAIN.limit + SNOW.limit);
    assert_eq!(quads.positions.len(), limit * 4);
    assert_eq!(quads.colors.len(), limit * 4);
    assert_eq!(quads.indices.len(), limit * 6);
    assert!(quads.indices.iter().all(|&i| (i as usize) < limit * 4));
    let max = VOLUME * 0.5 + Vec3::splat(2.0);
    assert!(
        quads
            .positions
            .iter()
            .all(|&position| Vec3::from_array(position).abs().cmple(max).all())
    );
    assert!(
        quads
            .colors
            .iter()
            .all(|color| (0.0..=1.0).contains(&color[3]))
    );
}

/// A flat two-triangle roof at `height`, `half` units each way from `center`.
fn roof(center: Vec2, half: f32, height: f32) -> CollisionWorld {
    let [left, right] = [center.x - half, center.x + half];
    let [near, far] = [center.y - half, center.y + half];
    CollisionWorld::new([
        [
            [left, height, near],
            [right, height, near],
            [right, height, far],
        ],
        [
            [left, height, near],
            [right, height, far],
            [left, height, far],
        ],
    ])
    .unwrap()
}

fn drops(quads: &Quads, anchor: Vec3) -> Vec<Vec3> {
    quads
        .positions
        .as_chunks::<4>()
        .0
        .iter()
        .map(|corners| anchor + corners.iter().copied().map(Vec3::from_array).sum::<Vec3>() / 4.0)
        .collect()
}

#[test]
fn a_roof_over_the_camera_keeps_every_drop_out_of_the_room() {
    let mut field = Field::default();
    field.step(1, [1.0, 1.0], 30.0);
    let camera = Transform::from_xyz(40.0, 5.0, -30.0);
    let building = roof(Vec2::new(40.0, -30.0), 200.0, 15.0);
    let (anchor, quads) = field.geometry(&camera, Some(&building));
    let left = drops(&quads, anchor);
    assert!(!left.is_empty(), "drops above the roof still fall");
    assert!(left.iter().all(|drop| drop.y > 15.0));
}

#[test]
fn a_small_roof_shelters_only_the_drops_beneath_it() {
    let mut field = Field::default();
    field.step(1, [1.0, 0.0], 30.0);
    let camera = Transform::IDENTITY;
    let (anchor, open) = field.geometry(&camera, None);
    let all = drops(&open, anchor);
    let porch = roof(Vec2::new(0.0, -20.0), 12.0, 4.0);
    let (anchor, sheltered) = field.geometry(&camera, Some(&porch));
    let left = drops(&sheltered, anchor);
    let under = |drop: &&Vec3| drop.x.abs() < 12.0 && (drop.z + 20.0).abs() < 12.0 && drop.y < 4.0;
    assert!(all.iter().filter(under).count() > 0);
    assert_eq!(left.iter().filter(under).count(), 0);
    assert_eq!(
        left.len(),
        all.len() - all.iter().filter(under).count(),
        "only the porch's drops go"
    );
}

#[test]
fn a_high_hall_roof_stops_the_fall_but_one_past_the_line_test_does_not() {
    let mut field = Field::default();
    field.step(1, [1.0, 1.0], 30.0);
    let camera = Transform::IDENTITY;
    let (_, open) = field.geometry(&camera, None);
    let hall = roof(Vec2::ZERO, 200.0, FALL_START + COVER_REACH - 1.0);
    assert_eq!(field.geometry(&camera, Some(&hall)).1.indices.len(), 0);
    let sky = roof(Vec2::ZERO, 200.0, FALL_START + COVER_REACH + 1.0);
    let (_, kept) = field.geometry(&camera, Some(&sky));
    assert_eq!(kept.indices.len(), open.indices.len());
}

#[test]
fn cover_takes_drawn_faces_whichever_way_they_face_where_they_are_placed() {
    // One face wound to look down, as a ceiling seen from inside is.
    let primitive = ZonePrimitive {
        positions: vec![
            [-1.0, 0.0, -1.0],
            [-1.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [9.0; 3],
        ],
        normals: Vec::new(),
        texture_coordinates: Vec::new(),
        indices: vec![0, 2, 1, 0, 2, 7],
        texture: None,
        material_mode: eq_client_assets::MaterialMode::Opaque,
        light: Vec::new(),
    };
    let placed = Mat4::from_translation(Vec3::new(10.0, 20.0, 0.0));
    let triangles = drawn_triangles(&[primitive], placed);
    assert_eq!(
        triangles,
        vec![[[9.0, 20.0, -1.0], [11.0, 20.0, 1.0], [9.0, 20.0, 1.0]]],
        "placed, with a face naming a missing corner left out"
    );
    let world = CollisionWorld::new(triangles).unwrap();
    let shelter = Shelter {
        world: Some(&world),
        top: 100.0,
    };
    assert!(shelter.covers(Vec3::new(9.5, 5.0, 0.5)));
    assert!(!shelter.covers(Vec3::new(9.5, 25.0, 0.5)));
    assert!(!shelter.covers(Vec3::new(13.0, 5.0, 0.5)));
}

fn news(app: &mut App, event: WorldEvent) {
    testing::news(&mut app.world_mut().resource_mut::<OnlineState>(), [event]);
}

fn sky(app: &mut App, sky: u8) {
    news(
        app,
        WorldEvent::Sky(ZoneSky {
            sky,
            time_type: 1,
            fog: [Fog {
                color: [0; 3],
                near: 0.0,
                far: 0.0,
            }; 4],
        }),
    );
}

fn meshes(app: &mut App) -> Vec<Handle<Mesh>> {
    let world = app.world_mut();
    world
        .query::<&Mesh3d>()
        .iter(world)
        .map(|mesh| mesh.0.clone())
        .collect()
}

fn weather_app() -> App {
    let mut app = crate::testing::app();
    app.init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .init_resource::<Cover>()
        .insert_resource(SceneInfo {
            zone_name: "example".into(),
        });
    app.world_mut().spawn((
        Camera::default(),
        Transform::IDENTITY,
        OrbitCamera {
            focus: Vec3::ZERO,
            radius: 50.0,
            yaw: 0.0,
            pitch: 0.0,
            pulled: None,
            view: default(),
            look: 0.0,
        },
    ));
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_secs_f32(FADE_SECONDS));
    news(
        &mut app,
        WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 1,
            zone: "example".into(),
            player: Box::new(preview::player(default(), [None; 8])),
            far_clip: None,
            spell_landing_flag: None,
            zone_id: 0,
        },
    );
    testing::apply(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        &WorldUpdate::Connection(Link::Connected),
    );
    app
}

#[test]
fn weather_mesh_follows_sky_scene_option_and_server_lifetime() {
    let mut app = weather_app();
    app.add_systems(Update, update);
    let storm = Weather::Rain {
        intensity: u32::MAX,
    };
    news(&mut app, WorldEvent::Weather(storm));
    app.update();
    assert_eq!(meshes(&mut app), Vec::<Handle<Mesh>>::new());
    sky(&mut app, 0);
    app.update();
    assert_eq!(meshes(&mut app), Vec::<Handle<Mesh>>::new());

    sky(&mut app, 1);
    app.world_mut()
        .resource_mut::<SceneInfo>()
        .zone_name
        .clear();
    app.update();
    assert_eq!(meshes(&mut app), Vec::<Handle<Mesh>>::new());
    app.world_mut().resource_mut::<SceneInfo>().zone_name = "example".into();
    app.update();
    let active = meshes(&mut app);
    assert_eq!(active.len(), 1);
    let active_mesh = app
        .world()
        .resource::<Assets<Mesh>>()
        .get(&active[0])
        .unwrap();
    assert_eq!(active_mesh.count_vertices(), usize::from(RAIN.limit) * 4);
    app.update();
    assert_eq!(meshes(&mut app), active);

    let clearly = |app: &mut App, enabled| {
        app.world_mut()
            .resource_mut::<OptionsState>()
            .options
            .qol
            .set(Fix::ClearView, enabled);
    };
    clearly(&mut app, true);
    app.update();
    assert_eq!(meshes(&mut app), Vec::<Handle<Mesh>>::new());
    assert_eq!(
        app.world().resource::<OnlineState>().world().weather(),
        Some(storm)
    );
    clearly(&mut app, false);
    app.update();
    assert_eq!(meshes(&mut app).len(), 1);
    news(
        &mut app,
        WorldEvent::Weather(Weather::Unknown {
            kind: 5,
            intensity: 9,
        }),
    );
    app.update();
    assert_eq!(meshes(&mut app), Vec::<Handle<Mesh>>::new());

    news(&mut app, WorldEvent::Weather(storm));
    app.update();
    assert_eq!(meshes(&mut app).len(), 1);
    testing::apply(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        &WorldUpdate::Connection(Link::Ended),
    );
    app.update();
    assert_eq!(meshes(&mut app), Vec::<Handle<Mesh>>::new());
}

#[test]
fn rejected_transfer_in_one_receive_batch_discards_the_old_weather_layer() {
    use crate::online::{Updates, receive};
    use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
    use std::sync::{Mutex, mpsc};

    let mut app = weather_app();
    let (sender, receiver) = mpsc::channel();
    app.insert_resource(Updates(Mutex::new(Some(receiver))))
        .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
        .add_systems(Update, (receive, update).chain());
    sky(&mut app, 1);
    news(
        &mut app,
        WorldEvent::Weather(Weather::Rain { intensity: 10 }),
    );
    app.update();
    assert!(app.world().resource::<Field>().rain.density > 0.0);

    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_secs_f32(FADE_SECONDS * 0.5));
    let snow = Weather::Snow { intensity: 10 };
    for event in [
        WorldEvent::ZoneTransfer(ZoneOffer {
            zone_id: 2,
            instance_id: 0,
            position: WorldPosition::default(),
            reason: 0,
            to_bind: false,
            solicited: true,
        }),
        WorldEvent::ZoningAnswer(Admitted {
            session_id: 1,
            event: ZoningAnswer::TransferRejected {
                reason: ZoneRejection::Cancelled,
            },
        }),
        WorldEvent::Weather(snow),
    ] {
        sender.send(WorldUpdate::Game(event)).unwrap();
    }
    app.update();

    let world = app.world().resource::<OnlineState>().world();
    assert_eq!(world.session_id(), Some(1));
    assert_eq!(world.weather(), Some(snow));
    let field = app.world().resource::<Field>();
    assert!(field.rain.density <= 0.0);
    assert!(field.snow.density > 0.0);
}

#[test]
fn installed_weather_routes_through_background_definitions_textures_and_scene_cleanup() {
    let root = std::env::temp_dir().join(format!("weather-install-{}", std::process::id()));
    let folder = root.join("Resources/Precipitation");
    std::fs::create_dir_all(&folder).unwrap();
    // Synthetic one-pixel DDS, not installed game data.
    let mut pixels = vec![0_u8; 128];
    pixels[..4].copy_from_slice(b"DDS ");
    for (offset, word) in [
        (4, 124_u32),
        (12, 1),
        (16, 1),
        (76, 32),
        (80, 0x41),
        (88, 32),
        (92, 0xff),
        (96, 0xff00),
        (100, 0x00ff_0000),
        (104, 0xff00_0000),
    ] {
        pixels[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
    }
    pixels.extend([17, 31, 47, 255]);
    std::fs::write(folder.join("one.dds"), &pixels).unwrap();
    std::fs::write(folder.join("two.dds"), &pixels).unwrap();
    std::fs::write(folder.join("default.ini"),"[Settings]\nRainFalling1=1\nRainFalling2=2\n[Falling1]\nFile=one\nMaxSpeed=1\nAcceleration=0\n[Falling2]\nFile=two\nMaxSpeed=1\nAcceleration=0\n").unwrap();
    let mut app = weather_app();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some(root.clone());
    app.add_systems(Update, update);
    sky(&mut app, 1);
    news(
        &mut app,
        WorldEvent::Weather(Weather::Rain { intensity: 10 }),
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while meshes(&mut app).len() != 2 {
        app.update();
        assert!(
            std::time::Instant::now() < deadline,
            "installed weather never produced both texture batches"
        );
        std::thread::yield_now();
    }
    let handles: Vec<_> = {
        let world = app.world_mut();
        world
            .query::<&MeshMaterial3d<StandardMaterial>>()
            .iter(world)
            .map(|material| material.0.clone())
            .collect()
    };
    assert_eq!(handles.len(), 2);
    for handle in handles {
        assert!(
            app.world()
                .resource::<Assets<StandardMaterial>>()
                .get(&handle)
                .unwrap()
                .base_color_texture
                .is_some()
        );
    }
    app.world_mut().resource_mut::<SceneInfo>().zone_name = "other".into();
    app.update();
    assert_eq!(meshes(&mut app), Vec::<Handle<Mesh>>::new());
    drop(app);
    std::fs::remove_dir_all(root).unwrap();
}
