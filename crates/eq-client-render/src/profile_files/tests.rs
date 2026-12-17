use super::*;

fn folder() -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!(
        "eq-client-profile-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn failed_writes_recover_without_edits_and_survive_profile_changes() {
    let root = folder();
    let directory = root.join("settings");
    std::fs::write(&directory, "blocks directory creation").unwrap();
    let mut store = Store {
        directory: Some(directory.clone()),
        ..Default::default()
    };
    let now = Instant::now();
    store.save("first.txt".into(), "first changes".into(), now);
    store.loaded_text("second defaults".into());
    store.save("second.txt".into(), "second changes".into(), now);
    assert_eq!(store.pending.len(), 2);
    assert_eq!(store.read("first.txt").as_deref(), Some("first changes"));
    std::fs::remove_file(&directory).unwrap();
    std::fs::create_dir_all(&directory).unwrap();
    store.retry(now + RETRY / 2);
    assert!(
        !directory.join("first.txt").exists(),
        "backoff must still apply"
    );
    store.retry(now + RETRY);
    assert!(store.pending.is_empty());
    assert_eq!(
        std::fs::read_to_string(directory.join("first.txt")).unwrap(),
        "first changes"
    );
    assert_eq!(
        std::fs::read_to_string(directory.join("second.txt")).unwrap(),
        "second changes"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn further_edits_replace_dirty_text_without_resetting_its_backoff() {
    let root = folder();
    let directory = root.join("settings");
    std::fs::write(&directory, "blocked").unwrap();
    let mut store = Store {
        directory: Some(directory.clone()),
        ..Default::default()
    };
    let now = Instant::now();
    store.save("options.txt".into(), "old".into(), now);
    store.save("options.txt".into(), "latest".into(), now + RETRY / 2);
    assert_eq!(store.pending["options.txt"].retry, now + RETRY);
    std::fs::remove_file(&directory).unwrap();
    store.retry(now + RETRY);
    assert_eq!(
        std::fs::read_to_string(directory.join("options.txt")).unwrap(),
        "latest"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_failing_file_waits_twice_as_long_each_time_up_to_a_minute() {
    let root = folder();
    let directory = root.join("settings");
    std::fs::write(&directory, "blocked").unwrap();
    let mut store = Store {
        directory: Some(directory.clone()),
        ..Default::default()
    };
    let start = Instant::now();
    store.save("options.txt".into(), "text".into(), start);
    let mut now = start;
    let mut waits = Vec::new();
    for _ in 0..8 {
        let retry = store.pending["options.txt"].retry;
        let wait = retry.duration_since(now);
        waits.push(wait);
        // Nothing is tried before the wait is over.
        store.retry(now + wait / 2);
        now = retry;
        assert_eq!(store.pending["options.txt"].retry, now);
        store.retry(now);
    }
    assert_eq!(waits, [1, 2, 4, 8, 16, 32, 60, 60].map(Duration::from_secs));
    std::fs::remove_file(&directory).unwrap();
    store.retry(store.pending["options.txt"].retry);
    assert!(store.pending.is_empty());
    assert_eq!(
        std::fs::read_to_string(directory.join("options.txt")).unwrap(),
        "text"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn opening_removes_only_old_staging_files() {
    let directory = folder();
    let old = std::time::SystemTime::now() - STALE_STAGING * 2;
    let planted = |name: &str, modified: std::time::SystemTime| {
        let path = directory.join(name);
        std::fs::write(&path, "x").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        path
    };
    let crashed = planted("options-W-C.4242.7.tmp", old);
    let running = planted("options-W-C.4243.0.tmp", std::time::SystemTime::now());
    let settings = planted("options-W-C.txt", old);
    let other = planted("notes.1.tmp", old);
    let mut store = Store::default();
    store.open(Some(&directory));
    assert!(store.loaded);
    assert!(!crashed.exists());
    assert!(running.exists());
    assert!(settings.exists());
    assert!(other.exists());
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn staging_names_are_a_stem_two_numbers_and_tmp() {
    assert!(is_staging("options-W-C.4242.7.tmp"));
    // As write names them.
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

#[test]
fn concurrent_writers_publish_only_complete_files() {
    const SIZE: usize = 32_768;
    const NAME: &str = "options.txt";

    let directory = folder();
    let path = directory.join(NAME);
    write(&directory, &path, &"0".repeat(SIZE), None).unwrap();
    let complete = |text: &[u8]| {
        assert_eq!(text.len(), SIZE);
        assert!(text.iter().all(|byte| *byte == text[0]));
    };
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..4_u8)
            .map(|writer| {
                let directory = &directory;
                scope.spawn(move || {
                    let mut store = Store::default();
                    store.open(Some(directory));
                    let mut now = Instant::now();
                    for round in 0..8 {
                        let text = char::from(b'A' + writer * 8 + round)
                            .to_string()
                            .repeat(SIZE);
                        store.save(NAME.to_owned(), text, now);
                        // Advance the Store's clock through its normal backoff.
                        // While another thread owns the file, a failed attempt
                        // leaves this complete serialization dirty.
                        for _ in 0..128 {
                            if !store.pending(NAME) {
                                break;
                            }
                            std::thread::yield_now();
                            now += MAX_RETRY;
                            store.retry(now);
                        }
                        assert!(
                            !store.pending(NAME),
                            "writer {writer} did not publish round {round}"
                        );
                    }
                })
            })
            .collect();
        while handles.iter().any(|handle| !handle.is_finished()) {
            match std::fs::read(&path) {
                Ok(text) => complete(&text),
                // Windows can refuse to open a file at the moment a
                // writer replaces it. A refusal shows no file at all, so
                // the reader looks again; a file it does read is whole.
                Err(error) if cfg!(windows) && error.kind() == io::ErrorKind::PermissionDenied => {}
                Err(error) => panic!("reading the published file: {error}"),
            }
            std::thread::yield_now();
        }
        for handle in handles {
            handle.join().unwrap();
        }
    });
    let final_text = std::fs::read(&path).unwrap();
    complete(&final_text);
    assert!(b"HPX`".contains(&final_text[0]));
    assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_refused_read_is_tried_once_more_and_no_other_failure_is() {
    use std::cell::Cell;
    let refused = || io::Error::from(io::ErrorKind::PermissionDenied);

    let tries = Cell::new(0);
    let read = again_if_refused(
        || {
            tries.set(tries.get() + 1);
            if tries.get() == 1 {
                Err(refused())
            } else {
                Ok("whole")
            }
        },
        Duration::ZERO,
    );
    assert_eq!((read.unwrap(), tries.get()), ("whole", 2));

    let tries = Cell::new(0);
    let read: io::Result<()> = again_if_refused(
        || {
            tries.set(tries.get() + 1);
            Err(refused())
        },
        Duration::ZERO,
    );
    assert_eq!(
        (read.unwrap_err().kind(), tries.get()),
        (io::ErrorKind::PermissionDenied, 2)
    );

    let tries = Cell::new(0);
    let read: io::Result<()> = again_if_refused(
        || {
            tries.set(tries.get() + 1);
            Err(io::Error::from(io::ErrorKind::NotFound))
        },
        Duration::ZERO,
    );
    assert_eq!(
        (read.unwrap_err().kind(), tries.get()),
        (io::ErrorKind::NotFound, 1)
    );
}

#[test]
fn a_settings_read_refused_once_still_loads_the_file() {
    use std::cell::Cell;
    let directory = folder();
    std::fs::write(directory.join("options.txt"), "kept").unwrap();
    let mut store = Store::default();
    store.open(Some(&directory));
    let tries = Cell::new(0);
    let read = store.read_with("options.txt", |path| {
        tries.set(tries.get() + 1);
        if tries.get() == 1 {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        std::fs::read_to_string(path)
    });
    assert_eq!(read.unwrap().as_deref(), Some("kept"));
    assert_eq!(tries.get(), 2);
    std::fs::remove_dir_all(directory).unwrap();
}

#[cfg(windows)]
#[test]
fn windows_profile_retries_after_a_reader_releases_its_handle() {
    use std::os::windows::fs::OpenOptionsExt;

    const NAME: &str = "options.txt";
    const SHARE_READ: u32 = 0x01;
    const ACCESS_DENIED: i32 = 5;
    const SHARING_VIOLATION: i32 = 32;

    let directory = folder();
    let path = directory.join(NAME);
    write(&directory, &path, "original", Some(16)).unwrap();
    // Windows can refuse renames when an open handle omits delete sharing.
    let reader = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(SHARE_READ)
        .open(&path)
        .unwrap();
    let first = write(&directory, &path, "replacement", Some(16)).unwrap_err();
    assert!(
        matches!(
            first.raw_os_error(),
            Some(ACCESS_DENIED | SHARING_VIOLATION)
        ),
        "{first}"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "original");
    assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);

    let mut store = Store {
        existing_file_limit: Some(16),
        ..Store::default()
    };
    store.open(Some(&directory));
    let now = Instant::now();
    store.save(NAME.to_owned(), "replacement".to_owned(), now);
    assert!(store.pending(NAME));
    assert_eq!(store.read(NAME).as_deref(), Some("replacement"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "original");
    assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);

    drop(reader);
    store.retry(now + RETRY / 2);
    assert!(store.pending(NAME));
    store.retry(now + RETRY);
    assert!(!store.pending(NAME));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "replacement");
    assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);
    std::fs::remove_dir_all(directory).unwrap();
}

#[cfg(unix)]
#[test]
fn a_bounded_read_refuses_a_link_the_bounded_write_would_refuse() {
    let directory = folder();
    std::fs::write(directory.join("target.txt"), "kept").unwrap();
    std::os::unix::fs::symlink(directory.join("target.txt"), directory.join("linked.txt")).unwrap();
    let mut store = Store {
        directory: Some(directory.clone()),
        ..Default::default()
    };
    store.protect_existing_size(64);
    let error = store.read_bounded("linked.txt", 64).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert_eq!(
        store.read_bounded("target.txt", 64).unwrap().as_deref(),
        Some("kept")
    );
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn each_character_on_each_world_has_a_file_of_its_own() {
    assert_eq!(name("windows", "windows.txt", None), "windows.txt");
    let profile = CharacterProfile {
        world: "P1999Green".into(),
        character: "Example".into(),
    };
    assert_eq!(
        name("options", "options.txt", Some(&profile)),
        "options-P1999Green-Example.txt"
    );
    let odd = CharacterProfile {
        world: "a/b".into(),
        character: "..".into(),
    };
    assert_eq!(
        name("options", "options.txt", Some(&odd)),
        "options-a_b-__.txt"
    );
}

// A terminated test can leave settings behind, even under a PID that
// subsequently belongs to another run. Only use a directory we created.
pub(crate) struct Scratch(pub(crate) std::path::PathBuf);

impl Scratch {
    pub(crate) fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};

        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "eq-settings-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("Cannot create {}: {error}", path.display()),
            }
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
