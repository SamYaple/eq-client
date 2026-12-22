use super::*;
use bevy::ecs::system::RunSystemOnce;

struct Directory(std::path::PathBuf);
impl Directory {
    fn new() -> Self {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "eq-client-viewport-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).unwrap();
        Self(directory)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn profile_resolution_reset_and_reentry_use_only_our_own_files() {
    let directory = Directory::new();
    let original = directory.0.join("eqclient.ini");
    std::fs::write(&original, "original sentinel").unwrap();
    let native_ui = directory.0.join("UI_Example_World.ini");
    std::fs::write(&native_ui, "UI sentinel").unwrap();
    std::fs::write(
        directory.0.join("viewport.txt"),
        "800x600 = 10 20 400 300\n",
    )
    .unwrap();
    let now = Instant::now();
    let size = UVec2::new(800, 600);
    let me = CharacterProfile {
        character: "Example".into(),
        world: "World".into(),
    };
    let other = CharacterProfile {
        character: "Other".into(),
        world: "World".into(),
    };
    let mut state = State::default();
    state.follow(Some(&directory.0), Some(&me), now);
    assert_eq!(
        state.command("", size, now).as_deref(),
        Some("x=10 y=20 w=400 h=300")
    );
    assert!(!directory.0.join(FILES.file(Some(&me)).unwrap()).exists());
    state.command("700 500 500 400", size, now);
    state.command("5 6 600 400", UVec2::new(1280, 720), now);
    state.follow(Some(&directory.0), Some(&other), now);
    assert_eq!(
        state.command("", size, now).as_deref(),
        Some("x=10 y=20 w=400 h=300")
    );
    state.command("reset", size, now);
    state.follow(Some(&directory.0), Some(&me), now);
    assert_eq!(
        state.command("", size, now).as_deref(),
        Some("x=300 y=200 w=500 h=400")
    );
    state.command("reset", size, now);
    let mut restored = State::default();
    restored.follow(Some(&directory.0), Some(&me), now);
    assert_eq!(
        restored.command("", size, now).as_deref(),
        Some("x=0 y=0 w=800 h=600")
    );
    assert_eq!(
        restored.command("", UVec2::new(1280, 720), now).as_deref(),
        Some("x=5 y=6 w=600 h=400")
    );
    assert_eq!(
        std::fs::read_to_string(original).unwrap(),
        "original sentinel"
    );
    assert_eq!(std::fs::read_to_string(native_ui).unwrap(), "UI sentinel");
}

#[test]
fn typed_commands_load_before_drain_and_query_invalid_and_minimize_do_not_save() {
    let directory = Directory::new();
    let path = directory.0.join("viewport.txt");
    let initial = "1920x1080 = 100 200 800 600\n";
    std::fs::write(&path, initial).unwrap();
    let mut app = crate::testing::app();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .settings_directory = Some(directory.0.clone());
    app.world_mut()
        .query_filtered::<&mut Window, With<bevy::window::PrimaryWindow>>()
        .single_mut(app.world_mut())
        .unwrap()
        .resolution
        .set_physical_resolution(1920, 1080);
    app.add_systems(Update, (persist, crate::view_words::answer).chain());
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    app.insert_resource(crate::outbox::Outbox::new(Some(tx)));
    for line in ["/viewport", "/viewport invalid"] {
        app.world_mut()
            .run_system_once(
                move |mut chat: ResMut<crate::chat::ChatState>,
                      mut online: ResMut<crate::online::OnlineState>,
                      outbox: ResMut<crate::outbox::Outbox>| {
                    crate::chat::submit_typed_line(
                        line,
                        &mut chat,
                        &mut online,
                        &outbox,
                        &eq_client_core::qol::Settings::default(),
                    )
                    .unwrap();
                },
            )
            .unwrap();
    }
    app.update();
    assert_eq!(
        app.world().resource::<State>().at(UVec2::new(1920, 1080)).x,
        100
    );
    assert_eq!(
        app.world()
            .resource::<crate::chat::ChatState>()
            .report_lines
            .len(),
        2
    );
    assert!(rx.try_recv().is_err());
    let chat = app.world().resource::<crate::chat::ChatState>();
    let history = chat.history.lines(eq_client_core::chat::ChatTab::All);
    assert_eq!(history.len(), 2);
    for (_, line) in history {
        assert_eq!(line.message.text, "x=100 y=200 w=800 h=600");
        assert_eq!(line.message_type, Some(0x111));
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), initial);
    let mut state = app.world_mut().resource_mut::<State>();
    state.command("1 2 3 4", UVec2::ZERO, Instant::now());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), initial);
    assert_eq!(state.at(UVec2::new(1920, 1080)).x, 100);
}

#[test]
fn ended_session_withdraws_deferred_viewport_edits() {
    let mut chat = crate::chat::ChatState::default();
    assert!(crate::view_words::run("/viewport 1 2 3 4", &mut chat));
    chat.forget_admission();
    assert_eq!(chat.viewport_asked, Vec::<String>::new());
}
