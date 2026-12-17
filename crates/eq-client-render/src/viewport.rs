//! Local world-view rectangle, with a full-window HUD and our own presets.
mod model;
mod render;

use crate::profile_files::{CharacterProfile, Profile, Store};
use bevy::prelude::*;
use model::{Presets, Request, ViewRect};
pub(crate) use render::{Ready, WorldOverlay, local, prepare};
use std::time::Instant;

const SHARED: &str = "viewport.txt";

/// The local display choices; no installed configuration writer is involved.
#[derive(Resource, Default)]
pub(crate) struct State {
    presets: Presets,
    store: Store,
}

impl AsMut<crate::profile_files::Store> for State {
    fn as_mut(&mut self) -> &mut crate::profile_files::Store {
        &mut self.store
    }
}

impl State {
    fn at(&self, size: UVec2) -> ViewRect {
        self.presets.at((size.x, size.y))
    }

    /// A successful change is silent. Query and invalid input report the view.
    pub(crate) fn command(&mut self, words: &str, size: UVec2, now: Instant) -> Option<String> {
        let request = model::request(words);
        let rect = match request {
            Request::Report => {
                let rect = self.at(size);
                return Some(format!(
                    "x={} y={} w={} h={}",
                    rect.x, rect.y, rect.width, rect.height
                ));
            }
            Request::Reset => ViewRect::full((size.x, size.y)),
            Request::Set(rect) => rect,
        };
        if size.x != 0 && size.y != 0 {
            self.presets.set((size.x, size.y), rect);
            self.save(now);
        }
        None
    }

    fn follow(
        &mut self,
        directory: Option<&std::path::PathBuf>,
        profile: Option<CharacterProfile>,
        now: Instant,
    ) {
        self.store.retry(now);
        if self.store.loaded && self.store.profile == profile {
            return;
        }
        if self.store.loaded {
            self.save(now);
        } else {
            self.store.open(directory);
        }
        self.store.profile = profile;
        let text = self
            .store
            .read(&file_name(self.store.profile.as_ref()))
            .or_else(|| self.store.read(SHARED))
            .unwrap_or_default();
        self.presets = Presets::read(&text);
        self.store.loaded_text(self.presets.text());
    }

    fn save(&mut self, now: Instant) {
        let text = self.presets.text();
        self.store
            .save(file_name(self.store.profile.as_ref()), text, now);
    }
}

fn file_name(profile: Option<&CharacterProfile>) -> String {
    profile.map_or_else(
        || SHARED.to_owned(),
        |profile| crate::profile_files::exact_name("viewport", profile),
    )
}

/// Load before input, so the first command cannot be overwritten by a profile load.
fn persist(
    settings: Res<crate::ViewerSettings>,
    profile: Res<Profile>,
    mut state: ResMut<State>,
    real: crate::real_clock::RealClock,
) {
    state.follow(
        settings.0.settings_directory.as_ref(),
        profile.key(),
        real.now(),
    );
}

pub(crate) fn register(app: &mut App) {
    app.init_resource::<State>().add_systems(
        Update,
        persist
            .after(crate::profile_files::follow)
            .before(crate::Stage::Scene),
    );
    render::register(app);
}

#[cfg(test)]
mod tests;
