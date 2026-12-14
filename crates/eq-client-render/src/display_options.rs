//! Display-only options that operate on the camera and drawn actor roots.
use crate::{OrbitCamera, entities::RemoteEntity, online::OnlineState, options::OptionsState};
use bevy::{
    asset::embedded_asset,
    camera::Hdr,
    core_pipeline::{
        Core3dSystems,
        fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin},
        tonemapping::{Tonemapping, tonemapping},
    },
    ecs::schedule::ScheduleConfigs,
    ecs::system::BoxedSystem,
    prelude::*,
    render::{
        extract_component::ExtractComponent, render_resource::ShaderType, view::ColorGrading,
    },
    shader::ShaderRef,
};
use eq_client_core::options::Presentation;

/// The completed world image's display gamma and its missing view grading,
/// when the HDR view deliberately has no tone curve.
#[derive(Component, Clone, Copy, Debug, ExtractComponent, PartialEq, ShaderType)]
struct DisplayGrade {
    exponent: f32,
    exposure: f32,
    saturation: f32,
}

impl DisplayGrade {
    const NEUTRAL: Self = Self {
        exponent: 1.0,
        exposure: 1.0,
        saturation: 1.0,
    };

    fn for_view(
        gamma: u16,
        hdr: bool,
        tone: Option<&Tonemapping>,
        grade: Option<&ColorGrading>,
    ) -> Self {
        // Bevy 0.19's LDR material specialization enables exposure and
        // post-saturation, but not WHITE_BALANCE. Match that feature subset:
        // applying temperature/tint here would tint only the glowing HDR view.
        // HDR's separate tone pass normally grades the image, but skips None;
        // restore its missing exposure/saturation without adding a tone curve.
        let (exposure, saturation) = if hdr && matches!(tone, Some(Tonemapping::None)) {
            grade.map_or((1.0, 1.0), |grade| {
                (grade.global.exposure.exp2(), grade.global.post_saturation)
            })
        } else {
            (1.0, 1.0)
        };
        Self {
            exponent: gamma_exponent(gamma),
            exposure,
            saturation,
        }
    }
}

impl Default for DisplayGrade {
    fn default() -> Self {
        Self::NEUTRAL
    }
}

impl FullscreenMaterial for DisplayGrade {
    fn fragment_shader() -> ShaderRef {
        "embedded://eq_client_render/display_gamma.wgsl".into()
    }

    fn schedule_configs(system: ScheduleConfigs<BoxedSystem>) -> ScheduleConfigs<BoxedSystem> {
        system.in_set(Core3dSystems::PostProcess).after(tonemapping)
    }
}

mod sky;
pub(super) use sky::{Sky, refresh_sky};

fn install_gamma(app: &mut App) {
    embedded_asset!(app, "display_gamma.wgsl");
    app.add_plugins(FullscreenMaterialPlugin::<DisplayGrade>::default())
        .add_systems(Update, apply_display_grade.in_set(crate::Stage::Present));
}

pub(super) fn install(app: &mut App) {
    sky::install(app);
    install_gamma(app);
    app.add_systems(
        Update,
        clip_actors
            .in_set(crate::Stage::Scene)
            .after(crate::entities::interpolate),
    );
}

fn gamma_exponent(value: u16) -> f32 {
    100.0 / f32::from(value.clamp(50, 200))
}

/// The world camera and the state that owns its color grading.
type DisplayViews<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Has<Hdr>,
        Option<&'static Tonemapping>,
        Option<&'static ColorGrading>,
        Option<&'static mut DisplayGrade>,
    ),
    With<OrbitCamera>,
>;

#[allow(clippy::needless_pass_by_value)] // Systems take value wrappers.
fn apply_display_grade(
    mut commands: Commands,
    options: Res<OptionsState>,
    mut views: DisplayViews,
) {
    let gamma = options.options.presentation.gamma;
    for (entity, hdr, tone, grade, current) in &mut views {
        let wanted = DisplayGrade::for_view(gamma, hdr, tone, grade);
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
#[allow(clippy::needless_pass_by_value)] // System parameters.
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

/// Distant actors use a coarser skeletal update. The animation clock and
/// gesture selection continue on every frame; own/preview poses stay at 30 Hz.
pub(super) fn pose_interval(presentation: Option<&Presentation>, distance: Option<f32>) -> f32 {
    let reduced = presentation
        .filter(|presentation| presentation.lod)
        .zip(distance)
        .is_some_and(|(presentation, distance)| {
            distance > 30.0 + 2.0 * f32::from(presentation.lod_bias)
        });
    if reduced { 0.1 } else { 1.0 / 30.0 }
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

    #[test]
    fn only_curve_free_hdr_needs_the_display_pass_to_restore_scene_grading() {
        let mut grade = ColorGrading::default();
        grade.global.exposure = -2.0;
        grade.global.post_saturation = 0.6;
        for (hdr, tone) in [
            (false, Tonemapping::None),
            (true, Tonemapping::ReinhardLuminance),
        ] {
            assert_eq!(
                DisplayGrade::for_view(100, hdr, Some(&tone), Some(&grade)),
                DisplayGrade::NEUTRAL
            );
        }
        let actual = DisplayGrade::for_view(200, true, Some(&Tonemapping::None), Some(&grade));
        assert_eq!(
            actual,
            DisplayGrade {
                exponent: 0.5,
                exposure: 0.25,
                saturation: 0.6,
            }
        );
    }

    #[test]
    fn model_lod_bias_changes_only_distant_remote_pose_frequency() {
        let mut options = eq_client_core::options::Options::default();
        options.set(eq_client_core::options::Toggle::LevelOfDetail, true);
        options.set_level(eq_client_core::options::Level::LodBias, 10);
        let settings = options.presentation;
        assert!(pose_interval(Some(&settings), Some(120.0)) > 1.0 / 30.0);
        let mut high_bias = settings;
        high_bias.lod_bias = 100;
        for (settings, distance) in [(settings, None), (high_bias, Some(120.0))] {
            assert!((pose_interval(Some(&settings), distance) - 1.0 / 30.0).abs() < f32::EPSILON);
        }
    }
}

#[cfg(test)]
mod gpu_probe;

#[cfg(test)]
mod white_balance_tests;
