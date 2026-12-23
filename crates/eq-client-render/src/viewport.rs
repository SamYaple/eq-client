//! Local world-view rectangle, with a full-window HUD and our own presets.
mod blend;
mod model;
mod render;

use crate::profile_files::{CharacterProfile, FileKind, Profile, Store};
use bevy::prelude::*;
use model::{Presets, Request, ViewRect};
#[cfg(test)]
pub(crate) use render::testing;
pub(crate) use render::{Ready, WorldOverlay, local, prepare};
use std::time::Instant;

const FILES: FileKind = FileKind::new("viewport").shared("viewport.txt");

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
        profile: Option<&CharacterProfile>,
        now: Instant,
    ) {
        let found = self
            .store
            .follow(&FILES, (directory, profile), now, false, || {
                Some(self.presets.text())
            });
        if let Some(found) = found {
            self.presets = Presets::read(&found.text().unwrap_or_default());
            self.store.loaded_text(self.presets.text());
        }
    }

    fn save(&mut self, now: Instant) {
        self.store.save_own(&FILES, Some(self.presets.text()), now);
    }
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
        profile.key_ref(),
        real.now(),
    );
}

pub(crate) fn register(app: &mut App) {
    app.init_resource::<State>().add_systems(
        Update,
        persist
            .after(crate::profile_files::follow)
            .in_set(crate::Stage::Settings),
    );
    render::register(app);
}

#[cfg(test)]
mod tests;
