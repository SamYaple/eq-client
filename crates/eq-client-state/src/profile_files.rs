//! The files this client keeps in the user's settings directory. As the
//! official client keeps its settings per character, each character on each
//! world has its own file; a shared one covers the screens before a
//! character enters and seeds characters that have none yet.
use bevy::{
    prelude::*,
    tasks::{IoTaskPool, Task, TaskPool, block_on, poll_once},
};
use eq_client_core::atomic_file;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Read as _},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// Named identity shared by character-specific settings stores.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterProfile {
    /// The world's short name.
    pub world: String,
    /// The character's name.
    pub character: String,
}

/// The character playing and their world, by name: whose settings files are
/// read. It changes only when either does, so a reader of the official
/// client's settings for the character reads them again on that change
/// alone.
#[derive(Resource, Default, Debug, PartialEq, Eq)]
pub struct Profile(Option<CharacterProfile>);

impl Profile {
    /// The character's and the world's names, once a character plays.
    pub fn names(&self) -> Option<(&str, &str)> {
        self.0
            .as_ref()
            .map(|profile| (profile.character.as_str(), profile.world.as_str()))
    }

    /// The named identity used by this client's settings files.
    pub fn key(&self) -> Option<CharacterProfile> {
        self.key_ref().cloned()
    }

    /// Borrows the profile for followers that only copy on a switch.
    pub fn key_ref(&self) -> Option<&CharacterProfile> {
        self.0.as_ref()
    }

    /// Whether this is the profile of the character playing in `world`.
    pub fn is_for(&self, world: &eq_client_core::world::ClientWorld) -> bool {
        self.names() == names(world)
    }

    /// The profile of the character playing in `world`.
    pub fn of(world: &eq_client_core::world::ClientWorld) -> Self {
        Self(playing(world))
    }
}

/// The character playing and their world, by name, as [`Profile::of`]
/// takes them.
fn names(world: &eq_client_core::world::ClientWorld) -> Option<(&str, &str)> {
    world
        .player()
        .map(|player| player.name.as_str())
        .zip(world.world_name())
}

/// The profile of the character playing, as the renderer's profile follower
/// will make it: for a reader that runs before it in the frame an admission
/// comes in.
pub fn playing(world: &eq_client_core::world::ClientWorld) -> Option<CharacterProfile> {
    names(world).map(|(character, world)| CharacterProfile {
        world: world.to_owned(),
        character: character.to_owned(),
    })
}

/// The shared file's name, or `<prefix>-<world>-<character>.txt` with
/// anything but letters, digits, `-` and `_` replaced.
pub fn name(prefix: &str, shared: &str, profile: Option<&CharacterProfile>) -> String {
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
pub fn exact_name(prefix: &str, profile: &CharacterProfile) -> String {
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

/// How an owner names its files, and how it tells its format's versions
/// apart.
#[derive(Clone, Copy, Debug)]
pub struct FileKind {
    prefix: &'static str,
    sanitized: bool,
    older: bool,
    shared: Option<&'static str>,
    header: Option<&'static str>,
}

impl FileKind {
    /// One file for each character, named by [`exact_name`].
    #[must_use]
    pub const fn new(prefix: &'static str) -> Self {
        Self {
            prefix,
            sanitized: false,
            older: false,
            shared: None,
            header: None,
        }
    }

    /// Named by the older [`name`] instead, as players' files already are.
    #[must_use]
    pub const fn sanitized(mut self) -> Self {
        self.sanitized = true;
        self
    }

    /// Whose older files, named by [`name`], are read for a character with
    /// none of the present name.
    #[must_use]
    pub const fn after_sanitized(mut self) -> Self {
        self.older = true;
        self
    }

    /// With a shared file, which serves the screens before a character
    /// enters and seeds the characters that have none.
    #[must_use]
    pub const fn shared(mut self, file: &'static str) -> Self {
        self.shared = Some(file);
        self
    }

    /// Whose first line is `header`, `# <what> v<number>`. A file of a
    /// higher number is a newer client's, which this one cannot read.
    #[must_use]
    pub const fn versioned(mut self, header: &'static str) -> Self {
        self.header = Some(header);
        self
    }

    /// The profile's file, or without a profile the shared one, if any.
    #[must_use]
    pub fn file(&self, profile: Option<&CharacterProfile>) -> Option<String> {
        match profile {
            None => self.shared.map(str::to_owned),
            Some(_) if self.sanitized => Some(name(self.prefix, "", profile)),
            Some(profile) => Some(exact_name(self.prefix, profile)),
        }
    }

    /// Refuses a text a newer client wrote.
    fn check(&self, text: Option<String>) -> io::Result<Option<String>> {
        if let (Some(text), Some(header)) = (&text, self.header) {
            check_version(text, header)?;
        }
        Ok(text)
    }
}

/// Refuses a text a newer client wrote: one whose first line is `header`,
/// `# <what> v<number>`, with a higher number.
///
/// # Errors
/// Says that a newer client wrote the text.
pub fn check_version(text: &str, header: &str) -> io::Result<()> {
    let newer = || {
        let (family, known) = header.rsplit_once('v')?;
        let read = text.lines().next()?.strip_prefix(family)?;
        let read = read.strip_prefix('v')?.trim().parse::<u32>();
        let known = known.parse().ok()?;
        Some(read.map_or(true, |read| read > known))
    };
    if newer().unwrap_or(false) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "a newer version of this client wrote it",
        ));
    }
    Ok(())
}

/// What [`Store::follow`] found for the profile it changed to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// The profile's own file, or before a character enters the shared one.
    Own(String),
    /// The character's file of the older name, where there is none of the
    /// present one ([`FileKind::after_sanitized`]).
    Older(String),
    /// The shared file, for a character with none of their own.
    Shared(String),
    /// No file.
    Missing,
    /// A file is there and could not be read. The owner goes on with its
    /// defaults, and the store saves nothing over the file.
    Unreadable,
}

impl Found {
    /// The text to start from, if there is one.
    #[must_use]
    pub fn text(self) -> Option<String> {
        match self {
            Self::Own(text) | Self::Older(text) | Self::Shared(text) => Some(text),
            Self::Missing | Self::Unreadable => None,
        }
    }
}

/// Follows the profile's file for one owner: finds it at each change of
/// profile, saves changes to it, retains dirty writes across those changes
/// and retries transient failures. The observed text is only an input
/// snapshot: pending entries remain dirty until their atomic write succeeds.
///
/// One rule covers every owner's files: a file that is there but cannot be
/// read is never written over. It stays protected until a later read of it
/// succeeds.
///
/// In the running client a change is written [`SAVE_DELAY`] after it is made,
/// with whatever else changed by then, and never on the frame thread
/// ([`save_in_background`]). A read gives the text on its way to disk.
#[derive(Default)]
pub struct Store {
    /// Whether the owner has read its file for the current profile.
    pub loaded: bool,
    /// The settings directory, where the user has one.
    pub directory: Option<PathBuf>,
    /// Whose file the store reads and writes.
    pub profile: Option<CharacterProfile>,
    observed: String,
    /// Lines of the current file its owner did not understand.
    kept: Vec<String>,
    pending: BTreeMap<String, Pending>,
    /// Files being written off the frame thread, one write each at a time.
    writing: BTreeMap<String, Writing>,
    /// Whether changes wait [`SAVE_DELAY`] and are written off the frame
    /// thread; else each is written as it is made.
    background: bool,
    /// Files that could not be read, which nothing is saved over.
    protected: BTreeSet<String>,
    /// When to try the current profile's unreadable file again.
    reread: Option<Wait>,
    /// Whether any character has already had a turn to read their settings.
    followed_character: bool,
    /// The unreadable sources can differ from the protected destinations.
    unread: BTreeSet<String>,
    /// Outstanding warnings and recoveries, one per file.
    warnings: BTreeMap<String, String>,
    recovered: BTreeSet<String>,
    existing_file_limit: Option<u64>,
}

struct Pending {
    text: String,
    /// When the next write may be tried.
    retry: Instant,
    /// The wait after the last failed write; None before one fails.
    delay: Option<Duration>,
}

struct Writing {
    text: String,
    /// The wait after the failed write before this one.
    delay: Option<Duration>,
    /// Set by whoever writes the text: the task as it starts, or the exit
    /// where the task has not.
    taken: Arc<AtomicBool>,
    task: Task<io::Result<()>>,
}

/// A failed try's wait for the next one.
struct Wait {
    until: Instant,
    delay: Duration,
}

/// How long a change waits for others to be written with it. A control being
/// dragged changes its setting every frame.
pub const SAVE_DELAY: Duration = Duration::from_millis(500);

/// Whether stores opened from now on write off the frame thread.
static BACKGROUND: AtomicBool = AtomicBool::new(false);

/// Makes every store opened from now on wait [`SAVE_DELAY`] with a change and
/// write it off the frame thread. The running client asks for this once;
/// tests, which read files right after a change, do not.
pub fn save_in_background() {
    BACKGROUND.store(true, Ordering::Relaxed);
}

/// The wait after a file's first failed read or write, doubling with each
/// further failure up to [`MAX_RETRY`].
const RETRY: Duration = Duration::from_secs(1);
const MAX_RETRY: Duration = Duration::from_secs(60);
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
    pub fn open(&mut self, directory: Option<&PathBuf>) {
        self.directory = directory.cloned();
        self.loaded = true;
        self.background = BACKGROUND.load(Ordering::Relaxed);
        if let Some(directory) = &self.directory {
            atomic_file::remove_stale(directory);
        }
    }

    /// Refuse to replace an oversized destination on any write attempt.
    pub fn protect_existing_size(&mut self, max_bytes: usize) {
        self.existing_file_limit = Some(max_bytes as u64);
    }

    /// One frame of an owner's file. While the profile stays, saves `text`
    /// if it `changed`. When the profile changes, saves the last one's text
    /// and says what is there for the new one, for the owner to load and
    /// then give back in its own form with [`Self::loaded_text`]. A file
    /// that could not be read is tried again, less often each time, and
    /// found once it can be.
    pub fn follow(
        &mut self,
        kind: &FileKind,
        (directory, profile): (Option<&PathBuf>, Option<&CharacterProfile>),
        now: Instant,
        changed: bool,
        text: impl FnOnce() -> Option<String>,
    ) -> Option<Found> {
        self.retry(now);
        if self.loaded && self.profile.as_ref() == profile {
            let Some(wait) = &self.reread else {
                if changed {
                    self.save_own(kind, text(), now);
                }
                return None;
            };
            if now < wait.until {
                return None;
            }
            let delay = (wait.delay * 2).min(MAX_RETRY);
            let found = self.find(kind);
            if found == Found::Unreadable {
                let until = now + delay;
                self.reread = Some(Wait { until, delay });
                return None;
            }
            self.reread = None;
            return Some(found);
        }
        if self.loaded {
            self.save_own(kind, text(), now);
        } else {
            self.open(directory);
        }
        self.profile = profile.cloned();
        let found = self.find(kind);
        self.followed_character |= profile.is_some();
        self.reread = (found == Found::Unreadable).then(|| Wait {
            until: now + RETRY,
            delay: RETRY,
        });
        Some(found)
    }

    /// Asks [`Self::follow`] to find the file again next frame: the owner
    /// cannot tell yet what a character with none starts from.
    pub fn defer(&mut self) {
        self.loaded = false;
    }

    /// The current profile's file, or the shared one where it has none. The
    /// profile's file is protected while either cannot be read.
    fn find(&mut self, kind: &FileKind) -> Found {
        self.kept.clear();
        let Some(own) = kind.file(self.profile.as_ref()) else {
            return Found::Missing;
        };
        let found = self.look(kind, &own);
        if found != Found::Unreadable {
            self.protected.remove(&own);
        }
        found
    }

    /// Reads `own`, then what stands in for it, up to the first one there.
    fn look(&mut self, kind: &FileKind, own: &str) -> Found {
        let older = (kind.older && self.profile.is_some())
            .then(|| name(kind.prefix, "", self.profile.as_ref()));
        let shared = kind.shared.filter(|shared| *shared != own);
        for (source, found) in [
            (Some(own), Found::Own as fn(String) -> Found),
            (older.as_deref(), Found::Older),
            (shared, Found::Shared),
        ] {
            let Some(source) = source else {
                continue;
            };
            let read = self.read(source).and_then(|text| kind.check(text));
            // Defaults saved now would stand in for an unreadable seed ever after.
            match self.checked(own, source, read) {
                Ok(Some(text)) => return found(text),
                Ok(None) => {}
                Err(_) => return Found::Unreadable,
            }
        }
        Found::Missing
    }

    /// What `profile` would start from, read without following it: their
    /// own file, else the shared one, where it can be read.
    pub fn peek(&self, kind: &FileKind, profile: Option<&CharacterProfile>) -> Found {
        let read = |name: &str| self.read(name).and_then(|text| kind.check(text));
        match kind.file(profile).map(|own| read(&own)) {
            Some(Ok(Some(text))) => return Found::Own(text),
            Some(Err(_)) => return Found::Unreadable,
            Some(Ok(None)) | None => {}
        }
        match kind.shared.map(read) {
            Some(Ok(Some(text))) => Found::Shared(text),
            Some(Err(_)) => Found::Unreadable,
            Some(Ok(None)) | None => Found::Missing,
        }
    }

    /// Reads a file for an owner that names its own, unsaved changes before
    /// disk. None when there is no such file. One that cannot be read is
    /// protected: nothing is saved over it.
    ///
    /// # Errors
    /// A read that fails for any reason but a missing file.
    pub fn load(&mut self, name: &str) -> io::Result<Option<String>> {
        let read = self.read(name);
        self.guard(name, read)
    }

    /// [`Self::load`], where a link or a file over `max_bytes` is one that
    /// cannot be read.
    ///
    /// # Errors
    /// A read that fails, a link, or a file over `max_bytes`.
    pub fn load_bounded(&mut self, name: &str, max_bytes: usize) -> io::Result<Option<String>> {
        let read = self.read_bounded(name, max_bytes);
        self.guard(name, read)
    }

    /// Keeps [`Self::save`] from `name`, whose text the owner cannot make
    /// sense of, until it is read again.
    pub fn protect(&mut self, name: &str, why: &str) {
        self.refuse(name, name, &io::Error::other(why.to_owned()));
    }

    /// Whether `name` could not be read, so that nothing is saved over it.
    pub fn protected(&self, name: &str) -> bool {
        self.protected.contains(name)
    }

    /// One line per file when a read starts to fail and when it succeeds again.
    pub fn take_notice(&mut self) -> Option<String> {
        if let Some((_, warning)) = self.warnings.pop_first() {
            return Some(warning);
        }
        let file = self.recovered.pop_first()?;
        Some(format!("Loaded {file}. Changes can be saved again."))
    }

    /// Protects `name` when this read of it failed, and no longer when not.
    fn guard(
        &mut self,
        name: &str,
        read: io::Result<Option<String>>,
    ) -> io::Result<Option<String>> {
        if read.is_ok() {
            self.protected.remove(name);
        }
        self.checked(name, name, read)
    }

    /// A missing file allows defaults, but no settings were loaded from it.
    fn checked(
        &mut self,
        own: &str,
        source: &str,
        read: io::Result<Option<String>>,
    ) -> io::Result<Option<String>> {
        match &read {
            Ok(text) => {
                if let Some(file) = self.unread.take(source)
                    && text.is_some()
                {
                    self.recovered.insert(file);
                }
            }
            Err(error) => self.refuse(own, source, error),
        }
        read
    }

    /// Protects `name` because `unread` could not be read, and says so the
    /// first time.
    fn refuse(&mut self, name: &str, unread: &str, error: &io::Error) {
        // The startup warning covers the first character using that same
        // unreadable file. Each later character still needs their own warning.
        let kept_from = self.protected.insert(name.to_owned());
        // Returning to character select protects the shared file itself, but
        // there is no new character to warn there.
        let new_character = kept_from && self.followed_character && self.profile.is_some();
        let news = self.unread.insert(unread.to_owned()) || new_character;
        // A reader can still reject the contents after a successful disk read.
        // Cancel that recovery without repeating the original warning.
        if news && !self.recovered.remove(unread) {
            warn!("Could not read {unread}, so nothing is saved to {name}: {error}");
            self.warnings.insert(
                unread.to_owned(),
                format!(
                    "Could not read {unread} in the settings folder ({error}). \
                     It is left as it is, and changes to these settings are not saved."
                ),
            );
        }
    }

    /// For a test: a file's text, unsaved changes before disk.
    #[cfg(any(test, feature = "testing"))]
    pub fn text(&self, name: &str) -> Option<String> {
        self.read(name).ok().flatten()
    }

    /// Unsaved state before disk, including after returning to a profile.
    /// None is a missing file.
    fn read(&self, name: &str) -> io::Result<Option<String>> {
        self.read_with(name, |path| std::fs::read_to_string(path))
    }

    fn read_bounded(&self, name: &str, max_bytes: usize) -> io::Result<Option<String>> {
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
        if let Some(writing) = self.writing.get(name) {
            return Ok(Some(writing.text.clone()));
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
    ///
    /// # Errors
    /// A write or read of the file that fails.
    pub fn seed(&mut self, name: &str, text: &str) -> io::Result<Option<String>> {
        let Some(directory) = &self.directory else {
            return Ok(None);
        };
        let path = directory.join(name);
        match atomic_file::write_with(&path, text.as_bytes(), publish_seed) {
            Ok(()) => Ok(None),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => self.load(name),
            Err(error) => Err(error),
        }
    }

    /// Whether the last write failed, and the latest changes still need to
    /// reach disk. A change on its first way there is not pending.
    pub fn pending(&self, name: &str) -> bool {
        let pending = self.pending.get(name).map(|pending| pending.delay);
        let writing = self.writing.get(name).map(|writing| writing.delay);
        pending.or(writing).flatten().is_some()
    }

    /// A fixture follows the owner's actual deadline instead of guessing it.
    #[cfg(any(test, feature = "testing"))]
    pub fn pending_retry(&self, name: &str) -> Option<Instant> {
        self.pending.get(name).map(|pending| pending.retry)
    }

    /// Records the loaded codec's canonical form without scheduling a write.
    pub fn loaded_text(&mut self, text: String) {
        self.observed = text;
    }

    /// Keeps the lines of the found file its owner did not understand, such
    /// as a newer client's, in every later save of it. They go before the
    /// owner's own, which win where a name stands twice.
    pub fn keep_lines(&mut self, lines: Vec<String>) {
        if !lines.is_empty() {
            let file = self.profile.as_ref().map(|profile| &profile.character);
            warn!(
                count = lines.len(),
                first = lines[0],
                character = file,
                "Settings lines not understood; they stay in the file"
            );
        }
        self.kept = lines;
    }

    /// [`Self::save`] to the current profile's file, where it has one.
    pub fn save_own(&mut self, kind: &FileKind, text: Option<String>, now: Instant) {
        if let Some((name, text)) = kind.file(self.profile.as_ref()).zip(text) {
            self.save(name, text, now);
        }
    }

    /// Queues a changed serialization to be written once its wait is over.
    /// A file that could not be read is left alone.
    pub fn save(&mut self, name: String, text: String, now: Instant) {
        if self.directory.is_none() || self.observed == text || self.protected(&name) {
            return;
        }
        self.observed.clone_from(&text);
        let text = with_kept(text, &self.kept);
        // Editing a dirty file keeps its deadline: a long drag is saved as it
        // goes, and a failing file is not retried every frame.
        let first = if self.background {
            now + SAVE_DELAY
        } else {
            now
        };
        let (retry, delay) = self
            .pending
            .get(&name)
            .map_or((first, None), |pending| (pending.retry, pending.delay));
        self.pending.insert(name, Pending { text, retry, delay });
        self.retry(now);
    }

    /// Writes each dirty file once its wait is over. After a failed write the
    /// wait starts at a second and doubles with each failure, up to a minute;
    /// a run of failures warns once as it starts and says so once it ends.
    pub fn retry(&mut self, now: Instant) {
        let mut done = Vec::new();
        self.writing.retain(|name, writing| {
            let Some(result) = block_on(poll_once(&mut writing.task)) else {
                return true;
            };
            let text = std::mem::take(&mut writing.text);
            done.push((name.clone(), text, writing.delay, result));
            false
        });
        for (name, text, delay, result) in done {
            self.written(name, text, delay, result, now);
        }
        let Some(directory) = self.directory.clone() else {
            return;
        };
        let due: Vec<String> = self
            .pending
            .iter()
            .filter(|(name, pending)| now >= pending.retry && !self.writing.contains_key(*name))
            .map(|(name, _)| name.clone())
            .collect();
        for name in due {
            let Some(Pending { text, delay, .. }) = self.pending.remove(&name) else {
                continue;
            };
            let path = directory.join(&name);
            let limit = self.existing_file_limit;
            if self.background {
                let bytes = text.clone();
                let taken = Arc::new(AtomicBool::new(false));
                let started = Arc::clone(&taken);
                let task = IoTaskPool::get_or_init(TaskPool::new).spawn(async move {
                    if started.swap(true, Ordering::Relaxed) {
                        return Ok(());
                    }
                    write(&path, &bytes, limit)
                });
                let writing = Writing {
                    text,
                    delay,
                    taken,
                    task,
                };
                self.writing.insert(name, writing);
            } else {
                let result = write(&path, &text, limit);
                self.written(name, text, delay, result, now);
            }
        }
    }

    /// Takes a write's result: a text that did not reach disk is dirty again,
    /// unless a newer one already is.
    fn written(
        &mut self,
        name: String,
        text: String,
        delay: Option<Duration>,
        result: io::Result<()>,
        now: Instant,
    ) {
        let newer = self.pending.get_mut(&name);
        match (result, delay) {
            (Ok(()), None) => {}
            (Ok(()), Some(_)) => {
                info!("Saved settings to {name} after failing");
                if let Some(newer) = newer {
                    newer.delay = None;
                }
            }
            (Err(error), delay) => {
                if delay.is_none() {
                    warn!("Could not save settings to {name}, retrying: {error}");
                }
                let delay = delay.map_or(RETRY, |delay| (delay * 2).min(MAX_RETRY));
                let text = newer.map_or(text, |newer| std::mem::take(&mut newer.text));
                self.pending.insert(
                    name,
                    Pending {
                        text,
                        retry: now + delay,
                        delay: Some(delay),
                    },
                );
            }
        }
    }

    /// Makes one final attempt for every dirty file, including inactive profiles,
    /// once the writes under way are done. A failure retains its text and
    /// ordinary retry deadline without claiming durability or asking the
    /// application to stay open.
    ///
    /// A write still queued behind other tasks is made here instead. One that
    /// has started is waited for with no limit, as the writes here are: two
    /// writers of one file could leave the older text.
    pub fn attempt_pending_on_exit(&mut self) {
        // A later change has no next frame to be written in.
        self.background = false;
        let Some(directory) = &self.directory else {
            return;
        };
        for (name, writing) in std::mem::take(&mut self.writing) {
            let queued = !writing.taken.swap(true, Ordering::Relaxed);
            if queued || block_on(writing.task).is_err() {
                self.pending.entry(name).or_insert(Pending {
                    text: writing.text,
                    retry: Instant::now(),
                    delay: writing.delay,
                });
            }
        }
        self.pending.retain(|name, pending| {
            let path = directory.join(name);
            match write(&path, &pending.text, self.existing_file_limit) {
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

/// `text` with `kept` after its first line, the header.
fn with_kept(text: String, kept: &[String]) -> String {
    if kept.is_empty() {
        return text;
    }
    let (header, rest) = text.split_once('\n').unwrap_or((&text, ""));
    format!("{header}\n{}\n{rest}", kept.join("\n"))
}

/// Reads once more after `pause` when the first read is refused. Windows can
/// refuse to open a file at the moment another running client replaces it;
/// that refusal says nothing about the file. Whatever the second read says
/// stands.
fn again_if_refused<T>(read: impl Fn() -> io::Result<T>, pause: Duration) -> io::Result<T> {
    match read() {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            std::thread::sleep(pause);
            read()
        }
        result => result,
    }
}

/// Atomically replaces a file, unless it is over the owner's limit.
fn write(path: &Path, text: &str, existing_file_limit: Option<u64>) -> io::Result<()> {
    atomic_file::write_with(path, text.as_bytes(), |staged, dest| {
        if let Some(limit) = existing_file_limit {
            match dest.symlink_metadata() {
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
        std::fs::rename(staged, dest)
    })
}

pub mod packs;
#[cfg(any(test, feature = "testing"))]
mod scratch;
#[cfg(test)]
mod tests;
#[cfg(any(test, feature = "testing"))]
pub use scratch::Scratch;
