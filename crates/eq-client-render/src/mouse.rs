//! Logical mouse roles for all native input.
use crate::options;
use bevy::ecs::message::MessageCursor;
use bevy::input::mouse::MouseButtonInput;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowEvent};

/// A gesture keeps its logical button identity until both buttons are up.
#[derive(Resource, Default)]
pub(crate) struct Handedness {
    physical: [bool; 2],
    swapped: bool,
    cursor: MessageCursor<MouseButtonInput>,
    window_cursor: MessageCursor<WindowEvent>,
}

impl Handedness {
    /// Forgets the buttons held, as [`crate::keys::release_on_focus_loss`]
    /// lets go of them.
    pub(crate) const fn let_go(&mut self) {
        self.physical = [false; 2];
    }
}

/// A right press over the world keeps the look until release, even if the
/// pointer moves over UI. Left presses during that look belong to movement.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MouseLook {
    /// The right button is held from a press over the world.
    pub(crate) held: bool,
    /// The left button is held from a press that belonged to this look.
    pub(crate) left: bool,
    pub(crate) role: LookRole,
}

/// What a held look is for.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LookRole {
    /// The player steers the character with it.
    #[default]
    Steering,
    /// It turns the view round a character that walks a route by itself. It
    /// stays so until the button is let go, or the player takes the character
    /// over.
    Round,
    /// A script holds it, with its own right button.
    Scripted,
}

impl MouseLook {
    /// Both native and script world gestures capture right only from an
    /// available world press, and release the captured look together.
    pub(crate) fn right(&mut self, down: bool, available: bool, world: bool) {
        if down {
            self.held = available && world;
            self.role = LookRole::Steering;
        } else {
            *self = Self::default();
        }
    }

    /// Takes the look for a script, whose pointer is over the open world.
    pub(crate) fn script_takes(&mut self) {
        self.held = true;
        self.role = LookRole::Scripted;
    }

    /// Whether the player steers the character with the look they hold.
    pub(crate) const fn players(self) -> bool {
        self.held && matches!(self.role, LookRole::Steering)
    }

    /// Whether the look turns only the view, round a walking character.
    pub(crate) const fn round(self) -> bool {
        self.held && matches!(self.role, LookRole::Round)
    }
}

/// Translate once, before Bevy derives per-frame button state and UI input
/// from these same native events. Scripted semantic clicks already use roles.
pub(super) fn handedness(
    options: Res<options::OptionsState>,
    trace: Option<Res<crate::button_trace::Frame>>,
    window: Query<Entity, With<PrimaryWindow>>,
    mut messages: ResMut<Messages<MouseButtonInput>>,
    mut window_messages: ResMut<Messages<WindowEvent>>,
    mut state: ResMut<Handedness>,
) {
    let Ok(window) = window.single() else {
        return;
    };
    let Handedness {
        physical,
        swapped,
        cursor,
        window_cursor,
    } = &mut *state;
    let mut roles = Vec::new();
    for event in cursor
        .read_mut(&mut messages)
        .filter(|event| event.window == window)
    {
        let (physical_button, opposite) = match event.button {
            MouseButton::Left => (0, MouseButton::Right),
            MouseButton::Right => (1, MouseButton::Left),
            _ => continue,
        };
        if !physical.iter().any(|&pressed| pressed) {
            *swapped = !options.options.right_handed_mouse;
        }
        physical[physical_button] = event.state.is_pressed();
        let raw = *event;
        if *swapped {
            event.button = opposite;
        }
        if let Some(trace) = &trace {
            trace.edge(
                "backend",
                raw.button,
                event.button,
                raw.state.is_pressed(),
                None,
            );
        }
        roles.push((raw, event.button));
    }
    // Winit emits the same ordered native inputs both individually and in
    // WindowEvent. The latter retains cursor motion ordering for map and
    // editor drags. Copy the chosen role, without advancing the gesture twice.
    let mut roles = roles.into_iter();
    for event in window_cursor.read_mut(&mut window_messages) {
        if let WindowEvent::MouseButtonInput(button) = event
            && button.window == window
            && matches!(button.button, MouseButton::Left | MouseButton::Right)
            && let Some((_, role)) = roles.find(|(raw, _)| raw == button)
        {
            button.button = role;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::{ButtonState, InputPlugin};

    fn fixture(right_handed: bool) -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(InputPlugin)
            .init_resource::<Handedness>()
            .add_message::<WindowEvent>()
            .init_resource::<options::OptionsState>()
            .add_systems(PreUpdate, handedness.before(bevy::input::InputSystems));
        let window = app.world_mut().spawn(PrimaryWindow).id();
        choose(&mut app, right_handed);
        (app, window)
    }

    fn choose(app: &mut App, right_handed: bool) {
        app.world_mut()
            .resource_mut::<options::OptionsState>()
            .options
            .right_handed_mouse = right_handed;
    }

    fn send(app: &mut App, window: Entity, button: MouseButton, state: ButtonState) {
        let event = MouseButtonInput {
            button,
            state,
            window,
        };
        app.world_mut().write_message(event);
        app.world_mut()
            .write_message(WindowEvent::MouseButtonInput(event));
    }

    fn buttons(app: &App) -> &ButtonInput<MouseButton> {
        app.world().resource()
    }

    #[test]
    fn native_message_and_button_input_share_the_same_swapped_roles_once() {
        let (mut app, primary) = fixture(false);
        let other = app.world_mut().spawn_empty().id();
        let mut observed = MessageCursor::<MouseButtonInput>::default();
        send(&mut app, primary, MouseButton::Left, ButtonState::Pressed);
        send(&mut app, primary, MouseButton::Middle, ButtonState::Pressed);
        send(&mut app, other, MouseButton::Right, ButtonState::Pressed);
        app.update();
        let events = app.world().resource::<Messages<MouseButtonInput>>();
        assert_eq!(
            observed
                .read(events)
                .map(|event| (event.window, event.button))
                .collect::<Vec<_>>(),
            [
                (primary, MouseButton::Right),
                (primary, MouseButton::Middle),
                (other, MouseButton::Right)
            ]
        );
        let combined = app.world().resource::<Messages<WindowEvent>>();
        let mut ordered = MessageCursor::<WindowEvent>::default();
        assert_eq!(
            ordered
                .read(combined)
                .filter_map(|event| match event {
                    WindowEvent::MouseButtonInput(event) => Some((event.window, event.button)),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            [
                (primary, MouseButton::Right),
                (primary, MouseButton::Middle),
                (other, MouseButton::Right)
            ]
        );
        assert!(buttons(&app).just_pressed(MouseButton::Right));
        assert!(!buttons(&app).pressed(MouseButton::Left));
        assert!(buttons(&app).just_pressed(MouseButton::Middle));
        app.update();
        assert!(!buttons(&app).just_pressed(MouseButton::Right));
        assert!(buttons(&app).pressed(MouseButton::Right));
        send(&mut app, primary, MouseButton::Left, ButtonState::Released);
        app.update();
        assert!(buttons(&app).just_released(MouseButton::Right));
    }

    #[test]
    fn losing_the_window_forgets_the_buttons_held() {
        let (mut app, primary) = fixture(false);
        send(&mut app, primary, MouseButton::Left, ButtonState::Pressed);
        app.update();
        assert!(buttons(&app).pressed(MouseButton::Right));
        crate::keys::testing::lose_window(&mut app);
        assert_eq!(buttons(&app).get_pressed().count(), 0);
        // The next press is a new gesture and takes the option as it is now.
        choose(&mut app, true);
        send(&mut app, primary, MouseButton::Left, ButtonState::Pressed);
        app.update();
        assert!(buttons(&app).just_pressed(MouseButton::Left));
        assert!(!buttons(&app).pressed(MouseButton::Right));
    }

    #[test]
    fn swapped_secondary_keeps_the_ordinary_world_look_and_its_release() {
        use crate::camera::{self, MouseLook};
        use bevy::input::mouse::mouse_button_input_system;
        let mut app = crate::testing::app();
        camera::testing::install_look(&mut app);
        app.init_resource::<Handedness>()
            .add_message::<WindowEvent>()
            .add_systems(PreUpdate, handedness.before(mouse_button_input_system));
        choose(&mut app, false);
        camera::testing::button(&mut app, MouseButton::Right, true);
        app.update();
        assert!(!app.world().resource::<MouseLook>().held);
        assert!(buttons(&app).just_pressed(MouseButton::Left));
        camera::testing::button(&mut app, MouseButton::Right, false);
        camera::testing::button(&mut app, MouseButton::Left, true);
        app.update();
        assert!(app.world().resource::<MouseLook>().held);
        app.world_mut()
            .resource_mut::<crate::chat::ChatState>()
            .hovered = true;
        app.update();
        assert!(app.world().resource::<MouseLook>().held);
        camera::testing::button(&mut app, MouseButton::Left, false);
        app.update();
        assert!(!app.world().resource::<MouseLook>().held);
    }

    #[test]
    fn changing_handedness_cannot_split_a_two_button_gesture_or_its_releases() {
        let (mut app, primary) = fixture(false);
        send(&mut app, primary, MouseButton::Left, ButtonState::Pressed);
        app.update();
        assert!(buttons(&app).pressed(MouseButton::Right));
        choose(&mut app, true);
        send(&mut app, primary, MouseButton::Right, ButtonState::Pressed);
        app.update();
        assert!(buttons(&app).just_pressed(MouseButton::Left));
        send(&mut app, primary, MouseButton::Left, ButtonState::Released);
        app.update();
        assert!(buttons(&app).just_released(MouseButton::Right));
        assert!(buttons(&app).pressed(MouseButton::Left));
        send(&mut app, primary, MouseButton::Right, ButtonState::Released);
        app.update();
        assert!(buttons(&app).just_released(MouseButton::Left));
        send(&mut app, primary, MouseButton::Left, ButtonState::Pressed);
        app.update();
        assert!(buttons(&app).just_pressed(MouseButton::Left));
        assert!(!buttons(&app).pressed(MouseButton::Right));
    }
}
