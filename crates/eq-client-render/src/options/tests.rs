use crate::controls_base::Interaction;
use crate::profile_files::CharacterProfile;
use eq_client_core::food::{AutoEat, FoodCommand};
use eq_client_core::movement::MotionCommand;
use eq_client_core::options::Options;
use eq_client_core::settings::SettingCommand;
use eq_client_core::stamp::Stamp;
use eq_client_core::stamp::Stamped;
#[test]
fn a_forced_setting_stays_on_over_a_saved_choice() {
    use eq_client_core::qol::Fix;
    let mut saved = Options::default();
    saved.qol.set(Fix::BetterWater, false);
    saved.qol.set(Fix::RichLighting, false);
    saved.qol.set(Fix::ShowFps, false);
    let state = OptionsState::new(&Options::default()).forcing(&[
        Fix::BetterWater,
        Fix::RichLighting,
        Fix::ShowFps,
    ]);
    assert!(state.options.qol.on(Fix::BetterWater));
    let read = state.read(&saved.text());
    assert!(read.qol.on(Fix::BetterWater));
    assert!(read.qol.on(Fix::RichLighting));
    assert!(read.qol.on(Fix::ShowFps));
    // Nothing forced: the saved choice stands.
    let plain = OptionsState::new(&Options::default());
    assert!(!plain.read(&saved.text()).qol.on(Fix::BetterWater));
    assert!(!plain.read(&saved.text()).qol.on(Fix::ShowFps));
}

use super::*;
use crate::online::{OnlineState, testing};

fn app(directory: &std::path::Path) -> App {
    let mut app = crate::testing::app();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .settings_directory = Some(directory.to_owned());
    app.insert_resource(OptionsState::new(&Options::default()).kept_in(Some(directory)))
        .add_systems(
            Update,
            (crate::profile_files::follow, toggle, persist).chain(),
        );
    app
}

fn enter(app: &mut App, session_id: u64, name: &str) {
    let mut online = OnlineState::new(true);
    testing::news(
        &mut online,
        [eq_client_core::WorldEvent::WorldName {
            short_name: "ExampleWorld".into(),
        }],
    );
    let mut player = testing::player(7);
    player.name = name.into();
    testing::admit(&mut online, session_id, player);
    app.insert_resource(online);
}

#[test]
fn forced_launch_choices_never_leak_into_shared_or_character_files() {
    use eq_client_core::{options::Level, qol::Fix};
    let directory = std::env::temp_dir().join(format!(
        "eq-client-forced-options-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&directory).unwrap();
    let mut saved = Options::default();
    // Exercise every forceable setting, including saved-on choices.
    let forced: Vec<_> = Fix::settings().collect();
    for (index, fix) in forced.iter().enumerate() {
        saved.qol.set(*fix, index % 2 == 0);
    }
    std::fs::write(directory.join("options.txt"), saved.text()).unwrap();
    let mut app = app(&directory);
    app.insert_resource(OptionsState::new(&Options::default()).forcing(&forced));
    app.update();
    assert!(
        forced
            .iter()
            .all(|fix| app.world().resource::<OptionsState>().options.qol.on(*fix))
    );
    for (session, name) in [(1, "Example"), (2, "Another")] {
        enter(&mut app, session, name);
        app.update();
        {
            let mut state = app.world_mut().resource_mut::<OptionsState>();
            state.options.wheel_zoom = false;
            state.options.set_level(Level::CombatTextIncomingBlue, 77);
        }
        app.update();
        let path = directory.join(format!("options-ExampleWorld-{name}.txt"));
        let read = Options::read(&std::fs::read_to_string(&path).unwrap(), Options::default());
        assert_eq!(read.qol, saved.qol.without_dangerous());
        assert!(!read.wheel_zoom);
        assert_eq!(read.combat_text_incoming[2], 77);
        let mut restarted = self::app(&directory);
        enter(&mut restarted, session + 10, name);
        restarted.update();
        assert_eq!(restarted.world().resource::<OptionsState>().options, read);
        std::fs::remove_file(path).unwrap();
    }
    assert_eq!(
        Options::read(
            &std::fs::read_to_string(directory.join("options.txt")).unwrap(),
            Options::default()
        )
        .qol,
        saved.qol
    );
    std::fs::remove_file(directory.join("options.txt")).unwrap();
    std::fs::remove_dir(directory).unwrap();
}

#[test]
fn a_new_character_takes_over_the_shared_options_but_no_dangerous_choice() {
    use eq_client_core::{options::Level, qol::Fix};
    let directory = crate::profile_files::Scratch::new();
    let mut shared = Options::default();
    for fix in Fix::settings() {
        shared.qol.set(fix, true);
    }
    shared.set_level(Level::RunSpeed, 120);
    let text = shared.text() + "later_dangerous_choice = true\n";
    std::fs::write(directory.0.join("options.txt"), &text).unwrap();
    // One who chose these before keeps them all.
    let own = directory.0.join("options-ExampleWorld-Example.txt");
    std::fs::write(&own, &text).unwrap();
    let mut app = app(&directory.0);
    // At the login screen, where nobody plays yet, the shared ones hold.
    app.update();
    assert_eq!(app.world().resource::<OptionsState>().options, shared);
    let safe = Options {
        qol: shared.qol.without_dangerous(),
        ..shared
    };
    assert_ne!(safe, shared);
    for (session, name, expected) in [(1, "Example", shared), (2, "Another", safe)] {
        enter(&mut app, session, name);
        let profile = crate::profile_files::playing(app.world().resource::<OnlineState>().world());
        let state = app.world().resource::<OptionsState>();
        assert_eq!(state.of(profile.as_ref()), expected, "{name} before");
        app.update();
        let mut state = app.world_mut().resource_mut::<OptionsState>();
        assert_eq!(state.options, expected, "{name}");
        state.options.invert_y = !state.options.invert_y;
        app.update();
        let file = directory.0.join(format!("options-ExampleWorld-{name}.txt"));
        let saved = std::fs::read_to_string(file).unwrap();
        assert_eq!(saved.contains("later_dangerous_choice"), expected == shared);
        let read = Options::read(&saved, Options::default());
        assert_eq!(read.qol, expected.qol, "{name} saved");
    }
    // The shared file itself is nobody's to change by entering.
    let after = std::fs::read_to_string(directory.0.join("options.txt")).unwrap();
    assert_eq!(after, text);
}

#[test]
fn fastdrop_modes_survive_the_saved_character_options_and_restart() {
    use eq_client_core::options::NoSafeDrop;
    let directory = std::env::temp_dir().join(format!(
        "eq-client-fastdrop-restart-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    assert!(!directory.exists());
    let mut app = app(&directory);
    app.add_systems(Update, crate::fastdrop::answers.before(persist));
    enter(&mut app, 1, "Example");
    app.update();
    for (command, mode) in [
        ("/fastdrop on", NoSafeDrop::Fast),
        ("/fastdrop never", NoSafeDrop::Never),
        ("/fastdrop off", NoSafeDrop::Ask),
    ] {
        assert_eq!(
            crate::chat::commands::testing::request_in(&mut app, command),
            Some(Ok(()))
        );
        app.update();
        let saved =
            std::fs::read_to_string(directory.join("options-ExampleWorld-Example.txt")).unwrap();
        assert!(saved.contains(&format!("NoSafeDrop = {}\n", mode.saved())));
        let mut restarted = self::app(&directory);
        enter(&mut restarted, 2, "Example");
        restarted.update();
        assert_eq!(
            restarted
                .world()
                .resource::<OptionsState>()
                .options
                .no_safe_drop,
            mode
        );
    }
    std::fs::remove_file(directory.join("options-ExampleWorld-Example.txt")).unwrap();
    std::fs::remove_dir(directory).unwrap();
}

#[test]
fn each_character_keeps_their_own_options() {
    use eq_client_core::options::Level;

    let directory = std::env::temp_dir().join(format!(
        "eq-client-options-{}-{}",
        std::process::id(),
        line!()
    ));
    let _ = std::fs::remove_dir_all(&directory);
    let mut app = app(&directory);
    enter(&mut app, 1, "Example");
    app.update();
    assert!(app.world().resource::<OptionsState>().options.wheel_zoom);
    // Nothing is written until the player changes something.
    assert!(std::fs::read_dir(&directory).is_err());
    let checkbox = app
        .world_mut()
        .spawn((Interaction::None, OptionCheckbox(Toggle::WheelZoom)))
        .id();
    crate::clicks::testing::click(&mut app, checkbox);
    assert!(!app.world().resource::<OptionsState>().options.wheel_zoom);
    app.world_mut()
        .resource_mut::<OptionsState>()
        .options
        .set_level(Level::RunSpeed, 120);
    app.update();
    let file = directory.join("options-ExampleWorld-Example.txt");
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(saved.contains("wheel_zoom = false"));
    assert!(saved.contains("run_boost = 120"));
    // Another character starts from the defaults again.
    app.world_mut().despawn(checkbox);
    enter(&mut app, 2, "Another");
    app.update();
    assert!(app.world().resource::<OptionsState>().options.wheel_zoom);
    assert_eq!(
        app.world()
            .resource::<OptionsState>()
            .options
            .level(Level::RunSpeed),
        100
    );
    let mut restarted = self::app(&directory);
    enter(&mut restarted, 1, "Example");
    restarted.update();
    let restored = &restarted.world().resource::<OptionsState>().options;
    assert!(!restored.wheel_zoom);
    assert_eq!(restored.level(Level::RunSpeed), 120);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn a_character_just_admitted_draws_by_their_own_luclin_choice() {
    let directory = std::env::temp_dir().join(format!(
        "eq-client-options-{}-{}",
        std::process::id(),
        line!()
    ));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("options-ExampleWorld-Another.txt"),
        "# eq-client options v1\nluclin_models = HUM\n",
    )
    .unwrap();
    let mut app = app(&directory);
    enter(&mut app, 1, "Example");
    app.update();
    let mut human = eq_client_core::player_models::LuclinModels::NONE;
    human.set(1, 0, Some(true));
    let chosen = |app: &App| {
        crate::online::own_luclin_models(
            app.world().resource::<OnlineState>().world(),
            Some(app.world().resource::<OptionsState>()),
        )
    };
    assert_eq!(
        chosen(&app),
        eq_client_core::player_models::LuclinModels::NONE
    );
    // The next character is admitted before their options load: their
    // own file's choice counts, not the one still in effect.
    enter(&mut app, 2, "Another");
    assert_eq!(
        app.world().resource::<OptionsState>().options.luclin_models,
        eq_client_core::player_models::LuclinModels::NONE
    );
    assert_eq!(chosen(&app), human);
    app.update();
    assert_eq!(chosen(&app), human);
    // A change not yet written counts for the character playing.
    app.world_mut()
        .resource_mut::<OptionsState>()
        .options
        .luclin_models = eq_client_core::player_models::LuclinModels::NONE;
    assert_eq!(
        chosen(&app),
        eq_client_core::player_models::LuclinModels::NONE
    );
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn a_character_admitted_before_the_first_frame_plays_by_their_own_options() {
    use eq_client_core::{player_models::LuclinModels, qol::Fix};
    let directory = std::env::temp_dir().join(format!(
        "eq-client-options-{}-{}",
        std::process::id(),
        line!()
    ));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    let mut human = LuclinModels::NONE;
    human.set(1, 0, Some(true));
    let mut saved = Options {
        luclin_models: human,
        ..Options::default()
    };
    saved.qol.set(Fix::RevampedZones, true);
    std::fs::write(
        directory.join("options-ExampleWorld-Example.txt"),
        saved.text(),
    )
    .unwrap();
    // A session the launch began can admit the character while the client
    // still starts, before any options loaded.
    let mut app = app(&directory);
    enter(&mut app, 1, "Example");
    let own = |app: &App| {
        let options = app.world().resource::<OptionsState>();
        let playing = crate::profile_files::playing(app.world().resource::<OnlineState>().world());
        let own = options.of(playing.as_ref());
        (own.luclin_models, own.qol.on(Fix::RevampedZones))
    };
    assert_eq!(own(&app), (human, true));
    app.update();
    assert_eq!(own(&app), (human, true));
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn a_new_characters_choices_load_before_the_worker_is_told() {
    use eq_client_core::{ClientCommand, qol::Fix};
    let directory = std::env::temp_dir().join(format!(
        "eq-client-qol-profile-{}-{}",
        std::process::id(),
        line!()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let mut saved = Options::default();
    saved.qol.set(Fix::Fly, true);
    saved.qol.set(Fix::AutoLoot, true);
    std::fs::write(
        directory.join("options-ExampleWorld-Example.txt"),
        saved.text(),
    )
    .unwrap();
    let (sender, receiver) = std::sync::mpsc::sync_channel(8);
    let mut app = app(&directory);
    app.insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .add_systems(Update, tell_choices.after(persist));
    enter(&mut app, 1, "Example");
    app.update();
    assert!(receiver.try_iter().any(|command| matches!(command, ClientCommand::Motion(Stamped { command: MotionCommand::Options { options, .. }, .. }) if options.fly)));
    enter(&mut app, 2, "Another");
    app.update();
    let commands: Vec<_> = receiver.try_iter().collect();
    let options = &app.world().resource::<OptionsState>().options;
    assert!(!options.qol.on(Fix::Fly));
    assert!(!options.qol.on(Fix::AutoLoot));
    // A new admission already starts with the defaults.
    assert!(!commands.iter().any(|command| matches!(
        command,
        ClientCommand::Motion(Stamped {
            command: MotionCommand::Options { .. },
            ..
        })
    )));
    let _ = std::fs::remove_dir_all(directory);
}

/// The admission and the meal choice of the next command sent: a
/// stamp's time is the moment it was told, so it is not compared.
fn meal(rx: &std::sync::mpsc::Receiver<eq_client_core::ClientCommand>) -> (u64, AutoEat) {
    let eq_client_core::ClientCommand::Food(Stamped {
        stamp,
        command: FoodCommand::AutoEat { auto_eat },
    }) = rx.try_recv().unwrap()
    else {
        panic!("expected a meal choice");
    };
    (stamp.session_id, auto_eat)
}

fn meal_admission(app: &mut App, session_id: u64, meals: bool) {
    use eq_client_core::{Capability, WorldEvent};
    let mut online = OnlineState::new(true);
    let mut capabilities = vec![Capability::Inventory];
    if meals {
        capabilities.push(Capability::Meals);
    }
    testing::news(
        &mut online,
        [WorldEvent::Entered {
            capabilities,
            choices: Vec::new(),
            session_id,
            zone: "qeytoqrg".into(),
            player: Box::new(testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    testing::connect(&mut online, true);
    app.insert_resource(online);
}

#[test]
fn meal_preferences_wait_for_support_and_survive_admission_changes() {
    use eq_client_core::qol::Fix;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let mut app = crate::testing::app();
    let mut options = Options::default();
    options.set(Toggle::Qol(Fix::SkipModifiedFood), false);
    let saved = options.text();
    app.insert_resource(OptionsState::new(&options))
        .insert_resource(crate::outbox::Outbox::new(Some(tx)))
        .add_systems(Update, tell_session);
    meal_admission(&mut app, 1, false);
    for _ in 0..2 {
        app.update();
    }
    assert!(rx.try_recv().is_err());
    let state = app.world().resource::<OptionsState>();
    assert_eq!(state.told_auto_eat(), None);
    assert_eq!(state.options.text(), saved);
    assert_eq!(
        Options::read(&saved, Options::default()).auto_eat(),
        AutoEat::Anything
    );
    meal_admission(&mut app, 2, true);
    app.update();
    assert_eq!(meal(&rx), (2, AutoEat::Anything));
    app.update();
    assert!(
        rx.try_recv().is_err(),
        "one update per admission and setting"
    );
    app.world_mut()
        .resource_mut::<OptionsState>()
        .options
        .set(Toggle::Qol(Fix::SkipModifiedFood), true);
    app.update();
    assert_eq!(meal(&rx), (2, AutoEat::Plain));
    meal_admission(&mut app, 3, false);
    app.update();
    assert!(rx.try_recv().is_err());
    assert_eq!(
        app.world().resource::<OptionsState>().options.auto_eat(),
        AutoEat::Plain
    );
}

#[test]
fn a_full_queue_retries_the_current_meal_preference() {
    use eq_client_core::ClientCommand;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let mut app = crate::testing::app();
    app.insert_resource(OptionsState::default())
        .insert_resource(crate::outbox::Outbox::new(Some(tx)))
        .add_systems(Update, tell_session);
    meal_admission(&mut app, 4, true);
    assert!(app.world().resource::<crate::outbox::Outbox>().tell(
        app.world().resource::<OnlineState>().world(),
        ClientCommand::Food(Stamp::now(4).on(FoodCommand::AutoEat {
            auto_eat: AutoEat::Anything
        })),
    ));
    app.update();
    assert_eq!(app.world().resource::<OptionsState>().told_auto_eat(), None);
    rx.try_recv().unwrap();
    app.update();
    assert_eq!(meal(&rx), (4, AutoEat::Plain));
}

#[test]
fn show_my_helm_is_told_on_each_change_where_the_session_sends_it() {
    use eq_client_core::{Capability, ClientCommand};
    let (sender, receiver) = std::sync::mpsc::sync_channel(8);
    let mut app = crate::testing::app();
    app.insert_resource(OptionsState::new(&Options::default()))
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .add_systems(Update, (toggle, tell_session).chain());
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    testing::connect(&mut online, true);
    app.insert_resource(online);
    let helm = |receiver: &std::sync::mpsc::Receiver<ClientCommand>| {
        receiver
            .try_iter()
            .filter_map(|command| match command {
                ClientCommand::Setting(Stamped {
                    stamp,
                    command: command @ SettingCommand::ShowHelm { .. },
                }) => Some((stamp.session_id, command)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    // An admission takes the server's choice, and nothing is told.
    let on = |app: &App| app.world().resource::<OptionsState>().on(Toggle::ShowHelm);
    assert!(on(&app));
    app.update();
    assert_eq!(helm(&receiver), []);
    let shown = on(&app);
    assert!(!shown, "the player's record hides the helm");
    let checkbox = app
        .world_mut()
        .spawn((Interaction::None, OptionCheckbox(Toggle::ShowHelm)))
        .id();
    crate::clicks::testing::click(&mut app, checkbox);
    // A stamp's time is the moment of the click, so the admission and
    // the choice are compared.
    assert_eq!(
        helm(&receiver),
        [(1, SettingCommand::ShowHelm { show: !shown })]
    );
    // Told once.
    app.update();
    assert_eq!(helm(&receiver), []);
    assert!(on(&app));
    // The next zone has the choice the server kept.
    let mut player = testing::player(7);
    player.appearance.show_helm = true;
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        testing::admit(&mut online, 2, player);
        testing::connect(&mut online, true);
    }
    app.update();
    assert_eq!(helm(&receiver), []);
    assert!(on(&app));
    assert!(crate::outbox::offered(
        app.world().resource::<OnlineState>().world(),
        Capability::ShowingHelm
    ));
}

#[test]
fn the_server_filters_are_told_when_they_differ_from_what_the_session_keeps() {
    use eq_client_core::{
        ClientCommand,
        filters::{FilterCategory, FilterMode},
    };
    let (sender, receiver) = std::sync::mpsc::sync_channel(8);
    let mut app = crate::testing::app();
    let mut options = Options::default();
    options
        .chat_filters
        .set(FilterCategory::Shouts, FilterMode::Hide);
    app.insert_resource(OptionsState::new(&options))
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .add_systems(Update, tell_session);
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    testing::connect(&mut online, true);
    app.insert_resource(online);
    let told = |receiver: &std::sync::mpsc::Receiver<ClientCommand>| {
        receiver
            .try_iter()
            .filter_map(|command| match command {
                ClientCommand::Setting(Stamped {
                    stamp: Stamp { session_id, .. },
                    command: SettingCommand::ServerFilters { filters },
                }) => Some((session_id, filters.get(FilterCategory::Shouts))),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    // Entered without the list's choice, the session keeps the default.
    app.update();
    assert_eq!(told(&receiver), [(1, FilterMode::Hide)]);
    app.update();
    assert_eq!(told(&receiver), []);
    // A change is told once.
    app.world_mut()
        .resource_mut::<OptionsState>()
        .options
        .chat_filters
        .set(FilterCategory::Shouts, FilterMode::Show);
    app.update();
    app.update();
    assert_eq!(told(&receiver), [(1, FilterMode::Show)]);
    // An entry whose choice the list gave already is not told again.
    let mut chosen = eq_client_core::filters::ServerFilters::default();
    chosen.set(FilterCategory::Shouts, FilterMode::Hide);
    {
        let mut state = app.world_mut().resource_mut::<OptionsState>();
        state
            .options
            .chat_filters
            .set(FilterCategory::Shouts, FilterMode::Hide);
        state.choose_filters(Some(chosen));
    }
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 2, testing::player(7));
    testing::connect(&mut online, true);
    app.insert_resource(online);
    app.update();
    assert_eq!(told(&receiver), []);
}

#[test]
fn a_filters_page_click_steps_its_kind_and_its_label_says_the_mode() {
    use eq_client_core::filters::{FilterCategory, FilterMode};
    let mut app = crate::testing::app();
    app.insert_resource(OptionsState::new(&Options::default()))
        .add_systems(Update, (step_filters, show_filters).chain());
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    app.insert_resource(online);
    let button = app
        .world_mut()
        .spawn((
            Interaction::None,
            FilterButton(FilterCategory::BardSongs),
            Visibility::Inherited,
        ))
        .id();
    let label = app
        .world_mut()
        .spawn((FilterValue(FilterCategory::BardSongs), Text::default()))
        .id();
    app.update();
    assert_eq!(app.world().get::<Text>(label).unwrap().0, "Show");
    crate::clicks::testing::click(&mut app, button);
    assert_eq!(
        app.world()
            .resource::<OptionsState>()
            .options
            .chat_filters
            .get(FilterCategory::BardSongs),
        FilterMode::MineOnly
    );
    app.update();
    assert_eq!(app.world().get::<Text>(label).unwrap().0, "Mine only");
    assert_eq!(
        *app.world().get::<Visibility>(button).unwrap(),
        Visibility::Inherited
    );
}

#[test]
fn the_filters_note_says_when_a_change_reaches_this_server() {
    use eq_client_core::Capability;
    let mut app = crate::testing::app();
    app.insert_resource(OptionsState::new(&Options::default()))
        .insert_resource(OnlineState::new(true))
        .add_systems(Update, show_filters);
    let note = app.world_mut().spawn((FilterNote, Text::default())).id();
    let says = |app: &App| app.world().get::<Text>(note).unwrap().0.clone();
    // Before an admission nothing is read until the zone-in.
    app.update();
    assert_eq!(says(&app), filter_note(false));
    assert!(says(&app).contains("next zone"));
    // A session that offers ServerFiltersAtOnce reads it at once.
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    app.insert_resource(online);
    app.update();
    assert_eq!(says(&app), filter_note(true));
    assert!(says(&app).contains("at once"));
    // One that does not offer it, as Quarm and TAKP, waits.
    let mut online = OnlineState::new(true);
    testing::news(
        &mut online,
        [eq_client_core::WorldEvent::Entered {
            capabilities: Capability::ALL
                .into_iter()
                .filter(|capability| *capability != Capability::ServerFiltersAtOnce)
                .collect(),
            choices: Vec::new(),
            session_id: 2,
            zone: "qeytoqrg".into(),
            player: Box::new(testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    app.insert_resource(online);
    app.update();
    assert_eq!(says(&app), filter_note(false));
}

#[test]
fn automatic_trade_entry_uses_only_the_reported_worlds_profile() {
    use eq_client_core::exchange::PlayerTrade;
    let directory = std::env::temp_dir().join(format!(
        "eq-client-social-{}-{}",
        std::process::id(),
        line!()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("options.txt"), "player_trade = party_only\n").unwrap();
    let profile = CharacterProfile {
        world: "ExampleWorld".into(),
        character: "Tester".into(),
    };
    std::fs::write(
        directory.join(super::FILES.file(Some(&profile)).unwrap()),
        "player_trade = no_one\n",
    )
    .unwrap();
    let read = |world| super::initial_player_trade(Some(&directory), None, world, "Tester");
    assert_eq!(read(None), PlayerTrade::PartyOnly);
    assert_eq!(read(Some("OtherWorld")), PlayerTrade::PartyOnly);
    assert_eq!(read(Some("ExampleWorld")), PlayerTrade::NoOne);
    assert_eq!(
        super::initial_player_trade(None, Some(1), None, "Tester"),
        PlayerTrade::PartyOnly
    );
}

#[test]
fn a_characters_saved_filters_read_before_they_play() {
    use eq_client_core::filters::{FilterCategory, FilterMode};
    let directory = std::env::temp_dir().join(format!(
        "eq-client-filters-{}-{}",
        std::process::id(),
        line!()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let mut saved = Options::default();
    saved
        .chat_filters
        .set(FilterCategory::DamageOverTime, FilterMode::Hide);
    saved
        .chat_filters
        .set(FilterCategory::Ooc, FilterMode::Hide);
    std::fs::write(
        directory.join("options-ExampleWorld-Example.txt"),
        saved.text(),
    )
    .unwrap();
    let state = OptionsState::new(&Options::default()).kept_in(Some(&directory));
    let profile = CharacterProfile {
        world: "ExampleWorld".into(),
        character: "Example".into(),
    };
    let titanium = state
        .of(Some(&profile))
        .chat_filters
        .for_session(eq_client_core::GameDialect::Titanium);
    assert_eq!(
        titanium.get(FilterCategory::DamageOverTime),
        FilterMode::Hide
    );
    assert_eq!(titanium.get(FilterCategory::Ooc), FilterMode::Hide);
    // EQMac's packet has no damage-over-time word.
    let eqmac = state
        .of(Some(&profile))
        .chat_filters
        .for_session(eq_client_core::GameDialect::EqMac);
    assert_eq!(eqmac.get(FilterCategory::DamageOverTime), FilterMode::Show);
    assert_eq!(eqmac.get(FilterCategory::Ooc), FilterMode::Hide);
    // A character with no file of their own reads the defaults.
    let other = CharacterProfile {
        world: "ExampleWorld".into(),
        character: "Another".into(),
    };
    assert_eq!(
        state
            .of(Some(&other))
            .chat_filters
            .for_session(eq_client_core::GameDialect::Titanium),
        eq_client_core::filters::ServerFilters::default()
    );
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn a_setting_for_what_the_session_does_not_offer_stays_as_it_is() {
    use eq_client_core::{Capability, WorldEvent, qol::Fix};
    let mut app = crate::testing::app();
    app.insert_resource(OptionsState::new(&Options::default()))
        .add_systems(Update, toggle);
    // A session without meals eats nothing on its own, so the
    // food setting is greyed out there.
    let mut online = OnlineState::new(true);
    testing::news(
        &mut online,
        [WorldEvent::Entered {
            capabilities: vec![Capability::Talking, Capability::Inventory],
            choices: Vec::new(),
            session_id: 1,
            zone: "qeytoqrg".into(),
            player: Box::new(testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    testing::connect(&mut online, true);
    app.insert_resource(online);
    let food = Toggle::Qol(Fix::SkipModifiedFood);
    let checkbox = app
        .world_mut()
        .spawn((Interaction::None, OptionCheckbox(food)))
        .id();
    crate::clicks::testing::click(&mut app, checkbox);
    assert!(app.world().resource::<OptionsState>().on(food));
    // Where the session offers it, a click turns it off.
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 2, testing::player(7));
    app.insert_resource(online);
    let checkbox = app
        .world_mut()
        .spawn((Interaction::None, OptionCheckbox(food)))
        .id();
    crate::clicks::testing::click(&mut app, checkbox);
    assert!(!app.world().resource::<OptionsState>().on(food));
}

/// Controlled provider/profile facts; the production Options owner and outbox
/// still decide whether an actual release can submit a choice.
fn consent_checkbox_app(
    offered: bool,
    reported: Option<bool>,
) -> (
    App,
    std::sync::mpsc::Receiver<eq_client_core::ClientCommand>,
    [Entity; 3],
) {
    use eq_client_core::corpses::ConsentAudience::{Group, Guild, Raid};
    let (sender, receiver) = std::sync::mpsc::sync_channel(8);
    let mut app = crate::testing::app();
    app.insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .add_systems(Update, corpse_auto_consent);
    let mut online = OnlineState::new(true);
    testing::generation(&mut online, eq_client_core::GameDialect::Titanium);
    let capabilities = if offered {
        vec![eq_client_core::Capability::CorpseAutoConsent]
    } else {
        Vec::new()
    };
    testing::enter_with(&mut online, 17, testing::player(7), None, capabilities);
    testing::news(
        &mut online,
        [eq_client_core::WorldEvent::CorpseAutoConsent([reported; 3])],
    );
    app.insert_resource(online);
    let checkboxes = [Group, Raid, Guild].map(|audience| {
        app.world_mut()
            .spawn((
                Interaction::None,
                AutoConsent(audience),
                crate::outbox::Needs::AutoConsent(audience),
            ))
            .id()
    });
    (app, receiver, checkboxes)
}

fn consent_checkbox_value(app: &App, checkbox: Entity) -> Option<bool> {
    app.world()
        .get::<AutoConsent>(checkbox)
        .unwrap()
        .checked(app.world().resource::<OnlineState>().world())
}

fn no_options_command(receiver: &std::sync::mpsc::Receiver<eq_client_core::ClientCommand>) {
    let outcome = receiver.try_recv();
    assert!(
        matches!(outcome, Err(std::sync::mpsc::TryRecvError::Empty)),
        "unexpected Options command: {outcome:?}"
    );
}

#[test]
fn consent_checkboxes_submit_on_release_and_wait_for_the_typed_sent_answer() {
    use eq_client_core::corpses::{ConsentAudience, CorpseAnswer};
    for audience in [
        ConsentAudience::Group,
        ConsentAudience::Raid,
        ConsentAudience::Guild,
    ] {
        for before in [false, true] {
            let (mut app, receiver, checkboxes) = consent_checkbox_app(true, Some(before));
            let checkbox = checkboxes[audience.index()];
            app.update();
            no_options_command(&receiver);
            assert!(
                app.world()
                    .get::<crate::outbox::Needs>(checkbox)
                    .unwrap()
                    .offered(app.world().resource::<OnlineState>().world())
            );
            assert_eq!(consent_checkbox_value(&app, checkbox), Some(before));
            crate::clicks::testing::press(&mut app, Some(checkbox));
            no_options_command(&receiver);
            assert_eq!(consent_checkbox_value(&app, checkbox), Some(before));
            crate::clicks::testing::release(&mut app, Some(checkbox));
            let eq_client_core::ClientCommand::Corpse(Stamped {
                stamp,
                command:
                    CorpseCommand::SetAutoConsent {
                        audience: sent_audience,
                        enabled,
                    },
            }) = receiver.try_recv().expect("explicit consent choice")
            else {
                panic!("expected only the corpse auto-consent choice");
            };
            assert_eq!(
                (stamp.session_id, sent_audience, enabled),
                (17, audience, !before)
            );
            no_options_command(&receiver);
            app.update();
            assert_eq!(
                consent_checkbox_value(&app, checkbox),
                Some(before),
                "enqueue is not sent"
            );
            no_options_command(&receiver);
            // Exercise the real typed local-worker completion boundary, not a
            // server acknowledgement or a direct mutation of the checkmark.
            testing::news(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                [eq_client_core::WorldEvent::CorpseAnswer(
                    eq_client_core::stamp::Admitted {
                        session_id: stamp.session_id,
                        event: CorpseAnswer::AutoConsentSent {
                            audience: sent_audience,
                            enabled,
                        },
                    },
                )],
            );
            app.update();
            assert_eq!(consent_checkbox_value(&app, checkbox), Some(!before));
            app.update();
            no_options_command(&receiver);
        }
    }
}

#[test]
fn consent_checkboxes_require_both_the_capability_and_a_known_profile_value() {
    for (offered, reported) in [
        (false, None),
        (false, Some(false)),
        (false, Some(true)),
        (true, None),
    ] {
        let (mut app, receiver, checkboxes) = consent_checkbox_app(offered, reported);
        app.update();
        no_options_command(&receiver);
        for checkbox in checkboxes {
            assert!(
                !app.world()
                    .get::<crate::outbox::Needs>(checkbox)
                    .unwrap()
                    .offered(app.world().resource::<OnlineState>().world())
            );
            assert_eq!(consent_checkbox_value(&app, checkbox), reported);
            crate::clicks::testing::press(&mut app, Some(checkbox));
            no_options_command(&receiver);
            crate::clicks::testing::release(&mut app, Some(checkbox));
            no_options_command(&receiver);
            assert_eq!(consent_checkbox_value(&app, checkbox), reported);
        }
        app.update();
        no_options_command(&receiver);
    }
}

#[test]
fn saved_rich_lighting_and_the_script_report_agree_across_profiles_and_forcing() {
    use eq_client_core::qol::Fix;

    let directory = crate::profile_files::Scratch::new();
    let shared = directory.0.join("options.txt");
    let personal = directory.0.join("options-ExampleWorld-Example.txt");
    let off = "rich_lighting=false\nscene_shadows=true\n";
    std::fs::write(&shared, off).unwrap();
    let check = |app: &App, expected| {
        let state = app.world().resource::<OptionsState>();
        let entries = crate::script::reported_toggles(state);
        let values = |name: &str| {
            entries
                .iter()
                .filter_map(|&(key, on)| (key == name).then_some(on))
                .collect::<Vec<_>>()
        };
        assert_eq!(values("rich_lighting"), [expected]);
        assert_eq!(state.options.qol.on(Fix::RichLighting), expected);
        assert_eq!(values("scene_shadows"), [true]);
    };

    let mut first = app(&directory.0);
    first.update();
    check(&first, false);
    // The character file wins even when the shared choice changes.
    std::fs::write(&shared, "rich_lighting=true\nscene_shadows=true\n").unwrap();
    std::fs::write(&personal, off).unwrap();
    let mut normal = app(&directory.0);
    normal.update();
    check(&normal, true);
    enter(&mut normal, 1, "Example");
    normal.update();
    check(&normal, false);
    let click = |app: &mut App| {
        let button = app
            .world_mut()
            .spawn((
                Interaction::None,
                OptionCheckbox(Toggle::Qol(Fix::RichLighting)),
            ))
            .id();
        crate::clicks::testing::click(app, button);
    };
    click(&mut normal);
    check(&normal, true);
    click(&mut normal);
    check(&normal, false);

    let mut forced = app(&directory.0);
    forced.insert_resource(OptionsState::default().forcing(&[Fix::RichLighting]));
    enter(&mut forced, 2, "Example");
    forced.update();
    check(&forced, true);
    click(&mut forced);
    check(&forced, true);
    let mut restarted = app(&directory.0);
    enter(&mut restarted, 3, "Example");
    restarted.update();
    check(&restarted, false);
}

#[test]
fn an_unreadable_options_file_survives_edits_and_a_newer_clients_lines_stay() {
    let directory = crate::profile_files::Scratch::new();
    let mine = directory.0.join("options-ExampleWorld-Example.txt");
    // One byte a text editor saved in an old code page.
    let unreadable = b"# eq-client options v1\nsound = false\nchannel_autojoin = caf\xe9\n";
    std::fs::write(&mine, unreadable).unwrap();
    let theirs = directory.0.join("options-ExampleWorld-Another.txt");
    let newer = "# eq-client options v1\nfuture_option = 3\nstand_when_hit = false\n";
    std::fs::write(&theirs, newer).unwrap();
    let mut app = app(&directory.0);
    for (session, name) in [(1, "Example"), (2, "Another"), (3, "Example")] {
        enter(&mut app, session, name);
        app.update();
        let mut state = app.world_mut().resource_mut::<OptionsState>();
        state.options.invert_y = !state.options.invert_y;
        app.update();
    }
    assert_eq!(std::fs::read(&mine).unwrap(), unreadable);
    let saved = std::fs::read_to_string(&theirs).unwrap();
    assert!(saved.starts_with("# eq-client options v1\nfuture_option = 3\n"));
    assert!(saved.contains("\ninvert_y = true\n"));
    // A former key was read into its present one and must not come back.
    assert!(!saved.contains("stand_when_hit = "), "{saved}");
}

fn set_screen(app: &mut App, width: u32, height: u32, factor: f32) {
    let world = app.world_mut();
    let mut primary = world.query_filtered::<&mut Window, With<bevy::window::PrimaryWindow>>();
    primary.single_mut(world).unwrap().resolution =
        bevy::window::WindowResolution::new(width, height).with_scale_factor_override(factor);
}

fn interface_scale(app: &App) -> u16 {
    app.world().resource::<OptionsState>().options.ui_scale
}

#[test]
fn initial_interface_scale_uses_the_desktop_once_and_leaves_room_for_the_windows() {
    let directory = crate::profile_files::Scratch::new();
    for (width, height, factor, expected) in [
        (2560, 1440, 1.0, 150),
        (2560, 1440, 1.25, 120),
        (2560, 1440, 1.5, 100),
        (3840, 2160, 2.0, 110),
        (3840, 2160, 1.0, 200),
        (1600, 1440, 1.0, 125),
        (1200, 1920, 1.0, 100),
        (1366, 768, 1.0, 100),
        (800, 600, 1.5, 100),
    ] {
        let mut app = app(&directory.0);
        set_screen(&mut app, width, height, factor);
        enter(&mut app, 1, "Example");
        app.update();
        assert_eq!(
            interface_scale(&app),
            expected,
            "{width}x{height} at {factor}"
        );
        set_screen(&mut app, 1920, 1080, 1.0);
        app.update();
        assert_eq!(interface_scale(&app), expected);
    }
}

#[test]
fn initial_interface_scale_only_fills_in_for_missing_options() {
    let directory = crate::profile_files::Scratch::new();
    let mine = directory.0.join("options-ExampleWorld-Example.txt");
    let mut fresh = app(&directory.0);
    set_screen(&mut fresh, 2560, 1440, 1.0);
    fresh.update();
    assert_eq!(interface_scale(&fresh), 150);
    enter(&mut fresh, 1, "Example");
    fresh.update();
    assert_eq!(interface_scale(&fresh), 150);
    assert!(!mine.exists());
    fresh
        .world_mut()
        .resource_mut::<OptionsState>()
        .options
        .ui_scale = 100;
    fresh.update();
    let saved = std::fs::read(&mine).unwrap();

    let shared = Options {
        ui_scale: 85,
        ..Options::default()
    };
    std::fs::write(directory.0.join("options.txt"), shared.text()).unwrap();
    let mut restarted = app(&directory.0);
    set_screen(&mut restarted, 3840, 2160, 1.0);
    restarted.update();
    assert_eq!(interface_scale(&restarted), 85);
    enter(&mut restarted, 2, "Example");
    restarted.update();
    assert_eq!(interface_scale(&restarted), 100);
    enter(&mut restarted, 3, "Another");
    restarted.update();
    assert_eq!(interface_scale(&restarted), 85);
    assert_eq!(std::fs::read(&mine).unwrap(), saved);
}

#[test]
fn initial_interface_scale_leaves_existing_files_and_launch_defaults_alone() {
    let directory = crate::profile_files::Scratch::new();
    let mut fresh = app(&directory.0);
    set_screen(&mut fresh, 2560, 1440, 1.0);
    fresh.insert_resource(OptionsState::new(&Options {
        ui_scale: 130,
        ..Options::default()
    }));
    fresh.update();
    assert_eq!(interface_scale(&fresh), 130);
    let file = directory.0.join("options.txt");
    for bytes in [b"".as_slice(), b"\xff"] {
        std::fs::write(&file, bytes).unwrap();
        let mut existing = app(&directory.0);
        set_screen(&mut existing, 2560, 1440, 1.0);
        existing.update();
        assert_eq!(interface_scale(&existing), 100);
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
    }
}
