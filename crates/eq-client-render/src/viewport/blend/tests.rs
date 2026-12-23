use super::*;
use bevy::render::{RenderPlugin, settings::WgpuSettings};

/// A new Bevy may not hold them any more, and those parts would be too dark.
/// Without a renderer Bevy keeps its gradients' shader to itself: the drawn
/// test beside this one (`see_through_parts_mix_...`) holds that edit.
#[test]
fn bevy_s_interface_shaders_still_hold_the_lines_this_client_edits() {
    // Nothing is drawn, so no graphics adapter is needed.
    let settings = WgpuSettings {
        backends: None,
        ..default()
    };
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: None,
                ..default()
            })
            .set(RenderPlugin {
                render_creation: settings.into(),
                ..default()
            })
            .disable::<bevy::winit::WinitPlugin>()
            .disable::<bevy::audio::AudioPlugin>(),
    );
    app.add_plugins((
        bevy::ui_render::ui_texture_slice_pipeline::UiTextureSlicerPlugin,
        bevy::ui_render::box_shadow::BoxShadowPlugin,
    ));
    install(&mut app);
    app.finish();
    app.cleanup();
    let public = |edit: &&Edit| !edit.shader.ends_with("gradient.wesl");
    // Held here, as no pipeline of a renderer holds them.
    let held: Vec<(&Edit, Handle<Shader>)> = EDITS
        .iter()
        .filter(public)
        .map(|edit| {
            let path = bevy::asset::AssetPath::parse(edit.shader).with_source("embedded");
            (edit, app.world().resource::<AssetServer>().load(path))
        })
        .collect();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    for (edit, handle) in held {
        let edited = |app: &App| {
            let shader = app.world().resource::<Assets<Shader>>().get(&handle);
            shader.is_some_and(|shader| shader.source.as_str().contains(edit.ours))
        };
        while !edited(&app) {
            assert!(std::time::Instant::now() < deadline, "{}", edit.shader);
            app.update();
            std::thread::yield_now();
        }
    }
}
