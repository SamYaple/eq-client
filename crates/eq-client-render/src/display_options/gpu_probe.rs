//! Opt-in GPU pixel readback without a native window, login or session.
use super::*;
use bevy::{
    app::PluginsState,
    core_pipeline::tonemapping::Tonemapping,
    render::{
        RenderPlugin,
        render_resource::{TextureFormat, TextureUsages},
        renderer::RenderAdapterInfo,
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
};
use eq_client_core::{
    WorldEvent,
    clock::{Fog, ZoneSky},
    options::{DisplayChoice, Level},
};
use std::time::{Duration, Instant};

const CLEAR: Color = Color::srgb(0.25, 0.25, 0.25);

#[derive(Default, Resource)]
struct Captured(Option<[u8; 4]>);

fn warm(app: &mut App) {
    for _ in 0..12 {
        app.update();
    }
}

fn pixel(app: &mut App, image: &Handle<Image>) -> [u8; 4] {
    warm(app);
    app.world_mut()
        .spawn(Screenshot::image(image.clone()))
        .observe(
            |event: On<ScreenshotCaptured>, mut pixels: ResMut<Captured>| {
                let width: usize = event.image.width().try_into().unwrap();
                let height: usize = event.image.height().try_into().unwrap();
                let middle = (width * (height / 2) + width / 2) * 4;
                let bytes = event.image.data.as_ref().expect("pixel data");
                pixels.0 = Some(bytes[middle..middle + 4].try_into().unwrap());
            },
        );
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        app.update();
        if let Some(value) = app.world_mut().resource_mut::<Captured>().0.take() {
            return value;
        }
        assert!(Instant::now() < deadline, "GPU screenshot did not arrive");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
#[ignore = "requires a GPU adapter, but no desktop window or game session"]
fn offscreen_display_gamma_and_sky_change_real_gpu_pixels() {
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
    )
    .init_resource::<Captured>()
    .init_resource::<OptionsState>()
    .insert_resource(ClearColor(CLEAR));
    let mut online = OnlineState::new(true);
    crate::online::testing::admit(&mut online, 7, crate::online::testing::player(12));
    crate::online::testing::news(
        &mut online,
        [WorldEvent::Sky(ZoneSky {
            sky: 1,
            time_type: 4,
            fog: [Fog {
                color: [50, 63, 77],
                near: 0.0,
                far: 100.0,
            }; 4],
        })],
    );
    app.insert_resource(online);
    // Use the production Gamma/Sky plugins and their ordinary systems. The
    // isolated view has no scene entities or input to clip.
    eq_client_world::sky::install(&mut app);
    install_gamma(&mut app);
    let deadline = Instant::now() + Duration::from_secs(12);
    while app.plugins_state() == PluginsState::Adding {
        assert!(Instant::now() < deadline, "GPU plugin did not initialize");
        std::thread::sleep(Duration::from_millis(2));
    }
    app.finish();
    app.cleanup();
    let info = app.world().resource::<RenderAdapterInfo>();
    println!("Display GPU adapter {} ({:?})", info.name, info.backend);
    let mut target = Image::new_target_texture(128, 64, TextureFormat::Rgba8UnormSrgb, None);
    target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let image = app.world_mut().resource_mut::<Assets<Image>>().add(target);
    let camera = app
        .world_mut()
        .spawn((
            Camera3d::default(),
            bevy::camera::RenderTarget::from(image.clone()),
            Tonemapping::None,
            Msaa::Off,
            OrbitCamera {
                focus: Vec3::ZERO,
                radius: 4.0,
                yaw: 0.0,
                pitch: 0.0,
                pulled: None,
                view: default(),
                look: 0.0,
            },
            Transform::from_xyz(0.0, 0.0, 4.0).looking_to(Vec3::new(0.4, 0.55, -1.0), Vec3::Y),
        ))
        .id();

    let set = |app: &mut App, gamma, sky| {
        let mut options = app.world_mut().resource_mut::<OptionsState>();
        options.options.set_level(Level::Gamma, gamma);
        options.options.presentation.select(DisplayChoice::Sky, sky);
    };
    set(&mut app, 100, 0);
    let neutral = pixel(&mut app, &image);
    set(&mut app, 200, 0);
    let bright = pixel(&mut app, &image);
    set(&mut app, 50, 0);
    let dark = pixel(&mut app, &image);
    set(&mut app, 100, 1);
    let clear_sky = pixel(&mut app, &image);
    set(&mut app, 100, 0);
    let restored = pixel(&mut app, &image);
    println!(
        "Display RGBA neutral={neutral:?} bright={bright:?} dark={dark:?} sky={clear_sky:?} restored={restored:?}"
    );
    assert!(neutral[0] > 30 && neutral[0] < 145);
    assert!(bright[0] > neutral[0] + 12);
    assert!(dark[0] + 12 < neutral[0]);
    assert!(clear_sky[0] > 30, "outdoor sky must not render black");
    assert!(
        clear_sky[2] > clear_sky[0] + 6,
        "offscreen sky color {clear_sky:?}"
    );
    assert_ne!(clear_sky[..3], neutral[..3]);
    assert_eq!(restored, neutral);

    verify_curve_free_hdr(&mut app, camera, &image, neutral);
}

fn verify_curve_free_hdr(app: &mut App, camera: Entity, image: &Handle<Image>, neutral: [u8; 4]) {
    let mut night = ColorGrading::default();
    night.global.exposure = -2.0;
    night.global.post_saturation = 0.6;
    app.world_mut()
        .entity_mut(camera)
        .insert((Hdr, night.clone()));
    let hdr_night = pixel(app, image);
    println!("Curve-free HDR with -2 stops RGBA {hdr_night:?}");
    assert!(hdr_night[0] > 15 && hdr_night[0] < neutral[0] - 20);
    verify_white_balance(app, camera, image, &night, hdr_night);
    app.world_mut().entity_mut(camera).remove::<Hdr>();
    assert_eq!(pixel(app, image), neutral);
}

/// Temperature/tint are absent from the ordinary LDR material feature set.
/// The HDR/None repair must not add them while retaining exposure/saturation.
fn verify_white_balance(
    app: &mut App,
    camera: Entity,
    image: &Handle<Image>,
    night: &ColorGrading,
    neutral: [u8; 4],
) {
    for (temperature, tint) in [(-0.12, 0.0), (0.15, 0.0), (0.0, 0.05), (0.0, 0.0)] {
        let mut grade = night.clone();
        grade.global.temperature = temperature;
        grade.global.tint = tint;
        app.world_mut().entity_mut(camera).insert(grade);
        let actual = pixel(app, image);
        println!("HDR/None temperature {temperature}/{tint}: {actual:?}");
        assert_eq!(actual, neutral, "retain the LDR grading feature subset");
    }
}
