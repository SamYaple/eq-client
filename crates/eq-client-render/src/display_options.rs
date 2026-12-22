//! Display-only options that operate on the camera and drawn actor roots.
use crate::{OrbitCamera, entities::RemoteEntity, online::OnlineState, options::OptionsState};
use bevy::{
    asset::embedded_asset,
    core_pipeline::{
        Core3dSystems,
        fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin},
        tonemapping::tonemapping,
    },
    ecs::schedule::ScheduleConfigs,
    ecs::system::BoxedSystem,
    prelude::*,
    render::{extract_component::ExtractComponent, render_resource::ShaderType},
    shader::ShaderRef,
};

/// The completed world image's display gamma. Exposure and saturation are
/// the engine's own: it applies them wherever tone mapping runs, and
/// `Tonemapping::Linear` runs it with no curve.
#[derive(Component, Clone, Copy, Debug, ExtractComponent, PartialEq, ShaderType)]
#[extract_app(bevy::render::RenderApp)]
struct DisplayGrade {
    exponent: f32,
}

impl DisplayGrade {
    const NEUTRAL: Self = Self { exponent: 1.0 };
}

impl Default for DisplayGrade {
    fn default() -> Self {
        Self::NEUTRAL
    }
}

impl FullscreenMaterial for DisplayGrade {
    fn fragment_shader() -> ShaderRef {
        "embedded://eq_client_render/display_gamma.wesl".into()
    }

    fn schedule_configs(system: ScheduleConfigs<BoxedSystem>) -> ScheduleConfigs<BoxedSystem> {
        system.in_set(Core3dSystems::PostProcess).after(tonemapping)
    }
}

fn install_gamma(app: &mut App) {
    embedded_asset!(app, "display_gamma.wesl");
    app.add_plugins(FullscreenMaterialPlugin::<DisplayGrade>::default())
        .add_systems(Update, apply_display_grade.in_set(crate::Slot::Ahead));
}

pub(super) fn install(app: &mut App) {
    eq_client_world::sky::install(app);
    install_gamma(app);
    app.add_systems(
        Update,
        clip_actors
            .in_set(crate::Stage::Scene)
            .after(crate::lighting::update)
            .before(crate::rich_light::gather),
    );
}

fn gamma_exponent(value: u16) -> f32 {
    100.0 / f32::from(value.clamp(50, 200))
}

fn apply_display_grade(
    mut commands: Commands,
    options: Res<OptionsState>,
    mut views: Query<(Entity, Option<&mut DisplayGrade>), With<OrbitCamera>>,
) {
    let gamma = options.options.presentation.gamma;
    let wanted = DisplayGrade {
        exponent: gamma_exponent(gamma),
    };
    for (entity, current) in &mut views {
        if wanted == DisplayGrade::NEUTRAL {
            if current.is_some() {
                commands.entity(entity).remove::<DisplayGrade>();
            }
        } else if let Some(mut current) = current {
            current.set_if_neq(wanted);
        } else {
            commands.entity(entity).insert(wanted);
        }
    }
}

/// A separate radial draw cull inside the scene's existing view distance.
/// The 100% setting leaves the existing frustum and actor streaming alone.
fn clip_actors(
    options: Res<OptionsState>,
    settings: Res<crate::ViewerSettings>,
    online: Res<OnlineState>,
    view: Query<&Transform, With<OrbitCamera>>,
    mut actors: Query<(&RemoteEntity, &Transform, &mut Visibility), Without<OrbitCamera>>,
) {
    let share = options.options.presentation.actor_clip;
    let limit_squared = (share < 100).then(|| {
        let reach = crate::camera::clip_distance(
            settings.0.installed_client,
            &options.options,
            online.world(),
        )
        .unwrap_or(eq_client_assets::camera::FarPlane::UNCLIPPED);
        (reach * f32::from(share) / 100.0).powi(2)
    });
    let eye = view.single().ok().map(|camera| camera.translation);
    for (actor, transform, mut visibility) in &mut actors {
        // A boat or lift is part of the scene in its own right.
        let hidden = limit_squared.zip(eye).is_some_and(|(limit, eye)| {
            transform.translation.distance_squared(eye) > limit
                && online.world().carriers().latest(actor.id).is_none()
        });
        visibility.set_if_neq(if hidden {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_gamma_is_neutral_in_the_middle_and_adjusts_luminance_both_ways() {
        let pixel = 0.25_f32;
        assert!(pixel.powf(gamma_exponent(50)) < pixel);
        assert!((pixel.powf(gamma_exponent(100)) - pixel).abs() < f32::EPSILON);
        assert!(pixel.powf(gamma_exponent(200)) > pixel);
    }
}

#[cfg(test)]
mod gpu_probe;
