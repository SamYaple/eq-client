//! The skin's text entry window (`EQUI_TextEntryWnd.xml`, screen
//! `TextEntryWnd`), as the Titanium program has it (constructor 0x560a6c,
//! opening 0x560e32): one line of text that another window asks for, such as
//! the name of a new bandolier set.
//!
//! - It opens with its box empty, and the box has the keyboard.
//! - OK is greyed out while the box is empty (0x560cfb). Enter in the box
//!   acts as OK, and only while OK may be pressed (0x560c9e).
//! - Cancel and the close box cancel (0x560c16), and so does Escape
//!   (inferred: the program's Escape closes the window, and closing it
//!   cancels).
//!
//! One question waits at a time; another takes its place. It is withdrawn
//! when the player leaves the world.
use crate::controls_base::{Button, Interaction};
use crate::keys::{Holder, Keyboard};
use crate::{
    Slot, Stage,
    clicks::Clicks,
    keys::{Typing, search},
    online::OnlineState,
    skinned::{Bound, Labelled, Standing, Stands},
    windows::{Shown, Stack, WindowId},
};
use bevy::{
    clipboard::{Clipboard, ClipboardRead},
    ecs::system::EntityCommands,
    input::keyboard::{Key, KeyboardInput},
    prelude::*,
};

const WINDOW: WindowId = WindowId::TextEntry;

/// What a window asks for.
#[derive(Debug)]
struct Question {
    /// The window that asks, which takes the answer.
    asker: WindowId,
    prompt: String,
    /// The longest answer, in bytes.
    longest: usize,
}

/// The question that waits, and what is typed so far.
#[derive(Resource, Debug, Default)]
pub(crate) struct TextEntry {
    question: Option<Question>,
    /// Whether the question still has to open the window.
    opening: bool,
    entry: String,
    /// Whether the box has the keyboard.
    focus: bool,
    answer: Option<(WindowId, String)>,
}

impl TextEntry {
    /// Asks for a line of at most this many bytes, for this window.
    pub(crate) fn ask(&mut self, asker: WindowId, prompt: String, longest: usize) {
        *self = Self {
            question: Some(Question {
                asker,
                prompt,
                longest,
            }),
            opening: true,
            focus: true,
            ..Self::default()
        };
    }

    /// The line this window asked for, once.
    pub(crate) fn take_answer(&mut self, asker: WindowId) -> Option<String> {
        self.answer
            .take_if(|(asked, _)| *asked == asker)
            .map(|(_, line)| line)
    }

    /// OK, while it may be pressed.
    fn accept(&mut self) {
        if self.entry.is_empty() {
            return;
        }
        if let Some(question) = self.question.take() {
            self.answer = Some((question.asker, std::mem::take(&mut self.entry)));
        }
        self.focus = false;
    }

    fn cancel(&mut self) {
        *self = Self::default();
    }
}

/// The window's buttons.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[require(Stands(control_stands))]
pub(crate) enum Control {
    Ok,
    Cancel,
}

/// OK is greyed out while nothing is typed.
fn control_stands(world: &World, button: Entity) -> Standing {
    Standing {
        greyed: world.get::<Control>(button) == Some(&Control::Ok)
            && world
                .get_resource::<TextEntry>()
                .is_none_or(|entry| entry.entry.is_empty()),
        ..default()
    }
}

/// The box, which a click gives the keyboard.
#[derive(Component, Clone, Copy, Debug)]
struct EntryBox;

/// The words in the box.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct EntryWords;

/// The words that say what is asked for.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Prompt;

fn buttons(controls: Clicks<Control>, mut entry: ResMut<TextEntry>) {
    for control in controls.iter() {
        match control {
            Control::Ok => entry.accept(),
            Control::Cancel => entry.cancel(),
        }
    }
}

/// Keeps the window open while a question waits; closing it any way cancels.
fn window(
    online: Res<OnlineState>,
    mut entry: ResMut<TextEntry>,
    (mut shown, mut stack): (ResMut<Shown>, ResMut<Stack>),
) {
    if entry.question.is_some()
        && (!online.in_world() || (!entry.opening && !shown.is_open(WINDOW)))
    {
        entry.cancel();
    }
    if entry.question.is_none() {
        if shown.is_open(WINDOW) {
            shown.close(WINDOW);
        }
    } else if entry.opening {
        entry.opening = false;
        shown.open(WINDOW);
        stack.raise(WINDOW);
    }
}

/// A click in the box gives it the keyboard; a click anywhere else takes it
/// back.
fn focus(
    mouse: Res<ButtonInput<MouseButton>>,
    boxes: Query<&Interaction, With<EntryBox>>,
    shown: Res<Shown>,
    mut entry: ResMut<TextEntry>,
    mut typing: ResMut<Typing>,
) {
    let focus = if entry.opening {
        entry.focus
    } else if !shown.displayed(WINDOW) {
        false
    } else if mouse.any_just_pressed([MouseButton::Left, MouseButton::Right]) {
        boxes
            .iter()
            .any(|interaction| *interaction == Interaction::Pressed)
    } else {
        entry.focus
    };
    if entry.focus != focus {
        entry.focus = focus;
    }
    typing.set(Holder::TextEntry, focus);
    if focus {
        typing.composing = false;
        typing.set(Holder::Quantity, false);
        typing.set(Holder::MapSearch, false);
    }
}

/// Typing in the box: Enter is OK, and Escape closes the window.
fn keyboard(
    mut events: MessageReader<KeyboardInput>,
    mut entry: ResMut<TextEntry>,
    mut typing: ResMut<Typing>,
    keys: Res<ButtonInput<Key>>,
    clipboard: Option<ResMut<Clipboard>>,
    mut paste: Local<Option<ClipboardRead>>,
) {
    let Some(longest) = entry
        .question
        .as_ref()
        .map(|question| question.longest)
        .filter(|_| entry.focus)
    else {
        events.clear();
        *paste = None;
        return;
    };
    let typed: Vec<_> = events
        .read_with_id()
        .filter(|(_, id)| !typing.spell_search_captured(*id))
        .map(|(event, _)| event.clone())
        .collect();
    let finish = search::edit_up_to(
        &mut entry.entry,
        longest,
        &typed,
        &keys,
        clipboard.map(ResMut::into_inner),
        &mut paste,
    );
    match finish {
        Some(search::Finish::Enter) => entry.accept(),
        Some(search::Finish::Escape) => {
            entry.cancel();
            typing.take_escape();
        }
        None => {}
    }
}

/// Writes the question and what is typed, with a caret while the box has the
/// keyboard.
fn show(
    entry: Res<TextEntry>,
    mut prompts: Query<&mut Text, (With<Prompt>, Without<EntryWords>)>,
    mut words: Query<&mut Text, With<EntryWords>>,
) {
    let write = |text: &mut Mut<Text>, wanted: &str| {
        if text.0 != wanted {
            wanted.clone_into(&mut text.0);
        }
    };
    let prompt = entry
        .question
        .as_ref()
        .map_or("", |question| question.prompt.as_str());
    for mut text in &mut prompts {
        write(&mut text, prompt);
    }
    let caret = if entry.focus { "|" } else { "" };
    let typed = format!("{}{caret}", entry.entry);
    for mut text in &mut words {
        write(&mut text, &typed);
    }
}

/// How the window binds its skin's box, words and buttons.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn label(&self, name: &str, _owner: WindowId) -> Option<Labelled> {
        matches!(name, "TEW_Prompt" | "Prompt").then(|| Labelled::carries(Prompt))
    }

    fn text_box(&self, id: Option<&str>, _owner: WindowId, boxed: &mut EntityCommands<'_>) {
        if id == Some("Entry") {
            boxed.insert((Button, EntryBox));
        }
    }

    fn text_words(&self, id: Option<&str>, _owner: WindowId, words: &mut EntityCommands<'_>) {
        if id == Some("Entry") {
            words.insert(EntryWords);
        }
    }

    fn button(&self, id: &str, _owner: WindowId) -> Option<Bound> {
        let control = match id {
            "OK" => Control::Ok,
            "Cancel" => Control::Cancel,
            _ => return None,
        };
        Some(Bound::carries(control))
    }
}

/// The window's state, without its systems.
pub(crate) fn state(app: &mut App) {
    app.init_resource::<TextEntry>();
}

/// Registers the window.
pub(crate) struct TextEntryPlugin;

impl Plugin for TextEntryPlugin {
    fn build(&self, app: &mut App) {
        state(app);
        app.add_systems(
            Update,
            (
                focus.in_set(Keyboard::Claims(Holder::TextEntry)),
                keyboard.in_set(Keyboard::Reads(Holder::TextEntry)),
                buttons.in_set(Slot::Buttons),
                window
                    .in_set(Stage::Present)
                    .after(Slot::Opening)
                    .before(crate::bandolier::window),
                show.in_set(Slot::Fill),
            ),
        );
    }
}
