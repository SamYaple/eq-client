#[test]
fn dotted_skin_names_remain_single_safe_directory_components() {
    for name in [
        "default",
        "Velious",
        "rustle2.4k",
        "Rustle v2.4_test-skin",
        "v2..4",
        "_",
        "-",
    ] {
        assert!(super::valid_skin(name), "{name:?}");
    }
    for name in [
        "",
        ".",
        "..",
        "...",
        " ",
        " . . ",
        ".. ",
        ". ",
        "../default",
        "..\\default",
        "a/../b",
        "a\\..\\b",
        "/absolute",
        "\\absolute",
        "C:skin",
        "C:\\skin",
        "\\\\server\\skin",
        "\\\\?\\C:\\skin",
        "skin:stream",
        "skin?",
        "skin*",
        "skin!",
        "skin\nname",
        "skin\tname",
        "sk\u{ed}n",
    ] {
        assert!(
            matches!(
                super::skin_file(std::path::Path::new(""), name, "EQUI.xml"),
                Err(super::UiLayoutError::InvalidSkin(_))
            ),
            "{name:?}"
        );
    }
}

#[test]
fn only_spellbook_classes_have_spell_gems() {
    use super::InstalledClient;
    for client in [InstalledClient::Titanium, InstalledClient::EqMac] {
        for class in 1..=16 {
            assert_eq!(
                client.spellbook_class(class),
                !matches!(class, 1 | 7 | 9 | 16)
            );
        }
        assert!(!client.spellbook_class(0));
        assert!(!client.spellbook_class(17));
    }
}

#[test]
fn an_installation_is_marked_by_files_only_its_generation_has() {
    let root = std::env::temp_dir().join(format!("install-markers-{}", std::process::id()));
    let folder = |name: &str, files: &[&str]| {
        let folder = root.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        for file in files {
            std::fs::write(folder.join(file), b"").unwrap();
        }
        folder
    };
    let shared = ["eqgame.exe", "spells_en.txt", "eqstr_en.txt", "eqhost.txt"];
    let titanium = folder(
        "titanium",
        &[&shared[..], &["Spells_US.txt", "zone.EQG"]].concat(),
    );
    let mac = folder("mac", &[&shared[..], &["eqmac.exe", "eqgame.dll"]].concat());
    let both = folder(
        "both",
        &[&shared[..], &["spells_us.txt", "eqmac.exe"]].concat(),
    );
    let neither = folder("neither", &shared);
    let detected = [
        InstalledClient::detect(&titanium),
        InstalledClient::detect(&mac),
        InstalledClient::detect(&both),
        InstalledClient::detect(&neither),
        InstalledClient::detect(&root.join("missing")),
    ];
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(
        detected,
        [
            Detected::Clear(InstalledClient::Titanium),
            Detected::Clear(InstalledClient::EqMac),
            Detected::Ambiguous,
            Detected::Unclassified,
            Detected::Unclassified,
        ]
    );
}

#[test]
fn no_folder_is_ever_detected_as_rof2() {
    assert!(InstalledClient::Titanium.detectable());
    assert!(InstalledClient::EqMac.detectable());
    assert!(!InstalledClient::Rof2.detectable());
    let root = std::env::temp_dir().join(format!("install-rof2-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    // Files an RoF2 installation is likely to carry, none of them a marker.
    for file in [
        "eqgame.exe",
        "spells_en.txt",
        "eqstr_en.txt",
        "eqhost.txt",
        "dbstr_us.txt",
    ] {
        std::fs::write(root.join(file), b"").unwrap();
    }
    let detected = InstalledClient::detect(&root);
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(detected, Detected::Unclassified);
}

#[test]
fn every_generation_has_its_place_in_detection_order() {
    // A new generation fails to compile here until it has its own place,
    // and then fails until `ALL` holds it there, so detection checks its
    // markers.
    let place = |client: InstalledClient| match client {
        InstalledClient::Titanium => 0,
        InstalledClient::EqMac => 1,
        InstalledClient::Rof2 => 2,
    };
    for (index, client) in InstalledClient::ALL.into_iter().enumerate() {
        assert_eq!(place(client), index, "{client:?}");
    }
    for client in [
        InstalledClient::Titanium,
        InstalledClient::EqMac,
        InstalledClient::Rof2,
    ] {
        assert_eq!(InstalledClient::ALL.get(place(client)), Some(&client));
    }
}

use super::*;

#[test]
fn the_colors_page_keeps_each_kinds_colour_whole() {
    let colors = text_colors_from_ini(
        "[Defaults]\nUser_1_Red=9\n[TextColors]\nUser_1_Red=255\nUser_1_Green=10\n\
             User_1_Blue=0\nUser_2_Red=1\nUser_2_Green=2\nUser_80_Red=7\nUser_80_Green=8\n\
             User_80_Blue=9\n[Next]\nUser_3_Red=1\n",
    );
    // Say is 256, and System 335; a colour missing a part is none.
    assert_eq!(colors, [(256, [255, 10, 0]), (335, [7, 8, 9])]);
}

#[test]
fn a_windows_section_gives_its_background_and_fading() {
    let looks = looks_from_ini(
        "[Main]\nUISkin=default\n[MainChat]\nXPos1280x720=10\nAlpha=230\nFades=false\n\
             FadeToAlpha=200\nDelay=1000\nDuration=250\nBGType=2\nBGTint.red=0\n\
             BGTint.green=0\nBGTint.blue=0\n[PlayerWindow]\nAlpha=255\nBGType=1\n",
    );
    assert_eq!(
        looks,
        [
            WindowLook {
                window: "MainChat".into(),
                alpha: 230,
                fades: false,
                fade_to_alpha: 200,
                delay_ms: 1000,
                duration_ms: 250,
                flat: true,
                tint: [0, 0, 0],
            },
            // What a window does not say is the client's default.
            WindowLook::new("PlayerWindow"),
        ]
    );
}

#[test]
fn titanium_window_look_and_lock_defaults_yield_to_individual_character_keys() {
    let install = std::env::temp_dir().join(format!("eq-window-defaults-{}", std::process::id()));
    std::fs::create_dir_all(install.join("uifiles/velious")).unwrap();
    std::fs::write(install.join("defaults.ini"), "[ActionsWindow]\nAlpha=97\nFadeToAlpha=22\nFades=false\nBGType=2\nBGTint.red=11\nLocked=true\nXPos1920x1200=1700\nYPos1920x1200=1000\n").unwrap();
    // A skin-folder file is not a verified fallback for the top-level reader.
    std::fs::write(
        install.join("uifiles/velious/defaults.ini"),
        "[ActionsWindow]\nAlpha=1\nLocked=false\n",
    )
    .unwrap();
    let settings = InstalledClient::Titanium.settings(&install);
    let first = settings.window_looks("Example", "World");
    assert_eq!(first[0].alpha, 97);
    assert_eq!(first[0].fade_to_alpha, 22);
    assert!(!first[0].fades);
    assert!(first[0].flat);
    assert_eq!(first[0].tint, [11, 255, 255]);
    assert_eq!(
        settings.window_locks("Example", "World"),
        [("ActionsWindow".into(), true)]
    );
    std::fs::write(
        install.join("UI_Example_World.ini"),
        "[ActionsWindow]\nAlpha=43\nLocked=false\nXPos1920x1200=31\nYPos1920x1200=47\n",
    )
    .unwrap();
    let saved = settings.window_looks("Example", "World");
    assert_eq!(saved[0].alpha, 43);
    assert_eq!(saved[0].fade_to_alpha, 22);
    assert_eq!(
        settings.window_locks("Example", "World"),
        [("ActionsWindow".into(), false)]
    );
    assert_eq!(
        settings.window_positions("Example", "World"),
        [WindowPosition {
            window: "ActionsWindow".into(),
            screen: (1920, 1200),
            x: 31,
            y: 47
        }]
    );
    assert!(
        InstalledClient::EqMac
            .settings(&install)
            .window_defaults()
            .is_none()
    );
    assert_eq!(
        settings.window_looks("../escape", "World"),
        Vec::<WindowLook>::new()
    );
    std::fs::remove_dir_all(&install).unwrap();
}

#[test]
fn eqclient_ini_says_whether_the_chat_is_logged() {
    let log = |text| options_from_ini(text).log;
    assert_eq!(
        log("[Defaults]
Sound=TRUE
Log=TRUE
"),
        Some(true)
    );
    assert_eq!(
        log("[defaults]
log = false
"),
        Some(false)
    );
    // Another section's Log, or none at all, says nothing.
    assert_eq!(
        log("[Other]
Log=TRUE
"),
        None
    );
    assert_eq!(
        log("[Defaults]
Log=maybe
"),
        None
    );
}

#[test]
fn particle_options_keep_the_three_installed_groups_independent() {
    let prefs = options_from_ini(
        "[Defaults]\nSpellParticleOpacity=0.45\nSpellParticleDensity=0.25\nEnvironmentParticleNearClipPlane=6.0\nActorParticleCastFilter=18\nActorParticleOpacity=nan\n",
    );
    assert_eq!(
        prefs.particles,
        [
            ParticleOptions {
                opacity: Some(45),
                density: Some(1),
                ..ParticleOptions::default()
            },
            ParticleOptions {
                near_clip: Some(2),
                ..ParticleOptions::default()
            },
            ParticleOptions {
                filter: Some(5),
                ..ParticleOptions::default()
            }
        ]
    );
}

#[test]
fn spell_effects_preference_uses_its_flag_then_density_fallback() {
    let effects = |text| options_from_ini(text).spell_effects;
    assert_eq!(
        effects("[Defaults]\nShowSpellEffects=FALSE\nSpellParticleDensity=5\n"),
        Some(false)
    );
    assert_eq!(
        effects("[Defaults]\nShowSpellEffects=TRUE\nSpellParticleDensity=0\n"),
        Some(true)
    );
    assert_eq!(effects("[Defaults]\nSpellParticleDensity=0\n"), Some(false));
    assert_eq!(effects("[Defaults]\nSpellParticleDensity=5\n"), Some(true));
    assert_eq!(effects("[Other]\nShowSpellEffects=FALSE\n"), None);
    assert_eq!(effects("[Defaults]\nShowSpellEffects=maybe\n"), None);
}

#[test]
fn an_ini_key_is_set_in_its_section_and_nothing_else_moves() {
    let set = |text| set_ini_value(text, "Defaults", "LastSysInfoDate", "1700000000");
    // A key the section already holds keeps its place and its line's
    // turn; the section keeps its other keys.
    assert_eq!(
        set("[Defaults]\nLog=1\nLastSysInfoDate=99\n[Other]\nLog=2\n"),
        "[Defaults]\nLog=1\nLastSysInfoDate=1700000000\n[Other]\nLog=2\n"
    );
    // A section without the key gains it at the section's end, before
    // whatever section comes next.
    assert_eq!(
        set("[Defaults]\nLog=1\n[Other]\nLog=2\n"),
        "[Defaults]\nLog=1\nLastSysInfoDate=1700000000\n[Other]\nLog=2\n"
    );
    // A missing section is added at the text's end, and a missing file
    // begins with just the section and its key.
    assert_eq!(
        set("[Other]\nLog=2\n"),
        "[Other]\nLog=2\n[Defaults]\nLastSysInfoDate=1700000000\n"
    );
    assert_eq!(set(""), "[Defaults]\nLastSysInfoDate=1700000000\n");
    // Section and key are matched as `ini_value` matches them.
    assert_eq!(
        set("[defaults]\nlastsysinfodate=99\n"),
        "[defaults]\nLastSysInfoDate=1700000000\n"
    );
}

#[test]
fn the_machine_report_date_is_read_from_the_install_and_kept_in_our_own_folder() {
    let root = std::env::temp_dir().join(format!("eq-ui-sysinfo-{}", std::process::id()));
    let (install, ours) = (root.join("install"), root.join("settings"));
    std::fs::create_dir_all(&install).expect("temporary install");
    let settings = InstalledClient::Titanium.settings(&install);
    // An install that never reported says nothing; defaults.ini answers
    // where eqclient.ini has no such key, and eqclient.ini wins.
    std::fs::write(install.join("eqclient.ini"), "[Defaults]\nLog=TRUE\n").expect("ini");
    assert_eq!(settings.last_sysinfo_date(), None);
    std::fs::write(
        install.join("defaults.ini"),
        "[Defaults]\nLastSysInfoDate=7\n",
    )
    .expect("defaults");
    assert_eq!(settings.last_sysinfo_date(), Some(7));
    std::fs::write(
        install.join("eqclient.ini"),
        "[Defaults]\nLog=TRUE\nLastSysInfoDate=9\n",
    )
    .expect("ini");
    assert_eq!(settings.last_sysinfo_date(), Some(9));
    // The bug report's question is asked until SendSystemInfo is 1.
    assert!(!settings.sends_system_info());
    std::fs::write(
        install.join("eqclient.ini"),
        "[Defaults]\nSendSystemInfo=0\nLastSysInfoDate=9\n",
    )
    .expect("ini");
    assert!(!settings.sends_system_info());
    std::fs::write(
        install.join("eqclient.ini"),
        "[Defaults]\nSendSystemInfo=1\nLastSysInfoDate=9\n",
    )
    .expect("ini");
    assert!(settings.sends_system_info());
    assert!(
        !InstalledClient::Titanium
            .settings(&root.join("missing"))
            .sends_system_info()
    );
    // Ours is kept in our own folder, made where missing, and replaced
    // in place; the installed files are left exactly as they were.
    let official = std::fs::read(install.join("eqclient.ini")).expect("ini");
    assert_eq!(own_last_sysinfo_date(&ours), None);
    keep_last_sysinfo_date(&ours, 1_700_000_000).expect("stamp");
    keep_last_sysinfo_date(&ours, 1_700_000_604).expect("stamp");
    assert_eq!(own_last_sysinfo_date(&ours), Some(1_700_000_604));
    let text = std::fs::read_to_string(ours.join("eqclient.ini")).expect("ours");
    assert_eq!(text.matches("LastSysInfoDate").count(), 1);
    assert_eq!(
        std::fs::read(install.join("eqclient.ini")).expect("ini"),
        official
    );
    std::fs::remove_dir_all(&root).expect("cleaned");
}

#[test]
fn a_character_file_keeps_its_friends_and_ignores_with_empty_slots_starred() {
    let (friends, ignored) = character_contacts_from_ini(&format!(
        "[Friends]\nFriend0=Alpha\nFriend1=*NULL*\nFriend2=*anything\nFriend99=beta\nFriend100=Late\n[Ignored]\nIgnored0={}\n",
        "y".repeat(40)
    ));
    assert_eq!(friends, ["Alpha", "beta"]);
    assert_eq!(ignored, ["y".repeat(31)]);
}

#[test]
fn a_character_file_keeps_its_chosen_abilities_and_a_star_leaves_a_button_as_it_was() {
    let choices = ability_choices_from_ini(
        "[Abilities]\nAbility1=55\nAbility2=-1\nAbility3=*NULL*\nAbility4=Fishing\nAbility6= 62 \nAbility7=9\n[CombatSkills]\nCombatSkill1=30\nCombatSkill4=105\n",
    );
    assert_eq!(
        choices.abilities,
        [Some(55), Some(-1), None, None, None, Some(62)]
    );
    assert_eq!(choices.combat, [Some(30), None, None, Some(105)]);
    assert_eq!(ability_choices_from_ini(""), AbilityChoices::default());
}

#[test]
fn eqclient_ini_gives_new_characters_their_default_friends_and_ignores() {
    let (friends, ignored) = default_contacts_from_ini(&format!(
        "[Options]\nFriend00=Alpha\nFriend01=\nFriend19=beta\nFriend20=Late\nIgnore05= Pest \nIgnore07={}\n",
        "x".repeat(70)
    ));
    assert_eq!(friends, ["Alpha", "beta"]);
    assert_eq!(ignored, ["Pest".to_owned(), "x".repeat(63)]);
    assert_eq!(
        default_contacts_from_ini("[Defaults]\nFriend00=Alpha\n"),
        (vec![], vec![])
    );
}

#[test]
fn eqclient_ini_inspect_others_is_on_by_its_first_letter_and_when_missing() {
    let read = |value: &str| {
        options_from_ini(&format!("[Defaults]\nInspectOthers={value}\n")).inspect_others
    };
    for on in ["TRUE", "true", "1", "Turnip"] {
        assert_eq!(read(on), Some(true), "{on}");
    }
    for off in ["FALSE", "0", "yes", ""] {
        assert_eq!(read(off), Some(false), "{off:?}");
    }
    // Missing: the client's own default, which is on, stands.
    assert_eq!(options_from_ini("[Defaults]\n").inspect_others, None);
}

#[test]
fn eqclient_ini_show_totd_is_on_for_a_non_zero_number() {
    let read =
        |value: &str| options_from_ini(&format!("[Tips]\nShowTOTD={value}\n")).show_tip_of_the_day;
    assert_eq!(read("1"), Some(true));
    assert_eq!(read(" 01"), Some(true));
    assert_eq!(read("-2"), Some(true));
    assert_eq!(read("0"), Some(false));
    assert_eq!(read("TRUE"), Some(false));
    assert_eq!(options_from_ini("[Tips]\n").show_tip_of_the_day, None);
}

#[test]
fn eqclient_ini_show_alarm_window_is_on_by_its_first_letter_and_when_missing() {
    let read = |value: &str| {
        options_from_ini(&format!("[Defaults]\nShowAlarmWindow={value}\n")).show_alarm_window
    };
    for on in ["TRUE", "t", "1"] {
        assert_eq!(read(on), Some(true), "{on}");
    }
    for off in ["FALSE", "0", ""] {
        assert_eq!(read(off), Some(false), "{off:?}");
    }
    assert_eq!(options_from_ini("[Defaults]\n").show_alarm_window, None);
}

#[test]
fn eqclient_ini_news_keeps_the_last_article_read_and_automatic() {
    let news = options_from_ini("[News]\nLastRead=4353CF50\nAutomatic=0\n");
    assert_eq!(news.news_last_read, Some(0x4353_cf50));
    assert_eq!(news.news_automatic, Some(false));
    let missing = options_from_ini("[News]\n");
    assert_eq!(
        (missing.news_last_read, missing.news_automatic),
        (None, None)
    );
}

#[test]
fn general_help_preferences_distinguish_missing_values_from_explicit_choices() {
    let read = options_from_ini("[Defaults]\nLeftClickTargetHelp=FALSE\nAutojoinHelp=0\n");
    assert_eq!(read.target_click_help, Some(false));
    assert_eq!(read.autojoin_help, Some(false));
    let read = options_from_ini("[Defaults]\nLeftClickTargetHelp=1\nAutojoinHelp=TRUE\n");
    assert_eq!(read.target_click_help, Some(true));
    assert_eq!(read.autojoin_help, Some(true));
    let read = options_from_ini("[Options]\nLeftClickTargetHelp=FALSE\nAutojoinHelp=0\n");
    assert_eq!(read.target_click_help, None);
    assert_eq!(read.autojoin_help, None);
}

#[test]
fn eqclient_ini_says_whether_music_ambient_and_combat_music_play() {
    let sound_realism = |ini| options_from_ini(ini).sound_realism;
    assert_eq!(sound_realism("[Options]\nRealism=9\n"), Some(9));
    assert_eq!(sound_realism("[Defaults]\nRealism=9\n"), None);
    assert_eq!(sound_realism("[Options]\nRealism=invalid\n"), None);
    let read = options_from_ini("[Defaults]\nMusic=0\nEnvSounds=FALSE\nCombatMusic=TRUE\n");
    assert_eq!(
        (read.music, read.env_sounds, read.combat_music),
        (Some(0), Some(false), Some(true))
    );
    let missing = options_from_ini("[Defaults]\nSound=TRUE\n");
    assert_eq!(
        (missing.music, missing.env_sounds, missing.combat_music),
        (None, None, None)
    );
}

#[test]
fn eqclient_ini_says_whether_sounds_play() {
    let sound = |text| options_from_ini(text).sound;
    assert_eq!(sound("[Defaults]\nSound=TRUE\nSoundVolume=0\n"), Some(true));
    assert_eq!(sound("[Defaults]\nSound=FALSE\n"), Some(false));
    assert_eq!(sound("[Options]\nSound=TRUE\n"), None);
}

#[test]
fn eqclient_ini_says_whose_names_show_and_how_far_and_fast_the_view_goes() {
    assert_eq!(
        options_from_ini(
            "[Defaults]
ShowNamesLevel=4
[Options]
PCNames=1
NPCNames=0
ClipPlane=15
MaxFPS=100
MouseSensitivity=4
LookSpring=1
MouseRightHanded=0
"
        ),
        OfficialOptions {
            log: None,
            allow_auto_stand: None,
            allow_auto_duck: None,
            sound: None,
            music: None,
            env_sounds: None,
            combat_music: None,
            sound_realism: None,
            inspect_others: None,
            show_alarm_window: None,
            show_tip_of_the_day: None,
            news_last_read: None,
            news_automatic: None,
            screenshot_type: None,
            screenshot_number: None,
            show_grass: None,
            reverse_sound: None,
            inventory_labels: None,
            sound_mix_ahead: None,
            proper_tinting: None,
            spell_effects: None,
            particles: [ParticleOptions::default(); 3],
            pc_names: Some(true),
            npc_names: Some(false),
            show_names_level: Some(4),
            clip_plane: Some(15),
            max_fps: Some(100),
            mouse_sensitivity: Some(4),
            look_spring: Some(true),
            mouse_right_handed: Some(false),
            loot_no_drop: None,
            luclin_models: [None; 28],
            all_luclin_models_off: None,
            attack_on_assist: None,
            no_safe_drop: None,
            track_sort: None,
            track_filter: None,
            track_players: None,
            channel_autojoin: None,
            guild_invites: None,
            player_trade: None,
            autojoin_help: None,
            target_click_help: None,
        }
    );
    assert_eq!(options_from_ini(""), OfficialOptions::default());
    let posture = options_from_ini("[Defaults]\nAllowAutoStand=1\nAllowAutoDuck=0\n");
    assert_eq!(
        (posture.allow_auto_stand, posture.allow_auto_duck),
        (Some(true), Some(false))
    );
    assert_eq!(
        options_from_ini("[Defaults]\nAllowAutoStand=0\n").allow_auto_stand,
        Some(false)
    );
    assert_eq!(
        options_from_ini("[Defaults]\nAllowAutoStand=TRUE\n").allow_auto_stand,
        Some(true)
    );
    let track = options_from_ini(
        "[Defaults]\nTrackSortType=rdistance\nTrackFilterType=5\nTrackPlayers=GROUP\n",
    );
    assert_eq!(
        (track.track_sort, track.track_filter, track.track_players),
        (Some("RDISTANCE"), Some(5), Some('G'))
    );
    assert_eq!(
        options_from_ini("[Defaults]\nChannelAutoJoin= general, trade \n")
            .channel_autojoin
            .as_deref(),
        Some("general, trade")
    );
    assert_eq!(
        options_from_ini("[Defaults]\nAttackOnAssist=1\n").attack_on_assist,
        Some(true)
    );
    let loot = |text| options_from_ini(text).loot_no_drop;
    assert_eq!(loot("[Defaults]\nLootNoDrop=1\n"), Some(1));
    assert_eq!(loot("[Options]\nLootNoDrop=2\n"), Some(2));
    assert_eq!(loot("[Defaults]\nLootNoDrop=x\n"), None);
}

#[test]
fn eqclient_ini_seeds_only_the_luclin_models_it_names() {
    let read = options_from_ini(
        "[Defaults]\nUseLuclinHumanMale=TRUE\nUseLuclinDarkElfFemale=FALSE\nUseLuclinGnomeMale=maybe\nUseLuclinVahShirFemale=1x\nUseLuclinIksarMale=true\nUseLuclinTrollMale=0\nUseLuclinOgreMale=\nAllLuclinPcModelsOff=TRUE\n",
    );
    let said = |race, gender| {
        LUCLIN_MODEL_KEYS
            .iter()
            .position(|&(_, r, g)| (r, g) == (race, gender))
            .and_then(|index| read.luclin_models[index])
    };
    // On when the value starts with T, t or 1 (0x43ab98); off otherwise.
    assert_eq!(said(1, 0), Some(true));
    assert_eq!(said(130, 1), Some(true));
    assert_eq!(said(128, 0), Some(true));
    assert_eq!(said(6, 1), Some(false));
    assert_eq!(said(12, 0), Some(false));
    assert_eq!(said(9, 0), Some(false));
    assert_eq!(said(10, 0), Some(false));
    // A key not there says nothing.
    assert_eq!(said(1, 1), None);
    assert_eq!(read.luclin_models.iter().flatten().count(), 7);
    assert_eq!(read.all_luclin_models_off, Some(true));
    // In another section, the keys are not the choice.
    let elsewhere = options_from_ini("[Options]\nUseLuclinHumanMale=TRUE\n");
    assert!(elsewhere.luclin_models.iter().all(Option::is_none));
    assert_eq!(elsewhere.all_luclin_models_off, None);
    // The table holds the races the loader walks, both genders, no Froglok.
    assert_eq!(LUCLIN_MODEL_KEYS.len(), 28);
    assert!(LUCLIN_MODEL_KEYS.iter().all(|&(_, race, _)| race != 330));
    assert!(LUCLIN_MODEL_KEYS.contains(&("UseLuclinVahShirFemale", 130, 1)));
}

#[test]
fn a_characters_ini_holds_the_first_page_of_hotbuttons() {
    let text = "[Socials]\nPage1Button1Name=Wave\n[HotButtons]\nPage1Button1=H0\nPage1Button3=J29\nPage2Button1=H4\nPage1Button10=\n";
    assert_eq!(
        hotbuttons_from_ini(text),
        [(1, "H0".to_owned()), (3, "J29".to_owned())]
    );
    assert_eq!(hotbuttons_from_ini("").len(), 0);
    assert_eq!(
        InstalledClient::Titanium
            .settings(Path::new("."))
            .hotbuttons("../x", "World")
            .len(),
        0
    );
}

#[test]
fn all_hotbar_pages_preserve_explicit_empties_without_reading_other_bars() {
    let text = "[HotButtons]\nPage1Button1=H0\nPage2Button10=J29\nPage10Button1=H7\nPage3Button1=\nPage11Button1=H2\nPage2Button11=H3\n[HotButtons2]\nPage1Button2=H4\n";
    assert_eq!(
        hotbutton_pages_from_ini(text),
        [
            (1, 1, "H0".into()),
            (2, 10, "J29".into()),
            (3, 1, String::new()),
            (10, 1, "H7".into())
        ]
    );
    assert_eq!(
        InstalledClient::Titanium
            .settings(Path::new("."))
            .hotbutton_pages("../x", "World"),
        [] as [(u8, u8, String); 0]
    );
}

#[test]
fn only_a_checked_client_generation_has_its_settings_read() {
    let install = std::env::temp_dir().join(format!("eq-ui-generation-{}", std::process::id()));
    std::fs::create_dir_all(&install).unwrap();
    std::fs::write(install.join("eqclient.ini"), "[Defaults]\nLog=TRUE\n").unwrap();
    std::fs::write(
        install.join("UI_Example_ExampleWorld.ini"),
        "[Main]\nUISkin=velious\n[PlayerWindow]\nXPos1280x720=10\nYPos1280x720=20\n",
    )
    .unwrap();
    std::fs::write(
        install.join("Example_ExampleWorld.ini"),
        "[HotButtons]\nPage1Button1=H0\n",
    )
    .unwrap();
    std::fs::write(
        install.join("eqlsPlayerData.ini"),
        "[MISC]\nLastServerID=1\nLastServerName=ExampleWorld\n[PLAYER]\nUsername=example\n",
    )
    .unwrap();
    std::fs::write(
        install.join("eqhost.txt"),
        "[LoginServer]\nHost=localhost:5998\n",
    )
    .unwrap();
    let read = |client: InstalledClient| {
        let settings = client.settings(&install);
        (
            settings.options(),
            settings.chosen_skin("Example", "ExampleWorld"),
            settings.hotbuttons("Example", "ExampleWorld").len(),
            settings.window_positions("Example", "ExampleWorld").len(),
            settings.login(),
        )
    };
    let titanium = read(InstalledClient::Titanium);
    let eqmac = read(InstalledClient::EqMac);
    std::fs::remove_dir_all(&install).unwrap();
    assert_eq!(titanium.0.log, Some(true));
    assert_eq!(
        (titanium.1.as_deref(), titanium.2, titanium.3),
        (Some("velious"), 1, 1)
    );
    assert_eq!(
        titanium.4,
        LoginMemory {
            server: Some("localhost:5998".into()),
            account: Some("example".into()),
            world: Some("ExampleWorld".into()),
        }
    );
    // The same files in an EQMac installation are left unread.
    assert_eq!(
        eqmac,
        (
            OfficialOptions::default(),
            None,
            0,
            0,
            LoginMemory::default()
        )
    );
}

#[test]
fn window_shows_are_read_by_section() {
    let shows = shows_from_ini(
        "[Main]\nUISkin=default\n[GroupWindow]\nXPos1280x720=600\nShow=0\n\
             [PetInfoWindow]\nshow = 1\n[TargetWindow]\nShow=yes\nAlpha=255\n\
             [PlayerWindow]\nShow=1\nShow=0\n",
    );
    assert_eq!(
        shows,
        [
            ("GroupWindow".to_owned(), false),
            ("PetInfoWindow".to_owned(), true),
            ("PlayerWindow".to_owned(), false),
        ]
    );
}

#[test]
fn window_positions_pair_left_and_top_edges_by_screen_size() {
    let positions = positions_from_ini(
        "[Main]\nUISkin=default\n[PlayerWindow]\nXPos2560x1600=2022\nYPos2560x1600=2\n\
             XPos1280x720=600\n[TargetWindow]\nXPos1280x720=500\nYPos1280x720=16\nAlpha=255\n",
    );
    assert_eq!(
        positions,
        [
            WindowPosition {
                window: "PlayerWindow".into(),
                screen: (2560, 1600),
                x: 2022,
                y: 2,
            },
            WindowPosition {
                window: "TargetWindow".into(),
                screen: (1280, 720),
                x: 500,
                y: 16,
            },
        ]
    );
}

/// A synthetic window: slot `n` at (10 + 50n, 5 + 7n), 40 by 40, shown by one
/// page with a general inventory slot and an unrelated element to ignore.
fn window(slots: impl Iterator<Item = u16> + Clone) -> String {
    use std::fmt::Write;
    let mut xml = String::from("<?xml version=\"1.0\"?><XML><Schema xmlns=\"EverQuestData\"/>");
    for slot in slots.clone() {
        write!(
            xml,
            "<InvSlot item=\"S{slot}\"><Location><X>{}</X><Y>{}</Y></Location>\
                 <Size><CX>40</CX><CY>40</CY></Size><EQType>{slot}</EQType></InvSlot>",
            10 + 50 * u32::from(slot),
            5 + 7 * u32::from(slot)
        )
        .unwrap();
    }
    xml.push_str(
        "<InvSlot item=\"G\"><Location><X>1</X><Y>1</Y></Location>\
             <Size><CX>40</CX><CY>40</CY></Size><EQType>22</EQType></InvSlot>\
             <Label item=\"L\"><EQType>3</EQType></Label><Page item=\"P\">",
    );
    for slot in slots {
        write!(xml, "<Pieces>S{slot}</Pieces>").unwrap();
    }
    xml.push_str("<Pieces>G</Pieces><Pieces>L</Pieces></Page></XML>");
    xml
}

/// Adds a character view with class art at (100, 60) + (3, 11), 75 by 142.
fn with_character(xml: &str, art: bool) -> String {
    let art_piece = if art {
        "<Pieces>ClassAnim</Pieces>"
    } else {
        ""
    };
    xml.replacen(
        "<Page item=\"P\">",
        &format!(
            "<StaticAnimation item=\"ClassAnim\"><ScreenID>ClassAnim</ScreenID>\
                 <Location><X>3</X><Y>11</Y></Location><Size><CX>75</CX><CY>142</CY></Size>\
                 </StaticAnimation><Screen item=\"IW_CharacterView\">\
                 <ScreenID>IW_CharacterView</ScreenID><Location><X>100</X><Y>60</Y></Location>\
                 <Size><CX>85</CX><CY>168</CY></Size>{art_piece}</Screen>\
                 <Page item=\"P\"><Pieces>Screen:IW_CharacterView</Pieces>"
        ),
        1,
    )
}

#[test]
fn shown_equipment_slots_are_placed_relative_to_the_group() {
    let layout = equipment_from_xml(&window(0..=21)).unwrap();
    assert_eq!(layout.slots.len(), 22);
    assert_eq!(
        layout.slots[0],
        SlotPlacement {
            slot: 0,
            x: 0.0,
            y: 0.0,
            width: 40.0,
            height: 40.0
        }
    );
    assert_eq!((layout.slots[21].x, layout.slots[21].y), (1050.0, 147.0));
    assert_eq!(layout.character, None);
}

#[test]
fn skins_may_leave_slots_out_and_define_slots_they_never_show() {
    let layout = equipment_from_xml(&window(1..=21)).unwrap();
    assert_eq!(layout.slots.first().map(|p| p.slot), Some(1));
    // Defined but listed by no screen: the official client never draws it.
    let unshown = window(1..=21).replacen(
        "<Label",
        "<InvSlot item=\"S0\"><Location><X>0</X><Y>0</Y></Location>\
             <Size><CX>40</CX><CY>40</CY></Size><EQType>0</EQType></InvSlot><Label",
        1,
    );
    assert_eq!(equipment_from_xml(&unshown).unwrap().slots.len(), 21);
}

#[test]
fn the_character_goes_where_the_skin_draws_its_class_art() {
    let layout = equipment_from_xml(&with_character(&window(0..=21), true)).unwrap();
    // Slot 0 sits at (10, 5), so the group's origin moves there.
    assert_eq!(
        layout.character,
        Some(Area {
            x: 93.0,
            y: 66.0,
            width: 75.0,
            height: 142.0
        })
    );
    // A character view without its art (as in the classic velious skin) draws none.
    let blank = equipment_from_xml(&with_character(&window(0..=21), false)).unwrap();
    assert_eq!(blank.character, None);
}

#[test]
fn duplicated_unsized_or_missing_equipment_is_refused() {
    assert!(matches!(
        equipment_from_xml(&window((0..=21).chain([5]))),
        Err(UiLayoutError::DuplicateSlot(5))
    ));
    let zero_width = window(0..=21).replacen("<CX>40</CX>", "<CX>0</CX>", 1);
    assert!(matches!(
        equipment_from_xml(&zero_width),
        Err(UiLayoutError::Geometry(0))
    ));
    assert!(matches!(
        equipment_from_xml(&window(std::iter::empty())),
        Err(UiLayoutError::NoEquipment)
    ));
    assert!(matches!(
        equipment_from_xml("<XML><InvSlot>"),
        Err(UiLayoutError::Xml(_))
    ));
    assert!(matches!(
        equipment_layout(Path::new("."), "../default"),
        Err(UiLayoutError::InvalidSkin(_))
    ));
}

#[test]
fn a_skin_without_its_own_inventory_file_uses_the_default_one() {
    let install = std::env::temp_dir().join(format!("eq-ui-fallback-{}", std::process::id()));
    std::fs::create_dir_all(install.join("uifiles/default")).unwrap();
    std::fs::create_dir_all(install.join("uifiles/sparse")).unwrap();
    std::fs::write(
        install.join("uifiles/default/EQUI_Inventory.xml"),
        window(0..=21),
    )
    .unwrap();
    let layout = equipment_layout(&install, "sparse");
    std::fs::remove_dir_all(&install).unwrap();
    assert_eq!(layout.unwrap().slots.len(), 22);
}

#[test]
fn the_loading_screen_is_titaniums_picture_and_line_and_none_on_the_mac_client() {
    assert_eq!(InstalledClient::EqMac.loading_screen(), None);
    let screen = InstalledClient::Titanium.loading_screen().unwrap();
    assert_eq!(screen.status, 12387);
    let install = std::env::temp_dir().join(format!("eq-ui-loading-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&install);
    assert!(matches!(
        screen.read_picture(&install),
        Err(UiLayoutError::Image { .. })
    ));
    std::fs::create_dir_all(install.join("Resources")).unwrap();
    image::RgbImage::new(64, 48)
        .save(install.join("Resources/loadscreen.jpg"))
        .unwrap();
    let picture = screen
        .read_picture(&install)
        .map(|pixels| pixels.dimensions());
    std::fs::remove_dir_all(&install).unwrap();
    assert_eq!(picture.unwrap(), (64, 48));
}

#[test]
fn a_skin_picture_is_transparent_where_it_is_opaque_magenta() {
    let install = std::env::temp_dir().join(format!("eq-ui-key-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&install);
    std::fs::create_dir_all(install.join("uifiles/default")).unwrap();
    // A button sheet as a 24-bit BMP: a key-coloured corner, a near
    // miss beside it and a plain pixel.
    let mut bmp = image::RgbImage::from_pixel(4, 1, image::Rgb([10, 20, 30]));
    bmp.put_pixel(0, 0, image::Rgb([255, 0, 255]));
    bmp.put_pixel(1, 0, image::Rgb([254, 0, 255]));
    bmp.save(install.join("uifiles/default/buttons.bmp"))
        .unwrap();
    // A picture with its own alpha: opaque magenta is keyed, magenta
    // below full alpha is kept.
    let mut tga = image::RgbaImage::from_pixel(3, 1, image::Rgba([1, 2, 3, 0]));
    tga.put_pixel(0, 0, image::Rgba([255, 0, 255, 255]));
    tga.put_pixel(1, 0, image::Rgba([255, 0, 255, 200]));
    tga.save(install.join("uifiles/default/book.tga")).unwrap();
    let read = |file| texture(&install, DEFAULT_SKIN, file).unwrap();
    let (bmp, tga) = (read("buttons.bmp"), read("book.tga"));
    std::fs::remove_dir_all(&install).unwrap();
    let pixels: Vec<_> = bmp.pixels().map(|pixel| pixel.0).collect();
    assert_eq!(
        pixels,
        [
            [0, 0, 0, 0],
            [254, 0, 255, 255],
            [10, 20, 30, 255],
            [10, 20, 30, 255]
        ],
        "keyed to transparent black, so nothing pink is left to bleed"
    );
    assert!(bmp.pixels().all(|pixel| pixel.0[..3] != [255, 0, 255]));
    assert!(
        bmp.pixels()
            .chain(tga.pixels())
            .all(|pixel| pixel.0 != SKIN_KEY)
    );
    let tga: Vec<_> = tga.pixels().map(|pixel| pixel.0).collect();
    assert_eq!(tga, [[0, 0, 0, 0], [255, 0, 255, 200], [1, 2, 3, 0]]);
}

#[test]
fn dds_skin_art_keys_only_opaque_magenta_through_default_skin_fallback() {
    let install = std::env::temp_dir().join(format!("eq-ui-dds-key-{}", std::process::id()));
    std::fs::create_dir_all(install.join("uifiles/default")).unwrap();
    let mut dds = vec![0_u8; 128];
    dds[..4].copy_from_slice(b"DDS ");
    for (offset, value) in [
        (4, 124_u32),
        (12, 1),
        (16, 4),
        (76, 32),
        (80, 0x41),
        (88, 32),
        (92, 0x00ff_0000),
        (96, 0x0000_ff00),
        (100, 0x0000_00ff),
        (104, 0xff00_0000),
    ] {
        dds[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    for pixel in [0xffff_00ff_u32, 0xc8ff_00ff, 0xfffe_00ff, 0x0001_0203] {
        dds.extend_from_slice(&pixel.to_le_bytes());
    }
    std::fs::write(install.join("uifiles/default/background.dds"), dds).unwrap();
    let pixels = texture(&install, "custom", "background.dds").unwrap();
    std::fs::remove_dir_all(install).unwrap();
    assert_eq!(
        pixels.pixels().map(|pixel| pixel.0).collect::<Vec<_>>(),
        [
            [0, 0, 0, 0],
            [255, 0, 255, 200],
            [254, 0, 255, 255],
            [1, 2, 3, 0]
        ]
    );
}

#[test]
fn icon_sheets_come_from_the_skin_then_the_default_one() {
    let install = std::env::temp_dir().join(format!("eq-ui-sheets-{}", std::process::id()));
    std::fs::create_dir_all(install.join("uifiles/default")).unwrap();
    std::fs::create_dir_all(install.join("uifiles/painted")).unwrap();
    let sheet =
        |red| image::RgbaImage::from_pixel(SHEET_SIZE, SHEET_SIZE, image::Rgba([red, 0, 0, 255]));
    sheet(1)
        .save(install.join("uifiles/default/dragitem1.tga"))
        .unwrap();
    sheet(2)
        .save(install.join("uifiles/default/spells01.tga"))
        .unwrap();
    sheet(3)
        .save(install.join("uifiles/painted/dragitem1.tga"))
        .unwrap();
    image::RgbaImage::new(8, 8)
        .save(install.join("uifiles/default/dragitem2.tga"))
        .unwrap();
    let red =
        |skin, file| texture_sheet(&install, skin, file).map(|pixels| pixels.get_pixel(0, 0).0[0]);
    let own = red("painted", "dragitem1.tga");
    let fallback = red("painted", "spells01.tga");
    let small = red("default", "dragitem2.tga");
    let escaping = red("painted", "..");
    std::fs::remove_dir_all(&install).unwrap();
    assert_eq!((own.unwrap(), fallback.unwrap()), (3, 2));
    assert!(matches!(small, Err(UiLayoutError::SheetSize { .. })));
    assert!(matches!(escaping, Err(UiLayoutError::InvalidFile(_))));
}

#[test]
fn the_chosen_skin_comes_from_the_characters_ui_settings() {
    let install = std::env::temp_dir().join(format!("eq-ui-choice-{}", std::process::id()));
    std::fs::create_dir_all(&install).unwrap();
    std::fs::write(
        install.join("UI_Example_ExampleWorld.ini"),
        "[ChatWindow]\r\nUISkin=wrong\r\n[MAIN]\r\n uiskin = velious \r\n",
    )
    .unwrap();
    std::fs::write(
        install.join("UI_Other_ExampleWorld.ini"),
        "[Main]\nUISkin=../x\n",
    )
    .unwrap();
    let settings = InstalledClient::Titanium.settings(&install);
    let chosen = settings.chosen_skin("Example", "ExampleWorld");
    let unsafe_skin = settings.chosen_skin("Other", "ExampleWorld");
    let missing = settings.chosen_skin("Nobody", "ExampleWorld");
    let escaping = settings.chosen_skin("../Example", "ExampleWorld");
    std::fs::remove_dir_all(&install).unwrap();
    assert_eq!(chosen.as_deref(), Some("velious"));
    assert_eq!((unsafe_skin, missing, escaping), (None, None, None));
}

#[test]
fn a_characters_autojoin_list_is_read_from_its_own_ini_only() {
    let install = std::env::temp_dir().join(format!("eq-autojoin-profile-{}", std::process::id()));
    std::fs::create_dir_all(&install).unwrap();
    std::fs::write(
        install.join("Example_One.ini"),
        "[ChatManager]\r\nChannelAutoJoin= general, trade \r\n",
    )
    .unwrap();
    let settings = InstalledClient::Titanium.settings(&install);
    let read = settings.channel_autojoin("Example", "One");
    let other = settings.channel_autojoin("Example", "Two");
    let escaping = settings.channel_autojoin("../Example", "One");
    std::fs::remove_dir_all(&install).unwrap();
    assert_eq!(read.as_deref(), Some("general, trade"));
    assert_eq!((other, escaping), (None, None));
}

#[test]
fn inspect_text_keeps_profile_scope_and_distinguishes_empty_from_missing() {
    let install = std::env::temp_dir().join(format!("eq-inspect-profile-{}", std::process::id()));
    std::fs::create_dir_all(&install).unwrap();
    std::fs::write(
        install.join("Example_One.ini"),
        "[InspectText]\nText=Known note\n",
    )
    .unwrap();
    std::fs::write(install.join("Example_Two.ini"), "[InspectText]\nText=\n").unwrap();
    std::fs::write(
        install.join("Other_One.ini"),
        "[InspectText]\nOther=Unrelated\n",
    )
    .unwrap();
    let settings = InstalledClient::Titanium.settings(&install);
    assert_eq!(
        settings.inspect_text("Example", "One").as_deref(),
        Some("Known note")
    );
    assert_eq!(settings.inspect_text("Example", "Two").as_deref(), Some(""));
    assert_eq!(settings.inspect_text("Other", "One"), None);
    assert_eq!(settings.inspect_text("../Example", "One"), None);

    let mut profile = b"[InspectText]\nText=Known note\n;".to_vec();
    profile.resize(MAX_INSPECT_PROFILE_BYTES, b' ');
    std::fs::write(install.join("Example_One.ini"), &profile).unwrap();
    assert_eq!(
        settings.inspect_text("Example", "One").as_deref(),
        Some("Known note")
    );
    profile.push(b' ');
    std::fs::write(install.join("Example_One.ini"), &profile).unwrap();
    assert_eq!(settings.inspect_text("Example", "One"), None);
    std::fs::remove_dir_all(&install).unwrap();
}

/// A picture in a Windows icon file: its side, the two words of its
/// directory entry that a cursor keeps its hotspot in and an icon its
/// planes and bits per pixel, and its colour by position.
struct Picture {
    side: u8,
    words: (u16, u16),
    colour: fn(u32, u32) -> [u8; 4],
}

/// A Windows icon file of `kind`, 1 for an icon and 2 for a cursor, with
/// each picture a bitmap: a header of twice its height, its 32-bit BGRA
/// rows and its 1-bit transparency mask, each from the bottom up.
fn icon_file(kind: u16, pictures: &[Picture]) -> Vec<u8> {
    let count = u16::try_from(pictures.len()).unwrap();
    let mut file = [0, kind, count]
        .iter()
        .flat_map(|word: &u16| word.to_le_bytes())
        .collect::<Vec<_>>();
    let mut offset = 6 + 16 * u32::from(count);
    let mut bitmaps = Vec::new();
    for picture in pictures {
        let side = u32::from(picture.side);
        let mask_row = (side.div_ceil(8)).div_ceil(4) * 4;
        let mut bitmap = Vec::new();
        for word in [40, side, 2 * side] {
            bitmap.extend(word.to_le_bytes());
        }
        bitmap.extend(1_u16.to_le_bytes());
        bitmap.extend(32_u16.to_le_bytes());
        bitmap.extend([0; 24]);
        for y in (0..side).rev() {
            for x in 0..side {
                let [r, g, b, a] = (picture.colour)(x, y);
                bitmap.extend([b, g, r, a]);
            }
        }
        for y in (0..side).rev() {
            let mut row = vec![0_u8; usize::try_from(mask_row).unwrap()];
            for x in 0..side {
                if (picture.colour)(x, y)[3] == 0 {
                    row[usize::try_from(x / 8).unwrap()] |= 0x80 >> (x % 8);
                }
            }
            bitmap.extend(row);
        }
        let length = u32::try_from(bitmap.len()).unwrap();
        file.extend([picture.side, picture.side, 0, 0]);
        file.extend(picture.words.0.to_le_bytes());
        file.extend(picture.words.1.to_le_bytes());
        file.extend(length.to_le_bytes());
        file.extend(offset.to_le_bytes());
        offset += length;
        bitmaps.extend(bitmap);
    }
    file.extend(bitmaps);
    file
}

/// A cursor's large picture: shaded, and clear below its diagonal.
fn large(x: u32, y: u32) -> [u8; 4] {
    if x + y > 40 {
        [0, 0, 0, 0]
    } else {
        [
            u8::try_from(x * 8).unwrap(),
            u8::try_from(y * 8).unwrap(),
            100,
            255,
        ]
    }
}

/// A cursor's small picture, all white.
fn small(_: u32, _: u32) -> [u8; 4] {
    [255, 255, 255, 255]
}

/// Writes `bytes` as `file` of `skin` in a new installation.
fn install_file(install: &Path, skin: &str, file: &str, bytes: &[u8]) {
    std::fs::create_dir_all(install.join("uifiles").join(skin)).unwrap();
    std::fs::write(install.join("uifiles").join(skin).join(file), bytes).unwrap();
}

#[test]
fn a_cursor_gives_the_picture_the_image_crate_picks_and_its_hotspot() {
    let install = std::env::temp_dir().join(format!("eq-ui-cursor-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&install);
    let two = |small_hotspot| {
        icon_file(
            2,
            &[
                Picture {
                    side: 16,
                    words: small_hotspot,
                    colour: small,
                },
                Picture {
                    side: 32,
                    words: (3, 5),
                    colour: large,
                },
            ],
        )
    };
    install_file(&install, DEFAULT_SKIN, "arrow.cur", &two((1, 2)));
    // The image crate scores a cursor's hotspot y as an icon's bits per
    // pixel, so a small picture with a lower hotspot wins the pick.
    install_file(&install, DEFAULT_SKIN, "low.cur", &two((1, 9)));
    let read = cursor(&install, DEFAULT_SKIN, "arrow.cur");
    let low = cursor(&install, DEFAULT_SKIN, "low.cur");
    std::fs::remove_dir_all(&install).unwrap();
    let read = read.unwrap();
    assert_eq!(read.pixels.dimensions(), (32, 32));
    assert_eq!(read.hotspot, (3, 5));
    assert_eq!(read.pixels.get_pixel(0, 0).0, [0, 0, 100, 255]);
    assert_eq!(read.pixels.get_pixel(2, 30).0, [16, 240, 100, 255]);
    assert_eq!(read.pixels.get_pixel(31, 0).0, [248, 0, 100, 255]);
    assert_eq!(read.pixels.get_pixel(31, 31).0[3], 0);
    let low = low.unwrap();
    assert_eq!((low.pixels.dimensions(), low.hotspot), ((16, 16), (1, 9)));
    assert_eq!(low.pixels.get_pixel(8, 8).0, [255, 255, 255, 255]);
}

#[test]
fn a_skin_without_its_own_cursor_uses_the_default_ones() {
    let install = std::env::temp_dir().join(format!("eq-ui-cursor-skin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&install);
    let one = |hotspot| {
        icon_file(
            2,
            &[Picture {
                side: 16,
                words: hotspot,
                colour: small,
            }],
        )
    };
    install_file(&install, DEFAULT_SKIN, "arrow.cur", &one((1, 1)));
    std::fs::create_dir_all(install.join("uifiles/plain")).unwrap();
    let fallback = cursor(&install, "plain", "arrow.cur").map(|cursor| cursor.hotspot);
    install_file(&install, "plain", "arrow.cur", &one((7, 4)));
    let own = cursor(&install, "plain", "arrow.cur").map(|cursor| cursor.hotspot);
    let missing = cursor(&install, "plain", "hand.cur");
    std::fs::remove_dir_all(&install).unwrap();
    assert_eq!((fallback.unwrap(), own.unwrap()), ((1, 1), (7, 4)));
    assert!(matches!(missing, Err(UiLayoutError::Read { .. })));
}

#[test]
fn an_oversized_cursor_or_loading_picture_is_refused() {
    use image::error::{ImageError, LimitErrorKind};
    let install = std::env::temp_dir().join(format!("eq-ui-wide-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&install);
    let wide = image::RgbaImage::new(16_385, 1);
    let mut png = std::io::Cursor::new(Vec::new());
    wide.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let png = png.into_inner();
    // One picture, kept as a PNG after the 22 bytes of the file's directory.
    let mut file = vec![0, 0, 2, 0, 1, 0, 0, 1, 0, 0, 1, 0, 1, 0];
    file.extend(u32::try_from(png.len()).unwrap().to_le_bytes());
    file.extend(22_u32.to_le_bytes());
    file.extend(&png);
    install_file(&install, DEFAULT_SKIN, "wide.cur", &file);
    let screen = install.join("loadscreen2.png");
    std::fs::write(&screen, &png).unwrap();
    let errors = [
        cursor(&install, DEFAULT_SKIN, "wide.cur").err(),
        read_picture_file(screen).err(),
    ];
    std::fs::remove_dir_all(&install).unwrap();
    for error in errors {
        let Some(UiLayoutError::Image { source, .. }) = error else {
            panic!("{error:?}");
        };
        assert!(
            matches!(&source, ImageError::Limits(limit)
                if matches!(limit.kind(), LimitErrorKind::DimensionError)),
            "{source:?}"
        );
    }
}

#[test]
fn an_icon_is_not_read_as_a_cursor() {
    let install = std::env::temp_dir().join(format!("eq-ui-cursor-icon-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&install);
    let icon = icon_file(
        1,
        &[Picture {
            side: 16,
            words: (1, 32),
            colour: small,
        }],
    );
    install_file(&install, DEFAULT_SKIN, "arrow.cur", &icon);
    let read = cursor(&install, DEFAULT_SKIN, "arrow.cur");
    std::fs::remove_dir_all(&install).unwrap();
    assert!(matches!(read, Err(UiLayoutError::NotCursor(_))));
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL, a user-owned client installation"]
fn reads_the_installed_skin() {
    let install = std::env::var("EQ_PROBE_INSTALL").unwrap();
    let skin = std::env::var("EQ_PROBE_SKIN").unwrap_or_else(|_| DEFAULT_SKIN.into());
    let layout = equipment_layout(Path::new(&install), &skin).unwrap();
    for placement in &layout.slots {
        println!("{placement:?}");
    }
    println!("character: {:?}", layout.character);
}

#[test]
fn hotbutton_file_provenance_distinguishes_absent_empty_and_unavailable() {
    let mut index = 0_u32;
    let root = loop {
        let candidate = std::env::temp_dir().join(format!(
            "eq-hotbutton-provenance-{}-{index}",
            std::process::id()
        ));
        match std::fs::create_dir(&candidate) {
            Ok(()) => break candidate,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                index = index.checked_add(1).expect("temporary directory counter");
            }
            Err(error) => panic!("cannot create a fresh hotbutton fixture directory {error}"),
        }
    };
    let reader = InstalledClient::Titanium.settings(&root);
    let file = root.join("Example_ExampleWorld.ini");
    assert_eq!(
        reader.hotbutton_file("Example", "ExampleWorld"),
        HotbuttonFile::Absent
    );
    for text in ["", "[Abilities]\nAbility1=-1\n", "[HotButtons]\n"] {
        std::fs::write(&file, text).unwrap();
        assert_eq!(
            reader.hotbutton_file("Example", "ExampleWorld"),
            HotbuttonFile::Present(Vec::new())
        );
    }
    std::fs::write(
        &file,
        "[HotButtons]\nPage1Button1=\nPage2Button3=unsupported\n",
    )
    .unwrap();
    assert_eq!(
        reader.hotbutton_file("Example", "ExampleWorld"),
        HotbuttonFile::Present(vec![(1, 1, String::new()), (2, 3, "unsupported".into())])
    );
    assert_eq!(
        reader.hotbutton_file("../x", "ExampleWorld"),
        HotbuttonFile::Unavailable
    );
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert_eq!(
        reader.hotbutton_file("Example", "ExampleWorld"),
        HotbuttonFile::Unavailable
    );
    std::fs::remove_dir(&file).unwrap();
    assert_eq!(
        InstalledClient::Titanium
            .settings(&root.join("missing"))
            .hotbutton_file("Example", "ExampleWorld"),
        HotbuttonFile::Unavailable
    );
    std::fs::remove_dir(&root).unwrap();
}

#[test]
fn legacy_hotbutton_providers_do_not_claim_an_absent_file() {
    struct Empty;
    impl OfficialSettings for Empty {}
    struct Legacy;
    impl OfficialSettings for Legacy {
        fn hotbuttons(&self, _: &str, _: &str) -> Vec<(u8, String)> {
            vec![(7, "J42".into())]
        }
    }
    assert_eq!(
        Empty.hotbutton_file("Example", "World"),
        HotbuttonFile::Unavailable
    );
    assert_eq!(
        Legacy.hotbutton_file("Example", "World"),
        HotbuttonFile::Present(vec![(1, 7, "J42".into())])
    );
}
