//! How a script shares the client's input paths with the player.
use crate::controls_base::Interaction;
pub(super) mod world;

use std::collections::HashSet;

use bevy::{
    ecs::message::MessageId,
    input::{
        keyboard::{KeyboardFocusLost, KeyboardInput},
        mouse::{MouseButtonInput, MouseMotion, MouseWheel},
    },
    prelude::*,
    window::{PrimaryWindow, WindowFocused},
};

/// Steps that can advance while native controls stay with the player.
pub(super) fn independent(step: &super::Step) -> bool {
    use super::Step;

    match step {
        Step::Wait(_)
        | Step::WaitServers
        | Step::WaitSelect
        | Step::WaitOnline
        | Step::CrossZone { exit: None, .. }
        | Step::AbortIf(_)
        | Step::RunbookMark(..)
        | Step::WaitZone(_)
        | Step::WaitRelocation(_)
        | Step::WaitDead(_)
        | Step::WaitText(..)
        | Step::ForgetText
        | Step::Trace(_)
        | Step::WithDrops(_)
        | Step::Report(_)
        | Step::Screenshot(_)
        | Step::Sound(_)
        | Step::Quit => true,
        // The target-push fixture submits directly to the server. Keep other
        // GM commands and slash aliases under ordinary action arbitration.
        Step::Gm(words) => words
            .split_ascii_whitespace()
            .next()
            .is_some_and(|verb| verb.eq_ignore_ascii_case("push")),
        _ => false,
    }
}

/// Whether the step writes in the chat line while it is open: with keys, or
/// a link it puts there.
pub(super) const fn writes_in_chat(step: &super::Step) -> bool {
    use super::Step;

    matches!(
        step,
        Step::Press(_)
            | Step::Hold(..)
            | Step::KeyDown(_)
            | Step::ComposeLink { .. }
            | Step::ComposeOwnedLink { .. }
    )
}

/// Origins for this frame's synthesized keyboard and pointer input.
#[derive(Default, Resource)]
pub(crate) struct AuthoredInput {
    pub(super) typed: HashSet<MessageId<KeyboardInput>>,
    pub(crate) keys: HashSet<KeyCode>,
    pub(super) buttons: HashSet<MouseButton>,
    pub(super) pointer_targets: HashSet<(MouseButton, Entity)>,
    /// Every key the script sent a press or a release of this frame.
    pub(super) sent: HashSet<KeyCode>,
}

/// The script sets its keys' state itself and sends the typed keys after
/// Bevy has read the frame's keyboard messages, so Bevy reads them again a
/// frame later. Each key the script sent keeps the state it had before that
/// second reading, so a key a text field took back, such as a digit typed
/// in the chat line, is not pressed afresh for the game.
#[derive(Default, Resource)]
struct Replayed {
    /// The keys sent last frame, and whether each was down before Bevy read them.
    keys: Vec<(KeyCode, bool)>,
}

/// Notes the state of last frame's sent keys before Bevy reads them again.
fn before_replay(
    authored: Res<AuthoredInput>,
    keys: Res<ButtonInput<KeyCode>>,
    mut replayed: ResMut<Replayed>,
) {
    replayed.keys = authored
        .sent
        .iter()
        .map(|key| (*key, keys.pressed(*key)))
        .collect();
}

/// Sets last frame's sent keys back as they were before Bevy read them again.
fn after_replay(mut replayed: ResMut<Replayed>, mut keys: ResMut<ButtonInput<KeyCode>>) {
    for (key, down) in replayed.keys.drain(..) {
        keys.reset(key);
        if down {
            keys.press(key);
            keys.clear_just_pressed(key);
        }
    }
}

impl AuthoredInput {
    /// Input in which the script presses this button.
    #[cfg(test)]
    pub(crate) fn pressing(button: MouseButton) -> Self {
        Self {
            buttons: HashSet::from([button]),
            ..default()
        }
    }

    /// Whether the script pressed or let go of a button this frame.
    pub(crate) fn points(&self) -> bool {
        !self.buttons.is_empty()
    }

    /// The UI target of the current left edge. Scene clicks have none.
    pub(super) fn left_control(&self) -> Option<Entity> {
        self.pointer_targets
            .iter()
            .find_map(|&(button, entity)| (button == MouseButton::Left).then_some(entity))
    }

    pub(crate) fn button(&self, button: MouseButton) -> bool {
        self.buttons.contains(&button)
    }

    pub(crate) fn typed(&self, id: MessageId<KeyboardInput>) -> bool {
        self.typed.contains(&id)
    }
}

/// Native activity is observed separately from the script's typed messages.
/// The authored IDs live for one frame, not for the lifetime of a followed run.
#[derive(Default, Resource)]
pub(crate) struct BackgroundInput {
    authored: HashSet<MessageId<KeyboardInput>>,
    pub(super) keys: HashSet<KeyCode>,
    pub(super) buttons: HashSet<MouseButton>,
    activity: bool,
}

impl BackgroundInput {
    pub(super) fn authored(&mut self, id: MessageId<KeyboardInput>) {
        self.authored.insert(id);
    }

    /// Whether the player gives input this frame or holds a key or button.
    pub(crate) fn busy(&self) -> bool {
        self.activity || !self.keys.is_empty() || !self.buttons.is_empty()
    }
}

/// Observes the player's own input, so a script can yield to it.
pub(crate) fn install(app: &mut App) {
    app.add_message::<KeyboardInput>()
        .add_message::<KeyboardFocusLost>()
        .add_message::<MouseButtonInput>()
        .add_message::<MouseWheel>()
        .add_message::<MouseMotion>()
        .add_message::<WindowFocused>()
        .init_resource::<AuthoredInput>()
        .init_resource::<world::WorldInput>()
        .init_resource::<Replayed>()
        .add_systems(
            PreUpdate,
            (
                before_replay.before(bevy::input::InputSystems),
                after_replay
                    .after(bevy::input::InputSystems)
                    .before(super::drive),
            ),
        )
        .init_resource::<BackgroundInput>()
        .configure_sets(PreUpdate, bevy::ui::UiSystems::Focus.run_if(native_focus))
        .add_systems(
            PreUpdate,
            (
                observe
                    .after(bevy::input::InputSystems)
                    .before(crate::camera::look)
                    .before(bevy::ui::UiSystems::Focus),
                isolate_ui
                    .after(bevy::ui::UiSystems::Focus)
                    .before(crate::items::link_input)
                    .before(super::drive),
            ),
        );
}

/// Physical UI hit testing resumes before the frame that takes native input.
fn native_focus(
    script: Option<Res<super::Script>>,
    trace: Option<Res<crate::button_trace::Frame>>,
) -> bool {
    let authored = script.is_some_and(|script| owns_ui_focus(&script));
    if let Some(trace) = trace {
        trace.focus(authored);
    }
    !authored
}

/// A passive poll has no pointer of its own. Leave the physical hover in place
/// through independent steps and the pacing gap between statements. An explicitly
/// parked script pointer (including a hover followed by a wait) keeps its target.
pub(super) fn owns_ui_focus(script: &super::Script) -> bool {
    let step = script
        .current
        .as_ref()
        .map(|(step, _)| step)
        .or_else(|| script.steps.front().map(|next| &next.step));
    script.background_owns_input()
        && (script.hovering.is_some()
            || script.pointed.is_some()
            || script.holding()
            || script.glide.is_some()
            || script.scrolling.is_some()
            || script.scene.is_some()
            || step.is_some_and(|step| !independent(step)))
}

/// The semantic script pointer owns UI interaction while native input is idle.
/// Keep its held/hovered controls stable, so [`crate::clicks::OnPress`] does not repeat each
/// frame. Clear cached physical hover without changing the Window or OS cursor.
fn isolate_ui(
    script: Option<Res<super::Script>>,
    mut controls: Query<(
        Entity,
        &mut Interaction,
        Option<&mut bevy::ui::RelativeCursorPosition>,
    )>,
) {
    let Some(script) = script.filter(|script| owns_ui_focus(script)) else {
        return;
    };
    for (entity, mut interaction, relative) in &mut controls {
        let pressed = script.clicked.is_some() && script.pressed == Some(entity);
        let hovered = script.hovering == Some(entity) || script.pointed == Some(entity);
        if !pressed && !hovered {
            interaction.set_if_neq(Interaction::None);
        }
        if !pressed && let Some(mut relative) = relative {
            relative.set_if_neq(bevy::ui::RelativeCursorPosition::default());
        }
    }
}

/// Reads ordinary backend messages without consuming them for other readers.
/// No global device hooks, pointer movement or focus requests are involved.
#[allow(clippy::too_many_arguments)]
pub(super) fn observe(
    mut state: ResMut<BackgroundInput>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    mut keyboard: MessageReader<KeyboardInput>,
    mut mouse: MessageReader<MouseButtonInput>,
    mut wheel: MessageReader<MouseWheel>,
    mut motion: MessageReader<MouseMotion>,
    mut focus: MessageReader<WindowFocused>,
    mut lost: MessageReader<KeyboardFocusLost>,
    script: Option<ResMut<super::Script>>,
) {
    state.activity = false;
    let mut focused = windows.iter().any(|(_, window)| window.focused);
    for event in focus.read().filter(|event| windows.contains(event.window)) {
        focused = event.focused;
        if !event.focused {
            state.keys.clear();
            state.buttons.clear();
        }
    }
    if !lost.is_empty() {
        focused = false;
        state.keys.clear();
        lost.clear();
    }
    for (event, id) in keyboard.read_with_id() {
        // Bevy's ButtonInput is shared by the app's windows. Genuine events
        // from another app window must yield ownership as well.
        if state.authored.remove(&id) {
            continue;
        }
        state.activity = true;
        if event.state.is_pressed() {
            state.keys.insert(event.key_code);
        } else {
            state.keys.remove(&event.key_code);
        }
    }
    state.authored.clear();
    for event in mouse.read() {
        state.activity = true;
        if event.state.is_pressed() {
            state.buttons.insert(event.button);
        } else {
            state.buttons.remove(&event.button);
        }
    }
    state.activity |= wheel.read().count() != 0;
    // Device motion can arrive while another app owns the desktop. Only a
    // focused client can reclaim an active world gesture through motion.
    // Consume every event, including motion from an unfocused desktop frame.
    // A short-circuiting read could replay a remainder after focus returns.
    let mut moved = false;
    for event in motion.read() {
        moved |= event.delta != Vec2::ZERO;
    }
    state.activity |= moved
        && focused
        && script
            .as_ref()
            .is_some_and(|script| script.world_gesture.is_some());
    if let Some(mut script) = script {
        script.owns_input = script.progress.phase.active()
            && !matches!(script.mode, super::RunMode::Paused(_))
            && (script.walking() || !state.busy());
    }
}

/// Ends a run whose character the player takes back.
///
/// Runs after text fields consume native input and before locomotion reads acts.
/// The player's own movement keys take the character back from a walk, and
/// from any other step. Other native input makes a run wait, or ends it where
/// the script has a key or press of its own held.
#[allow(clippy::too_many_arguments)]
pub(crate) fn interrupt_walk(
    mut commands: Commands,
    script: Option<ResMut<super::Script>>,
    input: super::Input,
    map: Res<crate::keys::KeyMap>,
    typing: Res<crate::keys::Typing>,
    navigation: Res<crate::navigation::NavigationKeys>,
    look: Option<Res<crate::camera::MouseLook>>,
    cameras: Query<Has<crate::camera::FreeCamera>, With<crate::OrbitCamera>>,
) {
    let Some(mut script) = script else { return };
    if !script.progress.phase.active()
        || matches!(script.mode, super::RunMode::Paused(_))
        || cameras.single().is_ok_and(|detached| detached)
    {
        return;
    }
    let (mut keys, mut mouse) = input;
    let mut native = navigation.sample(&keys.state);
    // Only the player's own input counts, whatever the script holds. Routed
    // acts are semantic, not synthetic key presses, but a key the script holds
    // is down here too. It is the player's if they hold it as well.
    let theirs = keys.background.as_ref().map(|input| &input.keys);
    for key in script.held.iter().chain(&script.latched) {
        if !theirs.is_some_and(|theirs| theirs.contains(key)) {
            native.reset(*key);
        }
    }
    if !typing.gameplay_available() {
        native.reset_all();
    }
    let steering = look.as_ref().is_some_and(|look| look.players());
    if crate::keys::movement::requested(&map, &native, &[], steering) {
        let reason = if script.walking() {
            "walk interrupted by character movement input"
        } else {
            "script interrupted by character movement input"
        };
        script.stop(&mut keys, &mut mouse, reason);
        script.retire(&mut commands);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::{ButtonState, InputSystems, keyboard::Key};

    /// A key the script typed, and a text field then took back, stays let
    /// go when Bevy reads the script's message again a frame later.
    #[test]
    fn a_key_the_script_sent_is_not_pressed_again_when_bevy_reads_it() {
        #[derive(Resource)]
        struct Typing(bool);
        fn drive(
            mut typing: ResMut<Typing>,
            mut authored: ResMut<AuthoredInput>,
            mut keys: ResMut<ButtonInput<KeyCode>>,
            mut sent: MessageWriter<KeyboardInput>,
        ) {
            *authored = AuthoredInput::default();
            if std::mem::take(&mut typing.0) {
                keys.press(KeyCode::Digit9);
                let id = sent.write(KeyboardInput {
                    key_code: KeyCode::Digit9,
                    logical_key: Key::Character("9".into()),
                    state: ButtonState::Pressed,
                    text: Some("9".into()),
                    repeat: false,
                    window: Entity::PLACEHOLDER,
                });
                authored.typed.insert(id);
                authored.sent.insert(KeyCode::Digit9);
            }
        }
        let mut app = App::new();
        app.add_message::<KeyboardInput>()
            .add_message::<KeyboardFocusLost>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<Key>>()
            .insert_resource(Typing(true))
            .add_systems(
                PreUpdate,
                (
                    bevy::input::keyboard::keyboard_input_system.in_set(InputSystems),
                    drive.after(after_replay),
                ),
            )
            // The chat line takes the key back on the frame it is typed, as
            // `chat::capture` does, and only then.
            .add_systems(
                Update,
                |mut keys: ResMut<ButtonInput<KeyCode>>, mut taken: Local<bool>| {
                    if !std::mem::replace(&mut *taken, true) {
                        keys.reset(KeyCode::Digit9);
                    }
                },
            );
        install(&mut app);
        app.update();
        app.update();
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(!keys.just_pressed(KeyCode::Digit9));
        assert!(!keys.pressed(KeyCode::Digit9));
    }
}
