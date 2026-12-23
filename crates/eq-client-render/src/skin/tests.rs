use super::*;
use crate::controls_base::Interaction;
use std::path::Path;

fn app(install: &Path, ui_skin: Option<&str>) -> App {
    app_saving(install, ui_skin, None)
}

fn app_saving(install: &Path, ui_skin: Option<&str>, saves: Option<&Path>) -> App {
    let mut app = App::new();
    app.init_resource::<UiSkin>()
        .init_resource::<Loaded>()
        .init_resource::<super::super::chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .init_resource::<super::super::profile_files::Profile>()
        .insert_resource(super::super::online::OnlineState::new(true))
        .insert_resource(super::super::ViewerSettings(super::super::ViewerConfig {
            eq_directory: Some(install.to_path_buf()),
            ui_skin: ui_skin.map(Into::into),
            settings_directory: saves.map(Path::to_path_buf),
            ..Default::default()
        }))
        .add_systems(
            Update,
            (super::super::profile_files::follow, load, follow).chain(),
        );
    app
}

fn enter(app: &mut App, name: &str) {
    crate::online::testing::admit(
        &mut app
            .world_mut()
            .resource_mut::<super::super::online::OnlineState>(),
        1,
        eq_client_core::PlayerState {
            name: name.into(),
            titanium_environment: None,
            titanium_profile_type: None,
            titanium_profile_expansions: None,
            titanium_aa_game_master: None,
            base_attributes: None,
            deity: None,
            class: Some(1),
            spawn_id: 7,
            race: 1,
            gender: 0,
            level: 1,
            position: eq_client_core::WorldPosition::default(),
            mana: 0,
            endurance: None,
            skills: None,
            practice_points: None,
            languages: None,
            intoxication: None,
            disciplines: None,
            spell_refresh_ms: None,
            memorized_spells: [None; 8],
            size: 0.0,
            walk_speed: 0.0,
            run_speed: 0.0,
            hp_percent: None,
            appearance: eq_client_core::outfit::Appearance::default(),
            listing: eq_client_core::listing::Listing::default(),
            name_parts: eq_client_core::names::NameParts::default(),
            posture: None,
        },
    );
}

fn skin(app: &App) -> &str {
    &app.world().resource::<UiSkin>().0
}

#[test]
fn a_characters_chosen_skin_applies_once_its_world_is_known() {
    let install = std::env::temp_dir().join(format!("eq-skin-follow-{}", std::process::id()));
    std::fs::create_dir_all(&install).unwrap();
    std::fs::write(
        install.join("UI_Example_ExampleWorld.ini"),
        "[Main]\nUISkin=velious\n",
    )
    .unwrap();
    let mut app = app(&install, None);
    enter(&mut app, "Example");
    app.update();
    assert_eq!(skin(&app), DEFAULT_SKIN);
    crate::online::testing::news(
        &mut app
            .world_mut()
            .resource_mut::<super::super::online::OnlineState>(),
        [eq_client_core::WorldEvent::WorldName {
            short_name: "ExampleWorld".into(),
        }],
    );
    app.update();
    let chosen = skin(&app).to_owned();
    // Another character without settings goes back to the default skin.
    enter(&mut app, "Other");
    app.update();
    let other = skin(&app).to_owned();
    let mut overridden = self::app(&install, Some("custom"));
    enter(&mut overridden, "Example");
    overridden.update();
    std::fs::remove_dir_all(&install).unwrap();
    assert_eq!(chosen, "velious");
    assert_eq!(other, DEFAULT_SKIN);
    // A skin named on the command line wins.
    assert_eq!(skin(&overridden), "custom");
}

fn world(app: &mut App, short_name: &str) {
    crate::online::testing::news(
        &mut app
            .world_mut()
            .resource_mut::<super::super::online::OnlineState>(),
        [eq_client_core::WorldEvent::WorldName {
            short_name: short_name.into(),
        }],
    );
}

fn load_skin(app: &mut App, line: &str) -> Vec<String> {
    if let Some(asked) = LoadSkin::typed(line) {
        crate::chat::commands::testing::ask(app, asked);
    }
    app.update();
    app.world()
        .resource::<super::super::chat::ChatState>()
        .history
        .lines(eq_client_core::chat::ChatTab::All)
        .iter()
        .map(|(_, line)| line.message.text.clone())
        .collect()
}

#[test]
fn options_skin_browser_lists_selects_and_loads_through_the_session_loader() {
    use crate::{
        clicks::testing,
        windows::{Shown, WindowId},
    };

    let root = std::env::temp_dir().join(format!("eq-options-skin-browser-{}", std::process::id()));
    let ui = root.join("uifiles");
    for name in ["velious", "Default"] {
        std::fs::create_dir_all(ui.join(name)).unwrap();
    }
    std::fs::write(ui.join("unrelated.txt"), "").unwrap();
    let mut app = app(&root, None);
    testing::install(&mut app);
    app.init_resource::<crate::options::OptionsState>()
        .init_resource::<Shown>()
        .init_resource::<browser::Selection>()
        .add_systems(Update, browser::input.before(load))
        .add_systems(Update, browser::fill.after(follow));
    let open = app
        .world_mut()
        .spawn((browser::Action::Open, Interaction::None))
        .id();
    let apply = app
        .world_mut()
        .spawn((browser::Action::Apply, Interaction::None))
        .id();
    testing::click(&mut app, open);
    assert!(
        app.world()
            .resource::<Shown>()
            .displayed(WindowId::LoadSkin)
    );
    app.world_mut().spawn(browser::List);
    app.update();
    let mut q = app.world_mut().query::<(Entity, &browser::Folder)>();
    let rows: Vec<_> = q
        .iter(app.world())
        .map(|(e, row)| (e, row.0.clone()))
        .collect();
    assert_eq!(
        rows.iter()
            .map(|(_, name)| name.as_str())
            .collect::<Vec<_>>(),
        ["Default", "velious"]
    );
    let selected = |app: &App, index: usize| {
        let row = rows[index].0;
        app.world().get::<BackgroundColor>(row) == Some(&BackgroundColor(crate::theme::BUTTON_ON))
            && app.world().get::<BorderColor>(row) == Some(&BorderColor::all(crate::theme::FOCUS))
    };
    assert!(selected(&app, 0));
    assert!(!selected(&app, 1));
    let frame = app
        .world_mut()
        .spawn((
            WindowId::Inventory,
            crate::windows::Frame::default(),
            Node {
                left: px(777),
                ..default()
            },
        ))
        .id();
    testing::click(&mut app, rows[1].0);
    assert!(!selected(&app, 0));
    assert!(selected(&app, 1));
    assert_eq!(skin(&app), "default");
    testing::click(&mut app, apply);
    assert_eq!(skin(&app), "velious");
    assert_eq!(app.world().get::<Node>(frame).unwrap().left, px(777));
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .keep_skin_layout = false;
    testing::click(&mut app, open);
    testing::click(&mut app, apply);
    assert_ne!(app.world().get::<Node>(frame).unwrap().left, px(777));
    assert!(
        !app.world()
            .resource::<Shown>()
            .displayed(WindowId::LoadSkin)
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn loadskin_reads_a_skin_name_and_the_official_clients_number() {
    assert_eq!(
        LoadSkin::typed("/loadskin default"),
        Some(LoadSkin::Skin("default".into(), true))
    );
    assert_eq!(
        LoadSkin::typed("/LoadSkin velious 1"),
        Some(LoadSkin::Skin("velious".into(), true))
    );
    assert_eq!(
        LoadSkin::typed("/loadskin velious 0"),
        Some(LoadSkin::Skin("velious".into(), false))
    );
    assert_eq!(LoadSkin::typed("/loadskin"), Some(LoadSkin::Usage));
    assert_eq!(LoadSkin::typed("/loadskin a b"), Some(LoadSkin::Usage));
    assert_eq!(LoadSkin::typed("/loadskin a 2"), Some(LoadSkin::Usage));
    assert_eq!(LoadSkin::typed("/loadskins default"), None);
    assert_eq!(LoadSkin::typed("/shownames 1"), None);
    // An abbreviation reaches it as the official name, as typed lines
    // do, and the chat line leaves it for the skin to load.
    let spelled = crate::commands::spelled("/loadsk default").unwrap();
    let mut chat = super::super::chat::ChatState::default();
    let mut asks = eq_client_state::asks::Asks::default();
    assert!(matches!(
        crate::chat::commands::testing::request(&spelled, (&mut chat, &mut asks)),
        Some(Ok(()))
    ));
    assert_eq!(asks.take(), Some(LoadSkin::Skin("default".into(), true)));
}

#[test]
fn a_loaded_skin_applies_at_once_and_stays_the_characters() {
    let root = std::env::temp_dir().join(format!("eq-skin-load-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (install, saves) = (root.join("install"), root.join("saves"));
    for skin in ["default", "Velious"] {
        std::fs::create_dir_all(install.join("uifiles").join(skin)).unwrap();
    }
    std::fs::create_dir_all(&saves).unwrap();
    std::fs::write(
        install.join("UI_Example_ExampleWorld.ini"),
        "[Main]\nUISkin=velious\n",
    )
    .unwrap();
    let mut app = app_saving(&install, None, Some(&saves));
    enter(&mut app, "Example");
    world(&mut app, "ExampleWorld");
    app.update();
    let official = skin(&app).to_owned();
    // A skin that is not installed changes nothing and says so.
    let missing = load_skin(&mut app, "/loadskin nosuch");
    let after_missing = skin(&app).to_owned();
    let usage = load_skin(&mut app, "/loadskin");
    let said = load_skin(&mut app, "/loadskin DEFAULT 1");
    let loaded = skin(&app).to_owned();
    // A new run for the same character starts in the skin loaded here,
    // over the official client's choice; a skin named on the command
    // line still wins at the start, and a skin loaded later wins over it.
    let mut again = app_saving(&install, None, Some(&saves));
    enter(&mut again, "Example");
    world(&mut again, "ExampleWorld");
    again.update();
    let kept = skin(&again).to_owned();
    let mut named = app_saving(&install, Some("velious"), Some(&saves));
    enter(&mut named, "Example");
    world(&mut named, "ExampleWorld");
    named.update();
    let from_command_line = skin(&named).to_owned();
    load_skin(&mut named, "/loadskin velious");
    let mut last = app_saving(&install, None, Some(&saves));
    enter(&mut last, "Example");
    world(&mut last, "ExampleWorld");
    last.update();
    let last_run = skin(&last).to_owned();
    let folder = std::fs::read_to_string(saves.join(crate::profile_files::exact_name(
        FILE,
        &crate::profile_files::CharacterProfile {
            world: "ExampleWorld".into(),
            character: "Example".into(),
        },
    )))
    .unwrap();
    // Another character keeps the official client's choice, or none.
    enter(&mut last, "Other");
    last.update();
    let other = skin(&last).to_owned();
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(official, "velious");
    assert_eq!(after_missing, "velious");
    assert_eq!(
        missing.last().map(String::as_str),
        Some("There is no UI skin named nosuch in the uifiles folder.")
    );
    assert_eq!(
        usage.last().map(String::as_str),
        Some("Usage: /loadskin <skin name>")
    );
    // The installed folder's own spelling is the one loaded.
    assert_eq!(
        said.last().map(String::as_str),
        Some("Loading the default UI skin.")
    );
    assert_eq!(loaded, "default");
    assert_eq!(kept, "default");
    assert_eq!(from_command_line, "velious");
    assert_eq!(skin(&named), "Velious");
    assert_eq!(folder, "# eq-client UI skin v1\nVelious\n");
    assert_eq!(last_run, "Velious");
    assert_eq!(other, DEFAULT_SKIN);
}

#[test]
fn dotted_skin_folders_are_listed_loaded_and_restored_without_renaming() {
    let mut collision = 0_u32;
    let root = loop {
        let candidate =
            std::env::temp_dir().join(format!("eq-skin-dotted-{}-{collision}", std::process::id()));
        match std::fs::create_dir(&candidate) {
            Ok(()) => break candidate,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                collision = collision
                    .checked_add(1)
                    .expect("temporary directory counter");
            }
            Err(error) => panic!("create fresh skin fixture: {error}"),
        }
    };
    let (install, saves) = (root.join("install"), root.join("saves"));
    for folder in ["default", "Rustle2.4k"] {
        std::fs::create_dir_all(install.join("uifiles").join(folder)).unwrap();
    }
    std::fs::write(install.join("uifiles/Rustle2.4k/EQUI.xml"), "custom marker").unwrap();
    std::fs::write(
        install.join("UI_Example_ExampleWorld.ini"),
        "[Main]\nUISkin=Rustle2.4k\n",
    )
    .unwrap();
    std::fs::create_dir_all(&saves).unwrap();
    let mut first = app_saving(&install, None, Some(&saves));
    enter(&mut first, "Example");
    world(&mut first, "ExampleWorld");
    first.update();
    assert_eq!(browser::folders(&install), ["default", "Rustle2.4k"]);
    assert_eq!(skin(&first), "Rustle2.4k", "official preference");
    let own = eq_client_assets::ui::skin_file(&install, "Rustle2.4k", "EQUI.xml").unwrap();
    assert_eq!(std::fs::read_to_string(own).unwrap(), "custom marker");
    let said = load_skin(&mut first, "/loadskin RUSTLE2.4K 1");
    assert_eq!(skin(&first), "Rustle2.4k");
    assert_eq!(
        said.last().map(String::as_str),
        Some("Loading the Rustle2.4k UI skin.")
    );
    let preference_file = saves.join(crate::profile_files::exact_name(
        FILE,
        &crate::profile_files::CharacterProfile {
            world: "ExampleWorld".into(),
            character: "Example".into(),
        },
    ));
    assert_eq!(
        std::fs::read_to_string(preference_file).unwrap(),
        "# eq-client UI skin v1\nRustle2.4k\n"
    );
    let mut again = app_saving(&install, None, Some(&saves));
    enter(&mut again, "Example");
    world(&mut again, "ExampleWorld");
    again.update();
    assert_eq!(skin(&again), "Rustle2.4k", "saved preference");
    for invalid in [".", "..", " . . ", "../default", "..\\default", "C:skin"] {
        assert_eq!(read_saved(&format!("{HEADER}\n{invalid}\n")), None);
        let _ = load_skin(&mut again, &format!("/loadskin {invalid}"));
        assert_eq!(skin(&again), "Rustle2.4k", "{invalid:?}");
    }
    assert!(install.join("uifiles/Rustle2.4k").is_dir());
    std::fs::remove_dir_all(root).unwrap();
}
