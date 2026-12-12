//! Opt-in real pixel checks, without a desktop window, network or game session.
use super::*;
use bevy::{
    app::PluginsState,
    render::{
        RenderPlugin,
        render_resource::{TextureFormat, TextureUsages},
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
};
use std::time::Instant;

#[derive(Resource, Default)]
struct Captured(Option<usize>);

fn capture(app: &mut App, image: &Handle<Image>) -> usize {
    for _ in 0..12 {
        app.update();
    }
    app.world_mut()
        .spawn(Screenshot::image(image.clone()))
        .observe(
            |event: On<ScreenshotCaptured>, mut result: ResMut<Captured>| {
                let bytes = event.image.data.as_ref().expect("screenshot pixels");
                result.0 = Some(
                    bytes
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .filter(|pixel| pixel[..3].iter().any(|v| *v > 4))
                        .count(),
                );
            },
        );
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        app.update();
        if let Some(count) = app.world_mut().resource_mut::<Captured>().0.take() {
            return count;
        }
        assert!(
            Instant::now() < deadline,
            "offscreen path capture did not arrive"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "one independent offscreen scene and its teardown control"
)]
fn visible_then_clear(loaded: LoadedStyle) {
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
    .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        Duration::from_millis(16),
    ))
    .insert_resource(ClearColor(Color::BLACK))
    .init_resource::<Captured>();
    register(&mut app);
    let deadline = Instant::now() + Duration::from_secs(20);
    while app.plugins_state() == PluginsState::Adding {
        assert!(Instant::now() < deadline, "GPU plugin did not initialize");
        std::thread::sleep(Duration::from_millis(2));
    }
    app.finish();
    app.cleanup();
    let mut target = Image::new_target_texture(512, 256, TextureFormat::Rgba8UnormSrgb, None);
    target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let image = app.world_mut().resource_mut::<Assets<Image>>().add(target);
    app.world_mut().spawn((
        Camera3d::default(),
        bevy::camera::RenderTarget::from(image.clone()),
        bevy::core_pipeline::tonemapping::Tonemapping::None,
        Msaa::Off,
        Transform::from_xyz(160.0, 12.0, 45.0).looking_at(Vec3::new(160.0, 3.125, 0.0), Vec3::Y),
    ));
    send(&mut app, Action::Admission(Some(7)));
    app.update();
    *app.world_mut().resource_mut::<PlayerSnapshot>() = PlayerSnapshot {
        admission: Some(7),
        feet_raw: Some([0.0; 3]),
        scaled_roffset: Some(3.125),
        skip_floor: Some(true),
    };
    ready(&mut app, loaded);
    send(&mut app, Action::Request { admission: 7 });
    send(
        &mut app,
        Action::Geometry {
            admission: 7,
            destination: [240.0, 0.0, 3.125],
            points: vec![[0.0, 0.0, 3.125], [120.0, 0.0, 3.125], [240.0, 0.0, 3.125]],
        },
    );
    let count = capture(&mut app, &image);
    assert!(count > 10, "path produced only {count} nonblack pixels");
    assert!(app.world().resource::<Status>().drawable(7));
    let mesh = app
        .world()
        .resource::<State>()
        .drawn
        .as_ref()
        .unwrap()
        .mesh
        .clone();
    send(&mut app, Action::End { admission: 7 });
    send(
        &mut app,
        Action::Geometry {
            admission: 7,
            destination: [240.0, 0.0, 3.125],
            points: vec![[0.0, 0.0, 3.125], [240.0, 0.0, 3.125]],
        },
    );
    let count = capture(&mut app, &image);
    assert!(count <= 4, "cleared path left {count} lit pixels");
    assert!(!app.world().resource::<Status>().drawable(7));
    assert!(app.world().resource::<Assets<Mesh>>().get(&mesh).is_none());
    send(&mut app, Action::Admission(None));
    app.update();
    assert_eq!(app.world().resource::<State>().materials.len(), 0);
    assert_eq!(app.world().resource::<State>().images.len(), 0);
}

#[test]
#[ignore = "requires a graphics adapter; no window or game session"]
fn offscreen_synthetic_find_path_draws_pixels_and_end_removes_them() {
    visible_then_clear(fixture(true));
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL and a graphics adapter; no window or game session"]
fn offscreen_installed_find_path_draws_pixels_and_end_removes_them() {
    let directory = std::env::var_os("EQ_PROBE_INSTALL").expect("set EQ_PROBE_INSTALL");
    let loaded = LoadedStyle::read_titanium(std::path::Path::new(&directory)).unwrap();
    assert_ne!(loaded.frames.len(), 0);
    // Body/route are controlled offline inputs, not an original character or
    // navigation measurement. Only style and pixels come from the installation.
    visible_then_clear(loaded);
}
