//! The local-settings commands, as reads R49-22c and R49-16 read the
//! Titanium program: `/clearchat`, `/showspelleffects`, `/combatmusic`,
//! `/particledensity`, `/mousespeed`, `/chatfontsize` and `/usercolor`
//! (6.525), and `/toggleinspect` (6.574). They change only this client;
//! nothing goes to a server, on any server type.
//!
//! Where the program says a line from its string table, the installation's
//! words are said, with this client's own where it lacks them. Where the
//! program's lines are written into the program in English (those of
//! `/particledensity` and `/usercolor`), the lines are this client's own.
//! The program saves its choices to `eqclient.ini`; this client keeps them
//! per character in its own settings and never writes the installation's
//! files.
use crate::chat::commands::{Handled, Line};
use bevy::prelude::*;
use eq_client_core::options::{Toggle, USER_COLOR_KINDS};
use eq_client_state::{ask, asks::Asks};

/// The lines of an on/off command, each a line id with our fallback:
/// its usage lines when no word was given, and its state lines, on then
/// off.
struct ToggleLines {
    usage: &'static [(u32, &'static str)],
    state: [(u32, &'static str); 2],
}

/// `/showspelleffects`.
const SPELL_EFFECTS: ToggleLines = ToggleLines {
    usage: &[
        (0x3370, "Usage: /showspelleffects <on|off>"),
        (0x3371, "Turns spell effects on or off."),
    ],
    state: [
        (0x3372, "Spell effects are on."),
        (0x3373, "Spell effects are off."),
    ],
};
/// `/combatmusic`.
const COMBAT_MUSIC: ToggleLines = ToggleLines {
    usage: &[(0x1d63, "Usage: /combatmusic <on|off>")],
    state: [
        (0x1d64, "Combat music is on."),
        (0x1d65, "Combat music is off."),
    ],
};
/// `/mousespeed` with no number: its two usage lines.
const MOUSE_SPEED_USAGE: [u32; 2] = [0x336d, 0x336e];
/// Its line naming the value.
const MOUSE_SPEED_NOW: u32 = 0x336f;
/// `/chatfontsize` without a size the window takes.
const CHAT_FONT_USAGE: u32 = 0x33d6;
/// The largest chat font size.
const LARGEST_CHAT_FONT: u8 = 6;
/// `/toggleinspect` (read R49-16).
const INSPECT: ToggleLines = ToggleLines {
    usage: &[
        (0x339a, "Usage: /toggleinspect <on|off>"),
        (
            0x339b,
            "Turns inspecting other players by right-clicking them on or off.",
        ),
    ],
    state: [
        (0x339c, "Right-clicking a player inspects them."),
        (0x339d, "Right-clicking a player does not inspect them."),
    ],
};
/// `/url` with no address (read eq-3b9).
const URL_USAGE: u32 = 4096;
/// `/www` with no address.
const WWW_USAGE: u32 = 4094;
/// "Opening %1", with the address, before the browser opens it.
const OPENING: u32 = 4095;
/// `/shadows`: usage, on, off (0x4660ea).
const SHADOWS_USAGE: u32 = 7001;
const SHADOWS_ON: u32 = 7002;
const SHADOWS_OFF: u32 = 7003;
/// `/dynamiclights on` and `off` (0x46af9b).
const DYNAMIC_LIGHTS_ON: u32 = 13268;
const DYNAMIC_LIGHTS_OFF: u32 = 13269;
/// The chat colour of the lines below (read g18-g16-leftovers).
const SETTING_COLOUR: u32 = 0x111;
/// `/showgrass` (0x469622): on, and the line after it; already on; off;
/// already off; usage, followed by the on or off line.
const GRASS_ON: [(u32, &str); 2] = [
    (13179, "Grass is on."),
    (13180, "Grass shows only where a zone has it."),
];
const GRASS_ALREADY_ON: (u32, &str) = (13181, "Grass is already on.");
const GRASS_OFF: (u32, &str) = (13182, "Grass is off.");
const GRASS_ALREADY_OFF: (u32, &str) = (13183, "Grass is already off.");
const GRASS_USAGE: (u32, &str) = (13184, "Usage: /showgrass <on|off>");
/// `/reversesound` (0x46a0a7): two usage lines, then the reversed and
/// normal lines.
const REVERSE_USAGE: [(u32, &str); 2] = [
    (13214, "Usage: /reversesound <normal|reverse>"),
    (13215, "Swaps the left and right speakers."),
];
const SOUND_REVERSED: (u32, &str) = (13217, "Left and right sound are reversed.");
const SOUND_NORMAL: (u32, &str) = (13218, "Left and right sound are normal.");
/// `/mixahead` (0x471a4c): usage, and the value now (%1).
const MIX_AHEAD_USAGE: (u32, &str) = (7528, "Usage: /mixahead <1-100> (default 8)");
const MIX_AHEAD_NOW: u32 = 7529;
/// The program's mix-ahead where the ini names none.
const MIX_AHEAD_DEFAULT: u8 = 8;
/// `/dopropertinting` (0x46c857): two usage lines; on; off.
const TINTING_USAGE: [(u32, &str); 2] = [
    (6771, "Usage: /dopropertinting <on|off>"),
    (6772, "Sets how armor tints are drawn."),
];
const TINTING_ON: (u32, &str) = (6773, "Proper tinting is on.");
const TINTING_OFF: (u32, &str) = (6774, "Proper tinting is off.");

/// Opens an address in the system's browser, off the frame thread, as the
/// program's `ShellExecuteA` "open" does; a failure is only logged, as
/// the program says nothing of it.
/// Whether `/url` opens an address: only a web address, `http://` or
/// `https://`, whatever its case. The program hands any string to the
/// system's shell (`ShellExecuteA`, 0x42e25e), which would also run a
/// program path, a `file:` link or any other registered scheme; this client
/// opens only the web, says the Opening line either way and logs the rest.
pub(crate) fn opens(address: &str) -> bool {
    let lower = address.trim_start().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

fn browse(address: String) {
    use bevy::tasks::{IoTaskPool, TaskPool};
    if !opens(&address) {
        warn!(
            address,
            "Not opening an address that isn't http:// or https://"
        );
        return;
    }
    #[cfg(not(test))]
    IoTaskPool::get_or_init(TaskPool::new)
        .spawn(async move {
            if let Err(error) = webbrowser::open(&address) {
                warn!(%error, address, "Could not open the address");
            }
        })
        .detach();
    #[cfg(test)]
    let _ = (address, IoTaskPool::get_or_init(TaskPool::new));
}

/// The chat colour of `/toggleinspect`'s lines (0x498436).
const INSPECT_COLOUR: u32 = 0x111;
/// The colour kinds the help pages list, 10 a page (1 to 69).
const LISTED_KINDS: u16 = 69;

/// A typed local-settings command.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum LocalSetting {
    /// `/clearchat`: the active chat window's lines go.
    ClearChat,
    /// `/showspelleffects`, with "off" (false), any other word (true), or no
    /// word.
    SpellEffects(Option<bool>),
    /// `/combatmusic`, read the same way.
    CombatMusic(Option<bool>),
    /// `/particledensity`: a level 0 to 3 and the words typed, or none for
    /// words it does not take.
    ParticleDensity(Option<(u8, String)>),
    /// `/mousespeed`: a finite number, or none for no number.
    MouseSpeed(Option<f64>),
    /// `/chatfontsize`: a size 0 to 6, or none for anything else.
    ChatFontSize(Option<u8>),
    /// `/usercolor`.
    UserColor(UserColor),
    /// `/toggleinspect`, with "on" (true), "off" (false), or none for any
    /// other word or no word (0x469f00, read R49-16).
    InspectOthers(Option<bool>),
    /// `/url <address>` or `/www <address>`: opens the address in the
    /// system's browser (read eq-3b9, 0x42e25e and 0x42e2e7).
    Browse {
        /// `/www`, which puts `http://` before the address.
        www: bool,
        /// The rest of the line, or none.
        address: Option<String>,
    },
    /// `/fullscreen on`, `off` or `toggle`; none for any other word, which
    /// does nothing (0x42e08d).
    Fullscreen(Option<crate::window_mode::Wanted>),
    /// `/shadows on` or `off`; none for any other word or none, which says
    /// the usage line (0x4660ea).
    Shadows(Option<bool>),
    /// `/dynamiclights on` or `off`; none for any other word, which does
    /// nothing (0x46af9b).
    DynamicLights(Option<bool>),
    /// `/showgrass on` or `off`; none for any other word or none.
    ShowGrass(Option<bool>),
    /// `/reversesound`: none for no word, else whether the word was
    /// `reverse` (true) or `normal` (false); any other word is `Other`.
    ReverseSound(Option<Reverse>),
    /// `/invwinlabels`: `on` or `off`, or none for any other word or none,
    /// which flips it.
    InventoryLabels(Option<bool>),
    /// `/mixahead`: 1 to 100, or none for anything else.
    MixAhead(Option<u8>),
    /// `/dopropertinting on` or `off`; none for any other word or none.
    ProperTinting(Option<bool>),
    /// `/reverb`, which the program returns from at once (0x469dd7), and
    /// `/indicator`, whose output is unread and which says nothing
    /// (0x4c9051).
    Quiet,
}

/// A `/reversesound` word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reverse {
    Normal,
    Reversed,
    /// Any other word, which says where it stands.
    Other,
}

/// Settings the program keeps and reports but this client has nothing to
/// apply to, as the program has nothing for two of them
/// (`/reversesound` and `/invwinlabels` are only saved and reported, read
/// g18-g16-leftovers): `/showgrass` (no Project 1999 zone has grass),
/// `/mixahead` (this client's sound has no mix-ahead) and
/// `/dopropertinting`. They start as `eqclient.ini` says and change for
/// this run only; this client never writes `eqclient.ini`. The starting
/// values where the ini names none are inferred.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "four separate on/off settings, as the program keeps them"
)]
pub(crate) struct Reported {
    pub(crate) grass: bool,
    pub(crate) reversed: bool,
    pub(crate) inventory_labels: bool,
    pub(crate) mix_ahead: u8,
    pub(crate) proper_tinting: bool,
}

impl Reported {
    /// As the installation's `eqclient.ini` has them.
    fn installed(settings: Option<&crate::ViewerSettings>) -> Self {
        Self::from_ini(
            &settings
                .and_then(|settings| settings.0.official_settings())
                .map(|official| official.options())
                .unwrap_or_default(),
        )
    }

    fn from_ini(official: &eq_client_assets::ui::OfficialOptions) -> Self {
        Self {
            grass: official.show_grass.unwrap_or(true),
            reversed: official.reverse_sound.unwrap_or(false),
            inventory_labels: official.inventory_labels.unwrap_or(true),
            mix_ahead: official.sound_mix_ahead.unwrap_or(MIX_AHEAD_DEFAULT),
            proper_tinting: official.proper_tinting.unwrap_or(true),
        }
    }
}

/// [`Reported`], read from the ini at its first use.
#[derive(Resource, Default)]
pub(crate) struct ReportedSettings(Option<Reported>);

/// What a `/usercolor` asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UserColor {
    /// Set a kind's colour; a channel that was not a number keeps its old
    /// value.
    Set { kind: u16, rgb: [Option<u8>; 3] },
    /// Put a kind's colour back.
    Reset(u16),
    /// A page of the list of kinds, 1 to 7.
    Help(u8),
    /// The words failed a range check, or named no kind.
    Usage,
}

/// "on" (true) or "off" (false) in any case; none for any other word.
fn on_or_off(word: Option<&str>) -> Option<bool> {
    let word = word?;
    if word.eq_ignore_ascii_case("on") {
        Some(true)
    } else if word.eq_ignore_ascii_case("off") {
        Some(false)
    } else {
        None
    }
}

/// The "off" word the program compares with (its string 0x3292).
fn on_word(word: Option<&str>) -> Option<bool> {
    word.map(|word| !word.eq_ignore_ascii_case("off"))
}

impl LocalSetting {
    /// The command a typed line is, if it is one of the seven, by its full
    /// name (the chat resolves the official abbreviations first).
    pub(crate) fn typed(input: &str) -> Option<Self> {
        let mut words = input.strip_prefix('/')?.split_whitespace();
        let name = words.next()?.to_ascii_lowercase();
        let first = words.next();
        Some(match name.as_str() {
            "clearchat" => Self::ClearChat,
            "showspelleffects" => Self::SpellEffects(on_word(first)),
            "combatmusic" => Self::CombatMusic(on_word(first)),
            "particledensity" => Self::ParticleDensity(first.and_then(|word| {
                density(word).map(|level| {
                    (
                        level,
                        input
                            .split_once(' ')
                            .map_or("", |(_, rest)| rest)
                            .trim()
                            .to_owned(),
                    )
                })
            })),
            "mousespeed" => Self::MouseSpeed(
                first
                    .and_then(|word| word.parse::<f64>().ok())
                    .filter(|speed| speed.is_finite()),
            ),
            "chatfontsize" => Self::ChatFontSize(
                first
                    .and_then(|word| word.parse::<u8>().ok())
                    .filter(|size| *size <= LARGEST_CHAT_FONT),
            ),
            "toggleinspect" => Self::InspectOthers(first.and_then(|word| {
                if word.eq_ignore_ascii_case("on") {
                    Some(true)
                } else if word.eq_ignore_ascii_case("off") {
                    Some(false)
                } else {
                    None
                }
            })),
            "url" | "www" => Self::Browse {
                www: name == "www",
                address: input
                    .split_once(char::is_whitespace)
                    .map(|(_, rest)| rest.trim())
                    .filter(|rest| !rest.is_empty())
                    .map(str::to_owned),
            },
            "fullscreen" => Self::Fullscreen(first.and_then(|word| {
                use crate::window_mode::Wanted;
                [
                    ("on", Wanted::On),
                    ("off", Wanted::Off),
                    ("toggle", Wanted::Toggle),
                ]
                .into_iter()
                .find(|(name, _)| word.eq_ignore_ascii_case(name))
                .map(|(_, wanted)| wanted)
            })),
            "shadows" => Self::Shadows(on_or_off(first)),
            "dynamiclights" => Self::DynamicLights(on_or_off(first)),
            "showgrass" => Self::ShowGrass(on_or_off(first)),
            "reversesound" => Self::ReverseSound(first.map(|word| {
                if word.eq_ignore_ascii_case("reverse") {
                    Reverse::Reversed
                } else if word.eq_ignore_ascii_case("normal") {
                    Reverse::Normal
                } else {
                    Reverse::Other
                }
            })),
            "invwinlabels" => Self::InventoryLabels(on_or_off(first)),
            "mixahead" => Self::MixAhead(
                first
                    .and_then(|word| word.parse::<u8>().ok())
                    .filter(|ahead| (1..=100).contains(ahead)),
            ),
            "dopropertinting" => Self::ProperTinting(on_or_off(first)),
            "reverb" | "indicator" => Self::Quiet,
            "usercolor" => {
                let rest: Vec<&str> = std::iter::once(first).flatten().chain(words).collect();
                Self::UserColor(user_color(&rest))
            }
            _ => return None,
        })
    }
}

/// A `/particledensity` word's level: 0 to 3, or a word whose first three
/// letters are OFF, LOW, MED or HIG in any case (0x46bacb).
fn density(word: &str) -> Option<u8> {
    if let Ok(level) = word.parse::<u8>() {
        return (level <= 3).then_some(level);
    }
    let start = word.get(..3)?.to_ascii_uppercase();
    ["OFF", "LOW", "MED", "HIG"]
        .iter()
        .position(|name| *name == start)
        .and_then(|level| u8::try_from(level).ok())
}

/// Reads a `/usercolor`'s words (0x46b1b2).
fn user_color(words: &[&str]) -> UserColor {
    let page = |word: &str| -> Option<u8> {
        if word.eq_ignore_ascii_case("help") {
            return Some(1);
        }
        let start = word.get(..4)?;
        start.eq_ignore_ascii_case("page").then_some(())?;
        word[4..].parse().ok().filter(|page| (1..=7).contains(page))
    };
    let Some(first) = words.first() else {
        return UserColor::Usage;
    };
    if let Some(page) = page(first) {
        return UserColor::Help(page);
    }
    let Some(kind) = first
        .parse::<u16>()
        .ok()
        .filter(|kind| usize::from(*kind) < USER_COLOR_KINDS)
    else {
        return UserColor::Usage;
    };
    if words
        .get(1)
        .is_some_and(|word| word.eq_ignore_ascii_case("reset"))
    {
        return UserColor::Reset(kind);
    }
    let mut rgb = [None; 3];
    for (channel, word) in rgb.iter_mut().zip(words.iter().skip(1)) {
        // A word that is not a number keeps that channel.
        if let Ok(value) = word.parse::<i64>() {
            match u8::try_from(value) {
                Ok(value) => *channel = Some(value),
                Err(_) => return UserColor::Usage,
            }
        }
    }
    UserColor::Set { kind, rgb }
}

/// The particle density `/particledensity` set this session, 0 to 3; none
/// until then. It is not saved, as the program saves it nowhere. It is its
/// own flag: level 0 hides spell particles without changing what
/// `/showspelleffects` says. It overrides the saved Spell page density until the player changes that control.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ParticleDensity(pub(crate) Option<u8>);

impl ParticleDensity {
    /// Whether spell particles are drawn at this density.
    #[cfg(test)]
    pub(crate) fn draws(self) -> bool {
        self.0 != Some(0)
    }
}

/// The colour kinds' names, 1 to 69, in this client's words: the
/// installation's `User_<n>` is chat kind n + 255, named as `EQEmu` names
/// its chat kinds.
pub(crate) const KIND_NAMES: [&str; LISTED_KINDS as usize] = [
    "Say",
    "Tell",
    "Group",
    "Guild",
    "Out of character",
    "Auction",
    "Shout",
    "Emote",
    "Spells",
    "You hit others",
    "Others hit you",
    "You miss others",
    "Others miss you",
    "Broadcasts",
    "Skills",
    "Disciplines",
    "Unused",
    "Default text",
    "Unused",
    "Merchant offers",
    "Merchant buys and sells",
    "Your death",
    "Others' deaths",
    "Others' hits",
    "Others' misses",
    "Who",
    "Yell for help",
    "Non-melee damage",
    "Spells wearing off",
    "Coin splits",
    "Loot",
    "Dice rolls",
    "Others' spells",
    "Spell failures",
    "Chat channels",
    "Chat channel 1",
    "Chat channel 2",
    "Chat channel 3",
    "Chat channel 4",
    "Chat channel 5",
    "Chat channel 6",
    "Chat channel 7",
    "Chat channel 8",
    "Chat channel 9",
    "Chat channel 10",
    "Melee critical hits",
    "Spell critical hits",
    "Too far away",
    "Rampages",
    "Flurries",
    "Enrages",
    "Your say",
    "Your tells",
    "Your group chat",
    "Your guild chat",
    "Your out-of-character chat",
    "Your auctions",
    "Your shouts",
    "Your emotes",
    "Your channel 1",
    "Your channel 2",
    "Your channel 3",
    "Your channel 4",
    "Your channel 5",
    "Your channel 6",
    "Your channel 7",
    "Your channel 8",
    "Your channel 9",
    "Your channel 10",
];

/// The usage lines a failed `/usercolor` says, in this client's words.
const USER_COLOR_USAGE: [&str; 5] = [
    "Usage: /usercolor <kind> <red> <green> <blue>",
    "The kind is a number from 1 to 69.",
    "Red, green and blue are each from 0 to 255.",
    "/usercolor <kind> reset puts a kind's colour back.",
    "/usercolor help, or page1 to page7, lists the kinds.",
];

/// Runs an on/off command: it sets `toggle` when a word was given, else
/// says the usage lines; either way it ends with where the toggle stands.
fn toggle_lines(
    options: &mut eq_client_core::options::Options,
    toggle: Toggle,
    word: Option<bool>,
    lines: &ToggleLines,
    said: &dyn Fn(u32, &str) -> crate::chat::Said,
) -> Vec<crate::chat::Said> {
    let mut said_lines = Vec::new();
    if let Some(on) = word {
        options.set(toggle, on);
    } else {
        said_lines.extend(lines.usage.iter().map(|&(id, fallback)| said(id, fallback)));
    }
    let [on, off] = lines.state;
    let (id, fallback) = if options.get(toggle) { on } else { off };
    said_lines.push(said(id, fallback));
    said_lines
}

/// Longest line the program's print helper keeps before it starts another
/// (0x42de64 fills a 256-byte buffer; one byte taken for its end) \[I\].
const PRINTED_LINE: usize = 255;

/// A line as the program's helper for `/url`, `/www` and `/system` prints
/// it (0x42de64): a line feed or the two characters `\n` end a line, `\\`
/// is one backslash, any other backslash stays, and a line that fills the
/// buffer goes out as it stands.
pub(crate) fn printed_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('\n', _) => lines.push(std::mem::take(&mut line)),
            ('\\', Some('n')) => {
                chars.next();
                lines.push(std::mem::take(&mut line));
            }
            ('\\', Some('\\')) => {
                chars.next();
                line.push('\\');
            }
            _ => line.push(c),
        }
        if line.len() >= PRINTED_LINE {
            lines.push(std::mem::take(&mut line));
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// A said line as the print helper splits it, each part keeping whose
/// words they are and their colour.
fn printed(said: &crate::chat::Said) -> Vec<crate::chat::Said> {
    printed_lines(&said.words.text)
        .into_iter()
        .map(|text| crate::chat::Said {
            words: eq_client_core::chat::RichText {
                text,
                item_links: Vec::new(),
            },
            source: said.source,
            message_type: said.message_type,
        })
        .collect()
}

/// What `/url` or `/www` says, opening the address where one was typed:
/// `/www` puts "http://" before it. Its lines go through the program's
/// print helper ([`printed_lines`]).
fn browse_lines(
    www: bool,
    address: Option<String>,
    said: &dyn Fn(u32, &[String], &str) -> crate::chat::Said,
) -> Vec<crate::chat::Said> {
    let Some(address) = address else {
        return printed(&if www {
            said(WWW_USAGE, &[], "Usage: /www <address>")
        } else {
            said(URL_USAGE, &[], "Usage: /url <address>")
        });
    };
    let address = if www {
        format!("http://{address}")
    } else {
        address
    };
    let lines = printed(&said(
        OPENING,
        std::slice::from_ref(&address),
        &format!("Opening {address}"),
    ));
    browse(address);
    lines
}

/// Sets `/shadows` or `/dynamiclights` (`toggle`) as typed, and gives the
/// line it says: its usage line for `/shadows` with no word.
fn scene_line(
    options: &mut eq_client_core::options::Options,
    toggle: Toggle,
    word: Option<bool>,
) -> (u32, &'static str) {
    if let Some(on) = word {
        options.set(toggle, on);
    }
    match (toggle, word) {
        (Toggle::SceneShadows, Some(true)) => (SHADOWS_ON, "Shadows are on."),
        (Toggle::SceneShadows, Some(false)) => (SHADOWS_OFF, "Shadows are off."),
        (Toggle::SceneShadows, None) => (SHADOWS_USAGE, "Usage: /shadows <on|off>"),
        (_, Some(true)) => (DYNAMIC_LIGHTS_ON, "Dynamic lights are on."),
        (_, _) => (DYNAMIC_LIGHTS_OFF, "Dynamic lights are off."),
    }
}

/// Applies a command [`Reported`] keeps and gives the lines it says, each
/// a line id with this client's words, and for `/mixahead` its value.
fn reported_lines(
    setting: &LocalSetting,
    now: &mut Reported,
) -> Vec<(u32, String, Option<String>)> {
    let line = |(id, words): (u32, &str)| (id, words.to_owned(), None);
    let mut lines = Vec::new();
    match *setting {
        LocalSetting::ShowGrass(Some(true)) if now.grass => lines.push(line(GRASS_ALREADY_ON)),
        LocalSetting::ShowGrass(Some(true)) => {
            now.grass = true;
            lines.extend(GRASS_ON.map(line));
        }
        LocalSetting::ShowGrass(Some(false)) if !now.grass => {
            lines.push(line(GRASS_ALREADY_OFF));
        }
        LocalSetting::ShowGrass(Some(false)) => {
            now.grass = false;
            lines.push(line(GRASS_OFF));
        }
        LocalSetting::ShowGrass(None) => {
            lines.push(line(GRASS_USAGE));
            lines.push(line(if now.grass { GRASS_ON[0] } else { GRASS_OFF }));
        }
        LocalSetting::ReverseSound(None) => lines.extend(REVERSE_USAGE.map(line)),
        LocalSetting::ReverseSound(Some(word)) => {
            match word {
                Reverse::Normal => now.reversed = false,
                Reverse::Reversed => now.reversed = true,
                Reverse::Other => {}
            }
            lines.push(line(if now.reversed {
                SOUND_REVERSED
            } else {
                SOUND_NORMAL
            }));
        }
        LocalSetting::InventoryLabels(word) => {
            now.inventory_labels = word.unwrap_or(!now.inventory_labels);
            // The program's own words, in English (0x46b105).
            let words = if now.inventory_labels {
                "Inventory Window Labels *ON*"
            } else {
                "Inventory Window Labels *OFF*"
            };
            lines.push((0, words.to_owned(), None));
        }
        LocalSetting::MixAhead(ahead) => {
            if let Some(ahead) = ahead {
                now.mix_ahead = ahead;
            } else {
                lines.push(line(MIX_AHEAD_USAGE));
            }
            let value = now.mix_ahead.to_string();
            lines.push((
                MIX_AHEAD_NOW,
                format!("Sound mix ahead is {value}."),
                Some(value),
            ));
        }
        LocalSetting::ProperTinting(Some(on)) => {
            now.proper_tinting = on;
            lines.push(line(if on { TINTING_ON } else { TINTING_OFF }));
        }
        LocalSetting::ProperTinting(None) => lines.extend(TINTING_USAGE.map(line)),
        _ => {}
    }
    lines
}

/// [`reported_lines`] as said, in the installation's words where it has
/// them.
fn reported_said(
    setting: &LocalSetting,
    now: &mut Reported,
    said: &dyn Fn(u32, &[String], &str) -> crate::chat::Said,
) -> Vec<crate::chat::Said> {
    reported_lines(setting, now)
        .into_iter()
        .map(|(id, words, value)| {
            // Line 0 is `/invwinlabels`'s, which the program writes in
            // English itself: its words, so the log keeps it too.
            let line = if id == 0 {
                crate::chat::Said::official(words)
            } else {
                said(id, value.as_slice(), &words)
            };
            line.typed(SETTING_COLOUR)
        })
        .collect()
}

/// Sets `/mousespeed` where a number was typed, else says its usage lines;
/// either way it ends with the speed now.
fn mouse_speed_lines(
    options: &mut eq_client_core::options::Options,
    speed: Option<f64>,
    said: &dyn Fn(u32, &[String], &str) -> crate::chat::Said,
) -> Vec<crate::chat::Said> {
    let mut lines = Vec::new();
    if let Some(speed) = speed {
        options.mouse_pointer_speed = Some(speed);
    } else {
        lines.push(said(
            MOUSE_SPEED_USAGE[0],
            &[],
            "Usage: /mousespeed <number>",
        ));
        lines.push(said(
            MOUSE_SPEED_USAGE[1],
            &[],
            "Sets the mouse pointer's speed.",
        ));
    }
    let now = options.mouse_pointer_speed.unwrap_or(0.0).to_string();
    lines.push(said(
        MOUSE_SPEED_NOW,
        std::slice::from_ref(&now),
        &format!("The mouse pointer speed is {now}. This client leaves the pointer to the system."),
    ));
    lines
}

/// A local-settings command, with the chat tab it was typed in, waiting for
/// [`apply`].
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Asked(
    pub(crate) LocalSetting,
    pub(crate) eq_client_core::chat::ChatTab,
);
ask!(Asked, Replaces, SessionEnds, AnyWorld);

/// The local-settings commands. They change only this client.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    let setting = LocalSetting::typed(line.text)?;
    let tab = line.chat.active_tab();
    Some(line.ask(Asked(setting, tab)))
}

/// Runs a typed local-settings command and says its lines.
pub(crate) fn apply(
    (mut chat, mut asks): (ResMut<crate::chat::ChatState>, ResMut<Asks>),
    messages: Option<Res<crate::hud::messages::Messages>>,
    mut options: ResMut<crate::options::OptionsState>,
    mut density: ResMut<ParticleDensity>,
    look: Option<Res<crate::chat::ChatLook>>,
    fullscreen: Option<ResMut<crate::window_mode::Asked>>,
    (mut reported, settings): (ResMut<ReportedSettings>, Option<Res<crate::ViewerSettings>>),
) {
    let Some(Asked(setting, tab)) = asks.take() else {
        return;
    };
    let said = |id: u32, arguments: &[String], fallback: &str| {
        messages.as_deref().map_or_else(
            || crate::chat::Said::own(fallback),
            |messages| messages.said_or(id, arguments, fallback),
        )
    };
    let own = |text: String| crate::chat::Said::own(text);
    let mut lines = Vec::new();
    match setting {
        LocalSetting::ClearChat => chat.clear_view(tab),
        LocalSetting::SpellEffects(word) => lines.extend(toggle_lines(
            &mut options.options,
            Toggle::SpellEffects,
            word,
            &SPELL_EFFECTS,
            &|id, fallback| said(id, &[], fallback),
        )),
        LocalSetting::CombatMusic(word) => lines.extend(toggle_lines(
            &mut options.options,
            Toggle::CombatMusic,
            word,
            &COMBAT_MUSIC,
            &|id, fallback| said(id, &[], fallback),
        )),
        LocalSetting::ParticleDensity(None) => lines.push(own(
            "Usage: /particledensity <0-3, or off, low, medium or high>".into(),
        )),
        LocalSetting::ParticleDensity(Some((level, typed))) => {
            density.0 = Some(level);
            lines.push(own(format!("Particle density is now {typed}.")));
        }
        LocalSetting::MouseSpeed(speed) => {
            lines.extend(mouse_speed_lines(&mut options.options, speed, &said));
        }
        LocalSetting::ChatFontSize(Some(size)) => options.options.chat_font_size = Some(size),
        LocalSetting::ChatFontSize(None) => {
            lines.push(said(CHAT_FONT_USAGE, &[], "Usage: /chatfontsize <0-6>"));
        }
        LocalSetting::UserColor(asked) => {
            user_color_lines(asked, &mut options, look.as_deref(), &mut lines);
        }
        LocalSetting::Browse { www, address } => {
            lines.extend(browse_lines(www, address, &|id, arguments, fallback| {
                said(id, arguments, fallback)
            }));
        }
        LocalSetting::Fullscreen(wanted) => {
            if let (Some(wanted), Some(mut asked)) = (wanted, fullscreen) {
                asked.0 = Some(wanted);
            }
        }
        LocalSetting::Shadows(word) => {
            let (id, fallback) = scene_line(&mut options.options, Toggle::SceneShadows, word);
            lines.push(said(id, &[], fallback));
        }
        LocalSetting::DynamicLights(Some(on)) => {
            let (id, fallback) =
                scene_line(&mut options.options, Toggle::AdvancedLighting, Some(on));
            lines.push(said(id, &[], fallback));
        }
        LocalSetting::DynamicLights(None) | LocalSetting::Quiet => {}
        LocalSetting::ShowGrass(_)
        | LocalSetting::ReverseSound(_)
        | LocalSetting::InventoryLabels(_)
        | LocalSetting::MixAhead(_)
        | LocalSetting::ProperTinting(_) => {
            let now = reported
                .0
                .get_or_insert_with(|| Reported::installed(settings.as_deref()));
            lines.extend(reported_said(&setting, now, &said));
        }
        LocalSetting::InspectOthers(word) => lines.extend(toggle_lines(
            &mut options.options,
            Toggle::InspectOthers,
            word,
            &INSPECT,
            &|id, fallback| said(id, &[], fallback).typed(INSPECT_COLOUR),
        )),
    }
    for line in lines {
        chat.history.push(crate::chat::system_line(line));
    }
}

/// Applies a `/usercolor` and says its lines, in this client's words.
fn user_color_lines(
    asked: UserColor,
    options: &mut crate::options::OptionsState,
    look: Option<&crate::chat::ChatLook>,
    lines: &mut Vec<crate::chat::Said>,
) {
    let own = |text: &str| crate::chat::Said::own(text.to_owned());
    match asked {
        UserColor::Usage => lines.extend(USER_COLOR_USAGE.iter().map(|line| own(line))),
        UserColor::Help(page) => {
            let first = (usize::from(page) - 1) * 10;
            for (index, name) in KIND_NAMES.iter().enumerate().skip(first).take(10) {
                lines.push(crate::chat::Said::own(format!("{} - {name}", index + 1)));
            }
        }
        // Kind 0 has no slot: it is taken, and nothing is written.
        UserColor::Reset(0) | UserColor::Set { kind: 0, .. } => {}
        UserColor::Reset(kind) => options.options.user_colors[usize::from(kind)] = None,
        UserColor::Set { kind, rgb } => {
            let slot = &mut options.options.user_colors[usize::from(kind)];
            // A channel left as it was keeps the colour the kind shows now.
            let mut color = slot
                .or_else(|| look.and_then(|look| look.message_color(u32::from(kind) + 255)))
                .unwrap_or_else(|| crate::chat::user_color_fallback(kind));
            for (channel, value) in color.iter_mut().zip(rgb) {
                if let Some(value) = value {
                    *channel = value;
                }
            }
            *slot = Some(color);
        }
    }
}

/// Registers the commands' system.
pub(super) fn register(app: &mut App) {
    app.init_resource::<ParticleDensity>()
        .init_resource::<ReportedSettings>()
        .add_systems(Update, apply.in_set(super::Slot::Ahead));
}

#[cfg(test)]
mod tests;
