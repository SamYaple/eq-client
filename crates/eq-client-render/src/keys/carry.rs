//! What goes on by itself once the chat line opens. As in the original, the
//! run and the turn whose keys are down then stay on when the keys are let
//! go, as autorun does (`0x494051`); [`eq_client_core::movement::frame::autorun`]
//! says what latches and what ends it. Here the held keys are read, at the
//! moment the line opened and not at the end of a slow frame.
use super::{KeyMap, Typing, movement, presses::Presses};
use crate::{
    navigation::NavigationKeys,
    script::{Script, input::BackgroundInput},
};
use bevy::{input::keyboard::KeyboardInput, prelude::*};
use eq_client_core::movement::keys::{Act, ActSet};
use std::collections::HashSet;

/// The chat line opening, on its way from the line to the movement.
#[derive(Default, Debug)]
pub(crate) struct Opening {
    /// Whether the line was open when it last read the keys.
    pub was_open: bool,
    /// The keys let go after the line opened, in a frame it opened in.
    pub let_go: Option<HashSet<KeyCode>>,
    /// The movement the player held as the line opened this frame, which
    /// goes on by itself.
    pub taken: ActSet,
}

/// The keys these events let go that were down before them.
pub(crate) fn let_go(events: &[KeyboardInput]) -> HashSet<KeyCode> {
    let mut pressed = HashSet::new();
    let mut released = HashSet::new();
    for event in events {
        if event.state.is_pressed() {
            if !event.repeat {
                pressed.insert(event.key_code);
            }
        } else if !pressed.contains(&event.key_code) {
            released.insert(event.key_code);
        }
    }
    released
}

/// Reads the movement held as the chat line opened this frame. It runs once
/// the line has taken its keys, and before the arrows forget theirs. A key
/// that only a script holds is not the player's to carry on when they open
/// the line.
pub(crate) fn take(
    mut typing: ResMut<Typing>,
    map: Res<KeyMap>,
    input: Res<ButtonInput<KeyCode>>,
    navigation: Res<NavigationKeys>,
    presses: Res<Presses>,
    script: Option<Res<Script>>,
    background: Option<Res<BackgroundInput>>,
) {
    let taken = typing.opening.let_go.take().map_or(ActSet::NONE, |let_go| {
        let mut held = navigation.sample(&input);
        for key in let_go {
            held.press(key);
        }
        if let Some(script) = script.filter(|_| typing.player_composes()) {
            for key in script.holds_alone(background.as_deref()) {
                held.reset(key);
            }
        }
        let held = movement::chorded_keyboard(&map, &held, &|key| presses.in_chord(key));
        let mut taken = ActSet::NONE;
        for act in Act::ALL {
            if Act::MOVING.contains(act) && held.held(act) {
                taken.insert(act);
            }
        }
        taken
    });
    if typing.opening.taken != taken {
        typing.opening.taken = taken;
    }
}
