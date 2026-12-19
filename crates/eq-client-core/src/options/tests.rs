use super::*;

#[test]
fn fixed_qol_retired_settings_preserve_the_rest_of_an_old_file() {
    let options = Options::read(
        "free_chase_tilt = false\ntyped_reports = false\ninvert_y = true\nclip_plane = 42\nlong_chase_camera = false\nfree_camera = false\nclear_view = true\nuse_picks_nearest = true\n",
        Options::default(),
    );
    assert!(options.invert_y);
    assert_eq!(options.clip_plane, 42);
    assert!(!options.qol.on(Fix::LongChaseCamera));
    assert!(!options.qol.on(Fix::FreeCamera));
    assert!(options.qol.on(Fix::ClearView));
    assert!(options.qol.on(Fix::UsePicksNearest));
    let text = options.text();
    for retired in ["free_chase_tilt", "typed_reports"] {
        assert!(!text.contains(retired));
        assert!(!Toggle::all().any(|toggle| toggle.key() == retired));
        assert_eq!(Fix::from_key(retired), None);
    }
    assert_eq!(Options::read(&text, Options::default()), options);
}

#[test]
fn retired_bandage_values_preserve_neighbour_settings_through_the_file_roundtrip() {
    for retired in [false, true] {
        for neighbour in [false, true] {
            let old = format!(
                "move_while_bandaging = {retired}\nmove_while_feigned = {neighbour}\nstay_sitting_when_hit = {}\ntracked_compass = {neighbour}\nact_while_casting = {}\ninvert_y = true\nclip_plane = 42\n",
                !neighbour, !neighbour,
            );
            let loaded = Options::read(&old, Options::default());
            assert!(loaded.invert_y);
            assert_eq!(loaded.clip_plane, 42);
            for (fix, expected) in [
                (Fix::MoveWhileFeigned, neighbour),
                (Fix::StaySittingWhenHit, !neighbour),
                (Fix::TrackedCompass, neighbour),
                (Fix::ActWhileCasting, !neighbour),
            ] {
                assert_eq!(loaded.qol.on(fix), expected, "{fix:?}");
            }
            let saved = loaded.text();
            assert!(!saved.contains("move_while_bandaging"));
            assert_eq!(Fix::from_key("move_while_bandaging"), None);
            assert!(!Toggle::all().any(|toggle| toggle.key() == "move_while_bandaging"));
            assert!(
                !Fix::ALL
                    .iter()
                    .any(|fix| fix.label() == "Move While Bandaging")
            );
            assert_eq!(Options::read(&saved, Options::default()), loaded);
        }
    }
}

#[test]
fn options_keep_to_their_file_and_old_files_still_read() {
    let mut options = Options::default();
    options.set(Toggle::InvertY, true);
    options.set(Toggle::Qol(Fix::SkipModifiedFood), false);
    options.set(Toggle::Qol(Fix::JesusMode), true);
    options.show_names = ShowNames::Last;
    options.loot_no_drop = LootNoDrop::AskUnusable;
    options.luclin_models.set(6, 1, Some(true));
    options.luclin_models.set(1, 0, Some(false));
    options.luclin_models.all_off = true;
    options.chat_filters.set(
        eq_network_game::filters::FilterCategory::Auctions,
        eq_network_game::filters::FilterMode::Hide,
    );
    options.attack_on_assist = true;
    options.track_sort = TrackSort::ReverseDistance;
    options.track_filter = TrackFilter(0x21);
    options.track_players = TrackPlayers::Group;
    options.channel_autojoin = AutoJoin::new(" general, trade:secret ");
    let text = options.text();
    assert!(text.contains("luclin_models = DAF\n"));
    assert!(text.contains("classic_models = HUM\n"));
    assert!(text.contains("all_luclin_models_off = true\n"));
    // A file's false keeps over an ini seed's true, through a save.
    let mut seed = Options::default();
    seed.luclin_models.all_off = true;
    let mut kept = Options::read("all_luclin_models_off = false\n", seed);
    assert!(!kept.luclin_models.all_off);
    kept = Options::read(&kept.text(), seed);
    assert!(!kept.luclin_models.all_off);
    assert!(kept.text().contains("all_luclin_models_off = false\n"));
    assert!(text.starts_with(HEADER));
    assert!(text.contains("invert_y = true\n"));
    assert!(text.contains("skip_modified_food = false\n"));
    assert!(text.contains("jesus_mode = true\n"));
    assert!(text.contains("hidden_windows = false\n"));
    assert!(text.contains("show_names = 2\n"));
    assert!(text.contains("loot_no_drop = 1\n"));
    assert!(text.contains("Channel04 = 0\n"));
    assert!(text.contains("attack_on_assist = true\n"));
    assert!(text.contains("track_sort = RDISTANCE\n"));
    assert!(text.contains("track_filter = 33\n"));
    assert!(text.contains("track_players = GROUP\n"));
    assert!(text.contains("channel_autojoin = general, trade:secret\n"));
    assert_eq!(Options::read(&text, Options::default()), options);
    // Not set, it isn't written, and the installation's keys stay the
    // defaults (6.616 H2).
    assert!(!Options::default().text().contains("channel_autojoin"));
    assert_eq!(AutoJoin::new("  "), None);
    assert_eq!(AutoJoin::new(&"a".repeat(AutoJoin::MAX + 1)), None);
    assert_eq!(AutoJoin::new("a\nb"), None);
    // A file from before the QoL page keeps its choices there.
    let before = Options::read(
        "# eq-client options v1\nskip_modified_food = false\nhidden_windows = true\n",
        Options::default(),
    );
    assert!(!before.qol.on(Fix::SkipModifiedFood));
    assert!(!before.qol.on(Fix::JesusMode));
    assert!(before.get(Toggle::Qol(Fix::HiddenWindows)));
    // Unknown names, bad values and missing options keep the defaults.
    let defaults = Options {
        pet_window_popup: false,
        ..Options::default()
    };
    let old = "# eq-client options v1\nwheel_zoom = false\nshiny = true\ntarget_ring = maybe\nshow_names = 9\n";
    let read = Options::read(old, defaults);
    assert!(!read.wheel_zoom);
    assert!(read.target_ring);
    assert!(!read.pet_window_popup);
    assert_eq!(read.show_names, ShowNames::Everything);
    let off = Options::read("show_names = off\n", defaults);
    assert_eq!(off.show_names, ShowNames::Off);
}

#[test]
fn keep_camping_when_hit_round_trips_independently_of_stay_sitting_when_hit() {
    let keep = Toggle::Qol(Fix::KeepCampingWhenHit);
    let stand = Toggle::Qol(Fix::StaySittingWhenHit);
    let mut options = Options::read("stand_when_hit = true\n", Options::default());
    assert!(!options.get(keep));
    options.set(keep, true);
    let restored = Options::read(&options.text(), Options::default());
    assert!(restored.get(keep));
    assert!(!restored.get(stand));
    assert_eq!(keep.needs(), Some(crate::Capability::GameplayDepartures));
}

#[test]
fn melee_positioning_is_default_off_and_saved_per_character() {
    let mut options = Options::default();
    let toggle = Toggle::Qol(Fix::MeleePositioning);
    assert!(!options.get(toggle));
    assert!(!Options::read("", options).get(toggle));
    options.set(toggle, true);
    assert!(options.text().contains("melee_positioning = true\n"));
    assert!(Options::read(&options.text(), Options::default()).get(toggle));
    assert_eq!(toggle.needs(), Some(crate::Capability::GameplayDepartures));
}

/// The chat font size, the pointer speed and the colours `/chatfontsize`,
/// `/mousespeed` and `/usercolor` set keep to the file (6.525).
#[test]
fn chat_settings_keep_to_their_file() {
    let mut options = Options::default();
    options.set(Toggle::CombatMusic, false);
    options.chat_font_size = Some(4);
    options.mouse_pointer_speed = Some(1.5);
    options.user_colors[12] = Some([1, 2, 3]);
    options.user_colors[86] = Some([255, 0, 9]);
    let text = options.text();
    assert!(text.contains("combat_music = false\n"));
    assert!(text.contains("chat_font_size = 4\n"));
    assert!(text.contains("mouse_pointer_speed = 1.5\n"));
    assert!(text.contains("user_color_12 = 1 2 3\n"));
    assert_eq!(Options::read(&text, Options::default()), options);
    // What no slot or range takes keeps the default.
    let read = Options::read(
        "chat_font_size = 9\nmouse_pointer_speed = inf\nuser_color_87 = 1 2 3\nuser_color_5 = 1 2\n",
        Options::default(),
    );
    assert_eq!(read, Options::default());
}

#[test]
fn sliders_keep_their_values_and_stop_where_their_labels_say() {
    let mut options = Options::default();
    options.set_level(Level::ClipPlane, 40);
    options.set_level(Level::MaxFps, 0);
    let text = options.text();
    assert!(text.contains("clip_plane = 40\n") && text.contains("max_fps = 0\n"));
    assert_eq!(Options::read(&text, Options::default()), options);
    // Values a slider cannot hold keep the default.
    let read = Options::read(
        "clip_plane = 300\nmouse_sensitivity = x\n",
        Options::default(),
    );
    assert_eq!((read.clip_plane, read.mouse_sensitivity), (100, 43));
    // The far right of Max FPS leaves the rate to the display.
    assert_eq!(Level::MaxFps.at(1.0), 0);
    assert_eq!(Level::MaxFps.at(0.0), 10);
    assert_eq!(Level::MaxFps.words(0), "Display");
    assert_eq!(Level::MaxFps.at(Level::MaxFps.fraction(60)), 60);
    assert_eq!(Level::ClipPlane.at(0.404), 40);
    assert_eq!(Level::ClipPlane.words(40), "40 %");
    assert_eq!(Options::default().frame_cap(), Some(60));
    assert_eq!(options.frame_cap(), None);
    // The program's curve, in its eight steps: a drag across the whole
    // screen turns half a turn at sensitivity 1 (0) and two at 8 (100),
    // and the default is its 4, 0.5 + 1.5 × 3/7 (R49-24 d).
    let mut quick = Options::default();
    let across = |options: &Options| options.turn_per_pixel(1_000.0) * 1_000.0;
    let turn = std::f32::consts::TAU;
    let at = |step: f32| (0.5 + 1.5 * (step - 1.0) / 7.0) * turn;
    assert!((across(&quick) - at(4.0)).abs() < 1e-4);
    assert_eq!(Level::MouseSensitivity.words(quick.mouse_sensitivity), "4");
    quick.set_level(Level::MouseSensitivity, 0);
    assert!((across(&quick) - 0.5 * turn).abs() < 1e-4);
    quick.set_level(Level::MouseSensitivity, 100);
    assert!((across(&quick) - 2.0 * turn).abs() < 1e-4);
    // A saved 50, the old default, is the program's default 4; other
    // shares take the nearest step, and the ini's sevenths their own.
    quick.set_level(Level::MouseSensitivity, 50);
    assert!((across(&quick) - at(4.0)).abs() < 1e-4);
    quick.set_level(Level::MouseSensitivity, 51);
    assert!((across(&quick) - at(5.0)).abs() < 1e-4);
    for step in 1..=8_u16 {
        assert_eq!(mouse_step((step - 1) * 100 / 7), step);
    }
    // The same drag on a screen twice as wide turns half as far.
    assert!((quick.turn_per_pixel(2_000.0) * 2.0 - quick.turn_per_pixel(1_000.0)).abs() < 1e-7);
    assert!(quick.turn_per_pixel(0.0).abs() < f32::EPSILON);
    // The scene always draws at least a twentieth of the way; how far
    // that is, each client generation's far plane says.
    options.set_level(Level::ClipPlane, 0);
    assert!((options.clip_share() - 0.05).abs() < f32::EPSILON);
    options.set_level(Level::ClipPlane, 50);
    assert!((options.clip_share() - 0.5).abs() < f32::EPSILON);
}

#[test]
fn the_interface_scale_runs_from_half_to_double_in_fives_and_starts_at_the_desktops() {
    assert_eq!(Options::default().ui_scale, 100);
    assert_eq!(Level::UiScale.at(0.0), 50);
    assert_eq!(Level::UiScale.at(1.0), 200);
    assert_eq!(Level::UiScale.at(Level::UiScale.fraction(150)), 150);
    // Between stops, the nearest.
    assert_eq!(Level::UiScale.at(Level::UiScale.fraction(100) + 0.01), 100);
    assert_eq!(Level::UiScale.words(125), "125 %");
    assert!(Level::UiScale.rescales_layout());
    assert!(
        Level::ALL
            .into_iter()
            .filter(|level| *level != Level::UiScale)
            .all(|level| !level.rescales_layout())
    );
    let mut options = Options::default();
    options.set_level(Level::UiScale, 175);
    let text = options.text();
    assert!(text.contains("ui_scale = 175\n"));
    assert_eq!(Options::read(&text, Options::default()), options);
    // A scale the slider cannot hold keeps the default.
    for bad in ["ui_scale = 20\n", "ui_scale = 500\n", "ui_scale = big\n"] {
        assert_eq!(Options::read(bad, Options::default()).ui_scale, 100);
    }
}

#[test]
fn general_options_start_with_help_channels_and_half_volume_until_overridden() {
    let defaults = Options::default();
    let first = Options::read("", defaults);
    assert!(first.target_click_help);
    assert!(first.join_general_channels);
    assert!(first.tell_windows);
    assert_eq!(first.sound_realism, 5);
    assert_eq!(first.sound_volume, 50);
    assert_eq!(first.music_volume, 50);
    assert_eq!(first.no_safe_drop, NoSafeDrop::Ask);
    assert_eq!(first.player_trade, PlayerTrade::Everyone);
    assert!(!first.fast_item_destroy);

    let saved = Options::read(
        "target_click_help = false\njoin_general_channels = false\ntell_windows = false\n\
         sound_realism = 0\nsound_volume = 100\nmusic_volume = 0\n",
        defaults,
    );
    assert!(!saved.target_click_help);
    assert!(!saved.join_general_channels);
    assert!(!saved.tell_windows);
    assert_eq!(saved.sound_realism, 0);
    assert_eq!(saved.sound_volume, 100);
    assert_eq!(saved.music_volume, 0);
    assert_eq!(Options::read(&saved.text(), defaults), saved);
}

#[test]
fn sound_realism_starts_at_five_percent_and_persists_native_stops() {
    let level = Level::SoundRealism;
    let defaults = Options::default();
    assert_eq!(defaults.level(level), 5);
    assert_eq!(level.at(0.48), 50);
    assert_eq!(level.at(1.0), 100);
    assert_eq!(level.words(65), "65 %");
    let mut options = defaults;
    options.set_level(level, 65);
    assert_eq!(Options::read(&options.text(), defaults).level(level), 65);
    assert_eq!(
        Options::read("sound_realism = 64\n", defaults).level(level),
        5
    );
}

#[test]
fn skipping_modified_food_is_what_the_session_eats() {
    let mut options = Options::default();
    assert_eq!(options.auto_eat(), AutoEat::Plain);
    options.set(Toggle::Qol(Fix::SkipModifiedFood), false);
    assert_eq!(options.auto_eat(), AutoEat::Anything);
    assert!(!options.get(Toggle::Qol(Fix::SkipModifiedFood)));
}

#[test]
fn social_preferences_round_trip_in_character_options() {
    for policy in [
        PlayerTrade::Everyone,
        PlayerTrade::PartyOnly,
        PlayerTrade::NoOne,
    ] {
        let expected = Options {
            player_trade: policy,
            receive_guild_invites: false,
            join_general_channels: false,
            ..Options::default()
        };
        assert_eq!(
            Options::read(&expected.text(), Options::default()),
            expected
        );
    }
}

#[test]
fn run_speed_migrates_the_checkbox_and_round_trips_in_hundredths() {
    let level = Level::RunSpeed;
    let defaults = Options::default();
    assert_eq!(defaults.level(level), 100);
    assert_eq!(level.at(0.0), 100);
    assert_eq!(level.at(0.5), 120);
    assert_eq!(level.at(1.0), 140);
    assert_eq!(level.at(f32::NAN), 100);
    assert_eq!(level.at(f32::INFINITY), 100);
    assert_eq!(level.at(level.fraction(121)), 121);
    assert_eq!(level.words(100), "1.00x");
    assert_eq!(level.words(121), "1.21x");
    assert_eq!(level.words(140), "1.40x");
    for (saved, percent) in [("false", 100), ("true", 110), ("120", 120), ("140", 140)] {
        let read = Options::read(&format!("run_boost = {saved}\n"), defaults);
        assert_eq!(read.level(level), percent);
        assert!(read.text().contains(&format!("run_boost = {percent}\n")));
        assert_eq!(Options::read(&read.text(), defaults), read);
    }
    let mut selected = defaults;
    selected.set_level(level, 120);
    for invalid in ["99", "141", "-100", "NaN", "inf", "1.40"] {
        let text = format!("run_boost = {invalid}\n");
        assert_eq!(Options::read(&text, defaults).level(level), 100);
        assert_eq!(Options::read(&text, selected).level(level), 120);
    }
    selected.set_level(level, 141);
    assert_eq!(selected.level(level), 120);
}

#[test]
fn every_option_has_a_name_of_its_own() {
    // Every fix's name counts, a fix that is always on too, so it can
    // become a setting without taking another option's name.
    let mut keys: Vec<_> = Toggle::OFFICIAL
        .iter()
        .map(|toggle| toggle.key())
        .chain(Fix::ALL.iter().map(|fix| fix.key()))
        .chain(Level::ALL.iter().map(|level| level.key()))
        .chain([SHOW_NAMES])
        .collect();
    let count = keys.len();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), count);
    assert_eq!(
        Toggle::ReceiveGuildInvites.needs(),
        Some(Capability::GuildRoster)
    );
    assert_eq!(
        Toggle::JoinGeneralChannels.needs(),
        Some(Capability::ChatChannels)
    );
    assert_eq!(
        Toggle::Qol(Fix::SkipModifiedFood).needs(),
        Some(Capability::Meals)
    );
    assert_eq!(
        Toggle::all().count(),
        Toggle::OFFICIAL.len() + Fix::settings().count()
    );
}

#[test]
fn combat_text_colors_keep_the_original_defaults_and_round_trip() {
    let defaults = Options::default();
    assert_eq!(defaults.combat_text_outgoing, [100, 90, 30]);
    assert_eq!(defaults.combat_text_incoming, [100, 30, 25]);
    for fix in [Fix::BetterWater, Fix::RichLighting, Fix::FloatingCombatText] {
        assert!(defaults.qol.on(fix));
        let mut disabled = defaults;
        disabled.qol.set(fix, false);
        assert!(!Options::read(&disabled.text(), defaults).qol.on(fix));
    }
    let levels = [
        Level::CombatTextOutgoingRed,
        Level::CombatTextOutgoingGreen,
        Level::CombatTextOutgoingBlue,
        Level::CombatTextIncomingRed,
        Level::CombatTextIncomingGreen,
        Level::CombatTextIncomingBlue,
    ];
    let mut changed = defaults;
    for (index, level) in levels.into_iter().enumerate() {
        let value = u16::try_from(index * 17).unwrap();
        changed.set_level(level, value);
        assert_eq!(level.at(level.fraction(value)), value);
        assert_eq!(level.words(value), format!("{value} %"));
        assert_eq!(
            Options::read(&format!("{} = 101", level.key()), defaults),
            defaults
        );
    }
    assert_eq!(Options::read(&changed.text(), defaults), changed);
}

#[test]
fn window_appearance_overrides_only_round_trip_edited_properties() {
    let defaults = Options::default();
    for level in [
        Level::FadeDelay,
        Level::FadeDuration,
        Level::WindowAlpha,
        Level::FadeToAlpha,
    ] {
        assert!(!defaults.text().contains(level.key()));
        let mut edited = defaults;
        edited.set_level(level, level.at(0.5));
        assert_eq!(Options::read(&edited.text(), defaults), edited);
    }
    assert_eq!(Level::WindowAlpha.at(0.0), 255);
    assert_eq!(Level::WindowAlpha.words(255), "0 %");
    assert_eq!(Level::FadeToAlpha.words(0), "100 %");
    assert_eq!(Level::FadeDuration.words(500), "0.5");
    assert!(defaults.allow_auto_duck);
    assert!(!defaults.fast_item_destroy);
}

#[test]
fn fps_visibility_defaults_off_and_round_trips_with_the_other_options() {
    let defaults = Options::default();
    assert!(!defaults.qol.on(Fix::ShowFps));
    assert!(!Options::read("", defaults).qol.on(Fix::ShowFps));
    let mut saved = defaults;
    saved.set(Toggle::Qol(Fix::ShowFps), true);
    let restored = Options::read(&saved.text(), defaults);
    assert!(restored.qol.on(Fix::ShowFps));
    saved.set(Toggle::Qol(Fix::ShowFps), false);
    assert!(!Options::read(&saved.text(), defaults).qol.on(Fix::ShowFps));
    assert_eq!(Fix::from_key("show_fps"), Some(Fix::ShowFps));
    assert!(Fix::ShowFps.is_setting());
}

#[test]
fn extra_bag_slot_warning_color_is_red_until_a_profile_changes_it() {
    let defaults = Options::default();
    assert_eq!(defaults.bag_warning_color, [255, 0, 0]);
    let options = Options::read("bag_warning_color = 12 34 56", defaults);
    assert_eq!(options.bag_warning_color, [12, 34, 56]);
    assert_eq!(
        Options::read(&options.text(), defaults).bag_warning_color,
        [12, 34, 56]
    );
    assert_eq!(
        Options::read("bag_warning_color = 256 1 2", options).bag_warning_color,
        [12, 34, 56]
    );
}

#[test]
fn raid_class_colors_round_trip_and_bad_values_cannot_replace_known_preferences() {
    let mut defaults = Options::default();
    defaults.raid_class_colors[13] = [11, 22, 33];
    let options = Options::read(
        "raid_class_color_13 = 90 80 70\nraid_class_color_0 = 1 2 3\nraid_class_color_13 = 0 999 0\nraid_class_color_16 = 1 2 3\nraid_class_color_1 = 1 2 3 extra\n",
        defaults,
    );
    assert_eq!(options.raid_class_colors[13], [90, 80, 70]);
    assert_eq!(options.raid_class_colors[0], [1, 2, 3]);
    assert_eq!(options.raid_class_colors[1], [255; 3]);
    assert_eq!(
        Options::read(&options.text(), Options::default()).raid_class_colors,
        options.raid_class_colors
    );
}

#[test]
fn dangerous_inversions_migrate_each_saved_value_without_changing_behavior() {
    for (old_key, fix) in [
        ("stand_when_hit", Fix::StaySittingWhenHit),
        ("take_environmental_damage", Fix::IgnoreEnvironmentalDamage),
    ] {
        for old in [Some(true), Some(false), None] {
            let text = old.map_or_else(String::new, |on| format!("{old_key} = {on}\n"));
            let options = Options::read(&text, Options::default());
            let departure = !old.unwrap_or(true);
            assert_eq!(options.qol.on(fix), departure, "{old_key}: {old:?}");
            // The stand choice reaches ordinary movement unchanged; damage
            // reporting keeps its original positive eligibility predicate.
            match fix {
                Fix::StaySittingWhenHit => assert_eq!(
                    crate::movement::options(&options.qol)
                        .posture
                        .stay_seated_when_hit,
                    departure,
                ),
                Fix::IgnoreEnvironmentalDamage => {
                    assert_eq!(!options.qol.on(fix), old.unwrap_or(true));
                }
                _ => unreachable!(),
            }
            let saved = options.text();
            assert!(
                !saved
                    .lines()
                    .any(|line| line.starts_with(&format!("{old_key} =")))
            );
            assert!(saved.contains(&format!("{} = {departure}\n", fix.key())));
            assert_eq!(Options::read(&saved, Options::default()), options);
        }
    }
}

#[test]
fn current_dangerous_keys_win_over_legacy_keys_in_either_order() {
    for (old_key, fix) in [
        ("stand_when_hit", Fix::StaySittingWhenHit),
        ("take_environmental_damage", Fix::IgnoreEnvironmentalDamage),
    ] {
        for on in [false, true] {
            let old = format!("{old_key} = {on}\n");
            let new = format!("{} = {on}\n", fix.key());
            for text in [format!("{old}{new}"), format!("{new}{old}")] {
                assert_eq!(Options::read(&text, Options::default()).qol.on(fix), on);
            }
        }
        assert!(
            !Options::read(&format!("{old_key} = invalid\n"), Options::default())
                .qol
                .on(fix)
        );
    }
}
