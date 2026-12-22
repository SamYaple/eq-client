//! Whether the liquids reach the screen, from the shader to the camera's own
//! settings. A shader Bevy can't compile only logs an error and draws nothing.
use super::*;
use bevy::{
    core_pipeline::tonemapping::Tonemapping,
    render::{
        render_resource::{TextureFormat, TextureUsages},
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
};
use std::time::{Duration, Instant};

#[derive(Resource, Default)]
struct Captured(Option<[u8; 3]>);

/// The middle pixel, once what was just spawned has had time to load.
fn middle(app: &mut App, target: &Handle<Image>) -> [u8; 3] {
    for _ in 0..12 {
        app.update();
    }
    app.world_mut()
        .spawn(Screenshot::image(target.clone()))
        .observe(
            |event: On<ScreenshotCaptured>, mut pixel: ResMut<Captured>| {
                let bytes = event.image.data.as_ref().expect("pixel data");
                let at = bytes.len() / 2 + usize::try_from(event.image.width()).unwrap() * 2;
                pixel.0 = Some(bytes[at..at + 3].try_into().unwrap());
            },
        );
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        app.update();
        if let Some(pixel) = app.world_mut().resource_mut::<Captured>().0.take() {
            return pixel;
        }
        assert!(Instant::now() < deadline, "no screenshot");
    }
}

#[test]
#[ignore = "requires a GPU adapter, but no desktop window or game session"]
fn water_and_lava_draw_over_the_ground_below() {
    let mut app = crate::testing::gpu_app(|app| {
        material(app);
        app.init_resource::<eq_client_state::options::OptionsState>()
            .init_resource::<Captured>()
            .add_systems(Update, depth);
    });
    app.world_mut()
        .resource_mut::<eq_client_state::options::OptionsState>()
        .options
        .qol
        .set(Fix::BetterWater, true);
    let mut target = Image::new_target_texture(64, 64, TextureFormat::Rgba8UnormSrgb, None);
    target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let mut images = app.world_mut().resource_mut::<Assets<Image>>();
    let target = images.add(target);
    let frame = images.add(Image::default());
    let mesh = Mesh::from(Plane3d::new(Vec3::Y, Vec2::splat(50.0)));
    let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(mesh);
    let ground = StandardMaterial {
        base_color: Color::srgb(0.1, 0.8, 0.1),
        unlit: true,
        ..default()
    };
    let ground = app
        .world_mut()
        .resource_mut::<Assets<StandardMaterial>>()
        .add(ground);
    app.world_mut().spawn((
        crate::camera::OrbitCamera {
            focus: Vec3::ZERO,
            radius: 10.0,
            yaw: 0.0,
            pitch: 0.0,
            pulled: None,
            view: default(),
            look: 0.0,
        },
        bevy::camera::RenderTarget::from(target.clone()),
        Tonemapping::Linear,
        Msaa::Off,
        Transform::from_xyz(0.0, 8.0, 10.0).looking_at(Vec3::ZERO, Vec3::Y),
        Camera3d::default(),
    ));
    app.world_mut().spawn((
        Mesh3d(mesh.clone()),
        MeshMaterial3d(ground),
        Transform::from_xyz(0.0, -6.0, 0.0),
    ));
    let bare = middle(&mut app, &target);
    assert!(bare[1] > 150 && bare[2] < 60, "the ground: {bare:?}");
    for liquid in [Liquid::Water, Liquid::Lava] {
        let look = new_look(&WaterSurface::new(liquid, vec![frame.clone()], None), None);
        let look = app
            .world_mut()
            .resource_mut::<Assets<WaterMaterial>>()
            .add(look);
        let surface = app
            .world_mut()
            .spawn((Mesh3d(mesh.clone()), MeshMaterial3d(look)))
            .id();
        let drawn = middle(&mut app, &target);
        assert!(
            drawn[2] > bare[2] + 60,
            "{liquid:?} is {drawn:?} over {bare:?}"
        );
        app.world_mut().despawn(surface);
    }
}
