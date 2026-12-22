//! A recording as text: a line of setup, then a line for each frame in
//! which something happened and one for each quiet stretch between them.
use crate::confirm::Question;
use bevy::prelude::*;
use eq_client_assets::ui::InstalledClient;
use eq_client_core::{
    WorldEvent, WorldUpdate, confirmations::ConsentKind, exchange::ExchangeUpdate,
    group::GroupUpdate, inventory::InventoryUpdate, loot::LootUpdate, merchant::MerchantUpdate,
    training::TrainingUpdate, world::Link,
};
use serde_json::{Value, json};
use std::fmt::{self, Write as _};

/// The shape of the lines below.
const SCHEMA: u64 = 1;

/// How many quiet frames one line holds.
const QUIET: usize = 600;

/// The longest name kept of a control.
const NAME: usize = 80;

/// Input as the client reads it, in the order it arrived within its frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Input {
    /// The pointer moved to these physical pixels of the window.
    Move(Vec2),
    /// The pointer left the window.
    Leave,
    /// The mouse itself moved by this much.
    Motion(Vec2),
    /// A mouse button went down or up, by the role the player gave it.
    Button(MouseButton, bool),
    /// The wheel turned, in lines or in pixels.
    Wheel { lines: bool, by: Vec2 },
    /// A key went down, repeated or went up.
    Key {
        key: KeyCode,
        down: bool,
        repeat: bool,
    },
    /// The window gained or lost the focus.
    Focus(bool),
    /// The window lost the keyboard, so every key counts as up.
    KeyboardLost,
}

/// A control, by what stays the same when the interface is drawn again.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Control {
    /// The window it is in.
    pub(super) window: String,
    /// Its `ScreenID`, or its place among its window's nodes (`#2.0.1`).
    pub(super) id: String,
}

/// What a frame did to the interface. Admissions, targets, questions and
/// dialogs are numbered in the order the recording first saw them, from 1: a
/// replay tells one from the next without knowing which it was.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Outcome {
    /// A window came to show.
    Opened(String),
    /// A window stopped showing.
    Closed(String),
    /// A press that began on this control was let go over it.
    Clicked(Control),
    /// The character came to play in this admission.
    Admission(usize),
    /// Commands came to act on this target, or on none.
    Target(Option<usize>),
    /// The confirmation window came to ask this kind of question, or none.
    Asks(Option<(String, usize)>),
    /// The server's dialog came to be this one, or none.
    Dialog(Option<usize>),
}

/// One frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Frame {
    /// Time since the frame before it began, in microseconds.
    pub(super) us: u64,
    /// The input it read.
    pub(super) input: Vec<Input>,
    /// A running script made some of that input.
    pub(super) script: bool,
    /// The kinds of the updates it took from the session.
    pub(super) news: Vec<String>,
    /// The control under the pointer when a button moved, and where on it:
    /// 0, 0 is its top left corner and 1, 1 its bottom right.
    pub(super) on: Option<(Control, Vec2)>,
    /// What it did.
    pub(super) did: Vec<Outcome>,
}

impl Frame {
    fn quiet(&self) -> bool {
        self.input.is_empty() && self.news.is_empty() && self.on.is_none() && self.did.is_empty()
    }
}

/// What a run was made with, so a replay can be set up alike.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Setup {
    /// The build that recorded it.
    pub(super) build: Option<String>,
    /// The installed client's generation.
    pub(super) client: String,
    /// The window's size in physical pixels.
    pub(super) size: UVec2,
    /// The desktop's scale.
    pub(super) scale: f32,
    /// The interface's own scale.
    pub(super) ui_scale: f32,
    /// The windows showing as the first frame ended.
    pub(super) windows: Vec<String>,
}

/// Every key a recording can hold. Any other is left out.
const KEYS: [KeyCode; 101] = [
    KeyCode::KeyA,
    KeyCode::KeyB,
    KeyCode::KeyC,
    KeyCode::KeyD,
    KeyCode::KeyE,
    KeyCode::KeyF,
    KeyCode::KeyG,
    KeyCode::KeyH,
    KeyCode::KeyI,
    KeyCode::KeyJ,
    KeyCode::KeyK,
    KeyCode::KeyL,
    KeyCode::KeyM,
    KeyCode::KeyN,
    KeyCode::KeyO,
    KeyCode::KeyP,
    KeyCode::KeyQ,
    KeyCode::KeyR,
    KeyCode::KeyS,
    KeyCode::KeyT,
    KeyCode::KeyU,
    KeyCode::KeyV,
    KeyCode::KeyW,
    KeyCode::KeyX,
    KeyCode::KeyY,
    KeyCode::KeyZ,
    KeyCode::Digit0,
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
    KeyCode::Numpad0,
    KeyCode::Numpad1,
    KeyCode::Numpad2,
    KeyCode::Numpad3,
    KeyCode::Numpad4,
    KeyCode::Numpad5,
    KeyCode::Numpad6,
    KeyCode::Numpad7,
    KeyCode::Numpad8,
    KeyCode::Numpad9,
    KeyCode::NumpadAdd,
    KeyCode::NumpadSubtract,
    KeyCode::NumpadMultiply,
    KeyCode::NumpadDivide,
    KeyCode::NumpadDecimal,
    KeyCode::NumpadEnter,
    KeyCode::NumLock,
    KeyCode::F1,
    KeyCode::F2,
    KeyCode::F3,
    KeyCode::F4,
    KeyCode::F5,
    KeyCode::F6,
    KeyCode::F7,
    KeyCode::F8,
    KeyCode::F9,
    KeyCode::F10,
    KeyCode::F11,
    KeyCode::F12,
    KeyCode::Escape,
    KeyCode::Enter,
    KeyCode::Tab,
    KeyCode::Space,
    KeyCode::Backspace,
    KeyCode::Delete,
    KeyCode::Insert,
    KeyCode::Home,
    KeyCode::End,
    KeyCode::PageUp,
    KeyCode::PageDown,
    KeyCode::ArrowUp,
    KeyCode::ArrowDown,
    KeyCode::ArrowLeft,
    KeyCode::ArrowRight,
    KeyCode::ShiftLeft,
    KeyCode::ShiftRight,
    KeyCode::ControlLeft,
    KeyCode::ControlRight,
    KeyCode::AltLeft,
    KeyCode::AltRight,
    KeyCode::Minus,
    KeyCode::Equal,
    KeyCode::BracketLeft,
    KeyCode::BracketRight,
    KeyCode::Backslash,
    KeyCode::Semicolon,
    KeyCode::Quote,
    KeyCode::Backquote,
    KeyCode::Comma,
    KeyCode::Period,
    KeyCode::Slash,
    KeyCode::CapsLock,
    KeyCode::Pause,
    KeyCode::ScrollLock,
    KeyCode::PrintScreen,
];

/// Whether a recording can hold this key.
pub(super) fn known(key: KeyCode) -> bool {
    KEYS.contains(&key)
}

/// Every mouse button a recording can hold.
pub(super) const BUTTONS: [(MouseButton, &str); 5] = [
    (MouseButton::Left, "left"),
    (MouseButton::Right, "right"),
    (MouseButton::Middle, "middle"),
    (MouseButton::Back, "back"),
    (MouseButton::Forward, "forward"),
];

/// An enum whose `Debug` is derived, so its first word is the name of the
/// variant, as the source spells it. Only these are named in a recording:
/// text a type prints of itself never reaches one.
pub(super) trait Variants: fmt::Debug {}
impl Variants for WorldUpdate {}
impl Variants for Link {}
impl Variants for WorldEvent {}
impl Variants for InventoryUpdate {}
impl Variants for LootUpdate {}
impl Variants for MerchantUpdate {}
impl Variants for ExchangeUpdate {}
impl Variants for GroupUpdate {}
impl Variants for TrainingUpdate {}
impl Variants for ConsentKind {}
impl Variants for Question {}
impl Variants for InstalledClient {}

/// The name of the value's variant, and nothing in it.
pub(super) fn variant(value: &impl Variants) -> String {
    struct Name(String);
    impl fmt::Write for Name {
        fn write_str(&mut self, text: &str) -> fmt::Result {
            for letter in text.chars() {
                if !letter.is_ascii_alphanumeric() {
                    return Err(fmt::Error);
                }
                self.0.push(letter);
            }
            Ok(())
        }
    }
    let mut name = Name(String::new());
    // The refusal above ends the walk, so a long value costs no more.
    let _ = write!(name, "{value:?}");
    name.0
}

/// What kind of update this is: the names of its variants, from the outside
/// in, down to what the windows the player trades in are told.
pub(super) fn kind(update: &WorldUpdate) -> String {
    let within = match update {
        WorldUpdate::Connection(link) => variant(link),
        WorldUpdate::Game(event) => {
            let within = match event {
                WorldEvent::Inventory(update) => variant(update),
                WorldEvent::Loot(update) => variant(update),
                WorldEvent::Merchant(update) => variant(update),
                WorldEvent::Exchange(update) => variant(update),
                WorldEvent::Group(update) => variant(update),
                WorldEvent::Training(update) => variant(update),
                _ => return format!("Game/{}", variant(event)),
            };
            format!("{}/{within}", variant(event))
        }
        _ => return variant(update),
    };
    format!("{}/{within}", variant(update))
}

/// A control's own name with anything but a plain identifier left out: a
/// skin's file can call a control anything.
pub(super) fn identifier(name: &str) -> String {
    name.chars()
        .filter(|letter| letter.is_ascii_alphanumeric() || *letter == '_')
        .take(NAME)
        .collect()
}

/// Thousandths are finer than a pixel and keep the lines short.
fn number(value: f32) -> Value {
    json!((f64::from(value) * 1000.0).round() / 1000.0)
}

fn pair(at: Vec2) -> Value {
    json!([number(at.x), number(at.y)])
}

impl Control {
    fn json(&self) -> Value {
        json!({ "window": self.window, "id": self.id })
    }
}

impl Input {
    fn json(self) -> Value {
        match self {
            Self::Move(at) => json!({ "move": pair(at) }),
            Self::Leave => json!("leave"),
            Self::Motion(by) => json!({ "motion": pair(by) }),
            Self::Button(button, down) => {
                let name = BUTTONS
                    .iter()
                    .find_map(|(known, name)| (*known == button).then_some(*name));
                json!({ if down { "down" } else { "up" }: name })
            }
            Self::Wheel { lines, by } => {
                json!({ if lines { "lines" } else { "pixels" }: pair(by) })
            }
            Self::Key { key, down, repeat } => {
                let edge = match (down, repeat) {
                    (true, false) => "key_down",
                    (true, true) => "key_repeat",
                    (false, _) => "key_up",
                };
                json!({ edge: format!("{key:?}") })
            }
            Self::Focus(on) => json!({ "focus": on }),
            Self::KeyboardLost => json!("keyboard_lost"),
        }
    }
}

impl Outcome {
    fn json(&self) -> Value {
        match self {
            Self::Opened(window) => json!({ "opened": window }),
            Self::Closed(window) => json!({ "closed": window }),
            Self::Clicked(on) => json!({ "clicked": on.json() }),
            Self::Admission(nth) => json!({ "admission": nth }),
            Self::Target(nth) => json!({ "target": nth }),
            Self::Asks(question) => json!({ "asks": question }),
            Self::Dialog(nth) => json!({ "dialog": nth }),
        }
    }
}

impl Setup {
    /// The first line.
    pub(super) fn line(&self) -> String {
        let row = json!({
            "schema": SCHEMA,
            "build": self.build,
            "client": self.client,
            "size": [self.size.x, self.size.y],
            "scale": number(self.scale),
            "ui_scale": number(self.ui_scale),
            "windows": self.windows,
        });
        format!("{row}\n")
    }
}

/// Writes frames as lines, holding quiet ones back to share a line.
#[derive(Default)]
pub(super) struct Writer {
    quiet: Vec<u64>,
}

impl Writer {
    /// The lines this frame completes.
    pub(super) fn frame(&mut self, frame: &Frame) -> String {
        if frame.quiet() {
            self.quiet.push(frame.us);
            return if self.quiet.len() == QUIET {
                self.finish()
            } else {
                String::new()
            };
        }
        let mut row = json!({ "us": frame.us });
        if !frame.input.is_empty() {
            row["input"] = frame.input.iter().map(|input| input.json()).collect();
        }
        if frame.script {
            row["script"] = json!(true);
        }
        if !frame.news.is_empty() {
            row["news"] = json!(frame.news);
        }
        if let Some((on, at)) = &frame.on {
            row["on"] = on.json();
            row["at"] = pair(*at);
        }
        if !frame.did.is_empty() {
            row["did"] = frame.did.iter().map(Outcome::json).collect();
        }
        let mut lines = self.finish();
        lines.push_str(&row.to_string());
        lines.push('\n');
        lines
    }

    /// The quiet frames held back.
    pub(super) fn finish(&mut self) -> String {
        if self.quiet.is_empty() {
            return String::new();
        }
        let quiet = std::mem::take(&mut self.quiet);
        format!("{}\n", json!({ "quiet_us": quiet }))
    }
}

/// A whole recording's text.
#[cfg(test)]
pub(super) fn lines(setup: &Setup, frames: &[Frame]) -> String {
    let mut writer = Writer::default();
    let mut lines = setup.line();
    for frame in frames {
        lines.push_str(&writer.frame(frame));
    }
    lines.push_str(&writer.finish());
    lines
}

#[cfg(test)]
pub(super) mod read;
#[cfg(test)]
mod tests;
