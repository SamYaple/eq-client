use super::{
    Arguments, InstalledClient, Mode, Path, Program, ServerProtocol, check_script, distance,
    finite, launch_preset, load_script, local_session, mode, offline_source, parse_window_position,
    parse_window_size, presets, run_client, script_session, seconds,
};
use clap::Parser;
use eq_client_core::clock::{Fog, ZoneSky};
use eq_client_render::{Preview, Source, TradePreview, WeatherPreview};

#[test]
fn version_reports_the_same_compile_time_identity_as_startup() {
    let result = Arguments::try_parse_from(["eq-client", "--version"]).unwrap_err();
    assert_eq!(result.kind(), clap::error::ErrorKind::DisplayVersion);
    assert_eq!(
        result.to_string(),
        format!("eq-client {}\n", super::BUILD_IDENTITY)
    );
}

#[test]
fn an_ended_run_is_reported_with_this_build() {
    assert!(eq_client_crash::is_build(super::BUILD_IDENTITY));
}

#[test]
fn offline_creation_opens_the_classic_face_with_the_selected_packs() {
    let demo = "--demo-character-creation";
    let login = Program::parse("login()\nwait_servers()", Path::new(".")).unwrap();
    for (face, expected) in [(None, 0), (Some("1"), 1), (Some("7"), 7)] {
        let args = Arguments::try_parse_from(["eq-client", demo].into_iter().chain(face).chain([
            "--graphics-pack",
            "Base",
            "--graphics-pack",
            "Faces",
        ]))
        .unwrap();
        assert_eq!(mode(&args, None), Ok(Mode::Offline));
        assert!(mode(&args, Some(&login)).is_err());
        assert_eq!(args.graphics_pack, ["Base", "Faces"]);
        let Source::Offline(preview) = offline_source(&args) else {
            panic!("expected an offline draft")
        };
        assert!(!preview.creation_identity);
        let draft = preview.creation.unwrap();
        assert!(draft.rules.classic_appearance());
        assert_ne!(draft.name, "");
        let c = draft.character;
        assert_eq!((c.race, c.gender, c.face), (1, 0, expected));
    }
    for invalid in [
        "8",
        "bad",
        "--online",
        "--demo-character-select",
        "--demo-inventory",
    ] {
        assert!(
            Arguments::try_parse_from(["eq-client", demo, invalid]).is_err(),
            "{invalid}"
        );
    }
    let select = Arguments::try_parse_from(["eq-client", "--demo-character-select"]).unwrap();
    let Source::Offline(preview) = offline_source(&select) else {
        panic!("expected offline selection")
    };
    assert!(preview.character_select && preview.creation.is_none());
}

#[test]
fn the_weather_demo_requires_no_session_and_conflicts_with_online() {
    let args = Arguments::try_parse_from(["eq-client", "--demo-weather"]).unwrap();
    assert_eq!(mode(&args, None), Ok(Mode::Offline));
    assert!(Arguments::try_parse_from(["eq-client", "--demo-weather", "--online"]).is_err());
}

#[test]
fn the_weather_demo_runs_its_sequence_or_holds_the_named_kind() {
    let weather = |extra: &[&str]| {
        let args = Arguments::try_parse_from(
            ["eq-client", "--demo-weather"]
                .iter()
                .chain(extra)
                .chain(&["--zone", "ecommons"]),
        )
        .unwrap();
        let Source::Offline(preview) = offline_source(&args) else {
            panic!("an offline run has an offline source");
        };
        preview.weather
    };
    assert_eq!(weather(&[]), Some(WeatherPreview::Sequence));
    assert_eq!(weather(&["snow"]), Some(WeatherPreview::Snow));
    assert_eq!(weather(&["heavy-rain"]), Some(WeatherPreview::HeavyRain));
    assert!(Arguments::try_parse_from(["eq-client", "--demo-weather", "hail"]).is_err());
}

#[test]
fn the_trade_demo_opens_every_window_or_the_named_one() {
    let trade = |extra: &[&str]| {
        let args =
            Arguments::try_parse_from(["eq-client", "--demo-trade"].iter().chain(extra)).unwrap();
        assert_eq!(mode(&args, None), Ok(Mode::Offline));
        let Source::Offline(preview) = offline_source(&args) else {
            panic!("an offline run has an offline source");
        };
        preview.trade
    };
    assert_eq!(trade(&[]), Some(TradePreview::All));
    assert_eq!(trade(&["loot"]), Some(TradePreview::Loot));
    assert_eq!(trade(&["merchant"]), Some(TradePreview::Merchant));
    assert_eq!(trade(&["trade"]), Some(TradePreview::Trade));
}

#[test]
fn the_player_demo_takes_the_zones_sky_and_fog() {
    let sky = |text: &str| {
        Arguments::try_parse_from(["eq-client", "--demo-player", "--demo-sky", text])
            .map(|args| args.demo_sky)
    };
    let fog = Fog {
        color: [0, 0, 30],
        near: 10.0,
        far: 800.0,
    };
    let palace = ZoneSky {
        sky: 0,
        time_type: 4,
        fog: [fog; 4],
    };
    assert_eq!(sky("0,4,0,0,30,10,800").unwrap(), Some((palace, None)));
    assert_eq!(
        sky("0,4,0,0,30,10,800,50,1000").unwrap(),
        Some((palace, Some([50.0, 1000.0])))
    );
    for wrong in [
        "1,2",
        "1,2,256,0,0,10,800",
        "1,2,0,0,0,-1,800",
        "1,2,0,0,0,10,inf",
        "1,2,0,0,0,10,800,1000",
        "1,2,0,0,0,10,800,50,far",
        "1,2,0,0,0,10,800,1200,1000",
        "1,2,0,0,0,10,800,50,1000,1200",
    ] {
        assert!(sky(wrong).is_err(), "{wrong}");
    }
    assert!(Arguments::try_parse_from(["eq-client", "--demo-sky", "0,4,0,0,30,10,800"]).is_err());
}

#[test]
fn the_player_demo_shows_only_a_player_and_conflicts_with_online() {
    let args = Arguments::try_parse_from(["eq-client", "--demo-player"]).unwrap();
    assert_eq!(mode(&args, None), Ok(Mode::Offline));
    let Source::Offline(preview) = offline_source(&args) else {
        panic!("an offline run has an offline source");
    };
    assert_eq!(
        preview,
        Preview {
            player: true,
            ..Preview::default()
        }
    );
    assert!(Arguments::try_parse_from(["eq-client", "--demo-player", "--online"]).is_err());
}

#[test]
fn the_script_run_length_is_the_players_flag() {
    use eq_client_render::script::RunLength;
    let length = |extra: &[&str]| {
        let mut words = vec!["eq-client"];
        words.extend_from_slice(extra);
        Arguments::try_parse_from(words).map(|args| args.script_run_length)
    };
    assert_eq!(length(&[]).unwrap(), RunLength::Default);
    for (word, wanted) in [
        ("default", RunLength::Default),
        ("30", RunLength::Minutes(30)),
        ("none", RunLength::Unlimited),
    ] {
        assert_eq!(length(&["--script-run-length", word]).unwrap(), wanted);
    }
    for refused in ["0", "1441", "forever"] {
        assert!(
            length(&["--script-run-length", refused]).is_err(),
            "{refused}"
        );
    }
}

#[test]
fn normal_script_and_background_launches_do_not_request_the_editor() {
    for flags in [
        vec![],
        vec!["--script", "scenario.eqscript"],
        vec!["--script-control", "new-control"],
        vec!["--script", "scenario.eqscript", "--script-background"],
        vec!["--script-control", "new-control", "--script-background"],
    ] {
        let args =
            Arguments::try_parse_from(std::iter::once("eq-client").chain(flags.iter().copied()))
                .unwrap();
        assert!(!args.script_editor, "{flags:?}");
    }
    assert!(
        Arguments::try_parse_from(["eq-client", "--script-editor"])
            .unwrap()
            .script_editor
    );
}

#[test]
fn background_scripts_are_explicit_and_require_an_execution_source() {
    assert!(Arguments::try_parse_from(["eq-client", "--script-background"]).is_err());
    let default =
        Arguments::try_parse_from(["eq-client", "--script", "scenario.eqscript"]).unwrap();
    assert!(!default.script_background);
    let background = Arguments::try_parse_from([
        "eq-client",
        "--script",
        "scenario.eqscript",
        "--script-background",
    ])
    .unwrap();
    assert!(background.script_background);
    // Input ownership grants no local-server session; a `gm` line, as
    // a user may type it, launches anywhere (6.584).
    let allowed = Program::parse("face()", Path::new(".")).unwrap();
    let typed = Program::parse("gm(\"stun 8000\")", Path::new(".")).unwrap();
    for provider in [ServerProtocol::Project1999, ServerProtocol::Quarm] {
        assert!(!script_session(Some(&allowed), false, Some(provider)).unwrap());
        assert!(!script_session(Some(&typed), false, Some(provider)).unwrap());
    }
}

#[test]
fn background_control_only_and_initial_followed_scripts_share_the_launch_policy() {
    let control = Arguments::try_parse_from([
        "eq-client",
        "--script-control",
        "new-control",
        "--script-background",
    ])
    .unwrap();
    assert!(control.script_background && control.script.is_none());
    assert!(control.script_control.is_some());
    assert!(!control.script_follow && !control.online && !control.local_test);
    let followed = Arguments::try_parse_from([
        "eq-client",
        "--script-control",
        "new-control",
        "--script",
        "scenario.eqscript",
        "--script-follow",
        "--script-background",
    ])
    .unwrap();
    assert!(followed.script_background && followed.script_follow);
    assert!(followed.script.is_some() && followed.script_control.is_some());
    assert!(
        Arguments::try_parse_from(["eq-client", "--script-editor", "--script-background"]).is_err()
    );
    assert!(
        Arguments::try_parse_from([
            "eq-client",
            "--script-control",
            "new-control",
            "--script-follow"
        ])
        .is_err()
    );
}

#[test]
fn script_control_is_opt_in_and_does_not_require_an_initial_script() {
    let ordinary = Arguments::try_parse_from(["eq-client"]).unwrap();
    assert!(ordinary.script_control.is_none());
    let controlled =
        Arguments::try_parse_from(["eq-client", "--script-control", "new-control"]).unwrap();
    assert_eq!(
        controlled.script_control.as_deref(),
        Some(Path::new("new-control"))
    );
    assert!(controlled.script.is_none() && !controlled.script_follow);
    assert!(Arguments::try_parse_from(["eq-client", "--script-control"]).is_err());
    assert!(Arguments::try_parse_from(["eq-client", "--script-follow"]).is_err());
    let followed = Arguments::try_parse_from([
        "eq-client",
        "--script",
        "healthy.eqscript",
        "--script-follow",
        "--script-control",
        "another-control",
    ])
    .unwrap();
    assert!(followed.script_follow && followed.script_control.is_some());
}

#[test]
fn workbench_local_mode_requires_a_stock_server_and_an_online_launch() {
    assert!(Arguments::try_parse_from(["eq-client", "--local-test"]).is_err());
    let args =
        Arguments::try_parse_from(["eq-client", "--online", "--local-test", "--script-editor"])
            .unwrap();
    assert!(args.local_test && args.script_editor && args.script.is_none());
    assert!(super::script_session(None, true, Some(ServerProtocol::Project1999)).is_err());
    assert!(super::script_session(None, true, Some(ServerProtocol::Quarm)).is_err());
    assert_eq!(
        super::script_session(None, true, Some(ServerProtocol::EqEmu)),
        Ok(true)
    );
}

#[test]
fn an_online_run_holds_its_presets_client_and_a_login_screen_its_installations() {
    let mut presets = presets::Presets::seeded(&presets::Endpoint::default());
    let titanium = Path::new("C:/EverQuest");
    // `--online` logs in on the launch's preset at once.
    for (index, client) in [
        (0, InstalledClient::Titanium),
        (1, InstalledClient::EqMac),
        (2, InstalledClient::Titanium),
        (3, InstalledClient::EqMac),
    ] {
        assert_eq!(run_client(&presets, index, Mode::Online, titanium), client);
    }
    // The login screen reads an installation no preset names as
    // Titanium's, whichever preset it begins on, and one a preset names
    // as that preset's client's.
    assert_eq!(
        run_client(&presets, 3, Mode::Login, titanium),
        InstalledClient::Titanium
    );
    presets.name_installation(3, Path::new("D:/TAKP"));
    assert_eq!(
        run_client(&presets, 0, Mode::Login, Path::new("D:/TAKP")),
        InstalledClient::EqMac
    );
}

#[test]
fn a_run_opens_the_login_screen_unless_it_is_offline_online_or_an_older_script() {
    let run = |flags: &[&str], script: Option<&Program>| {
        let arguments =
            Arguments::try_parse_from(std::iter::once("eq-client").chain(flags.iter().copied()))
                .unwrap();
        mode(&arguments, script)
    };
    let login = Program::parse("login()\nwait_servers()", Path::new(".")).unwrap();
    let linear = Program::parse("face()", Path::new(".")).unwrap();
    let structured =
        Program::parse("if False:\n    if True:\n        login()", Path::new(".")).unwrap();
    assert_eq!(run(&[], None), Ok(Mode::Login));
    assert_eq!(run(&[], Some(&login)), Ok(Mode::Login));
    assert_eq!(run(&["--online"], None), Ok(Mode::Online));
    for offline in [
        &["--offline"][..],
        &["--inspect-only"],
        &["--demo-inventory"],
        &["--screenshot", "a.png"],
    ] {
        assert_eq!(run(offline, None), Ok(Mode::Offline), "{offline:?}");
    }
    // Scripts written before the login screen still open the viewer.
    assert_eq!(run(&[], Some(&linear)), Ok(Mode::Offline));
    // A login step needs the screen it types into.
    assert!(run(&["--online"], Some(&login)).is_err());
    assert!(run(&["--offline"], Some(&login)).is_err());
    assert_eq!(run(&[], Some(&structured)), Ok(Mode::Login));
    assert!(run(&["--online"], Some(&structured)).is_err());
    assert!(run(&["--offline"], Some(&structured)).is_err());
    assert!(Arguments::try_parse_from(["eq-client", "--online", "--offline"]).is_err());
}

#[test]
fn a_run_begins_on_the_named_preset_else_the_environments_type_else_the_last() {
    let none = presets::Endpoint::default();
    let mut presets = presets::Presets::seeded(&none);
    assert_eq!(
        launch_preset(&mut presets, Some("local takp"), &none, false),
        Ok(3)
    );
    assert!(launch_preset(&mut presets, Some("Nowhere"), &none, false).is_err());
    let eqemu = presets::Endpoint {
        protocol: Some(ServerProtocol::EqEmu),
        ..presets::Endpoint::default()
    };
    assert_eq!(launch_preset(&mut presets, None, &eqemu, false), Ok(2));
    // `--online` without a server type logs in on P99, as before presets.
    assert_eq!(launch_preset(&mut presets, None, &none, true), Ok(0));
    presets.last = Some("Project Quarm".into());
    assert_eq!(launch_preset(&mut presets, None, &none, false), Ok(1));
    presets.last = None;
    assert_eq!(launch_preset(&mut presets, None, &none, false), Ok(0));
    // A new player starts on P99 wherever the file lists it, and so does one
    // whose last login server is no longer there; any other last one stays.
    let mut moved = presets.clone();
    moved.list.rotate_left(1);
    assert_eq!(launch_preset(&mut moved, None, &none, false), Ok(3));
    moved.last = Some("Gone".into());
    assert_eq!(launch_preset(&mut moved, None, &none, false), Ok(3));
    moved.last = Some("Local EQEmu".into());
    assert_eq!(launch_preset(&mut moved, None, &none, false), Ok(1));
    moved.last = None;
    moved.list.pop();
    assert_eq!(launch_preset(&mut moved, None, &none, false), Ok(0));
    // A type the player removed comes back as its seed.
    presets
        .list
        .retain(|preset| preset.protocol != ServerProtocol::EqEmu);
    assert_eq!(launch_preset(&mut presets, None, &eqemu, false), Ok(3));
    assert_eq!(presets.list[3].protocol, ServerProtocol::EqEmu);
}

#[test]
fn only_scripts_on_stock_servers_are_local_sessions() {
    assert!(local_session(true, Some(ServerProtocol::EqEmu)));
    assert!(local_session(true, Some(ServerProtocol::Takp)));
    assert!(!local_session(true, Some(ServerProtocol::Project1999)));
    assert!(!local_session(true, Some(ServerProtocol::Quarm)));
    assert!(!local_session(false, Some(ServerProtocol::EqEmu)));
    assert!(!local_session(true, None));
}

#[test]
fn numbers_from_the_command_line_must_be_finite_and_in_range() {
    assert_eq!(finite("-12.5"), Ok(-12.5));
    assert!(finite("inf").is_err() && finite("NaN").is_err());
    assert!(distance("0").is_err() && distance("40").is_ok());
    assert!(seconds("1e20").is_err() && seconds("-1").is_err());
    assert_eq!(seconds("2.5"), Ok(2.5));
}

#[test]
fn script_syntax_check_requires_complete_file_input() {
    assert!(Arguments::try_parse_from(["eq-client", "--check-script"]).is_err());
    assert!(
        Arguments::try_parse_from([
            "eq-client",
            "--check-script",
            "--script",
            "unused.eqscript",
            "--script-follow",
        ])
        .is_err()
    );
    let arguments = Arguments::try_parse_from([
        "eq-client",
        "--check-script",
        "--script",
        "unused.eqscript",
        "--eq-dir",
        "missing-assets",
        "--settings-dir",
        "missing-settings",
    ])
    .unwrap();
    assert!(arguments.check_script);
}

#[test]
fn script_syntax_check_parses_unterminated_lines_and_redacts_failures() {
    let path = std::env::temp_dir().join(format!("eq-client-check-{}.txt", std::process::id()));
    std::fs::write(&path, "gm(\"damage 1\")\nboat(\"acquire\")").unwrap();
    assert_eq!(check_script(&path), Ok(2));
    std::fs::write(
        &path,
        "report(\"private_marker\")\nboat(\"steer\", \"private_value\")",
    )
    .unwrap();
    assert_eq!(
        check_script(&path),
        Err("Invalid script syntax at line 2".into())
    );
    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        check_script(&path),
        Err("Unable to read script source".into())
    );
}

#[test]
fn scripts_skip_a_byte_order_mark_and_followed_ones_a_partial_last_line() {
    let path = std::env::temp_dir().join(format!("eq-client-load-{}.txt", std::process::id()));
    std::fs::write(&path, "\u{feff}wait(10)\nhold(\"W\", 15)").unwrap();
    let (followed, read) = load_script(&path, true);
    std::fs::write(&path, "\u{feff}wait(10)\n").unwrap();
    let (whole, _) = load_script(&path, false);
    let initial = "\u{feff}for _ in range(2):\n    report(\"sample\")\n";
    std::fs::write(&path, format!("{initial}quit")).unwrap();
    let (structured, structured_read) = load_script(&path, true);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        (followed.instructions().len(), read),
        (1, "\u{feff}wait(10)\n".len())
    );
    assert_eq!(whole.instructions().len(), 1);
    assert_eq!(structured_read, initial.len());
    assert_eq!(structured.statement_count(), 2);
    assert!(structured.into_steps().is_err());
}

#[test]
fn a_gm_fixture_line_launches_on_any_session_and_only_a_stock_one_is_local() {
    // Off a local session it goes as the user's typed # line (6.584).
    let fixture = "if False:\n    for _ in range(1):\n        gm(\"stun 8000\")\n";
    let program = Program::parse(fixture, Path::new(".")).unwrap();
    assert_eq!(
        script_session(Some(&program), false, Some(ServerProtocol::Project1999)),
        Ok(false)
    );
    assert_eq!(
        script_session(Some(&program), false, Some(ServerProtocol::EqEmu)),
        Ok(true)
    );
    // A script may do whatever the player can, on any server.
    for action in [
        "gm(\"summon\")",
        "chat(\"say Hail\")",
        "social(\"play Example\")",
    ] {
        let program = Program::parse(action, Path::new(".")).unwrap();
        assert_eq!(
            script_session(Some(&program), false, Some(ServerProtocol::Project1999)),
            Ok(false)
        );
    }
    assert_eq!(script_session(None, false, None), Ok(false));
}

#[test]
fn window_positions_accept_negative_multi_monitor_coordinates() {
    assert_eq!(parse_window_position("2592,-980"), Ok((2592, -980)));
    assert_eq!(parse_window_position(" -40 , 32 "), Ok((-40, 32)));
    assert!(parse_window_position("32").is_err());
    assert!(parse_window_position("x,1").is_err());
}

#[test]
fn window_sizes_are_a_positive_width_and_height() {
    assert_eq!(parse_window_size("1920x1080"), Ok((1920, 1080)));
    assert_eq!(parse_window_size(" 2560 X 1440 "), Ok((2560, 1440)));
    assert!(parse_window_size("1920").is_err());
    assert!(parse_window_size("1920,1080").is_err());
    assert!(parse_window_size("0x1080").is_err());
    assert!(parse_window_size("1920x-1080").is_err());
}

#[test]
fn map_pack_flags_preserve_selection_order_and_do_not_select_by_default() {
    let options =
        Arguments::try_parse_from(["eq-client", "--map-pack", "Zoom", "--map-pack", "Atlas.2"])
            .unwrap();
    assert_eq!(options.map_pack, ["Zoom", "Atlas.2"]);
    assert_eq!(
        Arguments::try_parse_from(["eq-client"]).unwrap().map_pack,
        Vec::<String>::new()
    );
}

#[test]
fn graphics_startup_preserves_texture_order_separately_from_maps_and_ui() {
    let config = |arguments| {
        super::viewer_config(
            arguments,
            None,
            (
                "installation".into(),
                eq_client_assets::LayoutInForce::default(),
                None,
            ),
            (None, None),
            (false, super::DisplaySnapshot::default()),
            Vec::new(),
        )
    };
    let defaults = config(Arguments::try_parse_from(["eq-client"]).unwrap());
    assert_eq!(defaults.graphics_packs, Vec::<String>::new());
    let options = Arguments::try_parse_from([
        "eq-client",
        "--graphics-pack",
        "World.2",
        "--map-pack",
        "Atlas",
        "--ui-skin",
        "velious",
        "--graphics-pack",
        "Armor",
    ])
    .unwrap();
    let selected = config(options);
    assert_eq!(selected.graphics_packs, ["World.2", "Armor"]);
    assert_eq!(selected.map_packs, ["Atlas"]);
    assert_eq!(selected.ui_skin.as_deref(), Some("velious"));
}

fn write_overlapping_packs(root: &Path) {
    use std::fs;
    for (id, red) in [("One", 31_u8), ("Two", 72)] {
        let map = root.join("maps/packs").join(id);
        let graphics = root.join("graphics/packs").join(id);
        fs::create_dir_all(&map).unwrap();
        fs::create_dir_all(&graphics).unwrap();
        fs::write(map.join("lake_9.txt"), id).unwrap();
        // Single uncompressed 24-bit BMP pixel, with row padding.
        let mut bmp = [0_u8; 58];
        bmp[..2].copy_from_slice(b"BM");
        for (offset, byte) in [
            (2, 58),
            (10, 54),
            (14, 40),
            (18, 1),
            (22, 1),
            (26, 1),
            (28, 24),
            (56, red),
        ] {
            bmp[offset] = byte;
        }
        fs::write(graphics.join("wall.bmp"), bmp).unwrap();
    }
}

#[test]
fn startup_restores_pack_orders_before_reading_overlapping_layers_and_textures() {
    use eq_client_assets::{
        graphics_packs::GraphicsPacks, maps::read_pack_layers, pack_paths::PackKind,
    };
    use eq_client_render::packs::save;
    use std::{fs, io};

    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    let scratch = (0..)
        .find_map(|n| {
            let path = std::env::temp_dir().join(format!("ma-startup-{}-{n}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => Some(Scratch(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => None,
                Err(e) => panic!("{e}"),
            }
        })
        .unwrap();
    let root = scratch.0.join("installation");
    let settings = scratch.0.join("settings");
    write_overlapping_packs(&root);
    let start = |flags: &[&str]| {
        let mut args =
            Arguments::try_parse_from(["eq-client"].into_iter().chain(flags.iter().copied()))
                .unwrap();
        args.eq_dir = Some(root.clone());
        let (path, _) = super::eq_directory(&mut args, Some(&settings), None, Mode::Offline);
        super::viewer_config(
            args,
            None,
            (
                path,
                eq_client_assets::LayoutInForce::default(),
                Some(settings.clone()),
            ),
            (None, None),
            (false, super::DisplaySnapshot::default()),
            Vec::new(),
        )
    };
    let initial = start(&[]);
    assert!(initial.map_packs.is_empty() && initial.graphics_packs.is_empty());
    save(
        &settings,
        &root,
        PackKind::Maps,
        &["Two".into(), "One".into()],
    )
    .unwrap();
    save(
        &settings,
        &root,
        PackKind::Graphics,
        &["One".into(), "Two".into()],
    )
    .unwrap();
    let inspect = |flags: &[&str], maps: &[&str], pixel| {
        let selected = start(flags);
        let ids: Vec<_> = selected.map_packs.iter().map(String::as_str).collect();
        let layers = read_pack_layers(&root, "lake", &ids).unwrap();
        assert!(
            layers
                .iter()
                .all(|layer| layer.number.as_deref() == Some("9"))
        );
        assert_eq!(
            layers
                .iter()
                .map(|layer| layer.text.as_str())
                .collect::<Vec<_>>(),
            maps
        );
        let textures = GraphicsPacks::open(&root, &selected.graphics_packs).unwrap();
        assert_eq!(
            textures.loose_texture("wall.bmp").unwrap().unwrap().rgba8[0],
            pixel
        );
    };
    inspect(&[], &["Two", "One"], 72);
    inspect(
        &["--map-pack", "One", "--map-pack", "Two"],
        &["One", "Two"],
        72,
    );
    inspect(
        &["--graphics-pack", "Two", "--graphics-pack", "One"],
        &["Two", "One"],
        31,
    );
    inspect(&[], &["Two", "One"], 72);
}

#[test]
fn a_run_uses_the_installation_it_starts_in() {
    let root = std::env::temp_dir().join(format!("ma-installation-{}", std::process::id()));
    let folder = |name: &str, files: &[&str]| {
        let folder = root.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        for file in files {
            std::fs::write(folder.join(file), "").unwrap();
        }
        folder
    };
    let game = folder("game", &["Global_chr.s3d", "spells_us.txt"]);
    let old = folder("old", &["global_chr.s3d", "spells_us.txt"]);
    let mac = folder("mac", &["global_chr.s3d", "eqmac.exe"]);
    // P99's own files, unpacked beside the installation instead of into it.
    let patch = folder("patch", &["global4_chr.s3d", "spells_us.txt"]);
    let missing = root.join("missing");
    let choose = |named: Option<&super::PathBuf>, current: &Path, saved: &Path, needed| {
        super::choose_installation(named.cloned(), Some(current), Some(saved), needed)
    };
    let found = [
        choose(None, &game, &old, None),
        // One named for the run is used as it stands, for the reading that
        // follows to say what it lacks.
        choose(Some(&missing), &game, &old, None),
        choose(None, &patch, &old, None),
        choose(None, &patch, &missing, None),
        // `--online` passes over the other client's folder; a run that opens
        // the login screen does not.
        choose(None, &mac, &old, Some(InstalledClient::Titanium)),
        choose(None, &mac, &old, None),
    ];
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(
        found,
        [
            Some((game, true)),
            Some((missing, false)),
            Some((old.clone(), false)),
            None,
            Some((old, false)),
            Some((mac, true)),
        ]
    );
}

#[test]
fn the_login_scene_demo_opens_the_login_screen_without_a_server() {
    let demo = "--demo-login-scene";
    let script = Program::parse("wait(1)", Path::new(".")).unwrap();
    let picture = ["eq-client", "--screenshot", "login.png"];
    let args = Arguments::try_parse_from(picture.into_iter().chain([demo])).unwrap();
    assert_eq!(mode(&args, None), Ok(Mode::Login));
    assert_eq!(mode(&args, Some(&script)), Ok(Mode::Login));
    assert_eq!(args.demo_login_scene, Some(0));
    let args = Arguments::try_parse_from(["eq-client", demo, "1"]).unwrap();
    assert_eq!(args.demo_login_scene, Some(1));
    assert!(Arguments::try_parse_from(["eq-client", demo, "200"]).is_err());
    // Without it such a run still opens the offline viewer.
    let args = Arguments::try_parse_from(picture).unwrap();
    assert_eq!(mode(&args, None), Ok(Mode::Offline));
    for other in ["--online", "--offline", "--demo-player", "--demo-weather"] {
        assert!(
            Arguments::try_parse_from(["eq-client", demo, other]).is_err(),
            "{other}"
        );
    }
}
