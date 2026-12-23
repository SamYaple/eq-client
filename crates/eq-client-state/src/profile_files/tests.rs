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
    assert_eq!(store.text("first.txt").as_deref(), Some("first changes"));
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
fn concurrent_writers_publish_only_complete_files() {
    const SIZE: usize = 32_768;
    const NAME: &str = "options.txt";

    let directory = folder();
    let path = directory.join(NAME);
    write(&path, &"0".repeat(SIZE), None).unwrap();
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
    write(&path, "original", Some(16)).unwrap();
    // Windows can refuse renames when an open handle omits delete sharing.
    let reader = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(SHARE_READ)
        .open(&path)
        .unwrap();
    let first = write(&path, "replacement", Some(16)).unwrap_err();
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
    assert_eq!(store.text(NAME).as_deref(), Some("replacement"));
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

fn someone(character: &str) -> CharacterProfile {
    CharacterProfile {
        world: "World".into(),
        character: character.into(),
    }
}

/// Bytes that are no text, which a read refuses on every system.
const UNREADABLE: &[u8] = b"sound = \xff\n";

const KIND: FileKind = FileKind::new("options")
    .sanitized()
    .shared("options.txt")
    .versioned("# options v2");

/// One frame of an owner whose text is `text`.
fn frame(
    store: &mut Store,
    scratch: &Scratch,
    profile: Option<&CharacterProfile>,
    now: Instant,
    text: &str,
) -> Option<Found> {
    let text = Some(text.to_owned());
    store.follow(&KIND, (Some(&scratch.0), profile), now, true, || text)
}

#[test]
fn an_unreadable_file_is_never_saved_over_and_loads_once_it_can_be_read() {
    let scratch = Scratch::new();
    let (me, other) = (someone("Me"), someone("Other"));
    let file = scratch.0.join("options-World-Me.txt");
    std::fs::write(&file, UNREADABLE).unwrap();
    std::fs::write(scratch.0.join("options.txt"), "shared").unwrap();
    let mut store = Store::default();
    let now = Instant::now();
    let at = |store: &mut Store, profile, seconds, text| {
        let now = now + Duration::from_secs(seconds);
        frame(store, &scratch, Some(profile), now, text)
    };
    // It is not taken for a missing file, which the shared one would seed.
    assert_eq!(at(&mut store, &me, 0, ""), Some(Found::Unreadable));
    assert!(
        store
            .take_notice()
            .unwrap()
            .contains("options-World-Me.txt")
    );
    // Neither an edit nor leaving the character nor the exit replaces it.
    assert_eq!(at(&mut store, &me, 0, "defaults"), None);
    let shared = Some(Found::Shared("shared".into()));
    assert_eq!(at(&mut store, &other, 0, "more defaults"), shared);
    assert_eq!(at(&mut store, &me, 0, "other's"), Some(Found::Unreadable));
    store.attempt_pending_on_exit();
    assert_eq!(std::fs::read(&file).unwrap(), UNREADABLE);
    // Another character's own file still saves.
    assert_eq!(store.text("options-World-Other.txt").unwrap(), "other's");
    // It is looked for again after a second, then two more.
    assert_eq!(at(&mut store, &me, 1, "defaults"), None);
    std::fs::write(&file, "mine").unwrap();
    assert_eq!(at(&mut store, &me, 2, "defaults"), None);
    let mine = Some(Found::Own("mine".into()));
    assert_eq!(at(&mut store, &me, 3, "defaults"), mine);
    assert_eq!(
        store.take_notice().as_deref(),
        Some("Loaded options-World-Me.txt. Changes can be saved again.")
    );
    assert_eq!(at(&mut store, &me, 3, "edited"), None);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "edited");
    assert!(store.take_notice().is_none(), "said once");
}

#[test]
fn an_unreadable_seed_saves_no_defaults_in_its_place() {
    let scratch = Scratch::new();
    std::fs::write(scratch.0.join("options.txt"), UNREADABLE).unwrap();
    let mut store = Store::default();
    let (me, now) = (someone("Me"), Instant::now());
    let found = frame(&mut store, &scratch, Some(&me), now, "");
    assert_eq!(found, Some(Found::Unreadable));
    frame(&mut store, &scratch, Some(&me), now, "defaults");
    assert!(!scratch.0.join("options-World-Me.txt").exists());
}

#[test]
fn a_shared_seed_reports_its_own_name_on_recovery_but_not_on_removal() {
    for removed in [false, true] {
        let scratch = Scratch::new();
        let path = scratch.0.join("options.txt");
        std::fs::write(&path, UNREADABLE).unwrap();
        let mut store = Store::default();
        let (me, now) = (someone("Me"), Instant::now());
        let load = |store: &mut Store, when| frame(store, &scratch, Some(&me), when, "");
        assert_eq!(load(&mut store, now), Some(Found::Unreadable));
        assert!(store.take_notice().unwrap().contains("options.txt"));
        if removed {
            std::fs::remove_file(path).unwrap();
            assert_eq!(load(&mut store, now + RETRY), Some(Found::Missing));
        } else {
            std::fs::write(path, "shared").unwrap();
            assert_eq!(
                load(&mut store, now + RETRY),
                Some(Found::Shared("shared".into()))
            );
            assert_eq!(
                store.take_notice().as_deref(),
                Some("Loaded options.txt. Changes can be saved again.")
            );
        }
        assert!(store.take_notice().is_none());
    }
}

#[test]
fn the_startup_warning_for_a_shared_file_also_serves_the_first_character() {
    let scratch = Scratch::new();
    let path = scratch.0.join("options.txt");
    std::fs::write(&path, UNREADABLE).unwrap();
    let (mut store, now) = (Store::default(), Instant::now());
    let (me, other) = (someone("Me"), someone("Other"));
    for (profile, told) in [
        (None, true),
        (Some(&me), false),
        (None, false),
        (Some(&other), true),
        (None, false),
        (Some(&me), false),
    ] {
        let found = frame(&mut store, &scratch, profile, now, "defaults");
        assert_eq!(found, Some(Found::Unreadable));
        assert!(store.protected(&KIND.file(profile).unwrap()));
        let notice = store.take_notice();
        assert_eq!(notice.is_some(), told, "{profile:?}");
        if let Some(line) = notice {
            assert!(line.contains("Could not read options.txt"));
        }
        assert!(store.take_notice().is_none());
    }
    assert_eq!(std::fs::read(&path).unwrap(), UNREADABLE);
    assert!(!scratch.0.join("options-World-Me.txt").exists());
    assert!(!scratch.0.join("options-World-Other.txt").exists());

    std::fs::write(path, "restored").unwrap();
    assert_eq!(
        frame(&mut store, &scratch, Some(&me), now + RETRY, "defaults"),
        Some(Found::Shared("restored".into()))
    );
    assert_eq!(
        store.take_notice().as_deref(),
        Some("Loaded options.txt. Changes can be saved again.")
    );
    assert!(store.take_notice().is_none());
}

#[test]
fn the_startup_warning_does_not_cover_a_different_file_or_a_later_character() {
    let scratch = Scratch::new();
    std::fs::write(scratch.0.join("options.txt"), UNREADABLE).unwrap();
    std::fs::write(scratch.0.join("options-World-Me.txt"), UNREADABLE).unwrap();
    let (mut store, now) = (Store::default(), Instant::now());
    let (me, other) = (someone("Me"), someone("Other"));
    for (profile, source) in [
        (None, "options.txt"),
        (Some(&me), "options-World-Me.txt"),
        (Some(&other), "options.txt"),
    ] {
        let found = frame(&mut store, &scratch, profile, now, "");
        assert_eq!(found, Some(Found::Unreadable));
        assert!(store.take_notice().unwrap().contains(source));
        assert!(store.take_notice().is_none());
    }
}

#[test]
fn each_character_hears_of_a_shared_seed_that_keeps_theirs_from_saving() {
    let scratch = Scratch::new();
    std::fs::write(scratch.0.join("options.txt"), UNREADABLE).unwrap();
    let (mut store, now) = (Store::default(), Instant::now());
    for (who, told) in [("Me", true), ("Other", true), ("Me", false)] {
        let found = frame(&mut store, &scratch, Some(&someone(who)), now, "");
        assert_eq!(found, Some(Found::Unreadable));
        assert_eq!(store.take_notice().is_some(), told, "{who}");
        assert!(store.take_notice().is_none());
    }
}

#[test]
fn a_successful_read_that_the_owner_rejects_is_not_a_recovery() {
    let scratch = Scratch::new();
    let mut store = Store::default();
    store.open(Some(&scratch.0));
    let path = scratch.0.join("sets.txt");
    std::fs::write(&path, UNREADABLE).unwrap();
    assert!(store.load("sets.txt").is_err());
    assert!(store.take_notice().is_some());

    std::fs::write(&path, "{broken").unwrap();
    assert!(store.load("sets.txt").is_ok());
    store.protect("sets.txt", "not a list of sets");
    assert!(store.take_notice().is_none());
    assert!(store.protected("sets.txt"));

    std::fs::write(path, "{}").unwrap();
    assert_eq!(store.load("sets.txt").unwrap().as_deref(), Some("{}"));
    assert_eq!(
        store.take_notice().as_deref(),
        Some("Loaded sets.txt. Changes can be saved again.")
    );
    assert!(!store.protected("sets.txt"));
    assert!(store.take_notice().is_none());
}

#[test]
fn two_files_recovered_together_each_report_once() {
    let scratch = Scratch::new();
    let mut store = Store::default();
    store.open(Some(&scratch.0));
    let files = ["first.txt", "second.txt"];
    for file in files {
        std::fs::write(scratch.0.join(file), UNREADABLE).unwrap();
        assert!(store.load_bounded(file, 100).is_err());
        assert!(store.take_notice().unwrap().contains(file));
    }
    for file in files {
        std::fs::write(scratch.0.join(file), "ok").unwrap();
        assert!(store.load_bounded(file, 100).is_ok());
    }
    let notices: Vec<_> = std::iter::from_fn(|| store.take_notice()).collect();
    assert_eq!(notices.len(), 2);
    for file in files {
        assert!(notices.iter().any(|notice| notice.contains(file)));
    }
}

#[test]
fn a_file_that_stays_unreadable_is_reported_once() {
    for unreadable in ["options-World-Me.txt", "options.txt"] {
        let scratch = Scratch::new();
        let path = scratch.0.join(unreadable);
        std::fs::write(&path, UNREADABLE).unwrap();
        let mut store = Store::default();
        let (me, start) = (someone("Me"), Instant::now());
        let mut minutes = |from: u64, to: u64| {
            let mut notices = 0;
            for second in from * 60..to * 60 {
                let now = start + Duration::from_secs(second);
                frame(&mut store, &scratch, Some(&me), now, "defaults");
                notices += usize::from(store.take_notice().is_some());
            }
            notices
        };
        assert_eq!(minutes(0, 10), 1, "{unreadable}");
        // Failing again after it could be read is news.
        std::fs::write(&path, "readable").unwrap();
        assert_eq!(minutes(10, 12), 1, "one recovery for {unreadable}");
        // Coming back to the character reads the files again.
        frame(&mut store, &scratch, None, start, "defaults");
        store.take_notice();
        std::fs::remove_file(scratch.0.join("options-World-Me.txt")).unwrap();
        std::fs::write(&path, UNREADABLE).unwrap();
        frame(&mut store, &scratch, Some(&me), start, "defaults");
        assert!(store.take_notice().is_some(), "{unreadable}");
    }
}

#[cfg(windows)]
#[test]
fn a_file_another_program_holds_is_left_alone_and_loads_once_let_go() {
    use std::os::windows::fs::OpenOptionsExt;

    let scratch = Scratch::new();
    let file = scratch.0.join("options-World-Me.txt");
    std::fs::write(&file, "mine").unwrap();
    let holder = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&file)
        .unwrap();
    let mut store = Store::default();
    let (me, now) = (someone("Me"), Instant::now());
    let found = frame(&mut store, &scratch, Some(&me), now, "");
    assert_eq!(found, Some(Found::Unreadable));
    frame(&mut store, &scratch, Some(&me), now, "defaults");
    assert!(store.pending.is_empty());
    drop(holder);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine");
    let found = frame(&mut store, &scratch, Some(&me), now + RETRY, "defaults");
    assert_eq!(found, Some(Found::Own("mine".into())));
}

#[test]
fn opening_removes_the_staging_files_a_crash_left() {
    let scratch = Scratch::new();
    let crashed = scratch.0.join("options-W-C.4242.7.tmp");
    std::fs::write(&crashed, "x").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&crashed)
        .unwrap()
        .set_modified(std::time::SystemTime::UNIX_EPOCH)
        .unwrap();
    Store::default().open(Some(&scratch.0));
    assert!(!crashed.exists());
}

#[test]
fn a_newer_clients_file_is_left_alone_and_older_ones_still_read() {
    let scratch = Scratch::new();
    let me = someone("Me");
    let file = scratch.0.join("options-World-Me.txt");
    for (text, readable) in [
        ("# options v1\na", true),
        ("# options v2\na", true),
        ("no header\na", true),
        ("", true),
        ("# options v3\na", false),
        ("# options v10\na", false),
        ("# options vNext\na", false),
    ] {
        std::fs::write(&file, text).unwrap();
        let mut store = Store::default();
        let now = Instant::now();
        let found = frame(&mut store, &scratch, Some(&me), now, "").unwrap();
        assert_eq!(found != Found::Unreadable, readable, "{text}");
        frame(&mut store, &scratch, Some(&me), now, "edited");
        let kept = std::fs::read_to_string(&file).unwrap();
        assert_eq!(kept == "edited", readable, "{text}");
    }
}

#[test]
fn lines_an_owner_does_not_understand_stay_in_its_file() {
    let scratch = Scratch::new();
    let me = someone("Me");
    let mut store = Store::default();
    let now = Instant::now();
    frame(&mut store, &scratch, Some(&me), now, "");
    store.loaded_text("# options v2\nsound = true\n".into());
    store.keep_lines(vec!["future = 1".into(), "later = 2".into()]);
    frame(
        &mut store,
        &scratch,
        Some(&me),
        now,
        "# options v2\nsound = false\n",
    );
    assert_eq!(
        store.text("options-World-Me.txt").unwrap(),
        "# options v2\nfuture = 1\nlater = 2\nsound = false\n"
    );
    // They are that file's, not the next character's.
    let other = someone("Other");
    frame(
        &mut store,
        &scratch,
        Some(&other),
        now,
        "# options v2\nsound = false\n",
    );
    frame(
        &mut store,
        &scratch,
        Some(&other),
        now,
        "# options v2\nsound = true\n",
    );
    assert_eq!(
        store.text("options-World-Other.txt").unwrap(),
        "# options v2\nsound = true\n"
    );
}

#[test]
fn an_owner_that_cannot_make_sense_of_its_file_protects_it() {
    let scratch = Scratch::new();
    std::fs::write(scratch.0.join("sets.txt"), "{broken").unwrap();
    let mut store = Store::default();
    store.open(Some(&scratch.0));
    assert_eq!(store.load("sets.txt").unwrap().as_deref(), Some("{broken"));
    store.protect("sets.txt", "not a list of sets");
    store.save("sets.txt".into(), "{}".into(), Instant::now());
    assert_eq!(store.text("sets.txt").as_deref(), Some("{broken"));
}

/// A store that saves as the running client's do.
fn background(directory: &Path) -> Store {
    let mut store = Store::default();
    store.open(Some(&directory.to_path_buf()));
    store.background = true;
    store
}

/// Lets the writes under way finish.
fn finish(store: &mut Store, now: Instant) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !store.writing.is_empty() {
        assert!(Instant::now() < deadline, "the write never finished");
        std::thread::yield_now();
        store.retry(now);
    }
}

#[test]
fn a_control_being_dragged_is_saved_as_it_goes_and_not_every_frame() {
    let scratch = Scratch::new();
    let mut store = background(&scratch.0);
    let file = scratch.0.join("options.txt");
    let start = Instant::now();
    let mut writes = Vec::new();
    // Two seconds of a value that changes in each of sixty frames a second.
    for frame in 0..=120_u32 {
        let now = start + Duration::from_secs(1) / 60 * frame;
        store.retry(now);
        store.save("options.txt".into(), format!("scale = {frame}"), now);
        assert_eq!(store.text("options.txt"), Some(format!("scale = {frame}")));
        assert!(!store.pending("options.txt"), "nothing failed");
        // A write is told by what it left in the file. One that was quick
        // enough to be done within this frame is under way no longer.
        finish(&mut store, now);
        if let Ok(saved) = std::fs::read_to_string(&file)
            && writes.last() != Some(&saved)
        {
            writes.push(saved);
        }
    }
    assert!((3..=4).contains(&writes.len()), "{writes:?}");
    let end = start + Duration::from_secs(3);
    store.retry(end);
    finish(&mut store, end);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "scale = 120");
    assert!(store.pending.is_empty());
}

#[test]
fn exit_saves_a_change_that_is_waiting_or_on_its_way() {
    let scratch = Scratch::new();
    let mut store = background(&scratch.0);
    let now = Instant::now();
    store.save("a.txt".into(), "on its way".into(), now);
    store.retry(now + SAVE_DELAY);
    assert_eq!(store.text("a.txt").as_deref(), Some("on its way"));
    store.save("a.txt".into(), "newer".into(), now + SAVE_DELAY);
    store.save("b.txt".into(), "waiting".into(), now + SAVE_DELAY);
    store.attempt_pending_on_exit();
    let read = |name| std::fs::read_to_string(scratch.0.join(name)).unwrap();
    assert_eq!(
        (read("a.txt"), read("b.txt")),
        ("newer".into(), "waiting".into())
    );
    assert!(store.pending.is_empty() && store.writing.is_empty());
    // No frame follows to write a later one in.
    store.save("b.txt".into(), "last".into(), now);
    assert_eq!(read("b.txt"), "last");
}

#[test]
fn exit_makes_a_write_whose_task_has_not_started() {
    let scratch = Scratch::new();
    let mut store = background(&scratch.0);
    let writing = Writing {
        text: "queued".into(),
        delay: None,
        taken: Arc::default(),
        task: IoTaskPool::get_or_init(TaskPool::new).spawn(std::future::pending()),
    };
    store.writing.insert("a.txt".into(), writing);
    store.attempt_pending_on_exit();
    let saved = std::fs::read_to_string(scratch.0.join("a.txt")).unwrap();
    assert_eq!(saved, "queued");
}

#[test]
fn a_write_that_fails_off_the_frame_thread_is_tried_again() {
    let scratch = Scratch::new();
    let directory = scratch.0.join("settings");
    std::fs::write(&directory, "blocks directory creation").unwrap();
    let mut store = background(&directory);
    let now = Instant::now();
    store.save("a.txt".into(), "first".into(), now);
    let due = now + SAVE_DELAY;
    store.retry(due);
    store.save("a.txt".into(), "second".into(), due);
    finish(&mut store, due);
    assert!(store.pending("a.txt"));
    assert_eq!(store.text("a.txt").as_deref(), Some("second"));
    assert_eq!(store.pending_retry("a.txt"), Some(due + RETRY));
    std::fs::remove_file(&directory).unwrap();
    store.retry(due + RETRY);
    finish(&mut store, due + RETRY);
    assert!(!store.pending("a.txt"));
    assert_eq!(
        std::fs::read_to_string(directory.join("a.txt")).unwrap(),
        "second"
    );
}

#[test]
fn returning_to_the_character_list_does_not_repeat_a_shared_file_warning() {
    let scratch = Scratch::new();
    let shared = scratch.0.join("options.txt");
    std::fs::write(&shared, UNREADABLE).unwrap();
    let (mut store, now) = (Store::default(), Instant::now());
    let (me, other) = (someone("Me"), someone("Other"));
    // A direct login can be the first read, before the list ever owns the shared file.
    for (profile, told) in [
        (Some(&me), true),
        (None, false),
        (Some(&other), true),
        (None, false),
        (Some(&me), false),
    ] {
        assert_eq!(
            frame(&mut store, &scratch, profile, now, "defaults"),
            Some(Found::Unreadable)
        );
        assert!(store.protected(&KIND.file(profile).unwrap()));
        assert_eq!(store.take_notice().is_some(), told, "{profile:?}");
        assert!(store.take_notice().is_none());
    }
    assert_eq!(std::fs::read(shared).unwrap(), UNREADABLE);
}
