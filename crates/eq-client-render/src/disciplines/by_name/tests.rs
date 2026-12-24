use super::super::listed;
use super::*;
use crate::online::{OnlineState, testing};
use eq_client_core::{
    CastCommand, ClientCommand,
    server_rules::Server,
    spell_tables::{Binding, Policy},
    stamp::Stamped,
};

/// A spell line: its number, name, mana cost, and the classes that get it
/// with their levels.
fn line(id: u32, name: &str, mana: u32, levels: &[(usize, u8)]) -> String {
    let mut fields: Vec<String> = vec!["0".into(); 217];
    fields[0] = id.to_string();
    fields[1] = name.into();
    fields[19] = mana.to_string();
    for field in &mut fields[104..120] {
        *field = "255".into();
    }
    for (class, level) in levels {
        fields[103 + class] = level.to_string();
    }
    fields[167] = "3".into();
    fields[168] = "1".into();
    fields.join("^")
}

/// The spell file the tests use, on a server that sends its own spell table
/// and has not yet done so.
fn names() -> SpellNames {
    let mut names = SpellNames::parse(
        &[
            line(100, "Resist Fire", 20, &[(1, 1)]),
            line(700, "Fearless Tune", 0, &[(8, 2)]),
            line(4499, "Defensive Discipline", 0, &[(1, 55)]),
            line(4501, "Precision Discipline", 0, &[(1, 57)]),
            line(4514, "Mighty Strike Discipline", 0, &[(1, 54)]),
            line(4589, "Barrier", 0, &[(1, 45)]),
            line(8601, "Resistant Discipline", 0, &[(1, 30), (8, 51)]),
            line(8608, "Resistant Discipline", 0, &[(1, 30), (8, 51)]),
            line(8609, "Fearless Discipline", 0, &[(1, 40), (8, 54)]),
        ]
        .join("\n"),
    );
    names.bind(Binding::new(Policy::Project1999));
    assert!(!names.ready());
    names
}

/// A player (7) of this class and level, who the server says knows these
/// disciplines, with someone else (20) targeted.
fn player(class: u32, level: u8, known: Option<&[u32]>) -> OnlineState {
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.class = Some(class);
    player.level = level;
    player.disciplines = known.map(<[u32]>::to_vec);
    testing::admit_on(&mut online, Server::Project1999, 1, player);
    testing::spawns(&mut online, vec![testing::pet(20, 0)]);
    online.select_target(Some(20));
    online
}

fn typed(online: &OnlineState, words: &str) -> Outcome {
    decide(online.world(), &names(), &Asked::Typed(words.into()))
}

fn cast(spell_id: u32) -> Outcome {
    Outcome::ByName { spell_id, own: 7 }
}

/// The one line said, and its colour.
fn said(outcome: Outcome) -> (String, Option<u32>) {
    match outcome {
        Outcome::Lines(mut lines) if lines.len() == 1 => {
            let line = lines.remove(0);
            (line.words.text, line.message_type)
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_word_picks_the_first_free_spell_of_the_class_it_begins_whatever_is_listed() {
    // Nothing listed, a list without it, and a list with the other one.
    for known in [None, Some(&[4499][..]), Some(&[8608][..])] {
        let online = player(1, 60, known);
        assert_eq!(typed(&online, "resistant"), cast(8601));
        assert_eq!(typed(&online, "RESIST now"), cast(8601));
        // Quote marks hold more than one word.
        assert_eq!(typed(&online, "\"mighty strike\""), cast(4514));
        // Any spell of the class that costs nothing counts.
        assert_eq!(typed(&online, "barr"), cast(4589));
    }
    // A bard's free song comes before the discipline.
    assert_eq!(typed(&player(8, 60, None), "fearless"), cast(700));
}

#[test]
fn every_word_of_the_usage_line_works_and_an_unknown_one_says_so() {
    let online = player(1, 60, None);
    assert_eq!(typed(&online, "mightystrike"), cast(4514));
    assert_eq!(typed(&online, "Precise"), cast(4501));
    // A paladin has no "precise" and gets no warrior spell.
    let (line, _) = said(typed(&player(3, 60, None), "precise"));
    assert_eq!(line, "Your class has no discipline called \"precise\".");
    assert!(matches!(typed(&online, "nothing"), Outcome::Lines(_)));
}

#[test]
fn too_low_a_level_is_said_and_never_falls_through_to_a_later_spell() {
    let low = player(1, 29, None);
    let line = (TOO_LOW.to_owned(), Some(13));
    assert_eq!(said(typed(&low, "resistant")), line);
    assert_eq!(said(typed(&player(1, 54, None), "defensive")), line);
    assert_eq!(typed(&player(1, 55, None), "defensive"), cast(4499));
}

#[test]
fn a_row_or_hotkey_sends_what_its_name_typed_sends() {
    let online = player(1, 60, Some(&[8608]));
    for (spell, sent) in [(8608, 8601), (8601, 8601), (4514, 4514)] {
        let asked = Asked::Use(spell);
        assert_eq!(
            super::super::decide(
                online.world(),
                &names(),
                &crate::hud::messages::Messages::default(),
                &asked,
                std::time::Instant::now()
            ),
            cast(sent)
        );
    }
}

#[test]
fn no_word_says_the_usage_and_asks_only_for_a_class_with_disciplines() {
    let usage = |class| match typed(&player(class, 1, None), "  ") {
        Outcome::Usage { lines, ask } => (
            lines
                .into_iter()
                .map(|line| {
                    assert_eq!(line.message_type, Some(0));
                    line.words.text
                })
                .collect::<Vec<_>>(),
            ask,
        ),
        other => panic!("{other:?}"),
    };
    for class in [1, 3, 4, 5, 7, 8, 9, 15] {
        let (lines, ask) = usage(class);
        assert!(ask && lines[0].starts_with("Usage:/discipline"), "{class}");
        let words: Vec<_> = usage_words(class).collect();
        assert_eq!(words[..2], ["resistant", "fearless"], "{class}");
        assert!(words.iter().all(|word| {
            word.len() >= 6 && word.bytes().all(|letter| letter.is_ascii_lowercase())
        }));
    }
    assert_eq!(usage(1).0.len(), 2);
    for class in [2, 6, 10, 11, 12, 13, 14, 16] {
        assert_eq!(usage(class), (vec![NO_CLASS.to_owned()], false));
    }
}

#[test]
fn the_window_lists_the_servers_own_or_else_the_usage_lines_within_the_level() {
    let shown = |online: &OnlineState| listed(online.world(), &names());
    assert_eq!(shown(&player(1, 60, Some(&[4589, 0, 4499]))), [4589, 4499]);
    // In the usage line's order, without Barrier or the second Resistant.
    for known in [None, Some(&[][..]), Some(&[0, 0][..])] {
        assert_eq!(
            shown(&player(1, 60, known)),
            [8601, 8609, 4501, 4499, 4514],
            "{known:?}"
        );
    }
    assert_eq!(shown(&player(1, 40, None)), [8601, 8609]);
    assert_eq!(shown(&player(1, 29, None)), Vec::<u32>::new());
    assert_eq!(shown(&player(2, 60, None)), Vec::<u32>::new());
    // A server that lists disciplines and lists none keeps the window empty.
    let mut elsewhere = OnlineState::new(true);
    let mut warrior = testing::player(7);
    warrior.level = 60;
    testing::admit(&mut elsewhere, 1, warrior);
    assert_eq!(shown(&elsewhere), Vec::<u32>::new());
}

#[test]
fn a_hotkey_can_hold_one_the_server_did_not_list() {
    use crate::outbox::knows_discipline;
    assert!(knows_discipline(player(1, 60, None).world(), 4499));
}

/// What one request sends.
fn sent(online: OnlineState, asked: Asked) -> Vec<CastCommand> {
    let (mut app, rx) = super::super::tests::running(online);
    app.insert_resource(names());
    super::super::tests::ask(&mut app, asked);
    rx.try_iter()
        .map(|command| match command {
            ClientCommand::Casting(Stamped { command, .. }) => command,
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn the_cast_goes_to_the_player_even_while_another_cast_waits() {
    for asked in [Asked::Typed("defensive".into()), Asked::Use(4499)] {
        let mut online = player(1, 60, None);
        testing::pending_cast(&mut online, Some(200));
        assert!(matches!(
            sent(online, asked)[..],
            [CastCommand::Discipline {
                spell_id: 4499,
                timer: 3,
                target_id: 7,
                ..
            }]
        ));
    }
}

#[test]
fn a_bare_line_asks_the_server_and_a_refused_word_sends_nothing() {
    let bare = |class| sent(player(class, 60, None), Asked::Typed(String::new()));
    assert!(matches!(bare(1)[..], [CastCommand::AskDisciplineReuse]));
    assert_eq!(bare(2), []);
    let too_low = sent(player(1, 29, None), Asked::Typed("resistant".into()));
    assert_eq!(too_low, []);
}
