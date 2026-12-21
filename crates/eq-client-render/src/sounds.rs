//! Sounds, from the installed client's own sound files
//! ([`eq_client_assets::sounds`]), played through Bevy's audio. Whatever hears
//! of an event asks [`Sounds::play`] for a file by its name, at a place in the
//! world or on the listener; nothing here sends anything.
//!
//! A file is read and test-decoded off the frame thread the first time it is
//! asked for, then kept while it fits [`BUDGET`]. One the decoder cannot read
//! is logged once and never played: Bevy's audio would end the app on it.
use bevy::{
    audio::{AudioSink, PlaybackMode, SpatialAudioSink, SpatialScale, Volume},
    prelude::*,
};
use eq_client_assets::sounds::{RaceSounds, SoundBank, SoundError, SoundFormat, SoundNumbers};
use rodio::Source;
use std::{
    collections::HashMap,
    io::Cursor,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use super::background::Background;
use crate::frame_trace::{SoundTrace, Trace};

mod combat;
mod doors;
pub(super) mod realism;
use realism::{Realism, SpatialSound};

/// The most bytes of sound files kept between plays; past it the least
/// recently played are let go, and read again when next asked for.
const BUDGET: usize = 32 * 1024 * 1024;
/// How long, in seconds, a sound may wait for its file before it is too late
/// to play.
const STALE: f32 = 0.5;
/// Named MP3 cues may wait for the initial bank scan and decoder setup.
/// This wait, the two MP3 voices and the 300 second cut-off are the client's
/// own bounds (inferred, recording checklist 6.398).
const MP3_STALE: f32 = 8.0;
/// The most sounds playing at once; past it a new one is not started
/// (inferred, item 6.257).
const VOICES: usize = 32;
const MP3_VOICES: usize = 2;
const REQUESTS: usize = 64;
const READS: usize = 2;
const CACHE_ENTRIES: usize = 2048;
/// Bound long or unmeasurable MP3 cues independently of decoder metadata.
const MAX_MP3_SECONDS: f32 = 300.0;
/// How far from the listener, in world units, a sound plays at its full
/// volume; past it, it falls off with the square of the distance (inferred,
/// item 6.257).
const FULL_VOLUME: f32 = 20.0;
/// How far from the listener, in world units, a sound is still played
/// (inferred, item 6.257).
const FARTHEST: f32 = 200.0;
/// The distance, in world units, between the listener's ears.
const EAR_GAP: f32 = 4.0;
/// How long a new sound may wait for Bevy to attach a playback sink.
const SILENT: f32 = 1.0;
/// How long, in seconds, a sound whose length its file does not say is
/// taken to play.
const UNKNOWN_LENGTH: f32 = 30.0;

/// The installation's sound files, those read so far, and the sounds asked
/// for this frame.
#[derive(Resource)]
pub(super) struct Sounds {
    /// The installation, once its sounds are asked for.
    directory: Option<PathBuf>,
    timing: Option<SoundTrace>,
    /// The bank's opening, under way.
    open: Background<Option<(SoundBank, SoundNumbers, RaceSounds)>>,
    /// The bank, once open; None while opening, or when this client has no
    /// sound files checked or they could not be read.
    bank: Option<Arc<Mutex<SoundBank>>>,
    /// Each sound's file name by its number; empty until the bank is open.
    numbers: SoundNumbers,
    combat: combat::CombatSounds,
    switches: doors::Switches,
    /// Each file asked for, by its lower-cased name.
    clips: HashMap<String, Clip>,
    /// The bytes of the files kept ready.
    kept: usize,
    /// Counts plays, so the least recently played file is known.
    plays: u64,
    /// The sounds asked for and not yet started.
    asked: Vec<Asked>,
    /// Invalidates playing voices without flushing installation-wide assets.
    generation: u64,
    /// How loud sounds play, from 0 for silent to 1 for as loud as the file.
    pub(super) volume: f32,
    pub(super) realism: Realism,
    /// Whether there is no audio output to play on, as found when a sound
    /// never started; nothing more is asked for then.
    no_output: bool,
}

impl Default for Sounds {
    fn default() -> Self {
        Self {
            directory: None,
            timing: None,
            open: Background::default(),
            bank: None,
            numbers: SoundNumbers::default(),
            combat: combat::CombatSounds::default(),
            switches: doors::Switches::default(),
            clips: HashMap::new(),
            kept: 0,
            plays: 0,
            asked: Vec::new(),
            generation: 0,
            volume: 1.0,
            realism: Realism::default(),
            no_output: false,
        }
    }
}

/// One file asked for.
enum Clip {
    /// Being read and test-decoded off the frame thread.
    Reading(Background<Read>),
    /// Ready to play.
    Ready {
        source: Handle<AudioSource>,
        bytes: usize,
        /// How long it plays, in seconds.
        seconds: f32,
        /// The play count when it last played.
        played: u64,
    },
    /// Not in the bank, or unreadable (logged once); kept as such for the
    /// installation's life, which has a few thousand names at most.
    Missing,
}

/// A file's read: its source and how long it plays, None when the bank has
/// no such file, or why it cannot be played.
type Read = Result<Option<(AudioSource, f32)>, String>;

/// A sound asked for.
struct Asked {
    name: String,
    /// Where in the world it sounds; None for on the listener.
    at: Option<Vec3>,
    acoustics: Acoustics,
    /// When it was first looked at, in seconds since the app started.
    when: Option<f32>,
}

#[derive(Clone, Copy)]
struct Acoustics {
    near: f32,
    far: f32,
    gain: f32,
}

impl Default for Acoustics {
    fn default() -> Self {
        Self {
            near: FULL_VOLUME,
            far: FARTHEST,
            gain: 1.0,
        }
    }
}

impl Asked {
    fn expired(&mut self, now: f32) -> bool {
        let when = *self.when.get_or_insert(now);
        let wait = if self.at.is_none() && is_mp3(&self.name) {
            MP3_STALE
        } else {
            STALE
        };
        now - when > wait
    }
}

fn is_mp3(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("mp3"))
}

impl Sounds {
    /// Asks for a sound file to play once, by its name, at a place in the
    /// world or, with None, on the listener. It plays as soon as its file is
    /// read, or not at all if that takes too long.
    pub(super) fn play(&mut self, name: &str, at: Option<Vec3>) {
        self.play_at(name, at, Acoustics::default());
    }

    fn play_at(&mut self, name: &str, at: Option<Vec3>, acoustics: Acoustics) {
        let opening_mp3 = self.open.pending(Some(0)) && at.is_none() && is_mp3(name);
        if (self.bank.is_some() || opening_mp3)
            && self.volume > 0.0
            && !self.no_output
            && (1..=255).contains(&name.len())
            && self.asked.len() < REQUESTS
        {
            self.asked.push(Asked {
                name: name.to_ascii_lowercase(),
                at,
                acoustics,
                when: None,
            });
        }
    }

    /// Drop queued cues and stop voices from the previous view.
    pub(super) fn reset(&mut self) {
        self.switches = doors::Switches::default();
        self.asked.clear();
        self.generation = self.generation.wrapping_add(1);
    }

    /// Asks for a sound by its number in the installation's numbers file, as
    /// [`Sounds::play`] asks by name; a number that names no file is not
    /// heard.
    pub(super) fn play_number(&mut self, number: u32, at: Option<Vec3>) {
        if let Some(name) = self.numbers.name(number).map(str::to_owned) {
            self.play(&name, at);
        }
    }

    /// Asks for a sound the server names for the player alone, on the
    /// listener: a file by its file name, any folder a quest put before it
    /// dropped, or a number in the numbers file. An empty name is not heard.
    pub(super) fn play_cue(&mut self, cue: &eq_client_core::effects::Cue) {
        use eq_client_core::effects::Cue;
        match cue {
            Cue::File(name) => {
                let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
                if !file.is_empty() {
                    self.play(file, None);
                }
            }
            Cue::Number(number) => self.play_number(u32::from(*number), None),
        }
    }

    /// Each sound's file name by its number, as the installation's numbers
    /// file gives them; empty until the bank is open.
    pub(super) const fn numbers(&self) -> &SoundNumbers {
        &self.numbers
    }

    /// A sound file ready to play on another voice than a cue's, such as a
    /// zone's emitter (`super::zone_audio`); None while it is read, when it
    /// cannot be, or when no bank is open. It is read off the frame, only
    /// while no cue waits for a read and a read slot is free, so a cue never
    /// waits behind it (reviewer M1). Once the cache holds
    /// `CACHE_ENTRIES` files no new file is read here: an emitter then
    /// waits until a cue's play evicts the least recently played, which
    /// keeps the cues' own cache rule the only one.
    pub(super) fn source(&mut self, name: &str) -> Option<Handle<AudioSource>> {
        let key = name.to_ascii_lowercase();
        if let Some(Clip::Ready { source, played, .. }) = self.clips.get_mut(&key) {
            self.plays += 1;
            *played = self.plays;
            return Some(source.clone());
        }
        let bank = self.bank.clone()?;
        let reading = self
            .clips
            .values()
            .filter(|clip| matches!(clip, Clip::Reading(_)))
            .count();
        if !self.clips.contains_key(&key)
            && self.asked.is_empty()
            && reading < READS
            && self.clips.len() < CACHE_ENTRIES
            && !self.no_output
        {
            let mut job = Background::default();
            let file = key.clone();
            let timing = self.timing.clone();
            job.start(0, move || read(&bank, &file, timing.as_ref()));
            self.clips.insert(key, Clip::Reading(job));
        }
        None
    }

    /// Collect completed reads and count the jobs still using read slots.
    fn poll_reads(&mut self, sources: &mut Assets<AudioSource>) -> usize {
        let mut ready = 0;
        let mut reading = 0;
        for clip in self.clips.values_mut() {
            let Clip::Reading(job) = clip else { continue };
            let Some(result) = job.poll(Some(0)) else {
                reading += 1;
                continue;
            };
            *clip = match result {
                Ok(Some((source, seconds))) => {
                    let bytes = source.bytes.len();
                    ready += bytes;
                    Clip::Ready {
                        bytes,
                        seconds,
                        source: sources.add(source),
                        played: 0,
                    }
                }
                Ok(None) => Clip::Missing,
                Err(error) => {
                    warn!("a sound will not play: {error}");
                    Clip::Missing
                }
            };
        }
        self.kept += ready;
        reading
    }

    /// Lets go of the least recently played files until those kept fit the
    /// budget. A sound playing keeps its own hold on its file.
    fn trim(&mut self) {
        while self.kept > BUDGET || self.clips.len() >= CACHE_ENTRIES {
            let oldest = self
                .clips
                .iter()
                .filter_map(|(name, clip)| match clip {
                    Clip::Ready { played, .. } => Some((true, *played, name)),
                    Clip::Missing if self.clips.len() >= CACHE_ENTRIES => Some((false, 0, name)),
                    Clip::Reading(_) | Clip::Missing => None,
                })
                .min();
            let Some((_, _, name)) = oldest else { break };
            let name = name.clone();
            if let Some(Clip::Ready { bytes, .. }) = self.clips.remove(&name) {
                self.kept -= bytes;
            }
        }
    }
}

/// Opens the installation's sound files off the frame thread, once.
pub(super) fn load(
    settings: Res<super::ViewerSettings>,
    mut sounds: ResMut<Sounds>,
    trace: Option<Res<Trace>>,
) {
    let config = &settings.0;
    if sounds.directory.is_none() {
        sounds.timing = trace.map(|trace| trace.sounds.clone());
        let Some(directory) = config.eq_directory.clone() else {
            return;
        };
        if let Some(files) = config.installed_client.sound_files() {
            let titanium = crate::generations::installed(config.installed_client).race_sounds;
            let path = directory.clone();
            sounds
                .open
                .start(0, move || match SoundBank::open(&path, files) {
                    Ok(bank) => {
                        // Without the numbers, sounds named by number are
                        // not heard; those named by file still are.
                        let numbers = SoundNumbers::read(&path, files).unwrap_or_else(|error| {
                            warn!("sounds named by number are off: {error}");
                            SoundNumbers::default()
                        });
                        let races = if titanium {
                            RaceSounds::read(&path).unwrap_or_else(|error| {
                                warn!("race-specific sounds unavailable: {error}");
                                RaceSounds::default()
                            })
                        } else {
                            RaceSounds::default()
                        };
                        Some((bank, numbers, races))
                    }
                    Err(error) => {
                        warn!("sounds are off: {error}");
                        None
                    }
                });
        }
        sounds.directory = Some(directory);
    }
    if let Some(Some((bank, numbers, races))) = sounds.open.poll(Some(0)) {
        info!(files = bank.len(), numbered = numbers.len(), "Sound files");
        sounds.bank = Some(Arc::new(Mutex::new(bank)));
        sounds.numbers = numbers;
        sounds.combat.races = races;
    }
}

/// Reads a file from the bank and checks that the decoder Bevy's audio uses
/// can start on it; the file's bytes and how long it plays, None when the
/// bank has no such file.
fn read(bank: &Mutex<SoundBank>, name: &str, timing: Option<&SoundTrace>) -> Read {
    use std::time::Instant;
    let Some(timing) = timing else {
        let bytes = eq_client_core::locks::lock(bank).read(name);
        return decoded(bytes, name);
    };
    let start = Instant::now();
    let mut guard = eq_client_core::locks::lock(bank);
    let locked = Instant::now();
    let bytes = guard.read(name);
    drop(guard);
    let loaded = Instant::now();
    let attempted = matches!(bytes, Ok(Some(_)));
    let result = decoded(bytes, name);
    timing.record(
        locked - start,
        loaded - locked,
        attempted.then(|| loaded.elapsed()),
    );
    result
}

fn decoded(
    result: Result<Option<eq_client_assets::sounds::Sound>, SoundError>,
    name: &str,
) -> Read {
    let sound = result.map_err(|error| error.to_string())?;
    let Some(sound) = sound else {
        return Ok(None);
    };
    let wav_seconds = sound.seconds();
    let source = AudioSource {
        bytes: sound.bytes.into(),
    };
    let seconds = match sound.format {
        SoundFormat::Wav(format) => {
            decoder(&source).map_err(|error| {
                format!(
                    "{name} cannot be decoded (format {}, {} channels, {} Hz, {} bits): {error}",
                    format.code, format.channels, format.rate, format.bits
                )
            })?;
            wav_seconds.unwrap_or(UNKNOWN_LENGTH)
        }
        SoundFormat::Mp3 => mp3_seconds(&source)
            .map_err(|error| format!("{name} cannot be decoded as MP3: {error}"))?,
    };
    Ok(Some((source, seconds)))
}

/// Whether the decoder Bevy's audio builds for a source can start on these
/// bytes, built the same way; Bevy's audio ends the app on one it cannot.
fn decoder(
    source: &AudioSource,
) -> Result<rodio::Decoder<Cursor<AudioSource>>, rodio::decoder::DecoderError> {
    rodio::Decoder::builder()
        .with_byte_len(source.bytes.len() as u64)
        .with_data(Cursor::new(source.clone()))
        .build()
}

/// A song file the music player can hand to Bevy's audio: an MP3 or a WAV
/// whose decoder starts; None for any other, and for a file that cannot be
/// read.
pub(crate) fn playable_file(path: &std::path::Path) -> Option<AudioSource> {
    let source = AudioSource {
        bytes: std::fs::read(path).ok()?.into(),
    };
    let wav = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("wav"));
    let decodes = if wav {
        source.bytes.starts_with(b"RIFF") && decoder(&source).is_ok()
    } else {
        mp3_seconds(&source).is_ok()
    };
    decodes.then_some(source)
}

pub(super) fn mp3_seconds(source: &AudioSource) -> Result<f32, rodio::decoder::DecoderError> {
    use rodio::decoder::DecoderError::UnrecognizedFormat;
    // With the enabled decoders, a RIFF WAVE would otherwise pass autodetection.
    if source.bytes.starts_with(b"RIFF") {
        return Err(UnrecognizedFormat);
    }
    let mut decoded = decoder(source)?;
    decoded.next().ok_or(UnrecognizedFormat)?;
    Ok(decoded
        .total_duration()
        .map_or(MAX_MP3_SECONDS, |duration| {
            duration.as_secs_f32().min(MAX_MP3_SECONDS)
        }))
}

/// Marks a sound this module started, with when it should have finished, in
/// seconds since the app started.
#[derive(Component)]
pub(super) struct Playing {
    generation: u64,
    mp3: bool,
    started_by: f32,
    until: f32,
}

/// Starts the sounds asked for whose files are ready, reads those not yet
/// read, and lets go of those waiting too long.
pub(super) fn update(
    mut commands: Commands,
    time: Res<Time<bevy::time::Real>>,
    mut sounds: ResMut<Sounds>,
    (options, viewer): (
        Res<super::options::OptionsState>,
        Option<Res<super::ViewerSettings>>,
    ),
    (mut sources, mut spatial_sources): (
        ResMut<Assets<AudioSource>>,
        Option<ResMut<Assets<SpatialSound>>>,
    ),
    playing: PlayingVoices,
    listener: Query<&GlobalTransform, With<SpatialListener>>,
) {
    // An installation's nosound.txt silences it all (read R49-7 c).
    sounds.volume = if viewer.is_some_and(|viewer| viewer.0.no_sound) {
        0.0
    } else {
        options.options.sound_volume()
    };
    sounds
        .realism
        .set(eq_client_core::options::Level::SoundRealism.fraction(options.options.sound_realism));
    let now = time.elapsed_secs();
    let Some(bank) = sounds.bank.clone() else {
        if sounds.open.pending(Some(0)) {
            sounds.asked.retain_mut(|asked| !asked.expired(now));
        } else {
            sounds.asked.clear();
        }
        return;
    };
    let sounds = &mut *sounds;
    let mut reading = sounds.poll_reads(&mut sources);
    let ears = listener.iter().next().map(GlobalTransform::translation);
    let (mut voices, mut mp3_voices) = reap_voices(&mut commands, sounds, &playing, now);
    if sounds.no_output {
        sounds.asked.clear();
    }
    let asked = std::mem::take(&mut sounds.asked);
    for mut asked in asked {
        if asked.expired(now) {
            continue;
        }
        // A sound too far away, or with no listener to hear it, is not heard.
        if let Some(at) = asked.at
            && ears.is_none_or(|ears| ears.distance(at) > asked.acoustics.far)
        {
            continue;
        }
        let can_read = reading < READS && sounds.clips.len() < CACHE_ENTRIES;
        match sounds.clips.get_mut(&asked.name) {
            Some(Clip::Ready {
                source,
                played,
                seconds,
                ..
            }) => {
                let mp3 = is_mp3(&asked.name);
                if voices >= VOICES || (mp3 && mp3_voices >= MP3_VOICES) {
                    continue;
                }
                sounds.plays += 1;
                *played = sounds.plays;
                voices += 1;
                mp3_voices += usize::from(mp3);
                let mut voice = commands.spawn((
                    Playing {
                        generation: sounds.generation,
                        mp3,
                        started_by: now + SILENT,
                        until: now + *seconds + SILENT,
                    },
                    settings(asked.at.is_some(), sounds.volume, asked.acoustics),
                    Transform::from_translation(asked.at.unwrap_or_default()),
                ));
                if asked.at.is_none()
                    || !sounds.realism.attach(
                        &mut voice,
                        sources.get(&*source),
                        spatial_sources.as_deref_mut(),
                        false,
                    )
                {
                    voice.insert(AudioPlayer(source.clone()));
                }
            }
            Some(Clip::Missing) => {}
            Some(Clip::Reading(_)) => sounds.asked.push(asked),
            None if !can_read => {
                sounds.asked.push(asked);
            }
            None => {
                let mut job = Background::default();
                let bank = Arc::clone(&bank);
                let name = asked.name.clone();
                let timing = sounds.timing.clone();
                job.start(0, move || read(&bank, &name, timing.as_ref()));
                reading += 1;
                sounds.clips.insert(asked.name.clone(), Clip::Reading(job));
                sounds.asked.push(asked);
            }
        }
    }
    sounds.trim();
}

type PlayingVoices<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Playing,
        Has<AudioSink>,
        Has<SpatialAudioSink>,
    ),
>;

/// Retire obsolete or finished voices and count the ones still using the mixer.
fn reap_voices(
    commands: &mut Commands,
    sounds: &mut Sounds,
    playing: &PlayingVoices,
    now: f32,
) -> (usize, usize) {
    let mut voices = 0;
    let mut mp3_voices = 0;
    for (entity, sound, started, started_spatial) in playing {
        let no_sink = !(started || started_spatial);
        if sound.generation != sounds.generation {
            commands.entity(entity).try_despawn();
        } else if no_sink && now > sound.started_by {
            commands.entity(entity).try_despawn();
            if !sounds.no_output {
                warn!("Sounds are off: there is no audio output to play them on.");
                sounds.no_output = true;
            }
        } else if now > sound.until {
            commands.entity(entity).try_despawn();
        } else {
            voices += 1;
            mp3_voices += usize::from(sound.mp3);
        }
    }
    (voices, mp3_voices)
}

/// How a sound plays: once, gone when done, at the volume chosen, and placed
/// in the world when it has a place.
fn settings(spatial: bool, volume: f32, acoustics: Acoustics) -> PlaybackSettings {
    PlaybackSettings {
        mode: PlaybackMode::Despawn,
        volume: Volume::Linear(volume * acoustics.gain),
        spatial,
        spatial_scale: Some(SpatialScale::new(1.0 / acoustics.near)),
        ..PlaybackSettings::ONCE
    }
}

/// What the camera hears with: sounds pan as the camera turns (inferred,
/// item 6.258).
pub(super) fn listener() -> SpatialListener {
    SpatialListener::new(EAR_GAP)
}

/// Registers the sounds: they load after the spell effects as the world is
/// received, and play between the spell effects and the zone's audio.
pub(crate) struct SoundsPlugin;

impl Plugin for SoundsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            load.after(crate::spell_effects::load)
                .in_set(crate::Stage::Receive),
        )
        .add_systems(
            Update,
            (doors::tick, update, combat::ambient::update)
                .chain()
                .after(crate::spell_effects::actor::update)
                .before(crate::zone_audio::update)
                .in_set(crate::Stage::Present),
        );
    }
}

#[cfg(test)]
mod tests;
