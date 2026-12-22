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
pub mod asset_loads;
pub mod blended_ground;
pub mod body_model;
pub mod breath;
pub mod camera;
pub mod character;
pub mod daylight;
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
pub mod sky;
pub mod staged;
pub mod static_batch;
pub mod static_scene;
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
        app
    }
}
