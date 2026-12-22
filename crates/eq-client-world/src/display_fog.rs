//! The fog mixed as the original mixes it, over every surface.
//!
//! The engine's fixed-function fog runs from its near to its far distance in
//! view depth, not in distance from the eye, and blends each finished pixel
//! toward the fog's colour in the values the display takes
//! (`EQGraphicsDX9.dll` 0x1007da20). Bevy measures the distance from the eye
//! and blends linear light, which lets much more of a dark scene through and
//! rounds the fog's edge. No material can say otherwise, so Bevy's own two
//! shaders are edited ([`crate::shader_edits`]).
use crate::shader_edits::Edit;

pub(crate) const EDITS: [Edit; 2] = [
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

#[cfg(test)]
mod tests;
