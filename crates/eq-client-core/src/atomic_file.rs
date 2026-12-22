//! Writes a whole file in one step. Neither a crash nor another running
//! client ever leaves, or reads, half of one: the bytes go to a staging file
//! only this write uses, reach the disk, and then take the file's name.
use std::{
    fs::{File, OpenOptions},
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime},
};

/// How old a staging file must be before it counts as left by a crash rather
/// than one another running client is still writing.
const STALE: Duration = Duration::from_secs(60);

/// Replaces the file at `path`, or creates it, and its folder too.
///
/// # Errors
/// A folder, staging file or replacement the system refuses. The file at
/// `path` is then as it was.
pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_with(path, bytes, |staged, dest| std::fs::rename(staged, dest))
}

/// Writes `bytes` to a staging file beside `path`, then has `publish` give
/// it that name (from, to). The staging file is removed when that fails.
///
/// # Errors
/// A folder or staging file the system refuses, or `publish`'s own error.
pub fn write_with(
    path: &Path,
    bytes: &[u8],
    publish: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory)?;
    }
    let (staged, mut file) = stage(path)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        publish(&staged, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(staged);
    }
    result
}

/// A new staging file for `path`, `<stem>.<process>.<number>.tmp`, which no
/// other write or running client shares.
fn stage(path: &Path) -> io::Result<(PathBuf, File)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    loop {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let staged = path.with_extension(format!("{}.{number}.tmp", std::process::id()));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staged)
        {
            Ok(file) => return Ok((staged, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error),
        }
    }
}

/// Removes the staging files a crash left in `directory`: those older than a
/// minute. Younger ones may be another running client's, so they stay; other
/// files are never touched.
pub fn remove_stale(directory: &Path) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        if !entry.file_name().to_str().is_some_and(is_staging) {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > STALE);
        if old && let Err(error) = std::fs::remove_file(entry.path()) {
            tracing::warn!("Could not remove {}: {error}", entry.path().display());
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

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(line: u32) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("eq-client-atomic-{}-{line}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        path
    }

    #[test]
    fn a_file_is_replaced_whole_or_left_as_it_was() {
        let directory = folder(line!());
        let path = directory.join("kept.txt");
        replace(&path, b"first").unwrap();
        replace(&path, b"second").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        let refused = write_with(&path, b"third", |staged, _| {
            assert_eq!(std::fs::read(staged).unwrap(), b"third");
            Err(io::ErrorKind::PermissionDenied.into())
        });
        assert_eq!(refused.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn only_old_staging_files_are_removed() {
        let directory = folder(line!());
        std::fs::create_dir_all(&directory).unwrap();
        let old = SystemTime::now() - STALE * 2;
        let planted = |name: &str, modified: SystemTime| {
            let path = directory.join(name);
            std::fs::write(&path, "x").unwrap();
            File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(modified)
                .unwrap();
            path
        };
        let crashed = planted("options-W-C.4242.7.tmp", old);
        let running = planted("options-W-C.4243.0.tmp", SystemTime::now());
        let settings = planted("options-W-C.txt", old);
        let other = planted("notes.1.tmp", old);
        remove_stale(&directory);
        assert!(!crashed.exists());
        assert!(running.exists());
        assert!(settings.exists());
        assert!(other.exists());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn staging_names_are_a_stem_two_numbers_and_tmp() {
        assert!(is_staging("options-W-C.4242.7.tmp"));
        // As a write names them.
        let staged = Path::new("windows.txt").with_extension("12.3.tmp");
        assert!(is_staging(staged.to_str().unwrap()));
        for name in [
            "options.tmp",
            "a.1.tmp",
            ".1.2.tmp",
            "a.1.x.tmp",
            "a.1.2.txt",
            "a..2.tmp",
        ] {
            assert!(!is_staging(name), "{name}");
        }
    }
}
