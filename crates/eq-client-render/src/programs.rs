//! Whether the graphics programs asked for are built. The renderer builds a new
//! one off the frame and leaves out whatever needs it until then, so a scene
//! shown too soon lacks its ground.
use bevy::{
    prelude::*,
    render::{Render, RenderApp, RenderSystems, render_resource::PipelineCache},
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

/// How many programs were still being built as the last frame was drawn.
#[derive(Resource, Clone, Default)]
pub(crate) struct Programs(Arc<AtomicUsize>);

impl Programs {
    pub(crate) fn waiting(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    pub(crate) fn set(&self, waiting: usize) {
        self.0.store(waiting, Ordering::Relaxed);
    }
}

fn count(cache: Res<PipelineCache>, programs: Res<Programs>) {
    programs
        .0
        .store(cache.waiting_pipelines().count(), Ordering::Relaxed);
}

pub(crate) fn install(app: &mut App) {
    let programs = Programs::default();
    app.insert_resource(programs.clone());
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app
            .insert_resource(programs)
            .add_systems(Render, count.in_set(RenderSystems::Cleanup));
    }
}
