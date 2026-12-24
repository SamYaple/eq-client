use super::*;
use eq_network::client::ServerProtocol;

/// A first run's presets, with the stock emulator servers' login
/// servers named, as a player names them in the file.
fn hosted() -> Presets {
    let mut presets = Presets::seeded(&Endpoint::default());
    for preset in &mut presets.list {
        preset.host.get_or_insert_with(|| "127.0.0.1".into());
    }
    presets
}

#[test]
fn each_server_type_installs_its_wire_generations_client() {
    for (protocol, client) in [
        (ServerProtocol::Project1999, InstalledClient::Titanium),
        (ServerProtocol::EqEmu, InstalledClient::Titanium),
        (ServerProtocol::Quarm, InstalledClient::EqMac),
        (ServerProtocol::Takp, InstalledClient::EqMac),
        (ServerProtocol::EqEmuRof2, InstalledClient::Rof2),
    ] {
        assert_eq!(installed_client(protocol), client, "{protocol:?}");
    }
    assert_eq!(
        crate::generations::client_name(InstalledClient::Rof2),
        "RoF2 client"
    );
}

#[test]
fn the_installation_lines_name_the_two_generations_as_before() {
    let root = std::env::temp_dir().join(format!("installation-lines-{}", std::process::id()));
    let folder = |name: &str, files: &[&str]| {
        let folder = root.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        for file in files {
            std::fs::write(folder.join(file), b"").unwrap();
        }
        folder
    };
    let mac = folder("mac", &["eqmac.exe"]);
    let both = folder("both", &["spells_us.txt", "eqmac.exe"]);
    let neither = folder("neither", &["eqhost.txt"]);
    let lines = [
        installation_check(&mac, InstalledClient::Titanium),
        installation_check(&both, InstalledClient::Titanium),
        installation_check(&neither, InstalledClient::EqMac),
        installation_check(&mac, InstalledClient::EqMac),
    ];
    std::fs::remove_dir_all(&root).unwrap();
    let (mac, both, neither) = (mac.display(), both.display(), neither.display());
    assert_eq!(
        lines,
        [
            Err(format!(
                "{mac} holds the TAKP client installation, but this server needs the \
                     Titanium's: start the client from the Titanium folder"
            )),
            Ok(Some(format!(
                "{both} has files of both the Titanium and the TAKP client; reading it \
                     as the Titanium's"
            ))),
            Ok(Some(format!(
                "{neither} has none of the files that mark a Titanium or TAKP client \
                     installation; reading it as the TAKP client's"
            ))),
            Ok(None),
        ]
    );
}

fn launcher(installation: Installation) -> Launcher {
    let mut presets = hosted();
    presets.list[3].installation = Some(PathBuf::from("C:/TAKP"));
    let launch = Launch {
        preset: 2,
        named: true,
        endpoint: Endpoint {
            protocol: None,
            host: Some("192.168.1.20".into()),
            port: None,
        },
        server: "Example World".into(),
        character: String::new(),
    };
    run(presets, installation, launch)
}

fn run(presets: Presets, installation: Installation, launch: Launch) -> Launcher {
    Launcher::new(
        presets,
        None,
        installation,
        SessionOptions {
            install: installation_directory(),
            zone_layout: eq_client_assets::LayoutInForce::default(),
            settings: None,
            display: eq_client_core::machine::DisplaySnapshot::default(),
            seconds: None,
            local_only: false,
            auto_eat: eq_client_core::food::AutoEat::default(),
        },
        (launch, Vec::new()),
    )
}

fn installation_directory() -> PathBuf {
    PathBuf::from("C:/EverQuest")
}

fn titanium() -> Installation {
    Installation {
        directory: installation_directory(),
        client: InstalledClient::Titanium,
        started_in: false,
    }
}

#[test]
fn only_the_preset_at_the_official_clients_login_server_starts_from_its_account() {
    let directory = std::env::temp_dir().join(format!("eq-client-logins-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("eqhost.txt"),
        "[LoginServer]\nHost=localhost:5998\n",
    )
    .unwrap();
    std::fs::write(
        directory.join("eqlsPlayerData.ini"),
        "[MISC]\nLastServerName=ExampleWorld\n[PLAYER]\nUsername=example\n",
    )
    .unwrap();
    let installation = || Installation {
        directory: directory.clone(),
        client: InstalledClient::Titanium,
        started_in: false,
    };
    let mut unnamed = launcher(installation());
    unnamed.presets.list[2].host = None;
    let unnamed = unnamed.servers();
    let launcher = launcher(installation());
    let offered = launcher.servers();
    std::fs::remove_dir_all(&directory).unwrap();
    // Local EQEmu, named at 127.0.0.1:5998, is where the official client
    // logs in.
    assert_eq!(offered[2].account, "example");
    assert_eq!(offered[2].world.as_deref(), Some("ExampleWorld"));
    // Naming no login server, it is at none, whatever listens there.
    assert_eq!(
        (unnamed[2].account.as_str(), unnamed[2].world.as_deref()),
        ("", None)
    );
    // P99 is another login server, whatever the official client used.
    assert_eq!(
        (offered[0].account.as_str(), offered[0].world.as_deref()),
        ("", None)
    );
    let preset = |host: &str, port| {
        let mut preset = Preset::new("Example", ServerProtocol::EqEmu);
        preset.host = Some(host.into());
        preset.port = port;
        preset
    };
    assert!(same_login_server("LOCALHOST", &preset("127.0.0.1", 5998)));
    assert!(same_login_server(
        " 10.0.0.5:5999 ",
        &preset("10.0.0.5", 5999)
    ));
    assert!(!same_login_server(
        "10.0.0.5:5998",
        &preset("10.0.0.5", 5999)
    ));
    assert!(!same_login_server("10.0.0.6", &preset("10.0.0.5", 5998)));
}

#[test]
fn presets_of_this_installations_client_log_in_here_and_others_open_their_own() {
    let launcher = launcher(titanium());
    let availability: Vec<_> = launcher
        .presets
        .list
        .iter()
        .enumerate()
        .map(|(index, preset)| launcher.availability(index, preset))
        .collect();
    assert_eq!(availability[0], Availability::Here);
    assert!(matches!(availability[1], Availability::Unavailable(_)));
    assert_eq!(availability[2], Availability::Here);
    assert_eq!(availability[3], Availability::Reopens("C:/TAKP".into()));
    assert_eq!(
        installed_client(ServerProtocol::Quarm),
        InstalledClient::EqMac
    );
}

#[test]
fn a_client_started_in_an_installation_plays_its_presets_there() {
    // The P99 and EQEmu presets still name the folder the player has left.
    let offered = |started_in| {
        let mut launcher = launcher(Installation {
            started_in,
            ..titanium()
        });
        for index in [0, 2] {
            launcher.presets.list[index].installation = Some("D:/Old".into());
        }
        [0, 2, 3].map(|index| launcher.availability(index, &launcher.presets.list[index]))
    };
    let elsewhere = |folder: &str| Availability::Reopens(folder.into());
    let takp = elsewhere("C:/TAKP");
    assert_eq!(
        offered(true),
        [Availability::Here, Availability::Here, takp.clone()]
    );
    // A run whose folder was named for it leaves each preset its own.
    assert_eq!(
        offered(false),
        [elsewhere("D:/Old"), elsewhere("D:/Old"), takp]
    );
}

#[test]
fn a_login_screens_installation_holds_the_client_of_the_presets_naming_it() {
    let mut presets = Presets::seeded(&Endpoint::default());
    presets.list[2].installation = Some(installation_directory());
    presets.list[3].installation = Some(PathBuf::from("C:/TAKP"));
    let at = |presets: &Presets, launch, directory: &str| {
        client_at(presets, launch, Path::new(directory))
    };
    // Whichever preset the run begins on.
    assert_eq!(at(&presets, 3, "C:/EverQuest"), InstalledClient::Titanium);
    assert_eq!(at(&presets, 2, "C:/TAKP"), InstalledClient::EqMac);
    assert_eq!(at(&presets, 3, "C:/TAKP"), InstalledClient::EqMac);
    // One no preset names is taken to be Titanium's, even begun on TAKP.
    assert_eq!(at(&presets, 3, "D:/Elsewhere"), InstalledClient::Titanium);
    // Named for both clients, the launch's own preset decides, else the
    // first in the file.
    presets.list[1].installation = Some(installation_directory());
    assert_eq!(at(&presets, 1, "C:/EverQuest"), InstalledClient::EqMac);
    assert_eq!(at(&presets, 2, "C:/EverQuest"), InstalledClient::Titanium);
    assert_eq!(at(&presets, 0, "C:/EverQuest"), InstalledClient::EqMac);
}

#[test]
fn a_titanium_run_begun_on_takp_logs_in_there_only_by_opening_its_installation() {
    // A run on a Titanium installation that begins on Local TAKP, the
    // last played, which names no installation of its own yet.
    let mut presets = hosted();
    presets.last = Some("Local TAKP".into());
    let begun = |presets: &Presets| {
        let installation = Installation {
            directory: installation_directory(),
            client: client_at(presets, 3, &installation_directory()),
            started_in: false,
        };
        let launch = Launch {
            preset: 3,
            ..Launch::default()
        };
        run(presets.clone(), installation, launch)
    };
    let mut launcher = begun(&presets);
    assert_eq!(launcher.installation.client, InstalledClient::Titanium);
    let offered = launcher.servers();
    let Availability::Unavailable(reason) = &offered[3].availability else {
        panic!("{:?}", offered[3].availability);
    };
    // The hover names this run's folder and how it is read, and which
    // preset names that folder, where one does.
    assert!(reason.contains("this run's, C:/EverQuest, is read as Titanium's. Start"));
    assert!(launcher.connect(3, "someone", "secret").is_err());
    assert_eq!(offered[2].availability, Availability::Here);
    let mut named = presets.clone();
    named.name_installation(2, &installation_directory());
    let offered = begun(&named).servers();
    let Availability::Unavailable(reason) = &offered[3].availability else {
        panic!("{:?}", offered[3].availability);
    };
    assert!(reason.contains("is read as Titanium's, as Local EQEmu names it."));
    // Once it names its own, Connect opens the client again there.
    presets.name_installation(3, Path::new("D:/TAKP"));
    let launcher = begun(&presets);
    assert_eq!(
        launcher.servers()[3].availability,
        Availability::Reopens("D:/TAKP".into())
    );
}

#[test]
fn only_the_launchs_preset_takes_its_login_server_world_and_character() {
    let launcher = launcher(titanium());
    let chosen = launcher.login(2, "someone", "secret").unwrap();
    assert_eq!(
        (chosen.host.as_str(), chosen.port, chosen.server.as_str()),
        ("192.168.1.20", 5998, "Example World")
    );
    assert_eq!(chosen.password.as_str(), "secret");
    let other = launcher.login(0, "someone", "secret").unwrap();
    assert_eq!(
        (other.host.as_str(), other.server.as_str()),
        ("login.eqemulator.net", "")
    );
}

#[test]
fn a_script_logs_in_on_p99_only_where_the_launch_names_it() {
    let presets = hosted();
    let begun = |preset, named| Launch {
        preset,
        named,
        ..Launch::default()
    };
    // Nothing named: the login screen starts on P99, for a player alone. A
    // script's login step is refused before it reads any account.
    let refused = begun(0, false).takes_script(&presets, 0).unwrap_err();
    assert!(refused.contains("--preset \"Project 1999\" or EQ_PROTOCOL=p99"));
    let launcher = run(presets.clone(), titanium(), begun(0, false));
    assert_eq!(launcher.scripted(0).unwrap_err(), refused);
    assert!(launcher.login(0, "someone", "secret").is_ok());
    // Named, or another server type's: as before.
    assert_eq!(begun(0, true).takes_script(&presets, 0), Ok(()));
    assert_eq!(begun(2, false).takes_script(&presets, 2), Ok(()));
    // Naming one login server does not name P99.
    assert!(begun(2, true).takes_script(&presets, 0).is_err());
}

#[test]
fn a_preset_naming_no_login_server_logs_in_nowhere_unless_the_launch_names_one() {
    // A first run's presets, begun on P99: the stock emulator servers'
    // name no login server.
    let mut launcher = run(
        Presets::seeded(&Endpoint::default()),
        titanium(),
        Launch::default(),
    );
    launcher.directory = Some(PathBuf::from("D:/settings"));
    let offered = launcher.servers();
    for server in &offered[2..] {
        let Availability::Unavailable(reason) = &server.availability else {
            panic!("{:?}", server.availability);
        };
        // The hover says where to name one, in the file or by a launch.
        assert!(reason.starts_with("Names no login server yet: set its host in D:/settings"));
        assert!(reason.ends_with(&format!(
            "or launch with --preset \"{}\" and EQ_LOGIN_HOST",
            server.name
        )));
    }
    // Connect, and an --online launch, log in nowhere and say why.
    let Err(refused) = launcher.connect(2, "someone", "secret") else {
        panic!("a preset naming no login server connected");
    };
    assert!(refused.starts_with("Names no login server yet"));
    assert!(
        launcher
            .login(3, "someone", "secret")
            .is_err_and(|reason| reason.starts_with("Names no login server yet"))
    );
    // A launch naming a host logs its own preset in there, for this run
    // alone: the file still names none.
    let launch = Launch {
        preset: 2,
        endpoint: Endpoint {
            protocol: None,
            host: Some("192.168.1.20".into()),
            port: None,
        },
        ..Launch::default()
    };
    let launcher = run(Presets::seeded(&Endpoint::default()), titanium(), launch);
    let offered = launcher.servers();
    assert_eq!(offered[2].availability, Availability::Here);
    assert!(matches!(
        offered[3].availability,
        Availability::Unavailable(_)
    ));
    assert!(
        launcher
            .login(2, "someone", "secret")
            .is_ok_and(|login| login.host == "192.168.1.20")
    );
    assert_eq!(launcher.presets.list[2].host, None);
}

#[test]
fn a_preset_remembers_the_account_world_and_installation_it_played_with() {
    let mut launcher = launcher(titanium());
    launcher.played(2, "someone", Some("Example World"));
    let preset = &launcher.presets.list[2];
    assert_eq!(preset.account.as_deref(), Some("someone"));
    assert_eq!(preset.world.as_deref(), Some("Example World"));
    assert_eq!(
        preset.installation.as_deref(),
        Some(Path::new("C:/EverQuest"))
    );
    assert_eq!(launcher.presets.last.as_deref(), Some("Local EQEmu"));
    let offered = launcher.servers();
    assert_eq!(offered[2].account, "someone");
    assert_eq!(offered[2].world.as_deref(), Some("Example World"));
    // A world chosen for the character list alone keeps the last one.
    launcher.played(2, "someone", None);
    assert_eq!(
        launcher.presets.list[2].world.as_deref(),
        Some("Example World")
    );
}

#[test]
fn opening_again_drops_what_belonged_to_this_runs_preset() {
    let arguments: Vec<OsString> = [
        "--preset",
        "Local EQEmu",
        "--eq-dir=C:/EverQuest",
        "--server",
        "Example World",
        "--debug-overlay",
        "--settings-dir",
        "D:/settings",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    let reopened = reopen_arguments(&arguments, "Local TAKP", Path::new("C:/TAKP"));
    assert_eq!(
        reopened,
        [
            "--debug-overlay",
            "--settings-dir",
            "D:/settings",
            "--preset",
            "Local TAKP",
            "--eq-dir",
            "C:/TAKP"
        ]
        .map(OsString::from)
    );
}
