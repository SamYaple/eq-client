//! Opt-in comparison of real LDR/HDR material pixels, without a game or window.
use super::*;
use crate::{camera::OrbitCamera, online::OnlineState, options::OptionsState};
use bevy::{
    app::PluginsState,
    render::{
        RenderPlugin,
        render_resource::{TextureFormat, TextureUsages},
        view::{
            ColorGrading,
            screenshot::{Screenshot, ScreenshotCaptured},
        },
    },
};
use bevy::{camera::Hdr, core_pipeline::tonemapping::Tonemapping, post_process::bloom::Bloom};
use std::time::{Duration, Instant};

#[derive(Default, Resource)]
struct Captured(Option<[u8; 4]>);

fn pixel(app: &mut App, image: &Handle<Image>) -> [u8; 4] {
    for _ in 0..12 {
        app.update();
    }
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

fn grade(minute: u16) -> ColorGrading {
    let sky = eq_client_core::clock::ZoneSky {
        sky: 1,
        time_type: 1,
        fog: [eq_client_core::clock::Fog {
            color: [0; 3],
            near: 0.0,
            far: 0.0,
        }; 4],
    };
    let look = crate::daylight::day_night(eq_client_assets::clock::TITANIUM);
    let lit = crate::daylight::lighting(&sky, Some(minute), &look);
    let mut grade = ColorGrading::default();
    grade.global.exposure = lit.exposure;
    grade.global.post_saturation = lit.saturation;
    // As `daylight::apply` leaves it while no tone curve runs.
    grade.global.temperature = 0.0;
    grade
}

fn close(actual: [u8; 4], expected: [u8; 4], context: &str) {
    for channel in 0..3 {
        assert!(
            actual[channel].abs_diff(expected[channel]) <= 2,
            "{context}: {actual:?} vs {expected:?}"
        );
    }
    assert_eq!(actual[3], 255);
}

#[test]
#[ignore = "requires a GPU adapter, but no desktop window or game session"]
#[allow(clippy::too_many_lines)] // One isolated scene, then matched material comparisons.
fn offscreen_materials_match_ldr_grading_at_noon_dusk_and_night() {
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
    .insert_resource(OnlineState::new(true))
    .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()))
    .insert_resource(GlobalAmbientLight {
        brightness: 0.0,
        ..default()
    })
    .insert_resource(ClearColor(Color::BLACK));
    register(&mut app);
    crate::display_options::install(&mut app);
    let deadline = Instant::now() + Duration::from_secs(12);
    while app.plugins_state() == PluginsState::Adding {
        assert!(Instant::now() < deadline, "GPU plugin did not initialize");
        std::thread::sleep(Duration::from_millis(2));
    }
    app.finish();
    app.cleanup();
    let mut target = Image::new_target_texture(128, 64, TextureFormat::Rgba8UnormSrgb, None);
    target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let image = app.world_mut().resource_mut::<Assets<Image>>().add(target);
    let camera = app
        .world_mut()
        .spawn((
            Camera3d::default(),
            bevy::camera::RenderTarget::from(image.clone()),
            Tonemapping::Linear,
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
            Transform::from_xyz(0.0, 0.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
        ))
        .id();
    let mesh = app
        .world_mut()
        .resource_mut::<Assets<Mesh>>()
        .add(Rectangle::new(8.0, 8.0));
    let base = StandardMaterial {
        base_color: Color::srgb(0.35, 0.40, 0.25),
        unlit: true,
        ..default()
    };
    let plain = app
        .world_mut()
        .resource_mut::<Assets<StandardMaterial>>()
        .add(base.clone());
    let rich = app
        .world_mut()
        .resource_mut::<Assets<RichMaterial>>()
        .add(RichMaterial {
            base: StandardMaterial {
                unlit: false,
                ..base
            },
            extension: BaseLight {
                tint: LinearRgba::WHITE,
                limits: Vec4::new(1.5, 1.0, 0.0, 0.0),
            },
        });
    let surface = app
        .world_mut()
        .spawn((
            Mesh3d(mesh),
            MeshMaterial3d(plain.clone()),
            Transform::default(),
        ))
        .id();
    let look = crate::daylight::day_night(eq_client_assets::clock::TITANIUM);
    let dusk = u16::midpoint(look.dusk.0, look.dusk.1);
    for minute in [12 * 60, dusk, 0] {
        app.world_mut()
            .entity_mut(camera)
            .remove::<(Hdr, Bloom)>()
            .insert(grade(minute));
        app.world_mut()
            .entity_mut(surface)
            .remove::<MeshMaterial3d<RichMaterial>>()
            .insert(MeshMaterial3d(plain.clone()));
        let ldr = pixel(&mut app, &image);
        assert!(
            ldr[..3].iter().all(|channel| *channel > 8),
            "the mesh must draw: {ldr:?}"
        );
        app.world_mut().entity_mut(camera).insert(Hdr);
        let hdr_plain = pixel(&mut app, &image);
        app.world_mut()
            .entity_mut(surface)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert(MeshMaterial3d(rich.clone()));
        let hdr_rich = pixel(&mut app, &image);
        app.world_mut().entity_mut(camera).remove::<Hdr>();
        let ldr_rich = pixel(&mut app, &image);
        println!(
            "minute {minute}: plain LDR={ldr:?} HDR={hdr_plain:?}; rich LDR={ldr_rich:?} HDR={hdr_rich:?}"
        );
        close(hdr_plain, ldr, "plain HDR versus actual LDR material");
        close(ldr_rich, ldr, "zero-light rich versus actual LDR material");
        close(hdr_rich, ldr, "rich HDR versus actual LDR material");
        app.world_mut().entity_mut(camera).insert((
            Hdr,
            Bloom {
                intensity: 0.1,
                ..Bloom::NATURAL
            },
        ));
        let glowing = pixel(&mut app, &image);
        println!("minute {minute}: rich glow={glowing:?}");
        let sum = |rgb: [u8; 4]| {
            rgb[..3]
                .iter()
                .map(|channel| f32::from(*channel))
                .sum::<f32>()
        };
        for channel in 0..3 {
            assert!(
                (f32::from(glowing[channel]) / sum(glowing)
                    - f32::from(hdr_rich[channel]) / sum(hdr_rich))
                .abs()
                    < 0.02,
                "glow must not introduce a color cast: {glowing:?} vs {hdr_rich:?}"
            );
        }
    }
    verify_tone_pass(&mut app, camera, &image);
}

/// The engine still owns temperature/tint when a real HDR tone pass is active.
fn verify_tone_pass(app: &mut App, camera: Entity, image: &Handle<Image>) {
    app.world_mut()
        .entity_mut(camera)
        .remove::<Bloom>()
        .insert((Hdr, Tonemapping::ReinhardLuminance, ColorGrading::default()));
    let neutral = pixel(app, image);
    let mut cold = ColorGrading::default();
    cold.global.temperature = -0.12;
    app.world_mut().entity_mut(camera).insert(cold);
    let balanced = pixel(app, image);
    println!("HDR tone pass neutral={neutral:?} cold={balanced:?}");
    assert!(
        neutral[..3]
            .iter()
            .zip(&balanced[..3])
            .any(|(before, after)| before.abs_diff(*after) > 2),
        "the ordinary engine tone pass must retain its white balance"
    );
}
