//! The files this client keeps in the user's settings directory. As the
//! official client keeps its settings per character, each character on each
//! world has its own file; a shared one covers the screens before a
//! character enters and seeds characters that have none yet.
use bevy::prelude::*;
use std::{
    collections::BTreeMap,
    io::{self, Read as _},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Named identity shared by character-specific settings stores.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CharacterProfile {
    pub(crate) world: String,
    pub(crate) character: String,
}

/// The character playing and their world, by name: whose settings files are
/// read. It changes only when either does, so a reader of the official
/// client's settings for the character reads them again on that change
/// alone.
#[derive(Resource, Default, Debug, PartialEq, Eq)]
pub(crate) struct Profile(Option<CharacterProfile>);

impl Profile {
    /// The character's and the world's names, once a character plays.
    pub(crate) fn names(&self) -> Option<(&str, &str)> {
        self.0
            .as_ref()
            .map(|profile| (profile.character.as_str(), profile.world.as_str()))
    }

    /// The named identity used by this client's settings files.
    pub(crate) fn key(&self) -> Option<CharacterProfile> {
        self.key_ref().cloned()
    }

    /// Borrows the profile for followers that only copy on a switch.
    pub(crate) fn key_ref(&self) -> Option<&CharacterProfile> {
        self.0.as_ref()
    }
}

/// Keeps [`Profile`] on the character playing and their world, changing it
/// only when either changes.
pub(crate) fn follow(online: Res<crate::online::OnlineState>, mut profile: ResMut<Profile>) {
    let current = names(online.world());
    if profile.names() != current {
        profile.0 = current.map(|(character, world)| CharacterProfile {
            world: world.to_owned(),
            character: character.to_owned(),
        });
    }
}

/// The character playing and their world, by name, as [`follow`] will keep
/// them.
fn names(world: &eq_client_core::world::ClientWorld) -> Option<(&str, &str)> {
    world
        .player()
        .map(|player| player.name.as_str())
        .zip(world.world_name())
}

/// The profile of the character playing, as [`follow`] will make it: for a
/// reader that runs before it in the frame an admission comes in.
pub(crate) fn playing(world: &eq_client_core::world::ClientWorld) -> Option<CharacterProfile> {
    names(world).map(|(character, world)| CharacterProfile {
        world: world.to_owned(),
        character: character.to_owned(),
    })
}

/// The shared file's name, or `<prefix>-<world>-<character>.txt` with
/// anything but letters, digits, `-` and `_` replaced.
pub(crate) fn name(prefix: &str, shared: &str, profile: Option<&CharacterProfile>) -> String {
    let clean = |text: &str| -> String {
        text.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    };
    profile.map_or_else(
        || shared.to_owned(),
        |profile| {
            format!(
                "{prefix}-{}-{}.txt",
                clean(&profile.world),
                clean(&profile.character)
            )
        },
    )
}

/// Collision-free profile names for files containing profile-scoped identities.
/// A dot separates this namespace from the older sanitizer's filenames.
pub(crate) fn exact_name(prefix: &str, profile: &CharacterProfile) -> String {
    use std::fmt::Write as _;

    fn append_hex(out: &mut String, text: &str) {
        for byte in text.bytes() {
            let _ = write!(out, "{byte:02x}");
        }
    }

    let mut name = format!("{prefix}.v2-");
    append_hex(&mut name, &profile.world);
    name.push('-');
    append_hex(&mut name, &profile.character);
    name.push_str(".txt");
    name
}

/// Retains dirty writes across profile switches and retries transient failures.
/// The observed text is only an input snapshot: pending entries remain dirty
/// until their atomic write succeeds.
#[derive(Default)]
pub(crate) struct Store {
    pub(crate) loaded: bool,
    pub(crate) directory: Option<PathBuf>,
    pub(crate) profile: Option<CharacterProfile>,
    observed: String,
    pending: BTreeMap<String, Pending>,
    existing_file_limit: Option<u64>,
}

struct Pending {
    text: String,
    /// When the next write may be tried.
    retry: Instant,
    /// The wait after the last failed write; None before one fails.
    delay: Option<Duration>,
}

/// The wait after a file's first failed write, doubling with each further
/// failure up to [`MAX_RETRY`].
const RETRY: Duration = Duration::from_secs(1);
const MAX_RETRY: Duration = Duration::from_secs(60);
/// How old a staging file must be before it counts as left by a crash rather
/// than one another running client is still writing.
const STALE_STAGING: Duration = Duration::from_secs(60);
/// How long a refused read waits before its one second try. Another running
/// client replaces a settings file in far less.
const READ_RETRY: Duration = Duration::from_millis(10);

// On Windows, publish the completed import by moving it without replacement.
// Creating a second hard link and unlinking the staging name can leave the
// first edit unable to replace the imported file.
#[cfg(windows)]
fn publish_seed(partial: &Path, dest: &Path) -> io::Result<()> {
    // Both names are in the same directory. Resolve only the directory to
    // keep long Windows paths usable without following an existing destination.
    let (Some(parent), Some(staged), Some(name)) =
        (partial.parent(), partial.file_name(), dest.file_name())
    else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let directory = parent.canonicalize()?;
    let mut path = tempfile::TempPath::try_from_path(directory.join(staged))?;
    // The outer writer already removes its staging file on every error.
    path.disable_cleanup(true);
    path.persist_noclobber(directory.join(name))
        .map_err(|failure| failure.error)
}

#[cfg(not(windows))]
fn publish_seed(partial: &Path, dest: &Path) -> io::Result<()> {
    std::fs::hard_link(partial, dest)?;
    let _ = std::fs::remove_file(partial);
    Ok(())
}

impl Store {
    /// Takes the settings directory once, the first time the store loads,
    /// and removes the staging files a crash left there.
    pub(crate) fn open(&mut self, directory: Option<&PathBuf>) {
        self.directory = directory.cloned();
        self.loaded = true;
        if let Some(directory) = &self.directory {
            remove_stale_staging(directory, std::time::SystemTime::now());
        }
    }

    /// Refuse to replace an oversized destination on any write attempt.
    pub(crate) fn protect_existing_size(&mut self, max_bytes: usize) {
        self.existing_file_limit = Some(max_bytes as u64);
    }

    /// Reads unsaved state before disk, including after returning to a profile.
    pub(crate) fn read(&self, name: &str) -> Option<String> {
        self.read_result(name).ok().flatten()
    }

    /// Distinguishes a missing profile file from one that could not be read.
    pub(crate) fn read_result(&self, name: &str) -> io::Result<Option<String>> {
        self.read_with(name, |path| std::fs::read_to_string(path))
    }

    /// Treat an oversized disk file as unreadable so callers can protect it
    /// from replacement. In-memory pending edits still take precedence.
    pub(crate) fn read_bounded(&self, name: &str, max_bytes: usize) -> io::Result<Option<String>> {
        self.read_with(name, |path| {
            // Match the replacement check: a link is never followed, so a file
            // the store would refuse to replace is not loaded as editable.
            if !path.symlink_metadata()?.is_file() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Profile settings must be a regular file",
                ));
            }
            let mut text = String::new();
            std::fs::File::open(path)?
                .take((max_bytes as u64).saturating_add(1))
                .read_to_string(&mut text)?;
            if text.len() > max_bytes {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Profile settings exceed the size limit",
                ));
            }
            Ok(text)
        })
    }

    fn read_with(
        &self,
        name: &str,
        read: impl Fn(&Path) -> io::Result<String>,
    ) -> io::Result<Option<String>> {
        if let Some(pending) = self.pending.get(name) {
            return Ok(Some(pending.text.clone()));
        }
        let Some(directory) = &self.directory else {
            return Ok(None);
        };
        let path = directory.join(name);
        match again_if_refused(|| read(&path), READ_RETRY) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Atomically installs a first-use import. If another instance won the race,
    /// return its saved contents so the caller adopts them.
    pub(crate) fn seed(&self, name: &str, text: &str) -> io::Result<Option<String>> {
        let Some(directory) = &self.directory else {
            return Ok(None);
        };
        let path = directory.join(name);
        match write_with(directory, &path, text, None, publish_seed) {
            Ok(()) => Ok(None),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => self.read_result(name),
            Err(error) => Err(error),
        }
    }

    /// Whether the latest changes still need to reach disk.
    pub(crate) fn pending(&self, name: &str) -> bool {
        self.pending.contains_key(name)
    }

    /// A fixture follows the owner's actual deadline instead of guessing it.
    #[cfg(test)]
    pub(crate) fn pending_retry(&self, name: &str) -> Option<Instant> {
        self.pending.get(name).map(|pending| pending.retry)
    }

    /// Records the loaded codec's canonical form without scheduling a write.
    pub(crate) fn loaded_text(&mut self, text: String) {
        self.observed = text;
    }

    /// Queues a changed serialization and attempts its first write immediately.
    pub(crate) fn save(&mut self, name: String, text: String, now: Instant) {
        if self.directory.is_none() || self.observed == text {
            return;
        }
        self.observed.clone_from(&text);
        // Editing a dirty file keeps its backoff instead of retrying every frame.
        let (retry, delay) = self
            .pending
            .get(&name)
            .map_or((now, None), |pending| (pending.retry, pending.delay));
        self.pending.insert(name, Pending { text, retry, delay });
        self.retry(now);
    }

    /// Retries each dirty file once its wait is over. The wait starts at a
    /// second and doubles with each failure, up to a minute; a run of
    /// failures warns once as it starts and says so once it ends.
    pub(crate) fn retry(&mut self, now: Instant) {
        let Some(directory) = &self.directory else {
            return;
        };
        self.pending.retain(|name, pending| {
            if now < pending.retry {
                return true;
            }
            let path = directory.join(name);
            match write_pending(directory, &path, pending, self.existing_file_limit) {
                Ok(()) => false,
                Err(error) => {
                    let delay = match pending.delay {
                        None => {
                            warn!(
                                "Could not save settings to {}, retrying: {error}",
                                path.display()
                            );
                            RETRY
                        }
                        Some(delay) => (delay * 2).min(MAX_RETRY),
                    };
                    pending.delay = Some(delay);
                    pending.retry = now + delay;
                    true
                }
            }
        });
    }

    /// Makes one final attempt for every dirty file, including inactive profiles.
    /// A failure retains its text and ordinary retry deadline without claiming
    /// durability or asking the application to stay open.
    pub(crate) fn attempt_pending_on_exit(&mut self) {
        let Some(directory) = &self.directory else {
            return;
        };
        self.pending.retain(|name, pending| {
            let path = directory.join(name);
            match write_pending(directory, &path, pending, self.existing_file_limit) {
                Ok(()) => false,
                Err(error) => {
                    warn!(
                        "Could not save settings to {} on exit; changes remain unsaved: {error}",
                        path.display()
                    );
                    true
                }
            }
        });
    }
}

/// The same atomic writer and file policies serve routine and final attempts.
fn write_pending(
    directory: &Path,
    path: &Path,
    pending: &Pending,
    existing_file_limit: Option<u64>,
) -> io::Result<()> {
    write(directory, path, &pending.text, existing_file_limit)?;
    if pending.delay.is_some() {
        info!("Saved settings to {} after failing", path.display());
    }
    Ok(())
}

/// Reads once more after `pause` when the first read is refused. Windows can
/// refuse to open a file at the moment another running client replaces it;
/// that refusal says nothing about the file, and a caller that took it for a
/// missing or unreadable one would load defaults and later save them over
/// the character's settings. Whatever the second read says stands.
fn again_if_refused<T>(read: impl Fn() -> io::Result<T>, pause: Duration) -> io::Result<T> {
    match read() {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            std::thread::sleep(pause);
            read()
        }
        result => result,
    }
}

/// Removes the staging files [`write`] names `<stem>.<digits>.<digits>.tmp`
/// that are older than [`STALE_STAGING`]: a crash between creating one and
/// renaming it leaves it behind. Younger ones may be another running
/// client's, so they stay; other files are never touched.
fn remove_stale_staging(directory: &Path, now: std::time::SystemTime) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !is_staging(name) {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > STALE_STAGING);
        if old && let Err(error) = std::fs::remove_file(entry.path()) {
            warn!("Could not remove {}: {error}", entry.path().display());
        }
    }
}

/// Whether `name` is a staging file's, `<stem>.<digits>.<digits>.tmp`.
fn is_staging(name: &str) -> bool {
    let mut parts = name.rsplitn(4, '.');
    let digits = |part: Option<&str>| {
        part.is_some_and(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    };
    parts.next() == Some("tmp")
        && digits(parts.next())
        && digits(parts.next())
        && parts.next().is_some_and(|stem| !stem.is_empty())
}

/// Atomically replaces a file using an exclusively created staging file, so
/// simultaneous client instances never share a temporary file.
fn write(
    directory: &Path,
    path: &Path,
    text: &str,
    existing_file_limit: Option<u64>,
) -> io::Result<()> {
    write_with(
        directory,
        path,
        text,
        existing_file_limit,
        |partial, dest| std::fs::rename(partial, dest),
    )
}

fn write_with(
    directory: &Path,
    path: &Path,
    text: &str,
    existing_file_limit: Option<u64>,
    publish: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    use std::{
        fs::OpenOptions,
        io::Write,
        sync::atomic::{AtomicU64, Ordering},
    };
    static NEXT: AtomicU64 = AtomicU64::new(0);
    std::fs::create_dir_all(directory)?;
    let (partial, mut file) = loop {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let partial = path.with_extension(format!("{}.{}.tmp", std::process::id(), number));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&partial)
        {
            Ok(file) => break (partial, file),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error),
        }
    };
    let result = (|| {
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        if let Some(limit) = existing_file_limit {
            match path.symlink_metadata() {
                Ok(metadata) if !metadata.is_file() || metadata.len() > limit => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Existing profile settings exceed the size limit or are not a regular file",
                    ));
                }
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => (),
            }
        }
        publish(&partial, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(partial);
    }
    result
}

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use tests::Scratch;

#[cfg(test)]
mod profile_tests {
    use super::*;
    use crate::online::{OnlineState, testing};

    #[test]
    fn the_profile_changes_only_when_the_character_or_world_does() {
        let mut app = App::new();
        app.init_resource::<Profile>()
            .insert_resource(OnlineState::new(true))
            .add_systems(Update, follow);
        app.update();
        assert_eq!(app.world().resource::<Profile>().names(), None);
        // The world names itself, and a character enters it.
        {
            let mut online = app.world_mut().resource_mut::<OnlineState>();
            testing::news(
                &mut online,
                [eq_client_core::WorldEvent::WorldName {
                    short_name: "testworld".into(),
                }],
            );
            testing::admit(&mut online, 1, testing::player(7));
        }
        app.update();
        let entered = app
            .world()
            .resource::<Profile>()
            .names()
            .map(|(_, world)| world);
        assert_eq!(entered, Some("testworld"));
        // Another frame with the same character changes nothing.
        let tick = app.world().resource_ref::<Profile>().last_changed();
        app.update();
        assert_eq!(app.world().resource_ref::<Profile>().last_changed(), tick);
    }
}
