//! The one place that owns the sound output. Every voice the client starts,
//! music or effect, is a [`Play`] beside its [`PlaybackSettings`].
//!
//! Bevy opens the default device once and stays with it, so a headset pulled
//! out, or a monitor asleep with its speakers, left the client silent until it
//! was started again. Here the voices play into one mixer that outlives every
//! device. A thread connects the mixer to the default device, and to the new
//! one when that device goes away or the default changes. While there is no
//! device the thread plays the mixer to nobody at the usual pace, so voices
//! still end, and what goes on is where it would have been.
use bevy::{
    audio::{
        AudioSink, AudioSinkPlayback, Decodable, PlaybackMode, SpatialAudioSink, SpatialListener,
    },
    prelude::*,
};
use rodio::{
    ChannelCount, DeviceSinkBuilder, DeviceSinkError, MixerDeviceSink, Player, Sample, SampleRate,
    Source, SpatialPlayer,
    cpal::{
        self, StreamError,
        traits::{DeviceTrait, HostTrait},
    },
    mixer::{Mixer, MixerSource, mixer},
};
use std::{
    num::NonZero,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;

const STEREO: ChannelCount = NonZero::new(2).unwrap();
/// The mixer's rate when no device says its own as the client starts.
const USUAL_RATE: SampleRate = NonZero::new(48_000).unwrap();
/// How often the output thread wakes: a lost device is noticed, and the mixer
/// played to nobody, this often.
const TICK: Duration = Duration::from_millis(50);
/// How often the default device is looked up. The first wait after a failure
/// is twice as long.
const LOOK: Duration = Duration::from_secs(2);
/// The longest wait between two attempts while none succeeds. A change of the
/// default device ends the wait.
const LONGEST_WAIT: Duration = Duration::from_secs(60);
/// How long a device plays before its loss is no sign of a broken one.
const SETTLED: Duration = Duration::from_secs(10);
/// The most that is played to nobody at once, as after the PC slept.
const LONGEST_GAP: Duration = Duration::from_secs(1);

/// A sound to play as its [`PlaybackSettings`] say: the mode, the volume and
/// the place. It has an [`AudioSink`], or a [`SpatialAudioSink`] when it has a
/// place, once it is playing. Bevy's own `AudioPlayer` plays nothing here.
#[derive(Component)]
#[require(PlaybackSettings)]
pub(crate) struct Play<T: Asset>(pub(crate) Handle<T>);

/// What the voices play into. Dropping it ends the output thread.
#[derive(Resource)]
struct Output {
    mixer: Mixer,
    _open: Mutex<Sender<()>>,
}

/// Plays every [`Play`], in place of Bevy's own audio plugin. An app without
/// it, such as a test's hidden one, plays nothing and opens no device.
pub(crate) struct OutputPlugin;

impl Plugin for OutputPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(test)]
        tests::keep_the_devices();
        app.init_asset::<AudioSource>()
            .init_asset::<super::SpatialSound>()
            .init_asset::<crate::zone_audio::MidiMusic>();
        let (mixer, sound) = mixer(STEREO, usual_rate());
        let (open, closed) = channel();
        let thread = std::thread::Builder::new()
            .name("sound output".into())
            .spawn(move || run(Keeper::new(DefaultDevice, sound, Instant::now()), &closed));
        if let Err(error) = thread {
            warn!(%error, "Sounds are off: their thread did not start");
            return;
        }
        app.insert_resource(Output {
            mixer,
            _open: Mutex::new(open),
        })
        .add_systems(
            PostUpdate,
            (
                finish,
                start::<AudioSource>,
                start::<super::SpatialSound>,
                start::<crate::zone_audio::MidiMusic>,
                place,
            )
                .chain()
                .after(TransformSystems::Propagate),
        );
    }
}

/// The rate of the default device as the client starts, which spares its
/// sounds a second conversion.
fn usual_rate() -> SampleRate {
    cpal::default_host()
        .default_output_device()
        .and_then(|device| device.default_output_config().ok())
        .and_then(|config| NonZero::new(config.sample_rate()))
        .unwrap_or(USUAL_RATE)
}

/// Where a spatial voice and the listener's ears are, in the voice's scale.
fn hearing(
    voice: &GlobalTransform,
    settings: &PlaybackSettings,
    listener: Option<(&GlobalTransform, &SpatialListener)>,
) -> [[f32; 3]; 3] {
    let scale = settings.spatial_scale.unwrap_or_default().0;
    let [left, right] = listener.map_or_else(
        || {
            let ears = SpatialListener::default();
            [ears.left_ear_offset, ears.right_ear_offset]
        },
        |(head, ears)| {
            [ears.left_ear_offset, ears.right_ear_offset].map(|ear| head.transform_point(ear))
        },
    );
    [voice.translation(), left, right].map(|point| (point * scale).to_array())
}

type Waiting<'w, 's, T> = Query<
    'w,
    's,
    (
        Entity,
        &'static Play<T>,
        &'static PlaybackSettings,
        Option<&'static GlobalTransform>,
    ),
    (Without<AudioSink>, Without<SpatialAudioSink>),
>;

/// Starts the voices whose sound has loaded.
fn start<T: Asset + Decodable>(
    mut commands: Commands,
    output: Res<Output>,
    sources: Res<Assets<T>>,
    waiting: Waiting<T>,
    listener: Query<(&GlobalTransform, &SpatialListener)>,
) {
    for (entity, play, settings, at) in &waiting {
        let Some(source) = sources.get(&play.0) else {
            continue;
        };
        let sound = source.decoder();
        let looping = matches!(settings.mode, PlaybackMode::Loop);
        let volume = settings.volume.to_linear();
        if settings.spatial {
            let at = at.copied().unwrap_or_default();
            let [at, left, right] = hearing(&at, settings, listener.iter().next());
            let player = SpatialPlayer::connect_new(&output.mixer, at, left, right);
            player.set_volume(volume);
            if looping {
                player.append(sound.repeat_infinite());
            } else {
                player.append(sound);
            }
            commands
                .entity(entity)
                .insert(SpatialAudioSink::new(player));
        } else {
            let player = Player::connect_new(&output.mixer);
            player.set_volume(volume);
            if looping {
                player.append(sound.repeat_infinite());
            } else {
                player.append(sound);
            }
            commands.entity(entity).insert(AudioSink::new(player));
        }
    }
}

/// Moves the spatial voices and the ears that hear them.
fn place(
    voices: Query<(&GlobalTransform, &PlaybackSettings, &SpatialAudioSink)>,
    listener: Query<(&GlobalTransform, &SpatialListener)>,
) {
    let listener = listener.iter().next();
    for (at, settings, sink) in &voices {
        let [at, left, right] = hearing(at, settings, listener);
        sink.set_emitter_position(at.into());
        sink.set_ears_position(left.into(), right.into());
    }
}

/// Lets go of the voices that end with their sound.
fn finish(
    mut commands: Commands,
    voices: Query<(
        Entity,
        &PlaybackSettings,
        Option<&AudioSink>,
        Option<&SpatialAudioSink>,
    )>,
) {
    for (entity, settings, sink, spatial) in &voices {
        let over = sink.is_some_and(AudioSinkPlayback::empty)
            || spatial.is_some_and(AudioSinkPlayback::empty);
        if over && matches!(settings.mode, PlaybackMode::Despawn) {
            commands.entity(entity).try_despawn();
        }
    }
}

/// The mixer as one device plays it. It takes whole frames, so the device
/// after this one starts on a left sample again, and it never ends.
struct Tap {
    sound: Arc<Mutex<MixerSource>>,
    rate: SampleRate,
    right: Option<Sample>,
}

impl Iterator for Tap {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if let Some(right) = self.right.take() {
            return Some(right);
        }
        let mut sound = self.sound.lock().unwrap_or_else(PoisonError::into_inner);
        let left = sound.next().unwrap_or_default();
        self.right = Some(sound.next().unwrap_or_default());
        Some(left)
    }
}

impl Source for Tap {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        STEREO
    }

    fn sample_rate(&self) -> SampleRate {
        self.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// The devices of the PC, or a test's.
trait Devices {
    type Id: PartialEq;
    /// An open device. Dropping it closes it.
    type Stream;

    fn default_id(&self) -> Option<Self::Id>;

    /// Opens the default device, or another when that one does not open, and
    /// sets `lost` once it no longer plays.
    fn open(
        &self,
        tap: impl Fn() -> Tap,
        lost: &Arc<AtomicBool>,
    ) -> Result<Self::Stream, DeviceSinkError>;
}

struct DefaultDevice;

impl Devices for DefaultDevice {
    type Id = cpal::DeviceId;
    type Stream = MixerDeviceSink;

    fn default_id(&self) -> Option<cpal::DeviceId> {
        cpal::default_host().default_output_device()?.id().ok()
    }

    fn open(
        &self,
        tap: impl Fn() -> Tap,
        lost: &Arc<AtomicBool>,
    ) -> Result<MixerDeviceSink, DeviceSinkError> {
        let open = |device| {
            let lost = Arc::clone(lost);
            let mut stream = DeviceSinkBuilder::from_device(device)?
                .with_error_callback(move |error| match error {
                    // The device plays on after a gap.
                    StreamError::BufferUnderrun => debug!("The sound output ran dry"),
                    // Some systems repeat an error until the device is closed.
                    error => {
                        if !lost.swap(true, Ordering::Relaxed) {
                            warn!(%error, "The sound output stopped");
                        }
                    }
                })
                .open_sink_or_fallback()?;
            stream.log_on_drop(false);
            stream.mixer().add(tap());
            Ok(stream)
        };
        let host = cpal::default_host();
        let error = match host.default_output_device().map(open) {
            Some(Ok(stream)) => return Ok(stream),
            Some(Err(error)) => error,
            None => return Err(DeviceSinkError::NoDevice),
        };
        host.output_devices()
            .into_iter()
            .flatten()
            // ALSA's null device takes every sound and plays none.
            .filter(|device| {
                device
                    .description()
                    .is_ok_and(|device| device.driver() != Some("null"))
            })
            .find_map(|device| open(device).ok())
            .ok_or(error)
    }
}

/// Keeps the mixer playing, on the default device whenever there is one.
struct Keeper<D: Devices> {
    devices: D,
    sound: Arc<Mutex<MixerSource>>,
    rate: SampleRate,
    stream: Option<D::Stream>,
    /// Set by the open device once it no longer plays.
    lost: Arc<AtomicBool>,
    /// The default device when it was last looked up.
    default: Option<D::Id>,
    look_at: Instant,
    opened: Instant,
    /// When a device may be opened next, and the wait after the last failure.
    open_at: Instant,
    wait: Duration,
    /// Up to when the mixer has played.
    played_to: Instant,
    /// Whether the log says that there is no output.
    told: bool,
}

impl<D: Devices> Keeper<D> {
    fn new(devices: D, sound: MixerSource, now: Instant) -> Self {
        Self {
            devices,
            rate: sound.sample_rate(),
            sound: Arc::new(Mutex::new(sound)),
            stream: None,
            lost: Arc::default(),
            default: None,
            look_at: now,
            opened: now,
            open_at: now,
            wait: LOOK,
            played_to: now,
            told: false,
        }
    }

    fn step(&mut self, now: Instant) {
        if self.stream.is_some() && self.lost.load(Ordering::Relaxed) {
            self.stream = None;
            // Its loss often comes with another default.
            self.look_at = now;
            if now.saturating_duration_since(self.opened) < SETTLED {
                self.wait_longer(now);
            } else {
                self.wait = LOOK;
                self.open_at = now;
            }
        }
        if now >= self.look_at {
            self.look_at = now + LOOK;
            let default = self.devices.default_id();
            if default != self.default {
                self.default = default;
                if self.default.is_some() {
                    self.stream = None;
                    self.wait = LOOK;
                    self.open_at = now;
                }
            }
        }
        if self.stream.is_none() && now >= self.open_at {
            self.open(now);
        }
        if self.stream.is_none() {
            self.play_to_nobody(now.saturating_duration_since(self.played_to));
        }
        self.played_to = now;
    }

    fn open(&mut self, now: Instant) {
        // A device let go may still say that it is lost.
        self.lost = Arc::default();
        let tap = || Tap {
            sound: Arc::clone(&self.sound),
            rate: self.rate,
            right: None,
        };
        let opened = if self.default.is_some() {
            self.devices.open(tap, &self.lost)
        } else {
            Err(DeviceSinkError::NoDevice)
        };
        match opened {
            Ok(stream) => {
                info!("Sounds play on the default output");
                self.stream = Some(stream);
                self.told = false;
                self.opened = now;
            }
            Err(error) => {
                if !self.told {
                    warn!(%error, "No sound output opened; sounds come back once one does");
                    self.told = true;
                }
                self.wait_longer(now);
            }
        }
    }

    fn wait_longer(&mut self, now: Instant) {
        self.wait = (self.wait * 2).min(LONGEST_WAIT);
        self.open_at = now + self.wait;
    }

    fn play_to_nobody(&self, time: Duration) {
        let samples = time.min(LONGEST_GAP).as_micros() * u128::from(self.rate.get()) / 1_000_000
            * u128::from(STEREO.get());
        let mut sound = self.sound.lock().unwrap_or_else(PoisonError::into_inner);
        for _ in 0..samples {
            sound.next();
        }
    }
}

/// Runs until the client lets go of the output.
fn run(mut keeper: Keeper<impl Devices>, closed: &Receiver<()>) {
    loop {
        keeper.step(Instant::now());
        if closed.recv_timeout(TICK) != Err(RecvTimeoutError::Timeout) {
            return;
        }
    }
}
