use super::*;
use crate::{online::testing, preview};
use eq_client_assets::ZonePrimitive;
use eq_client_core::{
    WorldEvent, WorldPosition, WorldUpdate, ZoneOffer, ZoneRejection,
    clock::{Fog, ZoneSky},
    movement::CollisionWorld,
    world::Link,
};
use eq_client_core::{ZoningAnswer, stamp::Admitted};
use eq_client_world::weather::drawn_triangles;
use std::time::Duration;

#[test]
fn raw_weather_strength_uses_signed_hundredths_without_an_input_clamp() {
    for (raw, expected) in [
        (0, 0.0),
        (10, 0.1),
        (100, 1.0),
        (500, 5.0),
        (u32::MAX, -0.01),
    ] {
        assert!((strength(raw) - expected).abs() < 1e-6);
    }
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
    let stopped = emission::stop(Vec3::new(9.5, 5.0, 0.5), Some(&world));
    assert!((stopped.y - 20.051).abs() < 0.001);
    let above = Vec3::new(9.5, 25.0, 0.5);
    assert!(emission::stop(above, Some(&world)).y < above.y);
    let outside = Vec3::new(13.0, 5.0, 0.5);
    assert!(emission::stop(outside, Some(&world)).y < outside.y - 499.9);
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
        Projection::default(),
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
        .advance_by(Duration::from_secs_f32(0.5));
    news(
        &mut app,
        WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 1,
            zone: "example".into(),
            player: Box::new(preview::player(default(), [None; 8])),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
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
fn weather_mesh_follows_scene_option_and_server_lifetime_whatever_the_sky() {
    let mut app = weather_app();
    app.add_systems(Update, update);
    let storm = Weather::Rain { intensity: 100 };
    // A zone whose header marks no sky still takes its weather.
    sky(&mut app, 0);
    app.world_mut()
        .resource_mut::<SceneInfo>()
        .zone_name
        .clear();
    news(&mut app, WorldEvent::Weather(storm));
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
    assert!(active_mesh.count_vertices() > 0);
    assert!(active_mesh.count_vertices() <= emission::POOL * 4);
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
        // Past the seven configured types.
        WorldEvent::Weather(Weather::Unknown {
            kind: 7,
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

/// Drops out of view, or the last of a shower, leave particles but nothing
/// to draw.
#[test]
fn rain_out_of_view_hides_without_emptying_its_mesh() {
    let mut app = weather_app();
    app.add_systems(Update, update);
    news(
        &mut app,
        WorldEvent::Weather(Weather::Rain { intensity: 100 }),
    );
    let mut look = |far| {
        let world = app.world_mut();
        *world.query::<&mut Projection>().single_mut(world).unwrap() =
            Projection::Perspective(PerspectiveProjection { far, ..default() });
        app.update();
        let world = app.world_mut();
        let (mesh, shown) = world
            .query::<(&Mesh3d, Option<&Visibility>)>()
            .single(world)
            .unwrap();
        let mesh = world.resource::<Assets<Mesh>>().get(&mesh.0).unwrap();
        assert!(mesh.count_vertices() > 0, "an empty mesh is extracted");
        shown != Some(&Visibility::Hidden)
    };
    assert_eq!([1000.0, 1.0, 1000.0].map(&mut look), [true, false, true]);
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
    assert_ne!(meshes(&mut app), Vec::<Handle<Mesh>>::new());
    let previous_epoch = app.world().resource::<Field>().epoch;

    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_secs_f32(0.25));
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
    assert_ne!(field.epoch, previous_epoch);
    let handles = meshes(&mut app);
    assert_ne!(handles, Vec::<Handle<Mesh>>::new());
    for handle in handles {
        let mesh = app.world().resource::<Assets<Mesh>>().get(&handle).unwrap();
        let Some(bevy::mesh::VertexAttributeValues::Float32x4(colors)) =
            mesh.attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            panic!("weather colors missing")
        };
        assert_eq!(
            colors,
            &vec![COLORS[1]; colors.len()],
            "no old rain layer survives"
        );
    }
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
