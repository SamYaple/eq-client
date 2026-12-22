use super::{super::stage::Stage, *};
use crate::ui_replay::{
    format::read::Recording,
    stage::{News, Run},
};

/// A character in the world with no windows open, and one frame for each of
/// these inputs.
fn frames(inputs: &[Input]) -> Recording {
    Recording {
        setup: Setup {
            size: UVec2::new(1280, 720),
            scale: 1.0,
            ui_scale: 1.0,
            ..default()
        },
        frames: inputs
            .iter()
            .map(|input| Frame {
                us: 16_000,
                input: vec![*input],
                ..default()
            })
            .collect(),
    }
}

const fn key(key: KeyCode, down: bool) -> Input {
    Input::Key {
        key,
        down,
        repeat: false,
    }
}

fn play(recording: &Recording) -> Run {
    Stage::new(recording)
        .play(recording, News::default())
        .unwrap()
}

fn recorded(run: &Run) -> Vec<Input> {
    run.frames
        .iter()
        .flat_map(|frame| frame.input.iter().copied())
        .collect()
}

#[test]
fn what_the_player_types_is_left_out() {
    use KeyCode::{Backspace, Enter, KeyI, KeyS};
    let run = play(&frames(&[
        // I opens and closes the inventory while nothing is being typed.
        key(KeyI, true),
        key(KeyI, false),
        key(KeyI, true),
        key(KeyI, false),
        // Enter starts a chat line, and I and S are then its letters.
        key(Enter, true),
        key(Enter, false),
        key(KeyI, true),
        key(KeyI, false),
        key(KeyS, true),
        key(KeyS, false),
        key(Backspace, true),
        key(Backspace, false),
        // The key that ends the line, and one still down from inside it.
        key(KeyI, true),
        key(Enter, true),
        key(Enter, false),
        key(KeyI, false),
        key(KeyI, true),
    ]));
    assert_eq!(
        recorded(&run),
        [
            key(KeyI, true),
            key(KeyI, false),
            key(KeyI, true),
            key(KeyI, false),
            key(Enter, true),
            key(Enter, false),
            key(Backspace, true),
            key(Backspace, false),
            key(Enter, true),
            key(Enter, false),
            key(KeyI, true),
        ]
    );
}

/// A box keeps its keys out even when it takes the keyboard and gives it
/// back within one frame.
#[test]
fn what_any_other_box_takes_is_left_out() {
    use crate::keys::{Holder, Typing};
    let pressed = [
        key(KeyCode::KeyI, true),
        key(KeyCode::KeyI, false),
        key(KeyCode::Tab, true),
        key(KeyCode::Tab, false),
    ];
    let recording = frames(&pressed);
    for held in [false, true] {
        let mut stage = Stage::new(&recording);
        if held {
            stage.app.add_systems(Update, |mut typing: ResMut<Typing>| {
                typing.set(Holder::Notes, true);
                typing.set(Holder::Notes, false);
            });
        }
        let run = stage.play(&recording, News::default()).unwrap();
        let kept = if held { &pressed[2..] } else { &pressed };
        assert_eq!(recorded(&run), kept);
    }
}

/// A name and a password are typed before a character is in the world.
#[test]
fn nothing_is_recorded_before_a_character_plays() {
    use KeyCode::{Enter, KeyI, Tab};
    let mut stage = Stage::before_play(&frames(&[]).setup);
    stage.record();
    for input in [
        key(KeyI, true),
        key(KeyI, false),
        key(Tab, true),
        key(Tab, false),
        // Still down as the character enters.
        key(Enter, true),
        key(KeyI, true),
    ] {
        assert_eq!(stage.frame(input), []);
    }
    stage.enter();
    let after = [key(Enter, false), key(KeyI, false), key(Tab, true)];
    let entries: Vec<_> = after
        .map(|input| stage.frame(input))
        .into_iter()
        .flatten()
        .collect();
    assert!(matches!(entries[0], Entry::Setup(_)), "{:?}", entries[0]);
    let keys: Vec<_> = entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Frame(frame) => Some(&frame.input),
            Entry::Setup(_) => None,
        })
        .flatten()
        .filter(|input| matches!(input, Input::Key { .. }))
        .collect();
    assert_eq!(keys, [&key(Tab, true)]);
}

#[test]
fn a_key_that_runs_nothing_is_left_out() {
    let run = play(&frames(&[
        key(KeyCode::Pause, true),
        key(KeyCode::Pause, false),
        key(KeyCode::ShiftLeft, true),
        key(KeyCode::ShiftLeft, false),
    ]));
    assert_eq!(
        recorded(&run),
        [
            key(KeyCode::ShiftLeft, true),
            key(KeyCode::ShiftLeft, false)
        ]
    );
}

#[test]
fn movement_in_a_frame_is_kept_as_where_it_ended() {
    let mut tape = Tape::new(sync_channel(1).0, None);
    let press = Input::Button(MouseButton::Left, true);
    for input in [
        Input::Move(Vec2::ONE),
        Input::Motion(Vec2::ONE),
        Input::Move(Vec2::splat(2.0)),
        Input::Motion(Vec2::ONE),
        press,
        Input::Motion(Vec2::ONE),
        Input::Move(Vec2::splat(3.0)),
    ] {
        tape.input(input);
    }
    assert_eq!(
        tape.frame.input,
        [
            Input::Move(Vec2::splat(2.0)),
            Input::Motion(Vec2::splat(2.0)),
            press,
            Input::Motion(Vec2::ONE),
            Input::Move(Vec2::splat(3.0)),
        ]
    );
}

#[test]
fn a_recording_stops_at_its_limit_and_play_goes_on() {
    let (entries, received) = sync_channel(4);
    let mut tape = Tape::new(entries, None);
    let mut written = Vec::new();
    let line = Setup::default().line();
    tape.send(Entry::Setup(Setup::default()));
    tape.send(Entry::Setup(Setup::default()));
    let error = write(&received, &mut written, line.len()).unwrap_err();
    assert_eq!(error.to_string(), "it reached its size limit");
    assert_eq!(String::from_utf8(written).unwrap(), line);
    drop(received);
    tape.send(Entry::Frame(Frame::default()));
    assert!(tape.entries.is_none());
}

#[test]
fn a_recording_ends_when_the_disk_falls_behind() {
    let (entries, received) = sync_channel(1);
    let mut tape = Tape::new(entries, None);
    let frame = |us| Frame { us, ..default() };
    for us in 1..=3 {
        tape.send(Entry::Frame(frame(us)));
    }
    assert_eq!(
        received.iter().collect::<Vec<_>>(),
        [Entry::Frame(frame(1))]
    );
}

/// The file the client writes is whole once the client has gone, and reads
/// back.
#[test]
fn a_run_leaves_a_whole_file() {
    let scratch = crate::profile_files::Scratch::new();
    let file = create(&scratch.0).unwrap();
    let (entries, received) = sync_channel(4);
    let writer = std::thread::spawn(move || write(&received, file, LIMIT).unwrap());
    let mut tape = Tape::new(entries, Some(writer));
    let quiet = Frame { us: 7, ..default() };
    tape.send(Entry::Setup(Setup::default()));
    tape.send(Entry::Frame(quiet.clone()));
    drop(tape);
    let file = std::fs::read_dir(&scratch.0).unwrap().next().unwrap();
    let lines = std::fs::read_to_string(file.unwrap().path()).unwrap();
    let read = Recording::parse(&lines).unwrap();
    assert_eq!(read.setup, Setup::default());
    assert_eq!(read.frames, [quiet]);
}
