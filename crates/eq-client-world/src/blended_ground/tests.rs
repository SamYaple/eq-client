use super::*;
use bevy::{
    asset::RenderAssetUsages,
    core_pipeline::tonemapping::Tonemapping,
    render::{
        render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages},
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
};
use std::time::{Duration, Instant};

const PICTURES: [[u8; 3]; 3] = [[100, 80, 60], [40, 60, 120], [140, 120, 100]];

/// What the original shows, on the display's 0-255 scale, of ground by its
/// shares and its light beside the grey.
fn blended(shares: [f32; 2], light: f32) -> [f32; 3] {
    let [first, second, coverage] = PICTURES.map(|rgb| rgb.map(|value| f32::from(value) / 255.0));
    std::array::from_fn(|channel| {
        let mixed = first[channel] * shares[0].clamp(0.0, 1.0)
            + second[channel] * shares[1].clamp(0.0, 1.0);
        (mixed * 2.0 * coverage[channel] * light * 128.0 / 255.0).min(1.0) * 255.0
    })
}

fn picture(rgb: [u8; 3]) -> Image {
    let [red, green, blue] = rgb;
    Image::new_fill(
        Extent3d {
            width: 4,
            height: 4,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[red, green, blue, 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

#[test]
fn a_ground_is_dressed_once_and_again_after_its_pictures_change() {
    let mut app = crate::testing::app();
    app.init_resource::<Assets<StandardMaterial>>()
        .init_resource::<Assets<GroundMaterial>>()
        .init_resource::<Assets<Image>>()
        .init_resource::<RichState>()
        .init_resource::<Tuning>()
        .add_systems(Update, dress);
    let world = app.world_mut();
    let mut images = world.resource_mut::<Assets<Image>>();
    let [first, second, coverage] = PICTURES.map(|rgb| images.add(picture(rgb)));
    let plain = world
        .resource_mut::<Assets<StandardMaterial>>()
        .add(StandardMaterial::from(first));
    let ground = world
        .spawn((
            BlendedGround::new(second, coverage.clone(), 0.05),
            MeshMaterial3d(plain.clone()),
        ))
        .id();
    let worn = |app: &App| {
        let entity = app.world().entity(ground);
        assert!(!entity.contains::<MeshMaterial3d<StandardMaterial>>());
        entity
            .get::<MeshMaterial3d<GroundMaterial>>()
            .unwrap()
            .0
            .id()
    };
    app.update();
    let before = worn(&app);
    app.update();
    assert_eq!(worn(&app), before);
    let next = app
        .world_mut()
        .resource_mut::<Assets<Image>>()
        .add(picture([9; 3]));
    replace_pictures(app.world_mut(), ground, [next.clone(), coverage]);
    let entity = app.world().entity(ground);
    assert_eq!(
        entity.get::<MeshMaterial3d<StandardMaterial>>().unwrap().0,
        plain
    );
    assert!(!entity.contains::<MeshMaterial3d<GroundMaterial>>());
    app.update();
    let after = worn(&app);
    assert_ne!(after, before);
    let materials = app.world().resource::<Assets<GroundMaterial>>();
    assert_eq!(materials.get(after).unwrap().extension.second, next);
}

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
                let bytes = event.image.data.as_ref().expect("pixel data");
                let middle = bytes.len() / 2 + usize::try_from(event.image.width()).unwrap() * 2;
                pixels.0 = Some(bytes[middle..middle + 4].try_into().unwrap());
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
fn a_ground_is_drawn_from_both_pictures_by_its_shares_under_either_light() {
    let mut app = crate::testing::gpu_app(|app| {
        crate::rich_light::register(app);
        register(app);
        app.init_resource::<Captured>()
            .insert_resource(ClearColor(Color::BLACK))
            .add_systems(Update, dress);
    });
    let mut target = Image::new_target_texture(64, 64, TextureFormat::Rgba8UnormSrgb, None);
    target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let mut images = app.world_mut().resource_mut::<Assets<Image>>();
    let target = images.add(target);
    let [first, second, coverage] = PICTURES.map(|rgb| images.add(picture(rgb)));
    app.world_mut().spawn((
        Camera3d::default(),
        bevy::camera::RenderTarget::from(target.clone()),
        Tonemapping::Linear,
        Msaa::Off,
        Transform::from_xyz(0.0, 0.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    for (active, shares, light) in [
        (false, [1.0, 0.0], 1.0),
        (false, [0.25, 0.75], 1.0),
        (false, [1.0, 1.0], 1.0),
        (false, [1.5, -0.5], 1.0),
        (true, [0.25, 0.75], 1.0),
        (false, [1.0, 1.0], 0.4),
        (false, [1.0, 1.0], 1.6),
    ] {
        app.world_mut()
            .resource_mut::<RichState>()
            .set_active(active);
        let mesh = Mesh::from(Rectangle::new(8.0, 8.0))
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, vec![shares; 4])
            .with_inserted_attribute(
                Mesh::ATTRIBUTE_COLOR,
                vec![Color::srgb(light, light, light).to_linear().to_f32_array(); 4],
            );
        let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(mesh);
        let plain = StandardMaterial {
            unlit: true,
            ..StandardMaterial::from(first.clone())
        };
        let plain = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(plain);
        let ground = app
            .world_mut()
            .spawn((
                Mesh3d(mesh),
                MeshMaterial3d(plain),
                BlendedGround::new(second.clone(), coverage.clone(), 0.05),
            ))
            .id();
        let drawn = pixel(&mut app, &target);
        let expected = blended(shares, light);
        println!("active {active}, shares {shares:?}, light {light}: {drawn:?} for {expected:?}");
        for (drawn, expected) in drawn.into_iter().zip(expected) {
            assert!((f32::from(drawn) - expected).abs() <= 3.0);
        }
        app.world_mut().despawn(ground);
    }
}
