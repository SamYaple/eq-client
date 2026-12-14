use super::*;
use std::cell::Cell;

thread_local! {
    pub(super) static DRIVE_PROBES: Cell<usize> = const { Cell::new(0) };
}

/// A scratch folder with two folders and two files, removed after.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let root = std::env::temp_dir().join(format!("eq-files-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("music").join("deep")).unwrap();
        std::fs::create_dir_all(root.join("Alpha")).unwrap();
        std::fs::write(root.join("b.mp3"), b"").unwrap();
        std::fs::write(root.join("A.wav"), b"").unwrap();
        Self(root)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn window_at(folder: &Path, mode: Mode) -> FileWindow {
    let mut files = FileWindow::default();
    files.go(Some(folder.to_path_buf()));
    files.open(mode);
    files
}

fn shown(files: &FileWindow) -> Vec<String> {
    files.items.iter().map(Item::shown).collect()
}

fn row(files: &FileWindow, shown_as: &str) -> usize {
    files
        .items
        .iter()
        .position(|item| item.shown() == shown_as)
        .unwrap()
}

#[test]
fn folders_come_first_in_brackets_then_every_file_by_name() {
    let scratch = Scratch::new("list");
    let files = window_at(&scratch.0, Mode::Add);
    assert_eq!(shown(&files), ["[Alpha]", "[music]", "A.wav", "b.mp3"]);
    assert!(files.focus && files.entry.is_empty());
}

#[test]
fn a_double_click_goes_into_a_folder_and_up_comes_back() {
    let scratch = Scratch::new("walk");
    let mut files = window_at(&scratch.0, Mode::Add);
    let now = Instant::now();
    let music = row(&files, "[music]");
    files.click(music, false, now, MULTIPLE_WORDS);
    assert_eq!(files.folder.as_deref(), Some(scratch.0.as_path()));
    files.click(
        music,
        false,
        now + Duration::from_millis(200),
        MULTIPLE_WORDS,
    );
    assert_eq!(files.folder, Some(scratch.0.join("music")));
    assert_eq!(shown(&files), ["[deep]"]);
    assert_eq!(files.current(), "music");
    let chain = files.chain();
    assert_eq!(chain.first().map(String::as_str), Some(TOP));
    assert_eq!(chain.last().map(String::as_str), Some("music"));
    files.up();
    assert_eq!(files.folder.as_deref(), Some(scratch.0.as_path()));
    // The history box jumps to any folder above; its first is the top.
    files.jump(0);
    assert_eq!(files.folder, None);
    assert_eq!(files.current(), TOP);
}

#[test]
fn clicks_too_far_apart_are_two_clicks() {
    let scratch = Scratch::new("slow");
    let mut files = window_at(&scratch.0, Mode::Add);
    let now = Instant::now();
    let music = row(&files, "[music]");
    files.click(music, false, now, MULTIPLE_WORDS);
    files.click(
        music,
        false,
        now + Duration::from_millis(900),
        MULTIPLE_WORDS,
    );
    assert_eq!(files.folder.as_deref(), Some(scratch.0.as_path()));
}

#[test]
fn a_file_s_name_goes_to_the_box_and_ok_answers_with_its_whole_path() {
    let scratch = Scratch::new("one");
    let mut files = window_at(&scratch.0, Mode::Save);
    files.click(row(&files, "b.mp3"), false, Instant::now(), MULTIPLE_WORDS);
    assert_eq!(files.entry, "b.mp3");
    files.accept(MULTIPLE_WORDS);
    assert_eq!(
        files.take_answer(),
        Some(Answer::Accepted(Mode::Save, vec![scratch.0.join("b.mp3")]))
    );
    assert!(!files.serving());
    assert_eq!(files.take_answer(), None);
}

#[test]
fn a_typed_name_is_in_the_folder_and_a_typed_folder_is_gone_into() {
    let scratch = Scratch::new("typed");
    let mut files = window_at(&scratch.0, Mode::Save);
    files.entry = "music".into();
    files.accept(MULTIPLE_WORDS);
    assert_eq!(files.folder, Some(scratch.0.join("music")));
    assert!(files.serving() && files.entry.is_empty());
    files.entry = "  my list.txt ".into();
    files.accept(MULTIPLE_WORDS);
    assert_eq!(
        files.take_answer(),
        Some(Answer::Accepted(
            Mode::Save,
            vec![scratch.0.join("music").join("my list.txt")]
        ))
    );
    // An empty box answers nothing.
    let mut files = window_at(&scratch.0, Mode::Save);
    files.accept(MULTIPLE_WORDS);
    assert!(files.serving() && files.take_answer().is_none());
}

#[test]
fn ctrl_chooses_several_files_only_when_adding() {
    let scratch = Scratch::new("many");
    let now = Instant::now();
    let mut files = window_at(&scratch.0, Mode::Add);
    let (a, b) = (row(&files, "A.wav"), row(&files, "b.mp3"));
    files.click(a, false, now, MULTIPLE_WORDS);
    files.click(b, true, now + Duration::from_secs(1), MULTIPLE_WORDS);
    assert_eq!(files.entry, MULTIPLE_WORDS);
    files.accept(MULTIPLE_WORDS);
    assert_eq!(
        files.take_answer(),
        Some(Answer::Accepted(
            Mode::Add,
            vec![scratch.0.join("A.wav"), scratch.0.join("b.mp3")]
        ))
    );
    let mut files = window_at(&scratch.0, Mode::Save);
    files.click(a, false, now, MULTIPLE_WORDS);
    files.click(b, true, now + Duration::from_secs(1), MULTIPLE_WORDS);
    assert_eq!(files.chosen, [b]);
    assert_eq!(files.entry, "b.mp3");
}

#[test]
fn cancel_answers_once_and_closes() {
    let mut files = FileWindow::default();
    files.open(Mode::Add);
    files.cancel();
    assert_eq!(files.take_answer(), Some(Answer::Cancelled(Mode::Add)));
    assert!(!files.serving());
    files.cancel();
    assert_eq!(files.take_answer(), None);
}

#[test]
fn the_top_probes_drives_once_per_open() {
    let mut app = App::new();
    app.init_resource::<Typing>()
        .init_resource::<Shown>()
        .init_resource::<Stack>()
        .init_resource::<ButtonInput<Key>>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .add_message::<KeyboardInput>();
    install(&mut app);
    // Count frame-time probes on this test's thread, independently of other tests.
    app.edit_schedule(Update, |schedule| {
        schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
    });
    app.world_mut().spawn(FileRows::default());
    DRIVE_PROBES.set(0);
    app.update();
    assert_eq!(DRIVE_PROBES.get(), 0);

    for (mode, expected) in [(Mode::Add, 1), (Mode::Save, 2)] {
        app.world_mut().resource_mut::<FileWindow>().open(mode);
        assert_eq!(DRIVE_PROBES.get(), expected);
        for _ in 0..3 {
            app.update();
            assert!(app.world().resource::<Shown>().is_open(WINDOW));
            assert_eq!(DRIVE_PROBES.get(), expected);
        }
        // Reselect My Computer to refresh and redraw the cached rows.
        app.world_mut().resource_mut::<FileWindow>().jump(0);
        app.update();
        assert_eq!(DRIVE_PROBES.get(), expected);
        app.world_mut().resource_mut::<Shown>().close(WINDOW);
        app.update();
        assert!(!app.world().resource::<FileWindow>().serving());
        assert_eq!(DRIVE_PROBES.get(), expected);
    }
}

#[test]
fn the_top_lists_the_drives_and_takes_no_bare_name() {
    let mut files = FileWindow::default();
    files.open(Mode::Save);
    assert_ne!(files.items, Vec::new());
    assert!(
        files
            .items
            .iter()
            .all(|item| item.folder && item.path.is_dir())
    );
    // A bare name at the top is no path: nothing is answered.
    files.entry = "list".into();
    files.accept(MULTIPLE_WORDS);
    assert!(files.serving() && files.take_answer().is_none());
}

#[test]
fn escape_typed_in_the_box_closes_the_window_in_one_press() {
    use bevy::input::{ButtonState, keyboard::KeyboardInput};
    let mut app = App::new();
    app.init_resource::<FileWindow>()
        .init_resource::<Typing>()
        .init_resource::<ButtonInput<Key>>()
        .add_message::<KeyboardInput>()
        .add_systems(Update, keyboard);
    app.world_mut()
        .resource_mut::<FileWindow>()
        .open(Mode::Save);
    assert!(app.world().resource::<FileWindow>().focus);
    app.world_mut().write_message(KeyboardInput {
        key_code: KeyCode::Escape,
        logical_key: Key::Escape,
        text: None,
        repeat: false,
        state: ButtonState::Pressed,
        window: Entity::PLACEHOLDER,
    });
    app.update();
    let mut files = app.world_mut().resource_mut::<FileWindow>();
    assert!(!files.serving());
    assert_eq!(files.take_answer(), Some(Answer::Cancelled(Mode::Save)));
    assert!(app.world().resource::<Typing>().escape_taken());
}
