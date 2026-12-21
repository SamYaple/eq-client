use super::*;

pub(super) fn wav(code: u16) -> Vec<u8> {
    let mut bytes = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0".to_vec();
    for word in [code, 1] {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    bytes.extend_from_slice(&11_025_u32.to_le_bytes());
    bytes.extend_from_slice(&11_025_u32.to_le_bytes());
    for word in [1_u16, 8] {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    bytes.extend_from_slice(b"data\x04\0\0\0\x80\x80\x80\x80");
    let riff = u32::try_from(bytes.len() - 8).unwrap();
    bytes[4..8].copy_from_slice(&riff.to_le_bytes());
    bytes
}

/// A folder holding one sound archive with a short PCM `swing.wav`.
fn install(tag: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("eq-render-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut writer = libeq::pfs::PfsWriter::create(std::io::Cursor::new(Vec::new())).unwrap();
    writer.insert("Swing.wav", wav(1).as_slice()).unwrap();
    std::fs::write(
        folder.join("snd1.pfs"),
        writer.finish().unwrap().into_inner(),
    )
    .unwrap();
    folder
}

#[test]
fn frame_trace_separates_sound_bank_wait_read_and_decoder_startup() {
    use crate::frame_trace::SoundTrace;

    let folder = install("timed-cues");
    let files = eq_client_assets::sounds::SoundFiles {
        archive_stem: "snd",
        folders: &[],
        numbers: "SoundAssets.txt",
    };
    let bank = Mutex::new(SoundBank::open(&folder, files).unwrap());
    let trace = SoundTrace::default();
    let untraced = read(&bank, "swing.wav", None).unwrap().unwrap();
    assert_eq!(trace.take().reads, 0);
    let traced = read(&bank, "swing.wav", Some(&trace)).unwrap().unwrap();
    assert_eq!(traced.0.bytes.as_ref(), untraced.0.bytes.as_ref());
    assert_eq!(traced.1.to_bits(), untraced.1.to_bits());
    assert!(read(&bank, "absent.wav", Some(&trace)).unwrap().is_none());
    let totals = trace.take();
    assert_eq!((totals.reads, totals.decodes), (2, 1));
    assert_eq!(trace.take().reads, 0);
    drop(bank);
    std::fs::remove_file(folder.join("snd1.pfs")).unwrap();
    std::fs::remove_dir(folder).unwrap();
}

/// With an audio output a sound plays and is gone; with none, as in a
/// container, the app keeps running, says once that sounds are off, and
/// asks for no more.
#[test]
fn a_sound_plays_or_the_missing_output_is_logged_without_ending_the_app() {
    use bevy::time::TimeUpdateStrategy;
    use std::time::{Duration, Instant};
    let output = rodio::DeviceSinkBuilder::open_default_sink().is_ok();
    let folder = install("output");
    let files = eq_client_assets::sounds::SoundFiles {
        archive_stem: "snd",
        folders: &[],
        numbers: "SoundAssets.txt",
    };
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        bevy::audio::AudioPlugin::default(),
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
    .insert_resource(Sounds {
        bank: Some(Arc::new(Mutex::new(
            SoundBank::open(&folder, files).unwrap(),
        ))),
        ..Sounds::default()
    })
    .init_resource::<super::super::options::OptionsState>()
    .add_systems(Update, update);
    app.update();
    app.world_mut()
        .resource_mut::<Sounds>()
        .play("SWING.WAV", None);
    // Freeze playback time during the asynchronous file read. The wall
    // clock only bounds a hung worker.
    let deadline = Instant::now() + Duration::from_secs(1);
    let mut started = false;
    while Instant::now() < deadline {
        app.update();
        let mut playing = app.world_mut().query::<&Playing>();
        if playing.iter(app.world()).next().is_some() {
            started = true;
            break;
        }
        std::thread::yield_now();
    }
    assert!(started, "the sound was never started");
    // Well past the sound's length and the grace after it.
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        100,
    )));
    for _ in 0..30 {
        app.update();
    }
    let mut playing = app.world_mut().query::<&Playing>();
    assert_eq!(playing.iter(app.world()).count(), 0);
    let sounds = app.world().resource::<Sounds>();
    assert_eq!(sounds.no_output, !output);
    if !output {
        let mut sounds = app.world_mut().resource_mut::<Sounds>();
        sounds.play("swing.wav", None);
        assert!(sounds.asked.is_empty());
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn only_what_the_decoder_starts_on_is_played() {
    let source = |bytes: Vec<u8>| AudioSource {
        bytes: bytes.into(),
    };
    assert!(decoder(&source(wav(1))).is_ok());
    // A compressed WAV the decoder lacks, and something not a WAV, would
    // end the app inside Bevy's audio.
    assert!(decoder(&source(wav(2))).is_err());
    assert!(decoder(&source(b"not a sound".to_vec())).is_err());
    assert!(mp3_seconds(&source(wav(1))).is_err());
    assert!(mp3_seconds(&source(b"ID3".to_vec())).is_err());
}

#[test]
fn mp3_decoder_reads_synthetic_silence_frames() {
    let source = AudioSource {
        bytes: mp3_silence(12).into(),
    };
    let seconds = mp3_seconds(&source).unwrap();
    assert!(seconds > 0.0 && seconds <= MAX_MP3_SECONDS);
}

fn mp3_silence(frames: usize) -> Vec<u8> {
    // MPEG-1 Layer III, 128 kbps, 44.1 kHz, stereo. Zero side information
    // gives empty granules, so these frames represent silence.
    let mut frame = [0; 417];
    frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0]);
    frame.repeat(frames)
}

mod mp3_probe;

#[test]
fn reset_discards_requests_and_old_voices_even_without_an_audio_device() {
    let mut app = App::new();
    app.init_resource::<Time<bevy::time::Real>>()
        .init_resource::<Sounds>()
        .init_resource::<Assets<AudioSource>>()
        .init_resource::<super::super::options::OptionsState>()
        .add_systems(Update, update);
    let folder = install("reset");
    let files = eq_client_assets::sounds::SoundFiles {
        archive_stem: "snd",
        folders: &[],
        numbers: "SoundAssets.txt",
    };
    let mut sounds = app.world_mut().resource_mut::<Sounds>();
    sounds.bank = Some(Arc::new(Mutex::new(
        SoundBank::open(&folder, files).unwrap(),
    )));
    for _ in 0..=REQUESTS {
        sounds.play("swing.wav", None);
    }
    assert_eq!(sounds.asked.len(), REQUESTS);
    sounds.reset();
    let old = app
        .world_mut()
        .spawn(Playing {
            generation: 0,
            mp3: true,
            started_by: 1.0,
            until: 3.0,
        })
        .id();
    app.update();
    assert!(app.world().resource::<Sounds>().asked.is_empty());
    assert!(!app.world().resource::<Sounds>().no_output);
    assert!(app.world().get_entity(old).is_err());
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_cold_named_mp3_can_start_after_the_transient_wav_deadline() {
    use bevy::time::Real;
    use std::time::Duration;
    let folder = install("delayed-cue");
    let files = eq_client_assets::sounds::SoundFiles {
        archive_stem: "snd",
        folders: &[],
        numbers: "SoundAssets.txt",
    };
    let mut app = App::new();
    app.init_resource::<Time<Real>>()
        .init_resource::<Assets<AudioSource>>()
        .init_resource::<super::super::options::OptionsState>()
        .add_systems(Update, update);
    app.world_mut()
        .resource_mut::<Time<Real>>()
        .advance_by(Duration::from_secs(2));
    let source = app
        .world_mut()
        .resource_mut::<Assets<AudioSource>>()
        .add(AudioSource {
            bytes: Vec::new().into(),
        });
    let mut sounds = Sounds {
        bank: Some(Arc::new(Mutex::new(
            SoundBank::open(&folder, files).unwrap(),
        ))),
        ..default()
    };
    for name in ["swing.wav", "first.mp3", "old.mp3"] {
        sounds.clips.insert(
            name.into(),
            Clip::Ready {
                source: source.clone(),
                bytes: 0,
                seconds: 3.0,
                played: 0,
            },
        );
        sounds.play(name, None);
    }
    sounds.asked[0].when = Some(0.0);
    sounds.asked[1].when = Some(0.0);
    sounds.asked[2].when = Some(-MP3_STALE);
    app.insert_resource(sounds);
    app.update();
    let mut playing = app.world_mut().query::<&Playing>();
    let active: Vec<_> = playing.iter(app.world()).collect();
    assert_eq!(active.len(), 1);
    assert!(active[0].mp3);
    std::fs::remove_dir_all(&folder).unwrap();
}

/// Emitters keep their own voices: with every emitter voice in use a
/// cue still plays, and an emitter's file waits for a read slot while a
/// cue waits for one (reviewer M1).
#[test]
fn a_cue_plays_with_every_emitter_voice_in_use() {
    let empty = std::env::temp_dir().join(format!("eq-render-cue-first-{}", std::process::id()));
    std::fs::create_dir_all(&empty).unwrap();
    let files = eq_client_assets::sounds::SoundFiles {
        archive_stem: "snd",
        folders: &[],
        numbers: "SoundAssets.txt",
    };
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<AudioSource>()
        .init_resource::<super::super::options::OptionsState>()
        .add_systems(Update, update);
    let source = app
        .world_mut()
        .resource_mut::<Assets<AudioSource>>()
        .add(AudioSource {
            bytes: wav(1).into(),
        });
    let mut sounds = Sounds {
        bank: Some(Arc::new(Mutex::new(
            SoundBank::open(&empty, files).unwrap(),
        ))),
        ..Sounds::default()
    };
    sounds.clips.insert(
        "swing.wav".to_owned(),
        Clip::Ready {
            source: source.clone(),
            bytes: 4,
            seconds: 1.0,
            played: 0,
        },
    );
    for emitter in 0..super::super::zone_audio::EMITTER_VOICES {
        app.world_mut().spawn((
            super::super::zone_audio::ZoneVoice::looping(emitter),
            AudioPlayer::new(source.clone()),
        ));
    }
    sounds.play("Swing.wav", None);
    // A cue waits, so an emitter's file is not read yet.
    assert_eq!(sounds.source("brook.wav"), None);
    assert!(!sounds.clips.contains_key("brook.wav"));
    app.insert_resource(sounds);
    app.update();
    let mut playing = app.world_mut().query::<&Playing>();
    assert_eq!(playing.iter(app.world()).count(), 1);
    // With no cue waiting, the emitter's file is read.
    let mut sounds = app.world_mut().resource_mut::<Sounds>();
    assert_eq!(sounds.source("brook.wav"), None);
    assert!(sounds.clips.contains_key("brook.wav"));
    assert_eq!(sounds.source("SWING.WAV"), Some(source));
    std::fs::remove_dir_all(&empty).unwrap();
}

#[test]
fn the_least_recently_played_files_go_first_past_the_budget() {
    let mut sounds = Sounds::default();
    let mut sources = Assets::<AudioSource>::default();
    let half = BUDGET / 2;
    for (name, played) in [("old.wav", 1), ("new.wav", 3), ("mid.wav", 2)] {
        let source = sources.add(AudioSource {
            bytes: Vec::new().into(),
        });
        sounds.clips.insert(
            name.to_owned(),
            Clip::Ready {
                source,
                bytes: half,
                seconds: 1.0,
                played,
            },
        );
        sounds.kept += half;
    }
    sounds.clips.insert("gone.wav".to_owned(), Clip::Missing);
    sounds.trim();
    assert_eq!(sounds.kept, BUDGET);
    assert!(!sounds.clips.contains_key("old.wav"));
    assert!(sounds.clips.contains_key("mid.wav"));
    assert!(sounds.clips.contains_key("new.wav"));
    assert!(sounds.clips.contains_key("gone.wav"));
}

#[test]
fn nothing_is_asked_for_without_a_bank_or_with_the_volume_down() {
    let mut sounds = Sounds::default();
    sounds.play("Swing.wav", None);
    assert!(sounds.asked.is_empty());
    let empty = std::env::temp_dir().join(format!("eq-render-sounds-{}", std::process::id()));
    std::fs::create_dir_all(&empty).unwrap();
    let files = eq_client_assets::sounds::SoundFiles {
        archive_stem: "snd",
        folders: &[],
        numbers: "SoundAssets.txt",
    };
    sounds.bank = Some(Arc::new(Mutex::new(
        SoundBank::open(&empty, files).unwrap(),
    )));
    sounds.play("Swing.wav", None);
    assert_eq!(sounds.asked.len(), 1);
    assert_eq!(sounds.asked[0].name, "swing.wav");
    sounds.volume = 0.0;
    sounds.play("Swing.wav", None);
    assert_eq!(sounds.asked.len(), 1);
    std::fs::remove_dir_all(&empty).unwrap();
}

#[test]
fn a_sound_the_server_names_plays_on_the_listener_by_file_name_or_number() {
    use eq_client_core::effects::Cue;
    let mut sounds = Sounds::default();
    let empty = std::env::temp_dir().join(format!("eq-render-sound-cues-{}", std::process::id()));
    std::fs::create_dir_all(&empty).unwrap();
    let files = eq_client_assets::sounds::SoundFiles {
        archive_stem: "snd",
        folders: &[],
        numbers: "SoundAssets.txt",
    };
    sounds.bank = Some(Arc::new(Mutex::new(
        SoundBank::open(&empty, files).unwrap(),
    )));
    sounds.numbers = SoundNumbers::parse("12^Numbered.WAV\n");
    for cue in [
        Cue::File("Plain.WAV".into()),
        Cue::File("quests/Foldered.wav".into()),
        Cue::File("C:\\sounds\\Windowed.mp3".into()),
        Cue::File(String::new()),
        Cue::File("folder/".into()),
        Cue::Number(12),
        Cue::Number(13),
    ] {
        sounds.play_cue(&cue);
    }
    let asked: Vec<_> = sounds
        .asked
        .iter()
        .map(|asked| (asked.name.as_str(), asked.at))
        .collect();
    assert_eq!(
        asked,
        [
            ("plain.wav", None),
            ("foldered.wav", None),
            ("windowed.mp3", None),
            ("numbered.wav", None),
        ]
    );
    std::fs::remove_dir_all(&empty).unwrap();
}
