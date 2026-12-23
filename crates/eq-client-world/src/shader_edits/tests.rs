use super::*;
use crate::testing;
use bevy::render::settings::WgpuSettings;

#[test]
fn bevy_s_shaders_still_hold_the_lines_this_client_edits() {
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
    for edit in &app.world().resource::<Edits>().0 {
        let found = shaders
            .iter()
            .filter(|(_, shader)| shader.source.as_str().contains(edit.ours));
        assert_eq!(found.count(), 1, "{}", edit.shader);
    }
}
