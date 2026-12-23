use super::*;

fn english(_: u32, english: &str) -> String {
    english.to_owned()
}

fn typed(line: &str) -> Option<Asked> {
    Asked::typed(line, &english)
}

#[test]
fn each_word_is_read_whole_in_any_case_and_any_other_gives_the_format_line() {
    assert_eq!(typed("/mp3"), Some(Asked::Format));
    assert_eq!(typed("/MP3 PLAY"), Some(Asked::Play(None)));
    assert_eq!(typed("/mp3 play 3"), Some(Asked::Play(Some(3))));
    assert_eq!(typed("/mp3 pla"), Some(Asked::Format));
    assert_eq!(typed("/mp3 clear"), Some(Asked::Clear(None)));
    assert_eq!(typed("/mp3 clear 2"), Some(Asked::Clear(Some(2))));
    assert_eq!(typed("/mp3 ordered"), Some(Asked::Ordered));
    assert_eq!(typed("/mp3 order"), Some(Asked::Format));
    assert_eq!(
        typed("/mp3 add  My Music\\song one.mp3"),
        Some(Asked::Add("My Music\\song one.mp3".into()))
    );
    assert_eq!(typed("/mp3 add"), Some(Asked::Format));
    assert_eq!(typed("/mp3s"), None);
    let asked = crate::chat::commands::testing::asked::<Typed>;
    assert_eq!(asked("/Mp3 count"), Some(Typed("/Mp3 count".into())));
    assert_eq!(asked("/mp"), None);
}

#[test]
fn wildcards_match_as_a_windows_file_search_does() {
    assert!(matches("*.mp3", "Song.MP3"));
    assert!(matches("s?ng*", "sang one.wav"));
    assert!(!matches("*.mp3", "song.wav"));
    assert!(!matches("a?", "a"));
}

#[test]
fn the_list_plays_removes_shuffles_and_returns_to_its_order() {
    let mut list = Playlist::default();
    assert!(!list.play(None));
    let songs = ["a.mp3", "b.mp3", "c.mp3"].map(PathBuf::from);
    assert_eq!(list.add(songs), 3);
    assert!(list.play(Some(2)));
    assert_eq!(list.current(), Some(Path::new("b.mp3")));
    list.pause();
    assert_eq!(list.state(), State::Paused);
    list.pause();
    assert_eq!(list.state(), State::Playing);
    list.next();
    list.next();
    assert_eq!(list.current(), Some(Path::new("a.mp3")));
    // Reverse the order: the current song keeps playing.
    list.shuffle(&mut |below| below - 1);
    assert_eq!(list.current(), Some(Path::new("a.mp3")));
    list.ordered();
    assert_eq!(list.names(), ["a.mp3", "b.mp3", "c.mp3"]);
    assert!(list.remove(1));
    assert!(!list.remove(9));
    assert_eq!(list.names(), ["b.mp3", "c.mp3"]);
    assert_eq!(list.current(), Some(Path::new("b.mp3")));
    list.clear();
    assert_eq!(list.len(), 0);
    assert_eq!(list.state(), State::Stopped);
}

#[test]
fn an_added_path_finds_songs_by_wildcard_and_through_a_list_file() {
    let folder = std::env::temp_dir().join(format!("eq-mp3-{}", std::process::id()));
    let music = folder.join("music");
    std::fs::create_dir_all(&music).unwrap();
    for name in ["one.mp3", "two.MP3", "notes.txt"] {
        std::fs::write(music.join(name), b"x").unwrap();
    }
    std::fs::write(
        music.join("mine.m3u"),
        b"#EXTM3U\r\ntwo.MP3\r\nmissing.mp3\r\n",
    )
    .unwrap();
    let names = |found: Vec<PathBuf>| -> Vec<String> {
        found
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    };
    assert_eq!(
        names(found(&folder, "music\\*.mp3")),
        ["one.mp3", "two.MP3"]
    );
    assert_eq!(names(found(&folder, "music/mine.m3u")), ["two.MP3"]);
    assert_eq!(found(&folder, "music\\nothing.mp3"), [] as [PathBuf; 0]);
    assert_eq!(found(&folder, "music\\notes.txt"), [] as [PathBuf; 0]);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_windows_buttons_are_read_by_their_screen_ids_and_back_wraps() {
    assert_eq!(Control::of("PlayButton"), Some(Control::Play));
    assert_eq!(Control::of("RandomButton"), Some(Control::Random));
    assert_eq!(Control::of("SongSelector"), None);
    let mut list = Playlist::default();
    list.add(["a.mp3", "b.mp3"].map(PathBuf::from));
    list.play(None);
    list.back();
    assert_eq!(list.current(), Some(Path::new("b.mp3")));
    assert!(list.remove_current());
    assert_eq!(list.names(), ["a.mp3"]);
    assert!(!list.random());
    list.shuffle(&mut |_| 0);
    assert!(list.random());
    list.ordered();
    assert!(!list.random());
}

/// `count` MPEG-1 layer III frames at 128 kbit/s and 44.1 kHz, unpadded:
/// 417 bytes and 1,152 samples each.
fn mp3_frames(count: usize) -> Vec<u8> {
    let mut frame = vec![0_u8; 417];
    frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0x00]);
    frame.repeat(count)
}

#[test]
fn an_mp3s_length_counts_its_frames_after_an_id3_tag() {
    let mut song = b"ID3\x03\x00\x00\x00\x00\x00\x05".to_vec();
    song.extend([0; 5]);
    song.extend(mp3_frames(100));
    song.extend(b"TAG");
    song.extend([0; 125]);
    let length = song_length(&song).unwrap();
    assert_eq!(length.as_millis(), 2_612);
    assert_eq!(song_length(&[0; 64]), None);
}

#[test]
fn a_wavs_length_is_its_data_over_its_byte_rate() {
    let mut song = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    song.extend(16_u32.to_le_bytes());
    song.extend([1, 0, 2, 0]);
    song.extend(44_100_u32.to_le_bytes());
    song.extend(176_400_u32.to_le_bytes());
    song.extend([4, 0, 16, 0]);
    song.extend(b"data");
    song.extend(352_800_u32.to_le_bytes());
    song.extend(vec![0; 352_800]);
    assert_eq!(song_length(&song), Some(std::time::Duration::from_secs(2)));
}

#[test]
fn the_clock_says_minutes_and_two_digit_seconds_and_nothing_without_a_song() {
    let now = NowPlaying {
        position: std::time::Duration::from_secs(65),
        length: Some(std::time::Duration::from_secs(605)),
    };
    let said = [
        Clock::PositionMinutes,
        Clock::PositionSeconds,
        Clock::LengthMinutes,
        Clock::LengthSeconds,
    ]
    .map(|part| part.words(Some(now)));
    assert_eq!(said, ["1", "05", "10", "05"]);
    assert_eq!(Clock::LengthSeconds.words(None), "");
    let unknown = NowPlaying {
        length: None,
        ..now
    };
    assert_eq!(Clock::LengthMinutes.words(Some(unknown)), "");
    assert_eq!(Clock::of("MPW_PositionMin"), Some(Clock::PositionMinutes));
    assert_eq!(Clock::of("MPW_DurationSec"), Some(Clock::LengthSeconds));
    assert_eq!(Clock::of("MPW_Volume"), None);
}

#[test]
fn choosing_a_song_in_the_drop_down_plays_it() {
    let mut list = Playlist::default();
    list.add(["a.mp3", "b.mp3", "c.mp3"].map(PathBuf::from));
    let mut world = World::new();
    world.insert_resource(list);
    crate::skinned::Chooses::choose(&Song, &mut world, 1, "b.mp3");
    let list = world.resource::<Playlist>();
    assert_eq!(list.state(), State::Playing);
    assert_eq!(list.current_name().as_deref(), Some("b.mp3"));
}

#[test]
fn the_volume_slider_keeps_the_lists_share_between_none_and_all() {
    let mut list = Playlist::default();
    assert!((list.volume() - 1.0).abs() < f32::EPSILON);
    list.set_volume(0.25);
    assert!((list.volume() - 0.25).abs() < f32::EPSILON);
    list.set_volume(1.5);
    assert!((list.volume() - 1.0).abs() < f32::EPSILON);
    list.set_volume(-1.0);
    assert!(list.volume().abs() < f32::EPSILON);
}

#[test]
fn the_song_timer_fills_as_the_song_plays_and_a_press_asks_to_seek_there() {
    use std::time::Duration;
    assert!(is_song_timer("MPW_SongTimer"));
    assert!(is_song_timer("SongTimer"));
    assert!(!is_song_timer("MPW_Volume"));
    let now = |position: u64, length: Option<u64>| NowPlaying {
        position: Duration::from_secs(position),
        length: length.map(Duration::from_secs),
    };
    assert_eq!(played(now(30, Some(120))), Some(0.25));
    assert_eq!(played(now(130, Some(120))), Some(1.0));
    assert_eq!(played(now(30, None)), None);
    assert_eq!(played(now(0, Some(0))), None);

    let mut app = App::new();
    app.init_resource::<Playlist>()
        .insert_resource(now(60, Some(120)))
        .init_resource::<Seek>()
        .add_systems(Update, (timer_clicks, song_timer));
    let fill = app
        .world_mut()
        .spawn((crate::skinned::Shows::SongTime, Node::default()))
        .id();
    let other = app
        .world_mut()
        .spawn((crate::skinned::Shows::Fill(0), Node::default()))
        .id();
    let timer = app
        .world_mut()
        .spawn((
            SongTimer,
            Interaction::None,
            bevy::ui::RelativeCursorPosition::default(),
        ))
        .id();
    // Stopped: empty.
    app.update();
    assert_eq!(
        app.world().get::<Node>(fill).unwrap().width,
        Val::Percent(0.0)
    );
    app.world_mut()
        .resource_mut::<Playlist>()
        .add([PathBuf::from("a.mp3")]);
    app.world_mut().resource_mut::<Playlist>().play(None);
    app.update();
    assert_eq!(
        app.world().get::<Node>(fill).unwrap().width,
        Val::Percent(50.0)
    );
    assert_eq!(app.world().get::<Node>(other).unwrap().width, Val::Auto);
    // A press three quarters along.
    *app.world_mut().get_mut::<Interaction>(timer).unwrap() = Interaction::Pressed;
    *app.world_mut()
        .get_mut::<bevy::ui::RelativeCursorPosition>(timer)
        .unwrap() = bevy::ui::RelativeCursorPosition {
        cursor_over: true,
        normalized: Some(Vec2::new(0.25, 0.0)),
    };
    app.update();
    assert_eq!(app.world().resource::<Seek>().0, Some(0.75));
}

#[test]
fn save_writes_the_list_as_extended_m3u_with_crlf_and_nothing_when_empty() {
    let mut list = Playlist::default();
    assert_eq!(list.m3u(), None);
    list.add([
        PathBuf::from("C:/music/one.mp3"),
        PathBuf::from("C:/music/two.wav"),
    ]);
    let text = String::from_utf8(list.m3u().unwrap()).unwrap();
    assert_eq!(
        text,
        "#EXTM3U\r\n#EXTINF:-1,one\r\nC:/music/one.mp3\r\n#EXTINF:-1,two\r\nC:/music/two.wav\r\n"
    );
}

#[test]
fn the_file_window_answers_add_songs_and_save_a_list() {
    use crate::file_window::{FileWindow, Mode};
    let folder = std::env::temp_dir().join(format!("eq-mp3-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let song = folder.join("song.mp3");
    std::fs::write(&song, b"").unwrap();
    std::fs::write(folder.join("notes.txt"), b"").unwrap();
    let mut app = App::new();
    app.init_resource::<Playlist>()
        .init_resource::<FileWindow>()
        .init_resource::<crate::chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .add_systems(Update, chosen_files);
    let answer = |app: &mut App, mode: Mode, paths: Vec<PathBuf>| {
        app.world_mut()
            .resource_mut::<FileWindow>()
            .answer_for_test(mode, paths);
        app.update();
    };
    answer(
        &mut app,
        Mode::Add,
        vec![song.clone(), folder.join("notes.txt")],
    );
    assert_eq!(app.world().resource::<Playlist>().len(), 1);
    // A bare name takes any extension; a list file adds its songs.
    std::fs::write(folder.join("mix.m3u"), b"#EXTM3U\r\nsong.mp3\r\n").unwrap();
    answer(
        &mut app,
        Mode::Add,
        vec![folder.join("song"), folder.join("mix.m3u")],
    );
    assert_eq!(app.world().resource::<Playlist>().len(), 3);
    let said: Vec<String> = app
        .world()
        .resource::<crate::chat::ChatState>()
        .history
        .lines(eq_client_core::chat::ChatTab::All)
        .into_iter()
        .map(|(_, line)| line.message.text.clone())
        .collect();
    let named = |file: &str| folder.join(file).display().to_string();
    assert_eq!(
        said,
        [
            format!(
                "File {} caused 1 files to be added to the playlist.",
                named("song.mp3")
            ),
            format!(
                "Could not find file {} to add to the play-list.",
                named("notes.txt")
            ),
            "In total, 1 files were added to the playlist.".to_owned(),
            format!(
                "File {} caused 1 files to be added to the playlist.",
                named("song")
            ),
            format!(
                "File {} caused 1 files to be added to the playlist.",
                named("mix.m3u")
            ),
            "In total, 2 files were added to the playlist.".to_owned(),
        ]
    );
    answer(&mut app, Mode::Save, vec![folder.join("mine.txt")]);
    let saved = std::fs::read(folder.join("mine.m3u")).unwrap();
    assert!(saved.starts_with(b"#EXTM3U\r\n#EXTINF:-1,song\r\n"));
    assert!(!folder.join("mine.txt").exists());
    let _ = std::fs::remove_dir_all(&folder);
}
