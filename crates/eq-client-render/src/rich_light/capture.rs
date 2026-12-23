//! Offscreen comparison of the same zone and eye with fixed weather and time.
//! Needs installed assets and a graphics adapter. No window or game session.
use super::*;
use crate::online::testing as session;
use crate::{
    camera::OrbitCamera, entities::NearbyEntities, lighting, online::OnlineState,
    options::OptionsState,
};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::{
    app::PluginsState,
    render::{
        RenderPlugin,
        render_resource::{TextureFormat, TextureUsages},
        renderer::RenderAdapterInfo,
        view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
    },
};
use eq_client_core::{
    WorldEvent, WorldPosition,
    clock::{Fog, Weather, ZoneSky},
    render_position,
};
use eq_client_movement::PlayerBody;
use eq_client_world::{scene::Player, static_scene::StaticScene};
use std::time::{Duration, Instant};

fn point(name: &str) -> Option<Vec3> {
    let values: Vec<f32> = std::env::var(name)
        .ok()?
        .split(',')
        .map(|number| number.trim().parse().unwrap())
        .collect();
    Some(Vec3::from_array(render_position(WorldPosition {
        x: values[0],
        y: values[1],
        z: values[2],
        heading: 0.0,
    })))
}

/// The look, from `EQ_PROBE_TUNE`: `name=value` pairs, comma separated.
fn tuning() -> Tuning {
    Tuning::default().with(&std::env::var("EQ_PROBE_TUNE").unwrap_or_default())
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL, EQ_PROBE_ZONE, EQ_PROBE_EYE, EQ_PROBE_LOOK, EQ_PROBE_PNG and a graphics adapter"]
#[allow(clippy::too_many_lines)] // One capture, set up whole.
fn capture() {
    let install = std::path::PathBuf::from(std::env::var("EQ_PROBE_INSTALL").unwrap());
    let name = std::env::var("EQ_PROBE_ZONE").unwrap();
    let output = std::path::PathBuf::from(std::env::var("EQ_PROBE_PNG").unwrap());
    let eye = point("EQ_PROBE_EYE").unwrap();
    let look = point("EQ_PROBE_LOOK").unwrap();
    let feet = point("EQ_PROBE_FEET").unwrap_or(look);
    let rich = flag("EQ_PROBE_RICH");
    let water = flag("EQ_PROBE_WATER");
    let light: u8 = std::env::var("EQ_PROBE_LIGHT").map_or(255, |light| light.parse().unwrap());
    let frames: u32 = std::env::var("EQ_PROBE_FRAMES").map_or(48, |frames| frames.parse().unwrap());
    let sky: u8 = std::env::var("EQ_PROBE_SKY").map_or(0, |sky| sky.parse().unwrap());
    let time_type = std::env::var("EQ_PROBE_TIME_TYPE")
        .map_or(if sky == 0 { 4 } else { 2 }, |time_type| {
            time_type.parse().unwrap()
        });
    let hour: Option<u8> = std::env::var("EQ_PROBE_HOUR")
        .ok()
        .map(|hour| hour.parse().unwrap());
    let size: (u32, u32) = std::env::var("EQ_PROBE_SIZE").map_or((1280, 720), |size| {
        let (width, height) = size.split_once('x').unwrap();
        (width.parse().unwrap(), height.parse().unwrap())
    });
    let now = Instant::now();
    let scene = crate::SceneInfo {
        zone_name: name.clone(),
    };
    let mut online = OnlineState::new(true);
    let mut own = session::player(7);
    own.appearance.light = light;
    session::news_at(
        &mut online,
        [WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 5,
            zone: name.clone(),
            player: Box::new(own),
            far_clip: None,
            server: eq_client_core::stand_in_server(eq_client_core::GameDialect::default()),
            zone_id: 0,
        }],
        now,
    );
    session::connect(&mut online, true);
    let fog = probe_fog();
    let weather = match std::env::var("EQ_PROBE_WEATHER").as_deref() {
        Ok("rain") => Weather::Rain { intensity: 60 },
        Ok("snow") => Weather::Snow { intensity: 60 },
        Ok("clear") | Err(_) => Weather::Clear,
        Ok(wrong) => panic!("unknown probe weather {wrong}"),
    };
    session::news_at(
        &mut online,
        [
            WorldEvent::Sky(ZoneSky {
                sky,
                time_type,
                fog: [fog; 4],
            }),
            WorldEvent::Weather(weather),
        ],
        now,
    );
    if let Some(hour) = hour {
        session::news_at(
            &mut online,
            [WorldEvent::TimeOfDay(eq_client_core::clock::GameTime {
                hour,
                minute: 0,
                day: 3,
                month: 2,
                year: 3200,
            })],
            now,
        );
    }

    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: None,
                ..default()
            })
            .set(RenderPlugin {
                synchronous_pipeline_compilation: true,
                ..default()
            })
            .disable::<bevy::winit::WinitPlugin>()
            .disable::<bevy::audio::AudioPlugin>(),
    );
    register(&mut app);
    crate::display_options::install(&mut app);
    crate::water::register(&mut app);
    app.add_plugins(crate::weather::WeatherPlugin);
    let tuning = tuning();
    let mut options = OptionsState::default();
    options
        .options
        .qol
        .set(eq_client_core::qol::Fix::RichLighting, rich);
    options
        .options
        .qol
        .set(eq_client_core::qol::Fix::BetterWater, water);
    options
        .options
        .qol
        .set(eq_client_core::qol::Fix::ClearView, false);
    let sky_detail = std::env::var("EQ_PROBE_SKY_DETAIL").map_or(1, |value| value.parse().unwrap());
    options
        .options
        .presentation
        .select(eq_client_core::options::DisplayChoice::Sky, sky_detail);
    println!(
        "Offscreen {name} {hour:?} {weather:?} rich={rich} water={water} bloom={} sky={sky}/{sky_detail} fog={fog:?}",
        tuning.bloom
    );
    app.insert_resource(tuning)
        .insert_resource(online)
        .insert_resource(scene)
        .insert_resource(options)
        .insert_resource(crate::real_clock::TestNow(now))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::from_nanos(16_666_667),
        ))
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()))
        .init_resource::<NearbyEntities>()
        .init_resource::<crate::weather::Field>()
        .insert_resource(ClearColor(Color::BLACK));
    let zone = eq_client_assets::load_zone(&install, &name).unwrap();
    app.insert_resource(crate::weather::Cover::of(&zone))
        .insert_resource(crate::Collision(
            eq_client_world::scene_collision::build_collision(&zone),
        ));
    if std::env::var("EQ_PROBE_DUMP").is_ok() {
        for light in &zone.point_lights {
            let at = eq_client_core::world_position(light.position, 0.0);
            println!(
                "light x={:.0} y={:.0} z={:.0} r={:.0} rgb={:?} level={}",
                at.x, at.y, at.z, light.radius, light.rgb, light.level
            );
        }
    }
    let zone = std::sync::Mutex::new(Some(zone));
    let deadline = Instant::now() + Duration::from_secs(25);
    while app.plugins_state() == PluginsState::Adding {
        assert!(Instant::now() < deadline, "GPU plugin did not initialize");
        std::thread::sleep(Duration::from_millis(2));
    }
    app.finish();
    app.cleanup();
    let info = app.world().resource::<RenderAdapterInfo>();
    println!("Adapter {} ({:?})", info.name, info.backend);
    let mut target = Image::new_target_texture(size.0, size.1, TextureFormat::Rgba8UnormSrgb, None);
    target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let image = app.world_mut().resource_mut::<Assets<Image>>().add(target);
    let camera_image = image.clone();
    app.add_systems(
        Startup,
        move |mut commands: Commands,
              mut images: ResMut<Assets<Image>>,
              mut meshes: ResMut<Assets<Mesh>>,
              mut materials: ResMut<Assets<StandardMaterial>>,
              mut ambient: ResMut<GlobalAmbientLight>| {
            let zone = eq_client_core::locks::lock(&zone).take().unwrap();
            StaticScene::build(zone, false, &mut *images, &mut *meshes, &mut *materials)
                .spawn(&mut commands);
            crate::start_scene::spawn_lighting(&mut commands, &mut ambient);
            commands.spawn((
                Player,
                Transform::from_translation(feet),
                PlayerBody {
                    feet_offset: 0.0,
                    height: 6.0,
                    size: 6.0,
                },
            ));
            commands.spawn((
                Camera3d::default(),
                bevy::camera::RenderTarget::from(camera_image.clone()),
                Msaa::Off,
                Tonemapping::Linear,
                Projection::Perspective(PerspectiveProjection {
                    near: 1.0,
                    ..default()
                }),
                OrbitCamera {
                    focus: look,
                    radius: eye.distance(look),
                    yaw: 0.0,
                    pitch: 0.0,
                    pulled: None,
                    view: default(),
                    look: 0.0,
                },
                Transform::from_translation(eye).looking_at(look, Vec3::Y),
            ));
        },
    );
    app.add_systems(
        Update,
        (
            crate::daylight::update,
            lighting::update,
            gather,
            swap,
            follow_frames,
            lamps,
            grade,
            crate::gpu_assets::animate_terrain,
            crate::gpu_assets::animate_objects,
        )
            .chain()
            .before(crate::Stage::Present),
    );
    // The client's own near plane, at the surface of water above all.
    app.add_systems(
        Update,
        (|mut cameras: Query<(&OrbitCamera, &Transform, &mut Projection)>,
          liquids: crate::water::DrawnLiquids| {
            for (camera, view, mut projection) in &mut cameras {
                crate::camera::fit_view_projection(
                    &mut projection,
                    camera.radius,
                    None,
                    false,
                    view,
                    |eye, reach| liquids.clear(eye, reach),
                );
            }
        })
        .in_set(eq_client_state::Slot::Camera),
    );
    for _ in 0..frames {
        app.update();
    }
    app.world_mut()
        .spawn(Screenshot::image(image))
        .observe(save_to_disk(output.clone()))
        .observe(|_: On<ScreenshotCaptured>, mut done: ResMut<Captured>| done.0 = true);
    app.init_resource::<Captured>();
    let deadline = Instant::now() + Duration::from_secs(25);
    while !app.world().resource::<Captured>().0 {
        app.update();
        assert!(Instant::now() < deadline, "GPU screenshot did not arrive");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(output.is_file(), "snapshot was not saved");
}

#[derive(Default, Resource)]
struct Captured(bool);

fn flag(name: &str) -> bool {
    std::env::var(name).is_ok_and(|value| value == "1")
}

fn probe_fog() -> Fog {
    let raw = std::env::var("EQ_PROBE_FOG").unwrap_or_else(|_| "0,0,0,0,0".into());
    let [red, green, blue, near, far] = raw.split(',').collect::<Vec<_>>().try_into().unwrap();
    Fog {
        color: [red, green, blue].map(|channel| channel.trim().parse().unwrap()),
        near: near.trim().parse().unwrap(),
        far: far.trim().parse().unwrap(),
    }
}
