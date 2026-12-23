//! What goes on once the chat line opens: the player keeps going the way the
//! keys took them, frame for frame, until something ends it.
use super::handover::Play;
use super::physics::zone;
use super::*;
use crate::{Look, pose::Forward};
use eq_client_core::movement::physics::Physics;

const F: Act = Act::Forward;
const B: Act = Act::Back;

/// Level ground and open water: the floor, the player's height and what moves
/// them there.
const SCENES: [(f32, f32, Physics); 2] = [
    (10.0, 13.0, Physics::Ground),
    (-100.0, -20.0, Physics::Swim),
];

fn place(play: &Play) -> (Vec3, Quat) {
    (play.bench.drawn.translation, play.bench.drawn.rotation)
}

/// Whether the player goes anywhere or turns in this many frames, whatever
/// height they sink or rise to.
fn goes(play: &mut Play, frames: usize) -> bool {
    let before = place(play);
    play.frames(frames);
    let after = place(play);
    (after.0 - before.0).with_y(0.0).length() > 0.5 || before.1.angle_between(after.1) > 0.01
}

fn looks(play: &mut Play, held: bool) {
    play.bench.look = Some(Look { held, left: false });
}

#[test]
fn the_player_goes_on_exactly_as_with_the_keys_held() {
    for (floor, height, physics) in SCENES {
        for acts in [
            &[F][..],
            &[B],
            &[Act::TurnLeft],
            &[Act::TurnRight],
            &[F, Act::TurnLeft],
            &[B, Act::TurnRight],
            &[F, B],
            &[Act::CameraForward],
            &[Act::CameraRight],
            &[Act::CameraBack, Act::CameraLeft],
        ] {
            for look in [false, true] {
                let note = format!("{physics:?} {acts:?}, look {look}");
                let [mut held, mut let_go] = [0, 1].map(|_| {
                    let mut play = Play::new(zone(floor), height, 16, 0);
                    looks(&mut play, look);
                    play.hold(acts).frames(50);
                    play
                });
                let_go.bench.open_chat(acts);
                let_go.hold(&[]);
                for frame in 0..200 {
                    // The line closes on the way.
                    let_go.bench.typing = frame < 120;
                    held.frames(1);
                    let_go.frames(1);
                    assert_eq!(place(&held), place(&let_go), "{note}, frame {frame}");
                }
                assert_eq!(let_go.physics(), held.physics(), "{note}");
                // Camera-relative strokes keep the ordinary path.
                let camera = acts.iter().any(|act| {
                    [Act::CameraForward, Act::CameraRight, Act::CameraBack].contains(act)
                });
                assert!(camera || held.physics() == Some(physics), "{note}");
                let still = !goes(&mut held, 60);
                assert_eq!(!goes(&mut let_go, 60), still, "{note}");
                // This session told no speed for swimming backward.
                assert!(!still || physics == Physics::Swim && acts.contains(&B));
            }
        }
    }
}

#[test]
fn a_latched_run_is_drawn_by_the_way_it_goes() {
    for (acts, forward) in [(&[F][..], Forward::Run), (&[B], Forward::Back)] {
        let mut play = Play::new(zone(10.0), 13.0, 16, 0);
        play.hold(acts).frames(50);
        play.bench.open_chat(acts);
        play.hold(&[]).frames(60);
        assert_eq!(
            play.bench.controls.ground.current.unwrap().pose.forward,
            forward,
            "{acts:?}"
        );
    }
}

#[test]
fn a_press_that_goes_its_way_ends_it_once_the_line_has_closed() {
    for (latched, pressed, ends) in [
        (F, F, true),
        (F, B, true),
        (B, F, true),
        (B, B, true),
        (Act::CameraLeft, F, true),
        (Act::TurnLeft, Act::TurnRight, true),
        (Act::TurnLeft, F, false),
        (F, Act::TurnLeft, false),
        (F, Act::StrafeLeft, false),
        (B, Act::Jump, false),
    ] {
        let mut play = Play::new(zone(10.0), 13.0, 16, 0);
        play.hold(&[latched]).frames(50);
        play.bench.open_chat(&[latched]);
        play.hold(&[]).frames(30);
        play.bench.typing = false;
        play.frames(30);
        play.hold(&[pressed]).frames(10);
        play.hold(&[]).frames(60);
        assert_eq!(goes(&mut play, 60), !ends, "{latched:?}, then {pressed:?}");
    }
}

#[test]
fn opening_chat_at_rest_or_on_a_strafe_starts_nothing() {
    for acts in [&[][..], &[Act::StrafeLeft], &[Act::Jump]] {
        let mut play = Play::new(zone(10.0), 13.0, 16, 0);
        play.hold(acts).frames(50);
        play.bench.open_chat(acts);
        play.hold(&[]).frames(100);
        assert!(!goes(&mut play, 60), "{acts:?}");
    }
}

#[test]
fn a_change_of_posture_or_a_seat_ends_what_was_latched() {
    type Change = fn(&mut Play);
    let changes: [(&str, Change); 3] = [
        ("duck", |play| play.duck(true)),
        ("seat", |play| play.bench.controls.take_seat()),
        ("autorun key", |play| {
            play.bench.typing = false;
            play.hold(&[Act::Autorun]);
        }),
    ];
    for acts in [&[F][..], &[B], &[Act::TurnLeft]] {
        for (name, change) in changes {
            let mut play = Play::new(zone(10.0), 13.0, 16, 0);
            play.hold(acts).frames(50);
            play.bench.open_chat(acts);
            play.hold(&[]).frames(30);
            change(&mut play);
            play.frames(1).hold(&[]).frames(60);
            assert!(!goes(&mut play, 60), "{acts:?}, {name}");
        }
    }
}

#[test]
fn a_change_of_speed_leaves_what_was_latched() {
    let mut play = Play::new(zone(10.0), 13.0, 16, 0);
    play.hold(&[B]).frames(50);
    play.bench.open_chat(&[B]);
    play.hold(&[]).frames(30);
    play.regrant(1.3);
    play.frames(30);
    assert!(goes(&mut play, 60));
    play.bench.controls.rebase();
    assert_eq!(play.bench.controls.choices.latched(), ActSet::of(&[B]));
}

#[test]
fn a_script_that_moves_the_player_does_not_go_on_backwards() {
    let mut play = Play::new(zone(10.0), 13.0, 16, 0);
    play.hold(&[B]).frames(50);
    play.bench.open_chat(&[B]);
    play.hold(&[]).frames(30);
    play.bench.script.acts = ActSet::of(&[Act::TurnLeft]);
    play.frames(1);
    assert_eq!(play.bench.controls.choices.latched(), ActSet::NONE);
}
