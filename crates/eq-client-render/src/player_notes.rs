//! The Notes window and `/note`, as the Titanium program has them (read
//! eq-60l; `EQUI_PlayerNotesWindow.xml`, screen `PlayerNotesWindow`).
//!
//! - `/note` alone shows the window; it never toggles, and no key or
//!   selector button opens it. Its one box holds the notes, up to 10,000
//!   characters, and Enter in it starts a new line.
//! - `/note <words>` adds a line, "[" + the local time as `ctime()` writes
//!   it + "]" + the words, without opening the window, and saves at once.
//!   When the notes would reach 10,000 characters it says eqstr 13224 and
//!   adds nothing.
//! - The notes are saved when the window closes, after each `/note
//!   <words>`, and on leaving the world, as the program saves them; and,
//!   this client's own guard against losing them, a few seconds after the
//!   last edit and as the client exits.
//!
//! The program keeps the notes in `notes.txt` in the game's folder, one
//! file for every account and character. This client keeps its own
//! `notes.txt` in its settings directory, also one for every character,
//! starting from the installation's file, which it never writes.
use crate::chat::commands::{Handled, Line};
use crate::controls_base::{Button, Interaction};
use crate::keys::{Holder, Keyboard};
use crate::{
    keys::{Typing, search},
    online::OnlineState,
    profile_files::{FileKind, Found},
    windows::{Shown, Stack, WindowId},
};
use bevy::{
    clipboard::{Clipboard, ClipboardRead},
    input::keyboard::{Key, KeyboardInput},
    prelude::*,
};
use eq_client_state::{ask, asks::Asks};

/// How the Notes window binds its skin: its box takes the keyboard and
/// shows the player's notes.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn text_box(
        &self,
        id: Option<&str>,
        owner: crate::windows::WindowId,
        boxed: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        if is_box(owner, id) {
            boxed.insert((Button, NotesBox));
        }
    }
    fn text_words(
        &self,
        id: Option<&str>,
        _owner: crate::windows::WindowId,
        words: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        if id == Some("PlayerNotesInput") {
            words.insert(NotesWords);
        }
    }
}

#[cfg(test)]
mod tests;

const WINDOW: WindowId = WindowId::PlayerNotes;
/// The notes file, in the game's folder for the program and in this
/// client's settings directory for this client.
const FILE: &str = "notes.txt";
const FILES: FileKind = FileKind::new("notes").shared(FILE);
/// The most characters the notes hold.
pub(crate) const LONGEST: usize = 10_000;
/// The line for a note that would not fit.
const FULL: u32 = 13_224;
/// This client's words for it, where the installation lacks the line.
const FULL_WORDS: &str = "Failed to add note.  Make sure notes.txt is not read only.";
/// How long after the last edit in the box the notes are saved.
const SETTLE: std::time::Duration = std::time::Duration::from_secs(3);

/// What a typed `/note` asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// No words: show the window.
    Open,
    /// Words to add as a line.
    Add(String),
}

impl Asked {
    /// A typed line, spelled out, that is `/note`; None for any other.
    pub(crate) fn typed(input: &str) -> Option<Self> {
        let rest = input.strip_prefix('/')?;
        let (word, words) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        if !word.eq_ignore_ascii_case("note") {
            return None;
        }
        let words = words.trim();
        Some(if words.is_empty() {
            Self::Open
        } else {
            Self::Add(words.to_owned())
        })
    }
}

impl Notes {
    /// Whether the box's last unsaved edit is [`SETTLE`] old at `now`.
    fn settled(&self, now: std::time::Instant) -> bool {
        self.edited
            .is_some_and(|edited| now.saturating_duration_since(edited) >= SETTLE)
    }
}

/// Whether a skin's text box is the Notes window's box.
pub(crate) fn is_box(owner: WindowId, id: Option<&str>) -> bool {
    owner == WINDOW && id == Some("PlayerNotesInput")
}

/// The Notes window's box, which a click gives the keyboard.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct NotesBox;

/// The words shown in the Notes window's box.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct NotesWords;

/// The notes and where they are kept.
#[derive(Resource, Default)]
pub(crate) struct Notes {
    text: String,
    store: crate::profile_files::Store,
    /// Whether the box has the keyboard.
    focus: bool,
    /// When the box was last edited, until the edit is saved.
    edited: Option<std::time::Instant>,
}

impl AsMut<crate::profile_files::Store> for Notes {
    fn as_mut(&mut self) -> &mut crate::profile_files::Store {
        &mut self.store
    }
}

/// Saves edits not saved yet as the client exits.
impl Drop for Notes {
    fn drop(&mut self) {
        if self.store.loaded {
            self.save(std::time::Instant::now());
            self.store.attempt_pending_on_exit();
        }
    }
}

impl Notes {
    /// The notes.
    #[cfg(test)]
    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    /// Adds a note's line, stamped `time`; false, adding nothing, when the
    /// notes would reach [`LONGEST`] characters.
    pub(crate) fn add(&mut self, words: &str, time: &str) -> bool {
        let line = format!("[{time}]{words}\n");
        if self.text.chars().count() + line.chars().count() >= LONGEST {
            return false;
        }
        self.text.push_str(&line);
        true
    }

    /// Notes read from a file's text: its line ends as text mode reads
    /// them, and no more than [`LONGEST`] characters.
    pub(crate) fn read(text: &str) -> String {
        text.replace("\r\n", "\n").chars().take(LONGEST).collect()
    }

    fn save(&mut self, now: std::time::Instant) {
        self.edited = None;
        let text = self.text.replace('\n', "\r\n");
        self.store.save_own(&FILES, Some(text), now);
    }
}

/// Reads the notes once the settings directory is known: this client's
/// own file, or else the installation's.
fn load(
    settings: Res<crate::ViewerSettings>,
    mut notes: ResMut<Notes>,
    real: crate::real_clock::RealClock,
) {
    let found = notes.store.follow(
        &FILES,
        (settings.0.settings_directory.as_ref(), None),
        real.now(),
        false,
        || None,
    );
    let Some(found) = found else {
        return;
    };
    let missing = found == Found::Missing;
    let own = found.text();
    let text = own.clone().or_else(|| {
        let directory = settings.0.eq_directory.as_deref().filter(|_| missing)?;
        crate::help::read_latin1(directory, &[FILE])
    });
    notes.text = text.as_deref().map(Notes::read).unwrap_or_default();
    // The installation's notes are saved as this client's own only when
    // they change.
    let kept = own.unwrap_or_else(|| notes.text.replace('\n', "\r\n"));
    notes.store.loaded_text(kept);
}

/// Answers a typed `/note`, and saves the notes as the window closes and
/// on leaving the world.
fn answers(
    (mut chat, mut asks): (ResMut<crate::chat::ChatState>, ResMut<Asks>),
    mut notes: ResMut<Notes>,
    (mut shown, mut stack): (ResMut<Shown>, ResMut<Stack>),
    (online, messages): (
        Res<OnlineState>,
        Option<Res<crate::hud::messages::Messages>>,
    ),
    real: crate::real_clock::RealClock,
    (mut was_open, mut was_in): (Local<bool>, Local<bool>),
) {
    let now = real.now();
    match asks.take::<Asked>() {
        Some(Asked::Open) => {
            shown.open(WINDOW);
            stack.raise(WINDOW);
        }
        Some(Asked::Add(words)) => {
            let seconds = jiff::Timestamp::now().as_second();
            let time = crate::story::ctime(seconds, &jiff::tz::TimeZone::system());
            if notes.add(&words, &time) {
                notes.save(now);
            } else {
                let line = messages.as_deref().map_or_else(
                    || crate::chat::Said::own(FULL_WORDS),
                    |messages| messages.said_text(FULL, FULL_WORDS),
                );
                chat.history.push(crate::chat::system_line(line));
            }
        }
        None => {}
    }
    let open = shown.displayed(WINDOW);
    let in_world = online.in_world();
    if (*was_open && !open) || (*was_in && !in_world) || notes.settled(now) {
        notes.save(now);
    }
    if !in_world && shown.is_open(WINDOW) {
        shown.close(WINDOW);
    }
    (*was_open, *was_in) = (open, in_world);
}

/// A click in the box gives it the keyboard; a click anywhere else takes
/// it back.
fn focus(
    mouse: Res<ButtonInput<MouseButton>>,
    boxes: Query<&Interaction, With<NotesBox>>,
    shown: Res<Shown>,
    mut notes: ResMut<Notes>,
    mut typing: ResMut<Typing>,
) {
    if !shown.displayed(WINDOW) {
        notes.focus = false;
    } else if mouse.any_just_pressed([MouseButton::Left, MouseButton::Right]) {
        notes.focus = boxes
            .iter()
            .any(|interaction| *interaction == Interaction::Pressed);
    }
    typing.set(Holder::Notes, notes.focus);
    if typing.has(Holder::Notes) {
        typing.composing = false;
        typing.set(Holder::Quantity, false);
        typing.set(Holder::MapSearch, false);
    }
}

/// Typing in the box while it has the keyboard; Escape gives it back.
fn keyboard(
    mut events: MessageReader<KeyboardInput>,
    mut notes: ResMut<Notes>,
    mut typing: ResMut<Typing>,
    keys: Res<ButtonInput<Key>>,
    clipboard: Option<ResMut<Clipboard>>,
    mut paste: Local<Option<ClipboardRead>>,
    real: crate::real_clock::RealClock,
) {
    if !notes.focus {
        events.clear();
        *paste = None;
        return;
    }
    let typed: Vec<_> = events
        .read_with_id()
        .filter(|(_, id)| !typing.spell_search_captured(*id))
        .map(|(event, _)| event.clone())
        .collect();
    let notes = &mut *notes;
    let before = (!typed.is_empty() || paste.is_some()).then(|| notes.text.clone());
    let finished = search::edit_lines(
        &mut notes.text,
        LONGEST,
        &typed,
        &keys,
        clipboard.map(ResMut::into_inner),
        &mut paste,
    );
    if before.is_some_and(|before| before != notes.text) {
        notes.edited = Some(real.now());
    }
    if finished.is_some() {
        notes.focus = false;
        typing.take_escape();
    }
}

/// The box's words, with a caret while it has the keyboard.
fn show(notes: Res<Notes>, mut words: Query<&mut Text, With<NotesWords>>) {
    for mut text in &mut words {
        let mut wanted = notes.text.clone();
        if notes.focus {
            wanted.push('|');
        }
        if text.0 != wanted {
            text.0 = wanted;
        }
    }
}

ask!(Asked, Replaces, SessionEnds, AnyWorld);

/// `/note`.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    let asked = Asked::typed(line.text)?;
    Some(line.ask(asked))
}

/// Registers the notes.
pub(crate) fn install(app: &mut App) {
    app.init_resource::<Notes>()
        .add_systems(Update, focus.in_set(Keyboard::Claims(Holder::Notes)))
        .add_systems(Update, keyboard.in_set(Keyboard::Reads(Holder::Notes)))
        .add_systems(Update, (load, answers).chain().in_set(crate::Slot::Buttons))
        .add_systems(Update, show.in_set(crate::Slot::Fill));
}
