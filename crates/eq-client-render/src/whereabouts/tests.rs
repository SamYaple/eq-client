use super::*;
use crate::online::{OnlineState, testing};
use eq_client_assets::ui::InstalledClient::{EqMac as EQMAC, Titanium as TITANIUM};
use eq_client_core::WorldEvent;

#[test]
fn played_says_the_birthdate_the_played_time_the_session_and_the_entitled_years() {
    assert_eq!(Asked::typed("/played"), Some(Asked::Played));
    assert_eq!(Asked::typed("/PLAYED and more"), Some(Asked::Played));
    assert_eq!(Asked::typed("/playedx"), None);
    let time = eq_client_core::played::PlayedTime {
        entitled_days: 730,
        // 2004-11-09 13:20:00 UTC.
        created: 1_100_006_400,
        played_minutes: 1440 + 2 * 60 + 3,
    };
    let utc = jiff::tz::TimeZone::UTC;
    let messages = Messages::parse(
        "EQST0002
0 17
3620 Entitled %1
6683 Session %1
6684 Alarm in %1
6686 %1 second
6687 %1 seconds
6688 %1
6689 %1 and %2
6690 %1, %2, and %3
6691 %1, %2, %3, and %4
12968 %1 born %2
12969 %1 day
12970 %1 days
12971 %1 hour
12972 %1 hours
12973 %1 minute
12974 %1 minutes
12975 Played %1: %2
",
    );
    let lines = |elapsed: u64, session: Session, messages: &Messages| -> Vec<String> {
        played(
            "Tester",
            time,
            std::time::Duration::from_secs(elapsed),
            &utc,
            session,
            messages,
        )
        .into_iter()
        .map(|said| said.words.text)
        .collect()
    };
    let seconds = std::time::Duration::from_secs;
    let unset = Session {
        lasted: seconds(3600 + 61),
        left: None,
    };
    assert_eq!(
        lines(59, unset, &messages),
        [
            "Tester born Tuesday, November 9, 2004, 13:20:00",
            "Played Tester: 1 day, 2 hours, and 3 minutes",
            "Session 1 hour, 1 minute, and 1 second",
            "Entitled 2.0",
        ]
    );
    // A minute after the profile, the program's tick has added one.
    assert_eq!(
        lines(60, unset, &messages)[1],
        "Played Tester: 1 day, 2 hours, and 4 minutes"
    );
    // With an alarm set, the time left comes after the session's.
    let set = Session {
        lasted: seconds(0),
        left: Some(seconds(86_400 + 7200 + 120 + 5)),
    };
    assert_eq!(
        lines(0, set, &messages)[2..],
        [
            "Session 0 seconds",
            "Alarm in 1 day, 2 hours, 2 minutes, and 5 seconds",
            "Entitled 2.0",
        ]
    );
    // This client's words where the installation lacks the strings.
    assert_eq!(
        lines(0, set, &Messages::default()),
        [
            "Tester's birthdate: Tuesday, November 9, 2004, 13:20:00.",
            "Total time playing Tester: 1 day, 2 hours, and 3 minutes",
            "This session: 0 seconds",
            "Time until alarm: 1 day, 2 hours, 2 minutes, and 5 seconds",
            "Your total time entitled on this account is 2.0 years.",
        ]
    );
    assert_eq!(
        duration_words(60 + 1, &Messages::default()),
        "1 minute and 1 second"
    );
    assert_eq!(duration_words(7200, &Messages::default()), "2 hours");
}

#[test]
fn played_waits_for_the_profile_and_for_the_mac_read() {
    let earth = jiff::civil::date(2026, 10, 3).at(12, 0, 0, 0);
    let mut state = OnlineState::new(true);
    testing::admit(&mut state, 1, testing::player(7));
    let empty = Messages::default();
    assert!(
        answer(
            Asked::Played,
            state.world(),
            earth,
            &empty,
            TITANIUM,
            std::time::Instant::now(),
            None,
        )
        .is_err()
    );
    testing::news(
        &mut state,
        [WorldEvent::PlayedTime(eq_client_core::played::PlayedTime {
            entitled_days: 365,
            created: 0,
            played_minutes: 61,
        })],
    );
    let lines = answer(
        Asked::Played,
        state.world(),
        earth,
        &empty,
        TITANIUM,
        std::time::Instant::now(),
        None,
    )
    .unwrap();
    assert_eq!(lines.len(), 4);
    assert_eq!(
        lines[3].words.text,
        "Your total time entitled on this account is 1.0 years."
    );
    assert!(
        answer(
            Asked::Played,
            state.world(),
            earth,
            &empty,
            EQMAC,
            std::time::Instant::now(),
            None,
        )
        .is_err()
    );
}

#[test]
fn charinfo_says_the_bind_zone_in_this_clients_words() {
    let messages = Messages::default();
    let earth = jiff::civil::date(2026, 10, 3).at(12, 0, 0, 0);
    let mut state = OnlineState::new(true);
    let said = |state: &OnlineState| {
        answer(
            Asked::CharInfo,
            state.world(),
            earth,
            &messages,
            TITANIUM,
            std::time::Instant::now(),
            None,
        )
    };
    assert_eq!(said(&state), Err("Enter the world first".into()));
    testing::admit(&mut state, 1, testing::player(7));
    assert_eq!(
        said(&state),
        Ok(vec![Said::own("Your bind point is not known yet.")])
    );
    testing::news(&mut state, [WorldEvent::BoundIn { zone_id: 1 }]);
    let short = eq_client_core::zones::short_name(1).unwrap();
    let long = eq_client_core::zones::long_name(short).unwrap();
    assert_eq!(
        said(&state),
        Ok(vec![
            Said::own(format!("Your bind point is in {long}.")).typed(0x111)
        ])
    );
    // A zone the list doesn't know is named by its number.
    testing::news(&mut state, [WorldEvent::BoundIn { zone_id: 65_000 }]);
    assert_eq!(
        said(&state),
        Ok(vec![
            Said::own("Your bind point is in an unknown zone (65000).").typed(0x111)
        ])
    );
    // The next admission waits for its own profile.
    testing::admit(&mut state, 2, testing::player(7));
    assert_eq!(
        said(&state),
        Ok(vec![Said::own("Your bind point is not known yet.")])
    );
    assert_eq!(Asked::typed("/charinfo"), Some(Asked::CharInfo));
    assert_eq!(Asked::typed("/CHARINFO please"), Some(Asked::CharInfo));
    assert_eq!(Asked::typed("/charinfox"), None);
    assert_eq!(
        crate::commands::spelled("/char").as_deref(),
        Some("/charinfo")
    );
}

/// The answer is said in the chat, and nothing goes to the server (6.524).
#[test]
fn charinfo_sends_nothing() {
    let mut state = OnlineState::new(true);
    testing::admit(&mut state, 1, testing::player(7));
    testing::news(&mut state, [WorldEvent::BoundIn { zone_id: 1 }]);
    let (queue, received) = std::sync::mpsc::sync_channel(4);
    let mut app = App::new();
    app.insert_resource(state)
        .insert_resource(crate::outbox::Outbox::new(Some(queue)))
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()))
        .init_resource::<ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .add_systems(Update, answers);
    app.world_mut()
        .resource_mut::<eq_client_state::asks::Asks>()
        .ask(Asked::CharInfo);
    app.update();
    let chat = app.world().resource::<ChatState>();
    let lines = chat.history.lines(eq_client_core::chat::ChatTab::System);
    assert!(
        lines
            .iter()
            .any(|(_, line)| line.message.text.starts_with("Your bind point is in "))
    );
    assert!(received.try_recv().is_err());
}

#[test]
fn guild_status_answers_as_the_program_reads_in_the_installed_strings() {
    use eq_client_core::listing::{GuildRank, ListingChange};
    // Offered since R49-6k, with the first word after it as a name.
    assert_eq!(Asked::typed("/guildstatus"), Some(Asked::GuildStatus(None)));
    assert_eq!(
        Asked::typed("/GuildStatus  Zed more"),
        Some(Asked::GuildStatus(Some("Zed".into())))
    );
    assert_eq!(Asked::typed("/guildstatusx"), None);
    let messages = Messages::parse(
        "EQST0002
0 3
12258 %1 leads %2
12259 %1 holds a rank
12260 Target a player
",
    );
    let earth = jiff::civil::date(2026, 10, 3).at(12, 0, 0, 0);
    let mut state = OnlineState::new(true);
    testing::admit(&mut state, 1, testing::player(7));
    let said = |state: &OnlineState, messages: &Messages, named: Option<&str>| {
        let asked = Asked::GuildStatus(named.map(str::to_owned));
        answer(
            asked,
            state.world(),
            earth,
            messages,
            TITANIUM,
            std::time::Instant::now(),
            None,
        )
        .unwrap()
    };
    let official = |text: String| Said::official(text).typed(GUILD_STATUS_TYPE);
    assert_eq!(
        said(&state, &messages, None),
        [official("Target a player".into())]
    );
    state.select_target(Some(7));
    let name = state.world().player().unwrap().name.clone();
    // No guild: the program's words are its own, so ours stand.
    assert_eq!(
        said(&state, &messages, None),
        [Said::own(format!("{name} is not in a guild.")).typed(GUILD_STATUS_TYPE)]
    );
    testing::news(
        &mut state,
        [
            WorldEvent::GuildNames(vec![(3, "Seekers".into())]),
            WorldEvent::Listing {
                spawn_id: 7,
                change: ListingChange::Guild(Some(3)),
            },
            WorldEvent::Listing {
                spawn_id: 7,
                change: ListingChange::GuildRank(GuildRank::Leader),
            },
        ],
    );
    assert_eq!(
        said(&state, &messages, None),
        [official(format!("{name} leads Seekers"))]
    );
    // By name, whatever the target; a name no one has is refused.
    state.select_target(None);
    assert_eq!(
        said(&state, &messages, Some(&name.to_lowercase())),
        [official(format!("{name} leads Seekers"))]
    );
    assert_eq!(
        said(&state, &messages, Some("Nobody")),
        [official("Target a player".into())]
    );
    state.select_target(Some(7));
    testing::news(
        &mut state,
        [WorldEvent::Listing {
            spawn_id: 7,
            change: ListingChange::GuildRank(GuildRank::Other(4)),
        }],
    );
    assert_eq!(
        said(&state, &messages, None),
        [official(format!("{name} holds a rank"))]
    );
    // A string the installation lacks gives no line, never words of ours.
    testing::news(
        &mut state,
        [WorldEvent::Listing {
            spawn_id: 7,
            change: ListingChange::GuildRank(GuildRank::Member),
        }],
    );
    assert_eq!(said(&state, &messages, None), []);
    assert_eq!(said(&state, &Messages::default(), None), []);
}

#[test]
fn guild_status_on_the_mac_client_answers_an_npc_and_names_the_guild_for_any_rank() {
    use eq_client_core::listing::{GuildRank, ListingChange};
    // Read 6.575m (0x4f4bb1): the same string ids, but 0x2fe3 (12259)
    // takes the guild too, and only a corpse is refused.
    let messages = Messages::parse(
        "EQST0002
0 3
12258 %1 leads %2
12259 %1 holds a rank in %2
12260 Target a player
",
    );
    let earth = jiff::civil::date(2026, 10, 3).at(12, 0, 0, 0);
    let mut state = OnlineState::new(true);
    testing::admit(&mut state, 1, testing::player(7));
    crate::online::testing::generation(&mut state, eq_client_core::GameDialect::EqMac);
    let said = |state: &OnlineState, named: Option<&str>| {
        let asked = Asked::GuildStatus(named.map(str::to_owned));
        answer(
            asked,
            state.world(),
            earth,
            &messages,
            EQMAC,
            std::time::Instant::now(),
            None,
        )
        .unwrap()
    };
    let official = |text: String| Said::official(text).typed(GUILD_STATUS_TYPE);
    let npc = eq_client_core::SpawnState {
        name: "a_moss_snake00".into(),
        pet_owner: None,
        ..testing::pet(20, 0)
    };
    let corpse = eq_client_core::SpawnState {
        name: "Gone's corpse0".into(),
        kind: eq_client_core::SpawnKind::PlayerCorpse,
        pet_owner: None,
        ..testing::pet(21, 0)
    };
    testing::news(&mut state, [WorldEvent::Spawns(vec![npc, corpse])]);
    state.select_target(Some(21));
    assert_eq!(said(&state, None), [official("Target a player".into())]);
    state.select_target(Some(20));
    assert_eq!(
        said(&state, None),
        [Said::own("a moss snake is not in a guild.".to_owned()).typed(GUILD_STATUS_TYPE)]
    );
    state.select_target(Some(7));
    let name = state.world().player().unwrap().name.clone();
    testing::news(
        &mut state,
        [
            WorldEvent::GuildNames(vec![(3, "Seekers".into())]),
            WorldEvent::Listing {
                spawn_id: 7,
                change: ListingChange::Guild(Some(3)),
            },
            WorldEvent::Listing {
                spawn_id: 7,
                change: ListingChange::GuildRank(GuildRank::Other(4)),
            },
        ],
    );
    assert_eq!(
        said(&state, None),
        [official(format!("{name} holds a rank in Seekers"))]
    );
}

#[test]
fn loc_and_time_answer_in_the_installed_strings() {
    let messages = Messages::parse(
        "EQST0002
0 3
6706 Norrath %1
12389 Earth %1
13177 At %1 %2 %3
",
    );
    let mut state = OnlineState::new(true);
    let mut player = testing::player(7);
    player.position.x = 2.0;
    player.position.y = 1.0;
    player.position.z = 3.0;
    let earth = jiff::civil::date(2026, 10, 3).at(12, 0, 0, 0);
    assert_eq!(
        answer(
            Asked::Location,
            state.world(),
            earth,
            &messages,
            TITANIUM,
            std::time::Instant::now(),
            None,
        ),
        Err("Enter the world first".into())
    );
    testing::admit(&mut state, 1, player);
    assert_eq!(
        answer(
            Asked::Location,
            state.world(),
            earth,
            &messages,
            TITANIUM,
            std::time::Instant::now(),
            None,
        ),
        Ok(vec![Said::official("At 1.00 2.00 3.00")])
    );
    // Before the server gives the time, Norrath's is not known.
    let lines = answer(
        Asked::Time,
        state.world(),
        earth,
        &messages,
        TITANIUM,
        std::time::Instant::now(),
        None,
    )
    .unwrap();
    assert_eq!(lines[0], Said::own("The time in Norrath is not known yet."));
    assert_eq!(
        lines[1],
        Said::official("Earth Saturday, October 03, 2026 12:00:00")
    );
    testing::news(
        &mut state,
        [WorldEvent::TimeOfDay(eq_client_core::clock::GameTime {
            hour: 18,
            minute: 0,
            day: 3,
            month: 2,
            year: 3200,
        })],
    );
    let lines = answer(
        Asked::Time,
        state.world(),
        earth,
        &messages,
        TITANIUM,
        std::time::Instant::now(),
        None,
    )
    .unwrap();
    assert_eq!(
        lines[0],
        Said::official("Norrath Tuesday, February 3, 3200 - 6 PM")
    );
    // Without the strings, the client says it in its own words.
    let lines = answer(
        Asked::Location,
        state.world(),
        earth,
        &Messages::default(),
        TITANIUM,
        std::time::Instant::now(),
        None,
    )
    .unwrap();
    assert_eq!(lines, [Said::own("You stand at 1.00, 2.00, 3.00.")]);
    assert_eq!(Asked::typed("/LOCATION"), Some(Asked::Location));
    assert_eq!(Asked::typed("/time "), Some(Asked::Time));
    assert_eq!(Asked::typed("/timer"), None);
}

#[test]
fn the_mac_client_names_the_wire_hour_and_two_zones_are_timeless() {
    let messages = Messages::parse(
        "EQST0002
0 3
4036 Timeless
6706 Norrath %1
12389 Earth %1
",
    );
    let earth = jiff::civil::date(2026, 10, 3).at(12, 0, 0, 0);
    let time = |state: &OnlineState, messages: &Messages, installed| {
        answer(
            Asked::Time,
            state.world(),
            earth,
            messages,
            installed,
            std::time::Instant::now(),
            None,
        )
    };
    let mut state = OnlineState::new(true);
    testing::admit(&mut state, 1, testing::player(7));
    // Wire hour 13, the calendar's 12: the Mac client shows 1 PM.
    testing::news(
        &mut state,
        [WorldEvent::TimeOfDay(eq_client_core::clock::GameTime {
            hour: 12,
            minute: 0,
            day: 3,
            month: 2,
            year: 3200,
        })],
    );
    let lines = time(&state, &messages, EQMAC).unwrap();
    assert_eq!(
        lines[0],
        Said::official("Norrath February 3rd, 3200 - 1 PM")
    );
    assert_eq!(
        lines[1],
        Said::official("Earth Saturday, October 03, 2026 12:00:00")
    );
    let lines = time(&state, &messages, TITANIUM).unwrap();
    assert_eq!(
        lines[0],
        Said::official("Norrath Tuesday, February 3, 3200 - 12 PM")
    );
    // In zone 219 (`potimea`) both clients say their line alone.
    testing::news(
        &mut state,
        [WorldEvent::Entered {
            capabilities: eq_client_core::Capability::ALL.to_vec(),
            choices: Vec::new(),
            session_id: 1,
            zone: "potimea".into(),
            player: Box::new(testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    assert_eq!(
        time(&state, &messages, EQMAC),
        Ok(vec![Said::official("Timeless")])
    );
    assert_eq!(
        time(&state, &Messages::default(), EQMAC),
        Ok(vec![Said::own("The time can't be told here.")])
    );
    assert_eq!(
        time(&state, &messages, TITANIUM),
        Ok(vec![Said::official("Timeless")])
    );
}
