//! Questions that change while the player answers them.
use super::*;
use eq_client_core::{
    Coins,
    confirmations::{AnswerCommand, ConsentCommand, ConsentId, ConsentKind, ConsentOffer},
    inventory::{InventoryCommand, InventoryItem, InventorySlot, InventoryUpdate},
    popups::{Popup, PopupOffer},
};

const POPUP: &str = "Game/PopupOpened";
const TRANSLOCATE: &str = "Game/TranslocateOffer";
const SNAPSHOT: &str = "Game/Inventory/Snapshot";
const QUEUED: &str = "Game/Inventory/Cursor";
const REMOVED: &str = "Game/Inventory/Remove";

/// Server dialogs, numbered from 1, each open this long.
fn popups(lifetime: Option<Duration>) -> News {
    let mut serial = 0;
    News::default().with(POPUP, move |now| {
        serial += 1;
        WorldUpdate::Game(WorldEvent::PopupOpened(PopupOffer {
            session_id: SESSION,
            serial,
            expires_at: lifetime.map(|lifetime| now + lifetime),
            popup: Popup {
                title: format!("Question {serial}"),
                text: "Example".into(),
                buttons: 1,
                duration: lifetime,
                popup_id: 10,
                negative_id: 0,
                timeout_id: 0,
            },
        }))
    })
}

/// Offers to be sent to another zone, numbered from 1.
fn translocates() -> News {
    let mut sequence = 0;
    News::default().with(TRANSLOCATE, move |now| {
        sequence += 1;
        let mut body = vec![0; 92];
        body[..4].copy_from_slice(&4_u32.to_le_bytes());
        body[4..8].copy_from_slice(&2000_u32.to_le_bytes());
        body[12..19].copy_from_slice(b"Example");
        WorldUpdate::Game(WorldEvent::TranslocateOffer(ConsentOffer {
            id: ConsentId {
                session_id: SESSION,
                kind: ConsentKind::Translocate,
                sequence,
            },
            offer: eq_client_core::confirmations::titanium_translocate(&body)
                .expect("the offer reads"),
            expires_at: now + Duration::from_secs(300),
        }))
    })
}

/// An item on the cursor that can go on the ground.
fn held(id: u32) -> InventoryItem {
    let mut item = crate::preview::items().swap_remove(0);
    item.slot = InventorySlot::CURSOR;
    item.bag_slots = 0;
    item.stack_count = None;
    item.details.id = id;
    item.rules.ground_drop_serial = std::num::NonZeroU32::new(id);
    item
}

/// Item 101 on the cursor and no coins; later item 102 comes in behind it and
/// takes its place.
fn cursor() -> News {
    let inventory = |update| WorldUpdate::Game(WorldEvent::Inventory(update));
    News::default()
        .with(SNAPSHOT, move |_| {
            inventory(InventoryUpdate::Snapshot(vec![held(101)]))
        })
        .with(QUEUED, move |_| {
            inventory(InventoryUpdate::Cursor(vec![held(102)]))
        })
        .with(REMOVED, move |_| {
            inventory(InventoryUpdate::Remove(InventorySlot::CURSOR))
        })
        .with("Game/Coins", |_| {
            WorldUpdate::Game(WorldEvent::Coins(Coins::default()))
        })
        .with("Game/CoinsElsewhere", |_| {
            WorldUpdate::Game(WorldEvent::CoinsElsewhere {
                cursor: Coins::default(),
                bank: Coins::default(),
                given: Coins::default(),
                offered: Coins::default(),
            })
        })
}

/// The server dialogs answered, by number, with the frame of each answer.
fn answered(run: &Run) -> Vec<(usize, u64)> {
    run.sent
        .iter()
        .filter_map(|(at, command)| match command {
            ClientCommand::Answer(answer) => match answer.command {
                AnswerCommand::Popup { serial, .. } => Some((*at, serial)),
                AnswerCommand::Resurrection { .. } => None,
            },
            _ => None,
        })
        .collect()
}

/// The translocates accepted, by number.
fn accepted(run: &Run) -> Vec<u64> {
    run.sent
        .iter()
        .filter_map(|(_, command)| match command {
            ClientCommand::Consent(consent) => match consent.command {
                ConsentCommand::Translocate {
                    offer_id,
                    accept: true,
                } => Some(offer_id.sequence),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// The items sent to the ground.
fn dropped(run: &Run) -> Vec<u32> {
    run.sent
        .iter()
        .filter_map(|(_, command)| match command {
            ClientCommand::Inventory(inventory) => match &inventory.command {
                InventoryCommand::Drop(drop) => Some(drop.item.details.id),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn play(recording: &Recording, news: News) -> Run {
    Stage::new(recording)
        .play(recording, news)
        .expect("the news is all supplied")
}

/// The frames in which the answer's button goes down and up in the two
/// recordings of a replaced question.
const DOWN: usize = 10;
const UP: usize = 14;

/// The recordings are what the recorder writes: a replay repeats them but for
/// where the pointer was, and one build repeats itself in every field.
#[test]
fn a_replay_repeats_its_recording_frame_for_frame() {
    for (name, news) in [
        ("dialog_replaced", (|| popups(None)) as fn() -> News),
        ("translocate_replaced", translocates),
        ("drop_declined", cursor),
    ] {
        let recording = recording(name);
        let first = play(&recording, news());
        let again = play(&recording, news());
        let lines = super::super::format::lines(&recording.setup, &first.frames);
        assert_eq!(
            first.difference(&recording),
            None,
            "{name} now reads:\n{lines}"
        );
        assert_eq!(
            Run::anywhere(&first.frames),
            Run::anywhere(&recording.frames),
            "{name} now reads:\n{lines}"
        );
        assert_eq!(first.frames, again.frames, "{name}");
        assert!(first.unlike.is_empty(), "{name}");
    }
}

/// The release and the replacement in one frame, or in two: the same events
/// in the same order, and only one of the runs answers.
#[test]
fn one_frame_decides_whether_the_dialog_is_answered() {
    let recording = recording("dialog_replaced");
    let across = recording.moved(POPUP, 1, UP + 1);
    let together = recording.moved(POPUP, 1, UP);
    assert_eq!(answered(&play(&across, popups(None))), [(UP, 1)]);
    let run = play(&together, popups(None));
    assert_eq!(answered(&run), []);
    // Both clicked: the click alone does not say the dialog was answered.
    assert_eq!(run.clicked().len(), 1);
    let words = run.difference(&recording).expect("the runs differ");
    assert!(
        words.starts_with("frame 14 is the first to differ:"),
        "{words}"
    );
}

#[test]
fn a_replacement_dialog_never_takes_the_answer_to_the_one_before() {
    let recording = recording("dialog_replaced");
    for to in DOWN - 2..=UP + 2 {
        let run = play(&recording.moved(POPUP, 1, to), popups(None));
        // Drawn before the press, the new dialog is the one answered.
        let expected = match to {
            ..DOWN => vec![(UP, 2)],
            DOWN..=UP => vec![],
            _ => vec![(UP, 1)],
        };
        assert_eq!(answered(&run), expected, "replaced in frame {to}");
    }
}

#[test]
fn a_replacement_translocate_never_takes_the_yes_to_the_one_before() {
    let recording = recording("translocate_replaced");
    for to in DOWN - 2..=UP + 2 {
        let run = play(&recording.moved(TRANSLOCATE, 1, to), translocates());
        let expected = match to {
            ..DOWN => vec![2],
            DOWN..=UP => vec![],
            _ => vec![1],
        };
        assert_eq!(accepted(&run), expected, "replaced in frame {to}");
    }
}

#[test]
fn a_slow_machine_answers_the_dialog_shown_once_or_not_at_all() {
    let recording = recording("dialog_replaced");
    for count in [2, 3, 5, 6, 9, 20] {
        let slow = recording.joined(count);
        let run = play(&slow, popups(None));
        let (offered, down) = (2 / count, DOWN / count);
        let (up, replaced) = (UP / count, 17 / count);
        let expected = if offered < down && up < replaced {
            vec![(up, 1)]
        } else {
            vec![]
        };
        assert_eq!(answered(&run), expected, "{count} frames as one");
        // A dialog that came with its own press was not there to press.
        assert_eq!(run.absent.is_empty(), offered < down, "{count}");
    }
}

/// The dialog's time runs out around the release, 192 ms after it came.
#[test]
fn a_dialog_that_expires_under_the_press_is_not_answered() {
    let recording = recording("dialog_replaced");
    for (lifetime, expected) in [
        (100, vec![]),
        (150, vec![]),
        (191, vec![]),
        (192, vec![(UP, 1)]),
        (300, vec![(UP, 1)]),
    ] {
        let run = play(&recording, popups(Some(Duration::from_millis(lifetime))));
        assert_eq!(answered(&run), expected, "open for {lifetime} ms");
    }
}

/// The frames of `drop_declined`: the question is asked, No goes down and
/// comes up.
const ASKED: usize = 12;
const NO_DOWN: usize = 20;
const NO_UP: usize = 24;

/// Plays the drop question and notes when its owner took the No.
fn declined(recording: &Recording) -> (Run, Vec<usize>) {
    let mut stage = Stage::new(recording);
    let mut question = None;
    let mut taken = Vec::new();
    let run = stage
        .watch(recording, cursor(), |at, world| {
            question = world
                .resource::<crate::confirm::Asked>()
                .question()
                .or(question);
            if question.is_some_and(|question| {
                world
                    .resource::<crate::inventory::InventoryState>()
                    .declined_drop(question)
            }) {
                taken.push(at);
            }
        })
        .expect("the news is all supplied");
    (run, taken)
}

/// The question closes 20 seconds after it is asked. When that is the frame
/// of the release, No is clicked and its owner still never takes it.
#[test]
fn a_no_clicked_as_the_drop_question_expires_is_not_taken() {
    let recording = recording("drop_declined");
    for expires in NO_DOWN - 1..=NO_UP + 2 {
        let mut timed = recording.joined(1);
        // The wait before the press makes up what the other frames leave.
        let others = timed.frames[ASKED + 1..=expires]
            .iter()
            .map(|frame| frame.us)
            .sum::<u64>();
        timed.frames[ASKED + 1].us += 20_000_000 - others;
        let (run, taken) = declined(&timed);
        // The first click asks the question.
        let clicked = run.clicked().len() == 2;
        assert_eq!(clicked, expires >= NO_UP, "expired in frame {expires}");
        let owned = if expires > NO_UP { vec![NO_UP] } else { vec![] };
        assert_eq!(taken, owned, "expired in frame {expires}");
        assert!(dropped(&run).is_empty(), "expired in frame {expires}");
        assert!(
            run.frames
                .iter()
                .any(|frame| frame.did.contains(&Outcome::Asks(None))),
            "expired in frame {expires}"
        );
    }
}

/// Another window in front leaves the question open, and it takes the answer
/// given behind that window or after the player comes back.
#[test]
fn the_drop_question_stays_open_while_another_window_is_in_front() {
    for back in [ASKED + 5, NO_UP + 2] {
        let mut recording = recording("drop_declined");
        recording.frames[ASKED + 2].input = vec![Input::Focus(false), Input::KeyboardLost];
        recording.frames[back].input = vec![Input::Focus(true)];
        let (run, taken) = declined(&recording);
        assert_eq!(taken, [NO_UP], "back in frame {back}");
        assert!(dropped(&run).is_empty(), "back in frame {back}");
        assert_eq!(run.difference(&recording), None, "back in frame {back}");
    }
}

/// Another item comes in behind the one asked about and takes its place
/// around the click on Yes. Only the item the question named ever goes, and
/// only if it is still there.
#[test]
fn a_yes_never_drops_the_item_that_came_up_behind_the_one_asked_about() {
    let mut recording = recording("drop_declined");
    for at in [NO_DOWN, NO_UP] {
        let (control, _) = recording.frames[at].on.as_mut().expect("on No");
        control.id = "Yes_Button".into();
    }
    for to in NO_DOWN - 1..=NO_UP + 2 {
        let replaced = recording.moved(QUEUED, 0, to).moved(REMOVED, 0, to);
        let run = play(&replaced, cursor());
        let expected = if to > NO_UP { vec![101] } else { vec![] };
        assert_eq!(dropped(&run), expected, "replaced in frame {to}");
    }
}

/// The buttons are elsewhere at another scale, and the press still finds the
/// recorded one.
#[test]
fn a_replay_at_another_scale_presses_the_same_control() {
    let mut recording = recording("dialog_replaced");
    recording.setup.size = UVec2::new(1600, 1200);
    recording.setup.scale = 1.25;
    recording.setup.ui_scale = 1.5;
    let run = play(&recording, popups(None));
    assert_eq!(run.unlike, Vec::<String>::new());
    assert_eq!(run.difference(&recording), None);
    assert_eq!(answered(&run), [(UP, 1)]);
    assert_ne!(run.frames[DOWN].input, recording.frames[DOWN].input);
}

#[test]
fn a_script_s_click_is_recorded_and_replays_as_the_mouse() {
    let mut recording = recording("translocate_replaced");
    recording.frames.truncate(DOWN);
    recording.frames.resize(
        40,
        Frame {
            us: 16_000,
            ..default()
        },
    );
    let mut stage = Stage::new(&recording);
    let steps =
        eq_client_script::Program::parse("wait(100)\nclick(\"answer\", \"yes\")\n", Path::new("."))
            .expect("the script reads");
    let config = crate::ViewerConfig::default();
    stage
        .app
        .insert_resource(crate::script::Script::for_viewer(steps, &config, true));
    let run = stage
        .play(&recording, translocates())
        .expect("the news is all supplied");
    let status = stage.app.world().resource::<crate::script::RunStatus>();
    assert_eq!(accepted(&run), [1], "{status:?}");
    recording.frames = run.frames;
    let input: Vec<_> = recording
        .frames
        .iter()
        .filter(|frame| frame.script)
        .flat_map(|frame| frame.input.iter().copied())
        .collect();
    assert_eq!(
        input,
        [
            Input::Button(MouseButton::Left, true),
            Input::Button(MouseButton::Left, false)
        ]
    );
    let again = play(&recording, translocates());
    assert_eq!(again.difference(&recording), None);
    assert_eq!(accepted(&again), [1]);
}

#[test]
fn a_replay_says_what_it_lacks() {
    let mut recording = recording("dialog_replaced");
    let error = Stage::new(&recording)
        .play(&recording, News::default())
        .expect_err("nothing supplies the dialogs");
    assert_eq!(
        error,
        "the replay is given no news of these kinds: {\"Game/PopupOpened\": 2}"
    );
    // Left out on purpose, there is no dialog to press.
    recording.setup.windows.push("not-a-window".into());
    let run = play(&recording, News::default().without(POPUP));
    assert_eq!(answered(&run), []);
    let words = run.difference(&recording).expect("the runs differ");
    assert!(
        words.starts_with("frame 2 is the first to differ:"),
        "{words}"
    );
    assert!(words.contains("not-a-window"), "{words}");
    assert_eq!(run.absent[0].0, DOWN);
}
