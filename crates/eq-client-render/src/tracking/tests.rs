use super::*;
use crate::online::testing;
use eq_client_core::stamp::Stamped;
use eq_client_core::{
    WorldEvent,
    tracking::{Tracked, TrackingUpdate},
};
use eq_client_core::{abilities::AbilityAnswer, stamp::Admitted};

fn listed(ids: &[u16]) -> WorldEvent {
    WorldEvent::Tracking(TrackingUpdate::Listed(
        ids.iter()
            .map(|spawn_id| Tracked {
                spawn_id: *spawn_id,
                distance: 10.0,
            })
            .collect(),
    ))
}

fn admitted() -> OnlineState {
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.level = 20;
    testing::admit(&mut online, 1, player);
    let creature = |spawn_id, name: &str, level| {
        let mut spawn = testing::pet(spawn_id, 0);
        spawn.pet_owner = None;
        spawn.name = name.into();
        spawn.level = level;
        spawn
    };
    testing::spawns(
        &mut online,
        vec![creature(30, "a_bat00", 14), creature(31, "a_snake00", 23)],
    );
    online
}

fn pressed() -> WorldEvent {
    WorldEvent::AbilityAnswer(Admitted {
        session_id: 1,
        event: AbilityAnswer::Used {
            ability: eq_client_core::abilities::Ability::Tracking,
            ready_in: std::time::Duration::from_secs(10),
            string_id: None,
        },
    })
}

#[test]
fn the_rows_keep_the_servers_order_and_colour_each_name_by_level() {
    let mut online = admitted();
    testing::news(&mut online, [listed(&[31, 99, 30])]);
    let rows = rows(online.world(), Choices::default());
    // The unknown spawn is left out, as the program skips it.
    let names: Vec<_> = rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["a snake", "a bat"]);
    assert_eq!(rows[0].color, Some(ConColor::Red));
    // Level 14 against 20 is near the green edge: light blue.
    assert_eq!(rows[1].color, Some(ConColor::LightBlue));
    online.select_tracked(Some(30));
    assert!(super::rows(online.world(), Choices::default())[1].chosen);
}

/// Admits a player of this class, keeping the zone's spawns.
fn of_class(online: &mut OnlineState, class: Option<u32>) {
    let mut player = testing::player(7);
    player.level = 20;
    player.class = class;
    testing::admit(online, 1, player);
}

#[test]
fn a_rangers_choices_shape_the_list_and_anothers_keeps_the_servers() {
    use eq_client_core::track_options::{TrackFilter, TrackPlayers, TrackSort};
    // A list of a red snake 30 away, a player 5 away and a green bat 20
    // away, for a level-20 player of this class.
    let listing = |class| {
        use eq_client_core::SpawnKind::{Npc, Player};
        let mut online = OnlineState::new(true);
        of_class(&mut online, class);
        let creature = |spawn_id, name: &str, level, kind| {
            let mut spawn = testing::pet(spawn_id, 0);
            spawn.pet_owner = None;
            spawn.name = name.into();
            spawn.level = level;
            spawn.kind = kind;
            spawn
        };
        testing::spawns(
            &mut online,
            vec![
                creature(30, "a_bat00", 14, Npc),
                creature(31, "a_snake00", 23, Npc),
                creature(32, "Friend", 20, Player),
            ],
        );
        testing::news(
            &mut online,
            [WorldEvent::Tracking(TrackingUpdate::Listed(
                [(31, 30.0), (32, 5.0), (30, 20.0)]
                    .into_iter()
                    .map(|(spawn_id, distance)| Tracked { spawn_id, distance })
                    .collect(),
            ))],
        );
        online
    };
    let ids = |online: &OnlineState, choices| {
        rows(online.world(), choices)
            .iter()
            .map(|row| row.spawn_id)
            .collect::<Vec<_>>()
    };
    let sorted = |sort| Choices {
        sort,
        ..Choices::default()
    };
    let online = listing(Some(RANGER));
    assert_eq!(ids(&online, Choices::default()), [31, 32, 30]);
    assert_eq!(ids(&online, sorted(TrackSort::Distance)), [32, 30, 31]);
    assert_eq!(
        ids(&online, sorted(TrackSort::ReverseDistance)),
        [31, 30, 32]
    );
    assert_eq!(ids(&online, sorted(TrackSort::Consider)), [31, 32, 30]);
    assert_eq!(
        ids(&online, sorted(TrackSort::ReverseConsider)),
        [31, 32, 30]
    );
    // The bat (green, or light blue near the edge) hides; a player is
    // never filtered by colour.
    let filtered = Choices {
        filter: TrackFilter(0x1 | 0x4 | 0x20),
        ..Choices::default()
    };
    assert_eq!(ids(&online, filtered), [31, 32]);
    // Players: none, or only the group's.
    let players = |players| Choices {
        players,
        ..Choices::default()
    };
    assert_eq!(ids(&online, players(TrackPlayers::Off)), [31, 30]);
    assert_eq!(ids(&online, players(TrackPlayers::Group)), [31, 30]);
    // Another class: the server's order, nothing filtered by colour,
    // but the players choice still holds.
    let online = listing(Some(1));
    let all = Choices {
        sort: TrackSort::Distance,
        filter: TrackFilter(0x3f),
        players: TrackPlayers::Off,
    };
    assert_eq!(ids(&online, all), [31, 30]);
    assert_eq!(
        ids(
            &online,
            Choices {
                players: TrackPlayers::On,
                ..all
            }
        ),
        [31, 32, 30]
    );
}

fn answering(class: Option<u32>) -> App {
    let mut online = admitted();
    of_class(&mut online, class);
    let mut app = App::new();
    app.insert_resource(online)
        .insert_resource(crate::options::OptionsState::default())
        .init_resource::<crate::chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .add_systems(Update, answer_option);
    app
}

fn answer(app: &mut App, option: TrackOption) -> Option<String> {
    app.world_mut()
        .resource_mut::<eq_client_state::asks::Asks>()
        .ask(option);
    app.update();
    app.world()
        .resource::<crate::chat::ChatState>()
        .history
        .lines(eq_client_core::chat::ChatTab::All)
        .last()
        .map(|(_, line)| line.message.text.clone())
}

#[test]
fn each_option_word_sets_its_choice_and_says_its_line() {
    use eq_client_core::track_options::{TrackFilter, TrackPlayers, TrackSort};
    assert_eq!(
        TrackOption::typed("/tracksort rd"),
        Some(TrackOption::Sort("rd".into()))
    );
    assert_eq!(
        TrackOption::typed("/TrackFilter  light blue "),
        Some(TrackOption::Filter("light blue".into()))
    );
    assert_eq!(
        TrackOption::typed("/trackplayers"),
        Some(TrackOption::Players(String::new()))
    );
    assert_eq!(TrackOption::typed("/tracking"), None);

    let mut app = answering(Some(RANGER));
    let options = |app: &App| {
        let state = app.world().resource::<crate::options::OptionsState>();
        (
            state.options.track_sort,
            state.options.track_filter,
            state.options.track_players,
            state.track_filter,
        )
    };
    answer(&mut app, TrackOption::Sort("rd".into()));
    assert_eq!(options(&app).0, TrackSort::ReverseDistance);
    // A word the sort doesn't take changes nothing.
    let said = answer(&mut app, TrackOption::Sort("x".into()));
    assert_eq!(said.as_deref(), Some("Use /tracksort N, D, C, RD or RC."));
    assert_eq!(options(&app).0, TrackSort::ReverseDistance);
    // The filter toggles for the session; the saved mask stays.
    answer(&mut app, TrackOption::Filter("Green".into()));
    answer(&mut app, TrackOption::Filter("light blue".into()));
    assert_eq!(options(&app).3, TrackFilter(0x21));
    answer(&mut app, TrackOption::Filter("green".into()));
    assert_eq!(options(&app).3, TrackFilter(0x20));
    assert_eq!(options(&app).1, TrackFilter(0));
    // A word for no colour says nothing.
    let before = answer(&mut app, TrackOption::Filter("purple".into()));
    assert_eq!(before.as_deref(), Some("Tracking now shows that colour."));
    answer(&mut app, TrackOption::Players("group".into()));
    assert_eq!(options(&app).2, TrackPlayers::Group);
    let said = answer(&mut app, TrackOption::Players("maybe".into()));
    assert_eq!(said.as_deref(), Some("Use /trackplayers on, off or group."));
    assert_eq!(options(&app).2, TrackPlayers::Group);

    // Another class: sort and filter get the Rangers-only line and
    // change nothing; the players choice is anyone's.
    let mut app = answering(Some(1));
    for option in [
        TrackOption::Sort("d".into()),
        TrackOption::Filter("green".into()),
    ] {
        assert_eq!(
            answer(&mut app, option).as_deref(),
            Some("Sorting and filtering tracking are for Rangers.")
        );
    }
    assert_eq!(options(&app).0, TrackSort::Normal);
    assert_eq!(options(&app).3, TrackFilter(0));
    answer(&mut app, TrackOption::Players("off".into()));
    assert_eq!(options(&app).2, TrackPlayers::Off);
}

#[test]
fn the_window_follows_the_worlds_and_closing_it_closes_the_worlds() {
    let mut app = crate::testing::app();
    app.add_systems(Update, window);
    let mut online = admitted();
    testing::news(&mut online, [pressed()]);
    assert!(online.world().track_window().open);
    app.insert_resource(online);
    app.update();
    assert!(app.world().resource::<Shown>().is_open(WindowId::Tracking));
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::Tracking);
    app.update();
    let online = app.world().resource::<OnlineState>();
    assert!(!online.world().track_window().open);
    // Following an entry closes the window the world closed.
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    testing::news(&mut online, [pressed()]);
    app.update();
    assert!(app.world().resource::<Shown>().is_open(WindowId::Tracking));
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Tracking(TrackingUpdate::Following {
            spawn_id: 30,
            string_id: 0x2f08,
            arguments: vec!["a_bat00".into()],
        })],
    );
    app.update();
    assert!(!app.world().resource::<Shown>().is_open(WindowId::Tracking));
}

#[test]
fn escape_and_the_close_box_close_the_window_and_following_goes_on() {
    // Both close here, as nothing toggles the track window (B2 run 1b:
    // Escape stopped at it and closed nothing, and its box was greyed).
    assert!(WindowId::Tracking.closes_here());
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = crate::testing::app();
    app.insert_resource(Outbox::new(Some(tx))).add_systems(
        Update,
        (
            crate::escape_route::route,
            crate::skinned::close,
            window,
            frame,
        )
            .chain(),
    );
    let opened = |app: &mut App| {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        testing::news(&mut online, [pressed()]);
        app.update();
        app.update();
        assert!(
            app.world()
                .resource::<Shown>()
                .displayed(WindowId::Tracking)
        );
    };
    let following = |app: &App| {
        app.world()
            .resource::<OnlineState>()
            .world()
            .track_window()
            .following
    };
    let mut online = admitted();
    testing::news(
        &mut online,
        [WorldEvent::Tracking(TrackingUpdate::Following {
            spawn_id: 30,
            string_id: 0x2f08,
            arguments: vec!["a_bat00".into()],
        })],
    );
    app.insert_resource(online);
    opened(&mut app);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
    assert!(!app.world().resource::<Shown>().is_open(WindowId::Tracking));
    assert!(
        !app.world()
            .resource::<OnlineState>()
            .world()
            .track_window()
            .open
    );
    assert_eq!(following(&app), Some(30));
    opened(&mut app);
    let close_box = app
        .world_mut()
        .spawn((
            Button,
            crate::skinned::Closes(WindowId::Tracking),
            Interaction::None,
        ))
        .id();
    crate::clicks::testing::click(&mut app, close_box);
    app.update();
    assert!(!app.world().resource::<Shown>().is_open(WindowId::Tracking));
    assert_eq!(following(&app), Some(30));
    // Neither sends anything.
    assert!(rx.try_recv().is_err());
}

#[test]
fn the_one_title_box_closes_and_an_opening_comes_to_the_front() {
    // The close box only closes: it is the one box drawn.
    assert!(!WindowId::Tracking.can_minimize());
    let mut app = crate::testing::app();
    app.add_systems(Update, frame);
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Tracking);
    app.update();
    assert_eq!(
        app.world()
            .resource::<windows::Stack>()
            .front_to_back()
            .next(),
        Some(WindowId::Tracking)
    );
}

#[test]
fn cancel_stops_tracking_and_closes_the_window() {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = crate::testing::app();
    app.insert_resource(Outbox::new(Some(tx)))
        .add_systems(Update, buttons);
    let mut online = admitted();
    testing::news(&mut online, [pressed()]);
    app.insert_resource(online);
    let cancel = app
        .world_mut()
        .spawn((Button, StopButton, Interaction::None))
        .id();
    crate::clicks::testing::click(&mut app, cancel);
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Skill(Stamped {
            command: SkillCommand::Track {
                action: TrackAction::Stop,
                ..
            },
            ..
        }))
    ));
    assert!(
        !app.world()
            .resource::<OnlineState>()
            .world()
            .track_window()
            .open
    );
}

#[test]
fn track_follows_the_chosen_row() {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = crate::testing::app();
    app.insert_resource(Outbox::new(Some(tx)))
        .add_systems(Update, (fill, buttons).chain());
    let mut online = admitted();
    testing::news(&mut online, [listed(&[31, 30])]);
    app.insert_resource(online);
    let list = app.world_mut().spawn(TrackRows::new(vec![150.0])).id();
    app.update();
    let second = app.world().get::<Children>(list).unwrap()[1];
    app.world_mut()
        .entity_mut(second)
        .insert(Interaction::Pressed);
    app.update();
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .track_window()
            .selected,
        Some(30)
    );
    // The chosen row is drawn chosen, from the next frame.
    app.update();
    let chosen = app.world().get::<Children>(list).unwrap()[1];
    assert_eq!(
        app.world().get::<BackgroundColor>(chosen).unwrap().0,
        theme::BUTTON
    );
    let button = app
        .world_mut()
        .spawn((Button, TrackButton, Interaction::None))
        .id();
    crate::clicks::testing::click(&mut app, button);
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Skill(Stamped {
            command: SkillCommand::Track {
                action: TrackAction::Follow(30),
                ..
            },
            ..
        }))
    ));
}
