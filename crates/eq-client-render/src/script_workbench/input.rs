//! Keep keyboard modifiers paired with each event delivered to Bevy's editor.
//!
//! Bevy 0.19's widget reads the end-of-frame `ButtonInput<Key>` while handling
//! each event. A complete Ctrl+A chord in one frame otherwise loses Control.
//! Replay only the modifier snapshot around each focused event, then restore
//! the real input state. Editing, clipboard, selection and IME remain Bevy's.

use bevy::{
    ecs::message::MessageCursor,
    input::keyboard::{Key, KeyboardInput},
    input_focus::{InputFocus, dispatch_focused_input},
    prelude::*,
};

use crate::keys::modifiers::{MODIFIERS, snapshots};

type NativeEditor = (
    Or<(With<super::view::Field>, With<crate::dialogs::note::Field>)>,
    With<bevy::text::EditableText>,
);

/// Consume this editor's raw messages before the standard focused dispatcher.
#[allow(clippy::needless_pass_by_value)]
pub(super) fn forward(
    mut commands: Commands,
    mut cursor: Local<MessageCursor<KeyboardInput>>,
    mut messages: ResMut<Messages<KeyboardInput>>,
    focus: Res<InputFocus>,
    fields: Query<(), NativeEditor>,
    keys: Res<ButtonInput<Key>>,
) {
    if !focus.get().is_some_and(|entity| fields.contains(entity)) {
        cursor.clear(&messages);
        return;
    }
    let events: Vec<_> = cursor.read(&messages).cloned().collect();
    if events.is_empty() {
        return;
    }
    let modifiers = snapshots(&events, &keys);
    messages.clear();
    commands.queue(move |world: &mut World| {
        let real = world.resource::<ButtonInput<Key>>().clone();
        for (input, held) in events.into_iter().zip(modifiers) {
            {
                let mut keys = world.resource_mut::<ButtonInput<Key>>();
                for (key, pressed) in MODIFIERS.into_iter().zip(held) {
                    if pressed {
                        keys.press(key);
                    } else {
                        keys.release(key);
                    }
                }
            }
            // Use Bevy's dispatcher itself, including its focus and bubbling
            // rules. Clear the consumed copy before the scheduled dispatcher
            // and other readers can deliver it a second time.
            world.write_message(input);
            let result = world.run_system_cached(dispatch_focused_input::<KeyboardInput>);
            world.resource_mut::<Messages<KeyboardInput>>().clear();
            if let Err(error) = result {
                warn!(%error, "Could not dispatch script editor input");
                break;
            }
        }
        *world.resource_mut::<ButtonInput<Key>>() = real;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::ButtonState;

    #[derive(Resource, Default)]
    struct Seen(Vec<(Key, bool)>);

    #[test]
    fn focused_delivery_is_ordered_once_and_restores_real_key_state() {
        use bevy::input_focus::{FocusCause, FocusedInput, InputDispatchPlugin, InputFocusSystems};
        let mut app = App::new();
        app.add_plugins((bevy::input::InputPlugin, InputDispatchPlugin))
            .init_resource::<InputFocus>()
            .init_resource::<Seen>()
            .add_observer(
                |mut event: On<FocusedInput<KeyboardInput>>,
                 keys: Res<ButtonInput<Key>>,
                 mut seen: ResMut<Seen>| {
                    // This observer records one delivery before bubbling.
                    event.propagate(false);
                    seen.0
                        .push((event.input.logical_key.clone(), keys.pressed(Key::Control)));
                },
            )
            .add_systems(
                PreUpdate,
                forward
                    .after(bevy::input::InputSystems)
                    .before(InputFocusSystems::Dispatch),
            );
        let window = app
            .world_mut()
            .spawn((Window::default(), bevy::window::PrimaryWindow))
            .id();
        let field = app
            .world_mut()
            .spawn((
                super::super::view::Field::Path,
                bevy::text::EditableText::default(),
            ))
            .id();
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(field, FocusCause::Pressed);
        for mut event in [
            event(Key::Control, ButtonState::Pressed),
            event(Key::Character("a".into()), ButtonState::Pressed),
            event(Key::Control, ButtonState::Released),
        ] {
            event.window = window;
            app.world_mut().write_message(event);
        }
        app.update();
        assert_eq!(app.world().resource::<Seen>().0.len(), 3);
        assert!(app.world().resource::<Seen>().0[1].1);
        assert!(
            !app.world()
                .resource::<ButtonInput<Key>>()
                .pressed(Key::Control)
        );
        app.update();
        assert_eq!(app.world().resource::<Seen>().0.len(), 3);
    }

    fn event(key: Key, state: ButtonState) -> KeyboardInput {
        KeyboardInput {
            key_code: KeyCode::KeyA,
            logical_key: key,
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        }
    }

    #[test]
    fn rapid_chords_and_following_plain_text_keep_their_own_modifiers() {
        let events = [
            event(Key::Control, ButtonState::Pressed),
            event(Key::Character("a".into()), ButtonState::Pressed),
            event(Key::Character("a".into()), ButtonState::Released),
            event(Key::Control, ButtonState::Released),
            event(Key::Character("b".into()), ButtonState::Pressed),
        ];
        let states = snapshots(&events, &ButtonInput::default());
        assert!(states[1][0]);
        assert!(!states[4][0]);
    }

    #[test]
    fn modifiers_held_since_an_earlier_frame_are_preserved() {
        let mut keys = ButtonInput::default();
        keys.press(Key::Control);
        let events = [event(Key::Character("v".into()), ButtonState::Pressed)];
        assert!(snapshots(&events, &keys)[0][0]);
    }

    #[test]
    fn bazaar_native_handoff_precedes_note_forward_and_default_raid_delivery() {
        use crate::bazaar::{Field, Form};
        use bevy::input_focus::{FocusCause, InputDispatchPlugin};
        use bevy::text::{EditableText, TextEdit};
        for (note, hidden) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut app = crate::testing::app();
            app.add_plugins((
                bevy::input::InputPlugin,
                InputDispatchPlugin,
                bevy::input_focus::InputFocusPlugin,
                bevy::ui_widgets::EditableTextInputPlugin,
            ))
            .add_message::<bevy::window::Ime>()
            .add_message::<bevy::picking::events::Pointer<bevy::picking::events::Release>>()
            .init_resource::<UiScale>()
            .insert_resource(crate::bazaar::test_online(std::time::Instant::now()));
            crate::systems::configure_stages(&mut app);
            crate::bazaar::install(&mut app);
            app.add_systems(
                PreUpdate,
                forward
                    .after(crate::bazaar::native_focus)
                    .before(bevy::input_focus::InputFocusSystems::Dispatch)
                    .before(crate::script::drive),
            );
            app.world_mut()
                .resource_mut::<crate::windows::Shown>()
                .open(crate::windows::WindowId::BazaarSearch);
            app.update();
            app.update();
            let origin = if note {
                app.world_mut()
                    .spawn((crate::dialogs::note::Field(1), EditableText::new("Before")))
                    .id()
            } else {
                app.world_mut()
                    .spawn((
                        crate::raid::details::Field(crate::raid::details::EditAction::Note),
                        EditableText::new("Before"),
                    ))
                    .id()
            };
            app.world_mut()
                .resource_mut::<InputFocus>()
                .set(origin, FocusCause::Pressed);
            let target = app
                .world_mut()
                .query::<(Entity, &Field)>()
                .iter(app.world())
                .find_map(|(entity, field)| (*field == Field::Name).then_some(entity))
                .unwrap();
            app.world_mut()
                .entity_mut(target)
                .insert(Interaction::Pressed);
            if hidden {
                app.world_mut().get_mut::<Node>(target).unwrap().display = Display::None;
            }
            let window = app
                .world_mut()
                .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
                .single(app.world())
                .unwrap();
            app.world_mut()
                .write_message(bevy::input::mouse::MouseButtonInput {
                    button: MouseButton::Left,
                    state: ButtonState::Pressed,
                    window,
                });
            app.world_mut().write_message(KeyboardInput {
                window,
                text: Some("7".into()),
                ..event(Key::Character("7".into()), ButtonState::Pressed)
            });
            app.update();
            if hidden {
                assert_eq!(app.world().resource::<Form>().words(Field::Name), "");
                assert_eq!(app.world().resource::<InputFocus>().get(), Some(origin));
                let old = app.world().get::<EditableText>(origin).unwrap();
                assert_eq!(
                    old.pending_edits
                        .iter()
                        .filter(|edit| matches!(edit, TextEdit::Insert(_)))
                        .count(),
                    1
                );
                continue;
            }
            assert_eq!(app.world().resource::<Form>().words(Field::Name), "7");
            assert!(app.world().resource::<InputFocus>().get().is_none());
            let old = app.world().get::<EditableText>(origin).unwrap();
            assert_eq!(old.value().to_string(), "Before");
            assert!(
                !old.pending_edits
                    .iter()
                    .any(|edit| matches!(edit, TextEdit::Insert(_)))
            );
            app.update();
            assert_eq!(app.world().resource::<Form>().words(Field::Name), "7");
        }
    }

    #[test]
    fn bazaar_focus_edges_compose_with_production_registration_and_real_ui_plugins() {
        let mut app = crate::testing::app();
        app.add_plugins((
            bevy::app::TaskPoolPlugin::default(),
            bevy::asset::AssetPlugin::default(),
            bevy::image::ImagePlugin::default(),
            bevy::text::TextPlugin,
            bevy::input::InputPlugin,
            bevy::input_focus::InputFocusPlugin,
            bevy::input_focus::InputDispatchPlugin,
            bevy::ui::UiPlugin,
            bevy::ui_widgets::EditableTextInputPlugin,
        ));
        // Egui's real plugin loads its internal shader even without a GPU
        // sub-app. AssetPlugin alone does not create this typed collection.
        app.init_asset::<bevy::shader::Shader>();
        crate::systems::schedule(&mut app);
        crate::bazaar::install(&mut app);
        crate::script_workbench::install(&mut app);
        crate::install_script(
            &mut app,
            (None, None),
            true,
            crate::script::InputMode::Background,
        );
        // Build actual graphs without running scene systems or opening a native
        // window. A cyclic ordering must fail here, not at a gameplay launch.
        app.world_mut()
            .schedule_scope(PreUpdate, |world, schedule| {
                schedule
                    .initialize(world)
                    .expect("PreUpdate editor ordering");
            });
        app.world_mut().schedule_scope(Update, |world, schedule| {
            schedule.initialize(world).expect("Update editor ordering");
        });
        app.world_mut()
            .schedule_scope(PostUpdate, |world, schedule| {
                schedule
                    .initialize(world)
                    .expect("PostUpdate editor ordering");
            });
    }
}
