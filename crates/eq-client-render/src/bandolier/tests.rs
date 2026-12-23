use super::*;
use crate::chat::commands::testing::typed_in;
use eq_client_core::{WorldEvent, bandolier::BandolierSet};

fn set(name: &str) -> Option<BandolierSet> {
    (!name.is_empty()).then(|| BandolierSet {
        name: name.into(),
        items: [const { None }; SET_ITEMS],
    })
}

fn told(names: [&str; SETS]) -> Bandolier {
    Bandolier::Told(Box::new(names.map(set)))
}

/// What the command does with these words, or whether it says this.
fn does(words: &str, sets: &Bandolier) -> Result<BandolierCommand, String> {
    asked(words, sets, None).map_err(|said| said.words.text)
}

#[test]
fn a_set_is_found_by_name_in_any_case_or_by_its_number_and_never_guessed() {
    let sets = told(["Melee", "Sword and board", "", "1"]);
    let swap = |set| Ok(BandolierCommand::Swap { set });
    assert_eq!(does("activate melee", &sets), swap(0));
    assert_eq!(does("ACTIVATE 'sword AND board'", &sets), swap(1));
    assert_eq!(does("Activate \"Sword and board\" more", &sets), swap(1));
    assert_eq!(does("activate 0", &sets), swap(0));
    // A set's name comes before a number.
    assert_eq!(does("activate 1", &sets), swap(3));
    assert_eq!(
        does("delete Melee", &sets),
        Ok(BandolierCommand::Clear { set: 0 })
    );
    // The program would delete set 0 for each of these. The third set is
    // empty, and only the first word counts without quotes.
    for word in ["Mele", "2", "4", "-1", "Sword and board"] {
        let refused = does(&format!("delete {word}"), &sets).unwrap_err();
        assert!(
            refused.starts_with("You have no bandolier set named "),
            "{refused}"
        );
    }
}

#[test]
fn a_save_goes_over_exactly_its_name_or_into_the_first_empty_set() {
    let sets = told(["Melee", "", "Bow", ""]);
    let save = |set, name: &str| {
        Ok(BandolierCommand::Save {
            set,
            name: name.into(),
        })
    };
    assert_eq!(does("add Bow", &sets), save(2, "Bow"));
    assert_eq!(does("add bow", &sets), save(1, "bow"));
    assert_eq!(does("add 'Two words'", &sets), save(1, "Two words"));
    let full = told(["A", "B", "C", "D"]);
    assert_eq!(does("add B", &full), save(1, "B"));
    let refused = asked("add E", &full, None).unwrap_err();
    assert_eq!(refused.words.text, FULL.1);
    assert_eq!(refused.message_type, Some(REFUSED_COLOUR));
}

#[test]
fn anything_else_shows_the_usage_line() {
    let sets = told(["Melee", "", "", ""]);
    for words in ["", "  ", "add", "delete", "activate ''", "swap Melee", "?"] {
        let said = asked(words, &sets, None).unwrap_err();
        assert_eq!(said.words.text, USAGE.1, "{words}");
        assert_eq!(said.message_type, Some(USAGE_COLOUR));
    }
}

#[test]
fn a_hotbuttons_line_finds_its_own_set_again() {
    let names = ["Melee", "Sword and board", "Bob's 2nd", "a 'b' \"c\""];
    let sets = told(names);
    for (place, name) in (0..).zip(names) {
        let line = hot_button_line(place, name, None);
        let words = line.strip_prefix("/bandolier ").unwrap();
        assert_eq!(
            does(words, &sets),
            Ok(BandolierCommand::Swap { set: place }),
            "{line}"
        );
    }
    assert_eq!(
        hot_button_line(1, "Sword and board", None),
        "/bandolier Activate \"Sword and board\""
    );
}

#[test]
fn a_swap_without_room_says_the_programs_line() {
    let messages = Messages::parse("EQST0002\n0 1\n9342 No room for that.\n");
    let said = refusal("own words", Some(9342), Some(&messages));
    assert_eq!(said.words.text, "No room for that.");
    assert_eq!(said.message_type, Some(REFUSED_COLOUR));
    assert_eq!(
        refusal("own words", None, Some(&messages)),
        "own words".into()
    );
}

/// An app that answers `/bandolier`, in a world that has one or not.
fn typing(capabilities: Vec<Capability>) -> (App, std::sync::mpsc::Receiver<ClientCommand>) {
    use crate::online::testing;
    let mut app = crate::testing::app();
    let (sender, received) = std::sync::mpsc::sync_channel(8);
    app.insert_resource(Outbox::new(Some(sender)))
        .add_systems(Update, command);
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    testing::news(
        &mut online,
        [WorldEvent::Entered {
            capabilities,
            choices: Vec::new(),
            session_id: 5,
            zone: "fixture".into(),
            player: Box::new(testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    testing::connect(&mut online, true);
    (app, received)
}

fn last_line(app: &App) -> Option<String> {
    let chat = app.world().resource::<ChatState>();
    let lines = chat.history.lines(eq_client_core::chat::ChatTab::All);
    lines.last().map(|(_, line)| line.message.text.clone())
}

#[test]
fn the_typed_command_waits_for_the_sets_and_says_where_there_are_none() {
    let (mut app, received) = typing(Vec::new());
    typed_in(&mut app, "/bandolier activate Melee").unwrap();
    app.update();
    assert!(received.try_recv().is_err());
    assert_eq!(last_line(&app).unwrap(), "This server has no bandolier.");

    let (mut app, received) = typing(vec![Capability::Bandoliers, Capability::BandolierSwap]);
    typed_in(&mut app, "/bandolier activate Melee").unwrap();
    app.update();
    assert!(received.try_recv().is_err());
    assert!(last_line(&app).unwrap().contains("not told"));
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Bandoliers(Box::new(
            ["Melee", "", "", ""].map(set),
        ))],
    );
    // Two in a row are both sent, in order.
    typed_in(&mut app, "/BANDOLIER delete Melee").unwrap();
    typed_in(&mut app, "/bandolier activate Melee").unwrap();
    app.update();
    let sent: Vec<_> = received
        .try_iter()
        .map(|command| match command {
            ClientCommand::Bandolier(command) => {
                assert_eq!(command.stamp.session_id, 5);
                command.command
            }
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        sent,
        [
            BandolierCommand::Clear { set: 0 },
            BandolierCommand::Swap { set: 0 }
        ]
    );
}
