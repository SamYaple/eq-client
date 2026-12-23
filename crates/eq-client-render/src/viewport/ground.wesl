// The finished world, as the display's own values, pixel for pixel.
import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import bevy_render::color_operations::linear_to_srgb;

@group(0) @binding(0) var world: texture_2d<f32>;

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let light = textureLoad(world, vec2<i32>(in.position.xy), 0).rgb;
    return vec4(linear_to_srgb(max(light, vec3(0.0))), 1.0);
}
