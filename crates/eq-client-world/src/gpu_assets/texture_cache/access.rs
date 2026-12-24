//! A per-login permission to reuse zone images under the local OS cache.
//! Disabling retires all outstanding clones before cleaning up on a worker.
use super::disk;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

/// Access to the opt-in cache shared by this client's entry workers.
#[derive(Clone)]
pub struct ZoneCache(Arc<State>);
struct State {
    root: PathBuf,
    enabled: AtomicBool,
    io: Mutex<()>,
}

impl ZoneCache {
    /// Use local storage outside both the game and roaming settings.
    /// No directory is created until the user enables this feature.
    ///
    /// # Errors
    /// Returns an error if the local cache directory is unavailable or unsafe.
    pub fn open(install: &Path) -> io::Result<Self> {
        let root = local_cache(|name| std::env::var_os(name).map(PathBuf::from))
            .ok_or_else(|| io::Error::other("no local cache directory"))?;
        Self::at(install, &root)
    }

    pub(super) fn at(install: &Path, base: &Path) -> io::Result<Self> {
        let install = install.canonicalize()?;
        let ancestor = base
            .ancestors()
            .find(|p| p.exists())
            .ok_or_else(|| io::Error::other("cache volume unavailable"))?;
        if !base.is_absolute() || ancestor.canonicalize()?.starts_with(&install) {
            return Err(io::Error::other("cache would be inside the game folder"));
        }
        let root = base.join("eq-client");
        fs::create_dir_all(&root)?;
        let canonical = root.canonicalize()?;
        if !root.symlink_metadata()?.is_dir() || canonical.starts_with(install) {
            return Err(io::Error::other("unsafe local cache folder"));
        }
        Ok(Self(Arc::new(State {
            root: canonical,
            enabled: AtomicBool::new(true),
            io: Mutex::new(()),
        })))
    }

    /// Stop new reads and writes immediately, including from earlier jobs.
    pub fn disable(&self) {
        self.0.enabled.store(false, Ordering::Release);
    }

    /// Return the total size of this cache's image files.
    ///
    /// # Errors
    /// Returns directory or metadata errors.
    pub fn usage(&self) -> io::Result<u64> {
        self.with_root(disk::usage)
            .unwrap_or_else(|| Err(io::Error::other("cache is disabled")))
    }

    /// After disabling, wait for existing writes and remove cached images.
    ///
    /// # Errors
    /// Returns an error for an active, busy or inaccessible cache.
    pub fn clear(&self) -> io::Result<()> {
        let _guard = eq_client_core::locks::lock(&self.0.io);
        if self.0.enabled.load(Ordering::Acquire) {
            return Err(io::Error::other("cache is enabled"));
        }
        disk::clear(&self.0.root)
    }

    pub(super) fn with_root<T>(&self, action: impl FnOnce(&Path) -> T) -> Option<T> {
        let _guard = eq_client_core::locks::lock(&self.0.io);
        self.0
            .enabled
            .load(Ordering::Acquire)
            .then(|| action(&self.0.root))
    }
}
fn local_cache(variable: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    let absolute = |name| variable(name).filter(|p| p.is_absolute());
    if cfg!(windows) {
        absolute("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        absolute("HOME").map(|p| p.join("Library").join("Caches"))
    } else {
        absolute("XDG_CACHE_HOME").or_else(|| absolute("HOME").map(|p| p.join(".cache")))
    }
}

#[test]
fn local_cache_requires_an_absolute_local_path_and_never_falls_back_to_roaming() {
    let root = std::env::temp_dir();
    assert_eq!(
        local_cache(|name| (name == "APPDATA").then(|| root.clone())),
        None
    );
    assert_eq!(local_cache(|_| Some(PathBuf::from("relative"))), None);
    let selected = local_cache(|name| Some(root.join(name)));
    let expected = if cfg!(windows) {
        root.join("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        root.join("HOME/Library/Caches")
    } else {
        root.join("XDG_CACHE_HOME")
    };
    assert_eq!(selected, Some(expected));
}
