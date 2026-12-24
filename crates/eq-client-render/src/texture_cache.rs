//! The login screen's opt-in choice, kept independently of any character.
use crate::{
    login::{FrontEnd, Screen},
    online::OnlineState,
    profile_files::Store,
};
use bevy::prelude::*;
use bevy::tasks::{IoTaskPool, Task, TaskPool, block_on, poll_once};
use eq_client_world::gpu_assets::ZoneCache;
use std::{io, path::PathBuf, time::Instant};

const FILE: &str = "zone-textures.txt";
const LIMIT: usize = 64;

/// The whole checkbox row uses the same press and release as other login controls.
#[derive(Component)]
pub(crate) struct Toggle;

#[derive(Resource, Default)]
pub(crate) struct Preference {
    store: Store,
    installation: Option<PathBuf>,
    enabled: bool,
    cache: Option<ZoneCache>,
    detail: String,
    task: Option<Task<io::Result<u64>>>,
    at_login: bool,
}

impl AsMut<Store> for Preference {
    fn as_mut(&mut self) -> &mut Store {
        &mut self.store
    }
}

impl Preference {
    #[cfg(test)]
    pub(crate) fn for_test(enabled: bool) -> Self {
        Self {
            enabled,
            detail: "0 MiB used".into(),
            ..Self::default()
        }
    }

    pub(crate) fn enabled(&self) -> bool {
        self.enabled
    }
    pub(crate) fn detail(&self) -> String {
        self.detail.clone()
    }
    pub(super) fn cache(&self) -> Option<ZoneCache> {
        self.cache.clone()
    }

    fn load(settings: &PathBuf, installation: PathBuf) -> Self {
        let mut store = Store::default();
        store.open(Some(settings));
        store.protect_existing_size(LIMIT);
        let enabled = match store.load_bounded(FILE, LIMIT) {
            Ok(Some(value)) => match value.trim() {
                "true" => true,
                "false" => false,
                _ => {
                    store.protect(FILE, "expected true or false");
                    false
                }
            },
            Ok(None) | Err(_) => false,
        };
        store.loaded_text(encode(enabled));
        let mut this = Self {
            store,
            installation: Some(installation),
            ..Self::default()
        };
        if enabled {
            this.set(true);
        } else {
            info!("Zone texture cache disabled in login settings");
        }
        this
    }

    fn set(&mut self, enabled: bool) {
        let Some(installation) = &self.installation else {
            self.enabled = enabled;
            return;
        };
        if enabled {
            match ZoneCache::open(installation) {
                Ok(cache) => {
                    self.cache = Some(cache);
                    self.measure();
                }
                Err(error) => {
                    warn!("Zone texture cache unavailable: {error}");
                    self.detail = "Cache unavailable".into();
                    return;
                }
            }
        } else if let Some(cache) = self.cache.take() {
            cache.disable();
            self.detail = "Clearing cached textures…".into();
            self.task = Some(
                IoTaskPool::get_or_init(TaskPool::new)
                    .spawn(async move { cache.clear().map(|()| 0) }),
            );
            info!("Zone texture cache disabled by player");
        }
        self.enabled = enabled;
    }

    fn measure(&mut self) {
        if let Some(cache) = self.cache() {
            self.detail = "Checking cache size…".into();
            self.task =
                Some(IoTaskPool::get_or_init(TaskPool::new).spawn(async move { cache.usage() }));
        }
    }

    fn progress(&mut self, login: bool) {
        if login && !self.at_login && self.task.is_none() {
            self.measure();
        }
        self.at_login = login;
        if let Some(task) = &mut self.task
            && let Some(result) = block_on(poll_once(task))
        {
            self.task = None;
            self.detail = match result {
                Ok(bytes) => format!("{} MiB used", bytes.div_ceil(1024 * 1024)),
                Err(error) => {
                    warn!("Could not update zone texture cache: {error}");
                    if self.enabled {
                        "Size unavailable"
                    } else {
                        "Some files could not be cleared"
                    }
                    .into()
                }
            };
        }
    }
}

fn encode(enabled: bool) -> String {
    format!("{enabled}\n")
}

pub(super) fn offer(mut commands: Commands, settings: Res<crate::ViewerSettings>) {
    if let (Some(install), Some(directory)) =
        (&settings.0.eq_directory, &settings.0.settings_directory)
    {
        commands.insert_resource(Preference::load(directory, install.clone()));
    }
}

pub(crate) fn press(mut preference: ResMut<Preference>, buttons: crate::clicks::Clicks<Toggle>) {
    if !buttons.any() || (!preference.enabled && preference.task.is_some()) {
        return;
    }
    let enabled = !preference.enabled;
    preference.set(enabled);
    if preference.enabled == enabled {
        preference
            .store
            .save(FILE.into(), encode(enabled), Instant::now());
    }
}

pub(super) fn update(
    mut choice: ResMut<Preference>,
    front: Res<FrontEnd>,
    online: Res<OnlineState>,
) {
    let owner = choice.bypass_change_detection();
    owner.store.retry(Instant::now());
    owner.progress(matches!(front.screen(&online), Screen::Login));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn login_choice_defaults_off_and_preserves_unrecognized_settings() {
        let root = std::env::temp_dir().join(format!(
            "eq-zone-choice-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let file = root.join(FILE);
        let install = root.join("game");
        let mut initial = Preference::load(&root, install.clone());
        assert!(!initial.enabled());
        assert!(initial.cache().is_none());
        assert!(!file.exists());
        initial
            .store
            .save(FILE.into(), encode(true), Instant::now());
        initial.store.attempt_pending_on_exit();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "true\n");
        std::fs::write(&file, "future").unwrap();
        let mut unknown = Preference::load(&root, install);
        assert!(!unknown.enabled());
        assert!(unknown.store.protected(FILE));
        unknown
            .store
            .save(FILE.into(), encode(true), Instant::now());
        unknown.store.attempt_pending_on_exit();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "future");
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
