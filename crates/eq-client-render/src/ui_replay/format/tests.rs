use super::{read::Recording, *};
use eq_client_core::{WorldEvent, WorldUpdate};

fn control(id: &str) -> Control {
    Control {
        window: "inventory".into(),
        id: id.into(),
    }
}

fn setup() -> Setup {
    Setup {
        build: Some("0.0.0".into()),
        client: "Titanium".into(),
        size: UVec2::new(1600, 900),
        scale: 1.25,
        ui_scale: 0.9,
        windows: vec!["inventory".into()],
    }
}

/// Frames holding one of everything a recording can.
fn everything() -> Vec<Frame> {
    let keys = KEYS.into_iter().flat_map(|key| {
        [(true, false), (true, true), (false, false)].map(|(down, repeat)| Input::Key {
            key,
            down,
            repeat,
        })
    });
    let buttons = BUTTONS
        .into_iter()
        .flat_map(|(button, _)| [Input::Button(button, true), Input::Button(button, false)]);
    let quiet = |us| Frame { us, ..default() };
    let mut frames = vec![
        Frame {
            us: 16_667,
            input: [
                Input::Move(Vec2::new(10.5, 20.125)),
                Input::Leave,
                Input::Motion(Vec2::new(-3.0, 4.0)),
                Input::Wheel {
                    lines: true,
                    by: Vec2::NEG_Y,
                },
                Input::Wheel {
                    lines: false,
                    by: Vec2::new(0.0, 12.5),
                },
                Input::Focus(false),
                Input::Focus(true),
                Input::KeyboardLost,
            ]
            .into_iter()
            .chain(keys)
            .chain(buttons)
            .collect(),
            script: true,
            news: vec!["Game/PopupOpened".into(), "Connection/Connected".into()],
            on: Some((control("IW_DoneButton"), Vec2::new(0.25, 0.75))),
            did: vec![
                Outcome::Opened("bag-22".into()),
                Outcome::Closed("inventory".into()),
                Outcome::Clicked(control("#2.0.1")),
                Outcome::Admission(1),
                Outcome::Target(Some(3)),
                Outcome::Target(None),
                Outcome::Asks(Some(("Translocate".into(), 2))),
                Outcome::Asks(None),
                Outcome::Dialog(Some(1)),
                Outcome::Dialog(None),
            ],
        },
        quiet(5),
        quiet(6),
    ];
    // More quiet than one line holds, and quiet to the end.
    frames.extend((0..700).map(quiet));
    frames
}

#[test]
fn a_recording_reads_back_as_it_was_written() {
    let frames = everything();
    let lines = lines(&setup(), &frames);
    assert_eq!(lines.lines().count(), 4);
    let read = Recording::parse(&lines).unwrap();
    assert_eq!(read.setup, setup());
    assert_eq!(read.frames, frames);
}

#[test]
fn a_line_that_is_wrong_is_named() {
    let head = setup().line();
    for (line, says) in [
        ("{", "line 2: "),
        (
            r#"{"us":1,"input":[{"down":"thumb"}]}"#,
            "line 2: no mouse button is called \"thumb\"",
        ),
        (
            r#"{"us":1,"input":[{"key_down":"KeyÆ"}]}"#,
            "line 2: no key is called",
        ),
        (
            r#"{"us":1,"input":["shout"]}"#,
            "line 2: no input is called shout",
        ),
        (
            r#"{"us":1,"did":[{"sang":1}]}"#,
            "line 2: no outcome is called sang",
        ),
        (r#"{"input":[]}"#, "line 2: a frame has no length"),
    ] {
        let error = Recording::parse(&format!("{head}{line}\n")).unwrap_err();
        assert!(error.starts_with(says), "{error}");
    }
    let newer = head.replace("\"schema\":1", "\"schema\":2");
    assert_eq!(
        Recording::parse(&newer).unwrap_err(),
        "line 1: expected schema 1, not 2"
    );
}

#[test]
fn an_update_leaves_only_the_names_of_its_variants() {
    use eq_client_core::popups::{Popup, PopupOffer};
    let popup = WorldUpdate::Game(WorldEvent::PopupOpened(PopupOffer {
        session_id: 987,
        serial: 654,
        expires_at: None,
        popup: Popup {
            title: "Secret".into(),
            text: "Secret".into(),
            buttons: 0,
            duration: None,
            popup_id: 0,
            negative_id: 0,
            timeout_id: 0,
        },
    }));
    assert_eq!(kind(&popup), "Game/PopupOpened");
    let entered = WorldUpdate::Game(WorldEvent::Entered {
        capabilities: Vec::new(),
        choices: Vec::new(),
        session_id: 987,
        zone: "Secret".into(),
        player: Box::new(crate::online::testing::player(7)),
        far_clip: None,
        server: eq_client_core::stand_in_server(eq_client_core::GameDialect::default()),
        zone_id: 0,
    });
    assert_eq!(kind(&entered), "Game/Entered");
    let refused = WorldUpdate::Connection(eq_client_core::world::Link::Connected);
    assert_eq!(kind(&refused), "Connection/Connected");
    let coins = eq_client_core::Coins::default();
    let looting = WorldUpdate::Game(WorldEvent::Loot(eq_client_core::loot::LootUpdate::Opened {
        response: eq_client_core::loot::LootResponse::Normal,
        coins,
    }));
    assert_eq!(kind(&looting), "Game/Loot/Opened");
}

#[test]
fn a_control_s_name_keeps_only_an_identifier() {
    assert_eq!(identifier("IW_DoneButton"), "IW_DoneButton");
    assert_eq!(identifier("C:\\Users\\Someone"), "CUsersSomeone");
    assert_eq!(identifier(&"a".repeat(500)).len(), NAME);
}

#[test]
fn a_slower_run_takes_several_frames_at_once() {
    let frame = |us, input: &[Input], news: &[&str]| Frame {
        us,
        input: input.to_vec(),
        news: news.iter().map(|&news| news.into()).collect(),
        did: vec![Outcome::Dialog(None)],
        ..default()
    };
    let down = Input::Button(MouseButton::Left, true);
    let up = Input::Button(MouseButton::Left, false);
    let run = Recording {
        setup: setup(),
        frames: vec![
            frame(1, &[down], &["A"]),
            frame(2, &[], &["B", "A"]),
            frame(4, &[up], &[]),
        ],
    };
    let slow = run.joined(2);
    assert_eq!(slow.frames.len(), 2);
    assert_eq!(slow.frames[0].us, 3);
    assert_eq!(slow.frames[0].input, [down]);
    assert_eq!(slow.frames[0].news, ["A", "B", "A"]);
    assert_eq!(slow.frames[1].input, [up]);
    // The slower run need not do what the recorded one did.
    assert!(slow.frames.iter().all(|frame| frame.did.is_empty()));

    assert_eq!(run.news("A"), [0, 1]);
    let late = run.moved("A", 1, 2);
    assert_eq!(late.frames[1].news, ["B"]);
    assert_eq!(late.frames[2].news, ["A"]);
    assert_eq!(late.frames[0].news, ["A"]);
}
