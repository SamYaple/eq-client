//! The recorder: reads each frame's input, news and results without
//! changing them, and writes them from a thread of its own.
use super::format::{
    BUTTONS, Control, Frame, Input, Outcome, Setup, Writer, identifier, kind, known, variant,
};
use crate::controls_base::Interaction;
use crate::{
    clicks::LeftButton,
    confirm::{Asked, Question},
    keys::{KeyMap, Typing},
    online::OnlineState,
    real_clock::RealClock,
    script::AuthoredInput,
    skinned::SkinId,
    windows::{Shown, WindowId},
};
use bevy::{
    ecs::system::SystemParam,
    input::{keyboard::KeyboardInput, mouse::MouseScrollUnit},
    prelude::*,
    ui::ComputedStackIndex,
    window::{PrimaryWindow, WindowEvent},
};
use eq_client_core::{WorldUpdate, confirmations::ConsentId, world::ClientWorld};
use std::{
    collections::{BTreeSet, HashSet},
    fs::File,
    path::Path,
    sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel},
    thread::JoinHandle,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

/// A recording stops growing here: hours of play, or a runaway.
const LIMIT: usize = 64 << 20;

/// How many frames may wait for the disk: over ten seconds of the fastest
/// play. A recording with frames missing would replay as something else, so
/// it ends instead.
const WAITING: usize = 4096;

/// What the recorder hands on.
#[derive(Debug, PartialEq)]
pub(super) enum Entry {
    Setup(Setup),
    Frame(Frame),
}

/// Numbers things in the order they were first seen, in place of the
/// numbers the server gave them.
struct Order<T>(Vec<T>);

impl<T> Default for Order<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T: PartialEq> Order<T> {
    fn of(&mut self, thing: T) -> usize {
        let place = self.0.iter().position(|seen| *seen == thing);
        place.unwrap_or_else(|| {
            self.0.push(thing);
            self.0.len() - 1
        }) + 1
    }
}

/// What the confirmation window asks: a server's offer or the client's own
/// question.
#[derive(Clone, Copy, PartialEq)]
enum Asking {
    Offer(ConsentId),
    Own(Question),
}

/// Who and what the interface's answers and commands would name.
struct Subjects {
    admissions: Order<u64>,
    targets: Order<(u64, u16)>,
    questions: Order<Asking>,
    dialogs: Order<(u64, u64)>,
    /// How each stood as the last recorded frame ended.
    stood: [Option<Outcome>; 4],
}

impl Default for Subjects {
    fn default() -> Self {
        Self {
            admissions: Order::default(),
            targets: Order::default(),
            questions: Order::default(),
            dialogs: Order::default(),
            stood: [
                None,
                Some(Outcome::Target(None)),
                Some(Outcome::Asks(None)),
                Some(Outcome::Dialog(None)),
            ],
        }
    }
}

impl Subjects {
    /// Those that changed since this was asked before.
    fn changes(&mut self, world: &ClientWorld, asked: &Asked, now: Instant) -> Vec<Outcome> {
        let admission = world.session_id();
        let target = world
            .target_intent()
            .and_then(|target| admission.zip(target.spawn_id));
        let asking = asked
            .presented()
            .map(Asking::Offer)
            .or_else(|| asked.question().map(Asking::Own));
        let dialog = world
            .popup(now)
            .map(|offer| (offer.session_id, offer.serial));
        let stand = [
            admission.map(|id| Outcome::Admission(self.admissions.of(id))),
            Some(Outcome::Target(target.map(|id| self.targets.of(id)))),
            Some(Outcome::Asks(asking.map(|asking| {
                let named = match &asking {
                    Asking::Offer(offer) => variant(&offer.kind),
                    Asking::Own(question) => variant(question),
                };
                (named, self.questions.of(asking))
            }))),
            Some(Outcome::Dialog(dialog.map(|id| self.dialogs.of(id)))),
        ];
        let changed = stand
            .iter()
            .zip(&self.stood)
            .filter(|(stands, stood)| stands != stood)
            .filter_map(|(stands, _)| stands.clone())
            .collect();
        self.stood = stand;
        changed
    }
}

/// The frame being recorded.
#[derive(Resource)]
pub(crate) struct Tape {
    entries: Option<SyncSender<Entry>>,
    writer: Option<JoinHandle<()>>,
    frame: Frame,
    began: Option<Instant>,
    /// Microseconds of the frames left out since the last recorded one.
    skipped: u64,
    /// Whether a character was in the world as the frame began.
    playing: bool,
    /// Whether a text box has had the keyboard during the frame.
    typing: bool,
    /// The keys whose press was recorded and not yet their release.
    held: HashSet<KeyCode>,
    /// The windows showing as the last recorded frame ended.
    shown: Option<BTreeSet<WindowId>>,
    subjects: Subjects,
}

impl Tape {
    fn new(entries: SyncSender<Entry>, writer: Option<JoinHandle<()>>) -> Self {
        Self {
            entries: Some(entries),
            writer,
            frame: Frame::default(),
            began: None,
            skipped: 0,
            playing: false,
            typing: false,
            held: HashSet::new(),
            shown: None,
            subjects: Subjects::default(),
        }
    }

    /// Notes the kind of an update as the window takes it from the session.
    pub(crate) fn news(&mut self, update: &WorldUpdate) {
        self.frame.news.push(kind(update));
    }

    /// Adds input, keeping only where a run of movement ended up: the client
    /// reads the pointer's place once a frame.
    fn input(&mut self, input: Input) {
        let same = self
            .frame
            .input
            .iter_mut()
            .rev()
            .take_while(|last| matches!(last, Input::Move(_) | Input::Motion(_)))
            .find(|last| std::mem::discriminant(*last) == std::mem::discriminant(&input));
        match (same, input) {
            (Some(Input::Motion(sum)), Input::Motion(by)) => *sum += by,
            (Some(last), _) => *last = input,
            (None, _) => self.frame.input.push(input),
        }
    }

    /// Leaves out what the player typed. A press is kept if it types nothing,
    /// or runs an action while no text box has the keyboard; a repeat or a
    /// release only follows a press that was kept.
    fn redact(&mut self, map: &KeyMap) {
        let typing = self.typing;
        let bound = |key| {
            map.assignments()
                .flat_map(|(_, chords)| chords.iter().flatten())
                .any(|chord| chord.key == key)
        };
        let (playing, held) = (self.playing, &mut self.held);
        self.frame.input.retain(|input| {
            let Input::Key { key, down, repeat } = *input else {
                return true;
            };
            if !down {
                return held.remove(&key);
            }
            if repeat {
                return held.contains(&key) && (!typing || types_nothing(key));
            }
            let kept = playing && known(key) && (types_nothing(key) || (!typing && bound(key)));
            if kept {
                held.insert(key);
            }
            kept
        });
    }

    fn send(&mut self, entry: Entry) {
        let Some(entries) = &self.entries else {
            return;
        };
        match entries.try_send(entry) {
            Ok(()) => return,
            Err(TrySendError::Full(_)) => {
                warn!("The interface recording stopped: the disk fell behind");
            }
            // The writer reached its limit or lost its file, and said so.
            Err(TrySendError::Disconnected(_)) => {}
        }
        self.entries = None;
    }
}

impl Drop for Tape {
    /// The last lines are written before the client goes.
    fn drop(&mut self) {
        self.entries = None;
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

/// Whether a key never puts a character in a text box.
const fn types_nothing(key: KeyCode) -> bool {
    matches!(
        key,
        KeyCode::Escape
            | KeyCode::Enter
            | KeyCode::NumpadEnter
            | KeyCode::Tab
            | KeyCode::Backspace
            | KeyCode::Delete
            | KeyCode::Insert
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::PageUp
            | KeyCode::PageDown
            | KeyCode::ArrowUp
            | KeyCode::ArrowDown
            | KeyCode::ArrowLeft
            | KeyCode::ArrowRight
            | KeyCode::ShiftLeft
            | KeyCode::ShiftRight
            | KeyCode::ControlLeft
            | KeyCode::ControlRight
            | KeyCode::AltLeft
            | KeyCode::AltRight
    )
}

/// Starts a recorder writing to the folder `EQ_UI_RECORD` names, if any.
pub(crate) fn install(app: &mut App) {
    let Some(root) = std::env::var_os("EQ_UI_RECORD").filter(|root| !root.is_empty()) else {
        return;
    };
    let file = match create(Path::new(&root)) {
        Ok(file) => file,
        Err(error) => {
            warn!("EQ_UI_RECORD needs an existing folder to write in: {error}");
            return;
        }
    };
    let (entries, received) = sync_channel(WAITING);
    let writer = std::thread::spawn(move || {
        if let Err(error) = write(&received, file, LIMIT) {
            warn!("The interface recording stopped: {error}");
        }
    });
    attach(app, Tape::new(entries, Some(writer)));
    info!("Recording the interface's input and timing");
}

fn create(root: &Path) -> std::io::Result<File> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    File::create_new(root.join(format!("ui-{}-{stamp}.jsonl", std::process::id())))
}

/// Writes entries as they come until the client lets go of them.
fn write(
    entries: &Receiver<Entry>,
    mut file: impl std::io::Write,
    limit: usize,
) -> std::io::Result<()> {
    let mut lines = Writer::default();
    let mut written = 0;
    for entry in entries {
        let text = match entry {
            Entry::Setup(setup) => setup.line(),
            Entry::Frame(frame) => lines.frame(&frame),
        };
        written += text.len();
        if written > limit {
            return Err(std::io::Error::other("it reached its size limit"));
        }
        file.write_all(text.as_bytes())?;
    }
    file.write_all(lines.finish().as_bytes())
}

/// Adds the recorder's systems around the client's own.
fn attach(app: &mut App, tape: Tape) {
    app.insert_resource(tape)
        .add_message::<WindowEvent>()
        .add_message::<KeyboardInput>()
        .add_systems(First, begin)
        .add_systems(
            PreUpdate,
            (
                // Buttons are recorded by the role the player gave them.
                native
                    .after(crate::mouse::handedness)
                    .before(crate::script::drive),
                controls
                    .after(crate::clicks::track)
                    .after(crate::script::drive),
            ),
        )
        .add_systems(Last, finish);
}

/// Records into memory, for a replay.
#[cfg(test)]
pub(super) fn listen(app: &mut App) -> Receiver<Entry> {
    let (entries, received) = sync_channel(WAITING);
    attach(app, Tape::new(entries, None));
    received
}

/// Whether there is a character to record, alive or dead.
fn playing(online: &OnlineState) -> bool {
    online.world().session_id().is_some() && online.world().connected()
}

fn begin(mut tape: ResMut<Tape>, online: Res<OnlineState>, typing: Res<Typing>, real: RealClock) {
    let now = real.now();
    let since = tape
        .began
        .replace(now)
        .map(|began| now.saturating_duration_since(began))
        .unwrap_or_default();
    tape.frame = Frame {
        us: u64::try_from(since.as_micros()).unwrap_or(u64::MAX),
        ..default()
    };
    tape.playing = playing(&online);
    tape.typing = !typing.gameplay_available();
}

/// Reads the window's own events. A script's input does not pass here.
fn native(
    mut tape: ResMut<Tape>,
    mut events: MessageReader<WindowEvent>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
) {
    let Ok((primary, window)) = windows.single() else {
        events.clear();
        return;
    };
    for event in events.read() {
        let input = match event {
            WindowEvent::CursorMoved(moved) if moved.window == primary => {
                Input::Move(moved.position * window.scale_factor())
            }
            WindowEvent::CursorLeft(left) if left.window == primary => Input::Leave,
            WindowEvent::MouseMotion(motion) => Input::Motion(motion.delta),
            WindowEvent::MouseButtonInput(press)
                if press.window == primary
                    && BUTTONS.iter().any(|(button, _)| *button == press.button) =>
            {
                Input::Button(press.button, press.state.is_pressed())
            }
            WindowEvent::MouseWheel(wheel) if wheel.window == primary => Input::Wheel {
                lines: wheel.unit == MouseScrollUnit::Line,
                by: Vec2::new(wheel.x, wheel.y),
            },
            WindowEvent::KeyboardInput(key) if key.window == primary => Input::Key {
                key: key.key_code,
                down: key.state.is_pressed(),
                repeat: key.repeat,
            },
            WindowEvent::WindowFocused(focus) if focus.window == primary => {
                Input::Focus(focus.focused)
            }
            WindowEvent::KeyboardFocusLost(_) => Input::KeyboardLost,
            // Text, dropped files and the window's own affairs stay out.
            _ => continue,
        };
        tape.input(input);
    }
}

/// A control, with where it is and how high it is drawn.
type Pressable<'a> = (
    Entity,
    &'a Interaction,
    Option<&'a ComputedNode>,
    Option<&'a UiGlobalTransform>,
    Option<&'a ComputedStackIndex>,
);

/// The interface's controls, by names that outlast a redraw.
#[derive(SystemParam)]
pub(super) struct Controls<'w, 's> {
    interactive: Query<'w, 's, Pressable<'static>>,
    skinned: Query<'w, 's, &'static SkinId>,
    frames: Query<'w, 's, &'static WindowId>,
    parents: Query<'w, 's, &'static ChildOf>,
    children: Query<'w, 's, &'static Children>,
}

impl Controls<'_, '_> {
    /// The control's name, if it is in a window.
    fn name(&self, control: Entity) -> Option<Control> {
        if let Ok(skin) = self.skinned.get(control)
            && !skin.id.is_empty()
        {
            return Some(Control {
                window: skin.window.key().into_owned(),
                id: identifier(&skin.id),
            });
        }
        let mut place = Vec::new();
        let mut entity = control;
        loop {
            if let Ok(window) = self.frames.get(entity) {
                place.reverse();
                return Some(Control {
                    window: window.key().into_owned(),
                    id: format!("#{}", place.join(".")),
                });
            }
            let parent = self.parents.get(entity).ok()?.parent();
            let among = self
                .children
                .get(parent)
                .ok()?
                .iter()
                .position(|child| child == entity)?;
            place.push(among.to_string());
            entity = parent;
        }
    }

    /// The control with this name, for a replay.
    #[cfg(test)]
    pub(super) fn find(&self, named: &Control) -> Option<Entity> {
        self.interactive
            .iter()
            .map(|(entity, ..)| entity)
            .find(|entity| self.name(*entity).as_ref() == Some(named))
    }

    /// The topmost control the pointer presses, or else rests on.
    fn under_pointer(&self) -> Option<Entity> {
        self.interactive
            .iter()
            .filter(|(_, interaction, ..)| **interaction != Interaction::None)
            .max_by_key(|(entity, interaction, _, _, stack)| {
                (
                    **interaction == Interaction::Pressed,
                    stack.map(|stack| stack.0),
                    *entity,
                )
            })
            .map(|(entity, ..)| entity)
    }

    /// Where this point of the window falls on the control.
    fn place(&self, control: Entity, at: Vec2) -> Option<Vec2> {
        let (_, _, node, transform, _) = self.interactive.get(control).ok()?;
        node?
            .normalize_point(*transform?, at)
            .map(|at| (at + 0.5).clamp(Vec2::ZERO, Vec2::ONE))
    }
}

/// Reads which control the buttons reached, before anything redraws it, and
/// a script's own buttons, which reach the client no earlier than here.
fn controls(
    mut tape: ResMut<Tape>,
    named: Controls,
    clicks: Res<LeftButton>,
    mouse: Res<ButtonInput<MouseButton>>,
    authored: Option<Res<AuthoredInput>>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    let mut scripted = false;
    for (button, _) in BUTTONS {
        if !authored
            .as_ref()
            .is_some_and(|authored| authored.button(button))
        {
            continue;
        }
        for (edge, down) in [
            (mouse.just_pressed(button), true),
            (mouse.just_released(button), false),
        ] {
            if edge {
                scripted = true;
                tape.input(Input::Button(button, down));
            }
        }
    }
    tape.frame.script |= scripted;
    if tape
        .frame
        .input
        .iter()
        .any(|input| matches!(input, Input::Button(..)))
        && let Some(control) = named.under_pointer()
        && let Some(name) = named.name(control)
    {
        // The script points at a control's middle, wherever the mouse is.
        let at = windows
            .single()
            .ok()
            .and_then(Window::physical_cursor_position)
            .filter(|_| !scripted)
            .and_then(|at| named.place(control, at))
            .unwrap_or(Vec2::splat(0.5));
        tape.frame.on = Some((name, at));
    }
    let mut clicked: Vec<_> = named
        .interactive
        .iter()
        .filter(|(control, ..)| clicks.clicked(*control))
        .filter_map(|(control, ..)| named.name(control))
        .collect();
    clicked.sort_by(|a, b| (&a.window, &a.id).cmp(&(&b.window, &b.id)));
    tape.frame
        .did
        .extend(clicked.into_iter().map(Outcome::Clicked));
}

/// What the client holds as a frame ends.
type Stands<'w> = (
    Res<'w, OnlineState>,
    ResMut<'w, Typing>,
    Res<'w, KeyMap>,
    Res<'w, Shown>,
    Res<'w, Asked>,
);

/// Ends the frame: leaves out typed text, notes the windows that opened or
/// closed, and hands the frame on if a character was playing.
fn finish(
    mut tape: ResMut<Tape>,
    (online, mut typing, map, shown, asked): Stands<'_>,
    real: RealClock,
    mut keyboard: MessageReader<KeyboardInput>,
    authored: Option<Res<AuthoredInput>>,
    (settings, scale): (Res<crate::ViewerSettings>, Option<Res<UiScale>>),
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    for (key, id) in keyboard.read_with_id() {
        if authored.as_ref().is_some_and(|authored| authored.typed(id)) {
            tape.frame.script = true;
            tape.input(Input::Key {
                key: key.key_code,
                down: key.state.is_pressed(),
                repeat: key.repeat,
            });
        }
    }
    // A box can take the keyboard and give it back within one frame.
    tape.typing |= typing.bypass_change_detection().take_held()
        || !typing.gameplay_available()
        || typing.spell_search_claimed
        || !typing.chat_events.is_empty();
    tape.redact(&map);
    if !playing(&online) {
        tape.skipped = tape.skipped.saturating_add(tape.frame.us);
        return;
    }
    let showing: BTreeSet<_> = shown.ids().filter(|id| shown.displayed(*id)).collect();
    if let Some(before) = tape.shown.replace(showing.clone()) {
        let opened = showing.difference(&before);
        let closed = before.difference(&showing);
        let did = &mut tape.frame.did;
        did.extend(opened.map(|id| Outcome::Opened(id.key().into_owned())));
        did.extend(closed.map(|id| Outcome::Closed(id.key().into_owned())));
    } else {
        let window = windows.single().ok();
        tape.send(Entry::Setup(Setup {
            build: settings.0.build_identity.map(str::to_owned),
            client: variant(&settings.0.installed_client),
            size: window.map(Window::physical_size).unwrap_or_default(),
            scale: window.map_or(1.0, Window::scale_factor),
            ui_scale: scale.map_or(1.0, |scale| scale.0),
            windows: showing.iter().map(|id| id.key().into_owned()).collect(),
        }));
    }
    let changes = tape.subjects.changes(online.world(), &asked, real.now());
    tape.frame.did.extend(changes);
    let mut frame = std::mem::take(&mut tape.frame);
    frame.us = frame.us.saturating_add(std::mem::take(&mut tape.skipped));
    tape.send(Entry::Frame(frame));
}

#[cfg(test)]
mod tests;
