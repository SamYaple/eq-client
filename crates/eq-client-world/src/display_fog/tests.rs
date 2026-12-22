use super::*;
use crate::testing;
use bevy::{core_pipeline::tonemapping::Tonemapping, render::settings::WgpuSettings};

#[test]
fn bevy_s_fog_still_holds_the_lines_this_client_edits() {
    // Nothing is drawn, so no graphics adapter is needed.
    let settings = WgpuSettings {
        backends: None,
        ..default()
    };
    let mut app = testing::gpu_app_with(settings, install);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    app.update();
    while app.world().contains_resource::<Waiting>() {
        assert!(std::time::Instant::now() < deadline, "no shaders");
        std::thread::yield_now();
        app.update();
    }
    let shaders = app.world().resource::<Assets<Shader>>();
    for edit in &EDITS {
        let found = shaders
            .iter()
            .filter(|(_, shader)| shader.source.as_str().contains(edit.ours));
        assert_eq!(found.count(), 1, "{}", edit.shader);
    }
}

#[test]
#[ignore = "requires a GPU adapter, but no desktop window or game session"]
fn the_fog_mixes_the_display_s_values_by_the_depth() {
    const FOG: [u8; 3] = [200, 100, 0];
    const WALL: [u8; 3] = [0, 40, 250];
    let mut app = testing::gpu_app(|app| {
        install(app);
        app.insert_resource(ClearColor(Color::BLACK));
    });
    let target = testing::target(&mut app);
    let [tint, wall] = [FOG, WALL].map(|[red, green, blue]| Color::srgb_u8(red, green, blue));
    let camera = app
        .world_mut()
        .spawn((
            Camera3d::default(),
            bevy::camera::RenderTarget::from(target.clone()),
            Tonemapping::None,
            Msaa::Off,
            DistanceFog {
                color: tint,
                directional_light_color: Color::NONE,
                falloff: FogFalloff::Linear {
                    start: 10.0,
                    end: 30.0,
                },
                ..default()
            },
        ))
        .id();
    let mesh = Mesh::from(Rectangle::new(400.0, 400.0));
    let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(mesh);
    let material = StandardMaterial {
        base_color: wall,
        unlit: true,
        ..default()
    };
    let material = app
        .world_mut()
        .resource_mut::<Assets<StandardMaterial>>()
        .add(material);
    app.world_mut().spawn((
        Mesh3d(mesh),
        MeshMaterial3d(material),
        Transform::from_xyz(0.0, 0.0, -20.0),
    ));
    // Half the fog in the middle of the picture, and at its corner too, which
    // is farther from the eye but no deeper.
    for corner in [false, true] {
        if corner {
            let projection = PerspectiveProjection {
                fov: 1.6,
                ..default()
            };
            app.world_mut()
                .entity_mut(camera)
                .insert(Projection::from(projection))
                .insert(bevy::camera::Camera {
                    sub_camera_view: Some(bevy::camera::SubCameraView {
                        full_size: UVec2::splat(640),
                        offset: Vec2::ZERO,
                        size: UVec2::splat(64),
                    }),
                    ..default()
                });
        }
        let drawn = testing::pixel(&mut app, &target);
        println!("corner {corner}: {drawn:?}");
        for (drawn, (fog, wall)) in drawn.into_iter().zip(FOG.into_iter().zip(WALL)) {
            let half = f32::from(fog).midpoint(f32::from(wall));
            assert!((f32::from(drawn) - half).abs() <= 2.0, "{drawn} for {half}");
        }
    }
}
