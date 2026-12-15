//! Real CPU visibility propagation for UI layout fixtures, without a renderer.
use bevy::prelude::*;

pub(in crate::windows) fn install(app: &mut App) {
    if !app.is_plugin_added::<bevy::app::TaskPoolPlugin>() {
        app.add_plugins(bevy::app::TaskPoolPlugin::default());
    }
    app.init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>()
        .add_plugins(bevy::camera::visibility::VisibilityPlugin);
}
