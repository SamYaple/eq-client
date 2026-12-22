//! Changes to Bevy's own shaders, made once they are loaded, for what no
//! material can say. A new Bevy that no longer holds an edited line fails this
//! module's test, and a client built with one draws Bevy's own look.
use bevy::{asset::AssetPath, prelude::*, shader::Source};

/// A line of a Bevy shader and what stands in its place.
pub(crate) struct Edit {
    pub(crate) shader: &'static str,
    pub(crate) theirs: &'static str,
    pub(crate) ours: &'static str,
}

fn edits() -> impl Iterator<Item = &'static Edit> {
    crate::display_fog::EDITS
        .iter()
        .chain(&crate::actor_light::EDITS)
}

/// Bevy's shaders that still wait for their edit.
#[derive(Resource)]
struct Waiting(Vec<(Handle<Shader>, &'static Edit)>);

/// Edits Bevy's shaders for every material of the app.
pub fn install(app: &mut App) {
    app.add_systems(Startup, find)
        .add_systems(PreUpdate, edit.run_if(resource_exists::<Waiting>));
}

fn find(mut commands: Commands, assets: Res<AssetServer>) {
    let shader = |edit: &'static Edit| {
        let path = AssetPath::parse(edit.shader).with_source("embedded");
        (assets.load(path), edit)
    };
    commands.insert_resource(Waiting(edits().map(shader).collect()));
}

fn edit(mut commands: Commands, mut waiting: ResMut<Waiting>, mut shaders: ResMut<Assets<Shader>>) {
    waiting.0.retain(|(handle, edit)| {
        let Some(mut shader) = shaders.get_mut(handle) else {
            return true;
        };
        if let Some(source) = edited(&shader.source, edit) {
            shader.source = source;
        } else {
            // The picture is still whole, with Bevy's own look.
            error!("{} isn't the shader this client knows", edit.shader);
        }
        false
    });
    if waiting.0.is_empty() {
        commands.remove_resource::<Waiting>();
    }
}

/// A shader with the edit made, where it holds the line once.
fn edited(source: &Source, edit: &Edit) -> Option<Source> {
    let text = source.as_str();
    (text.matches(edit.theirs).count() == 1)
        .then(|| Source::Wesl(text.replace(edit.theirs, edit.ours).into()))
}

#[cfg(test)]
mod tests;
