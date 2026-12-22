//! A rich material must give its textures back when the zone goes.
use super::*;
use bevy::{
    asset::RenderAssetUsages,
    render::{
        RenderApp,
        error_handler::RenderErrorHandler,
        render_resource::{
            BindlessIndex, BindlessResourceType, Extent3d, TextureDimension, TextureFormat,
        },
        renderer::{RenderDevice, RenderInstance},
        settings::{WgpuFeatures, WgpuLimits, WgpuSettings, WgpuSettingsPriority},
    },
};

#[test]
fn the_last_index_table_covers_every_binding_so_bevy_frees_them_all() {
    let bindless = RichMaterial::bindless_descriptor().expect("a bindless material");
    let last = bindless.index_tables.last().expect("an index table");
    let mut textures = 0;
    for (index, kind) in (0..).zip(bindless.resources.iter()) {
        if *kind == BindlessResourceType::None {
            continue;
        }
        textures += usize::from(*kind == BindlessResourceType::Texture2d);
        assert!(
            last.indices.contains(&BindlessIndex(index)),
            "binding {index} ({kind:?}) is outside the last table"
        );
    }
    assert!(textures > 0, "the standard material's textures are listed");
}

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
