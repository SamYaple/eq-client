use crate::sprites::Sprites;
use bevy::prelude::debug;

/// Report state changes only; a waiting or visible particle spans many frames.
#[derive(Default)]
pub(super) struct EffectReport(Option<&'static str>);

impl EffectReport {
    pub(super) fn record(
        &mut self,
        kind: &'static str,
        spawn_id: u16,
        effect: u32,
        decision: &'static str,
    ) {
        if bevy::log::tracing::enabled!(target: "eq_spawn_effect", bevy::log::tracing::Level::DEBUG)
            && self.0 != Some(decision)
        {
            self.0 = Some(decision);
            debug!(target: "eq_spawn_effect", phase = "render", kind, spawn_id, effect, decision);
        }
    }
}

pub(super) fn draw_decision(mesh: Option<&Sprites>, particles: usize) -> &'static str {
    if mesh.is_some_and(Sprites::shown) {
        "mesh_visible"
    } else if particles > 0 {
        "particles_without_visible_mesh"
    } else {
        "no_live_particles"
    }
}
#[cfg(test)]
pub(crate) fn capture(label: &str, run: impl FnOnce()) -> String {
    use bevy::log::{tracing, tracing_subscriber};
    let path = std::env::temp_dir().join(format!(
        "eq-spawn-effect-{}-{label}.log",
        std::process::id()
    ));
    let log = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_max_level(tracing::Level::DEBUG)
        .with_writer(std::fs::File::create(&path).unwrap())
        .finish();
    tracing::subscriber::with_default(log, run);
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    text
}
