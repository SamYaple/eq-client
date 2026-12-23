use super::*;
use crate::chat::ChatState;
use crate::options::OptionsState;
use eq_client_core::chat::ChatTab;

fn typed(line: &str) -> LocalSetting {
    LocalSetting::typed(line).expect(line)
}

#[test]
fn each_command_reads_its_words_as_the_program_does() {
    assert_eq!(typed("/clearchat"), LocalSetting::ClearChat);
    assert_eq!(typed("/clearchat now"), LocalSetting::ClearChat);
    assert_eq!(typed("/showspelleffects"), LocalSetting::SpellEffects(None));
    assert_eq!(
        typed("/showspelleffects OFF"),
        LocalSetting::SpellEffects(Some(false))
    );
    // Any word but "off" turns it on: there is no toggle.
    assert_eq!(
        typed("/showspelleffects maybe"),
        LocalSetting::SpellEffects(Some(true))
    );
    assert_eq!(typed("/combatmusic"), LocalSetting::CombatMusic(None));
    assert_eq!(
        typed("/combatmusic off"),
        LocalSetting::CombatMusic(Some(false))
    );
    assert_eq!(
        typed("/combatmusic on"),
        LocalSetting::CombatMusic(Some(true))
    );
    assert_eq!(typed("/mousespeed"), LocalSetting::MouseSpeed(None));
    assert_eq!(typed("/mousespeed fast"), LocalSetting::MouseSpeed(None));
    assert_eq!(typed("/mousespeed inf"), LocalSetting::MouseSpeed(None));
    assert_eq!(typed("/mousespeed NaN"), LocalSetting::MouseSpeed(None));
    // No range check.
    assert_eq!(
        typed("/mousespeed -40.5"),
        LocalSetting::MouseSpeed(Some(-40.5))
    );
    assert_eq!(
        typed("/chatfontsize 6"),
        LocalSetting::ChatFontSize(Some(6))
    );
    assert_eq!(typed("/chatfontsize 7"), LocalSetting::ChatFontSize(None));
    assert_eq!(typed("/chatfontsize big"), LocalSetting::ChatFontSize(None));
    assert_eq!(typed("/chatfontsize"), LocalSetting::ChatFontSize(None));
    assert_eq!(LocalSetting::typed("/clear"), None);
    assert_eq!(LocalSetting::typed("clearchat"), None);
}

#[test]
fn particle_density_takes_a_level_or_a_word_of_three_letters() {
    for (word, level) in [
        ("0", 0),
        ("3", 3),
        ("off", 0),
        ("LOW", 1),
        ("medium", 2),
        ("Higher", 3),
    ] {
        assert_eq!(
            typed(&format!("/particledensity {word}")),
            LocalSetting::ParticleDensity(Some((level, word.to_owned()))),
            "{word}",
        );
    }
    for word in ["", " 4", " of", " up"] {
        assert_eq!(
            typed(&format!("/particledensity{word}")),
            LocalSetting::ParticleDensity(None),
            "{word:?}",
        );
    }
}

#[test]
fn user_color_reads_kinds_channels_resets_and_pages() {
    let color = |line: &str| match typed(line) {
        LocalSetting::UserColor(asked) => asked,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        color("/usercolor 4 10 20 30"),
        UserColor::Set {
            kind: 4,
            rgb: [Some(10), Some(20), Some(30)]
        }
    );
    // A word that is not a number keeps its channel.
    assert_eq!(
        color("/usercolor 4 x 20"),
        UserColor::Set {
            kind: 4,
            rgb: [None, Some(20), None]
        }
    );
    // Kinds 0 and 70 to 86 pass the range check.
    assert_eq!(
        color("/usercolor 0 1 2 3"),
        UserColor::Set {
            kind: 0,
            rgb: [Some(1), Some(2), Some(3)]
        }
    );
    assert_eq!(color("/usercolor 86 reset"), UserColor::Reset(86));
    assert_eq!(color("/usercolor 87 1 2 3"), UserColor::Usage);
    assert_eq!(color("/usercolor 4 256 0 0"), UserColor::Usage);
    assert_eq!(color("/usercolor 4 -1 0 0"), UserColor::Usage);
    assert_eq!(color("/usercolor"), UserColor::Usage);
    assert_eq!(color("/usercolor red"), UserColor::Usage);
    assert_eq!(color("/usercolor help"), UserColor::Help(1));
    assert_eq!(color("/usercolor PAGE7"), UserColor::Help(7));
    assert_eq!(color("/usercolor page8"), UserColor::Usage);
}

fn app() -> App {
    let mut app = App::new();
    app.init_resource::<ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .insert_resource(OptionsState::default())
        .init_resource::<ParticleDensity>()
        .init_resource::<ReportedSettings>()
        .add_systems(Update, apply);
    app
}

/// Runs a typed line and gives the lines it said.
#[test]
fn the_seven_are_reached_only_as_the_command_table_resolves_them() {
    // The chat spells a typed word as the installed client's table
    // resolves it (0x78a0cc) before it asks for a local setting.
    let reached = |line: &str| {
        crate::commands::spelled(line)
            .and_then(|spelled| LocalSetting::typed(&spelled))
            .is_some()
    };
    for name in [
        "clearchat",
        "showspelleffects",
        "combatmusic",
        "particledensity",
        "mousespeed",
        "chatfontsize",
        "usercolor",
        "showgrass",
        "reversesound",
        "invwinlabels",
        "mixahead",
        "dopropertinting",
    ] {
        assert_eq!(
            crate::commands::resolve(name),
            crate::commands::Resolved::Official(name),
            "{name}"
        );
        assert!(reached(&format!("/{name} 1")), "{name}");
    }
    // Shorter words the table gives them reach them too, as the
    // program's parser does.
    for line in [
        "/clear",
        "/shows",
        "/combat",
        "/particle",
        "/mouse",
        "/chatf",
        "/user",
    ] {
        assert!(reached(line), "{line}");
    }
    // A word the table gives an earlier name never does.
    for line in ["/c", "/co", "/cha", "/chat", "/show"] {
        assert!(!reached(line), "{line}");
    }
}

fn run(app: &mut App, line: &str) -> Vec<String> {
    let before = app
        .world()
        .resource::<ChatState>()
        .history
        .lines(ChatTab::All)
        .len();
    app.world_mut()
        .resource_mut::<eq_client_state::asks::Asks>()
        .ask(crate::local_settings::Asked(typed(line), ChatTab::All));
    app.update();
    assert_eq!(crate::chat::commands::testing::waiting::<Asked>(app), None);
    let chat = app.world().resource::<ChatState>();
    chat.history
        .lines(ChatTab::All)
        .into_iter()
        .skip(before)
        .map(|(_, line)| line.message.text.clone())
        .collect()
}

const NO_LINES: [&str; 0] = [];

fn options(app: &App) -> eq_client_core::options::Options {
    app.world().resource::<OptionsState>().options
}

#[test]
fn spell_effects_and_combat_music_say_where_they_stand() {
    let mut app = app();
    assert_eq!(
        run(&mut app, "/showspelleffects off"),
        ["Spell effects are off."]
    );
    assert!(!options(&app).get(Toggle::SpellEffects));
    assert_eq!(
        run(&mut app, "/showspelleffects"),
        [
            "Usage: /showspelleffects <on|off>",
            "Turns spell effects on or off.",
            "Spell effects are off.",
        ]
    );
    assert_eq!(
        run(&mut app, "/showspelleffects yes"),
        ["Spell effects are on."]
    );
    assert!(options(&app).get(Toggle::SpellEffects));
    assert_eq!(run(&mut app, "/combatmusic off"), ["Combat music is off."]);
    assert!(!options(&app).get(Toggle::CombatMusic));
    assert_eq!(
        run(&mut app, "/combatmusic"),
        ["Usage: /combatmusic <on|off>", "Combat music is off."]
    );
}

#[test]
fn toggleinspect_takes_on_and_off_and_says_where_it_stands() {
    assert_eq!(typed("/toggleinspect"), LocalSetting::InspectOthers(None));
    assert_eq!(
        typed("/ToggleInspect OFF"),
        LocalSetting::InspectOthers(Some(false))
    );
    assert_eq!(
        typed("/toggleinspect on now"),
        LocalSetting::InspectOthers(Some(true))
    );
    // Unlike `/showspelleffects`, any other word changes nothing.
    assert_eq!(
        typed("/toggleinspect yes"),
        LocalSetting::InspectOthers(None)
    );
    let mut app = app();
    // On until set otherwise, as the program's missing key is TRUE.
    assert!(options(&app).get(Toggle::InspectOthers));
    assert_eq!(
        run(&mut app, "/toggleinspect off"),
        ["Right-clicking a player does not inspect them."]
    );
    assert!(!options(&app).get(Toggle::InspectOthers));
    assert_eq!(
        run(&mut app, "/toggleinspect maybe"),
        [
            "Usage: /toggleinspect <on|off>",
            "Turns inspecting other players by right-clicking them on or off.",
            "Right-clicking a player does not inspect them.",
        ]
    );
    assert!(!options(&app).get(Toggle::InspectOthers));
    assert_eq!(
        run(&mut app, "/toggleinspect on"),
        ["Right-clicking a player inspects them."]
    );
    assert!(options(&app).get(Toggle::InspectOthers));
}

#[test]
fn particle_density_is_its_own_flag_for_the_session() {
    let mut app = app();
    let said = run(&mut app, "/particledensity off");
    assert_eq!(said.len(), 1);
    assert!(
        said[0].starts_with("Particle density is now off."),
        "{said:?}"
    );
    assert_eq!(
        *app.world().resource::<ParticleDensity>(),
        ParticleDensity(Some(0))
    );
    assert!(!app.world().resource::<ParticleDensity>().draws());
    // /showspelleffects still says what it was.
    assert!(options(&app).get(Toggle::SpellEffects));
    assert_eq!(
        run(&mut app, "/showspelleffects on"),
        ["Spell effects are on."]
    );
    run(&mut app, "/particledensity 2");
    assert!(app.world().resource::<ParticleDensity>().draws());
    let said = run(&mut app, "/particledensity lots");
    assert!(said[0].starts_with("Usage: /particledensity"), "{said:?}");
    assert_eq!(
        *app.world().resource::<ParticleDensity>(),
        ParticleDensity(Some(2))
    );
    assert!(ParticleDensity::default().draws());
}

#[test]
fn mouse_speed_is_kept_as_typed_and_reported() {
    let mut app = app();
    let said = run(&mut app, "/mousespeed 12.5");
    assert_eq!(said.len(), 1);
    assert!(
        said[0].starts_with("The mouse pointer speed is 12.5."),
        "{said:?}"
    );
    assert_eq!(options(&app).mouse_pointer_speed, Some(12.5));
    let said = run(&mut app, "/mousespeed fast");
    assert_eq!(said.len(), 3);
    assert_eq!(said[0], "Usage: /mousespeed <number>");
    assert!(said[2].starts_with("The mouse pointer speed is 12.5."));
    assert_eq!(options(&app).mouse_pointer_speed, Some(12.5));
}

#[test]
fn chat_font_size_sets_quietly_or_says_its_usage() {
    let mut app = app();
    assert_eq!(run(&mut app, "/chatfontsize 4"), NO_LINES);
    assert_eq!(options(&app).chat_font_size, Some(4));
    assert_eq!(
        run(&mut app, "/chatfontsize 9"),
        ["Usage: /chatfontsize <0-6>"]
    );
    assert_eq!(options(&app).chat_font_size, Some(4));
}

#[test]
fn user_color_sets_only_slots_it_has() {
    let mut app = app();
    assert_eq!(run(&mut app, "/usercolor 4 10 20 30"), NO_LINES);
    assert_eq!(options(&app).user_colors[4], Some([10, 20, 30]));
    assert_eq!(run(&mut app, "/usercolor 4 x 99"), NO_LINES);
    assert_eq!(options(&app).user_colors[4], Some([10, 99, 30]));
    assert_eq!(run(&mut app, "/usercolor 4 reset"), NO_LINES);
    assert_eq!(options(&app).user_colors[4], None);
    // Kind 0 is taken without a line and writes nothing.
    let before = options(&app).user_colors;
    assert_eq!(run(&mut app, "/usercolor 0 1 2 3"), NO_LINES);
    assert_eq!(options(&app).user_colors, before);
    assert_eq!(run(&mut app, "/usercolor 86 1 2 3"), NO_LINES);
    assert_eq!(run(&mut app, "/usercolor 87 1 2 3"), USER_COLOR_USAGE);
    assert_eq!(run(&mut app, "/usercolor 87 1 2 3").len(), 5);
    let page = run(&mut app, "/usercolor help");
    assert_eq!(page.len(), 10);
    assert_eq!(page[0], "1 - Say");
    let last = run(&mut app, "/usercolor page7");
    assert_eq!(
        last,
        [
            "61 - Your channel 2",
            "62 - Your channel 3",
            "63 - Your channel 4",
            "64 - Your channel 5",
            "65 - Your channel 6",
            "66 - Your channel 7",
            "67 - Your channel 8",
            "68 - Your channel 9",
            "69 - Your channel 10"
        ]
    );
}

#[test]
fn clear_chat_hides_the_tab_but_keeps_the_history() {
    let mut app = app();
    {
        let mut chat = app.world_mut().resource_mut::<ChatState>();
        chat.history
            .push(crate::chat::system_line(crate::chat::Said::own("kept")));
    }
    assert_eq!(run(&mut app, "/clearchat"), NO_LINES);
    let chat = app.world().resource::<ChatState>();
    let lines = chat.history.lines(ChatTab::All);
    assert_eq!(lines.len(), 1, "the history keeps the line");
    assert_eq!(chat.cleared_before(ChatTab::All), lines[0].0);
}

#[test]
fn a_script_or_a_typed_line_reaches_the_commands_locally() {
    let mut chat = ChatState::default();
    let mut asks = eq_client_state::asks::Asks::default();
    assert_eq!(
        crate::chat::commands::testing::request("/clearchat", (&mut chat, &mut asks)),
        Some(Ok(()))
    );
    assert_eq!(
        asks.take(),
        Some(Asked(LocalSetting::ClearChat, ChatTab::All))
    );
}

#[test]
fn titanium_defaults_fill_untouched_components_in_a_partial_usercolor_command() {
    let mut app = app();
    assert_eq!(run(&mut app, "/usercolor 35 x 77"), NO_LINES);
    assert_eq!(options(&app).user_colors[35], Some([215, 77, 66]));
    assert_eq!(run(&mut app, "/usercolor 35 reset"), NO_LINES);
    assert_eq!(options(&app).user_colors[35], None);
}

#[test]
fn url_www_fullscreen_shadows_and_dynamic_lights_read_their_words() {
    use crate::window_mode::Wanted;
    assert_eq!(
        typed("/url"),
        LocalSetting::Browse {
            www: false,
            address: None
        }
    );
    assert_eq!(
        typed("/www  example.com/page "),
        LocalSetting::Browse {
            www: true,
            address: Some("example.com/page".into())
        }
    );
    assert_eq!(
        typed("/fullscreen ON"),
        LocalSetting::Fullscreen(Some(Wanted::On))
    );
    assert_eq!(
        typed("/fullscreen toggle"),
        LocalSetting::Fullscreen(Some(Wanted::Toggle))
    );
    assert_eq!(typed("/fullscreen maybe"), LocalSetting::Fullscreen(None));
    assert_eq!(
        typed("/shadows off clip"),
        LocalSetting::Shadows(Some(false))
    );
    assert_eq!(typed("/shadows"), LocalSetting::Shadows(None));
    assert_eq!(
        typed("/dynamiclights on"),
        LocalSetting::DynamicLights(Some(true))
    );
    assert_eq!(typed("/reverb on"), LocalSetting::Quiet);
    assert_eq!(typed("/indicator off"), LocalSetting::Quiet);

    let mut app = app();
    app.init_resource::<crate::window_mode::Asked>();
    assert_eq!(run(&mut app, "/url"), ["Usage: /url <address>"]);
    assert_eq!(run(&mut app, "/www"), ["Usage: /www <address>"]);
    assert_eq!(
        run(&mut app, "/www example.com"),
        ["Opening http://example.com"]
    );
    assert_eq!(run(&mut app, "/fullscreen off"), Vec::<String>::new());
    assert_eq!(
        app.world().resource::<crate::window_mode::Asked>().0,
        Some(Wanted::Off)
    );
    assert_eq!(run(&mut app, "/shadows"), ["Usage: /shadows <on|off>"]);
    assert_eq!(run(&mut app, "/shadows on"), ["Shadows are on."]);
    assert!(options(&app).get(Toggle::SceneShadows));
    assert_eq!(
        run(&mut app, "/dynamiclights off"),
        ["Dynamic lights are off."]
    );
    assert!(!options(&app).get(Toggle::AdvancedLighting));
    assert_eq!(run(&mut app, "/dynamiclights"), Vec::<String>::new());
    assert_eq!(run(&mut app, "/reverb"), Vec::<String>::new());
}

#[test]
fn url_opens_only_web_addresses() {
    assert!(opens("http://example.com"));
    assert!(opens("HTTPS://example.com/page"));
    assert!(!opens("C:\\Windows\\System32\\calc.exe"));
    assert!(!opens("file:///C:/evil.html"));
    assert!(!opens("ms-settings:"));
    assert!(!opens("javascript:alert(1)"));
    assert!(!opens("httpx://example.com"));
}

#[test]
fn printed_lines_split_at_escaped_and_real_line_ends_as_the_program_prints() {
    assert_eq!(
        printed_lines("Usage: /WWW <URL>\\nThis opens it.\\n"),
        ["Usage: /WWW <URL>", "This opens it."]
    );
    assert_eq!(printed_lines("a\nb\\\\c\\d"), ["a", "b\\c\\d"]);
    assert_eq!(printed_lines("one\\n\\ntwo"), ["one", "", "two"]);
    let long = "x".repeat(300);
    let lines = printed_lines(&long);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].len(), PRINTED_LINE);
}

#[test]
fn grass_sound_labels_mix_ahead_and_tinting_say_their_lines_and_keep_the_run_s_value() {
    assert_eq!(typed("/showgrass ON"), LocalSetting::ShowGrass(Some(true)));
    assert_eq!(typed("/showgrass maybe"), LocalSetting::ShowGrass(None));
    assert_eq!(
        typed("/reversesound Reverse"),
        LocalSetting::ReverseSound(Some(Reverse::Reversed))
    );
    assert_eq!(
        typed("/reversesound x"),
        LocalSetting::ReverseSound(Some(Reverse::Other))
    );
    assert_eq!(typed("/reversesound"), LocalSetting::ReverseSound(None));
    assert_eq!(typed("/mixahead 0"), LocalSetting::MixAhead(None));
    assert_eq!(typed("/mixahead 100"), LocalSetting::MixAhead(Some(100)));
    assert_eq!(typed("/mixahead 101"), LocalSetting::MixAhead(None));

    let mut app = app();
    // No installation: grass on, sound normal, labels on, mix-ahead 8,
    // tinting on.
    assert_eq!(
        run(&mut app, "/showgrass"),
        ["Usage: /showgrass <on|off>", "Grass is on."]
    );
    assert_eq!(run(&mut app, "/showgrass on"), ["Grass is already on."]);
    assert_eq!(run(&mut app, "/showgrass off"), ["Grass is off."]);
    assert_eq!(run(&mut app, "/showgrass off"), ["Grass is already off."]);
    assert_eq!(
        run(&mut app, "/showgrass on"),
        ["Grass is on.", "Grass shows only where a zone has it."]
    );

    assert_eq!(
        run(&mut app, "/reversesound"),
        [
            "Usage: /reversesound <normal|reverse>",
            "Swaps the left and right speakers."
        ]
    );
    assert_eq!(
        run(&mut app, "/reversesound reverse"),
        ["Left and right sound are reversed."]
    );
    assert_eq!(
        run(&mut app, "/reversesound what"),
        ["Left and right sound are reversed."]
    );
    assert_eq!(
        run(&mut app, "/reversesound normal"),
        ["Left and right sound are normal."]
    );

    assert_eq!(
        run(&mut app, "/invwinlabels"),
        ["Inventory Window Labels *OFF*"]
    );
    assert_eq!(
        run(&mut app, "/invwinlabels on"),
        ["Inventory Window Labels *ON*"]
    );
    assert_eq!(
        run(&mut app, "/invwinlabels on"),
        ["Inventory Window Labels *ON*"]
    );

    assert_eq!(
        run(&mut app, "/mixahead"),
        [
            "Usage: /mixahead <1-100> (default 8)",
            "Sound mix ahead is 8."
        ]
    );
    assert_eq!(run(&mut app, "/mixahead 20"), ["Sound mix ahead is 20."]);

    assert_eq!(
        run(&mut app, "/dopropertinting"),
        [
            "Usage: /dopropertinting <on|off>",
            "Sets how armor tints are drawn."
        ]
    );
    assert_eq!(
        run(&mut app, "/dopropertinting off"),
        ["Proper tinting is off."]
    );
    assert_eq!(
        run(&mut app, "/dopropertinting on"),
        ["Proper tinting is on."]
    );
}

#[test]
fn the_reported_settings_start_as_the_ini_says() {
    let official = eq_client_assets::ui::OfficialOptions {
        show_grass: Some(false),
        reverse_sound: Some(true),
        inventory_labels: Some(false),
        sound_mix_ahead: Some(30),
        proper_tinting: Some(false),
        ..Default::default()
    };
    assert_eq!(
        Reported::from_ini(&official),
        Reported {
            grass: false,
            reversed: true,
            inventory_labels: false,
            mix_ahead: 30,
            proper_tinting: false,
        }
    );
}
