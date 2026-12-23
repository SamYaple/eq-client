use super::*;

#[test]
fn character_ui_positions_override_first_run_defaults_without_replacing_own_layouts() {
    use eq_client_assets::ui::InstalledClient;
    let directory = std::env::temp_dir().join(format!(
        "eq-character-default-placement-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("defaults.ini"),
        "[ActionsWindow]\nXPos1920x1200=1700\nYPos1920x1200=1000\n",
    )
    .unwrap();
    std::fs::write(
        directory.join("UI_Example_World.ini"),
        "[ActionsWindow]\nXPos1920x1200=31\nYPos1920x1200=47\n",
    )
    .unwrap();
    let official = InstalledClient::Titanium.settings(&directory);
    let mut layouts = BTreeMap::new();
    seed(
        &mut layouts,
        &official.window_positions("Example", "World"),
        Vec2::new(1920.0, 1200.0),
    );
    let saved = layouts[&super::super::WindowId::ActionsWindow];
    assert_eq!(&saved.edges[..2], &[px(31), px(47)]);
    assert!(saved.placed);
    layouts
        .get_mut(&super::super::WindowId::ActionsWindow)
        .unwrap()
        .edges[0] = px(91);
    seed(
        &mut layouts,
        &official.window_positions("Example", "World"),
        Vec2::new(1920.0, 1200.0),
    );
    assert_eq!(
        layouts[&super::super::WindowId::ActionsWindow].edges[0],
        px(91)
    );
    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn a_new_character_starts_where_the_official_client_put_its_windows() {
    use super::super::WindowId;
    use eq_client_assets::ui::WindowPosition;
    let at = |window: &str, screen, x, y| WindowPosition {
        window: window.into(),
        screen,
        x,
        y,
    };
    let mut layouts = BTreeMap::new();
    let mut chat = Saved {
        size: None,
        entity: Entity::PLACEHOLDER,
        edges: [px(1), px(2), Val::Auto, Val::Auto],
        margin: UiRect::ZERO,
        position_type: PositionType::Absolute,
        minimized: false,
        placed: true,
    };
    layouts.insert(WindowId::Chat, chat);
    seed(
        &mut layouts,
        &[
            at("PlayerWindow", (2560, 1600), 2000, 400),
            at("TargetWindow", (2560, 1600), 1200, 20),
            at("TargetWindow", (1280, 800), 500, 16),
            at("MainChat", (1280, 800), 9, 9),
            at("CastingWindow", (1280, 800), 9, 9),
        ],
        Vec2::new(1280.0, 800.0),
    );
    let edges = |id| layouts[&id].edges[..2].to_vec();
    // Scaled from the only screen size saved for it.
    assert_eq!(edges(WindowId::Player), [px(1000), px(200)]);
    // This screen's own size wins over a larger one.
    assert_eq!(edges(WindowId::Target), [px(500), px(16)]);
    // This client's own placement stays.
    chat.entity = Entity::PLACEHOLDER;
    assert_eq!(layouts[&WindowId::Chat], chat);
    // Windows whose placement is never kept are left where they open.
    assert!(!layouts.contains_key(&WindowId::CastBar));
}

#[test]
fn the_main_chat_starts_where_the_chat_manager_put_it() {
    use super::super::WindowId;
    use eq_client_assets::ui::WindowPosition;
    let at = |window: &str, x, y| WindowPosition {
        window: window.into(),
        screen: (1280, 800),
        x,
        y,
    };
    let mut layouts = BTreeMap::new();
    // The main chat's place is the chat manager's, not the section named
    // after the skin's chat window.
    seed(
        &mut layouts,
        &[at("ChatWindow", 9, 9), at("MainChat", 640, 600)],
        Vec2::new(1280.0, 800.0),
    );
    assert_eq!(layouts[&WindowId::Chat].edges[..2], [px(640), px(600)]);
}

fn saved(left: Val, minimized: bool) -> Saved {
    Saved {
        size: None,
        entity: Entity::PLACEHOLDER,
        edges: [left, px(93.5), Val::Auto, percent(10)],
        margin: UiRect {
            left: Val::Vw(1.0),
            right: Val::VMin(2.0),
            top: Val::VMax(3.0),
            bottom: Val::Vh(4.0),
        },
        position_type: PositionType::Absolute,
        minimized,
        placed: true,
    }
}

#[test]
fn placements_survive_a_round_trip_through_the_file() {
    let layouts = BTreeMap::from([
        (super::super::WindowId::Chat, saved(px(71), true)),
        (super::super::WindowId::Spellbook, saved(percent(50), false)),
    ]);
    let text = encode(&layouts);
    assert!(text.starts_with(HEADER));
    assert!(text.contains("\tspellbook\n"));
    assert_eq!(decode(&text).0, layouts);
}

#[test]
fn resize_sizes_round_trip_while_legacy_and_invalid_sizes_keep_placements() {
    let mut chat = saved(px(35), true);
    chat.size = Some(super::super::resize::Size {
        scope: 0x1234,
        dimensions: Vec2::new(610.0, 320.0),
    });
    let layouts = BTreeMap::from([
        (super::super::WindowId::Chat, chat),
        (super::super::WindowId::Map, chat),
    ]);
    assert_eq!(decode(&encode(&layouts)).0, layouts);
    for size in [
        "",
        " default",
        " size:1234:NaN:200",
        " size:1234:500:inf",
        " size:1234:-10:200",
        " size:1234:0:200",
        " size:1234:160:99",
        " size:xyz:400:200",
        " size:1234:400:200:extra",
    ] {
        let line = format!(
            "# eq-client window layouts v1\n35px 93.5px auto auto 0px 0px 0px 0px absolute minimized{size}\tchat\n"
        );
        let loaded = decode(&line).0;
        let loaded = &loaded[&super::super::WindowId::Chat];
        assert_eq!(loaded.edges[..2], [px(35), px(93.5)]);
        assert!(loaded.minimized);
        assert!(loaded.size.is_none(), "{size}");
    }
}

#[test]
fn placements_saved_under_old_titles_are_kept() {
    let text = format!(
        "{HEADER}\n1px 2px auto auto 0px 0px 0px 0px absolute open\tSPELLBOOK [B]\n\
             3px 4px auto auto 0px 0px 0px 0px absolute minimized\tBUFFS\n"
    );
    let layouts = decode(&text).0;
    assert_eq!(layouts[&super::super::WindowId::Spellbook].edges[0], px(1));
    assert!(layouts[&super::super::WindowId::Effects].minimized);
}

#[test]
fn server_dialog_geometry_stays_in_memory_while_other_windows_save() {
    let mut placed = saved(px(45), false);
    placed.size = Some(super::super::resize::Size {
        scope: u64::from_be_bytes(*b"dialog01"),
        dimensions: Vec2::new(610.0, 390.0),
    });
    let text = encode(&BTreeMap::from([
        (super::super::WindowId::ServerDialog, placed),
        (super::super::WindowId::Map, placed),
    ]));
    let restored = decode(&text).0;
    assert_eq!(restored.len(), 1);
    assert!(!restored.contains_key(&super::super::WindowId::ServerDialog));
    assert_eq!(restored[&super::super::WindowId::Map].size, placed.size);
}

#[test]
fn windows_the_player_never_moved_are_not_kept() {
    let untouched = Saved {
        placed: false,
        ..saved(px(5), false)
    };
    let text = encode(&BTreeMap::from([(
        super::super::WindowId::Effects,
        untouched,
    )]));
    assert!(decode(&text).0.is_empty());
}

#[test]
fn unreadable_lines_are_skipped_without_losing_the_rest() {
    let good = encode(&BTreeMap::from([(
        super::super::WindowId::Chat,
        saved(px(1), false),
    )]));
    let text = format!(
        "{good}broken line\n1px 2px auto auto 0px 0px 0px 0px sideways open\tTARGET\n\
             1px 2px auto auto 0px 0px 0px 0px absolute open\t\n\
             1px 2px auto auto 0px 0px 0px 0px absolute open\tno such window\n"
    );
    assert_eq!(
        decode(&text).0.keys().collect::<Vec<_>>(),
        [&super::super::WindowId::Chat]
    );
}

#[test]
fn each_character_on_each_world_has_its_own_file() {
    let file = |profile| FILES.file(profile).unwrap();
    assert_eq!(file(None), "windows.txt");
    let profile = CharacterProfile {
        world: "P1999Green".into(),
        character: "Example".into(),
    };
    assert_eq!(file(Some(&profile)), "windows-P1999Green-Example.txt");
    let odd = CharacterProfile {
        world: "a/b".into(),
        character: "..".into(),
    };
    assert_eq!(file(Some(&odd)), "windows-a_b-__.txt");
}

fn player(name: &str) -> eq_client_core::PlayerState {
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
    }
}

#[test]
fn each_character_gets_its_own_placements_back_and_saves_changes() {
    use super::super::WindowId;

    let directory = std::env::temp_dir().join(format!("eq-windows-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let detached = WindowId::ChatGroup(1);
    let chat = BTreeMap::from([
        (WindowId::Chat, saved(px(71), false)),
        (detached, saved(px(255), false)),
    ]);
    let groups = crate::windows::Groups::read("chat-tabs\tchat-group-1 Guild Guild Tell\n");
    std::fs::write(
        directory.join("windows-ExampleWorld-Example.txt"),
        profile_text(&Layouts(chat.clone()), Some(&groups)),
    )
    .unwrap();
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::news(
        &mut online,
        [eq_client_core::WorldEvent::WorldName {
            short_name: "ExampleWorld".into(),
        }],
    );
    crate::online::testing::admit(&mut online, 1, player("Example"));
    let mut app = App::new();
    app.init_resource::<Time<Real>>()
        .init_resource::<Layouts>()
        .init_resource::<Store>()
        .init_resource::<super::super::DragState>()
        .init_resource::<crate::profile_files::Profile>()
        .init_resource::<crate::chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .insert_resource(online)
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig {
            settings_directory: Some(directory.clone()),
            ..Default::default()
        }))
        .add_systems(
            Update,
            (
                crate::profile_files::follow,
                persist::<crate::chat::ChatState>,
            )
                .chain(),
        );
    app.update();
    let loaded = app.world().resource::<Layouts>().0.clone();
    assert_eq!(
        app.world().resource::<crate::chat::ChatState>().groups,
        groups
    );
    // The player moves the chat window; closing the client saves it.
    app.world_mut()
        .resource_mut::<Layouts>()
        .0
        .get_mut(&super::super::WindowId::Chat)
        .unwrap()
        .edges[0] = px(12);
    app.world_mut().write_message(AppExit::Success);
    app.update();
    let written =
        std::fs::read_to_string(directory.join("windows-ExampleWorld-Example.txt")).unwrap();
    // Another character with no file of its own starts from the shared one.
    crate::online::testing::admit(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        2,
        player("Other"),
    );
    app.update();
    let other = app.world().resource::<Layouts>().0.clone();
    std::fs::remove_dir_all(&directory).unwrap();
    assert_eq!(loaded, chat);
    assert_eq!(
        decode(&written).0[&super::super::WindowId::Chat].edges[0],
        px(12)
    );
    assert_eq!(decode(&written).0[&detached].edges[0], px(255));
    assert_eq!(crate::windows::Groups::read(&written), groups);
    assert!(other.is_empty());
    assert_eq!(
        app.world().resource::<crate::chat::ChatState>().groups,
        crate::windows::Groups::default()
    );
}

#[test]
fn a_height_only_resize_preserves_the_narrow_authored_width_on_restore() {
    use super::super::{Frame, WindowId, resize::Size};
    let mut value = saved(px(35), false);
    value.size = Some(Size {
        scope: 71,
        dimensions: Vec2::new(145.0, 300.0),
    });
    let mut chat = saved(px(30), false);
    chat.size = Some(Size {
        scope: 71,
        dimensions: Vec2::new(350.0, 200.0),
    });
    let mut layouts = BTreeMap::from([(WindowId::Chat, chat)]);
    assert!(!decode(&encode(&layouts)).0.contains_key(&WindowId::Effects));
    layouts.insert(WindowId::Effects, value);
    let saved = decode(&encode(&layouts)).0;
    assert_eq!(saved[&WindowId::Chat].size, layouts[&WindowId::Chat].size);
    let mut frame = Frame::default();
    frame.sizing(Some(71), Vec2::new(145.0, 395.0), Vec2::ZERO);
    frame.size = saved[&WindowId::Effects].size;
    assert_eq!(frame.preferred_size(), Some(Vec2::new(145.0, 300.0)));
    frame.sizing(Some(71), Vec2::new(160.0, 395.0), Vec2::ZERO);
    assert_eq!(frame.preferred_size(), None);
    frame.sizing(Some(72), Vec2::new(145.0, 395.0), Vec2::ZERO);
    assert_eq!(frame.preferred_size(), None);
}

#[test]
fn a_newer_layout_file_is_left_alone_and_unread_lines_stay_in_ours() {
    use super::super::WindowId;

    let directory = crate::profile_files::Scratch::new();
    let file = directory.0.join("windows.txt");
    let placed = |header: &str| {
        let mut text = encode(&BTreeMap::from([(WindowId::Chat, saved(px(71), false))]));
        text = text.replacen(HEADER, header, 1);
        text + "1px 2px auto auto 0px 0px 0px 0px absolute open default\ta later window\n"
    };
    for (header, ours) in [(HEADER, true), ("# eq-client window layouts v3", false)] {
        let before = placed(header);
        std::fs::write(&file, &before).unwrap();
        let mut app = App::new();
        app.init_resource::<Time<Real>>()
            .init_resource::<Layouts>()
            .init_resource::<Store>()
            .init_resource::<super::super::DragState>()
            .init_resource::<crate::profile_files::Profile>()
            .insert_resource(crate::ViewerSettings(crate::ViewerConfig {
                settings_directory: Some(directory.0.clone()),
                ..Default::default()
            }))
            .add_systems(Update, persist::<crate::chat::ChatState>);
        app.update();
        app.world_mut()
            .resource_mut::<Layouts>()
            .0
            .insert(WindowId::Chat, saved(px(12), false));
        app.world_mut().write_message(AppExit::Success);
        app.update();
        let after = std::fs::read_to_string(&file).unwrap();
        if ours {
            let (layouts, unknown) = decode(&after);
            assert_eq!(layouts[&WindowId::Chat].edges[0], px(12));
            assert_eq!(unknown, [before.lines().last().unwrap()]);
        } else {
            assert_eq!(after, before);
        }
    }
}

#[test]
fn a_size_saved_below_the_floor_is_not_restored_but_the_floor_itself_is() {
    use super::super::{Frame, resize::Size};
    let floor = Vec2::new(400.0, 452.0);
    let mut frame = Frame::default();
    frame.sizing(Some(71), floor, floor);
    for (dimensions, restored) in [
        (Vec2::new(200.0, 232.0), false),
        (Vec2::new(399.0, 452.0), false),
        (Vec2::new(400.0, 451.0), false),
        // Two rounded edges apart, as a drag to the floor can leave it.
        (Vec2::new(399.999_97, 452.0), true),
        (floor, true),
        (Vec2::new(640.0, 480.0), true),
    ] {
        frame.size = Some(Size {
            scope: 71,
            dimensions,
        });
        assert_eq!(
            frame.preferred_size(),
            restored.then_some(dimensions),
            "{dimensions:?}"
        );
    }
}
