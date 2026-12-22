//! Software reverberation for voices with a position in the world.
//!
//! Titanium multiplies a spatial sample's effects send by Sound Realism before
//! passing it to Miles. Rodio has no Miles room model. These two short, damped
//! reflections implement an independent wet path while retaining the dry signal.
use std::{
    io::Cursor,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use bevy::{audio::Decodable, ecs::system::EntityCommands, prelude::*};
use rodio::{ChannelCount, SampleRate, Source};

const TAIL: Duration = Duration::from_millis(250);

#[derive(Clone, Default)]
pub(crate) struct Realism(Arc<AtomicU32>);

impl Realism {
    pub(super) fn set(&self, send: f32) {
        self.0.store(send.to_bits(), Ordering::Relaxed);
    }

    /// Adds a wet path to an already checked source. Return false when the
    /// custom audio plugin or source asset is unavailable.
    pub(crate) fn attach(
        &self,
        voice: &mut EntityCommands,
        sound: Option<&AudioSource>,
        assets: Option<&mut Assets<SpatialSound>>,
        looping: bool,
    ) -> bool {
        let (Some(sound), Some(assets)) = (sound, assets) else {
            return false;
        };
        voice.insert(super::Play(assets.add(SpatialSound {
            sound: sound.clone(),
            realism: self.clone(),
            looping,
        })));
        true
    }
}

#[derive(Asset, TypePath)]
pub(crate) struct SpatialSound {
    sound: AudioSource,
    realism: Realism,
    looping: bool,
}

impl Decodable for SpatialSound {
    type Decoder = Reverb;

    fn decoder(&self) -> Self::Decoder {
        Reverb::new(
            self.sound.decoder(),
            self.looping.then(|| self.sound.clone()),
            self.realism.clone(),
        )
    }
}

struct Reflection {
    history: Vec<f32>,
    index: usize,
}

impl Reflection {
    fn new(length: usize) -> Self {
        Self {
            history: vec![0.0; length.max(1)],
            index: 0,
        }
    }

    fn mix(&mut self, input: f32) -> f32 {
        let echo = self.history[self.index];
        self.history[self.index] = 0.4f32.mul_add(echo, input);
        self.index = (self.index + 1) % self.history.len();
        echo
    }
}

type AudioDecoder = rodio::Decoder<Cursor<AudioSource>>;

pub(crate) struct Reverb {
    source: AudioDecoder,
    restart: Option<AudioSource>,
    realism: Realism,
    reflections: [Reflection; 2],
    tail: usize,
}

impl Reverb {
    fn new(source: AudioDecoder, restart: Option<AudioSource>, realism: Realism) -> Self {
        let samples = |millis: u16| {
            // Floor to a whole number of frames to keep stereo channels
            // aligned. Valid EQ samples use ordinary audio sample rates.
            // Bound the buffer independently of corrupt file metadata.
            let rate = source.sample_rate().get().min(192_000);
            let frames = u64::from(rate) * u64::from(millis) / 1000;
            let channels = u64::from(source.channels().get());
            let frames = frames.min(192_000 / channels);
            usize::try_from(frames * channels).unwrap_or_default()
        };
        let reflections = [Reflection::new(samples(29)), Reflection::new(samples(43))];
        let tail = samples(250);
        Self {
            source,
            restart,
            realism,
            reflections,
            tail,
        }
    }
}

impl Iterator for Reverb {
    type Item = rodio::Sample;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(dry) = self.source.next() {
            return Some(self.sample(dry));
        }
        if let Some(sound) = &self.restart {
            self.source = sound.decoder();
            let dry = self.source.next()?;
            return Some(self.sample(dry));
        }
        self.tail = self.tail.checked_sub(1)?;
        Some(self.sample(0.0))
    }
}

impl Reverb {
    fn sample(&mut self, dry: f32) -> f32 {
        let [first, second] = &mut self.reflections;
        let reflected = first.mix(dry) + second.mix(dry);
        let send = f32::from_bits(self.realism.0.load(Ordering::Relaxed));
        (send * 0.18).mul_add(reflected, dry)
    }
}

impl Source for Reverb {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.source.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.source.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        if self.restart.is_some() {
            None
        } else {
            self.source
                .total_duration()
                .and_then(|length| length.checked_add(TAIL))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_realism_adds_a_live_spatial_wet_send_without_changing_direct_gain() {
        let mut wav = super::super::tests::wav(1);
        let first_sample = wav.len() - 4;
        wav[first_sample] = 255;
        let realism = Realism::default();
        let sound = SpatialSound {
            sound: AudioSource { bytes: wav.into() },
            realism: realism.clone(),
            looping: false,
        };
        let dry = sound.decoder().collect::<Vec<_>>();
        let mut wet = sound.decoder();
        let direct = wet.next().unwrap();
        // This decoder has already started. An option change updates the
        // wet path without respawning it or scaling the preceding dry sample.
        realism.set(1.0);
        let wet = std::iter::once(direct).chain(wet).collect::<Vec<_>>();
        assert_eq!(&dry[..4], &wet[..4]);
        assert_eq!(wet.len(), dry.len());
        assert!(dry[4..].iter().all(|sample| sample.abs() < f32::EPSILON));
        assert!(wet[4..].iter().any(|sample| sample.abs() > 0.01));
    }

    #[test]
    fn a_looping_spatial_decoder_uses_live_realism_across_repeats() {
        let realism = Realism::default();
        let mut wav = super::super::tests::wav(1);
        let first_sample = wav.len() - 4;
        wav[first_sample] = 255;
        let sound = SpatialSound {
            sound: AudioSource { bytes: wav.into() },
            realism: realism.clone(),
            looping: true,
        };
        let mut decoder = sound.decoder();
        assert_eq!(decoder.total_duration(), None);
        let dry = decoder.by_ref().take(600).collect::<Vec<_>>();
        realism.set(0.5);
        let wet = decoder.take(600).collect::<Vec<_>>();
        assert_eq!(wet.len(), dry.len());
        assert!(
            wet.iter()
                .zip(&dry)
                .any(|(wet, dry)| (wet - dry).abs() > 0.01)
        );
    }
}
