//! Native chords keep their press-time modifiers until gameplay consumes them.
use super::Chord;
use bevy::{
    input::keyboard::{Key, KeyboardInput},
    prelude::*,
};
use std::collections::BTreeSet;

#[derive(Resource, Default)]
pub(crate) struct Presses(Vec<Chord>, BTreeSet<KeyCode>);

impl Presses {
    /// Physical press edges still govern consumption; scripts without native
    /// events use their synthetic keyboard's current modifiers.
    pub(super) fn matches(&self, chord: Chord, keys: &ButtonInput<KeyCode>) -> bool {
        keys.just_pressed(chord.key)
            && if self.0.iter().any(|pressed| pressed.key == chord.key) {
                self.0.contains(&chord)
            } else {
                chord.modifiers_held(keys)
            }
    }

    /// Whether this key went down in a chord another action owns and is
    /// still down: it runs that action only, so movement leaves it alone.
    pub(crate) fn in_chord(&self, key: KeyCode) -> bool {
        self.1.contains(&key)
    }

    /// The first native chord for an assignment, or the synthetic key state.
    pub(super) fn chord(&self, key: KeyCode, keys: &ButtonInput<KeyCode>) -> Chord {
        self.0
            .iter()
            .find(|chord| chord.key == key)
            .copied()
            .unwrap_or(Chord {
                key,
                ctrl: keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]),
                shift: keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]),
                alt: keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]),
            })
    }
}

/// Snapshot before text fields or binding capture consume keyboard events.
pub(crate) fn capture(
    mut events: MessageReader<KeyboardInput>,
    logical: Res<ButtonInput<Key>>,
    mut presses: ResMut<Presses>,
    map: Option<Res<super::KeyMap>>,
) {
    let events: Vec<_> = events.read().cloned().collect();
    presses.0.clear();
    for (event, held) in events
        .iter()
        .zip(super::modifiers::snapshots(&events, &logical))
    {
        if !event.state.is_pressed() {
            presses.1.remove(&event.key_code);
            continue;
        }
        if event.repeat {
            continue;
        }
        let chord = Chord {
            key: event.key_code,
            ctrl: held[0],
            shift: held[1],
            alt: held[2],
        };
        presses.0.push(chord);
        // A chord runs only its own action (Adam 12-08): a movement key
        // that went down as another action's chord doesn't move.
        // A press outside such a chord clears it, should its release have
        // been missed (focus lost with the chord held).
        if map
            .as_deref()
            .and_then(|map| map.owner(chord))
            .is_some_and(|owner| !super::movement::moves(owner))
        {
            presses.1.insert(event.key_code);
        } else {
            presses.1.remove(&event.key_code);
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::keys::Act;
    use bevy::input::ButtonState;

    /// A complete native chord can arrive before the next frame.
    pub(crate) fn chord_events(key_code: KeyCode, character: &str) -> [KeyboardInput; 4] {
        let event = |key_code, logical_key, state| KeyboardInput {
            key_code,
            logical_key,
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        };
        [
            event(KeyCode::ControlLeft, Key::Control, ButtonState::Pressed),
            event(
                key_code,
                Key::Character(character.into()),
                ButtonState::Pressed,
            ),
            event(
                key_code,
                Key::Character(character.into()),
                ButtonState::Released,
            ),
            event(KeyCode::ControlLeft, Key::Control, ButtonState::Released),
        ]
    }

    /// A key going down or up, with nothing typed.
    fn key(key_code: KeyCode, logical_key: Key, pressed: bool) -> KeyboardInput {
        KeyboardInput {
            key_code,
            logical_key,
            state: if pressed {
                ButtonState::Pressed
            } else {
                ButtonState::Released
            },
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        }
    }

    #[test]
    fn a_movement_key_that_goes_down_in_another_chord_stays_out_of_movement() {
        let mut app = App::new();
        app.init_resource::<Presses>()
            .init_resource::<ButtonInput<Key>>()
            .insert_resource(crate::keys::KeyMap::default())
            .add_message::<KeyboardInput>()
            .add_systems(Update, capture);
        let w = || Key::Character("w".into());
        // Ctrl+W runs /who only: W, held on, doesn't walk.
        app.world_mut().write_message_batch([
            key(KeyCode::ControlLeft, Key::Control, true),
            key(KeyCode::KeyW, w(), true),
        ]);
        app.update();
        assert!(app.world().resource::<Presses>().in_chord(KeyCode::KeyW));
        // Letting Ctrl go doesn't make it walk; letting W go ends it.
        app.world_mut()
            .write_message(key(KeyCode::ControlLeft, Key::Control, false));
        app.update();
        assert!(app.world().resource::<Presses>().in_chord(KeyCode::KeyW));
        app.world_mut()
            .write_message(key(KeyCode::KeyW, w(), false));
        app.update();
        assert!(!app.world().resource::<Presses>().in_chord(KeyCode::KeyW));
        // W held first walks on when Ctrl joins it, as for Ctrl+R's walk
        // toggle; a chord no action owns, Shift+W, walks too.
        app.world_mut().write_message_batch([
            key(KeyCode::KeyW, w(), true),
            key(KeyCode::ControlLeft, Key::Control, true),
        ]);
        app.update();
        assert!(!app.world().resource::<Presses>().in_chord(KeyCode::KeyW));
        app.world_mut().write_message_batch([
            key(KeyCode::ControlLeft, Key::Control, false),
            key(KeyCode::KeyW, w(), false),
            key(KeyCode::ShiftLeft, Key::Shift, true),
            key(KeyCode::KeyW, w(), true),
        ]);
        app.update();
        assert!(!app.world().resource::<Presses>().in_chord(KeyCode::KeyW));
        // The movement view of the keys leaves a chorded key out.
        let map = crate::keys::KeyMap::default();
        let mut physical = ButtonInput::default();
        physical.press(KeyCode::KeyW);
        let board = |in_chord: bool| {
            crate::keys::movement::chorded_keyboard(&map, &physical, &|_| in_chord)
                .held(eq_client_core::movement::keys::Act::Forward)
        };
        assert!(board(false));
        assert!(!board(true));
    }

    #[test]
    fn a_complete_chord_uses_its_press_modifiers_and_respects_consumption() {
        let mut app = App::new();
        app.init_resource::<Presses>()
            .init_resource::<ButtonInput<Key>>()
            .add_message::<KeyboardInput>()
            .add_systems(Update, capture);
        app.world_mut()
            .write_message_batch(chord_events(KeyCode::Digit1, "1"));
        let mut physical = ButtonInput::default();
        physical.press(KeyCode::Digit1);
        physical.release(KeyCode::Digit1);
        app.update();
        let presses = app.world().resource::<Presses>();
        let map = crate::keys::testing::map(&[(
            Act::BindSlot(0),
            crate::keys::Chord::ctrl(KeyCode::Digit1),
        )]);
        assert!(map.just_pressed(&physical, Act::BindSlot(0), presses));
        assert!(!map.just_pressed(&physical, Act::Slot(0), presses));
        physical.reset_all();
        assert!(!map.just_pressed(&physical, Act::BindSlot(0), presses));

        // A later synthetic key must not inherit a previous native chord.
        app.update();
        physical.press(KeyCode::Digit1);
        let presses = app.world().resource::<Presses>();
        assert!(map.just_pressed(&physical, Act::Slot(0), presses));
        assert!(!map.just_pressed(&physical, Act::BindSlot(0), presses));
    }
}
