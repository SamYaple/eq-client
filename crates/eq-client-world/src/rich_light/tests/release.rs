//! A rich material must give its textures back when the zone goes.
use super::*;
use bevy::{
    app::PluginsState,
    asset::RenderAssetUsages,
    render::{
        RenderApp, RenderPlugin,
        pipelined_rendering::PipelinedRenderingPlugin,
        render_resource::{
            BindlessIndex, BindlessResourceType, Extent3d, TextureDimension, TextureFormat,
        },
        renderer::RenderInstance,
    },
};
use std::time::{Duration, Instant};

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

#[test]
#[ignore = "requires a graphics adapter; no window or game session"]
fn a_departed_zones_textures_leave_the_gpu() {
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
            .disable::<bevy::audio::AudioPlugin>()
            // Keeps the render world in the app, where the test reads it.
            .disable::<PipelinedRenderingPlugin>(),
    );
    register(&mut app);
    let deadline = Instant::now() + Duration::from_secs(20);
    while app.plugins_state() == PluginsState::Adding {
        assert!(Instant::now() < deadline, "GPU plugin did not initialize");
        std::thread::sleep(Duration::from_millis(2));
    }
    app.finish();
    app.cleanup();
    let target = Image::new_target_texture(64, 64, TextureFormat::Rgba8UnormSrgb, None);
    let target = app.world_mut().resource_mut::<Assets<Image>>().add(target);
    app.world_mut().spawn((
        Camera3d::default(),
        bevy::camera::RenderTarget::from(target),
        Transform::from_xyz(0.0, 0.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    visit(&mut app, 20);
    let settled = textures(&app);
    for _ in 0..3 {
        visit(&mut app, 20);
    }
    assert_eq!(textures(&app), settled, "three visits kept textures");
}
