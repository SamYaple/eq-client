//! A rich material must give its textures back when the zone goes.
use super::*;
use bevy::{
    asset::RenderAssetUsages,
    render::{
        RenderApp,
        error_handler::RenderErrorHandler,
        render_resource::{Extent3d, TextureDimension, TextureFormat},
        renderer::{RenderDevice, RenderInstance},
        settings::{WgpuFeatures, WgpuLimits, WgpuSettings, WgpuSettingsPriority},
    },
};

/// The textures the client holds on the GPU.
fn textures(app: &App) -> usize {
    let instance = app.sub_app(RenderApp).world().resource::<RenderInstance>();
    let report = instance.generate_report().expect("a GPU report");
    report.hub_report().textures.num_kept_from_user
}

/// Draws surfaces with a texture each, then takes them away as leaving a
/// zone does.
fn visit(app: &mut App, surfaces: u8) {
    let world = app.world_mut();
    let drawn: Vec<_> = (0..surfaces)
        .map(|shade| {
            let image = Image::new_fill(
                Extent3d {
                    width: 4,
                    height: 4,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                &[shade, 0, 0, 255],
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::RENDER_WORLD,
            );
            let image = world.resource_mut::<Assets<Image>>().add(image);
            let mesh = world
                .resource_mut::<Assets<Mesh>>()
                .add(Rectangle::new(1.0, 1.0));
            let material = world
                .resource_mut::<Assets<RichMaterial>>()
                .add(RichMaterial {
                    base: StandardMaterial {
                        base_color_texture: Some(image),
                        ..default()
                    },
                    extension: BaseLight {
                        tint: LinearRgba::WHITE,
                        limits: Vec4::ZERO,
                    },
                });
            world.spawn((Mesh3d(mesh), MeshMaterial3d(material))).id()
        })
        .collect();
    for _ in 0..6 {
        app.update();
    }
    for entity in drawn {
        app.world_mut().despawn(entity);
    }
    for _ in 0..6 {
        app.update();
    }
}

/// A small view of the surfaces.
fn camera(app: &mut App) {
    let target = Image::new_target_texture(64, 64, TextureFormat::Rgba8UnormSrgb, None);
    let target = app.world_mut().resource_mut::<Assets<Image>>().add(target);
    app.world_mut().spawn((
        Camera3d::default(),
        bevy::camera::RenderTarget::from(target),
        Transform::from_xyz(0.0, 0.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

/// Direct3D 12 allows fewer samplers in a binding array than the standard
/// material asks for, so that half of a rich material is not bindless there.
/// Both halves have to agree, or the client closes on the first surface.
#[test]
#[ignore = "requires a graphics adapter; no window or game session"]
fn rich_surfaces_draw_where_the_standard_material_cannot_be_bindless() {
    let settings = WgpuSettings {
        priority: WgpuSettingsPriority::WebGPU,
        features: WgpuFeatures::TEXTURE_BINDING_ARRAY
            | WgpuFeatures::PARTIALLY_BOUND_BINDING_ARRAY
            | WgpuFeatures::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING,
        limits: WgpuLimits {
            max_binding_array_elements_per_shader_stage: 500_000,
            max_binding_array_sampler_elements_per_shader_stage: 2048,
            ..default()
        },
        ..default()
    };
    let mut app = crate::testing::gpu_app_with(settings, register);
    let device = app.sub_app(RenderApp).world().resource::<RenderDevice>();
    assert!(!StandardMaterial::bindless_supported(device));
    assert!(!RichMaterial::bindless_supported(device));
    app.insert_resource(RenderErrorHandler(|error, _, _| {
        panic!("the renderer stopped: {}", error.description)
    }));
    camera(&mut app);
    visit(&mut app, 4);
}

#[test]
#[ignore = "requires a graphics adapter; no window or game session"]
fn a_departed_zones_textures_leave_the_gpu() {
    let mut app = crate::testing::gpu_app(register);
    camera(&mut app);
    visit(&mut app, 20);
    let settled = textures(&app);
    for _ in 0..3 {
        visit(&mut app, 20);
    }
    assert_eq!(textures(&app), settled, "three visits kept textures");
}

/// In a zone with a day no tone curve follows, so a strong light fills the room
/// the base leaves and stops there: the texture's shades stay apart.
#[test]
#[ignore = "requires a graphics adapter; no window or game session"]
fn a_strong_light_leaves_a_texture_its_shades_by_day() {
    let mut app = crate::testing::gpu_app(register);
    let target = crate::testing::target(&mut app);
    app.world_mut().spawn((
        Camera3d::default(),
        bevy::camera::RenderTarget::from(target.clone()),
        Tonemapping::Linear,
        Msaa::Off,
        Transform::from_xyz(0.0, 0.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    app.world_mut().spawn((
        PointLight {
            intensity: 1e9,
            range: 100.0,
            ..default()
        },
        Transform::from_xyz(0.0, 0.0, 3.0),
    ));
    let mesh = Mesh::from(Rectangle::new(8.0, 8.0));
    let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(mesh);
    let mut drawn = |shade: u8, by_room: f32| {
        let material = RichMaterial {
            base: Color::srgb_u8(shade, shade, shade).into(),
            extension: BaseLight {
                tint: LinearRgba::gray(0.3),
                limits: Vec4::new(1.5, 0.0, 0.0, by_room),
            },
        };
        let material = app
            .world_mut()
            .resource_mut::<Assets<RichMaterial>>()
            .add(material);
        let surface = app
            .world_mut()
            .spawn((Mesh3d(mesh.clone()), MeshMaterial3d(material)))
            .id();
        let pixel = crate::testing::pixel(&mut app, &target);
        app.world_mut().despawn(surface);
        pixel[1]
    };
    for shade in [120, 220] {
        let lit = drawn(shade, 1.0);
        assert!(lit.abs_diff(shade) <= 2, "{shade} drawn {lit}");
    }
    assert_eq!(drawn(220, 0.0), 255);
}
