//! The 3D world of the client: the zone scene, its collision and navigation
//! mesh, and the models drawn in it.
//!
//! What sits here builds and keeps what is drawn in the world and what
//! walkers and falls meet in it. It reads the session-wide state
//! (`eq-client-state`) and never a window, a skin or the HUD: the renderer
//! builds on this crate, and this crate depends on none of its features.
#![allow(
    clippy::needless_pass_by_value,
    reason = "Bevy systems take their parameters by value; one crate-wide allowance replaces one per system"
)]
pub mod actor_light;
pub mod asset_loads;
pub mod blended_ground;
pub mod body_model;
pub mod breath;
pub mod camera;
pub mod character;
pub mod daylight;
pub mod display_fog;
pub mod display_options;
pub mod doors;
pub mod drawn;
pub mod entities;
pub mod find_path;
pub mod gpu_assets;
pub mod ground;
pub mod item_models;
pub mod lighting;
pub mod names;
pub mod online;
pub mod picking;
pub mod projectiles;
pub mod rich_light;
pub mod scene;
pub mod scene_collision;
pub mod shader_edits;
pub mod sky;
pub mod staged;
pub mod static_batch;
pub mod static_scene;
pub mod surface_shapes;
pub mod transforms;
pub mod underwater;
pub mod water;
pub mod weather;
pub mod zone;
pub mod zone_light;
pub mod zone_navmesh;

/// What the crate's app-driving tests start from.
#[cfg(test)]
mod testing {
    use bevy::prelude::*;

    /// An offline app with the clocks, the session and the spell names the
    /// world's systems read: a test adds the systems it exercises.
    pub(crate) fn app() -> App {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Time<Real>>()
            .init_resource::<eq_client_state::spell_names::SpellNames>()
            .insert_resource(crate::online::OnlineState::new(false));
        app
    }

    /// An app that draws on this machine's graphics adapter without a window,
    /// once `register` has added what the test draws with. The render world
    /// stays in the app, where a test can read it.
    pub(crate) fn gpu_app(register: impl FnOnce(&mut App)) -> App {
        gpu_app_with(bevy::render::settings::WgpuSettings::default(), register)
    }

    /// The same, on an adapter held to `settings`, such as the limits of
    /// another graphics interface.
    pub(crate) fn gpu_app_with(
        settings: bevy::render::settings::WgpuSettings,
        register: impl FnOnce(&mut App),
    ) -> App {
        use std::time::{Duration, Instant};
        let mut app = App::new();
        app.add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: None,
                    ..default()
                })
                .set(bevy::render::RenderPlugin {
                    synchronous_pipeline_compilation: true,
                    render_creation: settings.into(),
                    ..default()
                })
                .disable::<bevy::winit::WinitPlugin>()
                .disable::<bevy::audio::AudioPlugin>()
                .disable::<bevy::render::pipelined_rendering::PipelinedRenderingPlugin>(),
        );
        register(&mut app);
        let deadline = Instant::now() + Duration::from_secs(20);
        while app.plugins_state() == bevy::app::PluginsState::Adding {
            assert!(Instant::now() < deadline, "GPU plugin did not initialize");
            std::thread::sleep(Duration::from_millis(2));
        }
        app.finish();
        app.cleanup();
        app.init_resource::<Captured>();
        app
    }

    /// The limits Direct3D 12 gives, under which Bevy's standard material can't
    /// be bindless.
    pub(crate) fn direct3d() -> bevy::render::settings::WgpuSettings {
        use bevy::render::settings::{
            WgpuFeatures, WgpuLimits, WgpuSettings, WgpuSettingsPriority,
        };
        WgpuSettings {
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
        }
    }

    /// The pixel a screenshot brought back.
    #[derive(Default, Resource)]
    struct Captured(Option<[u8; 4]>);

    /// A picture for a camera to draw on, which [`pixel`] can read.
    pub(crate) fn target(app: &mut App) -> Handle<Image> {
        use bevy::render::render_resource::{TextureFormat, TextureUsages};
        let mut target = Image::new_target_texture(64, 64, TextureFormat::Rgba8UnormSrgb, None);
        target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        app.world_mut().resource_mut::<Assets<Image>>().add(target)
    }

    /// The middle pixel of [`target`]'s picture, once what was last changed is
    /// drawn.
    pub(crate) fn pixel(app: &mut App, image: &Handle<Image>) -> [u8; 4] {
        use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
        use std::time::{Duration, Instant};
        for _ in 0..12 {
            app.update();
        }
        app.world_mut()
            .spawn(Screenshot::image(image.clone()))
            .observe(
                |event: On<ScreenshotCaptured>, mut pixels: ResMut<Captured>| {
                    let bytes = event.image.data.as_ref().expect("pixel data");
                    let middle =
                        bytes.len() / 2 + usize::try_from(event.image.width()).unwrap() * 2;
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
}
