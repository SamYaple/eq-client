// Rich Lighting (rich_light.rs): a zone surface lit per pixel. The zone's
// own light reaches the pixel as the vertex colour (the base), which the
// unlit draw would multiply the texture by. Bevy's point lights (the zone's
// lamps, carried lights) are worked out on a white surface, softly capped,
// and added to the base before the texture multiplies both.
import bevy_pbr::render::{
    mesh_bindings::mesh,
    mesh_view_bindings::{lights, view},
    mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT,
    shadows::fetch_directional_shadow,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    forward_io::{VertexOutput, FragmentOutput},
};

// The material's own values (BaseLightUniform in rich_light.rs).
struct BaseLight {
    // The base light's tint, white unless the client asks otherwise.
    tint: vec4<f32>,
    // x: the soft ceiling on the lights' own brightness; y: 1 outdoors,
    // where it rises as the night's grading darkens the frame; w: 1 in a zone
    // drawn by the engine's sum with a day, where the ceiling is what the base
    // leaves instead.
    limits: vec4<f32>,
    // x: how far the coverage picture's coordinates run against the others'.
    @if(GROUND) scale: vec4<f32>,
}

@if(BINDLESS) {
// Bindless: every surface's values in one array, found through the
// material's slot, so the surfaces draw in batches.
struct BaseLightIndices {
    material: u32,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<storage> base_light_indices: array<BaseLightIndices>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<storage> base_lights: array<BaseLight>;
} @else {
@group(constants::MATERIAL_BIND_GROUP) @binding(50) var<uniform> base_light: BaseLight;
}

@if(GROUND) {
// Ground blended from two pictures (blended_ground.rs). The first is the
// standard material's own.
@group(constants::MATERIAL_BIND_GROUP) @binding(51) var second_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(52) var second_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(53) var coverage_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(54) var coverage_sampler: sampler;

fn to_gamma(linear: vec3<f32>) -> vec3<f32> {
    return select(1.055 * pow(linear, vec3(1.0 / 2.4)) - 0.055, linear * 12.92,
        linear <= vec3(0.0031308));
}

fn to_linear(gamma: vec3<f32>) -> vec3<f32> {
    return select(pow((gamma + 0.055) / 1.055, vec3(2.4)), gamma / 12.92,
        gamma <= vec3(0.04045));
}

// EQGraphicsDX9.dll's RegionTerrain effect, in gamma space as it works:
// each picture by the vertex's share of it, each share held to 0-1 but the
// two not made to add up to 1, then doubled, shaded by the coverage and
// multiplied by the vertex's baked colour. Ground without one takes the grey
// the loader starts every vertex with, 0x808080 (0x10052720), which undoes the
// doubling (inferred). The vertex colour holds the light on ground that has
// one, and its baked colour beside that grey (`Effect::Ground`).
const VERTEX_GREY: f32 = 128.0 / 255.0;

fn ground(first: vec3<f32>, in: VertexOutput) -> vec3<f32> {
    let share = saturate(in.uv_b);
    let second = textureSample(second_texture, second_sampler, in.uv).rgb;
    let coverage = textureSample(coverage_texture, coverage_sampler, in.uv * own_light(in).scale.x).rgb;
    let mixed = to_gamma(first) * share.x + to_gamma(second) * share.y;
    return to_linear(saturate(mixed * 2.0 * to_gamma(coverage) * VERTEX_GREY));
}
}

fn own_light(in: VertexOutput) -> BaseLight {
@if(BINDLESS) {
    let slot = mesh[in.instance_index].material_and_lightmap_bind_group_slot & 0xffffu;
    return base_lights[base_light_indices[slot].material];
} @else {
    return base_light;
}
}

// The lights where no tone curve follows: they fill the room the base leaves
// below white and never pass it, so snow keeps its texture beside a torch.
fn in_room(lit: vec3<f32>, base: vec3<f32>) -> vec3<f32> {
    let room = 1.0 - max(base.r, max(base.g, base.b));
    return lit / (1.0 + max(lit.r, max(lit.g, lit.b)) / max(room, 0.0001));
}

@fragment
fn fragment(
    vertex_output: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    var in = vertex_output;
    let own = own_light(in);
    let base_tint = own.tint;
    let limits = own.limits;
@if(VERTEX_COLORS) {
    let base = in.color.rgb * base_tint.rgb;
    // The texture alone, as the surface's colour under the lights.
    in.color = vec4<f32>(1.0, 1.0, 1.0, in.color.a);
} @else {
    let base = base_tint.rgb;
}
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    var surface = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );
@if(GROUND) {
    surface = vec4<f32>(ground(surface.rgb, in), 1.0);
}
    if limits.z > 0.5 {
        // The plain scene remains baked/unlit, with only the sun's
        // shadow map sampled to darken areas in geometric shadow.
        var shadow = 1.0;
        let view_z = (view.view_from_world * pbr_input.world_position).z;
        for (var i = 0u; i < lights.n_directional_lights && limits.z < 1.5; i += 1u) {
            if (lights.directional_lights[i].flags & DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT) != 0u {
                shadow = min(shadow, fetch_directional_shadow(i, pbr_input.world_position,
                    pbr_input.world_normal, view_z, pbr_input.frag_coord.xy));
            }
        }
        var out: FragmentOutput;
@if(GROUND) {
        // In gamma space too: the ground is dark, where a product of linear
        // values comes out darker still.
        let plain = to_linear(to_gamma(surface.rgb) * to_gamma(base));
} @else {
        let plain = surface.rgb * base;
}
        out.color = main_pass_post_lighting_processing(pbr_input,
            vec4(plain * mix(0.55, 1.0, shadow), surface.a));
        return out;
    }
    // The lights alone, on a white surface; the base holds the zone's
    // ambient, so no ambient or environment light.
    pbr_input.material.base_color = vec4<f32>(1.0, 1.0, 1.0, surface.a);
    pbr_input.material.emissive = vec4<f32>(0.0);
    pbr_input.diffuse_occlusion = vec3<f32>(0.0);
    pbr_input.specular_occlusion = 0.0;
    let lit = apply_pbr_lighting(pbr_input);
    // A soft ceiling by luminance, which keeps the light's hue.
    let luminance = dot(lit.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    // Outdoors the night's grading (exposure in stops, below 0 at night)
    // darkens the frame afterwards, so the ceiling rises to hold once graded.
    let night = min(view.color_grading.exposure, 0.0);
    let cap = limits.x * select(1.0, exp2(-night), limits.y > 0.5);
    var light = lit.rgb / (1.0 + luminance / max(cap, 0.0001));
    if limits.w > 0.5 {
        light = in_room(lit.rgb, base);
    }

    var out: FragmentOutput;
    pbr_input.material.base_color = surface;
    out.color = vec4<f32>(surface.rgb * (base + light), lit.a);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
