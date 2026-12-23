//! The interface laid over the world as the original lays it: a see-through
//! part mixes with what is under it in the values the display takes.
//!
//! Bevy's interface mixes linear light, which lets much more of a bright
//! ground through a dark window and thins dark words on a light one. So the
//! interface's view keeps the display's own values
//! ([`CompositingSpace::Srgb`]), Bevy's interface shaders are edited to write
//! them, and the view starts from a copy of the finished world, for its
//! see-through parts to mix with. Every interface node has to be drawn by that
//! view: in another it would be too light.
use bevy::{
    asset::{embedded_asset, load_embedded_asset},
    camera::CompositingSpace,
    core_pipeline::{Core2d, Core2dSystems, FullscreenShader},
    prelude::*,
    render::{
        RenderApp, RenderStartup,
        camera::ExtractedCamera,
        extract_component::{ExtractComponent, ExtractComponentPlugin},
        render_resource::{
            BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries,
            CachedRenderPipelineId, FragmentState, PipelineCache, RenderPassDescriptor,
            RenderPipelineDescriptor, ShaderStages, TextureFormat, TextureSampleType,
            binding_types::texture_2d,
        },
        renderer::{RenderContext, ViewQuery},
        view::ViewTarget,
    },
};
use eq_client_world::shader_edits::{self, Edit};

const EDITS: [Edit; 4] = [
    Edit {
        shader: "bevy_ui_render/ui.wesl",
        theirs: "    let color = select(in.color, in.color * texture_color, enabled(in.flags, TEXTURED));",
        ours: "    let light = select(in.color, in.color * texture_color, enabled(in.flags, TEXTURED));
    let color = vec4(bevy_render::color_operations::linear_to_srgb(light.rgb), light.a);",
    },
    Edit {
        shader: "bevy_ui_render/ui_texture_slice.wesl",
        theirs: "    return in.color * textureSample(sprite_texture, sprite_sampler, atlas_uv);",
        ours: "    let light = in.color * textureSample(sprite_texture, sprite_sampler, atlas_uv);
    return vec4(bevy_render::color_operations::linear_to_srgb(light.rgb), light.a);",
    },
    Edit {
        shader: "bevy_ui_render/gradient.wesl",
        theirs: "    let gradient_color = interpolate_gradient(
        g_distance,
        in.start_color,
        in.start_len,
        in.end_color,
        in.end_len,
        in.hint,
        in.flags
    );",
        ours: "    let light = interpolate_gradient(
        g_distance,
        in.start_color,
        in.start_len,
        in.end_color,
        in.end_len,
        in.hint,
        in.flags
    );
    let gradient_color = vec4(bevy_render::color_operations::linear_to_srgb(light.rgb), light.a);",
    },
    Edit {
        shader: "bevy_ui_render/box_shadow.wesl",
        theirs: "    return vec4(in.color.rgb, g);",
        ours: "    return vec4(bevy_render::color_operations::linear_to_srgb(in.color.rgb), g);",
    },
];

/// The world's view, whose finished picture the interface lies on.
#[derive(Component, Clone, Copy, Debug, Default, ExtractComponent)]
#[extract_app(RenderApp)]
pub(super) struct Ground;

/// The interface's own view, which starts as a copy of the [`Ground`].
#[derive(Component, Clone, Copy, Debug, Default, ExtractComponent)]
#[extract_app(RenderApp)]
#[require(CompositingSpace::Srgb)]
pub(super) struct Over;

pub(super) fn install(app: &mut App) {
    shader_edits::add(app, &EDITS);
    embedded_asset!(app, "ground.wesl");
    app.register_required_components::<crate::OrbitCamera, Ground>();
    app.add_plugins((
        ExtractComponentPlugin::<Ground>::default(),
        ExtractComponentPlugin::<Over>::default(),
    ));
    let Some(render) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render
        .add_systems(RenderStartup, prepare)
        .add_systems(Core2d, lay_ground.in_set(Core2dSystems::EarlyPostProcess));
}

#[derive(Resource)]
struct Copying {
    layout: BindGroupLayoutDescriptor,
    pipeline: CachedRenderPipelineId,
}

fn prepare(
    mut commands: Commands,
    cache: Res<PipelineCache>,
    assets: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
) {
    let source = TextureSampleType::Float { filterable: false };
    let layout = BindGroupLayoutDescriptor::new(
        "interface_ground_layout",
        &BindGroupLayoutEntries::single(ShaderStages::FRAGMENT, texture_2d(source)),
    );
    let pipeline = cache.queue_render_pipeline(RenderPipelineDescriptor {
        label: Some("interface_ground".into()),
        layout: vec![layout.clone()],
        vertex: fullscreen.to_vertex_state(),
        fragment: Some(FragmentState {
            shader: load_embedded_asset!(assets.as_ref(), "ground.wesl"),
            // What a view that keeps the display's values draws to.
            targets: vec![Some(TextureFormat::Rgba8Unorm.into())],
            ..default()
        }),
        ..default()
    });
    commands.insert_resource(Copying { layout, pipeline });
}

/// Starts the interface's picture with the finished world's.
fn lay_ground(
    view: ViewQuery<&ViewTarget, With<Over>>,
    grounds: Query<&ViewTarget, (With<Ground>, With<ExtractedCamera>)>,
    copying: Option<Res<Copying>>,
    cache: Res<PipelineCache>,
    mut context: RenderContext,
) {
    // An empty world view draws nothing, and its borders cover all of it.
    let (Some(copying), Ok(ground)) = (copying, grounds.single()) else {
        return;
    };
    let Some(pipeline) = cache.get_render_pipeline(copying.pipeline) else {
        return;
    };
    let group = context.render_device().create_bind_group(
        "interface_ground",
        &cache.get_bind_group_layout(&copying.layout),
        &BindGroupEntries::single(ground.main_texture_view()),
    );
    let mut pass = context.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("interface_ground"),
        color_attachments: &[Some(view.into_inner().get_unsampled_color_attachment())],
        ..default()
    });
    pass.set_render_pipeline(pipeline);
    pass.set_bind_group(0, &group, &[]);
    pass.draw(0..3, 0..1);
}

#[cfg(test)]
mod tests;
