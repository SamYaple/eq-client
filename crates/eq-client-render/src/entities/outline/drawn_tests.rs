//! Whether a tracked model's outline reaches the screen, without a window. A
//! shader Bevy can't compile only logs, and then nothing is drawn.
use super::*;
use bevy::{
    app::PluginsState,
    render::{
        RenderPlugin,
        render_resource::TextureUsages,
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
};
use std::time::{Duration, Instant};

#[derive(Default, Resource)]
struct Captured(Option<Vec<[u8; 4]>>);

/// The middle row, once what was just changed has had time to be drawn.
fn row(app: &mut App, target: &Handle<Image>) -> Vec<[u8; 4]> {
    for _ in 0..12 {
        app.update();
    }
    app.world_mut()
        .spawn(Screenshot::image(target.clone()))
        .observe(
            |event: On<ScreenshotCaptured>, mut taken: ResMut<Captured>| {
                let bytes = event.image.data.as_ref().expect("pixel data");
                let width = usize::try_from(event.image.width()).unwrap() * 4;
                let start = width * usize::try_from(event.image.height() / 2).unwrap();
                taken.0 = Some(bytes[start..start + width].as_chunks::<4>().0.to_vec());
            },
        );
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        app.update();
        if let Some(row) = app.world_mut().resource_mut::<Captured>().0.take() {
            return row;
        }
        assert!(Instant::now() < deadline, "no screenshot");
    }
}

#[test]
#[ignore = "requires a GPU adapter, but no desktop window or game session"]
fn a_tracked_model_is_outlined() {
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
    .insert_resource(ClearColor(Color::BLACK))
    .add_systems(Update, (sync_layers, composite).chain());
    install_shader(&mut app);
    crate::viewport::testing::interface(&mut app);
    let deadline = Instant::now() + Duration::from_secs(20);
    while app.plugins_state() == PluginsState::Adding {
        assert!(Instant::now() < deadline, "GPU plugin did not initialize");
        std::thread::yield_now();
    }
    app.finish();
    app.cleanup();
    let mut target = Image::new_target_texture(128, 64, TextureFormat::Rgba8UnormSrgb, None);
    target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let target = app.world_mut().resource_mut::<Assets<Image>>().add(target);
    let mesh = app
        .world_mut()
        .resource_mut::<Assets<Mesh>>()
        .add(Sphere::new(1.0));
    let material = app
        .world_mut()
        .resource_mut::<Assets<StandardMaterial>>()
        .add(StandardMaterial {
            base_color: Color::srgb(0.1, 0.2, 0.6),
            unlit: true,
            ..default()
        });
    crate::viewport::testing::offscreen(&mut app, &target, UVec2::new(128, 64));
    app.world_mut().spawn((
        Camera3d::default(),
        RenderTarget::from(target.clone()),
        Tonemapping::Linear,
        Msaa::Off,
        Transform::from_xyz(0.0, 0.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
        OrbitCamera {
            focus: Vec3::ZERO,
            radius: 4.0,
            yaw: 0.0,
            pitch: 0.0,
            pulled: None,
            view: default(),
            look: 0.0,
        },
    ));
    let model = app
        .world_mut()
        .spawn((Mesh3d(mesh), MeshMaterial3d(material)))
        .id();
    let plain = row(&mut app, &target);
    let left = plain
        .iter()
        .position(|&[_, _, blue, _]| blue > 100)
        .unwrap();
    app.world_mut()
        .resource_mut::<Mask>()
        .selected
        .insert(model);
    let shown = row(&mut app, &target);
    let ink = TRACKED_INK.to_srgba().to_u8_array_no_alpha();
    let [red, green, _, _] = shown[left - 1];
    assert!(
        red > ink[0] / 2 && green > ink[1] / 2,
        "beside the model: {:?} for {ink:?}",
        shown[left - 1]
    );
    // Only its edge: not the model itself, and nothing away from it.
    assert_eq!(shown[left + 4], plain[left + 4]);
    assert_eq!(shown[left - 6], plain[left - 6]);

    app.world_mut().resource_mut::<Mask>().selected.clear();
    assert_eq!(row(&mut app, &target), plain);
}
