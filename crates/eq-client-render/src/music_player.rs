//! The Titanium program's music player playlist and its `/mp3` command
//! (audit G25, eq-0c4; static read 12-09, handler 0x471b27).
//!
//! - `/mp3` alone, or with a word it does not know, prints the format line
//!   (eqstr 7531).
//! - Each word is matched whole, in any case, against the installation's
//!   own words: count, play, pause, stop, list, clear, add, shuffle and
//!   ordered (eqstr 7532-7538, 7547, 7548).
//! - `add <path>`: the rest of the line is the path, spaces kept, relative
//!   to the game folder, with `*` and `?` in its file name as Windows' file
//!   search reads them. An `.m3u` adds the songs it lists. It says eqstr
//!   7540 with the count, or 7541 when nothing matched.
//! - `play [#]` starts the list, or song #, and says 7543. `pause` pauses
//!   or resumes (7544), `stop` stops (7542), `count` and `list` say 7539.
//! - `clear #` removes song # (7545), and `clear` empties the list (7546).
//! - `shuffle` and `ordered` reorder it (7550, 7549).
//!
//! The list plays `.mp3` and `.wav` files through this client's audio.
//! While it plays, the zone's music regions are held silent, as the
//! program's Play stops the other music stream (0x4c705f); combat music is
//! its own setting. The window's song drop-down lists the songs in playing
//! order and shows the current one; choosing one plays it. Its Volume
//! slider sets the list's own share of the music volume. Its clock shows
//! the current song's place and length in minutes and seconds, and its
//! song timer gauge fills with the place and seeks where clicked.
//!
//! Add and Save open the file window ([`crate::file_window`]); while it is
//! open the player's buttons do nothing. Add adds the files chosen, each
//! `.m3u` its songs. Save (0x53a733) writes the list to the name given with
//! its extension, if any, cut off and `.m3u` put on, overwriting silently
//! and saying nothing (writer 0x4c5f00, text mode, so lines end in CR LF):
//! `#EXTM3U`, then for each song `#EXTINF:<length>,<title>` and its path as
//! added, the title being the file name without folder or extension. An
//! empty list writes nothing. The program's length value is its own
//! record of the song; this client writes -1, the format's word for an
//! unknown length \[I\], and the songs in the order added \[I\].
//!
//! Not built yet:
//! - `.xmi` songs, which this client's music player skips;
//! - the per-character `LastM3U`, `Playing` and `Random` keys.
//!
//! The program's `list` lines after 7539 and what it does at the list's
//! end are unread: here each song is listed as `N: name`, and the list
//! starts over \[I\].
use crate::chat::commands::{Handled, Line};
use crate::controls_base::Interaction;
use crate::skinned::SkinSlider;
use crate::windows::{Shown, Stack, WindowId};
use bevy::{
    audio::{AudioSink, AudioSinkPlayback, PlaybackMode, Volume},
    prelude::*,
};
use eq_client_state::{ask, asks::Asks};
use std::path::{Path, PathBuf};

const FORMAT: u32 = 7531;
const FORMAT_WORDS: &str = "FORMAT: /mp3 { add <filename.mp3 or .m3u> | play [#] | pause | count | list | clear [#] | shuffle | order";
const COUNT: u32 = 7539;
const COUNT_WORDS: &str = "Current MP3 Play List (count=%1)";
const ADDED: u32 = 7540;
const ADDED_WORDS: &str = "%1 song(s) have been added to the play-list";
const NOT_FOUND: u32 = 7541;
const NOT_FOUND_WORDS: &str = "Could not find file %1 to add to the play-list.";
const STOPPED: u32 = 7542;
const STOPPED_WORDS: &str = "Play-list has been stopped";
const STARTING: u32 = 7543;
const STARTING_WORDS: &str = "Starting play-list";
const PAUSED: u32 = 7544;
const PAUSED_WORDS: &str = "Play-list has been paused/restarted";
const DELETED: u32 = 7545;
const DELETED_WORDS: &str = "Specified song has been deleted from play-list";
const CLEARED: u32 = 7546;
const CLEARED_WORDS: &str = "All songs have been removed from the play-list";
const ORDERED: u32 = 7549;
const ORDERED_WORDS: &str = "Play-list has been sorted back to its original order.";
const SHUFFLED: u32 = 7550;
const SHUFFLED_WORDS: &str = "Play-list has been randomly shuffled";
const FILE_ADDED: u32 = 3190;
const FILE_ADDED_WORDS: &str = "File %1 caused %2 files to be added to the playlist.";
const TOTAL_ADDED: u32 = 3191;
const TOTAL_ADDED_WORDS: &str = "In total, %1 files were added to the playlist.";

/// The sub-words, by their string ids, with English for an installation
/// without them.
const WORDS: [(u32, &str); 9] = [
    (7532, "count"),
    (7533, "play"),
    (7534, "pause"),
    (7535, "stop"),
    (7536, "list"),
    (7537, "clear"),
    (7538, "add"),
    (7547, "shuffle"),
    (7548, "ordered"),
];

/// The most songs a list keeps: this client's own bound.
const LONGEST: usize = 4096;

/// What a typed `/mp3` asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// No word, or one it does not know: the format line.
    Format,
    Count,
    List,
    /// The list from its start, or song # (from 1).
    Play(Option<usize>),
    Pause,
    Stop,
    /// Song # (from 1), or every song.
    Clear(Option<usize>),
    /// The rest of the line.
    Add(String),
    Shuffle,
    Ordered,
}

/// An `/mp3` as typed, waiting for [`answers`], which knows the installation's
/// words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Typed(pub(crate) String);
ask!(Typed, Replaces, SessionEnds, AnyWorld);

/// `/mp3`.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    line.words("mp3")?;
    Some(line.ask(Typed(line.text.to_owned())))
}

impl Asked {
    /// The words after `/mp3` in a typed line, spelled out, if it is one;
    /// `word` gives the installation's word for a string id.
    pub(crate) fn typed(input: &str, word: &dyn Fn(u32, &str) -> String) -> Option<Self> {
        let rest = input.strip_prefix('/')?;
        let (name, rest) = rest
            .split_once(char::is_whitespace)
            .map_or((rest, ""), |(name, rest)| (name, rest.trim_start()));
        if !name.eq_ignore_ascii_case("mp3") {
            return None;
        }
        let (first, after) = rest
            .split_once(char::is_whitespace)
            .map_or((rest, ""), |(first, after)| (first, after.trim()));
        let Some(index) = WORDS
            .iter()
            .position(|&(id, english)| word(id, english).eq_ignore_ascii_case(first))
        else {
            return Some(Self::Format);
        };
        let number = || after.split_whitespace().next()?.parse::<usize>().ok();
        Some(match index {
            0 => Self::Count,
            1 => Self::Play(number()),
            2 => Self::Pause,
            3 => Self::Stop,
            4 => Self::List,
            5 => Self::Clear(number()),
            6 if !after.is_empty() => Self::Add(after.to_owned()),
            6 => Self::Format,
            7 => Self::Shuffle,
            _ => Self::Ordered,
        })
    }
}

/// Whether the list plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum State {
    #[default]
    Stopped,
    Playing,
    Paused,
}

/// The playlist: its songs in the order added, the order they play in, and
/// the one playing.
#[derive(Resource, Debug, Default)]
pub(crate) struct Playlist {
    songs: Vec<PathBuf>,
    /// Indices into `songs`, in playing order.
    order: Vec<usize>,
    /// The place in `order` of the current song.
    at: usize,
    state: State,
    /// Bumped whenever a different song should start.
    started: u64,
    /// Whether the order is shuffled: the window's Random box.
    random: bool,
    /// The window's Volume slider, from 0 to 1 of the music volume.
    volume: Volume01,
}

/// A volume from 0 to 1, full by default.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Volume01(f32);

impl Default for Volume01 {
    fn default() -> Self {
        Self(1.0)
    }
}

impl Playlist {
    pub(crate) fn len(&self) -> usize {
        self.songs.len()
    }

    pub(crate) const fn state(&self) -> State {
        self.state
    }

    /// Whether the list plays in a shuffled order.
    pub(crate) const fn random(&self) -> bool {
        self.random
    }

    /// The list's own volume, from 0 to 1 of the music volume.
    pub(crate) const fn volume(&self) -> f32 {
        self.volume.0
    }

    /// Sets the list's own volume, kept within 0 to 1.
    pub(crate) fn set_volume(&mut self, volume: f32) {
        self.volume = Volume01(volume.clamp(0.0, 1.0));
    }

    /// Moves to the previous song, the last from the first.
    pub(crate) fn back(&mut self) {
        if !self.order.is_empty() {
            self.at = (self.at + self.order.len() - 1) % self.order.len();
            self.started += 1;
        }
    }

    /// Removes the current song.
    pub(crate) fn remove_current(&mut self) -> bool {
        !self.order.is_empty() && self.remove(self.at + 1)
    }

    /// The current song, if the list has one.
    pub(crate) fn current(&self) -> Option<&Path> {
        self.order
            .get(self.at)
            .and_then(|&index| self.songs.get(index))
            .map(PathBuf::as_path)
    }

    /// The current song's file name, if the list has one.
    pub(crate) fn current_name(&self) -> Option<String> {
        self.current()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
    }

    /// The list as Save writes it, in the order added; None when empty
    /// (nothing is written).
    pub(crate) fn m3u(&self) -> Option<Vec<u8>> {
        if self.songs.is_empty() {
            return None;
        }
        let mut text = String::from("#EXTM3U\r\n");
        for song in &self.songs {
            let title = song
                .file_stem()
                .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
            for part in [
                "#EXTINF:-1,",
                &title,
                "\r\n",
                &song.display().to_string(),
                "\r\n",
            ] {
                text.push_str(part);
            }
        }
        Some(
            text.chars()
                .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
                .collect(),
        )
    }

    /// The songs' file names in playing order.
    pub(crate) fn names(&self) -> Vec<String> {
        self.order
            .iter()
            .filter_map(|&index| self.songs.get(index))
            .map(|path| {
                path.file_name()
                    .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
            })
            .collect()
    }

    /// Adds songs at the end, in playing order too; how many it took.
    pub(crate) fn add(&mut self, songs: impl IntoIterator<Item = PathBuf>) -> usize {
        let before = self.songs.len();
        for song in songs {
            if self.songs.len() >= LONGEST {
                break;
            }
            self.order.push(self.songs.len());
            self.songs.push(song);
        }
        self.songs.len() - before
    }

    /// Starts the list where it is, or at song `number` (from 1, in
    /// playing order); false when there is nothing to play.
    pub(crate) fn play(&mut self, number: Option<usize>) -> bool {
        if let Some(number) = number.filter(|n| (1..=self.order.len()).contains(n)) {
            self.at = number - 1;
        }
        if self.order.is_empty() {
            return false;
        }
        self.at = self.at.min(self.order.len() - 1);
        self.state = State::Playing;
        self.started += 1;
        true
    }

    /// Pauses a playing list, or resumes a paused one.
    pub(crate) fn pause(&mut self) {
        self.state = match self.state {
            State::Playing => State::Paused,
            State::Paused => State::Playing,
            State::Stopped => State::Stopped,
        };
    }

    pub(crate) fn stop(&mut self) {
        self.state = State::Stopped;
    }

    /// Moves to the next song, starting over after the last \[I\].
    pub(crate) fn next(&mut self) {
        if self.order.is_empty() {
            self.state = State::Stopped;
            return;
        }
        self.at = (self.at + 1) % self.order.len();
        self.started += 1;
    }

    /// Removes song `number` (from 1, in playing order); false for none.
    pub(crate) fn remove(&mut self, number: usize) -> bool {
        if !(1..=self.order.len()).contains(&number) {
            return false;
        }
        let place = number - 1;
        let song = self.order.remove(place);
        self.songs.remove(song);
        for index in &mut self.order {
            if *index > song {
                *index -= 1;
            }
        }
        if place == self.at {
            if self.order.is_empty() {
                self.state = State::Stopped;
            } else {
                self.at %= self.order.len();
                self.started += 1;
            }
        } else if place < self.at {
            self.at -= 1;
        }
        true
    }

    /// Stops and empties the list.
    pub(crate) fn clear(&mut self) {
        *self = Self {
            started: self.started + 1,
            ..Self::default()
        };
    }

    /// Plays the songs in a random order, `roll` choosing each.
    pub(crate) fn shuffle(&mut self, roll: &mut dyn FnMut(usize) -> usize) {
        self.random = true;
        let current = self.order.get(self.at).copied();
        for last in (1..self.order.len()).rev() {
            let other = roll(last + 1) % (last + 1);
            self.order.swap(last, other);
        }
        self.keep_place(current);
    }

    /// Plays the songs in the order added.
    pub(crate) fn ordered(&mut self) {
        self.random = false;
        let current = self.order.get(self.at).copied();
        self.order = (0..self.songs.len()).collect();
        self.keep_place(current);
    }

    fn keep_place(&mut self, current: Option<usize>) {
        if let Some(current) = current {
            self.at = self
                .order
                .iter()
                .position(|&index| index == current)
                .unwrap_or(0);
        }
    }
}

/// Whether the list holds the zone's music silent: while a song plays or
/// waits paused.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HoldsZoneMusic(pub(crate) bool);

/// The song that plays: its drop-down lists the playlist, in playing order.
#[derive(Clone, Copy, Debug)]
struct Song;

impl crate::skinned::Chooses for Song {
    fn listed(&self, _authored: &[String]) -> Vec<String> {
        Vec::new()
    }

    fn choices(&self, world: &mut World, _authored: &[String]) -> Option<Vec<String>> {
        Some(
            world
                .get_resource::<Playlist>()
                .map(Playlist::names)
                .unwrap_or_default(),
        )
    }

    /// Plays the song chosen.
    fn choose(&self, world: &mut World, index: usize, _choice: &str) {
        if let Some(mut list) = world.get_resource_mut::<Playlist>() {
            list.play(Some(index + 1));
        }
    }

    fn chosen(&self, world: &World, _drop_down: &crate::skinned::DropDown) -> Option<String> {
        world.get_resource::<Playlist>()?.current_name()
    }
}

/// Where the current song is and how long it lasts, for the window's
/// clock. The length is unknown for a file whose frames cannot be counted.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NowPlaying {
    pub(crate) position: std::time::Duration,
    pub(crate) length: Option<std::time::Duration>,
}

/// The window's song timer gauge (`SongTimer`, a click seeks, read
/// g25): its fill shows how far the song has played.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SongTimer;

/// Whether a skin piece is the song timer gauge, by its name.
pub(crate) fn is_song_timer(name: &str) -> bool {
    name.strip_prefix("MPW_").unwrap_or(name) == "SongTimer"
}

/// How far through the current song a click on the timer asked to go,
/// from 0 to 1, until the player seeks there.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct Seek(pub(crate) Option<f32>);

/// The share of the song played, from 0 to 1; none for a song whose length
/// is unknown.
pub(crate) fn played(now: NowPlaying) -> Option<f32> {
    let length = now.length.filter(|length| !length.is_zero())?;
    Some((now.position.as_secs_f32() / length.as_secs_f32()).clamp(0.0, 1.0))
}

/// Fills the song timer as far as the song has played, empty with none.
fn song_timer(
    list: Res<Playlist>,
    now: Res<NowPlaying>,
    mut fills: Query<(&crate::skinned::Shows, &mut Node)>,
) {
    let playing = list.state() != State::Stopped && list.current().is_some();
    let fraction = if playing {
        played(*now).unwrap_or(0.0)
    } else {
        0.0
    };
    let width = Val::Percent(fraction * 100.0);
    for (shows, mut node) in &mut fills {
        if *shows == crate::skinned::Shows::SongTime && node.width != width {
            node.width = width;
        }
    }
}

/// The song timers whose press changed.
type TimerPresses<'w, 's> = Query<
    'w,
    's,
    (
        &'static Interaction,
        &'static bevy::ui::RelativeCursorPosition,
    ),
    (With<SongTimer>, Changed<Interaction>),
>;

/// A press on the song timer asks to seek to where it landed.
fn timer_clicks(timers: TimerPresses, mut seek: ResMut<Seek>) {
    for (interaction, cursor) in &timers {
        if *interaction == Interaction::Pressed
            && let Some(at) = cursor.normalized
        {
            seek.0 = Some((at.x + 0.5).clamp(0.0, 1.0));
        }
    }
}

/// One of the window's four clock labels (`MPW_PositionMin`,
/// `MPW_PositionSec`, `MPW_DurationMin`, `MPW_DurationSec`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Clock {
    PositionMinutes,
    PositionSeconds,
    LengthMinutes,
    LengthSeconds,
}

impl Clock {
    /// The clock label a skin piece is, by its name.
    pub(crate) fn of(name: &str) -> Option<Self> {
        match name.strip_prefix("MPW_").unwrap_or(name) {
            "PositionMin" => Some(Self::PositionMinutes),
            "PositionSec" => Some(Self::PositionSeconds),
            "DurationMin" => Some(Self::LengthMinutes),
            "DurationSec" => Some(Self::LengthSeconds),
            _ => None,
        }
    }

    /// What it says: minutes as a number, seconds in two digits; nothing
    /// without a current song, or for a length that is unknown.
    pub(crate) fn words(self, now: Option<NowPlaying>) -> String {
        let Some(now) = now else {
            return String::new();
        };
        let time = match self {
            Self::PositionMinutes | Self::PositionSeconds => Some(now.position),
            Self::LengthMinutes | Self::LengthSeconds => now.length,
        };
        let Some(seconds) = time.map(|time| time.as_secs()) else {
            return String::new();
        };
        match self {
            Self::PositionMinutes | Self::LengthMinutes => (seconds / 60).to_string(),
            Self::PositionSeconds | Self::LengthSeconds => format!("{:02}", seconds % 60),
        }
    }
}

/// How long a song file plays: an MP3's frames counted from their headers,
/// or a WAV's data size over its byte rate.
pub(crate) fn song_length(bytes: &[u8]) -> Option<std::time::Duration> {
    if bytes.starts_with(b"RIFF") {
        wav_length(bytes)
    } else {
        mp3_length(bytes)
    }
}

fn wav_length(bytes: &[u8]) -> Option<std::time::Duration> {
    let word = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let mut at = 12;
    let mut byte_rate = None;
    while at + 8 <= bytes.len() {
        let size = word(at + 4)? as usize;
        match &bytes[at..at + 4] {
            b"fmt " => byte_rate = word(at + 16),
            b"data" => {
                let rate = byte_rate.filter(|rate| *rate > 0)?;
                let size = size.min(bytes.len().saturating_sub(at + 8));
                #[allow(clippy::cast_precision_loss)]
                return Some(std::time::Duration::from_secs_f64(
                    size as f64 / f64::from(rate),
                ));
            }
            _ => {}
        }
        at += 8 + size + size % 2;
    }
    None
}

/// The samples per second and per frame, and the frame's length in bytes,
/// of an MPEG audio frame header.
fn mp3_frame(header: [u8; 4]) -> Option<(u32, u32, usize)> {
    const RATES: [[u32; 3]; 3] = [
        [44_100, 48_000, 32_000],
        [22_050, 24_000, 16_000],
        [11_025, 12_000, 8_000],
    ];
    const BITRATES: [[u32; 15]; 5] = [
        [
            0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448,
        ],
        [
            0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384,
        ],
        [
            0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
        ],
        [
            0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256,
        ],
        [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
    ];
    let [sync, flags, rates, _] = header;
    if sync != 0xff || flags & 0xe0 != 0xe0 {
        return None;
    }
    // 0: MPEG-1, 1: MPEG-2, 2: MPEG-2.5.
    let version = match (flags >> 3) & 3 {
        3 => 0,
        2 => 1,
        0 => 2,
        _ => return None,
    };
    // 1: layer I, 2: layer II, 3: layer III.
    let layer = match (flags >> 1) & 3 {
        3 => 1,
        2 => 2,
        1 => 3,
        _ => return None,
    };
    let bitrate_index = usize::from(rates >> 4);
    let rate_index = usize::from((rates >> 2) & 3);
    if bitrate_index == 0 || bitrate_index == 15 || rate_index == 3 {
        return None;
    }
    let table = match (version, layer) {
        (0, layer) => layer - 1,
        (_, 1) => 3,
        _ => 4,
    };
    let bitrate = BITRATES[table][bitrate_index] * 1000;
    let rate = RATES[version][rate_index];
    let padding = u32::from((rates >> 1) & 1);
    let (samples, bytes) = match (layer, version) {
        (1, _) => (384, (12 * bitrate / rate + padding) * 4),
        (2, _) | (3, 0) => (1152, 144 * bitrate / rate + padding),
        _ => (576, 72 * bitrate / rate + padding),
    };
    Some((rate, samples, bytes as usize))
}

fn mp3_length(bytes: &[u8]) -> Option<std::time::Duration> {
    let mut at = 0;
    if bytes.starts_with(b"ID3") && bytes.len() >= 10 {
        let size = bytes[6..10]
            .iter()
            .fold(0_usize, |size, byte| (size << 7) | usize::from(byte & 0x7f));
        at = 10 + size + if bytes[5] & 0x10 != 0 { 10 } else { 0 };
    }
    let mut seconds = 0.0_f64;
    let mut frames = 0_u32;
    while at + 4 <= bytes.len() {
        let header = [bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]];
        match mp3_frame(header) {
            Some((rate, samples, length)) if length >= 4 => {
                seconds += f64::from(samples) / f64::from(rate);
                frames += 1;
                at += length;
            }
            _ => at += 1,
        }
    }
    (frames > 0).then(|| std::time::Duration::from_secs_f64(seconds))
}

/// Writes the window's clock.
fn clock(list: Res<Playlist>, now: Res<NowPlaying>, mut labels: Query<(&Clock, &mut Text)>) {
    let now = (list.state() != State::Stopped && list.current().is_some()).then_some(*now);
    for (part, mut text) in &mut labels {
        let words = part.words(now);
        if text.0 != words {
            text.0 = words;
        }
    }
}

/// Whether a file name matches a Windows file search pattern: `*` any
/// run, `?` any one character, letter case aside.
fn matches(pattern: &str, name: &str) -> bool {
    fn go(pattern: &[char], name: &[char]) -> bool {
        match pattern.split_first() {
            None => name.is_empty(),
            Some(('*', rest)) => (0..=name.len()).any(|skip| go(rest, &name[skip..])),
            Some(('?', rest)) => name.split_first().is_some_and(|(_, tail)| go(rest, tail)),
            Some((letter, rest)) => name.split_first().is_some_and(|(first, tail)| {
                first.to_lowercase().eq(letter.to_lowercase()) && go(rest, tail)
            }),
        }
    }
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    go(&pattern, &name)
}

/// Whether a file is a song this player plays.
fn playable(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("mp3") || extension.eq_ignore_ascii_case("wav")
        })
}

fn is_m3u(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("m3u"))
}

/// The files a typed path names, relative to `folder` where it is not
/// absolute, with any wildcards in its file name, in name order; a list
/// file adds the songs it names, relative to its own folder.
pub(crate) fn found(folder: &Path, typed: &str) -> Vec<PathBuf> {
    let typed = typed.trim().trim_matches('"');
    let path = folder.join(typed.replace('\\', std::path::MAIN_SEPARATOR_STR));
    let (Some(parent), Some(pattern)) = (path.parent(), path.file_name()) else {
        return Vec::new();
    };
    let pattern = pattern.to_string_lossy();
    let mut files: Vec<PathBuf> = if pattern.contains(['*', '?']) {
        std::fs::read_dir(parent)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|file| {
                file.is_file()
                    && file
                        .file_name()
                        .is_some_and(|name| matches(&pattern, &name.to_string_lossy()))
            })
            .collect()
    } else if path.is_file() {
        vec![path.clone()]
    } else {
        Vec::new()
    };
    files.sort();
    files
        .into_iter()
        .flat_map(|file| {
            if is_m3u(&file) {
                listed(&file)
            } else {
                vec![file]
            }
        })
        .filter(|file| playable(file))
        .collect()
}

/// Adds the files the window chose, and says so as the program does: a
/// line for each (3190, or 7541 for one that adds nothing), then the total
/// (3191). A name without an extension takes any (`.*`), so a typed bare
/// name finds its song. Each file is named as chosen, a whole path; that
/// the total shows when nothing was added is inferred.
fn added_lines(
    list: &mut Playlist,
    paths: &[PathBuf],
    messages: Option<&crate::hud::messages::Messages>,
) -> Vec<crate::chat::Said> {
    let mut lines = Vec::new();
    let mut total = 0;
    for path in paths {
        let mut typed = path.to_string_lossy().into_owned();
        if path.extension().is_none() {
            typed.push_str(".*");
        }
        let shown = path.display().to_string();
        let added = list.add(found(Path::new(""), &typed));
        total += added;
        lines.push(if added == 0 {
            said(messages, NOT_FOUND, &[shown], NOT_FOUND_WORDS)
        } else {
            said(
                messages,
                FILE_ADDED,
                &[shown, added.to_string()],
                FILE_ADDED_WORDS,
            )
        });
    }
    lines.push(said(
        messages,
        TOTAL_ADDED,
        &[total.to_string()],
        TOTAL_ADDED_WORDS,
    ));
    lines
}

/// The songs a `.m3u` names: one a line, `#` lines skipped.
fn listed(file: &Path) -> Vec<PathBuf> {
    let Ok(bytes) = std::fs::read(file) else {
        return Vec::new();
    };
    let text: String = bytes.iter().copied().map(char::from).collect();
    let folder = file.parent().unwrap_or(Path::new(""));
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| folder.join(line.replace('\\', std::path::MAIN_SEPARATOR_STR)))
        .filter(|song| song.is_file())
        .collect()
}

/// The voice playing the current song.
#[derive(Component)]
struct Voice {
    started: u64,
    length: Option<std::time::Duration>,
}

/// Shuffles the list with a seed from the clock.
fn shuffle(list: &mut Playlist) {
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |since| {
            u64::from(since.subsec_nanos()) ^ since.as_secs() | 1
        });
    list.shuffle(&mut |below| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        usize::try_from(seed % below as u64).unwrap_or(0)
    });
}

const WINDOW: WindowId = WindowId::MusicPlayer;

/// A button of the skin's Music Player window, by its screen ID.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[require(crate::skinned::Stands(control_stands))]
pub(crate) enum Control {
    Play,
    /// Pauses or resumes.
    Pause,
    Stop,
    /// The previous song.
    Back,
    /// The next song.
    Next,
    /// The Random box: shuffles, or returns to the order added, then plays.
    Random,
    /// Removes the current song.
    Delete,
    /// Opens the file window to add files.
    Add,
    /// Stops and empties the list.
    Clear,
    /// Opens the file window to save the list as `.m3u`.
    Save,
}

/// Its Random box is checked while the songs play in random order.
fn control_stands(world: &World, button: Entity) -> crate::skinned::Standing {
    let random = world
        .get_resource::<Playlist>()
        .is_some_and(Playlist::random);
    let on = world.get::<Control>(button) == Some(&Control::Random) && random;
    crate::skinned::Standing::on(on)
}

impl Control {
    pub(crate) fn of(id: &str) -> Option<Self> {
        Some(match id {
            "PlayButton" => Self::Play,
            "PauseButton" => Self::Pause,
            "StopButton" => Self::Stop,
            "BackButton" => Self::Back,
            "NextButton" => Self::Next,
            "RandomButton" => Self::Random,
            "DeleteButton" => Self::Delete,
            "AddButton" => Self::Add,
            "ClearButton" => Self::Clear,
            "SaveButton" => Self::Save,
            _ => return None,
        })
    }
}

/// The window's buttons, which say nothing in the chat (only `/mp3` does).
fn buttons(
    clicks: crate::clicks::Clicks<Control>,
    mut list: ResMut<Playlist>,
    mut files: ResMut<crate::file_window::FileWindow>,
) {
    // The file window, open for the player, holds its buttons.
    if files.serving() {
        return;
    }
    for control in clicks.iter() {
        match control {
            Control::Play => {
                list.play(None);
            }
            Control::Pause => list.pause(),
            Control::Stop => list.stop(),
            Control::Back => list.back(),
            Control::Next => list.next(),
            Control::Random => {
                if list.random() {
                    list.ordered();
                } else {
                    shuffle(&mut list);
                }
                list.play(None);
            }
            Control::Delete => {
                list.remove_current();
            }
            Control::Add => files.open(crate::file_window::Mode::Add),
            Control::Clear => list.clear(),
            Control::Save => files.open(crate::file_window::Mode::Save),
        }
    }
}

/// Adds the files the file window chose, or saves the list where it said.
fn chosen_files(
    mut files: ResMut<crate::file_window::FileWindow>,
    mut list: ResMut<Playlist>,
    mut chat: ResMut<crate::chat::ChatState>,
    messages: Option<Res<crate::hud::messages::Messages>>,
) {
    use crate::file_window::{Answer, Mode};
    match files.take_answer() {
        Some(Answer::Accepted(Mode::Add, paths)) => {
            for line in added_lines(&mut list, &paths, messages.as_deref()) {
                chat.history.push(crate::chat::system_line(line));
            }
        }
        Some(Answer::Accepted(Mode::Save, paths)) => {
            if let (Some(path), Some(bytes)) = (paths.first(), list.m3u()) {
                let path = path.with_extension("m3u");
                if let Err(error) = std::fs::write(&path, bytes) {
                    warn!(%error, path = %path.display(), "Music Player Save failed");
                }
            }
        }
        Some(Answer::Cancelled(_)) | None => {}
    }
}

/// A line by its string id, in the installation's words where it has
/// them, else in `words` with the arguments put in.
fn said(
    messages: Option<&crate::hud::messages::Messages>,
    id: u32,
    arguments: &[String],
    words: &str,
) -> crate::chat::Said {
    let fallback = arguments
        .iter()
        .enumerate()
        .fold(words.to_owned(), |text, (index, argument)| {
            text.replace(&format!("%{}", index + 1), argument)
        });
    messages.map_or_else(
        || crate::chat::Said::own(fallback.clone()),
        |messages| messages.said_or(id, arguments, &fallback),
    )
}

/// Answers a typed `/mp3`.
fn answers(
    (mut chat, mut asks): (ResMut<crate::chat::ChatState>, ResMut<Asks>),
    mut list: ResMut<Playlist>,
    settings: Res<crate::ViewerSettings>,
    messages: Option<Res<crate::hud::messages::Messages>>,
    (mut shown, mut stack): (ResMut<Shown>, ResMut<Stack>),
) {
    let Some(Typed(line)) = asks.take() else {
        return;
    };
    let messages = messages.as_deref();
    let word = |id: u32, english: &str| {
        messages
            .and_then(|messages| messages.formatted(id, &[]))
            .unwrap_or_else(|| english.to_owned())
    };
    let Some(asked) = Asked::typed(&line, &word) else {
        return;
    };
    let said = |id: u32, arguments: &[String], words: &str| said(messages, id, arguments, words);
    let mut lines = Vec::new();
    match asked {
        Asked::Format => {
            lines.push(said(FORMAT, &[], FORMAT_WORDS));
            // `/mp3` alone shows the window too.
            if line.trim().eq_ignore_ascii_case("/mp3") {
                shown.open(WINDOW);
                stack.raise(WINDOW);
            }
        }
        Asked::Count => lines.push(said(COUNT, &[list.len().to_string()], COUNT_WORDS)),
        Asked::List => {
            lines.push(said(COUNT, &[list.len().to_string()], COUNT_WORDS));
            for (index, name) in list.names().into_iter().enumerate() {
                // The program writes these itself, so its log keeps them.
                lines.push(crate::chat::Said::official(format!(
                    "{}: {name}",
                    index + 1
                )));
            }
        }
        Asked::Play(number) => {
            if list.play(number) {
                lines.push(said(STARTING, &[], STARTING_WORDS));
            }
        }
        Asked::Pause => {
            list.pause();
            lines.push(said(PAUSED, &[], PAUSED_WORDS));
        }
        Asked::Stop => {
            list.stop();
            lines.push(said(STOPPED, &[], STOPPED_WORDS));
        }
        Asked::Clear(Some(number)) => {
            if list.remove(number) {
                lines.push(said(DELETED, &[], DELETED_WORDS));
            }
        }
        Asked::Clear(None) => {
            list.clear();
            lines.push(said(CLEARED, &[], CLEARED_WORDS));
        }
        Asked::Add(typed) => {
            let folder = settings.0.eq_directory.clone().unwrap_or_default();
            let added = list.add(found(&folder, &typed));
            lines.push(if added == 0 {
                said(NOT_FOUND, &[typed], NOT_FOUND_WORDS)
            } else {
                said(ADDED, &[added.to_string()], ADDED_WORDS)
            });
        }
        Asked::Shuffle => {
            let mut seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |since| {
                    u64::from(since.subsec_nanos()) ^ since.as_secs() | 1
                });
            list.shuffle(&mut |below| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                usize::try_from(seed % below as u64).unwrap_or(0)
            });
            lines.push(said(SHUFFLED, &[], SHUFFLED_WORDS));
        }
        Asked::Ordered => {
            list.ordered();
            lines.push(said(ORDERED, &[], ORDERED_WORDS));
        }
    }
    for line in lines {
        chat.history.push(crate::chat::system_line(line));
    }
}

/// Plays the current song: starts its voice when a different song should
/// play, pauses and resumes it, and moves on when it ends. A file that
/// cannot be read or decoded is skipped.
fn play(
    mut commands: Commands,
    mut list: ResMut<Playlist>,
    mut holds: ResMut<HoldsZoneMusic>,
    sources: Option<ResMut<Assets<AudioSource>>>,
    (options, settings): (
        Res<crate::options::OptionsState>,
        Res<crate::ViewerSettings>,
    ),
    mut voices: Query<(Entity, &Voice, Option<&mut AudioSink>)>,
    (mut failed, mut now, mut seek): (Local<u32>, ResMut<NowPlaying>, ResMut<Seek>),
) {
    let seek_to = seek.0.take();
    let volume = if settings.0.no_sound {
        0.0
    } else {
        options.options.music_volume() * list.volume()
    };
    let mut live = None;
    for (entity, voice, sink) in &mut voices {
        if list.state() == State::Stopped || voice.started != list.started {
            commands.entity(entity).despawn();
            continue;
        }
        live = Some(entity);
        let playing = NowPlaying {
            position: sink
                .as_ref()
                .map_or_else(Default::default, |sink| sink.position()),
            length: voice.length,
        };
        now.set_if_neq(playing);
        if let Some(mut sink) = sink {
            if let (Some(fraction), Some(length)) = (seek_to, voice.length)
                && let Err(error) = sink.try_seek(length.mul_f32(fraction))
            {
                warn!(%error, "/mp3: the song cannot seek");
            }
            sink.set_volume(Volume::Linear(volume));
            match (list.state(), sink.is_paused()) {
                (State::Paused, false) => sink.pause(),
                (State::Playing, true) => sink.play(),
                _ => {}
            }
            if sink.empty() {
                commands.entity(entity).despawn();
                list.next();
                live = None;
            }
        }
    }
    holds.0 = list.state() != State::Stopped;
    if live.is_some() || list.state() != State::Playing {
        return;
    }
    let Some(path) = list.current().map(Path::to_path_buf) else {
        list.stop();
        return;
    };
    let Some(mut sources) = sources else {
        return;
    };
    if let Some(source) = crate::sounds::playable_file(&path) {
        *failed = 0;
        let length = song_length(&source.bytes);
        now.set_if_neq(NowPlaying {
            position: std::time::Duration::ZERO,
            length,
        });
        commands.spawn((
            Voice {
                started: list.started,
                length,
            },
            crate::sounds::output::Play(sources.add(source)),
            PlaybackSettings {
                mode: PlaybackMode::Once,
                volume: Volume::Linear(volume),
                ..PlaybackSettings::ONCE
            },
        ));
    } else {
        warn!("/mp3: {} cannot be played; skipped", path.display());
        *failed += 1;
        if *failed as usize >= list.len() {
            *failed = 0;
            list.stop();
        } else {
            list.next();
        }
    }
}

/// The slider of the list's own volume.
#[derive(Component, Clone, Copy)]
struct VolumeSlider;

/// Sets the list's own volume from a press on its slider, and puts the thumb
/// where the volume is.
fn slide_volume(
    mut playlist: ResMut<Playlist>,
    mut sliders: Query<&mut SkinSlider, With<VolumeSlider>>,
) {
    for mut slider in &mut sliders {
        if let Some(along) = slider.pressed() {
            playlist.set_volume(along);
        }
        SkinSlider::stand(&mut slider, playlist.volume());
    }
}

/// Registers the playlist.
pub(crate) fn install(app: &mut App) {
    app.init_resource::<Playlist>()
        .init_resource::<HoldsZoneMusic>()
        .init_resource::<NowPlaying>()
        .init_resource::<Seek>()
        .add_systems(
            Update,
            (answers, timer_clicks, play, clock, song_timer)
                .chain()
                .in_set(crate::Slot::Answers),
        )
        .add_systems(
            Update,
            (buttons, chosen_files).chain().in_set(crate::Slot::Buttons),
        )
        .add_systems(Update, slide_volume.in_set(crate::skinned::Slid));
}

/// How the Music Player binds its skin's buttons.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn gauge(&self, name: &str) -> Option<crate::skinned::Shows> {
        is_song_timer(name).then_some(crate::skinned::Shows::SongTime)
    }

    /// A click on the timer seeks the song to where it lands.
    fn gauge_frame(&self, name: &str, frame: &mut bevy::ecs::system::EntityCommands<'_>) {
        if is_song_timer(name) {
            frame.insert((
                Interaction::default(),
                bevy::ui::RelativeCursorPosition::default(),
                SongTimer,
            ));
        }
    }

    fn slider(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Sets> {
        (id == "Volume").then(|| crate::skinned::Sets::carries(VolumeSlider))
    }
    fn drop_down(
        &self,
        id: &str,
        _owner: crate::windows::WindowId,
    ) -> Option<crate::skinned::Choice> {
        matches!(id, "SongSelector" | "MPW_SongSelector").then(|| crate::skinned::choice(Song))
    }

    fn label(
        &self,
        name: &str,
        _owner: crate::windows::WindowId,
    ) -> Option<crate::skinned::Labelled> {
        Clock::of(name).map(|part| crate::skinned::Labelled::carries(part).first())
    }

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        Control::of(id).map(crate::skinned::Bound::carries)
    }
}

#[cfg(test)]
mod tests;
