//! Ordered keyboard routing through Bevy input and the client's typing stages.
//! Fabricated Window focus is logical routing evidence, not an OS focus check.
use super::*;
use crate::keys::Holder;
use crate::keys::{Act, Chord, Keys};
use bevy::input::{ButtonState, InputPlugin};
use bevy::window::PrimaryWindow;
use eq_client_core::movement::keys::Act as Movement;
use eq_client_core::{ClientCommand, OutboundChat};

#[derive(Default, Resource, Debug, PartialEq, Eq)]
struct GameInput {
    focused: bool,
    slot: bool,
    forward: bool,
}

fn app(detached: bool, draft: &str) -> (App, std::sync::mpsc::Receiver<ClientCommand>) {
    let (sender, receiver) = std::sync::mpsc::sync_channel(4);
    let mut online = OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(1));
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    crate::systems::configure_stages(&mut app);
    app.add_plugins(InputPlugin)
        .init_resource::<ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .insert_resource(crate::slash_commands::all())
        .init_resource::<crate::windows::pointer::Wheel>()
        .insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .init_resource::<GameInput>()
        .init_resource::<crate::navigation::NavigationKeys>()
        .add_systems(
            Update,
            (
                crate::keys::presses::capture,
                input,
                capture,
                crate::keys::carry::take,
                crate::navigation::update,
            )
                .chain()
                .in_set(crate::systems::Stage::Typing),
        )
        .add_systems(
            Update,
            (|keys: Keys, mut observed: ResMut<GameInput>| {
                *observed = GameInput {
                    focused: keys.has_keyboard(),
                    slot: keys.pressed(Act::Slot(0)),
                    forward: keys.has_keyboard()
                        && keys.map.holding(&keys.input, &[]).held(Act::Forward),
                };
            })
            .in_set(crate::systems::Stage::Input),
        );
    crate::keys::testing::bind(&mut app, Act::Forward, Chord::key(KeyCode::KeyW));
    crate::keys::testing::bind(&mut app, Act::Slot(0), Chord::key(KeyCode::Digit1));
    app.world_mut().spawn((
        Window {
            focused: true,
            ..default()
        },
        PrimaryWindow,
    ));
    let mut chat = app.world_mut().resource_mut::<ChatState>();
    chat.groups.select(WindowId::Chat, ChatTab::Say);
    if detached {
        chat.groups.detach(WindowId::Chat, ChatTab::Say).unwrap();
    }
    chat.draft.replace(draft);
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    (app, receiver)
}

fn key(code: KeyCode, down: bool, repeat: bool) -> KeyboardInput {
    let (logical_key, text) = match code {
        KeyCode::Enter => (Key::Enter, None),
        KeyCode::Escape => (Key::Escape, None),
        KeyCode::Slash => (Key::Character("/".into()), Some("/".into())),
        KeyCode::Digit1 => (Key::Character("1".into()), Some("1".into())),
        KeyCode::KeyW => (Key::Character("w".into()), Some("w".into())),
        KeyCode::ArrowUp => (Key::ArrowUp, None),
        KeyCode::ArrowDown => (Key::ArrowDown, None),
        KeyCode::ShiftLeft => (Key::Shift, None),
        KeyCode::ControlLeft => (Key::Control, None),
        // With Ctrl held, the window reports the letter's control character.
        KeyCode::KeyB => (Key::Character("b".into()), Some("\u{2}".into())),
        KeyCode::KeyV => (Key::Character("v".into()), Some("\u{16}".into())),
        KeyCode::KeyI => (Key::Character("i".into()), Some("i".into())),
        KeyCode::F1 => (Key::F1, None),
        KeyCode::AltLeft => (Key::Alt, None),
        // Windows reports a Left Alt letter's character too (WM_SYSCHAR).
        KeyCode::KeyK => (Key::Character("k".into()), Some("k".into())),
        // Alt Gr+Q on a German layout, reported with Ctrl and Alt held.
        KeyCode::KeyQ => (Key::Character("@".into()), Some("@".into())),
        _ => unreachable!(),
    };
    KeyboardInput {
        key_code: code,
        logical_key,
        text: text.filter(|_| down),
        state: if down {
            ButtonState::Pressed
        } else {
            ButtonState::Released
        },
        repeat,
        window: Entity::PLACEHOLDER,
    }
}

fn frame(app: &mut App, events: impl IntoIterator<Item = KeyboardInput>) {
    app.world_mut().write_message_batch(events);
    app.update();
}

fn assert_game(app: &App, focused: bool, slot: bool, forward: bool) {
    assert_eq!(
        app.world().resource::<GameInput>(),
        &GameInput {
            focused,
            slot,
            forward
        }
    );
}

fn assert_said(receiver: &std::sync::mpsc::Receiver<ClientCommand>, expected: &str) {
    assert!(matches!(receiver.try_recv().unwrap(),
        ClientCommand::SendChat(OutboundChat::Say(text)) if text == expected));
    assert!(receiver.try_recv().is_err());
}

#[test]
fn keys_after_enter_belong_to_game_without_changing_the_submitted_line() {
    for detached in [false, true] {
        let (mut app, receiver) = app(detached, "before");
        frame(
            &mut app,
            [
                key(KeyCode::Enter, true, false),
                key(KeyCode::Digit1, true, false),
                key(KeyCode::KeyW, true, false),
            ],
        );
        assert_said(&receiver, "before");
        assert_game(&app, true, true, true);
        assert_eq!(app.world().resource::<ChatState>().draft.text(), "");
    }
}

#[test]
fn keys_before_enter_and_their_repeats_stay_with_the_draft_until_a_fresh_press() {
    for detached in [false, true] {
        let (mut app, receiver) = app(detached, "before");
        frame(
            &mut app,
            [
                key(KeyCode::Digit1, true, false),
                key(KeyCode::KeyW, true, false),
                key(KeyCode::Enter, true, false),
            ],
        );
        assert_said(&receiver, "before1w");
        assert_game(&app, true, false, false);
        frame(
            &mut app,
            [
                key(KeyCode::Digit1, true, true),
                key(KeyCode::KeyW, true, true),
            ],
        );
        assert_game(&app, true, false, false);
        frame(
            &mut app,
            [
                key(KeyCode::Digit1, false, false),
                key(KeyCode::KeyW, false, false),
                key(KeyCode::Digit1, true, false),
                key(KeyCode::KeyW, true, false),
            ],
        );
        assert_game(&app, true, true, true);
    }
}

#[test]
fn a_slash_after_submission_opens_a_new_draft_in_the_same_window() {
    for detached in [false, true] {
        let (mut app, receiver) = app(detached, "before");
        let owner = app.world().resource::<ChatState>().groups.owner();
        frame(
            &mut app,
            [
                key(KeyCode::Enter, true, false),
                key(KeyCode::Slash, true, false),
            ],
        );
        assert_said(&receiver, "before");
        let chat = app.world().resource::<ChatState>();
        assert_eq!(chat.draft.text(), "/");
        assert_eq!(chat.groups.owner(), owner);
        assert_game(&app, false, false, false);
    }
}

#[test]
fn enter_repeat_neither_submits_an_opened_draft_nor_reopens_a_submitted_one() {
    let (mut app, receiver) = app(false, "before");
    frame(&mut app, [key(KeyCode::Enter, true, false)]);
    assert_said(&receiver, "before");
    frame(&mut app, [key(KeyCode::Enter, true, true)]);
    assert_game(&app, true, false, false);
    frame(
        &mut app,
        [
            key(KeyCode::Enter, false, false),
            key(KeyCode::Enter, true, false),
        ],
    );
    assert_game(&app, false, false, false);
    frame(
        &mut app,
        [
            key(KeyCode::Enter, true, true),
            key(KeyCode::Digit1, true, false),
        ],
    );
    assert_eq!(app.world().resource::<ChatState>().draft.text(), "1");
    assert_game(&app, false, false, false);
    assert!(receiver.try_recv().is_err());
}

#[test]
fn a_refused_enter_keeps_later_keys_in_the_draft_while_escape_releases_them() {
    let (mut app, receiver) = app(true, "/tell Friend");
    frame(
        &mut app,
        [
            key(KeyCode::Enter, true, false),
            key(KeyCode::Digit1, true, false),
        ],
    );
    assert_eq!(
        app.world().resource::<ChatState>().draft.text(),
        "/tell Friend1"
    );
    assert_game(&app, false, false, false);
    assert!(receiver.try_recv().is_err());
    frame(
        &mut app,
        [
            key(KeyCode::Escape, true, false),
            key(KeyCode::KeyW, true, false),
        ],
    );
    assert_game(&app, true, false, true);
    assert!(app.world().resource::<crate::keys::Typing>().escape_taken());
}

/// Sends a line from the composing window as a typed Enter does.
fn send(app: &mut App, text: &str) {
    app.world_mut()
        .resource_mut::<ChatState>()
        .draft
        .replace(text);
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    frame(
        app,
        [
            key(KeyCode::Enter, true, false),
            key(KeyCode::Enter, false, false),
        ],
    );
}

/// Shift with an arrow, pressed and let go; `repeat` adds a held repeat.
fn shifted(app: &mut App, arrow: KeyCode, repeat: bool) {
    let mut events = vec![
        key(KeyCode::ShiftLeft, true, false),
        key(arrow, true, false),
    ];
    if repeat {
        events.push(key(arrow, true, true));
    }
    events.extend([
        key(arrow, false, false),
        key(KeyCode::ShiftLeft, false, false),
    ]);
    frame(app, events);
}

fn shown(app: &App) -> String {
    app.world().resource::<ChatState>().draft.marked()
}

fn composing(app: &mut App) {
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
}

#[test]
fn shift_up_and_down_step_through_sent_lines_and_past_the_newest_clear_the_line() {
    let (mut app, receiver) = app(false, "");
    for text in ["a", "b", "c"] {
        send(&mut app, text);
        assert_said(&receiver, text);
    }
    composing(&mut app);
    app.world_mut()
        .resource_mut::<ChatState>()
        .draft
        .replace("unsent");
    let mut seen = Vec::new();
    for arrow in [
        KeyCode::ArrowUp,
        KeyCode::ArrowUp,
        KeyCode::ArrowUp,
        KeyCode::ArrowUp,
        KeyCode::ArrowDown,
        KeyCode::ArrowDown,
        KeyCode::ArrowDown,
    ] {
        shifted(&mut app, arrow, false);
        seen.push(shown(&app));
    }
    assert_eq!(seen, ["c|", "b|", "a|", "a|", "b|", "c|", "|"]);
    // Recalling sends nothing and leaves composition open.
    assert!(receiver.try_recv().is_err());
    assert!(app.world().resource::<crate::keys::Typing>().composing);
    // A camp or a lost session forgets them.
    app.world_mut().resource_mut::<ChatState>().end_session();
    shifted(&mut app, KeyCode::ArrowUp, false);
    assert_eq!(shown(&app), "|");
}

#[test]
fn a_recalled_line_is_edited_and_sent_once_while_repeats_and_plain_arrows_do_not_step() {
    let (mut app, receiver) = app(false, "");
    for text in ["a", "b"] {
        send(&mut app, text);
        assert_said(&receiver, text);
    }
    composing(&mut app);
    // A held repeat steps no further than the press.
    shifted(&mut app, KeyCode::ArrowUp, true);
    assert_eq!(shown(&app), "b|");
    // Plain Up and Down leave the line as it is.
    frame(
        &mut app,
        [
            key(KeyCode::ArrowUp, true, false),
            key(KeyCode::ArrowUp, false, false),
            key(KeyCode::ArrowDown, true, false),
            key(KeyCode::ArrowDown, false, false),
        ],
    );
    assert_eq!(shown(&app), "b|");
    frame(
        &mut app,
        [
            key(KeyCode::Digit1, true, false),
            key(KeyCode::Digit1, false, false),
            key(KeyCode::Enter, true, false),
            key(KeyCode::Enter, false, false),
        ],
    );
    assert_said(&receiver, "b1");
    // The edited line is now the newest.
    composing(&mut app);
    shifted(&mut app, KeyCode::ArrowUp, false);
    assert_eq!(shown(&app), "b1|");
}

/// Shuts the line as Escape does, which keeps what was typed.
fn shut(app: &mut App) {
    frame(
        app,
        [
            key(KeyCode::Escape, true, false),
            key(KeyCode::Escape, false, false),
        ],
    );
    assert!(!app.world().resource::<crate::keys::Typing>().composing);
}

#[test]
fn shift_up_opens_a_shut_line_with_the_last_sent_and_shift_down_an_empty_one() {
    let (mut app, receiver) = app(false, "");
    for text in ["a", "b"] {
        send(&mut app, text);
        assert_said(&receiver, text);
    }
    for (arrow, line) in [(KeyCode::ArrowUp, "b|"), (KeyCode::ArrowDown, "|")] {
        composing(&mut app);
        app.world_mut()
            .resource_mut::<ChatState>()
            .draft
            .replace("kept");
        shut(&mut app);
        // The arrow alone is the game's, and so is a held one's repeat.
        frame(
            &mut app,
            [
                key(arrow, true, false),
                key(KeyCode::ShiftLeft, true, false),
                key(arrow, true, true),
                key(arrow, false, false),
                key(KeyCode::ShiftLeft, false, false),
            ],
        );
        assert_eq!(shown(&app), "kept|");
        assert!(!app.world().resource::<crate::keys::Typing>().composing);
        shifted(&mut app, arrow, true);
        assert_eq!(shown(&app), line);
        assert!(app.world().resource::<crate::keys::Typing>().composing);
    }
    // With nothing sent, Up opens the line with what it had.
    app.world_mut().resource_mut::<ChatState>().end_session();
    app.world_mut()
        .resource_mut::<ChatState>()
        .draft
        .replace("kept");
    shut(&mut app);
    shifted(&mut app, KeyCode::ArrowUp, false);
    assert_eq!(shown(&app), "kept|");
    assert!(app.world().resource::<crate::keys::Typing>().composing);
    assert!(receiver.try_recv().is_err());
}

/// The movement the last frame took as the line opened.
fn taken(app: &App) -> Vec<Movement> {
    let taken = app.world().resource::<crate::keys::Typing>().opening.taken;
    Movement::ALL
        .into_iter()
        .filter(|act| taken.contains(*act))
        .collect()
}

/// With the line shut and these keys held for a frame.
fn walking(held: &[KeyCode]) -> (App, std::sync::mpsc::Receiver<ClientCommand>) {
    let (mut app, receiver) = app(false, "");
    shut(&mut app);
    crate::keys::testing::bind(&mut app, Act::Back, Chord::key(KeyCode::KeyI));
    for code in held {
        frame(&mut app, [key(*code, true, false)]);
    }
    assert_eq!(taken(&app), []);
    (app, receiver)
}

#[test]
fn every_key_that_opens_the_line_takes_the_movement_held_then() {
    let opens = [
        &[KeyCode::Enter][..],
        &[KeyCode::Slash],
        &[KeyCode::ShiftLeft, KeyCode::ArrowUp],
        &[KeyCode::ShiftLeft, KeyCode::ArrowDown],
    ];
    for keys in opens {
        for (held, acts) in [
            (&[KeyCode::KeyW][..], &[Movement::Forward][..]),
            (&[KeyCode::KeyI], &[Movement::Back]),
            (&[], &[]),
        ] {
            let (mut app, _receiver) = walking(held);
            frame(&mut app, keys.iter().map(|code| key(*code, true, false)));
            assert!(app.world().resource::<crate::keys::Typing>().composing);
            assert_eq!(taken(&app), acts, "{keys:?} {held:?}");
            // Once, in the frame it opened.
            frame(&mut app, []);
            assert_eq!(taken(&app), [], "{keys:?} {held:?}");
        }
    }
}

#[test]
fn the_arrow_that_opens_the_line_is_not_a_step_forward() {
    let (mut app, _receiver) = walking(&[]);
    crate::keys::testing::bind(&mut app, Act::Forward, Chord::key(KeyCode::ArrowUp));
    frame(
        &mut app,
        [
            key(KeyCode::ShiftLeft, true, false),
            key(KeyCode::ArrowUp, true, false),
        ],
    );
    assert_eq!(taken(&app), []);
    // Held before Shift and Enter, it is one.
    let (mut app, _receiver) = walking(&[]);
    crate::keys::testing::bind(&mut app, Act::Forward, Chord::key(KeyCode::ArrowUp));
    frame(&mut app, [key(KeyCode::ArrowUp, true, false)]);
    frame(&mut app, [key(KeyCode::Enter, true, false)]);
    assert_eq!(taken(&app), [Movement::Forward]);
}

#[test]
fn a_slow_frame_takes_what_was_held_at_the_moment_the_line_opened() {
    let [press, let_go] = [true, false].map(|down| key(KeyCode::KeyW, down, false));
    let [enter, enter_up] = [true, false].map(|down| key(KeyCode::Enter, down, false));
    // Let go after Enter in the same frame, still held as the line opened.
    let (mut app, _receiver) = walking(&[KeyCode::KeyW]);
    frame(&mut app, [enter.clone(), let_go.clone()]);
    assert_eq!(taken(&app), [Movement::Forward]);
    // Let go before it.
    let (mut app, _receiver) = walking(&[KeyCode::KeyW]);
    frame(&mut app, [let_go.clone(), enter.clone()]);
    assert_eq!(taken(&app), []);
    // Pressed and let go again after it: the line's, not a step.
    let (mut app, _receiver) = walking(&[]);
    frame(&mut app, [enter.clone(), press.clone(), let_go.clone()]);
    assert_eq!(taken(&app), []);
    // Pressed before it in the same frame.
    let (mut app, _receiver) = walking(&[]);
    frame(&mut app, [press, enter.clone(), let_go.clone()]);
    assert_eq!(taken(&app), [Movement::Forward]);
    // Opened and shut again within the frame.
    let (mut app, _receiver) = walking(&[KeyCode::KeyW]);
    frame(
        &mut app,
        [enter.clone(), enter_up.clone(), enter, enter_up, let_go],
    );
    assert!(!app.world().resource::<crate::keys::Typing>().composing);
    assert_eq!(taken(&app), [Movement::Forward]);
}

#[test]
fn a_line_opened_without_a_key_takes_the_movement_too() {
    let (mut app, _receiver) = walking(&[KeyCode::KeyW]);
    composing(&mut app);
    frame(&mut app, []);
    assert_eq!(taken(&app), [Movement::Forward]);
    frame(&mut app, []);
    assert_eq!(taken(&app), []);
}

#[test]
fn each_window_recalls_its_own_lines_without_moving_composition() {
    let (mut app, receiver) = app(true, "");
    let main = WindowId::Chat;
    let other = app
        .world()
        .resource::<ChatState>()
        .groups
        .detached()
        .next()
        .unwrap();
    let focus = |app: &mut App, window| {
        assert!(
            app.world_mut()
                .resource_mut::<ChatState>()
                .groups
                .focus(window)
        );
    };
    focus(&mut app, other);
    send(&mut app, "detached");
    assert_said(&receiver, "detached");
    focus(&mut app, main);
    composing(&mut app);
    shifted(&mut app, KeyCode::ArrowUp, false);
    assert_eq!(shown(&app), "|");
    assert_eq!(app.world().resource::<ChatState>().groups.owner(), main);
    focus(&mut app, other);
    shifted(&mut app, KeyCode::ArrowUp, false);
    assert_eq!(shown(&app), "detached|");
    assert_eq!(app.world().resource::<ChatState>().groups.owner(), other);
    // A closed window's lines go with it.
    app.world_mut()
        .resource_mut::<ChatState>()
        .groups
        .close(other);
    frame(&mut app, []);
    assert!(
        app.world_mut()
            .resource_mut::<ChatState>()
            .recall
            .older(other)
            .is_none()
    );
}

/// Which of the test's bound commands the key map saw freshly pressed:
/// Ctrl+B, Ctrl+V, a plain letter and F1.
#[derive(Default, Resource, Debug, PartialEq, Eq)]
struct Commands((bool, bool, bool, bool));

#[test]
fn the_open_line_passes_ctrl_chords_and_f_keys_on_and_keeps_letters_and_paste() {
    let (mut app, _receiver) = app(false, "before");
    crate::keys::testing::bind(
        &mut app,
        Act::Toggle(WindowId::Spellbook),
        Chord::ctrl(KeyCode::KeyB),
    );
    crate::keys::testing::bind(
        &mut app,
        Act::Toggle(WindowId::Inventory),
        Chord::ctrl(KeyCode::KeyV),
    );
    crate::keys::testing::bind(
        &mut app,
        Act::Toggle(WindowId::Map),
        Chord::key(KeyCode::KeyI),
    );
    crate::keys::testing::bind(
        &mut app,
        Act::Toggle(WindowId::Options),
        Chord::key(KeyCode::F1),
    );
    app.init_resource::<Commands>().add_systems(
        Update,
        (|keys: Keys, mut seen: ResMut<Commands>| {
            *seen = Commands((
                keys.pressed(Act::Toggle(WindowId::Spellbook)),
                keys.pressed(Act::Toggle(WindowId::Inventory)),
                keys.pressed(Act::Toggle(WindowId::Map)),
                keys.pressed(Act::Toggle(WindowId::Options)),
            ));
        })
        .in_set(crate::systems::Stage::Input),
    );
    let seen = |app: &App| app.world().resource::<Commands>().0;
    frame(
        &mut app,
        [
            key(KeyCode::ControlLeft, true, false),
            key(KeyCode::KeyB, true, false),
        ],
    );
    assert_eq!(seen(&app), (true, false, false, false));
    frame(
        &mut app,
        [
            key(KeyCode::KeyB, false, false),
            key(KeyCode::KeyV, true, false),
        ],
    );
    // Ctrl+V is the line's paste, not the key map's.
    assert_eq!(seen(&app), (false, false, false, false));
    frame(
        &mut app,
        [
            key(KeyCode::KeyV, false, false),
            key(KeyCode::ControlLeft, false, false),
            key(KeyCode::KeyI, true, false),
        ],
    );
    assert_eq!(seen(&app), (false, false, false, false));
    frame(
        &mut app,
        [
            key(KeyCode::KeyI, false, false),
            key(KeyCode::F1, true, false),
        ],
    );
    assert_eq!(seen(&app), (false, false, false, true));
    let chat = app.world().resource::<ChatState>();
    assert_eq!(chat.draft.text(), "beforei");
    assert!(app.world().resource::<crate::keys::Typing>().composing);
}

#[test]
fn the_open_line_passes_alt_chords_on_and_types_alt_gr() {
    let (mut app, _receiver) = app(false, "before");
    crate::keys::testing::bind(
        &mut app,
        Act::Toggle(WindowId::MusicPlayer),
        Chord::alt(KeyCode::KeyK),
    );
    crate::keys::testing::bind(
        &mut app,
        Act::Toggle(WindowId::Map),
        Chord {
            ctrl: true,
            ..Chord::alt(KeyCode::KeyQ)
        },
    );
    app.init_resource::<Commands>().add_systems(
        Update,
        (|keys: Keys, mut seen: ResMut<Commands>| {
            *seen = Commands((
                keys.pressed(Act::Toggle(WindowId::MusicPlayer)),
                keys.pressed(Act::Toggle(WindowId::Map)),
                false,
                false,
            ));
        })
        .in_set(crate::systems::Stage::Input),
    );
    let seen = |app: &App| app.world().resource::<Commands>().0;
    frame(
        &mut app,
        [
            key(KeyCode::AltLeft, true, false),
            key(KeyCode::KeyK, true, false),
        ],
    );
    assert_eq!(seen(&app), (true, false, false, false));
    assert_eq!(app.world().resource::<ChatState>().draft.text(), "before");
    frame(
        &mut app,
        [
            key(KeyCode::KeyK, false, false),
            key(KeyCode::ControlLeft, true, false),
            key(KeyCode::KeyQ, true, false),
        ],
    );
    // Alt Gr types its character and runs nothing.
    assert_eq!(seen(&app), (false, false, false, false));
    assert_eq!(app.world().resource::<ChatState>().draft.text(), "before@");
}

#[test]
fn bazaar_handoff_keeps_ordinary_chat_escape_consumption_frame_local() {
    let (mut app, receiver) = app(false, "Unrelated draft");
    frame(&mut app, [key(KeyCode::Escape, true, false)]);
    assert!(!app.world().resource::<crate::keys::Typing>().composing);
    assert!(app.world().resource::<crate::keys::Typing>().escape_taken());
    frame(&mut app, [key(KeyCode::Escape, false, false)]);
    assert!(!app.world().resource::<crate::keys::Typing>().escape_taken());
    frame(&mut app, [key(KeyCode::Enter, true, false)]);
    assert!(app.world().resource::<crate::keys::Typing>().composing);
    assert_eq!(
        app.world().resource::<ChatState>().draft.text(),
        "Unrelated draft"
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn bazaar_handoff_preserves_a_chat_drag_escape_and_clears_it_when_drag_releases() {
    let (mut app, receiver) = app(false, "Unrelated draft");
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = false;
    app.init_resource::<TabDrag>();
    app.world_mut().resource_mut::<TabDrag>().escaped = true;
    frame(&mut app, []);
    assert!(app.world().resource::<crate::keys::Typing>().escape_taken());
    app.world_mut().resource_mut::<TabDrag>().escaped = false;
    frame(&mut app, []);
    assert!(!app.world().resource::<crate::keys::Typing>().escape_taken());
    assert_eq!(
        app.world().resource::<ChatState>().draft.text(),
        "Unrelated draft"
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn bazaar_handoff_does_not_change_an_unrelated_local_editors_chat_exclusion() {
    let (mut app, receiver) = app(false, "Unrelated draft");
    {
        let mut typing = app.world_mut().resource_mut::<crate::keys::Typing>();
        typing.composing = false;
        typing.set(Holder::Notes, true);
    }
    frame(
        &mut app,
        [
            key(KeyCode::Enter, true, false),
            key(KeyCode::Slash, true, false),
        ],
    );
    assert!(!app.world().resource::<crate::keys::Typing>().composing);
    assert_eq!(
        app.world().resource::<ChatState>().draft.text(),
        "Unrelated draft"
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn bazaar_escape_handoff_is_consumed_once_even_without_an_editor_on_the_next_frame() {
    let (mut app, receiver) = app(false, "Unrelated draft");
    {
        let mut typing = app.world_mut().resource_mut::<crate::keys::Typing>();
        typing.composing = false;
        // Isolate the handoff consumer using the editor's one-frame output.
        // No editor system runs here to clear it on the consumer's behalf.
        typing.take_escape_early();
    }
    frame(&mut app, []);
    assert!(app.world().resource::<crate::keys::Typing>().escape_taken());
    assert!(!app.world().resource::<crate::keys::Typing>().escape_waits());
    frame(&mut app, []);
    assert!(!app.world().resource::<crate::keys::Typing>().escape_taken());
    assert_eq!(
        app.world().resource::<ChatState>().draft.text(),
        "Unrelated draft"
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn bazaar_escape_handoff_is_consumed_before_an_existing_other_owner_returns() {
    let (mut app, receiver) = app(false, "Unrelated draft");
    {
        let mut typing = app.world_mut().resource_mut::<crate::keys::Typing>();
        typing.composing = false;
        typing.set(Holder::Raid, true);
        typing.take_escape_early();
    }
    frame(&mut app, []);
    assert!(app.world().resource::<crate::keys::Typing>().escape_taken());
    assert!(!app.world().resource::<crate::keys::Typing>().escape_waits());
    frame(&mut app, []);
    assert!(!app.world().resource::<crate::keys::Typing>().escape_taken());
    assert!(
        app.world()
            .resource::<crate::keys::Typing>()
            .has(Holder::Raid)
    );
    assert_eq!(
        app.world().resource::<ChatState>().draft.text(),
        "Unrelated draft"
    );
    assert!(receiver.try_recv().is_err());
}
