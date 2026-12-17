use super::*;
use crate::online::testing;
use bevy::app::AppExit;
use std::path::Path;

const INI: &str = "[Socials]\nPage1Button1Name=A Name\nPage1Button1Line1=/say first\nPage1Button1Line5=/stand\nPage10Button12Name=A Name\nPage10Button12Line3=/exit\n[HotButtons]\nPage1Button1=E0\nPage1Button2=E119\nPage1Button3=E1\nPage1Button4=E120\nPage1Button5=H0\n";

// A terminated test can leave settings behind, even under a PID that
// subsequently belongs to another run. Only use a directory we created.
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};

        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "eq-social-{}-{}",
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

fn profile() -> profile_files::CharacterProfile {
    profile_files::CharacterProfile {
        character: "Example".into(),
        world: "One".into(),
    }
}

// The first write is synchronous. A transient failure leaves a retry with
// this app, so a new app cannot yet be used to check the edit on disk.
fn check_saved(owner: &mut App, dir: &Path, now: Instant) {
    let profile = profile();
    let name = profile_files::exact_name("socials", &profile);
    if let Some(retry) = owner.world().resource::<State>().file.pending_retry(&name) {
        let previous = owner
            .world()
            .get_resource::<crate::real_clock::TestNow>()
            .map_or(now, |clock| clock.0);
        step_at(owner, previous.max(retry));
    }
    let state = owner.world().resource::<State>();
    assert_eq!(state.load_error, None);
    assert_eq!(state.file.profile.as_ref(), Some(&profile));
    assert!(
        !state.file.pending(&name),
        "Social edit is still pending: due={:?}, disk={:?}",
        state.file.pending_retry(&name),
        std::fs::read_to_string(dir.join("settings").join(&name))
    );
    let settings = dir.join("settings");
    assert_eq!(
        std::fs::read_to_string(settings.join(name)).unwrap(),
        state.catalog.text()
    );
    // A saved hotbar would take precedence over the imported E0 binding.
    assert!(
        !settings
            .join(profile_files::exact_name("hotbar", &profile))
            .exists()
    );
    assert!(
        !settings
            .join(profile_files::name("hotbar", "hotbar.txt", Some(&profile)))
            .exists()
    );
}

fn step_at(owner: &mut App, at: Instant) {
    owner.insert_resource(crate::real_clock::TestNow(at));
    owner.update();
}

// Exercise the real shipping registration, but only its final phase: no
// unrelated input/render systems or actual event loop are needed here.
fn orderly_exit(owner: &mut App) {
    crate::systems::schedule(owner);
    owner.init_schedule(Last);
    let pending = {
        let state = owner.world().resource::<State>();
        state.file.profile.as_ref().map(|profile| {
            let name = profile_files::exact_name("socials", profile);
            let due = state.file.pending_retry(&name);
            (name, due)
        })
    };
    owner.world_mut().run_schedule(Last);
    if let Some((name, due)) = pending {
        assert_eq!(
            owner.world().resource::<State>().file.pending_retry(&name),
            due,
            "a normal final phase without AppExit must keep the ordinary deadline"
        );
    }
    owner.world_mut().write_message(AppExit::Success);
    owner.world_mut().write_message(AppExit::Success);
    owner.world_mut().run_schedule(Last);
}

fn app(dir: &Path) -> App {
    let mut app = App::new();
    app.add_message::<AppExit>();
    let mut online = OnlineState::new(true);
    testing::news(
        &mut online,
        [eq_client_core::WorldEvent::WorldName {
            short_name: "One".into(),
        }],
    );
    testing::admit(&mut online, 1, testing::player(7));
    app.insert_resource(online)
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig {
            installed_client: eq_client_assets::ui::InstalledClient::Titanium,
            eq_directory: Some(dir.to_owned()),
            settings_directory: Some(dir.join("settings")),
            ..Default::default()
        }))
        .init_resource::<Profile>()
        .init_resource::<State>()
        .init_resource::<Bindings>()
        .init_resource::<hotbar::Files>()
        .add_systems(
            Update,
            (profile_files::follow, prepare, hotbar::prepare).chain(),
        );
    app.update();
    app
}

#[test]
fn native_socials_import_once_resolve_only_their_own_hotbuttons_and_survive_restart() {
    let scratch = Scratch::new();
    let dir = scratch.0.as_path();
    let ini = dir.join("Example_One.ini");
    std::fs::write(&ini, INI).unwrap();
    let mut first = app(dir);
    let now = Instant::now();
    let slots = first.world().resource::<Bindings>().0;
    assert_eq!(
        &slots[..5],
        &[
            Some(Action::Social(1)),
            Some(Action::Social(120)),
            None,
            None,
            Some(Action::Gem(0))
        ]
    );
    let mut state = first.world_mut().resource_mut::<State>();
    state.start(1, 1, now, None).unwrap();
    let commands: Vec<_> = state
        .run
        .as_ref()
        .unwrap()
        .lines
        .iter()
        .map(|line| line.command.as_deref())
        .collect();
    assert_eq!(commands, [Some("/say first"), Some("/stand")]);
    state.reset();
    assert!(state.start(120, 1, now, None).is_err());
    assert_eq!(state.catalog.entries[&120].lines, ["", "", "/exit", "", ""]);
    assert_eq!(std::fs::read_to_string(&ini).unwrap(), INI);
    std::fs::write(&ini, INI.replace("/say first", "/say external")).unwrap();
    let mut second = app(dir);
    let mut state = second.world_mut().resource_mut::<State>();
    assert_eq!(state.catalog.entries[&1].lines[0], "/say first");
    state.catalog.entries.remove(&1);
    state.save(now);
    check_saved(&mut second, dir, now);
    orderly_exit(&mut second);
    drop(first);
    drop(second);
    let third = app(dir);
    assert_eq!(third.world().resource::<Bindings>().0[0], None);
    assert_eq!(
        third.world().resource::<Bindings>().0[1],
        Some(Action::Social(120))
    );
}

#[test]
fn native_socials_leave_existing_and_unreadable_profiles_untouched() {
    let scratch = Scratch::new();
    let dir = scratch.0.as_path();
    let settings = dir.join("settings");
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(dir.join("Example_One.ini"), INI).unwrap();
    let profile = profile();
    let saved = settings.join(profile_files::exact_name("socials", &profile));
    for contents in [
        "# eq-client socials v1\nserial 1\n1\tOwn\t/sit\n",
        "invalid format\n",
        "# eq-client socials v1\nserial 0\n",
    ] {
        std::fs::write(&saved, contents).unwrap();
        let loaded = app(dir);
        let state = loaded.world().resource::<State>();
        assert_eq!(state.catalog.named("A Name"), None);
        assert_eq!(state.load_error.is_some(), contents.starts_with("invalid"));
        assert_eq!(
            state.catalog.named("Own"),
            contents.contains("Own").then_some(1)
        );
        assert_eq!(loaded.world().resource::<Bindings>().0[0], None);
        assert_eq!(std::fs::read_to_string(&saved).unwrap(), contents);
    }
}

#[test]
fn native_socials_concurrent_first_import_keeps_the_first_complete_file() {
    let scratch = Scratch::new();
    let mut store = Store::default();
    store.open(Some(&scratch.0));
    assert_eq!(store.seed("socials.txt", "first").unwrap(), None);
    assert_eq!(
        store.seed("socials.txt", "second").unwrap().as_deref(),
        Some("first")
    );
}

struct PendingEdit {
    name: String,
    original: String,
    latest: String,
    due: Instant,
}

fn pending_deletion(owner: &mut App, dir: &Path, now: Instant) -> PendingEdit {
    let name = profile_files::exact_name(
        "socials",
        owner
            .world()
            .resource::<State>()
            .file
            .profile
            .as_ref()
            .unwrap(),
    );
    let settings = dir.join("settings");
    let original = std::fs::read_to_string(settings.join(&name)).unwrap();
    // Keep the complete old directory; force a real create_dir_all failure.
    let kept = dir.join("kept-settings");
    std::fs::rename(&settings, &kept).unwrap();
    std::fs::write(&settings, "not a directory").unwrap();
    let (latest, due) = {
        let mut state = owner.world_mut().resource_mut::<State>();
        state.catalog.entries.remove(&1).unwrap();
        state.save(now);
        assert!(state.file.pending(&name));
        (
            state.catalog.text(),
            state.file.pending_retry(&name).unwrap(),
        )
    };
    std::fs::remove_file(&settings).unwrap();
    std::fs::rename(&kept, &settings).unwrap();
    assert_eq!(
        std::fs::read_to_string(settings.join(&name)).unwrap(),
        original
    );
    assert!(due > now);
    PendingEdit {
        name,
        original,
        latest,
        due,
    }
}

fn select_profile(owner: &mut App, character: &str, session: u64, now: Instant) {
    let mut player = testing::player(7);
    player.name = character.into();
    testing::admit(
        &mut owner.world_mut().resource_mut::<OnlineState>(),
        session,
        player,
    );
    step_at(owner, now);
    assert_eq!(
        owner
            .world()
            .resource::<State>()
            .file
            .profile
            .as_ref()
            .unwrap()
            .character,
        character
    );
}

fn assert_restarted_deletion(dir: &Path) {
    let restarted = app(dir);
    assert_eq!(restarted.world().resource::<Bindings>().0[0], None);
    assert_eq!(
        restarted.world().resource::<Bindings>().0[1],
        Some(Action::Social(120))
    );
    let state = restarted.world().resource::<State>();
    assert!(!state.catalog.entries.contains_key(&1));
    assert!(state.catalog.entries.contains_key(&120));
    assert_eq!(state.load_error, None);
}

#[test]
fn a_failed_social_deletion_is_persisted_by_the_owning_app_before_restart() {
    let scratch = Scratch::new();
    let dir = scratch.0.as_path();
    std::fs::write(dir.join("Example_One.ini"), INI).unwrap();
    let mut owner = app(dir);
    let now = Instant::now();
    let edit = pending_deletion(&mut owner, dir, now);
    step_at(&mut owner, now);
    assert!(owner.world().resource::<State>().file.pending(&edit.name));
    assert_eq!(
        std::fs::read_to_string(dir.join("settings").join(&edit.name)).unwrap(),
        edit.original
    );
    check_saved(&mut owner, dir, now);
    assert_eq!(
        std::fs::read_to_string(dir.join("settings").join(&edit.name)).unwrap(),
        edit.latest
    );
    orderly_exit(&mut owner);
    drop(owner);
    assert_restarted_deletion(dir);
}

#[test]
fn orderly_exit_saves_the_latest_socials_before_the_retry_deadline() {
    let scratch = Scratch::new();
    let dir = scratch.0.as_path();
    std::fs::write(dir.join("Example_One.ini"), INI).unwrap();
    let mut owner = app(dir);
    let now = Instant::now();
    let mut edit = pending_deletion(&mut owner, dir, now);
    {
        let mut state = owner.world_mut().resource_mut::<State>();
        state.catalog.entries.get_mut(&120).unwrap().lines[0] = "/say latest".into();
        state.save(now);
        edit.latest = state.catalog.text();
        assert_eq!(state.file.pending_retry(&edit.name), Some(edit.due));
    }
    step_at(&mut owner, now);
    assert_eq!(
        std::fs::read_to_string(dir.join("settings").join(&edit.name)).unwrap(),
        edit.original
    );
    orderly_exit(&mut owner);
    assert!(!owner.world().resource::<State>().file.pending(&edit.name));
    assert_eq!(
        std::fs::read_to_string(dir.join("settings").join(&edit.name)).unwrap(),
        edit.latest
    );
    drop(owner);
    assert_restarted_deletion(dir);
}

#[test]
fn orderly_exit_saves_dirty_socials_for_both_current_and_inactive_profiles() {
    let scratch = Scratch::new();
    let dir = scratch.0.as_path();
    for character in ["Example", "Other"] {
        std::fs::write(dir.join(format!("{character}_One.ini")), INI).unwrap();
    }
    let mut owner = app(dir);
    let now = Instant::now();
    let first = pending_deletion(&mut owner, dir, now);
    select_profile(&mut owner, "Other", 2, now);
    let second = pending_deletion(&mut owner, dir, now);
    for edit in [&first, &second] {
        assert_eq!(
            std::fs::read_to_string(dir.join("settings").join(&edit.name)).unwrap(),
            edit.original
        );
        assert!(owner.world().resource::<State>().file.pending(&edit.name));
        assert!(edit.due > now);
    }
    orderly_exit(&mut owner);
    for edit in [&first, &second] {
        assert!(!owner.world().resource::<State>().file.pending(&edit.name));
        assert_eq!(
            std::fs::read_to_string(dir.join("settings").join(&edit.name)).unwrap(),
            edit.latest
        );
    }
    drop(owner);
    assert_restarted_deletion(dir);
    let mut restarted = app(dir);
    select_profile(&mut restarted, "Other", 3, now);
    assert_eq!(restarted.world().resource::<Bindings>().0[0], None);
    assert_eq!(
        restarted.world().resource::<Bindings>().0[1],
        Some(Action::Social(120))
    );
}

#[test]
fn an_exit_refusal_keeps_pending_socials_and_the_previous_complete_file() {
    let scratch = Scratch::new();
    let dir = scratch.0.as_path();
    std::fs::write(dir.join("Example_One.ini"), INI).unwrap();
    let mut owner = app(dir);
    let now = Instant::now();
    let edit = pending_deletion(&mut owner, dir, now);
    // The real writer must keep its existing destination-size policy on exit.
    owner
        .world_mut()
        .resource_mut::<State>()
        .file
        .protect_existing_size(0);
    orderly_exit(&mut owner);
    assert_eq!(
        owner
            .world()
            .resource::<State>()
            .file
            .pending_retry(&edit.name),
        Some(edit.due)
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("settings").join(&edit.name)).unwrap(),
        edit.original
    );
    assert_eq!(
        owner
            .world()
            .resource::<State>()
            .file
            .read(&edit.name)
            .as_deref(),
        Some(edit.latest.as_str())
    );
    owner
        .world_mut()
        .resource_mut::<State>()
        .file
        .protect_existing_size(usize::MAX);
    // Both AppExit messages were coalesced: a later final phase must not
    // turn the refused final attempt into an unrequested second write.
    owner.world_mut().run_schedule(Last);
    assert!(owner.world().resource::<State>().file.pending(&edit.name));
    assert_eq!(
        std::fs::read_to_string(dir.join("settings").join(&edit.name)).unwrap(),
        edit.original
    );
}

#[test]
fn pending_socials_return_with_the_profile_without_bypassing_normal_backoff() {
    let scratch = Scratch::new();
    let dir = scratch.0.as_path();
    for character in ["Example", "Other"] {
        std::fs::write(dir.join(format!("{character}_One.ini")), INI).unwrap();
    }
    let mut owner = app(dir);
    let now = Instant::now();
    let edit = pending_deletion(&mut owner, dir, now);
    select_profile(&mut owner, "Other", 2, now);
    select_profile(&mut owner, "Example", 3, now);
    assert_eq!(
        owner.world().resource::<State>().catalog.text(),
        edit.latest
    );
    assert_eq!(
        owner
            .world()
            .resource::<State>()
            .file
            .pending_retry(&edit.name),
        Some(edit.due)
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("settings").join(&edit.name)).unwrap(),
        edit.original
    );
    step_at(&mut owner, edit.due);
    assert!(!owner.world().resource::<State>().file.pending(&edit.name));
    assert_eq!(
        std::fs::read_to_string(dir.join("settings").join(&edit.name)).unwrap(),
        edit.latest
    );
    drop(owner);
    assert_restarted_deletion(dir);
}

#[test]
fn the_window_exit_in_the_last_phase_also_saves_pending_socials() {
    let scratch = Scratch::new();
    let dir = scratch.0.as_path();
    std::fs::write(dir.join("Example_One.ini"), INI).unwrap();
    let mut owner = app(dir);
    let now = Instant::now();
    let edit = pending_deletion(&mut owner, dir, now);
    step_at(&mut owner, now);
    crate::systems::schedule(&mut owner);
    // This is the real default WindowPlugin exit producer. There is no
    // native window in this fixture, so it emits AppExit in Last itself.
    owner.add_systems(
        Last,
        bevy::window::exit_on_all_closed.in_set(bevy::window::ExitSystems),
    );
    owner.world_mut().run_schedule(Last);
    assert!(!owner.world().resource::<Messages<AppExit>>().is_empty());
    assert!(!owner.world().resource::<State>().file.pending(&edit.name));
    assert_eq!(
        std::fs::read_to_string(dir.join("settings").join(&edit.name)).unwrap(),
        edit.latest
    );
    drop(owner);
    assert_restarted_deletion(dir);
}

#[test]
fn first_social_import_keeps_the_winner_and_cleans_both_staging_files_on_long_paths() {
    let scratch = Scratch::new();
    let mut directory = scratch.0.clone();
    for _ in 0..6 {
        directory.push("a nested settings directory for a character profile");
    }
    let mut store = Store::default();
    store.open(Some(&directory));
    let name = "socials.txt";
    assert_eq!(store.seed(name, "first complete file").unwrap(), None);
    assert_eq!(
        store.seed(name, "competing import").unwrap().as_deref(),
        Some("first complete file")
    );
    assert_eq!(
        std::fs::read_to_string(directory.join(name)).unwrap(),
        "first complete file"
    );
    assert_eq!(std::fs::read_dir(directory).unwrap().count(), 1);
}
