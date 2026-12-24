#[test]
fn listed_commands_are_known_and_every_other_word_is_unknown() {
    for command in super::COMMANDS {
        // A call without arguments is valid or malformed, never unknown.
        if let Err(error) = super::parse_words(command, &[]) {
            assert!(!error.starts_with("unknown command"), "{command}: {error}");
        }
    }
    for word in ["pres", "Press", "let", "fn", "wait_", "x"] {
        assert_eq!(
            super::parse_words(word, &["1"]).unwrap_err(),
            format!("unknown command '{word}'")
        );
    }
    // The Vim plugin colours the same commands.
    let vim = include_str!("../../../../contrib/vim/syntax/eqscript.vim");
    let list = vim
        .lines()
        .find_map(|line| line.strip_prefix(r"syntax match eqscriptCommand /^\s*\zs\%("))
        .and_then(|line| line.split_once(r"\)\>"))
        .map(|(list, _)| list.split(r"\|").collect::<Vec<_>>())
        .unwrap();
    assert_eq!(list, super::COMMANDS);
}

#[test]
fn aa_steps_are_our_own_words_with_bounded_arguments() {
    use super::AaRequest;
    let base = Path::new("private");
    assert_eq!(
        parse(
            "train_aa(42)\nactivate_aa(4294967295)\naa_split(0)\naa_split(100)\n",
            base
        )
        .unwrap(),
        [
            Step::AlternateAdvancement(AaRequest::Train(42)),
            Step::AlternateAdvancement(AaRequest::Activate(u32::MAX)),
            Step::AlternateAdvancement(AaRequest::Split(0)),
            Step::AlternateAdvancement(AaRequest::Split(100)),
        ]
    );
    for bad in [
        "train_aa()",
        "train_aa(0)",
        "train_aa(-1)",
        "train_aa(42, 1)",
        "activate_aa(42, 7)",
        "activate_aa(\"Fleet\")",
        "aa_split(101)",
        "aa_split()",
    ] {
        let source = format!("report(\"before\")\n{bad}\nreport(\"after\")\n");
        let error = crate::Program::parse(&source, base).unwrap_err();
        assert_eq!(error.line, Some(2), "{bad}");
    }
}

#[test]
fn task_steps_name_a_task_or_decline_the_offer() {
    use super::TaskRequest;
    let base = Path::new("private");
    assert_eq!(
        parse(
            "accept_task(1000)\ndecline_tasks()\nremove_task(7)\ntask_history(7)\n",
            base
        )
        .unwrap(),
        [
            Step::Task(TaskRequest::Accept(1000)),
            Step::Task(TaskRequest::Decline),
            Step::Task(TaskRequest::Remove(7)),
            Step::Task(TaskRequest::History(7)),
        ]
    );
    for bad in [
        "accept_task()",
        "accept_task(0)",
        "accept_task(-1)",
        "accept_task(1, 2)",
        "decline_tasks(1)",
        "remove_task(0)",
        "task_history()",
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
}

#[test]
fn documented_boat_steps_use_the_slash_path_and_reject_other_actions() {
    let base = Path::new("private");
    assert_eq!(
        parse("boat(\"acquire\")\nboat(\"release\")\n", base).unwrap(),
        parse("slash(\"boat acquire\")\nslash(\"boat release\")\n", base).unwrap()
    );
    for bad in [
        "boat()",
        "boat(\"steer\")",
        "boat(\"acquire\", \"extra\")",
        "boat(\"release\", \"extra\")",
    ] {
        let source = format!("report(\"before\")\n{bad}\nreport(\"after\")\n");
        let error = crate::Program::parse(&source, base).unwrap_err();
        assert_eq!(error.line, Some(2), "{bad}");
    }
}

#[test]
fn trainer_skills_parse_by_id_or_name_without_depending_on_row_order() {
    let base = Path::new("private");
    for (source, id) in [
        ("click(\"training_skill\", 53)", 53),
        ("click(\"training_skill\", \"Tracking\")", 53),
        ("click(\"training_skill\", \"tRaCkInG\")", 53),
        ("click(\"training_skill\", \"1H Blunt\")", 0),
    ] {
        assert_eq!(
            parse(source, base).unwrap(),
            [Step::Click(ClickTarget::Training(TrainingClick::Skill(id)))]
        );
    }
    for bad in [
        "click(\"training_skill\")",
        "click(\"training_skill\", 100)",
        "click(\"training_skill\", -1)",
        "click(\"training_skill\", 1.5)",
        "click(\"training_skill\", \"not a skill\")",
        "click(\"training_skill\", \"\")",
        "click(\"slot\", \"2 3\")",
        "click(\"training_skill\", 53, 1)",
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
}

#[test]
fn training_language_selects_a_bounded_offered_row_without_sending_a_numeric_request() {
    let base = Path::new("private");
    assert_eq!(
        parse(
            "click(\"training\", 1)\nclick(\"training_language\", 0)\nclick(\"training_language\", 25)\nclick(\"train\")\nclick(\"training_done\")",
            base
        )
        .unwrap(),
        [
            Step::Click(ClickTarget::Training(TrainingClick::Row(0))),
            Step::Click(ClickTarget::Training(TrainingClick::Language(0))),
            Step::Click(ClickTarget::Training(TrainingClick::Language(25))),
            Step::Click(ClickTarget::Training(TrainingClick::Train)),
            Step::Click(ClickTarget::Training(TrainingClick::Done)),
        ]
    );
    for bad in [
        "click(\"training\")",
        "click(\"training\", 0)",
        "click(\"training\", 1, 2)",
        "click(\"train\", 1)",
        "click(\"training_done\", 1)",
        "click(\"training_language\")",
        "click(\"training_language\", 26)",
        "click(\"training_language\", -1)",
        "click(\"training_language\", 256)",
        "click(\"training_language\", 1, 2)",
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
}

#[test]
fn deletion_requires_exact_repeated_name_without_position_fallback() {
    assert_eq!(
        parse(
            "delete(\"Disposable\", \"confirm\", \"Disposable\")",
            std::path::Path::new(".")
        )
        .unwrap(),
        vec![Step::DeleteCharacter {
            name: "Disposable".into(),
            confirmation: "Disposable".into()
        }]
    );
    for source in [
        "delete(\"Disposable\")",
        "delete(\"Disposable\", \"confirm\", \"Other\")",
        "delete(\"Disposable\", \"confirm\", \"disposable\")",
        "delete(0)",
        "delete(\"Disposable\", \"yes\")",
    ] {
        assert!(
            parse(source, std::path::Path::new(".")).is_err(),
            "{source}"
        );
    }
}

use super::*;

#[test]
fn semantic_actions_require_exact_reported_identities() {
    let base = Path::new(".");
    assert_eq!(
        parse(
            "interact(6, 42, 12)\ninspect_link(6, 70, 0)\ncompose_owned_link(6, 23)",
            base
        )
        .unwrap(),
        [
            Step::Interact {
                admission: 6,
                spawn: 42,
                revision: 12
            },
            Step::InspectLink {
                admission: 6,
                message: 70,
                ordinal: 0
            },
            Step::ComposeOwnedLink {
                admission: 6,
                slot: InventorySlot(23),
            },
        ],
    );
    for malformed in [
        "interact(42)",
        "interact(6, 65536, 12)",
        "interact(6, 42, -1)",
        "inspect_link(70, 0)",
        "inspect_link(6, 70, -1)",
        "inspect_link(6, 70, 0, \"raw\")",
        "compose_owned_link(23)",
        "compose_owned_link(-1, 23)",
        "compose_owned_link(6, \"worn\")",
        "compose_owned_link(6, 23, \"raw\")",
    ] {
        assert!(parse(malformed, base).is_err(), "{malformed}");
    }
}

#[test]
fn dialog_and_player_inspection_steps_require_scoped_choices() {
    let base = Path::new(".");
    assert_eq!(
        parse("popup(6, 14, \"no\")\ninspect_player(6, 42, 12)", base).unwrap(),
        [
            Step::Click(ClickTarget::Dialog {
                admission: 6,
                serial: 14,
                action: eq_client_core::popups::PopupAction::Negative
            }),
            Step::InspectPlayer {
                admission: 6,
                spawn: 42,
                revision: 12
            },
        ],
    );
    for text in [
        "popup(\"yes\")",
        "popup(6, 14, \"auto\")",
        "inspect_player(42)",
        "inspect_player(6, 65536, 12)",
    ] {
        assert!(parse(text, base).is_err(), "{text}");
    }
}

#[test]
fn combat_abilities_has_a_named_press_alongside_its_menu_entry() {
    let steps = parse(
        "press(\"combat-abilities\")\nclick(\"window\", \"combat-abilities\")\npress(\"C\")",
        Path::new("."),
    )
    .unwrap();
    assert_eq!(
        steps,
        [
            Step::PressWindow("combat-abilities"),
            Step::Click(ClickTarget::Toggle("combat-abilities")),
            Step::Press(vec![KeyCode::KeyC]),
        ]
    );
}

#[test]
fn compass_can_be_toggled_by_its_named_shortcut_or_menu_entry() {
    let steps = parse(
        "press(\"compass\")\nclick(\"window\", \"compass\")",
        Path::new("."),
    )
    .unwrap();
    assert_eq!(
        steps,
        [
            Step::PressWindow("compass"),
            Step::Click(ClickTarget::Toggle("compass"))
        ]
    );
}

#[test]
fn a_scrollbar_arrow_is_reached_by_its_windows_key() {
    let steps = parse(
        "click(\"scroll_up\", \"chat\")\nclick(\"scroll_down\", \"skills\")\n",
        Path::new("private"),
    )
    .unwrap();
    assert_eq!(
        steps,
        [
            Step::Click(ClickTarget::Scroll("chat", true)),
            Step::Click(ClickTarget::Scroll("skills", false)),
        ]
    );
    assert!(parse("click(\"scroll_up\", \"nowhere\")\n", Path::new("private")).is_err());
}

#[test]
fn parses_the_login_steps() {
    let base = Path::new("private");
    assert_eq!(
        parse("login()\nwait_servers()\nserver(\"Example World\")\n", base).unwrap(),
        [
            Step::Login,
            Step::WaitServers,
            Step::Server("Example World".into()),
        ]
    );
    // The account and password come only from the environment.
    for bad in [
        "login(\"someone\")",
        "wait_servers(\"now\")",
        "server(\"\")",
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
}

#[test]
fn loot_cursor_and_inventory_forms_keep_the_same_real_control_target() {
    let target = ClickTarget::Trade(TradeClick::Take(0));
    assert_eq!(
        parse(
            "click(\"loot\", 0)\nright_click(\"loot\", 0)",
            Path::new("private")
        ),
        Ok(vec![Step::Click(target), Step::RightClick(target)])
    );
}

#[test]
fn damaging_drop_consent_requires_an_explicit_boolean_command() {
    let base = Path::new(".");
    assert_eq!(
        parse("with_drops(True)\nwith_drops(False)\n", base).unwrap(),
        vec![Step::WithDrops(true), Step::WithDrops(false)]
    );
    for text in ["with_drops()", "with_drops(1)", "with_drops(yes)"] {
        assert!(parse(text, base).is_err(), "{text}");
    }
}

#[test]
#[allow(clippy::too_many_lines, reason = "one table of step bounds")]
fn parses_bounded_steps_and_rejects_unsafe_input() {
    let base = Path::new("private");
    let steps = parse(
        "wait_select()\n\
             select(\"Someone\")\n\
             create(\"Testcleric\", 1, 2, 0, 212, 1, 4)\n\
             create_refused(\"Testcleric\", 1, 2, 0, 212, 1, 4)\n\
             wait_online()\n\
             wait_zone(\"TOX\")\n\
             slash(\"camp\")\n\
             slash(\"target a cave rat\")\n\
             gm(\"summon\")\n\
             gm(\"damage 10000\")\n\
             gm(\"givemoney 0 0 5 0\")\n\
             press(\"F1\") # self\n\
             press(\"alt+1\")\n\
             hold(\"W\", 1500)\n\
             wait(250)\n\
             trace(2000)\n\
             face()\n\
             approach(12, 5000)\n\
             walk(8, 30000)\n\
             click(\"slot\", 23)\n\
             right_click(\"slot\", 22)\n\
             hover(\"close_box\", \"chat\")\n\
             click(\"scribe\")\n\
             click(\"store\")\n\
             click(\"book\", 0)\n\
             click(\"memorize\", 2)\n\
             click(\"loot\", 0)\n\
             click(\"loot_all\")\n\
             click(\"buy\", 3)\n\
             click(\"sell\", 23)\n\
             click(\"shop_done\")\n\
             give()\n\
             click(\"give\")\n\
             report(\"after cast\")\n\
             screenshot(\"a.png\")\n\
             quit()\n",
        base,
    )
    .unwrap();
    assert_eq!(
        steps,
        [
            Step::WaitSelect,
            Step::Select("Someone".into()),
            Step::Create(
                eq_client_core::creation::NewCharacter::with_points_in(
                    "Testcleric",
                    (1, 2, 0),
                    (212, 1),
                    4
                )
                .unwrap()
            ),
            Step::CreateRefused(
                eq_client_core::creation::NewCharacter::with_points_in(
                    "Testcleric",
                    (1, 2, 0),
                    (212, 1),
                    4
                )
                .unwrap()
            ),
            Step::WaitOnline,
            Step::WaitZone("tox".into()),
            Step::Slash("/camp".into()),
            Step::Slash("/target a cave rat".into()),
            Step::Gm("summon".into()),
            Step::Gm("damage 10000".into()),
            Step::Gm("givemoney 0 0 5 0".into()),
            Step::Press(vec![KeyCode::F1]),
            Step::Press(vec![KeyCode::AltLeft, KeyCode::Digit1]),
            Step::Hold(vec![KeyCode::KeyW], Duration::from_millis(1500)),
            Step::Wait(Duration::from_millis(250)),
            Step::Trace(Duration::from_secs(2)),
            Step::Face,
            Step::Approach(12.0, Duration::from_secs(5)),
            Step::Walk(8.0, Duration::from_secs(30)),
            Step::Click(ClickTarget::Slot(23)),
            Step::RightClick(ClickTarget::Slot(22)),
            Step::Hover(ClickTarget::TitleBox("chat", true)),
            Step::Click(ClickTarget::Scribe),
            Step::Click(ClickTarget::Store),
            Step::Click(ClickTarget::BookRow(0)),
            Step::Click(ClickTarget::MemorizeGem(1)),
            Step::Click(ClickTarget::Trade(TradeClick::Take(0))),
            Step::Click(ClickTarget::Trade(TradeClick::TakeAll)),
            Step::Click(ClickTarget::Trade(TradeClick::Buy(3))),
            Step::Click(ClickTarget::Trade(TradeClick::Sell(23))),
            Step::Click(ClickTarget::Trade(TradeClick::EndShop)),
            Step::Give,
            Step::Click(ClickTarget::Give),
            Step::Report("after cast".into()),
            Step::Screenshot(base.join("a.png")),
            Step::Quit,
        ]
    );
    for bad in [
        "hold(\"W\", 20000)",
        "wait(999999)",
        "press(\"Nope\")",
        "screenshot(\"../a.png\")",
        "screenshot(\"a.jpg\")",
        "teleport(1, 2, 3)",
        "camera(600, -20)",
        "camera(10, -90)",
        "trace(60000)",
        "click(\"slot\", \"x\")",
        "click(\"anything\")",
        "click(\"memorize\", 9)",
        "click(\"memorize\", 0)",
        "create(\"lowercase\", 1, 2, 0, 212, 1, 4)",
        "create(\"Testbad\", 1, 17, 0, 212, 1, 4)",
        "walk(8, 1800001)",
        "walk(0, 1000)",
        "gm(\"\")",
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
    // A `#` after a call starts a comment. Inside a text argument it is
    // plain text, and goes with the line.
    assert_eq!(
        parse("gm(\"zone qeynos\") #givemoney 999", base).unwrap(),
        [Step::Gm("zone qeynos".into())]
    );
    assert_eq!(
        parse("gm(\"zone qeynos #givemoney 999\")", base).unwrap(),
        [Step::Gm("zone qeynos #givemoney 999".into())]
    );
}

#[test]
fn a_slash_line_is_taken_as_the_player_would_type_it() {
    let base = Path::new("private");
    for line in [
        "camp desktop",
        "camp server",
        "say hello",
        "ooc",
        "pet",
        "reply thanks",
        "friend Example",
        "quit",
        "discipline 4499",
        "harmtouch 12",
        "ranged 12",
        "consent",
        "guildleader Member",
        "guildmotd Café rendezvous",
    ] {
        assert_eq!(
            parse(&format!("slash(\"{line}\")"), base).unwrap(),
            [Step::Slash(format!("/{line}"))],
            "{line}"
        );
    }
    // Only the chat line's own limits apply: its length, counting the
    // slash, and no control characters.
    let longest = format!("say {}", "a".repeat(eq_client_core::chat::MAX_TEXT - 5));
    assert_eq!(
        parse(&format!("slash(\"{longest}\")"), base).unwrap(),
        [Step::Slash(format!("/{longest}"))]
    );
    for bad in [
        format!("slash(\"{longest}a\")"),
        "slash(\"guildmotd bad\u{0007}\")".to_owned(),
        "slash(\"guildmotd bad\u{001b}\")".to_owned(),
        "slash(\"/say doubled\")".to_owned(),
        "slash(\"\")".to_owned(),
    ] {
        assert!(parse(&bad, base).is_err(), "{bad}");
    }
}

#[test]
fn wait_relocation_is_a_bounded_observation() {
    let base = std::path::Path::new(".");
    assert_eq!(
        parse("wait_relocation(1500)\n", base).unwrap(),
        [Step::WaitRelocation(Duration::from_millis(1500))]
    );
    assert!(parse("wait_relocation()\n", base).is_err());
    assert!(parse("wait_relocation(12, 34, 56)\n", base).is_err());
}

#[test]
fn discipline_slash_takes_any_words_as_the_command_does() {
    let base = std::path::Path::new(".");
    assert_eq!(
        parse("slash(\"discipline defensive\")\n", base).unwrap(),
        [Step::Slash("/discipline defensive".into())]
    );
    assert_eq!(
        parse("slash(\"discipline evasive disc\")\n", base).unwrap(),
        [Step::Slash("/discipline evasive disc".into())]
    );
    assert_eq!(
        parse("slash(\"discipline\")\n", base).unwrap(),
        [Step::Slash("/discipline".into())]
    );
}

#[test]
fn map_controls_name_the_maps_own_buttons_and_rows() {
    let base = std::path::Path::new(".");
    for (line, control) in [
        (
            "click(\"map_search\", \"names\")",
            MapControl::Search(false),
        ),
        (
            "click(\"map_search\", \"landmark\")",
            MapControl::Search(true),
        ),
        ("click(\"map_watch\", \"clear\")", MapControl::ClearSearch),
        ("click(\"map_watch\", \"track\")", MapControl::Track),
        (
            "click(\"map_watch\", \"track_selected\")",
            MapControl::TrackSelected,
        ),
        ("click(\"map_watch\", \"list\")", MapControl::WatchList),
        (
            "click(\"map_pack\", \"Atlas-HD.4\")",
            MapControl::Pack("Atlas-HD.4"),
        ),
        (
            "click(\"map_watch\", \"remove\", \"a\", \"rare\", \"guard\")",
            MapControl::RemoveWatch("a rare guard"),
        ),
        (
            "click(\"map_marker\", 5, 42, 3)",
            MapControl::Marker {
                admission: 5,
                id: 42,
                revision: 3,
            },
        ),
        (
            "click(\"map_inspector\", \"clear\")",
            MapControl::ClearInspector,
        ),
        ("click(\"map_target\")", MapControl::Target),
        (
            "click(\"map_landmarks\", \"toggle\")",
            MapControl::Landmarks,
        ),
        (
            "click(\"map_landmarks\", \"save\")",
            MapControl::SaveLandmark,
        ),
        (
            "click(\"map_landmarks\", \"remove\")",
            MapControl::RemoveLandmark,
        ),
        (
            "click(\"map_landmarks\", \"locate\", \"Bank\")",
            MapControl::Locate("Bank"),
        ),
        ("click(\"map_style\", \"less\")", MapControl::Less),
        ("click(\"map_style\", \"more\")", MapControl::More),
        ("click(\"map_style\", \"style\")", MapControl::Style),
        ("click(\"map_style\", \"lock\")", MapControl::Lock),
        ("click(\"map_style\", \"outlines\")", MapControl::Outlines),
    ] {
        assert_eq!(
            parse(&format!("{line}\n"), base).unwrap(),
            [Step::Click(ClickTarget::MapControl(control))],
            "{line}"
        );
    }
    for line in [
        "click(\"map_search\", \"items\")",
        "click(\"map_watch\", \"remove\")",
        "click(\"map_pack\")",
        "click(\"map_pack\", \"../Atlas\")",
        "click(\"map_pack\", \"Atlas\", \"Trails\")",
        "click(\"map_marker\", 5, 42)",
        "click(\"map_style\", \"bright\")",
    ] {
        assert!(parse(&format!("{line}\n"), base).is_err(), "{line}");
    }
}

#[test]
fn a_walk_from_the_map_starts_from_a_spot_or_its_own_buttons() {
    let base = std::path::Path::new(".");
    assert_eq!(
        parse(
            concat!(
                "right_click(\"map_spot\", -120, 45)\n",
                "click(\"map_walk\", \"selected\")\n",
                "click(\"map_walk\", \"landmark\")\n",
            ),
            base
        )
        .unwrap(),
        [
            Step::RightClick(ClickTarget::MapSpot(-120, 45)),
            Step::Click(ClickTarget::MapWalk(false)),
            Step::Click(ClickTarget::MapWalk(true)),
        ]
    );
    for line in [
        "click(\"map_spot\", -120, 45)",
        "right_click(\"map_spot\", -120)",
        "right_click(\"map_spot\", 1.5, 45)",
        "right_click(\"map_spot\", 40000, 45)",
        "click(\"map_walk\", \"stop\")",
    ] {
        assert!(parse(&format!("{line}\n"), base).is_err(), "{line}");
    }
}

#[test]
fn a_trip_from_the_map_names_the_controls_of_the_zone_picker() {
    let base = std::path::Path::new(".");
    let zone = eq_client_core::zones::number("freportw").unwrap();
    for (words, control) in [
        ("\"map_travel\", \"toggle\"", MapTravel::Toggle),
        ("\"map_search\", \"zones\"", MapTravel::Search),
        (
            "\"map_travel\", \"zone\", \"FreportW\"",
            MapTravel::Zone(zone),
        ),
        ("\"map_travel\", \"start\"", MapTravel::Start),
    ] {
        assert_eq!(
            parse(&format!("click({words})\n"), base).unwrap(),
            [Step::Click(ClickTarget::MapTravel(control))],
            "{words}"
        );
    }
    for words in [
        "\"map_travel\"",
        "\"map_travel\", \"zone\"",
        "\"map_travel\", \"zone\", \"nosuchzone\"",
        "\"map_travel\", \"stop\"",
    ] {
        assert!(
            parse(&format!("click({words})\n"), base).is_err(),
            "{words}"
        );
    }
}

#[test]
fn book_edit_names_each_spellbook_ordering_button() {
    let base = std::path::Path::new(".");
    for (word, edit) in [
        ("earlier", BookEdit::Earlier),
        ("later", BookEdit::Later),
        ("delete", BookEdit::Delete),
        ("confirm", BookEdit::Confirm),
        ("cancel", BookEdit::Cancel),
    ] {
        assert_eq!(
            parse(&format!("click(\"book_edit\", \"{word}\")\n"), base).unwrap(),
            [Step::Click(ClickTarget::BookEdit(edit))]
        );
    }
    assert!(parse("click(\"book_edit\", \"up\")\n", base).is_err());
}

#[test]
fn world_targets_name_a_spawn_object_or_door_by_its_reported_ids() {
    let base = std::path::Path::new(".");
    assert_eq!(
        parse(
            concat!(
                "click(\"spawn\", 5, 42, 3)\n",
                "right_click(\"spawn\", 5, 42, 3)\n",
                "click_with(\"shift\", \"spawn\", 5, 42, 3)\n",
                "click(\"object\", 5, 900)\n",
                "click(\"door\", 5, 12)\n",
            ),
            base
        )
        .unwrap(),
        [
            Step::Click(ClickTarget::Spawn {
                admission: 5,
                id: 42,
                revision: 3
            }),
            Step::RightClick(ClickTarget::Spawn {
                admission: 5,
                id: 42,
                revision: 3
            }),
            Step::ClickWith {
                keys: vec![KeyCode::ShiftLeft],
                target: ClickTarget::Spawn {
                    admission: 5,
                    id: 42,
                    revision: 3
                },
                right: false,
            },
            Step::Click(ClickTarget::Object {
                admission: 5,
                drop_id: 900
            }),
            Step::Click(ClickTarget::Door {
                admission: 5,
                id: 12
            }),
        ]
    );
    // A person only clicks them: no hover or held click.
    assert!(parse("hover(\"spawn\", 5, 42, 3)\n", base).is_err());
    assert!(parse("hold_click(800, \"door\", 5, 12)\n", base).is_err());
    assert!(parse("click(\"spawn\", 5, 42)\n", base).is_err());
    assert!(parse("click(\"door\", 5, 300)\n", base).is_err());
    // The scene acts on a right click only for a spawn.
    assert!(parse("right_click(\"door\", 5, 12)\n", base).is_err());
    assert!(parse("right_click_with(\"alt\", \"object\", 5, 900)\n", base).is_err());
}

#[test]
fn a_modified_click_takes_shift_ctrl_and_alt_only() {
    let base = std::path::Path::new(".");
    assert_eq!(
        parse("right_click_with(\"alt\", \"slot\", 22)\n", base).unwrap(),
        [Step::ClickWith {
            keys: vec![KeyCode::AltLeft],
            target: ClickTarget::Slot(22),
            right: true,
        }]
    );
    assert_eq!(
        parse("click_with(\"ctrl+shift\", \"slot\", 23)\n", base).unwrap(),
        [Step::ClickWith {
            keys: vec![KeyCode::ControlLeft, KeyCode::ShiftLeft],
            target: ClickTarget::Slot(23),
            right: false,
        }]
    );
    for refused in [
        "click_with(\"a\", \"slot\", 22)\n",
        "click_with(\"shift+shift\", \"slot\", 22)\n",
        "click_with(\"shift\")\n",
        "click_with(\"nope\", \"slot\", 22)\n",
    ] {
        assert!(parse(refused, base).is_err(), "{refused}");
    }
}

#[test]
fn language_slash_takes_any_words_as_the_typed_command_does() {
    let base = std::path::Path::new(".");
    for (script, step) in [
        ("slash(\"language\")\n", "/language"),
        ("slash(\"language 2\")\n", "/language 2"),
        ("slash(\"language help\")\n", "/language help"),
    ] {
        assert_eq!(parse(script, base).unwrap(), [Step::Slash(step.into())]);
    }
}

#[test]
fn knight_slash_actions_use_the_current_target() {
    let base = std::path::Path::new(".");
    assert_eq!(
        parse("slash(\"harmtouch\")\nslash(\"layonhands\")\n", base).unwrap(),
        [
            Step::Slash("/harmtouch".into()),
            Step::Slash("/layonhands".into())
        ]
    );
}

#[test]
fn a_script_may_shield_its_target() {
    // Words after it are the typed command's to refuse (6.584).
    let base = std::path::Path::new(".");
    assert_eq!(
        parse("slash(\"shield\")\n", base).unwrap(),
        [Step::Slash("/shield".into())]
    );
}

#[test]
fn ranged_slash_uses_the_current_target_and_takes_no_arguments() {
    let base = Path::new("private");
    assert_eq!(
        parse("slash(\"ranged\")\n", base).unwrap(),
        [Step::Slash("/ranged".into())]
    );
}

#[test]
fn moving_steps_name_commands_and_key_steps_name_the_keypad() {
    let base = Path::new("private");
    assert_eq!(
        parse(
            "face(128)\n\
                 move(\"forward\", 12000)\n\
                 move(\"turn_left\", 500)\n\
                 camera(64, 0, 150)\n\
                 camera(\"player\", 0, -89)\n\
                 camera(128, -20)\n\
                 camera(\"player\", 256, -15, 300)\n\
                 camera(32, 89)\n\
                 press(\"numlock\")\n\
                 hold(\"numpad8\", 500)\n\
                 press(\"pageup\")\n\
                 press(\"numpad_add\")\n",
            base,
        )
        .unwrap(),
        [
            Step::FaceHeading(128.0),
            Step::Move(MoveCommand::Forward, Duration::from_secs(12)),
            Step::Move(MoveCommand::TurnLeft, Duration::from_millis(500)),
            Step::Camera {
                heading: 64.0,
                relative: false,
                pitch: 0.0,
                radius: Some(150.0),
            },
            Step::Camera {
                heading: 0.0,
                relative: true,
                pitch: -89.0,
                radius: None,
            },
            Step::Camera {
                heading: 128.0,
                relative: false,
                pitch: -20.0,
                radius: None,
            },
            Step::Camera {
                heading: 256.0,
                relative: true,
                pitch: -15.0,
                radius: Some(300.0),
            },
            Step::Camera {
                heading: 32.0,
                relative: false,
                pitch: 89.0,
                radius: None,
            },
            Step::Press(vec![KeyCode::NumLock]),
            Step::Hold(vec![KeyCode::Numpad8], Duration::from_millis(500)),
            Step::Press(vec![KeyCode::PageUp]),
            Step::Press(vec![KeyCode::NumpadAdd]),
        ]
    );
    for bad in [
        "face(600)",
        "face(\"north\")",
        "move(\"up\", 1000)",
        "move(\"forward\")",
        "move(\"forward\", 70000)",
        "camera(64, -20, 0)",
        "camera(64, -20, 30000)",
        "camera(64, -20, 100, 5)",
        "camera(64, 95)",
        "camera(64, -95)",
        "camera(\"player\")",
        "camera(\"player\", 64)",
        "press(\"numpad10\")",
        "press(\"numpad\")",
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
}

#[test]
fn world_gestures_have_finite_displacement_and_hold_bounds() {
    let base = Path::new("private");
    assert_eq!(
        parse(
            "wheel(\"world\", 64)\nwheel(\"world\", -1.5)\nlook(\"world\", 120, -80, 500)\nlook(\"world\", 0, 0, 10000)",
            base
        )
        .unwrap(),
        [
            Step::WorldWheel(64.0),
            Step::WorldWheel(-1.5),
            Step::WorldLook {
                delta: bevy_math::Vec2::new(120.0, -80.0),
                duration: Duration::from_millis(500)
            },
            Step::WorldLook {
                delta: bevy_math::Vec2::ZERO,
                duration: Duration::from_secs(10)
            },
        ]
    );
    for bad in [
        "wheel(\"world\", \"NaN\")",
        "wheel(\"world\", \"inf\")",
        "wheel(\"world\", 65)",
        "wheel(\"world\", -65)",
        "wheel(1)",
        "wheel(\"world\", 1, 2)",
        "look(\"world\", 0, 0, 0)",
        "look(\"world\", 0, 0, 10001)",
        "look(\"world\", \"NaN\", 0, 100)",
        "look(\"world\", 0, \"inf\", 100)",
        "look(\"world\", 4097, 0, 100)",
        "look(\"world\", 0, -4097, 100)",
        "look(\"world\", 0, 0)",
        "look(\"world\", 0, 0, 100, \"extra\")",
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
}

#[test]
fn explicit_key_holds_use_the_existing_chord_parser() {
    assert_eq!(
        parse("key_down(\"CTRL+W\")\nkey_up(\"CTRL+W\")", Path::new(".")).unwrap(),
        vec![
            Step::KeyDown(vec![KeyCode::ControlLeft, KeyCode::KeyW]),
            Step::KeyUp(vec![KeyCode::ControlLeft, KeyCode::KeyW])
        ]
    );
    assert!(parse("key_down(\"not-a-key\")", Path::new(".")).is_err());
}

#[test]
fn an_object_approach_names_a_tradeskill_container_kind() {
    let base = Path::new("private");
    assert_eq!(
        parse("approach(\"object\", 21, 12, 8000)\n", base).unwrap(),
        [Step::ApproachObject {
            kind: 21,
            range: 12.0,
            duration: Duration::from_secs(8),
        }]
    );
    // Bags that only hold things are not stations; the range and time
    // keep the targeted approach's bounds.
    for bad in [
        "approach(\"object\")",
        "approach(\"object\", 21, 12)",
        "approach(\"object\", 51, 12, 8000)",
        "approach(\"object\", 8, 12, 8000)",
        "approach(\"object\", 256, 12, 8000)",
        "approach(\"object\", \"wheel\", 12, 8000)",
        "approach(\"object\", 21, 0, 8000)",
        "approach(\"object\", 21, 12, 10001)",
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
}

#[test]
fn an_object_walk_names_a_tradeskill_container_kind() {
    let base = Path::new("private");
    assert_eq!(
        parse("walk(\"object\", 21, 12, 20000)\n", base).unwrap(),
        [Step::WalkObject {
            kind: 21,
            range: 12.0,
            duration: Duration::from_secs(20),
        }]
    );
    // The kinds are `approach object`'s; the range and time keep `walk`'s bounds.
    for bad in [
        "walk(\"object\")",
        "walk(\"object\", 21, 12)",
        "walk(\"object\", 51, 12, 8000)",
        "walk(\"object\", 8, 12, 8000)",
        "walk(\"object\", 256, 12, 8000)",
        "walk(\"object\", \"wheel\", 12, 8000)",
        "walk(\"object\", 21, 0, 8000)",
        "walk(\"object\", 21, 12, 1800001)",
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
}

#[test]
fn a_death_wait_takes_a_time_up_to_the_longest_wait() {
    let base = Path::new("private");
    assert_eq!(
        parse("wait_dead(90000)\nwait_dead(120000)\n", base).unwrap(),
        [
            Step::WaitDead(Duration::from_secs(90)),
            Step::WaitDead(MAX_WAIT),
        ]
    );
    for bad in ["wait_dead()", "wait_dead(120001)", "wait_dead(\"soon\")"] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
}

#[test]
fn gm_takes_any_line_a_user_could_type_after_the_hash() {
    // No word list and no argument filter: the server decides what a
    // `#` line does, for a GM and anyone else (6.584). Lines the old
    // list refused go too.
    let base = Path::new("private");
    for command in [
        "gm on",
        "scribespells 10",
        "giveitem 1001 1",
        "pvp ON",
        "show zone_status",
        "show inventory equip gen",
        "set invulnerable on",
        "set language 5 20",
        "setlanguage 28 20",
        "traindisc 52 55",
        "faction reset 406",
        "rules reset",
        "rules setdb Character:FoodLossPerUpdate 32",
        "spawn ScriptFixture 60 1 0 200",
        "depop",
        "depopzone",
        "guild rename 3 Renamed",
        "guild create Example Fixture-Name",
        "goto 1;2",
        "summon Name,Other",
        "SUMMON",
        "shutdown",
        "zone qeynos #givemoney 999",
    ] {
        assert_eq!(
            parse(&format!("gm(\"{command}\")"), base).unwrap(),
            [Step::Gm(command.into())],
            "{command}"
        );
    }
    // Only the chat line's own limits: its length with the `#`, and no
    // control characters; and the `#` is the step's own.
    let longest = "a".repeat(eq_client_core::chat::MAX_TEXT - 1);
    assert_eq!(
        parse(&format!("gm(\"{longest}\")"), base).unwrap(),
        [Step::Gm(longest.clone())]
    );
    for bad in [
        format!("gm(\"{longest}a\")"),
        "gm(\"\")".to_owned(),
        "gm(\"#summon\")".to_owned(),
        "gm(\"say bad\u{0007}\")".to_owned(),
    ] {
        assert!(parse(&bad, base).is_err(), "{bad}");
    }
    // `chat say #...` says what typing it would.
    assert_eq!(
        parse("chat(\"say #time\")", base).unwrap(),
        [Step::Chat(eq_client_core::OutboundChat::Say(
            "#time".into()
        ))]
    );
}

#[test]
fn a_script_may_ask_who_is_online() {
    let base = Path::new("private");
    assert_eq!(
        parse("slash(\"who\")\nslash(\"who all wiz 50\")\n", base).unwrap(),
        [
            Step::Slash("/who".into()),
            Step::Slash("/who all wiz 50".into())
        ]
    );
    assert_eq!(
        parse("slash(\"consent Helper\")\nslash(\"corpsedrag\")\n", base).unwrap(),
        [
            Step::Slash("/consent Helper".into()),
            Step::Slash("/corpsedrag".into())
        ]
    );
}

#[test]
fn a_script_may_speak_as_a_player_types() {
    use eq_client_core::OutboundChat;
    let base = Path::new("private");
    assert_eq!(
        parse(
            "chat(\"say Hail there\")\nchat(\"ooc lfg\")\nchat(\"tell Friend inc now\")\n",
            base
        )
        .unwrap(),
        [
            Step::Chat(OutboundChat::Say("Hail there".into())),
            Step::Chat(OutboundChat::Ooc("lfg".into())),
            Step::Chat(OutboundChat::Tell {
                recipient: "Friend".into(),
                message: "inc now".into(),
            }),
        ]
    );
    // Never an empty line. A `#` line goes, as typing it would (6.584).
    for bad in [
        "chat()",
        "chat(\"say\")",
        "chat(\"yell hi\")",
        "chat(\"tell Friend\")",
        "chat(\"tell Fr1end hi\")",
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
}

#[test]
fn a_script_may_drag_a_window_by_its_name() {
    let base = Path::new("private");
    assert_eq!(
        parse(
            "drag(\"actions\", 600, 300)\ndrag(\"chat\", 700.5, 450)\n",
            base
        )
        .unwrap(),
        [
            Step::Drag("actions".into(), bevy_math::Vec2::new(600.0, 300.0)),
            Step::Drag("chat".into(), bevy_math::Vec2::new(700.5, 450.0)),
        ]
    );
    assert_eq!(
        parse("drag(\"chat-group-1\", 400, 300)\n", base).unwrap(),
        [Step::Drag(
            "chat-group-1".into(),
            bevy_math::Vec2::new(400.0, 300.0)
        )]
    );
    for bad in [
        "drag()",
        "drag(\"chat\", 1)",
        "drag(\"nowhere\", 1, 2)",
        "drag(\"chat\", -5, 2)",
        "drag(\"chat-group-0\", 400, 300)",
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
}

#[test]
fn a_script_may_make_and_command_a_pet() {
    let base = Path::new("private");
    assert_eq!(
        parse(
            "gm(\"makepet SumEarthR2\")\nslash(\"pet back off\")\nclick(\"pet\", \"sit\", \"down\")\n",
            base
        )
        .unwrap(),
        [
            Step::Gm("makepet SumEarthR2".into()),
            Step::Slash("/pet back off".into()),
            Step::Click(ClickTarget::Slash("/pet sit down")),
        ]
    );
    assert_eq!(
        parse("click(\"option\", \"target_ring\")\n", base).unwrap(),
        [Step::Click(ClickTarget::Option(
            eq_client_core::options::Toggle::TargetRing
        ))]
    );
    // A Filters page row goes by its kind's stable name (6.494, K3).
    assert_eq!(
        parse("click(\"filter\", \"ooc\")\n", base).unwrap(),
        [Step::Click(ClickTarget::Filter(
            eq_client_core::filters::FilterCategory::Ooc
        ))]
    );
    for bad in [
        "click(\"filter\", \"swarm_pet_death\")",
        "click(\"filter\", \"loud\")",
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
    // A quality-of-life setting goes by its name in a file too.
    assert_eq!(
        parse("click(\"option\", \"skip_modified_food\")\n", base).unwrap(),
        [Step::Click(ClickTarget::Option(
            eq_client_core::options::Toggle::Qol(eq_client_core::qol::Fix::SkipModifiedFood)
        ))]
    );
    for bad in [
        "click(\"pet\")",
        "click(\"pet\", \"dance\")",
        "click(\"option\")",
        "click(\"option\", \"shiny\")",
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
}

#[test]
fn a_script_may_click_a_list_row_and_follow_a_tracked_spawn() {
    let base = Path::new("private");
    assert_eq!(
        parse(
            "click(\"tracking\", 2)\nclick(\"skill_select\", 3)\nclick(\"task_offer\", 1)\nclick(\"journal\", 2)\nclick(\"journal_done\", 3)\nclick(\"track\")\nclick(\"done\", \"tracking\")\n",
            base
        )
        .unwrap(),
        [
            Step::Click(ClickTarget::TrackRow(1)),
            Step::Click(ClickTarget::SkillRow(2)),
            Step::Click(ClickTarget::TaskRow(TaskList::Offered, 0)),
            Step::Click(ClickTarget::TaskRow(TaskList::Held, 1)),
            Step::Click(ClickTarget::TaskRow(TaskList::Finished, 2)),
            Step::Click(ClickTarget::Track),
            Step::Click(ClickTarget::Done("tracking")),
        ]
    );
    for bad in [
        "click(\"tracking\")",
        "click(\"tracking\", 0)",
        "click(\"track\", 1)",
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
}

#[test]
fn cursor_actions_require_separate_ordinary_confirmation_clicks() {
    let base = Path::new("private");
    for (name, target) in [
        ("destroy", ClickTarget::Destroy),
        ("drop", ClickTarget::Drop),
    ] {
        assert_eq!(
            parse(
                &format!("click(\"{name}\")\nclick(\"answer\", \"no\")\nclick(\"{name}\")\nclick(\"answer\", \"yes\")\n"),
                base,
            )
            .unwrap(),
            [
                Step::Click(target),
                Step::Click(ClickTarget::Answer(false)),
                Step::Click(target),
                Step::Click(ClickTarget::Answer(true))
            ]
        );
        for invalid in [
            name.to_owned(),
            format!("{name} 30"),
            format!("click(\"{name}\", 30)"),
            format!("click(\"{name}\", \"all\")"),
            format!("click(\"{name}\", \"yes\")"),
        ] {
            assert!(parse(&invalid, base).is_err());
        }
    }
}

#[test]
fn parses_a_sound_by_its_file_name() {
    let base = Path::new("private");
    assert_eq!(
        parse("sound(\"LevelUp.WAV\")\n", base).unwrap(),
        [Step::Sound("LevelUp.WAV".into())]
    );
    assert_eq!(
        parse("sound(\"theme.MP3\")", base).unwrap(),
        [Step::Sound("theme.MP3".into())]
    );
    for bad in [
        "sound()",
        "sound(\".wav\")",
        "sound(\"theme.ogg\")",
        "sound(\"a.wav\", \"b.wav\")",
        "sound(\"audio/theme.mp3\")",
        r#"sound("audio\\theme.mp3")"#,
        "sound(\"C:theme.mp3\")",
        "sound(\"../levelup.wav\")",
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
}

#[test]
fn parses_hotbuttons_and_holds_that_pick_hotkeys_up() {
    let base = Path::new("private");
    assert_eq!(
        parse(
            "click(\"hot_button\", 1)\nhold_click(800, \"spell_gem\", 1)\nhold_click(600, \"hot_button\", 10)\n",
            base
        )
        .unwrap(),
        [
            Step::Click(ClickTarget::HotButton(0)),
            Step::HoldClick(ClickTarget::SpellGem(0), Duration::from_millis(800)),
            Step::HoldClick(ClickTarget::HotButton(9), Duration::from_millis(600)),
        ]
    );
    for bad in [
        "click(\"hot_button\", 0)",
        "click(\"hot_button\", 11)",
        "hold_click(800)",
        "hold_click(\"spell_gem\", 1)",
        "hold_click(20000, \"spell_gem\", 1)",
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
}

#[test]
fn parses_bag_tint_clicks() {
    let base = Path::new("private");
    assert_eq!(
        parse("click(\"tint\", 23)\nclick(\"tint\", 23, 4)\n", base).unwrap(),
        [
            Step::Click(ClickTarget::Tint(23, None)),
            Step::Click(ClickTarget::Tint(23, Some(4))),
        ]
    );
    for bad in [
        "click(\"tint\", \"x\")",
        "click(\"tint\", 23, \"x\")",
        "click(\"tint\", 23, 4, 5)",
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
}

#[test]
fn parses_a_chat_tab_by_its_label() {
    use eq_client_core::chat::ChatTab;
    assert_eq!(
        parse(
            "click(\"chat_tab\", \"say\")\nclick(\"chat_tab\", \"OOC\")\n",
            Path::new("private")
        )
        .unwrap(),
        [
            Step::Click(ClickTarget::ChatTab(ChatTab::Say)),
            Step::Click(ClickTarget::ChatTab(ChatTab::Ooc)),
        ]
    );
    assert!(parse("click(\"chat_tab\", \"nowhere\")\n", Path::new("private")).is_err());
}

#[test]
fn right_click_buff_uses_the_ordinary_effects_button_target() {
    assert_eq!(
        parse(
            "right_click(\"buff\", 4)\nright_click(\"song\", 1)\n",
            Path::new("private")
        )
        .unwrap(),
        [
            Step::RightClick(ClickTarget::Buff(true, 3)),
            Step::RightClick(ClickTarget::Buff(false, 0))
        ]
    );
    assert!(parse("right_click(\"buff\", 0)\n", Path::new("private")).is_err());
}

#[test]
fn parses_the_skins_effects_window_buttons() {
    assert_eq!(
        parse(
            "hover(\"buff\", 1)\nhover(\"song\", 2)\n",
            Path::new("private")
        )
        .unwrap(),
        [
            Step::Hover(ClickTarget::Buff(true, 0)),
            Step::Hover(ClickTarget::Buff(false, 1)),
        ]
    );
    assert!(parse("hover(\"buff\", 0)\n", Path::new("private")).is_err());
}

#[test]
fn parses_the_skins_merchant_window_clicks() {
    assert_eq!(
        parse(
            "click(\"merchant_row\", 3)\nclick(\"buy_chosen\")\nclick(\"sell_chosen\")\n",
            Path::new("private")
        )
        .unwrap(),
        [
            Step::Click(ClickTarget::Trade(TradeClick::Choose(3))),
            Step::Click(ClickTarget::Trade(TradeClick::BuyChosen)),
            Step::Click(ClickTarget::Trade(TradeClick::SellChosen)),
        ]
    );
}

#[test]
fn parses_a_windows_own_done_button() {
    assert_eq!(
        parse(
            "click(\"done\", \"bank\")\nhover(\"done\", \"world-container\")\n",
            Path::new("private")
        )
        .unwrap(),
        [
            Step::Click(ClickTarget::Done("bank")),
            Step::Hover(ClickTarget::Done("world-container")),
        ]
    );
    assert!(parse("click(\"done\", \"nowhere\")\n", Path::new("private")).is_err());
}

#[test]
fn parses_a_skin_button_by_its_screen_id() {
    let base = Path::new("private");
    assert_eq!(
        parse(
            "click(\"button\", \"bank\", \"Fake_Button1\")\n\
                 right_click(\"button\", \"bank\", \"Fake_Button1\")\n\
                 hover(\"button\", \"merchant\", \"FakeButton\")\n\
                 hold_click(500, \"button\", \"bank\", \"FakeButton\")\n",
            base
        )
        .unwrap(),
        [
            Step::Click(ClickTarget::Button("bank", "Fake_Button1")),
            Step::RightClick(ClickTarget::Button("bank", "Fake_Button1")),
            Step::Hover(ClickTarget::Button("merchant", "FakeButton")),
            Step::HoldClick(
                ClickTarget::Button("bank", "FakeButton"),
                Duration::from_millis(500)
            ),
        ]
    );
    for bad in [
        "click(\"button\", \"bank\")",
        "click(\"button\", \"nowhere\", \"FakeButton\")",
        "click(\"button\", \"bank\", \"Fake-Button\")",
        "click(\"button\", \"bank\", \"Fake\", \"Button\")",
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
    let long = format!("click(\"button\", \"bank\", \"{}\")", "A".repeat(65));
    assert!(parse(&long, base).is_err());
}

#[test]
fn parses_place_walks_without_a_target() {
    let base = Path::new("private");
    assert_eq!(parse("walk_to(12, -34, 5, 2, 15000)\nwalk_exit(7, 1, 20000)\nwalk_exit(\"zone\", 54, 1, 20000)", base).unwrap(), [
        Step::WalkPlace { destination: PlaceDestination::Coordinates([12.0, -34.0, 5.0]), range: 2.0, duration: Duration::from_secs(15) },
        Step::WalkPlace { destination: PlaceDestination::ExitReference(7), range: 1.0, duration: Duration::from_secs(20) },
        Step::WalkPlace { destination: PlaceDestination::ExitZone(54), range: 1.0, duration: Duration::from_secs(20) },
    ]);
    for bad in [
        "walk_to(NaN, 0, 0, 1, 10)",
        "walk_to(0, inf, 0, 1, 10)",
        "walk_to(1000001, 0, 0, 1, 10)",
        "walk_to(0, 0, 0, 0, 10)",
        "walk_exit(-1, 1, 10)",
        "walk_exit(\"zone\", 65536, 1, 10)",
        "walk_exit(7, 1, 1800001)",
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
}

#[test]
fn parses_the_quantity_windows_slider_and_number_box() {
    let base = Path::new("private");
    assert_eq!(
        parse(
            "click(\"slider\", \"quantity\", 50)\nclick(\"slider\", \"max_fps\", 10)\nclick(\"slider\", \"run_boost\", 50)\nclick(\"slider\", \"run_boost\", 100)\nclick(\"pick\", \"amount\")\npress(\"backspace\")\n",
            base
        )
        .unwrap(),
        [
            Step::Click(ClickTarget::Slider(SliderClick::Quantity, 50)),
            Step::Click(ClickTarget::Slider(
                SliderClick::Level(eq_client_core::options::Level::MaxFps),
                10
            )),
            Step::Click(ClickTarget::Slider(
                SliderClick::Level(eq_client_core::options::Level::RunSpeed),
                50
            )),
            Step::Click(ClickTarget::Slider(
                SliderClick::Level(eq_client_core::options::Level::RunSpeed),
                100
            )),
            Step::Click(ClickTarget::Pick(PickButton::Amount)),
            Step::Press(vec![KeyCode::Backspace]),
        ]
    );
    for bad in [
        "click(\"slider\", \"quantity\", 101)",
        "click(\"slider\", \"amount\", 5)",
        "click(\"pick\", \"all\")",
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
}

#[test]
fn chat_waits_and_keeping_away_take_their_words_and_limits() {
    use super::{Step, parse_words};
    assert_eq!(
        parse_words("wait_text", &["adhere to the ground", "8000"]),
        Ok(Step::WaitText(
            "adhere to the ground".into(),
            Duration::from_secs(8)
        ))
    );
    assert_eq!(parse_words("forget_text", &[]), Ok(Step::ForgetText));
    assert_eq!(
        parse_words("keep_away", &["60", "3000"]),
        Ok(Step::KeepAway(60.0, Duration::from_secs(3)))
    );
    let long = "x".repeat(121);
    for (command, words) in [
        ("wait_text", vec!["", "1000"]),
        ("wait_text", vec![long.as_str(), "1000"]),
        ("wait_text", vec!["worn off"]),
        ("forget_text", vec!["now"]),
        ("keep_away", vec!["0", "1000"]),
        ("keep_away", vec!["500", "1000"]),
        ("keep_away", vec!["60"]),
    ] {
        assert!(parse_words(command, &words).is_err(), "{command} {words:?}");
    }
}

#[test]
fn travel_and_guard_forms_589_are_bounded() {
    assert!(matches!(
        parse_words("walk_to", &["2", "3", "1", "50"]),
        Ok(Step::WalkPlace {
            destination: PlaceDestination::SameFloor(_),
            ..
        })
    ));
    assert!(
        matches!(parse_words("cross_zone",&["QEYNOS","7","2","100"]),Ok(Step::CrossZone{zone,exit:Some((PlaceDestination::ExitReference(7),_)),..}) if zone=="qeynos")
    );
    assert!(parse_words("cross_zone", &["qeynos", "120001"]).is_err());
    assert!(parse_words("cross_zone", &["?", "100"]).is_err());
    assert!(parse_words("abort_if", &["hp_below", "101"]).is_err());
    assert!(parse_words("abort_if", &["height_rise", "NaN"]).is_err());
    assert!(parse_words("abort_if", &["popup", "1"]).is_err());
    assert!(parse_words("runbook_mark", &["0", "x"]).is_err());
}

#[test]
fn a_journey_names_a_zone_and_maybe_a_place_there() {
    let minute = Duration::from_secs(60);
    assert_eq!(
        parse_words("travel_to", &["QeyToQrg", "60000"]),
        Ok(Step::Travel {
            zone: "qeytoqrg".into(),
            place: None,
            timeout: minute,
        })
    );
    assert_eq!(
        parse_words("travel_to", &["qeytoqrg", "1", "-2", "3", "5", "60000"]),
        Ok(Step::Travel {
            zone: "qeytoqrg".into(),
            place: Some(([1.0, -2.0, 3.0], 5.0)),
            timeout: minute,
        })
    );
    for words in [
        vec!["qeytoqrg"],
        vec!["?", "60000"],
        vec!["qeytoqrg", "10800001"],
        vec!["qeytoqrg", "1", "2", "5", "60000"],
        vec!["qeytoqrg", "1", "2", "NaN", "5", "60000"],
    ] {
        assert!(parse_words("travel_to", &words).is_err(), "{words:?}");
    }
}

#[test]
fn sacrifice_answer_requires_exact_identity_and_a_deliberate_yes_or_no() {
    assert_eq!(
        parse(
            "answer_sacrifice(6, 14, True)\nanswer_sacrifice(6, 15, False)",
            Path::new(".")
        )
        .unwrap(),
        [
            Step::Click(ClickTarget::Sacrifice {
                admission: 6,
                sequence: 14,
                accept: true
            }),
            Step::Click(ClickTarget::Sacrifice {
                admission: 6,
                sequence: 15,
                accept: false
            }),
        ]
    );
    for text in [
        "answer_sacrifice(True)",
        "answer_sacrifice(True, 14, False)",
        "answer_sacrifice(6, True, False)",
        "answer_sacrifice(6, 14)",
        "answer_sacrifice(0, 14, True)",
        "answer_sacrifice(6, 0, True)",
        "answer_sacrifice(6, 14, 1)",
        "answer_sacrifice(6, 14, auto)",
    ] {
        assert!(parse(text, Path::new(".")).is_err(), "{text}");
    }
}

#[test]
fn preview_wheel_is_a_separate_bounded_target_from_world_wheel() {
    assert_eq!(
        parse(
            "wheel(\"preview\", -2.5)\nwheel(\"world\", 1)",
            Path::new(".")
        )
        .unwrap(),
        [Step::PreviewWheel(-2.5), Step::WorldWheel(1.0)]
    );
    for source in [
        "wheel(\"preview\", 65)",
        "wheel(\"preview\", -65)",
        "wheel(\"preview\", \"NaN\")",
        "wheel(\"preview\")",
    ] {
        assert!(parse(source, Path::new(".")).is_err(), "{source}");
    }
}
#[test]
fn raid_editors_and_native_selected_looter_clicks_have_script_routes() {
    let steps = parse(
        concat!(
            "raid_motd(7, \"Assemble  here\")\n",
            "raid_note(7, \"Friend\", \"Main healer\")\n",
            "raid_motd(7, \"\")\n",
            "click(\"raid\", \"addlooter\")\n",
            "click(\"raid\", \"removelooter\")\n",
            "click(\"raid\", \"options\")\n",
            "click(\"button\", \"raid\", \"UpdateMOTDButton\")\n"
        ),
        Path::new("."),
    )
    .unwrap();
    assert_eq!(
        steps,
        [
            Step::RaidText {
                admission: 7,
                member: None,
                text: "Assemble  here".into()
            },
            Step::RaidText {
                admission: 7,
                member: Some("Friend".into()),
                text: "Main healer".into()
            },
            Step::RaidText {
                admission: 7,
                member: None,
                text: String::new(),
            },
            Step::Click(ClickTarget::Raid(RaidClick::Looter(true))),
            Step::Click(ClickTarget::Raid(RaidClick::Looter(false))),
            Step::Click(ClickTarget::Toggle("raid-options")),
            Step::Click(ClickTarget::Button("raid", "UpdateMOTDButton")),
        ]
    );
    for bad in [
        "raid_motd(7)",
        "raid_note(7, \"Friend\")",
        "raid_note(7, \"Two Names\", \"One draft\")",
        "raid_motd(7, \"Two\", \"arguments\")",
        "raid_motd(\"old\", \"Text\")",
    ] {
        assert!(parse(bad, Path::new(".")).is_err(), "{bad}");
    }
}

#[test]
fn raid_notes_selector_parses_one_based_rows_without_changing_legacy_forms() {
    let steps = parse(
        concat!(
            "click(\"raid_row\", \"grouped\", 2)\n",
            "click(\"raid_row\", \"ungrouped\", 2)\n",
            "click(\"raid_row\", \"notes\", 2)\n",
            "right_click(\"raid_row\", \"notes\", 2)\n",
            "hover(\"raid_row\", \"notes\", 2)\n"
        ),
        Path::new("."),
    )
    .unwrap();
    assert_eq!(steps[0], Step::Click(ClickTarget::RaidRow(true, 1)));
    assert_eq!(steps[1], Step::Click(ClickTarget::RaidRow(false, 1)));
    let Step::Click(notes) = steps[2] else {
        panic!("expected a Notes click");
    };
    assert_eq!(notes, ClickTarget::RaidNotesRow(1));
    assert_ne!(notes, ClickTarget::RaidRow(true, 1));
    assert_ne!(notes, ClickTarget::RaidRow(false, 1));
    assert_eq!(steps[3], Step::RightClick(notes));
    assert_eq!(steps[4], Step::Hover(notes));
    for bad in [
        "click(\"raid_row\", \"notes\", 0)",
        "click(\"raid_row\", \"notes\", -1)",
        "click(\"raid_row\", \"notes\", 18446744073709551616)",
        "click(\"raid_row\", \"looters\", 1)",
        "click(\"raid_row\", \"Notes\", 1)",
        "click(\"raid_row\", \"notes\")",
        "click(\"raid_row\", \"notes\", 1, 2)",
    ] {
        assert!(parse(bad, Path::new(".")).is_err(), "{bad}");
    }
}

#[test]
fn resize_parses_signed_edge_and_corner_deltas_only() {
    let base = Path::new("private");
    for (edge, x, y) in [
        ("left", -1, 0),
        ("right", 1, 0),
        ("top", 0, -1),
        ("bottom", 0, 1),
        ("top_left", -1, -1),
        ("top_right", 1, -1),
        ("bottom_left", -1, 1),
        ("bottom_right", 1, 1),
    ] {
        let source = format!(r#"resize("chat-group-1", "{edge}", {x}, {y})"#);
        assert_eq!(
            parse(&source, base).unwrap(),
            [Step::Resize(
                "chat-group-1".into(),
                (x, y),
                bevy_math::Vec2::new(f32::from(x), f32::from(y))
            )]
        );
    }
    for bad in [
        r#"resize("chat", "left", 10)"#,
        r#"resize("nowhere", "right", 1, 0)"#,
        r#"resize("chat", "middle", 2, 0)"#,
        r#"resize("chat", "left", 0, 0)"#,
        r#"resize("chat", "left", 10, 1)"#,
        r#"resize("chat", "bottom", -1, 1)"#,
        r#"resize("chat", "bottom_right", 1, 10001)"#,
    ] {
        assert!(parse(bad, base).is_err(), "{bad}");
    }
    assert!(super::parse_words("resize", &["chat", "top", "0", "NaN"]).is_err());
}

#[test]
fn group_decline_click_targets_the_invitation_button() {
    let steps = parse(r#"click("group", "decline")"#, Path::new(".")).unwrap();
    assert_eq!(
        steps,
        [Step::Click(ClickTarget::Button("group", "DeclineButton"))]
    );
}

#[test]
fn map_toolbar_and_layer_steps_use_the_named_controls() {
    let base = std::path::Path::new(".");
    for line in [
        r#"click("map", "toolbar")"#,
        r#"click("map_layer", 1, "hidden")"#,
        r#"click("map_layer", 2, "visible")"#,
        r#"click("map_layer", 3, "active")"#,
        r#"click("map_label", "Layer", "Ten", "Mark")"#,
        r#"click("button", "map-toolbar", "MTW_SaveMapButton")"#,
        r#"click("button", "map", "MVW_Layer1Button")"#,
    ] {
        assert!(
            matches!(parse(line, base).unwrap().as_slice(), [Step::Click(_)]),
            "{line}"
        );
    }
    for line in [
        r#"click("map_layer", 0, "hidden")"#,
        r#"click("map_layer", 4, "active")"#,
        r#"click("map_layer", 2, "toggle")"#,
        r#"click("map_label")"#,
    ] {
        assert!(parse(line, base).is_err(), "{line}");
    }
}

#[test]
fn health_clicks_name_a_player_or_one_of_five_occupied_places() {
    let steps = parse(
        r#"click("player_name")
click("player_bar")
click("group_name", 1)
right_click("group_bar", 5)"#,
        Path::new("private"),
    )
    .unwrap();
    assert_eq!(
        steps,
        [
            Step::Click(ClickTarget::Health {
                member: None,
                name: true
            }),
            Step::Click(ClickTarget::Health {
                member: None,
                name: false
            }),
            Step::Click(ClickTarget::Health {
                member: Some(0),
                name: true
            }),
            Step::RightClick(ClickTarget::Health {
                member: Some(4),
                name: false
            }),
        ]
    );
    for invalid in [
        r#"click("group_name", 0)"#,
        r#"click("group_bar", 6)"#,
        r#"click("group_name")"#,
        r#"click("player_bar", 1)"#,
    ] {
        assert!(parse(invalid, Path::new("private")).is_err());
    }
}
