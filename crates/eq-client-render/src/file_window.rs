//! The skin's file window, as the Titanium program has it
//! (`EQUI_FileSelectionWnd.xml`, screen `FileSelectionWnd`; eqgame.exe
//! constructor 0x501ea9, opening 0x5025bc; read eq-0c4). The Music Player's
//! Add and Save buttons open it.
//!
//! - It browses the computer from the top ("My Computer": the drives),
//!   folders and files together, folders shown as `[name]`, and filters
//!   nothing. Opening it keeps the folder the last use left it in, and
//!   empties its Entry box, which takes the keyboard.
//! - A click chooses a row; a file's name goes to the Entry box, and with
//!   Ctrl in Add mode several files may be chosen, the box then saying
//!   eqstr 3189. A double click on a folder goes into it, on a file
//!   accepts it. `UpButton` goes to the folder above, and the `DirHistory`
//!   box to any folder above.
//! - OK (or Enter in the box) accepts: the chosen files when the box says
//!   3189, else the typed name, taken as a whole path when it has a `:`
//!   (or, here, is absolute), else in the current folder. A typed folder
//!   is gone into instead. Cancel and the close box cancel.
//! - It is not modal: while it is open only the Music Player's buttons do
//!   nothing.
//!
//! Escape closes it through the generic close, which in the program does
//! not tell the Music Player (read, not run); here any closing cancels, so
//! the player's buttons never stay dead. The Entry box has the keyboard
//! when the window opens, and an Escape typed there closes the window too,
//! so one press closes it either way (live look 12-09; the program's edit
//! box handling of Escape is not read).

use crate::controls_base::{Button, Interaction};
use crate::keys::{Holder, Keyboard};
use crate::{
    keys::{Typing, search},
    windows::{Shown, Stack, WindowId},
};
use bevy::{
    clipboard::{Clipboard, ClipboardRead},
    input::keyboard::{Key, KeyboardInput},
    prelude::*,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub(crate) const WINDOW: WindowId = WindowId::FileSelection;
/// What the Entry box says while several files are chosen.
const MULTIPLE: u32 = 3189;
const MULTIPLE_WORDS: &str = "Multiple Files Selected";
/// The top of the browsing, above the drives.
const TOP: &str = "My Computer";
/// Two clicks on a row this close together are a double click
/// (Windows' default double-click time).
const DOUBLE_CLICK: Duration = Duration::from_millis(500);
/// The longest name the Entry box takes.
const LONGEST: usize = 260;
/// The height of a row of the list.
const ROW_HEIGHT: f32 = 16.0;

/// What the window was opened for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    /// The Music Player's Add: one or more files.
    Add,
    /// The Music Player's Save: one file name.
    Save,
}

/// How the window was answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Accepted(Mode, Vec<PathBuf>),
    Cancelled(Mode),
}

/// A row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Item {
    name: String,
    path: PathBuf,
    folder: bool,
}

impl Item {
    fn shown(&self) -> String {
        if self.folder {
            format!("[{}]", self.name)
        } else {
            self.name.clone()
        }
    }
}

/// The window's state.
#[derive(Resource, Default)]
pub(crate) struct FileWindow {
    /// The folder shown; None for the top.
    folder: Option<PathBuf>,
    /// What it is open for; None while closed.
    mode: Option<Mode>,
    items: Vec<Item>,
    /// The chosen rows, in the order chosen.
    chosen: Vec<usize>,
    /// The Entry box's words.
    entry: String,
    /// Whether the Entry box has the keyboard.
    focus: bool,
    /// Bumped whenever the rows change.
    revision: u64,
    answer: Option<Answer>,
    /// The last row clicked, and when.
    last_click: Option<(usize, Instant)>,
    /// The drives, looked for once each time the window opens: probing a
    /// lost network drive can take seconds.
    drives: Option<Vec<PathBuf>>,
}

impl FileWindow {
    /// Opens the window for `mode`, where it last was.
    pub(crate) fn open(&mut self, mode: Mode) {
        self.mode = Some(mode);
        self.drives = None;
        self.entry.clear();
        self.focus = true;
        self.answer = None;
        self.refresh();
    }

    /// Whether the window is open for the Music Player.
    pub(crate) const fn serving(&self) -> bool {
        self.mode.is_some()
    }

    /// The answer, once.
    pub(crate) fn take_answer(&mut self) -> Option<Answer> {
        self.answer.take()
    }

    /// Answers as OK would with `paths`, for a test of what reads it.
    #[cfg(test)]
    pub(crate) fn answer_for_test(&mut self, mode: Mode, paths: Vec<PathBuf>) {
        self.answer = Some(Answer::Accepted(mode, paths));
    }

    fn refresh(&mut self) {
        self.items = match self.folder.as_deref() {
            Some(folder) => list(folder),
            None => self
                .drives
                .get_or_insert_with(roots)
                .iter()
                .map(PathBuf::as_path)
                .map(drive)
                .collect(),
        };
        self.chosen.clear();
        self.last_click = None;
        self.revision += 1;
    }

    fn go(&mut self, folder: Option<PathBuf>) {
        self.folder = folder;
        self.refresh();
    }

    /// The folder above, or the top from a drive.
    fn up(&mut self) {
        let above = self
            .folder
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        self.go(above);
    }

    /// The folders from the top down to the one shown: the `DirHistory`
    /// box's choices.
    pub(crate) fn chain(&self) -> Vec<String> {
        std::iter::once(TOP.to_owned())
            .chain(self.ancestors().iter().map(|path| name(path)))
            .collect()
    }

    fn ancestors(&self) -> Vec<PathBuf> {
        let mut chain: Vec<PathBuf> = self
            .folder
            .iter()
            .flat_map(|folder| folder.ancestors())
            .map(Path::to_path_buf)
            .collect();
        chain.reverse();
        chain
    }

    /// Goes to the `index`th folder of [`Self::chain`].
    pub(crate) fn jump(&mut self, index: usize) {
        let to = index
            .checked_sub(1)
            .and_then(|index| self.ancestors().get(index).cloned());
        self.go(to);
    }

    /// The folder shown, as the `DirHistory` box says it.
    pub(crate) fn current(&self) -> String {
        self.folder.as_deref().map_or_else(|| TOP.to_owned(), name)
    }

    /// A click on a row at `now`, with Ctrl held or not.
    fn click(&mut self, row: usize, ctrl: bool, now: Instant, multiple: &str) {
        let Some(item) = self.items.get(row).cloned() else {
            return;
        };
        let double = self.last_click.is_some_and(|(last, at)| {
            last == row && now.saturating_duration_since(at) <= DOUBLE_CLICK
        });
        self.last_click = Some((row, now));
        if double {
            if item.folder {
                self.go(Some(item.path));
            } else {
                self.chosen = vec![row];
                self.entry = item.name;
                self.accept(multiple);
            }
            return;
        }
        if ctrl && self.mode == Some(Mode::Add) && !item.folder {
            if let Some(at) = self.chosen.iter().position(|chosen| *chosen == row) {
                self.chosen.remove(at);
            } else {
                self.chosen.push(row);
            }
        } else {
            self.chosen = vec![row];
        }
        let files: Vec<&Item> = self
            .chosen
            .iter()
            .filter_map(|row| self.items.get(*row))
            .filter(|item| !item.folder)
            .collect();
        match files.as_slice() {
            [] => {}
            [one] => self.entry = one.name.clone(),
            _ => multiple.clone_into(&mut self.entry),
        }
    }

    /// OK: answers with the files named, or goes into a typed folder.
    fn accept(&mut self, multiple: &str) {
        let Some(mode) = self.mode else {
            return;
        };
        let typed = self.entry.trim();
        let paths: Vec<PathBuf> = if typed == multiple && self.chosen.len() > 1 {
            self.chosen
                .iter()
                .filter_map(|row| self.items.get(*row))
                .filter(|item| !item.folder)
                .map(|item| item.path.clone())
                .collect()
        } else if typed.is_empty() {
            return;
        } else {
            let path = PathBuf::from(typed);
            let whole = typed.contains(':') || path.is_absolute();
            match (&self.folder, whole) {
                (Some(folder), false) => vec![folder.join(typed)],
                (_, true) => vec![path],
                // At the top a bare name names nothing.
                (None, false) => return,
            }
        };
        if let [one] = paths.as_slice()
            && one.is_dir()
        {
            self.entry.clear();
            self.go(Some(one.clone()));
            return;
        }
        self.answer = Some(Answer::Accepted(mode, paths));
        self.mode = None;
        self.focus = false;
    }

    fn cancel(&mut self) {
        if let Some(mode) = self.mode.take() {
            self.answer = Some(Answer::Cancelled(mode));
        }
        self.focus = false;
    }
}

/// A path's last part, or the whole path for a drive or the root.
fn name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.to_string_lossy().into_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// A drive's row.
fn drive(path: &Path) -> Item {
    Item {
        name: path
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_owned(),
        path: path.to_path_buf(),
        folder: true,
    }
}

/// The rows for `folder`: folders, then files, each by name.
fn list(folder: &Path) -> Vec<Item> {
    let mut items: Vec<Item> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| Item {
            name: entry.file_name().to_string_lossy().into_owned(),
            folder: entry.path().is_dir(),
            path: entry.path(),
        })
        .collect();
    items.sort_by_cached_key(|item| (!item.folder, item.name.to_lowercase()));
    items
}

/// The drives: each letter's root that exists; `/` elsewhere.
fn roots() -> Vec<PathBuf> {
    #[cfg(test)]
    tests::DRIVE_PROBES.with(|count| count.set(count.get() + 1));
    if cfg!(windows) {
        (b'A'..=b'Z')
            .map(|letter| PathBuf::from(format!("{}:\\", char::from(letter))))
            .filter(|root| root.is_dir())
            .collect()
    } else {
        vec![PathBuf::from("/")]
    }
}

/// The window's buttons.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Control {
    Up,
    Ok,
    Cancel,
}

impl Control {
    pub(crate) fn of(id: &str) -> Option<Self> {
        Some(match id {
            "UpButton" => Self::Up,
            "OK" => Self::Ok,
            "Cancel" => Self::Cancel,
            _ => return None,
        })
    }
}

/// Whether a skin's text box is the window's Entry box.
pub(crate) fn is_box(owner: WindowId, id: Option<&str>) -> bool {
    owner == WINDOW && id == Some("Entry")
}

/// The Entry box, which a click gives the keyboard.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct EntryBox;

/// The words shown in the Entry box.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct EntryWords;

/// A row of the list.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Row(usize);

/// The window's list, which the client fills from the folder.
#[derive(Component, Clone, Debug, Default)]
pub(crate) struct FileRows {
    drawn: Option<u64>,
}

fn multiple_words(messages: Option<&crate::hud::messages::Messages>) -> String {
    messages
        .and_then(|messages| messages.formatted(MULTIPLE, &[]))
        .unwrap_or_else(|| MULTIPLE_WORDS.to_owned())
}

/// The buttons and rows; closing the window any way cancels.
fn buttons(
    controls: crate::clicks::Clicks<Control>,
    rows: crate::clicks::Clicks<Row>,
    (keys, messages): (
        Res<ButtonInput<KeyCode>>,
        Option<Res<crate::hud::messages::Messages>>,
    ),
    mut files: ResMut<FileWindow>,
    (mut shown, mut stack): (ResMut<Shown>, ResMut<Stack>),
    real: crate::real_clock::RealClock,
    mut was_serving: Local<bool>,
) {
    let multiple = multiple_words(messages.as_deref());
    if files.serving() && !*was_serving {
        shown.open(WINDOW);
        stack.raise(WINDOW);
    }
    if files.serving() && shown.displayed(WINDOW) {
        let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
        for Row(row) in rows.iter() {
            files.click(*row, ctrl, real.now(), &multiple);
        }
        for control in controls.iter() {
            match control {
                Control::Up => files.up(),
                Control::Ok => files.accept(&multiple),
                Control::Cancel => files.cancel(),
            }
        }
    } else if files.serving() && *was_serving && !shown.is_open(WINDOW) {
        files.cancel();
    }
    if !files.serving() && shown.is_open(WINDOW) {
        shown.close(WINDOW);
    }
    *was_serving = files.serving();
}

/// A click in the Entry box gives it the keyboard; a click anywhere else
/// takes it back.
fn focus(
    mouse: Res<ButtonInput<MouseButton>>,
    boxes: Query<&Interaction, With<EntryBox>>,
    shown: Res<Shown>,
    mut files: ResMut<FileWindow>,
    mut typing: ResMut<Typing>,
) {
    if !shown.displayed(WINDOW) {
        files.focus = false;
    } else if mouse.any_just_pressed([MouseButton::Left, MouseButton::Right]) {
        files.focus = boxes
            .iter()
            .any(|interaction| *interaction == Interaction::Pressed);
    }
    typing.set(Holder::FileName, files.focus);
    if typing.has(Holder::FileName) {
        typing.composing = false;
        typing.set(Holder::Quantity, false);
        typing.set(Holder::MapSearch, false);
    }
}

/// Typing in the Entry box; Enter accepts, Escape closes the window.
fn keyboard(
    mut events: MessageReader<KeyboardInput>,
    mut files: ResMut<FileWindow>,
    mut typing: ResMut<Typing>,
    keys: Res<ButtonInput<Key>>,
    messages: Option<Res<crate::hud::messages::Messages>>,
    clipboard: Option<ResMut<Clipboard>>,
    mut paste: Local<Option<ClipboardRead>>,
) {
    if !files.focus {
        events.clear();
        *paste = None;
        return;
    }
    let typed: Vec<_> = events
        .read_with_id()
        .filter(|(_, id)| !typing.spell_search_captured(*id))
        .map(|(event, _)| event.clone())
        .collect();
    let files = &mut *files;
    match search::edit_up_to(
        &mut files.entry,
        LONGEST,
        &typed,
        &keys,
        clipboard.map(ResMut::into_inner),
        &mut paste,
    ) {
        Some(search::Finish::Enter) => files.accept(&multiple_words(messages.as_deref())),
        // One press closes the window, as Escape does once the box has
        // let the keyboard go; the box keeps the press from reaching the
        // windows under it.
        Some(search::Finish::Escape) => {
            files.cancel();
            typing.take_escape();
        }
        None => {}
    }
}

/// Fills the list again whenever the folder changes, and marks the rows
/// chosen.
fn fill(
    mut commands: Commands,
    files: Res<FileWindow>,
    mut lists: Query<(Entity, &mut FileRows, Option<&Children>)>,
    mut rows: Query<(&Row, &mut BackgroundColor)>,
) {
    for (entity, mut list, children) in &mut lists {
        if list.drawn == Some(files.revision) {
            continue;
        }
        list.drawn = Some(files.revision);
        if let Some(children) = children {
            for child in children {
                commands.entity(*child).despawn();
            }
        }
        for (index, item) in files.items.iter().enumerate() {
            commands.spawn((
                Button,
                Row(index),
                Node {
                    height: px(ROW_HEIGHT),
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(Color::NONE),
                ChildOf(entity),
                children![(
                    crate::theme::text(
                        item.shown(),
                        crate::theme::Size::Small,
                        crate::theme::INK_BRIGHT
                    ),
                    TextLayout::new(Justify::Left, LineBreak::NoWrap),
                    bevy::ui::FocusPolicy::Pass,
                )],
            ));
        }
    }
    if files.is_changed() {
        for (Row(row), mut background) in &mut rows {
            background.set_if_neq(BackgroundColor(if files.chosen.contains(row) {
                crate::theme::BUTTON
            } else {
                Color::NONE
            }));
        }
    }
}

/// The Entry box's words, with a caret while it has the keyboard.
fn show(files: Res<FileWindow>, mut words: Query<&mut Text, With<EntryWords>>) {
    for mut text in &mut words {
        let mut wanted = files.entry.clone();
        if files.focus {
            wanted.push('|');
        }
        if text.0 != wanted {
            text.0 = wanted;
        }
    }
}

/// Registers the file window.
pub(crate) fn install(app: &mut App) {
    app.init_resource::<FileWindow>()
        .add_systems(Update, focus.in_set(Keyboard::Claims(Holder::FileName)))
        .add_systems(Update, keyboard.in_set(Keyboard::Reads(Holder::FileName)))
        .add_systems(Update, buttons.in_set(crate::Slot::Buttons))
        .add_systems(Update, (fill, show).in_set(crate::Slot::Fill));
}

/// The window's folder: its drop-down lists the folders from the top down to
/// the one shown.
#[derive(Clone, Copy, Debug)]
struct Folder;

impl crate::skinned::Chooses for Folder {
    fn listed(&self, _authored: &[String]) -> Vec<String> {
        Vec::new()
    }

    fn choices(&self, world: &mut World, _authored: &[String]) -> Option<Vec<String>> {
        Some(
            world
                .get_resource::<FileWindow>()
                .map(FileWindow::chain)
                .unwrap_or_default(),
        )
    }

    fn choose(&self, world: &mut World, index: usize, _choice: &str) {
        if let Some(mut files) = world.get_resource_mut::<FileWindow>() {
            files.jump(index);
        }
    }

    fn chosen(&self, world: &World, _drop_down: &crate::skinned::DropDown) -> Option<String> {
        world.get_resource::<FileWindow>().map(FileWindow::current)
    }
}

/// How the file window binds its skin's buttons.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn text_box(
        &self,
        id: Option<&str>,
        owner: crate::windows::WindowId,
        boxed: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        if is_box(owner, id) {
            boxed.insert((Button, EntryBox));
        }
    }
    fn text_words(
        &self,
        id: Option<&str>,
        _owner: crate::windows::WindowId,
        words: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        if id == Some("Entry") {
            words.insert(EntryWords);
        }
    }

    fn drop_down(
        &self,
        id: &str,
        _owner: crate::windows::WindowId,
    ) -> Option<crate::skinned::Choice> {
        (id == "DirHistory").then(|| crate::skinned::choice(Folder))
    }
    fn list(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Listed> {
        (id == "FileList").then(|| crate::skinned::Listed::carries(|_| FileRows::default()))
    }

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        Control::of(id).map(crate::skinned::Bound::carries)
    }
}

#[cfg(test)]
mod tests;
