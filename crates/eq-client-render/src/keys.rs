//! The client's key bindings: one table of what each key does, read by every
//! system that takes keys, with the hints written from it. As in the official
//! client's key map, an action may have a primary and an alternate key.
//!
//! One modifier rule holds for every action: a chord matches only with
//! exactly its modifiers held, so Alt+1 casts the first gem while 1 uses the
//! first action slot, and Ctrl+1 binds that slot. Movement is the exception:
//! a movement key moves whatever is held with it.
use super::windows::WindowId;
use bevy::{
    ecs::message::MessageId, input::keyboard::KeyboardInput, prelude::*, window::PrimaryWindow,
};
use eq_client_core::qol::Fix;
use std::collections::{BTreeMap, HashSet};

pub(crate) mod bindings;
pub(crate) mod carry;
mod commands;
mod installed;
pub(crate) mod modifiers;
pub(crate) mod movement;
pub(crate) use commands::{ChatKey, KeyLine};
pub(crate) mod presses;
pub(crate) mod search;

/// Something a key press asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Act {
    /// Opens or closes a window.
    Toggle(WindowId),
    /// Switches between borderless fullscreen and the previous windowed bounds.
    Fullscreen,
    TargetSelf,
    TargetParty(u8),
    NearestPlayer,
    NearestNpc,
    CyclePlayers,
    CycleNpcs,
    LastTarget,
    ClearTarget,
    CloseTopWindow,
    TargetNext,
    TargetPrevious,
    /// Titanium's Tab: swaps between the player and the target it last
    /// took the player off.
    ToggleTarget,
    Consider,
    Hail,
    Attack,
    Loot,
    Trade,
    /// Uses the door or picks up the item in reach.
    Use,
    Sit,
    SitStand,
    Duck,
    Stand,
    /// Casts the spell in this gem, from 0.
    Gem(u8),
    /// Uses this action slot, from 0.
    Slot(u8),
    /// Binds the hovered gem or item to this action slot.
    BindSlot(u8),
    /// Empties this action slot.
    ClearSlot(u8),
    /// Selects this hotbar page, from 0.
    HotbarPage(u8),
    /// Character-relative moves.
    Forward,
    Back,
    StrafeLeft,
    StrafeRight,
    /// Camera-relative moves.
    CameraForward,
    CameraBack,
    CameraLeft,
    CameraRight,
    /// Detaches the view, or returns it to the player.
    FreeCamera,
    CameraUp,
    CameraDown,
    /// Tilts the first-person view up or down while held, and levels it.
    LookUp,
    LookDown,
    CenterView,
    ZoomIn,
    ZoomOut,
    CycleView,
    FirstPersonView,
    ChaseView,
    TurnLeft,
    TurnRight,
    Jump,
    /// Switches between walking and running.
    Walk,
    /// Runs forward until a forward or back key, this key again or a
    /// posture change stops it.
    Autorun,
    /// Flips the player's saved choice for a configurable quality-of-life setting.
    ToggleQol(Fix),
    /// Runs a slash command, as the Titanium key commands that share one's
    /// handler do ([`crate::key_lines`]).
    Line(KeyLine),
    /// Opens the chat line with words in it ([`crate::key_commands`]).
    Chat(ChatKey),
    /// Shows the Actions window on this tab, from 0: Main, Abilities,
    /// Combat, Socials.
    ActionsPage(u8),
    /// Uses the ability in this Combat Abilities slot, from 0.
    CombatSlot(u8),
    /// Takes a screenshot ([`crate::screenshot_key`]).
    Screenshot,
}

/// The groups the Options window's key list filters by, as the official
/// client's filter names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyGroup {
    Movement,
    Commands,
    SpellCasting,
    Target,
    Camera,
    Chat,
    Ui,
    /// One of the hotbars, from 1.
    Hotbar(u8),
}

impl Act {
    /// The installed command name where its string ID is known.
    pub(crate) fn command_label(
        self,
        messages: Option<&eq_client_state::messages::Messages>,
    ) -> String {
        let official = match self {
            Self::Toggle(WindowId::Compass) => Some(3144),
            Self::Toggle(WindowId::Bandolier) => Some(9353),
            _ => None,
        };
        let own = self.command();
        match official.zip(messages) {
            Some((id, messages)) => messages.text(id, &own),
            None => own,
        }
    }

    /// What the Options window's key list calls it.
    pub(crate) fn command(self) -> String {
        let fixed = match self {
            Self::Toggle(WindowId::Inventory) => "Inventory Window",
            Self::Toggle(WindowId::Spellbook) => "Spellbook",
            Self::Toggle(WindowId::Options) => "Options Window",
            Self::Toggle(WindowId::Actions) => "Hotbar Window",
            Self::Toggle(WindowId::Spells) => "Spell Gems Window",
            Self::Toggle(WindowId::Effects) => "Buffs Window",
            Self::Toggle(WindowId::ShortEffects) => "Short Duration Buffs Window",
            Self::Toggle(WindowId::PetInfo) => "Pet Information Window",
            Self::Toggle(WindowId::Compass) => "Toggle Compass",
            Self::Toggle(WindowId::Selector) => "Window Selector",
            Self::Toggle(WindowId::CombatAbilities) => "Combat Abilities Window",
            Self::Toggle(WindowId::ActionsWindow) => "Actions Window",
            Self::Toggle(window) => return format!("{window:?} Window"),
            Self::ToggleQol(fix) => return format!("QoL: {}", fix.label()),
            Self::Line(line) => line.label(),
            Self::Chat(key) => key.label(),
            Self::ActionsPage(page) => {
                let tab = ["Main", "Abilities", "Combat", "Socials"]
                    .get(usize::from(page))
                    .copied()
                    .unwrap_or("Page");
                return format!("Actions Window: {tab}");
            }
            Self::CombatSlot(slot) => return format!("Combat Ability {}", slot + 1),
            Self::Fullscreen => "Toggle Fullscreen",
            Self::Screenshot => "Screenshot",
            Self::TargetSelf => "Target Self",
            Self::TargetParty(place) => return format!("Target Group Member {}", place + 1),
            Self::NearestPlayer => "Target Nearest Player",
            Self::NearestNpc => "Target Nearest NPC",
            Self::CyclePlayers => "Cycle Player Targets",
            Self::CycleNpcs => "Cycle NPC Targets",
            Self::LastTarget => "Toggle Last Two Targets",
            Self::ClearTarget => "Clear Target",
            Self::CloseTopWindow => "Close Top Window",
            Self::TargetNext => "Target Next",
            Self::TargetPrevious => "Target Previous",
            Self::ToggleTarget => "Toggle Target",
            Self::Consider => "Consider",
            Self::Hail => "Hail",
            Self::Attack => "Auto Attack",
            Self::Loot => "Loot",
            Self::Trade => "Trade",
            Self::Use => "Use Door or Item",
            Self::Sit => "Sit",
            Self::SitStand => "Sit or Stand",
            Self::Duck => "Duck",
            Self::Stand => "Stand",
            Self::Gem(gem) => return format!("Cast Spell {}", gem + 1),
            Self::Slot(slot) => return format!("Hotbar Button {}", slot + 1),
            Self::BindSlot(slot) => return format!("Bind Hotbar Button {}", slot + 1),
            Self::ClearSlot(slot) => return format!("Clear Hotbar Button {}", slot + 1),
            Self::HotbarPage(page) => return format!("Hotbar Page {}", page + 1),
            Self::Forward => "Forward",
            Self::Back => "Back",
            Self::StrafeLeft => "Strafe Left",
            Self::StrafeRight => "Strafe Right",
            Self::CameraForward => "Forward, Facing the Camera",
            Self::CameraBack => "Back, Facing the Camera",
            Self::CameraLeft => "Left, Facing the Camera",
            Self::CameraRight => "Right, Facing the Camera",
            Self::FreeCamera => "Toggle Free Camera",
            Self::CameraUp => "Free Camera Up",
            Self::CameraDown => "Free Camera Down",
            Self::LookUp => "Look Up",
            Self::LookDown => "Look Down",
            Self::CenterView => "Center View",
            Self::ZoomIn => "Zoom In",
            Self::ZoomOut => "Zoom Out",
            Self::CycleView => "Cycle Attached Camera",
            Self::FirstPersonView => "First Person Camera",
            Self::ChaseView => "Chase Camera",
            Self::TurnLeft => "Turn Left",
            Self::TurnRight => "Turn Right",
            Self::Jump => "Jump",
            Self::Walk => "Walk or Run",
            Self::Autorun => "Autorun",
        };
        fixed.to_owned()
    }

    /// The key list's group for it.
    pub(crate) const fn group(self) -> KeyGroup {
        match self {
            Self::Toggle(_)
            | Self::ToggleQol(_)
            | Self::Fullscreen
            | Self::CloseTopWindow
            | Self::Screenshot
            | Self::ActionsPage(_) => KeyGroup::Ui,
            Self::TargetSelf
            | Self::TargetParty(_)
            | Self::NearestPlayer
            | Self::NearestNpc
            | Self::CyclePlayers
            | Self::CycleNpcs
            | Self::LastTarget
            | Self::TargetNext
            | Self::TargetPrevious
            | Self::ToggleTarget
            | Self::ClearTarget => KeyGroup::Target,
            Self::Consider
            | Self::Hail
            | Self::Attack
            | Self::Loot
            | Self::Trade
            | Self::Use
            | Self::Line(_)
            | Self::CombatSlot(_) => KeyGroup::Commands,
            Self::Chat(_) => KeyGroup::Chat,
            Self::Gem(_) => KeyGroup::SpellCasting,
            Self::Slot(_) | Self::BindSlot(_) | Self::ClearSlot(_) | Self::HotbarPage(_) => {
                KeyGroup::Hotbar(1)
            }
            Self::FreeCamera
            | Self::CameraUp
            | Self::CameraDown
            | Self::LookUp
            | Self::LookDown
            | Self::CenterView
            | Self::ZoomIn
            | Self::ZoomOut
            | Self::CycleView
            | Self::FirstPersonView
            | Self::ChaseView => KeyGroup::Camera,
            Self::Sit
            | Self::SitStand
            | Self::Duck
            | Self::Stand
            | Self::Forward
            | Self::Back
            | Self::StrafeLeft
            | Self::StrafeRight
            | Self::CameraForward
            | Self::CameraBack
            | Self::CameraLeft
            | Self::CameraRight
            | Self::TurnLeft
            | Self::TurnRight
            | Self::Jump
            | Self::Walk
            | Self::Autorun => KeyGroup::Movement,
        }
    }
}

/// A key with exactly these modifiers held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Chord {
    pub key: KeyCode,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Chord {
    pub(crate) const fn key(key: KeyCode) -> Self {
        Self {
            key,
            ctrl: false,
            shift: false,
            alt: false,
        }
    }

    pub(crate) const fn alt(key: KeyCode) -> Self {
        Self {
            alt: true,
            ..Self::key(key)
        }
    }

    #[cfg(test)]
    pub(crate) const fn ctrl(key: KeyCode) -> Self {
        Self {
            ctrl: true,
            ..Self::key(key)
        }
    }

    #[cfg(test)]
    pub(crate) const fn shift(key: KeyCode) -> Self {
        Self {
            shift: true,
            ..Self::key(key)
        }
    }

    #[cfg(test)]
    pub(crate) const fn ctrl_shift(key: KeyCode) -> Self {
        Self {
            ctrl: true,
            shift: true,
            ..Self::key(key)
        }
    }

    /// The chord as a hint writes it, such as "Alt+1" or "K".
    pub(crate) fn label(self) -> String {
        let mut label = String::new();
        for (held, name) in [
            (self.ctrl, "Ctrl+"),
            (self.shift, "Shift+"),
            (self.alt, "Alt+"),
        ] {
            if held {
                label.push_str(name);
            }
        }
        label.push_str(&key_name(self.key));
        label
    }

    /// Whether exactly this chord's modifiers are held.
    fn modifiers_held(self, keys: &ButtonInput<KeyCode>) -> bool {
        let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
        let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        let alt = keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);
        (ctrl, shift, alt) == (self.ctrl, self.shift, self.alt)
    }
}

/// A key as hints show it: `KeyB` as "B", `Digit1` as "1", `ArrowUp` as "Up".
pub(crate) fn key_name(key: KeyCode) -> String {
    let name = format!("{key:?}");
    ["Key", "Digit", "Arrow"]
        .into_iter()
        .find_map(|prefix| name.strip_prefix(prefix))
        .unwrap_or(&name)
        .to_owned()
}

/// Every action's keys: a primary and, for some, an alternate.
#[derive(Resource, Clone, Debug)]
pub(crate) struct KeyMap(BTreeMap<Act, [Option<Chord>; 2]>);

impl Default for KeyMap {
    fn default() -> Self {
        // Offline/hand-built apps without an installed generation use the
        // Titanium table as an explicit fallback, through the same builder.
        Self::for_client(eq_client_assets::ui::InstalledClient::Titanium)
    }
}

/// Actions listed in Options but without a verified equivalent default.
/// Native strafe commands are unbound in Titanium; direct loot/trade and
/// separate sit/stand are extensions. Camera-relative native commands use
/// modifiers that this client's held movement currently ignores, so their
/// equivalence is not established and no substitute W/A/S/D keys are added.
const UNBOUND: [Act; 22] = [
    Act::CyclePlayers,
    Act::CycleNpcs,
    Act::LastTarget,
    // Escape already owns the ordered UI/target action by default. Separate
    // bindings let the player go directly to either operation (199/200).
    Act::ClearTarget,
    Act::CloseTopWindow,
    Act::FirstPersonView,
    Act::ChaseView,
    Act::Toggle(WindowId::Skills),
    Act::TargetPrevious,
    Act::Loot,
    Act::Trade,
    Act::Sit,
    Act::Stand,
    Act::FreeCamera,
    Act::CameraUp,
    Act::CameraDown,
    Act::StrafeLeft,
    Act::StrafeRight,
    Act::CameraForward,
    Act::CameraBack,
    Act::CameraLeft,
    Act::CameraRight,
];

/// This client's own movement keys on Titanium (Adam 12-08): W and S walk
/// forward and back and A and D turn, with the arrows as the second keys,
/// so the keypad's keys are left for the player to bind. The program's duck
/// key D moves to Z, whose command (233) the program doesn't handle.
fn wasd(read: &mut BTreeMap<Act, [Option<Chord>; 2]>) {
    for (act, first, second) in [
        (Act::Forward, KeyCode::KeyW, Some(KeyCode::ArrowUp)),
        (Act::Back, KeyCode::KeyS, Some(KeyCode::ArrowDown)),
        (Act::TurnLeft, KeyCode::KeyA, Some(KeyCode::ArrowLeft)),
        (Act::TurnRight, KeyCode::KeyD, Some(KeyCode::ArrowRight)),
        (Act::Duck, KeyCode::KeyZ, None),
    ] {
        read.insert(act, [Some(Chord::key(first)), second.map(Chord::key)]);
    }
}

/// The act a program key command asks for, where this client has it.
const fn act_for(command: eq_client_assets::keys::Command) -> Option<Act> {
    use KeyLine;
    use eq_client_assets::keys::Command;
    Some(match command {
        Command::Autorun => Act::Autorun,
        Command::Fullscreen => Act::Fullscreen,
        Command::PetInfo => Act::Toggle(WindowId::PetInfo),
        Command::Selector => Act::Toggle(WindowId::Selector),
        Command::ShortEffects => Act::Toggle(WindowId::ShortEffects),
        Command::Friends => Act::Toggle(WindowId::Friends),
        Command::Guild => Act::Toggle(WindowId::Guild),
        Command::CombatAbilities => Act::Toggle(WindowId::CombatAbilities),
        Command::Hotbar => Act::Toggle(WindowId::Actions),
        Command::Effects => Act::Toggle(WindowId::Effects),
        Command::GemsWindow => Act::Toggle(WindowId::Spells),
        Command::TargetWindow => Act::Toggle(WindowId::Target),
        Command::Group => Act::Toggle(WindowId::Group),
        Command::Player => Act::Toggle(WindowId::Player),
        Command::Jump => Act::Jump,
        Command::Forward => Act::Forward,
        Command::Back => Act::Back,
        Command::TurnRight => Act::TurnRight,
        Command::TurnLeft => Act::TurnLeft,
        Command::WalkRun => Act::Walk,
        Command::LookUp => Act::LookUp,
        Command::LookDown => Act::LookDown,
        Command::CenterView => Act::CenterView,
        Command::ZoomIn => Act::ZoomIn,
        Command::ZoomOut => Act::ZoomOut,
        Command::CycleView => Act::CycleView,
        Command::AutoAttack => Act::Attack,
        Command::Consider => Act::Consider,
        Command::Duck => Act::Duck,
        Command::Hail => Act::Hail,
        Command::Inventory => Act::Toggle(WindowId::Inventory),
        Command::Spellbook => Act::Toggle(WindowId::Spellbook),
        Command::Options => Act::Toggle(WindowId::Options),
        Command::Raid => Act::Toggle(WindowId::Raid),
        Command::BazaarSearch => Act::Toggle(WindowId::BazaarSearch),
        Command::Compass => Act::Toggle(WindowId::Compass),
        Command::Story => Act::Toggle(WindowId::Story),
        Command::QuestJournal => Act::Toggle(WindowId::TaskJournal),
        Command::MusicPlayer => Act::Toggle(WindowId::MusicPlayer),
        Command::Map => Act::Toggle(WindowId::Map),
        Command::SitStand => Act::SitStand,
        Command::Use => Act::Use,
        Command::TargetSelf => Act::TargetSelf,
        Command::TargetParty(place) => Act::TargetParty(place),
        Command::NearestPlayer => Act::NearestPlayer,
        Command::NearestNpc => Act::NearestNpc,
        Command::TargetNext => Act::TargetNext,
        Command::ToggleTarget => Act::ToggleTarget,
        // This client keeps eight gems.
        Command::Gem(gem) if gem < 8 => Act::Gem(gem),
        Command::HotButton(slot) => Act::Slot(slot),
        Command::HotbarPage(page) if page < 10 => Act::HotbarPage(page),
        Command::ActionsWindow => Act::Toggle(WindowId::ActionsWindow),
        Command::AlternateAdvancement => Act::Toggle(WindowId::AlternateAdvancement),
        Command::Bandolier => Act::Toggle(WindowId::Bandolier),
        Command::Who => Act::Line(KeyLine::Who),
        Command::InviteFollow => Act::Line(KeyLine::InviteFollow),
        Command::Disband => Act::Line(KeyLine::Disband),
        Command::Camp => Act::Line(KeyLine::Camp),
        Command::ReplyTarget => Act::Line(KeyLine::ReplyTarget),
        Command::StopCast => Act::Line(KeyLine::StopCast),
        Command::Tell => Act::Chat(ChatKey::Tell),
        Command::Reply => Act::Chat(ChatKey::Reply),
        Command::SayLine => Act::Chat(ChatKey::Say),
        Command::EmoteLine => Act::Chat(ChatKey::Emote),
        Command::ChannelLine => Act::Chat(ChatKey::Channel),
        Command::Screenshot => Act::Screenshot,
        Command::ActionsPage(page) if page < 4 => Act::ActionsPage(page),
        Command::CombatSlot(slot) if slot < 8 => Act::CombatSlot(slot),
        Command::Gem(_)
        | Command::HotbarPage(_)
        | Command::ActionsPage(_)
        | Command::CombatSlot(_)
        | Command::Reserved(_) => return None,
    })
}

/// The key a `DirectInput` scan code names, where it names one.
const fn scan_key(scan: u8) -> Option<KeyCode> {
    Some(match scan {
        0x01 => KeyCode::Escape,
        0x02 => KeyCode::Digit1,
        0x03 => KeyCode::Digit2,
        0x04 => KeyCode::Digit3,
        0x05 => KeyCode::Digit4,
        0x06 => KeyCode::Digit5,
        0x07 => KeyCode::Digit6,
        0x08 => KeyCode::Digit7,
        0x09 => KeyCode::Digit8,
        0x0a => KeyCode::Digit9,
        0x0b => KeyCode::Digit0,
        0x0c => KeyCode::Minus,
        0x0d => KeyCode::Equal,
        0x0e => KeyCode::Backspace,
        0x0f => KeyCode::Tab,
        0x10 => KeyCode::KeyQ,
        0x11 => KeyCode::KeyW,
        0x12 => KeyCode::KeyE,
        0x13 => KeyCode::KeyR,
        0x14 => KeyCode::KeyT,
        0x15 => KeyCode::KeyY,
        0x16 => KeyCode::KeyU,
        0x17 => KeyCode::KeyI,
        0x18 => KeyCode::KeyO,
        0x19 => KeyCode::KeyP,
        0x1a => KeyCode::BracketLeft,
        0x1b => KeyCode::BracketRight,
        0x1c => KeyCode::Enter,
        0x1e => KeyCode::KeyA,
        0x1f => KeyCode::KeyS,
        0x20 => KeyCode::KeyD,
        0x21 => KeyCode::KeyF,
        0x22 => KeyCode::KeyG,
        0x23 => KeyCode::KeyH,
        0x24 => KeyCode::KeyJ,
        0x25 => KeyCode::KeyK,
        0x26 => KeyCode::KeyL,
        0x27 => KeyCode::Semicolon,
        0x28 => KeyCode::Quote,
        0x29 => KeyCode::Backquote,
        0x2b => KeyCode::Backslash,
        0x2c => KeyCode::KeyZ,
        0x2d => KeyCode::KeyX,
        0x2e => KeyCode::KeyC,
        0x2f => KeyCode::KeyV,
        0x30 => KeyCode::KeyB,
        0x31 => KeyCode::KeyN,
        0x32 => KeyCode::KeyM,
        0x33 => KeyCode::Comma,
        0x34 => KeyCode::Period,
        0x35 => KeyCode::Slash,
        0x37 => KeyCode::NumpadMultiply,
        0x39 => KeyCode::Space,
        0x3b => KeyCode::F1,
        0x3c => KeyCode::F2,
        0x3d => KeyCode::F3,
        0x3e => KeyCode::F4,
        0x3f => KeyCode::F5,
        0x40 => KeyCode::F6,
        0x41 => KeyCode::F7,
        0x42 => KeyCode::F8,
        0x43 => KeyCode::F9,
        0x44 => KeyCode::F10,
        0x45 => KeyCode::NumLock,
        0x47 => KeyCode::Numpad7,
        0x48 => KeyCode::Numpad8,
        0x49 => KeyCode::Numpad9,
        0x4a => KeyCode::NumpadSubtract,
        0x4b => KeyCode::Numpad4,
        0x4c => KeyCode::Numpad5,
        0x4d => KeyCode::Numpad6,
        0x4e => KeyCode::NumpadAdd,
        0x4f => KeyCode::Numpad1,
        0x50 => KeyCode::Numpad2,
        0x51 => KeyCode::Numpad3,
        0x52 => KeyCode::Numpad0,
        0x53 => KeyCode::NumpadDecimal,
        0x57 => KeyCode::F11,
        0x58 => KeyCode::F12,
        0x9c => KeyCode::NumpadEnter,
        0xb5 => KeyCode::NumpadDivide,
        0xc7 => KeyCode::Home,
        0xc8 => KeyCode::ArrowUp,
        0xc9 => KeyCode::PageUp,
        0xcb => KeyCode::ArrowLeft,
        0xcd => KeyCode::ArrowRight,
        0xcf => KeyCode::End,
        0xd0 => KeyCode::ArrowDown,
        0xd1 => KeyCode::PageDown,
        0xd2 => KeyCode::Insert,
        0xd3 => KeyCode::Delete,
        _ => return None,
    })
}

fn table_chord(key: eq_client_assets::keys::ScanKey) -> Option<Chord> {
    Some(Chord {
        key: scan_key(key.scan)?,
        ctrl: key.ctrl,
        shift: key.shift,
        alt: key.alt,
    })
}

impl KeyMap {
    /// The selected installation's keyboard seed, before this client's edits.
    pub(super) fn for_settings(settings: &super::ViewerConfig) -> Self {
        let mut map = Self::for_client(settings.installed_client);
        let imports =
            crate::generations::installed(settings.installed_client).imports_movement_keys;
        if imports && let Some(directory) = settings.eq_directory.as_deref() {
            map.import_titanium_movement(directory);
        }
        map
    }

    /// The installed generation's verified table, with only deliberate UI
    /// extensions. An unread table uses Titanium as a fallback, never a
    /// claimed native default for that generation. Saved keys load later.
    pub(crate) fn for_client(client: eq_client_assets::ui::InstalledClient) -> Self {
        let table = client
            .default_keys()
            .unwrap_or(eq_client_assets::keys::TITANIUM);
        let mut read = BTreeMap::<Act, [Option<Chord>; 2]>::new();
        for act in UNBOUND {
            read.insert(act, [None; 2]);
        }
        for fix in Fix::settings() {
            read.insert(Act::ToggleQol(fix), [None; 2]);
        }
        for index in 0..10 {
            read.insert(Act::BindSlot(index), [None; 2]);
            read.insert(Act::ClearSlot(index), [None; 2]);
        }
        for entry in table {
            let (Some(act), Some(chord)) = (act_for(entry.command), table_chord(entry.key)) else {
                continue;
            };
            read.entry(act).or_default()[usize::from(entry.alternate)] = Some(chord);
        }
        // Titanium's Tab is Toggle Target (128), so Target Next has no
        // default key there (Adam 12-08); it stays listed to be bound.
        read.entry(Act::TargetNext).or_default();
        if crate::generations::installed(client).seeds_wasd {
            wasd(&mut read);
        }
        // EqMac has no native map action. Use Titanium's verified map keys
        // only if the entire native table, including unsupported commands,
        // leaves them free. Never borrow an unrelated native command's keys.
        if let std::collections::btree_map::Entry::Vacant(entry) =
            read.entry(Act::Toggle(WindowId::Map))
        {
            let reserved: Vec<_> = table
                .iter()
                .filter_map(|entry| table_chord(entry.key))
                .collect();
            let mut fallback = eq_client_assets::keys::TITANIUM
                .iter()
                .filter(|entry| entry.command == eq_client_assets::keys::Command::Map)
                .filter_map(|entry| table_chord(entry.key))
                .filter(|chord| !reserved.contains(chord));
            entry.insert([fallback.next(), fallback.next()]);
        }
        let fullscreen = read.entry(Act::Fullscreen).or_default();
        *fullscreen = [Some(Chord::alt(KeyCode::Enter)), fullscreen[0]];
        Self(read)
    }
    /// Every action with its keys, in the key map's order.
    pub(crate) fn assignments(&self) -> impl Iterator<Item = (Act, &[Option<Chord>; 2])> {
        self.0.iter().map(|(act, slots)| (*act, slots))
    }

    /// The chords bound to an action.
    fn bound(&self, act: Act) -> impl Iterator<Item = Chord> + '_ {
        self.0.get(&act).into_iter().flatten().flatten().copied()
    }

    #[cfg(test)]
    fn chords(&self, act: Act) -> Vec<Chord> {
        self.bound(act).collect()
    }

    /// The keys bound to an action, whatever their modifiers.
    pub(crate) fn keys(&self, act: Act) -> impl Iterator<Item = KeyCode> + '_ {
        self.bound(act).map(|chord| chord.key)
    }

    /// The action's first bound chord as a hint writes it, or nothing if unbound.
    pub(crate) fn label(&self, act: Act) -> String {
        self.bound(act)
            .next()
            .map_or_else(String::new, Chord::label)
    }

    /// The action named with its key, as "open the spellbook [B]", or just
    /// the name if it is unbound.
    pub(crate) fn named(&self, act: Act, what: &str) -> String {
        let label = self.label(act);
        if label.is_empty() {
            what.to_owned()
        } else {
            format!("{what} [{label}]")
        }
    }

    /// Key help for these actions, one way for every window: "C: consider |
    /// Q: attack". Unbound actions are left out.
    pub(crate) fn help(&self, acts: &[(Act, &str)]) -> String {
        acts.iter()
            .filter_map(|(act, what)| {
                let label = self.label(*act);
                (!label.is_empty()).then(|| format!("{label}: {what}"))
            })
            .collect::<Vec<_>>()
            .join(" | ")
    }

    /// Whether a fresh press of one of the action's chords, with exactly its
    /// modifiers, is in these keys.
    pub(crate) fn just_pressed(
        &self,
        keys: &ButtonInput<KeyCode>,
        act: Act,
        presses: &presses::Presses,
    ) -> bool {
        self.bound(act).any(|chord| presses.matches(chord, keys))
    }

    /// The action this chord is bound to, if any.
    pub(crate) fn owner(&self, chord: Chord) -> Option<Act> {
        self.0
            .iter()
            .find(|(_, chords)| chords.contains(&Some(chord)))
            .map(|(act, _)| *act)
    }

    /// Whether one of the action's keys is held, whatever is held with it.
    pub(crate) fn held(&self, keys: &ButtonInput<KeyCode>, act: Act) -> bool {
        self.keys(act).any(|key| keys.pressed(key))
    }

    /// -1, 0 or 1 as the negative or positive action is held, or both or neither.
    /// Whether one of the action's chords is held with exactly its
    /// modifiers, for keys that, unlike movement, belong to their chord.
    pub(crate) fn held_exactly(&self, keys: &ButtonInput<KeyCode>, act: Act) -> bool {
        self.bound(act)
            .any(|chord| keys.pressed(chord.key) && chord.modifiers_held(keys))
    }

    pub(crate) fn axis(&self, keys: &ButtonInput<KeyCode>, negative: Act, positive: Act) -> f32 {
        f32::from(self.held(keys, positive)) - f32::from(self.held(keys, negative))
    }

    /// What movement reads as held: these keys through this table, or the
    /// acts a script holds itself, whatever keys the table gives them.
    pub(crate) const fn holding<'a>(
        &'a self,
        keys: &'a ButtonInput<KeyCode>,
        scripted: &'a [Act],
    ) -> Holding<'a> {
        Holding {
            keys,
            map: self,
            scripted,
        }
    }
}

/// The movement commands held this frame: an act is held when one of its
/// keys is, whatever is held with it, or when a script holds the act itself.
/// A script's moving steps act here, on the commands, never on a key, so
/// they move the same under every key table.
#[derive(Clone, Copy)]
pub(crate) struct Holding<'a> {
    keys: &'a ButtonInput<KeyCode>,
    map: &'a KeyMap,
    scripted: &'a [Act],
}

impl Holding<'_> {
    /// Whether the act is held, by a key or by a script.
    pub(crate) fn held(&self, act: Act) -> bool {
        self.map.held(self.keys, act) || self.scripted.contains(&act)
    }
}

/// A box, other than the chat line, that can hold the keyboard.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Holder {
    /// The quantity window's number.
    Quantity,
    /// A login screen: the login window or the login server's list, whose
    /// boxes and keys are their own.
    Login,
    /// The map's local entity search.
    MapSearch,
    /// The Options color editor.
    ColorHex,
    /// The bug report or feedback window's box.
    Report,
    /// A social editor name or command.
    Social,
    /// The map label dialog's text box, or its picker's.
    MapLabel,
    /// One of the Alarm window's time boxes.
    Alarm,
    /// The Notes window's box.
    Notes,
    /// The file window's Entry box.
    FileName,
    /// The Friends window.
    Contacts,
    /// The text entry window's box.
    TextEntry,
    /// A read-only Bazaar search field.
    Bazaar,
    /// The spellbook's local search.
    SpellSearch,
    /// The saved spell set name.
    SpellSetName,
    /// A guild member note.
    GuildNote,
    /// A key assignment being edited, including its finishing frame.
    Rebinding,
    /// A script document or path field.
    Script,
    /// The message on the player's own inspection.
    Inspect,
    /// A native Raid text field.
    Raid,
    /// The character creation form.
    CharacterCreate,
}

/// Where a box's systems stand around the chat line in
/// [`Stage::Typing`](crate::Stage::Typing). [`order_keyboard`] gives every
/// box its turn, so two boxes never answer the same key in either order.
#[derive(bevy::ecs::schedule::SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Keyboard {
    /// The chat line reads.
    Line,
    /// The box takes the keyboard or gives it back, before the chat line
    /// reads.
    Claims(Holder),
    /// The box reads the keys it holds, after the chat line left them.
    Reads(Holder),
}

impl Keyboard {
    /// The boxes in the order they claim the keyboard.
    const CLAIMS: [Holder; 18] = [
        Holder::Raid,
        Holder::Alarm,
        Holder::Bazaar,
        Holder::Notes,
        Holder::FileName,
        Holder::TextEntry,
        Holder::Social,
        Holder::Inspect,
        Holder::Script,
        Holder::Rebinding,
        Holder::Login,
        Holder::CharacterCreate,
        Holder::MapSearch,
        Holder::ColorHex,
        // The saved set's name has no turn of its own: one system claims
        // for both of the spellbook's boxes.
        Holder::SpellSearch,
        Holder::GuildNote,
        Holder::MapLabel,
        Holder::Contacts,
    ];
    /// The boxes in the order they read their keys. Those of `CLAIMS` that
    /// are not here read them as they claim. The quantity window and the
    /// reports claim here, once the chat line has read its keys.
    const READS: [Holder; 13] = [
        Holder::MapLabel,
        Holder::Alarm,
        Holder::Notes,
        Holder::FileName,
        Holder::TextEntry,
        Holder::Social,
        Holder::Script,
        Holder::SpellSearch,
        Holder::GuildNote,
        Holder::Quantity,
        Holder::ColorHex,
        Holder::MapSearch,
        Holder::Report,
    ];
}

/// Gives every box its turn at the keyboard, around the chat line.
pub(crate) fn order_keyboard(app: &mut App) {
    fn chain(app: &mut App, sets: impl Iterator<Item = Keyboard>) {
        let mut before = None;
        for set in sets {
            app.configure_sets(Update, set.in_set(crate::Stage::Typing));
            if let Some(before) = before.replace(set) {
                app.configure_sets(Update, set.after(before));
            }
        }
    }
    chain(app, Keyboard::CLAIMS.into_iter().map(Keyboard::Claims));
    chain(app, Keyboard::READS.into_iter().map(Keyboard::Reads));
    app.configure_sets(Update, Keyboard::Line.in_set(crate::Stage::Typing));
    for holder in Keyboard::CLAIMS {
        app.configure_sets(Update, Keyboard::Claims(holder).before(Keyboard::Line));
    }
    for holder in Keyboard::READS {
        app.configure_sets(Update, Keyboard::Reads(holder).after(Keyboard::Line));
    }
}

/// A set of [`Holder`]s.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(crate) struct Holders(u32);

impl Holders {
    /// Every field.
    #[cfg(test)]
    pub(crate) const ALL: Self = Self::of(&[
        Holder::Quantity,
        Holder::Login,
        Holder::MapSearch,
        Holder::ColorHex,
        Holder::Report,
        Holder::Social,
        Holder::MapLabel,
        Holder::Alarm,
        Holder::Notes,
        Holder::FileName,
        Holder::Contacts,
        Holder::TextEntry,
        Holder::Bazaar,
        Holder::SpellSearch,
        Holder::SpellSetName,
        Holder::GuildNote,
        Holder::Rebinding,
        Holder::Script,
        Holder::Inspect,
        Holder::Raid,
        Holder::CharacterCreate,
    ]);

    /// The local text fields whose keys the chat line's routing drops
    /// before it reads them. The others keep their keys from chat another
    /// way: the script, inspection and Raid editors and the screens before
    /// the world end the routing early, and the spellbook's fields and the
    /// guild note claim their events (`Typing::spell_search_claimed`). The
    /// file name box and key rebinding are not in it.
    pub(crate) const KEEP_KEYS_FROM_CHAT: Self = Self::of(&[
        Holder::ColorHex,
        Holder::Quantity,
        Holder::MapSearch,
        Holder::Report,
        Holder::Social,
        Holder::MapLabel,
        Holder::Alarm,
        Holder::Notes,
        Holder::Contacts,
        Holder::TextEntry,
        Holder::Bazaar,
    ]);

    /// The fields the chat's status reports to scripts as other text
    /// input. The file name box, the Bazaar search fields and the guild
    /// note are not in it.
    pub(crate) const REPORTED_AS_OTHER_INPUT: Self = Self::of(&[
        Holder::ColorHex,
        Holder::Quantity,
        Holder::Login,
        Holder::MapSearch,
        Holder::Report,
        Holder::Social,
        Holder::MapLabel,
        Holder::Alarm,
        Holder::Notes,
        Holder::Contacts,
        Holder::TextEntry,
        Holder::SpellSearch,
        Holder::SpellSetName,
        Holder::Rebinding,
        Holder::Script,
        Holder::Inspect,
        Holder::Raid,
        Holder::CharacterCreate,
    ]);

    /// The set of these fields.
    pub(crate) const fn of(fields: &[Holder]) -> Self {
        let mut bits = 0;
        let mut index = 0;
        while index < fields.len() {
            bits |= Self::bit(fields[index]);
            index += 1;
        }
        Self(bits)
    }

    const fn bit(field: Holder) -> u32 {
        1 << field as u32
    }

    const fn has(self, field: Holder) -> bool {
        self.0 & Self::bit(field) != 0
    }

    const fn meets(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    const fn is_empty(self) -> bool {
        self.0 == 0
    }

    const fn set(&mut self, field: Holder, held: bool) {
        if held {
            self.0 |= Self::bit(field);
        } else {
            self.0 &= !Self::bit(field);
        }
    }
}

/// Whether a box the player types in has the keyboard: the chat's line,
/// or one of the [`Holder`]s. Only those boxes change it; everything else
/// that takes keys asks it, through [`Keys`].
#[derive(Resource, Default, Debug)]
pub(crate) struct Typing {
    /// The player is typing a chat line.
    pub composing: bool,
    /// Who opened that line.
    opener: LineOpener,
    /// The boxes, other than the chat line, that hold the keyboard.
    fields: Holders,
    /// Those that held it at any time since [`Typing::take_held`].
    held: Holders,
    /// The quantity window's number is selected, as it is when the window
    /// opens: the next digit replaces it.
    pub amount_selected: bool,
    /// Whether a spellbook text field consumed this frame's keyboard events.
    pub spell_search_claimed: bool,
    /// Keys pressed in the editor stay there through their native repeats.
    pub spell_search_held: HashSet<KeyCode>,
    /// Ordered input claimed by the spell search during this frame.
    pub spell_search_events: HashSet<MessageId<KeyboardInput>>,
    /// Presses the chat line took this frame, so the game does not take
    /// them too when the line closes in the same frame.
    pub chat_events: HashSet<MessageId<KeyboardInput>>,
    /// What became of this frame's Escape.
    escape: Escape,
    /// The chat line's last opening, and what the player held then.
    pub(crate) opening: carry::Opening,
}

/// Whether a script opened the chat line that is open.
#[derive(Clone, Copy, Default, Debug)]
struct LineOpener {
    /// Whether the last frame's input was a script's.
    last: bool,
    script: Option<bool>,
}

/// What became of this frame's Escape press.
#[derive(Clone, Copy, Default, Debug)]
struct Escape {
    /// It closed the chat line, dismissed a dropdown or left a box, so
    /// nothing else takes it.
    taken: bool,
    /// A box that runs before the chat's routing took it. The routing
    /// starts each frame by forgetting the last frame's Escape; it keeps
    /// this one, once.
    early: bool,
}

/// Whether the Titanium chat edit passes this press on to the key map
/// rather than take it (handler 0x5b9730, key path 0x4b23c4): an Alt chord,
/// whatever text the window reports with it (Windows reports a Left Alt
/// letter's character too); Ctrl and Alt held together, which is how
/// Windows reports Alt Gr, unless they type a character; a Ctrl chord but for the edit's own keys
/// (Backspace, Delete, Enter, Home, End and the arrows) and Ctrl+V, which
/// this client's line pastes with; and keys that type nothing, the F-keys
/// and Page Up and Down. Anything else that types a character is the
/// line's. The chat line claims only what this leaves it
/// ([`crate::chat`]'s `compose`), and the key map reads only what the line
/// did not claim.
pub(crate) fn passes_while_typing(key: KeyCode, ctrl: bool, alt: bool, types: bool) -> bool {
    let edit_key = matches!(
        key,
        KeyCode::Backspace
            | KeyCode::Delete
            | KeyCode::Enter
            | KeyCode::NumpadEnter
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::ArrowUp
            | KeyCode::ArrowDown
            | KeyCode::ArrowLeft
            | KeyCode::ArrowRight
    );
    if alt && ctrl {
        !types
    } else if alt {
        true
    } else if ctrl {
        !edit_key && key != KeyCode::KeyV
    } else {
        matches!(
            key,
            KeyCode::F1
                | KeyCode::F2
                | KeyCode::F3
                | KeyCode::F4
                | KeyCode::F5
                | KeyCode::F6
                | KeyCode::F7
                | KeyCode::F8
                | KeyCode::F9
                | KeyCode::F10
                | KeyCode::F11
                | KeyCode::F12
                | KeyCode::PageUp
                | KeyCode::PageDown
        )
    }
}

/// Commands the program's key dispatcher (0x4619cd) runs only while the
/// able-to-act byte is set, which `/safelock` clears ([`crate::safe_lock`]).
const fn needs_to_act(act: Act) -> bool {
    matches!(
        act,
        Act::ToggleTarget
            | Act::ActionsPage(_)
            | Act::Line(KeyLine::Who | KeyLine::InviteFollow | KeyLine::Disband | KeyLine::Camp)
            | Act::Screenshot
            | Act::ClearTarget
            | Act::CombatSlot(_)
    )
}

/// Commands the program itself skips while the chat line is open (0x496aef):
/// 128 Toggle Target, 15 Tell, 124 Reply, 148 and 149 the say and emote
/// lines, and 166 Reply Target. The program also skips 140, `CLIP_IN`,
/// which this client's key table leaves reserved. The `;` line (249) opens
/// only while the line is shut too (0x4619cd).
fn held_back_while_typing(act: Act) -> bool {
    matches!(
        act,
        Act::ToggleTarget
            | Act::Line(KeyLine::ReplyTarget)
            | Act::Chat(
                ChatKey::Tell | ChatKey::Reply | ChatKey::Say | ChatKey::Emote | ChatKey::Channel
            )
    )
}

/// Escape in one of Bevy's own text boxes is that box's alone. Bevy takes the
/// keyboard off the box and lets the press go on, so by the time the client
/// routes it no box holds it, and it would close the window behind as well.
pub(crate) fn boxes_keep_escape(
    press: On<bevy::input_focus::FocusedInput<bevy::input::keyboard::KeyboardInput>>,
    boxes: Query<(), With<bevy::ui_widgets::TextInput>>,
    mut typing: ResMut<Typing>,
) {
    if press.input.logical_key == bevy::input::keyboard::Key::Escape
        && press.input.state.is_pressed()
        && boxes.contains(press.original_event_target())
    {
        typing.take_escape_early();
    }
}

impl Typing {
    /// The chat line alone has the keyboard.
    #[cfg(test)]
    pub(crate) fn composing() -> Self {
        Self {
            composing: true,
            ..Self::default()
        }
    }

    /// Notes whose input this frame has, and answers whether the player opened
    /// the chat line that is open. One that opened between two frames is the
    /// script's only where both were.
    pub(crate) fn players_line(&mut self, scripted: bool) -> bool {
        let last = std::mem::replace(&mut self.opener.last, scripted);
        if self.composing {
            !*self.opener.script.get_or_insert(last && scripted)
        } else {
            self.opener.script = None;
            false
        }
    }

    /// Whether the player has a chat line open, so that what a script types
    /// would go into it.
    pub(crate) fn player_composes(&self) -> bool {
        // In the frame after it opened, before the chat has noted who opened
        // it, the last frame's input says so.
        self.composing && !self.opener.script.unwrap_or(self.opener.last)
    }

    /// Makes the open chat line the player's, whoever opened it.
    pub(crate) fn player_takes_line(&mut self) {
        self.opener.script = Some(false);
    }

    /// Whether the chat line, and no other text field or key editor, owns
    /// native keyboard input.
    pub(crate) fn only_chat_line(&self) -> bool {
        self.composing && self.no_other_field()
    }

    /// Whether a text field or key editor currently owns native keyboard input.
    pub(crate) fn gameplay_available(&self) -> bool {
        !self.composing && self.no_other_field()
    }

    /// Whether no text field or key editor other than the chat line owns
    /// native keyboard input.
    const fn no_other_field(&self) -> bool {
        self.fields.is_empty()
    }

    /// Whether this frame's Escape is used, so nothing else takes it.
    pub(crate) const fn escape_taken(&self) -> bool {
        self.escape.taken
    }

    /// This frame's Escape closed or left something.
    pub(crate) const fn take_escape(&mut self) {
        self.escape.taken = true;
    }

    /// This frame's Escape is used when the box says it was.
    pub(crate) const fn take_escape_if(&mut self, taken: bool) {
        self.escape.taken |= taken;
    }

    /// A box that runs before the chat's routing used this frame's Escape:
    /// the routing keeps the claim when it starts the frame.
    pub(crate) const fn take_escape_early(&mut self) {
        self.escape.taken = true;
        self.escape.early = true;
    }

    /// The chat's routing starts the frame: the last frame's Escape is
    /// forgotten, but for an early claim, which it collects once, and a
    /// tab drag that Escape ended.
    pub(crate) const fn route_escape(&mut self, dragged: bool) {
        self.escape.taken = self.escape.early || dragged;
        self.escape.early = false;
    }

    /// Whether an early Escape claim still waits for the chat's routing.
    #[cfg(test)]
    pub(crate) const fn escape_waits(&self) -> bool {
        self.escape.early
    }

    /// Forget this frame's Escape, as the next frame's routing does.
    #[cfg(test)]
    pub(crate) const fn release_escape(&mut self) {
        self.escape.taken = false;
    }

    /// Whether this box holds the keyboard.
    pub(crate) const fn has(&self, field: Holder) -> bool {
        self.fields.has(field)
    }

    /// Whether one of these boxes holds the keyboard.
    pub(crate) const fn any(&self, fields: Holders) -> bool {
        self.fields.meets(fields)
    }

    /// Say whether this box holds the keyboard. It changes no other box:
    /// a box that takes the keyboard from another says so itself.
    pub(crate) const fn set(&mut self, field: Holder, held: bool) {
        self.fields.set(field, held);
        if held {
            self.held.set(field, true);
        }
    }

    /// Whether a box other than the chat line held the keyboard at any time
    /// since this was asked before, though it may have let go again.
    pub(crate) const fn take_held(&mut self) -> bool {
        let held = !self.held.is_empty();
        self.held = Holders(0);
        held
    }

    /// Whether another reader should skip keyboard input owned by the book.
    pub(crate) fn spell_search_captured(&self, id: MessageId<KeyboardInput>) -> bool {
        self.spell_search_claimed || self.spell_search_events.contains(&id)
    }
}

/// Whether the safe lock holds now ([`crate::safe_lock`]).
#[derive(Resource, Default)]
pub(crate) struct SafeLocked(pub(crate) bool);

/// The keyboard as the game sees it: the bindings, and whether the game has
/// the keyboard at all (the chat is not being typed in and no login screen is
/// up). Systems that take keys read them through this.
///
/// Whether the window is in front plays no part. A window behind another gets
/// no keys, and [`release_on_focus_loss`] lets go of the held ones, so nothing
/// else in the client asks.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct Keys<'w> {
    /// The raw keyboard, for keys outside the map such as Escape and stack modifiers.
    pub(crate) input: Res<'w, ButtonInput<KeyCode>>,
    pub(crate) map: Res<'w, KeyMap>,
    pub(crate) presses: Res<'w, presses::Presses>,
    typing: Res<'w, Typing>,
    script: Option<Res<'w, crate::script::Script>>,
    safe_lock: Option<Res<'w, SafeLocked>>,
}

impl Keys<'_> {
    /// Whether `/safelock` holds ([`crate::safe_lock`]).
    pub(crate) fn safe_locked(&self) -> bool {
        self.safe_lock.as_ref().is_some_and(|locked| locked.0)
    }

    /// Whether the game has the keyboard: no text box and no login screen
    /// holds it.
    pub(crate) fn has_keyboard(&self) -> bool {
        self.typing.gameplay_available()
    }

    /// The movement held as the chat line opened this frame.
    pub(crate) fn taken(&self) -> eq_client_core::movement::keys::ActSet {
        self.typing.opening.taken
    }

    /// A routed walk keeps its own acts while a text field owns native keys.
    pub(crate) fn script_walk_available(&self) -> bool {
        self.script.as_ref().is_some_and(|script| script.walking())
    }

    /// The movement acts a running script holds itself.
    pub(crate) fn scripted(&self) -> &[Act] {
        self.script.as_ref().map_or(&[], |script| script.acts())
    }

    /// Whether a running script's `walk` steers by a route this client
    /// chose, whose moves keep the routes' guards.
    pub(crate) fn script_routing(&self) -> bool {
        self.script.as_ref().is_some_and(|script| script.routing())
    }

    pub(crate) fn script_drop_policy(&self) -> Option<(&std::sync::Arc<()>, bool)> {
        self.script
            .as_deref()
            .and_then(crate::script::Script::drop_policy)
    }

    /// A queued or paused run keeps its input sequence ahead of automatic
    /// melee positioning, even on frames when it holds no movement key.
    pub(crate) fn script_active(&self) -> bool {
        self.script
            .as_ref()
            .is_some_and(|script| script.status().phase().active())
    }

    /// Whether a running script steers the player now (see
    /// [`crate::script::Script::steers`]).
    pub(crate) fn script_steers(&self) -> bool {
        self.script
            .as_ref()
            .is_some_and(|script| script.steers(&self.map))
    }

    pub(crate) fn script_orbit_keys(&self) -> eq_client_core::movement::keys::ActSet {
        self.script
            .as_ref()
            .map_or(eq_client_core::movement::keys::ActSet::NONE, |script| {
                script.orbit_keys(&self.map)
            })
    }

    /// The heading a running script's `face` step turns the player to.
    pub(crate) fn scripted_facing(&self) -> Option<f32> {
        self.script.as_ref().and_then(|script| script.facing())
    }

    /// The look a running script's route swims with, whatever the camera's.
    pub(crate) fn scripted_stroke(&self) -> Option<f32> {
        self.script.as_ref()?.stroke()
    }

    /// How a running script's walk along a route strides.
    pub(crate) fn script_stride(&self) -> eq_client_movement::RouteStride {
        self.script
            .as_ref()
            .map(|script| script.stride())
            .unwrap_or_default()
    }

    /// Desired guidance is distinct from a mouse/camera orientation write.
    pub(crate) fn scripted_guidance(&self) -> Option<(f32, std::sync::Arc<()>)> {
        let script = self.script.as_ref()?;
        Some((script.guidance()?, script.status().run().clone()))
    }

    /// Whether this frame's Escape belongs to the game, not to closing the chat.
    pub(crate) fn escape_free(&self) -> bool {
        self.has_keyboard() && !self.typing.escape_taken()
    }

    /// A separate text editor owns keys, including on the login screens.
    pub(crate) fn editing_script(&self) -> bool {
        self.typing.has(Holder::Script)
    }

    /// A text field already used this frame's Escape press.
    pub(crate) fn escape_claimed(&self) -> bool {
        self.typing.escape_taken() || self.typing.has(Holder::Script)
    }

    /// A fresh press of the action, while the game has the keyboard, or a
    /// chord the open chat line passes on to the key map (see
    /// [`passes_while_typing`]).
    pub(crate) fn pressed(&self, act: Act) -> bool {
        if self.safe_locked() && needs_to_act(act) {
            return false;
        }
        if self.has_keyboard() {
            return self.map.just_pressed(&self.input, act, &self.presses);
        }
        self.typing.only_chat_line()
            && !held_back_while_typing(act)
            && self.map.bound(act).any(|chord| {
                // What the line typed it claimed, and its key is no longer
                // freshly pressed.
                passes_while_typing(chord.key, chord.ctrl, chord.alt, false)
                    && self.presses.matches(chord, &self.input)
            })
    }

    /// Desktop chords work in text fields and before world entry. Return the
    /// physical edges they own, including repeats, and whether one is fresh.
    pub(crate) fn desktop_input(
        &self,
        act: Act,
        events: &[&KeyboardInput],
    ) -> (Vec<KeyCode>, bool) {
        let mut claimed = Vec::new();
        let mut fresh = false;
        if !self.typing.has(Holder::Rebinding) {
            for chord in self.map.bound(act) {
                let plain_text = !chord.ctrl
                    && !chord.alt
                    && events.iter().any(|event| {
                        event.key_code == chord.key
                            && event.text.as_ref().is_some_and(|text| {
                                text.chars().any(|character| !character.is_control())
                            })
                    });
                if (!self.has_keyboard() && plain_text) || !self.presses.matches(chord, &self.input)
                {
                    continue;
                }
                let relevant = |event: &&KeyboardInput| {
                    event.state.is_pressed() && event.key_code == chord.key
                };
                let repeated_only = events.iter().any(relevant)
                    && !events.iter().any(|event| relevant(event) && !event.repeat);
                claimed.push(chord.key);
                fresh |= !repeated_only;
            }
        }
        (claimed, fresh)
    }

    /// The first of these actions freshly pressed, while the game has the
    /// keyboard.
    pub(crate) fn first(&self, acts: impl IntoIterator<Item = Act>) -> Option<Act> {
        acts.into_iter().find(|act| self.pressed(*act))
    }
}

/// Lets go of what the player holds as another window comes to the front: the
/// keys, the mouse buttons and the mouse look. Nothing tells a window behind
/// others of a button going up, so a held one would stick. Bevy lets go of the
/// keys itself, but a frame later.
///
/// This is all that losing the window does. Dialogs, scripts, movement and
/// everything else carry on as they were, and a script may hold its own keys
/// again afterwards. `focus_reads` keeps other code from asking.
pub(crate) fn release_on_focus_loss(
    mut focus: MessageReader<bevy::window::WindowFocused>,
    windows: Query<Entity, With<PrimaryWindow>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    look: Option<ResMut<crate::mouse::MouseLook>>,
    handedness: Option<ResMut<crate::mouse::Handedness>>,
) {
    if focus
        .read()
        .any(|event| !event.focused && windows.contains(event.window))
    {
        keys.reset_all();
        buttons.reset_all();
        if let Some(mut look) = look {
            *look = crate::mouse::MouseLook::default();
        }
        if let Some(mut handedness) = handedness {
            handedness.let_go();
        }
    }
}

/// The keyboard for hand-built test apps.
#[cfg(test)]
pub(crate) mod testing {
    use bevy::prelude::*;

    /// Gives a hand-built test app the bindings and the chat's hold on the
    /// keyboard, which every system that takes keys reads.
    pub(crate) fn install(app: &mut App) {
        let map = app
            .world()
            .get_resource::<crate::ViewerSettings>()
            .map_or_else(super::KeyMap::default, |settings| {
                super::KeyMap::for_settings(&settings.0)
            });
        if !app.world().contains_resource::<super::KeyMap>() {
            app.insert_resource(map);
        }
        app.init_resource::<super::presses::Presses>()
            .init_resource::<super::Typing>();
    }

    /// Another window comes to the front, with all that the client does then
    /// ([`super::release_on_focus_loss`]).
    pub(crate) fn lose_window(app: &mut App) {
        use bevy::ecs::system::RunSystemOnce as _;
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_message::<bevy::window::WindowFocused>();
        let world = app.world_mut();
        let window = world
            .query_filtered::<Entity, With<super::PrimaryWindow>>()
            .single(world)
            .unwrap();
        if let Some(mut window) = world.get_mut::<Window>(window) {
            window.focused = false;
        }
        world.write_message(bevy::window::WindowFocused {
            window,
            focused: false,
        });
        world.run_system_once(super::release_on_focus_loss).unwrap();
    }

    /// A test's explicit user assignment, with the same single-owner rule.
    pub(crate) fn bind(app: &mut App, act: super::Act, chord: super::Chord) {
        let mut map = app.world_mut().resource_mut::<super::KeyMap>();
        assign(&mut map, act, chord);
    }

    fn assign(map: &mut super::KeyMap, act: super::Act, chord: super::Chord) {
        map.unbind(chord);
        map.0.insert(act, [Some(chord), None]);
    }

    /// A movement test's explicit user map, rather than guessed defaults.
    pub(crate) fn map(bindings: &[(super::Act, super::Chord)]) -> super::KeyMap {
        let mut map = super::KeyMap::default();
        for (act, chord) in bindings {
            assign(&mut map, *act, *chord);
        }
        map
    }
}

#[cfg(test)]
mod tests;
