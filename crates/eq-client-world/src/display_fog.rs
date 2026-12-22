//! The fog mixed as the original mixes it, over every surface.
//!
//! The engine's fixed-function fog runs from its near to its far distance in
//! view depth, not in distance from the eye, and blends each finished pixel
//! toward the fog's colour in the values the display takes
//! (`EQGraphicsDX9.dll` 0x1007da20). Bevy measures the distance from the eye
//! and blends linear light, which lets much more of a dark scene through and
//! rounds the fog's edge. No material can say otherwise, so Bevy's own two
//! shaders are edited once they are loaded.
use bevy::{asset::AssetPath, prelude::*, shader::Source};

/// A line of a Bevy shader and what stands in its place.
struct Edit {
    shader: &'static str,
    theirs: &'static str,
    ours: &'static str,
}

const EDITS: [Edit; 2] = [
    Edit {
        shader: "bevy_pbr/render/fog.wesl",
        theirs: "    fog_color.a *= 1.0 - clamp((end - distance) / (end - start), 0.0, 1.0);
    return vec4<f32>(mix(input_color.rgb, fog_color.rgb, fog_color.a), input_color.a);",
        ours: "    fog_color.a *= 1.0 - clamp((end - distance) / (end - start), 0.0, 1.0);
    // To the display's own values, and back.
    let light = max(input_color.rgb, vec3(0.0));
    let seen = select(1.055 * pow(light, vec3(1.0 / 2.4)) - 0.055, light * 12.92,
        light <= vec3(0.0031308));
    let tint = select(1.055 * pow(fog_color.rgb, vec3(1.0 / 2.4)) - 0.055, fog_color.rgb * 12.92,
        fog_color.rgb <= vec3(0.0031308));
    let fogged = mix(seen, tint, fog_color.a);
    return vec4<f32>(select(pow((fogged + 0.055) / 1.055, vec3(2.4)), fogged / 12.92,
        fogged <= vec3(0.04045)), input_color.a);",
    },
    Edit {
        shader: "bevy_pbr/render/pbr_functions.wesl",
        theirs: "let distance = length(view_to_world);",
        ours: "let distance = \
               -view_transformations::position_world_to_view(fragment_world_position).z;",
    },
];

/// Bevy's shaders that still wait for their edit.
#[derive(Resource)]
struct Waiting(Vec<(Handle<Shader>, &'static Edit)>);

/// Edits Bevy's fog for every material of the app.
pub fn install(app: &mut App) {
    app.add_systems(Startup, find)
        .add_systems(PreUpdate, edit.run_if(resource_exists::<Waiting>));
}

fn find(mut commands: Commands, assets: Res<AssetServer>) {
    let shader = |edit: &'static Edit| {
        let path = AssetPath::parse(edit.shader).with_source("embedded");
        (assets.load(path), edit)
    };
    commands.insert_resource(Waiting(EDITS.iter().map(shader).collect()));
}

fn edit(mut commands: Commands, mut waiting: ResMut<Waiting>, mut shaders: ResMut<Assets<Shader>>) {
    waiting.0.retain(|(handle, edit)| {
        let Some(mut shader) = shaders.get_mut(handle) else {
            return true;
        };
        if let Some(source) = edited(&shader.source, edit) {
            shader.source = source;
        } else {
            // The picture is still whole, with Bevy's own fog.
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
