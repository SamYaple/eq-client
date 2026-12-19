//! How often a drawn model is posed.
use eq_client_core::options::Presentation;

/// Distant actors use a coarser skeletal update. The animation clock and
/// gesture selection continue on every frame; own/preview poses stay at 30 Hz.
#[must_use]
pub fn pose_interval(presentation: Option<&Presentation>, distance: Option<f32>) -> f32 {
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
