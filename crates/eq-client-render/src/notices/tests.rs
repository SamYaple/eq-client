use super::*;
use eq_client_core::Coins;
use eq_client_core::creation::CreationOutcome;

#[test]
fn autosplit_answers_use_the_installed_toggle_lines_and_color() {
    let messages = Messages::parse("EQST0002\n0 0\n13197 sharing\n13198 keeping\n");
    for (on, line) in [(true, "sharing"), (false, "keeping")] {
        assert_eq!(
            wording(&Notice::AutoSplit(on), Some(&messages)),
            [(Place::Chat, Said::official(line).typed(273))]
        );
    }
}

#[test]
fn partner_trade_item_uses_9028_and_fixed_message_type_ten() {
    let notice = Notice::TradeItemOffered {
        partner: "Peer".into(),
        item: "Item".into(),
    };
    let messages = Messages::parse("EQST0002\n0 0\n9028 synthetic %2 from %1\n");
    assert_eq!(
        wording(&notice, Some(&messages)),
        [(
            Place::Chat,
            Said::official("synthetic Item from Peer").typed(10)
        )]
    );
    assert_eq!(
        wording(&notice, None),
        [(
            Place::Chat,
            Said::own("Peer has offered you a Item.").typed(10)
        )]
    );
}

fn melee_notice(generation: eq_client_core::GameDialect, source_id: u16, target_id: u16) -> Notice {
    Notice::Damage {
        generation,
        damage: eq_client_core::combat::Damage {
            source_id,
            target_id,
            kind: 4,
            spell_id: None,
            outcome: eq_client_core::combat::DamageOutcome::Hit(33),
            push: None,
        },
        own_id: 7,
        own_pet: false,
        reflexive: None,
        source: Some("a_rat".into()),
        target: Some("a_rat".into()),
    }
}

fn melee_words() -> Messages {
    Messages::parse(
        "EQST0002\n0 0\n12185 LocalSubject\n12186 LocalReflexive\n12187 LocalObject\n12183 localhit\n12184 localhits\n12160 amount%1\n12162 %1 %2 %3 %4\n",
    )
}

#[test]
fn two_self_melee_records_keep_two_rows_and_only_titanium_uses_the_local_reflexive() {
    use eq_client_core::{
        GameDialect,
        chat::{ChatHistory, ChatTab},
    };
    let messages = melee_words();
    for generation in [GameDialect::Titanium, GameDialect::EqMac, GameDialect::Rof2] {
        let notice = melee_notice(generation, 7, 7);
        let mut history = ChatHistory::default();
        for _ in 0..2 {
            for (place, said) in wording(&notice, Some(&messages)) {
                assert_eq!(place, Place::Chat);
                history.push(crate::chat::system_line(said));
            }
        }
        let rows = history.lines(ChatTab::All);
        assert_eq!(rows.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [1, 2]);
        let word = if generation == GameDialect::Titanium {
            "LocalReflexive"
        } else {
            "LocalObject"
        };
        for (_, row) in rows {
            assert_eq!(
                row.message.text,
                format!("LocalSubject localhit {word} amount33")
            );
        }
    }
}

#[test]
fn other_to_self_melee_keeps_the_installed_object_word_in_every_dialect() {
    use eq_client_core::GameDialect;
    let messages = melee_words();
    for generation in [GameDialect::Titanium, GameDialect::EqMac, GameDialect::Rof2] {
        assert_eq!(
            wording(&melee_notice(generation, 9, 7), Some(&messages)),
            [(
                Place::Chat,
                Said::official("A rat localhits LocalObject amount33")
            )]
        );
    }
}

#[test]
fn self_to_other_melee_keeps_the_received_name_in_every_dialect() {
    use eq_client_core::GameDialect;
    let messages = melee_words();
    for generation in [GameDialect::Titanium, GameDialect::EqMac, GameDialect::Rof2] {
        assert_eq!(
            wording(&melee_notice(generation, 7, 9), Some(&messages)),
            [(
                Place::Chat,
                Said::official("LocalSubject localhit a rat amount33")
            )]
        );
        let bystander = wording(&melee_notice(generation, 8, 9), Some(&messages));
        match generation {
            GameDialect::Titanium => assert_eq!(
                bystander,
                [(
                    Place::Chat,
                    Said::official("A rat localhits a rat amount33")
                )]
            ),
            GameDialect::EqMac | GameDialect::Rof2 => {
                assert_eq!(bystander, [] as [(Place, Said); 0]);
            }
        }
    }
}

#[test]
fn received_sale_uses_native_coin_fragments_arguments_and_message_type() {
    let messages = Messages::parse(
        "EQST0002\n0 4\n1361 amount%1 merchant=%2 item=%3\n1365 fallback merchant\n2411  %1S\n2412  %1C\n",
    );
    let notice = Notice::MerchantSold {
        merchant: "Iludarae".into(),
        item: "Bat Fur".into(),
        price: 14,
        no_value: false,
    };
    assert_eq!(
        wording(&notice, Some(&messages)),
        [(
            Place::Chat,
            Said::official("amount 1S 4C merchant=Iludarae item=Bat Fur").typed(0x114)
        )]
    );
}

#[test]
fn received_sale_without_value_uses_native_text_and_spacing() {
    let messages = Messages::parse(
        "EQST0002\n0 2\n1361 You receive%1 from %2 for the %3(s).\n2408  absolutely nothing\n",
    );
    let notice = Notice::MerchantSold {
        merchant: "Terri Woodshape".into(),
        item: "Tasty Candy".into(),
        price: 0,
        no_value: true,
    };
    let line = "You receive absolutely nothing from Terri Woodshape for the Tasty Candy(s).";
    assert_eq!(
        wording(&notice, Some(&messages)),
        [(Place::Chat, Said::official(line).typed(0x114))]
    );
    assert_eq!(
        wording(&notice, None),
        [(Place::Chat, Said::own(line).typed(0x114))]
    );
    // Use the installed no-value entry rather than hardcoding its words.
    let translated = Messages::parse(
        "EQST0002\n0 2\n1361 amount%1 merchant=%2 item=%3\n2408  no-value translation\n",
    );
    assert_eq!(
        wording(&notice, Some(&translated)),
        [(
            Place::Chat,
            Said::official("amount no-value translation merchant=Terri Woodshape item=Tasty Candy")
                .typed(0x114)
        )]
    );
}

#[test]
fn received_sale_rounding_to_zero_keeps_the_numeric_formatter() {
    let messages = Messages::parse(
        "EQST0002\n0 2\n1361 You receive%1 from %2 for the %3(s).\n2408  absolutely nothing\n",
    );
    let notice = Notice::MerchantSold {
        merchant: "Terri Woodshape".into(),
        item: "Tiny value".into(),
        price: 0,
        no_value: false,
    };
    assert_eq!(
        wording(&notice, Some(&messages)),
        [(
            Place::Chat,
            Said::official("You receive from Terri Woodshape for the Tiny value(s).").typed(0x114)
        )]
    );
}

#[test]
fn practice_bookkeeping_does_not_invent_chat() {
    use eq_client_core::training::PracticeUpdate;
    for update in [
        PracticeUpdate::Requested {
            skill: 0,
            estimated_cost: 0,
        },
        PracticeUpdate::SkillRaised { skill: 0, value: 1 },
        PracticeUpdate::Unanswered { skill: 0 },
        PracticeUpdate::OutcomeUnknown {
            skill: 100,
            estimated_cost: 10,
        },
        PracticeUpdate::PointsUncertain,
    ] {
        assert_eq!(wording(&Notice::TrainingPractice(update), None), Vec::new());
    }
}

#[test]
fn mac_language_training_says_the_programs_lines() {
    // Synthetic stand-ins for 0x327d, 0x327e, 0x2f21, 0x2f22, 0x2f23,
    // language 5's name (0xc84) and the common tongue's two (0xc29,
    // 0xc2a).
    let messages = Messages::parse(
        "EQST0002\n0 8\n12925 synthetic no points.\n12926 synthetic %1 done.\n\
             12065 synthetic poor at %1.\n12066 synthetic %1 first %2.\n\
             12067 synthetic %1 more %2.\n3204 Fifth\n3113 Alt\n3114 Plain\n",
    );
    let refused = |string_id, arguments: &[&str], common_alternate| {
        wording(
            &Notice::TrainingRefused {
                reason: "own words".into(),
                string_id,
                arguments: arguments.iter().map(|word| (*word).to_owned()).collect(),
                common_alternate,
            },
            Some(&messages),
        )
    };
    let line = |said: Said| [(Place::Chat, said)];
    assert_eq!(
        refused(Some(12925), &[], None),
        line(Said::official("synthetic no points."))
    );
    assert_eq!(
        refused(Some(12926), &["5"], None),
        line(Said::official("synthetic Fifth done."))
    );
    assert_eq!(
        refused(Some(12926), &["0"], Some(false)),
        line(Said::official("synthetic Plain done."))
    );
    // The common tongue's name waits on the world's choice.
    assert_eq!(
        refused(Some(12926), &["0"], None),
        line(Said::own("own words"))
    );
    assert_eq!(
        refused(Some(12065), &["Guildmaster"], None),
        line(Said::official("synthetic poor at Guildmaster.").typed(0x111))
    );
    assert_eq!(refused(None, &[], None), line(Said::own("own words")));
    let practiced = |first| {
        wording(
            &Notice::LanguagePracticed {
                trainer: "Guildmaster".into(),
                language: 5,
                first,
                common_alternate: None,
            },
            Some(&messages),
        )
    };
    assert_eq!(
        practiced(true),
        line(Said::official("synthetic Guildmaster first Fifth.").typed(0x111))
    );
    assert_eq!(
        practiced(false),
        line(Said::official("synthetic Guildmaster more Fifth.").typed(0x111))
    );
}

#[test]
fn environmental_damage_prints_the_programs_lines_in_its_colours() {
    // Synthetic stand-ins for 0x30c1, 0x2f9b, 0x2f60 and 0x2f63.
    let messages = Messages::parse(
        "EQST0002\n0 4\n12481 synthetic hurt for %1.\n12187 SYNTHETIC-YOU\n\
             12128 %1 synthetic drown.\n12131 %1 synthetic burn.\n",
    );
    let lines = |reported, record| {
        wording(
            &Notice::EnvironmentalDamage { reported, record },
            Some(&messages),
        )
    };
    assert_eq!(
        lines(Some(13), Some((12128, 266))),
        [
            (
                Place::Chat,
                Said::official("synthetic hurt for 13.").typed(283)
            ),
            (
                Place::Chat,
                Said::official("SYNTHETIC-YOU synthetic drown.").typed(266)
            ),
        ]
    );
    // No record went: the amount line alone.
    assert_eq!(
        lines(Some(13), None),
        [(
            Place::Chat,
            Said::official("synthetic hurt for 13.").typed(283)
        )]
    );
    // A record from the server: its line alone, in its colour.
    assert_eq!(
        lines(None, Some((12131, 329))),
        [(
            Place::Chat,
            Said::official("SYNTHETIC-YOU synthetic burn.").typed(329)
        )]
    );
    // Without the installation's strings nothing prints.
    let unworded = Notice::EnvironmentalDamage {
        reported: Some(13),
        record: None,
    };
    assert_eq!(wording(&unworded, None), []);
}

#[test]
fn a_song_stop_says_the_programs_line_alone_on_titanium() {
    let stopped = Notice::SongStopped {
        spell_id: 42,
        string_id: 12687,
    };
    let messages = Messages::parse("EQST0002\n0 1\n12687 Synthetic song stop.\n");
    assert_eq!(
        wording(&stopped, Some(&messages)),
        [(Place::Chat, Said::official("Synthetic song stop."))]
    );
    assert_eq!(
        wording(&stopped, None),
        [(Place::Chat, "Your song ends.".into())]
    );
    // Where the program says each stop (Titanium), our own
    // unconfirmed-stop lines aren't shown; on the Mac-era servers, which
    // send no program line, they are.
    for released_cast in [false, true] {
        let unconfirmed = Notice::SongStopUnconfirmed { released_cast };
        assert!(!ours_shown(
            &unconfirmed,
            eq_client_core::GameDialect::Titanium
        ));
        assert!(ours_shown(&unconfirmed, eq_client_core::GameDialect::EqMac));
    }
    assert!(ours_shown(&stopped, eq_client_core::GameDialect::Titanium));
}

#[test]
fn a_bearing_names_its_side_word_by_its_words() {
    let messages = Messages::parse(
        "EQST0002\n0 2\n12677 %1 synthetic ahead, %2 side\n12674 synthetic-right\n",
    );
    let bearing = |side: &str| Notice::ProgramLine {
        string_id: 12677,
        arguments: vec!["a bat".into(), side.into()],
        lines: vec![1],
        said: "Tracking: a bat ahead to one side".into(),
    };
    assert_eq!(
        wording(&bearing("12674"), Some(&messages)),
        [(
            Place::Chat,
            Said::official("a bat synthetic ahead, synthetic-right side")
        )]
    );
    // A side word the installation lacks: the client's words say it all,
    // never a bare string number.
    assert_eq!(
        wording(&bearing("12675"), Some(&messages)),
        [(Place::Chat, "Tracking: a bat ahead to one side".into())]
    );
}

#[test]
fn a_report_says_this_clients_line_only_where_the_server_says_none() {
    use eq_client_core::reports::ReportKind;
    let line = |notice| wording(&notice, None);
    assert_eq!(
        line(Notice::ReportSent(ReportKind::Petition)),
        [(Place::Chat, Said::own("Your petition was sent."))]
    );
    assert_eq!(
        line(Notice::ReportSent(ReportKind::Bug)),
        [(Place::Chat, Said::own("Your bug report was sent."))]
    );
    // Feedback's servers answer it themselves.
    assert_eq!(line(Notice::ReportSent(ReportKind::Feedback)), []);
    assert_eq!(
        line(Notice::ReportRefused {
            report: ReportKind::Petition,
            reason: "Wait a little before sending another petition.".into()
        }),
        [(
            Place::Chat,
            Said::own("Wait a little before sending another petition.")
        )]
    );
}

#[test]
fn a_chat_pace_refusal_is_the_players_own_line() {
    let reason = "You are sending chat too fast. Wait 1 second.";
    assert_eq!(
        wording(
            &Notice::ChatRefused {
                reason: reason.into()
            },
            None
        ),
        [(Place::Chat, Said::own(reason))]
    );
}

#[test]
fn a_refused_creation_says_which_step_on_the_status_line() {
    let line = |outcome| {
        wording(
            &Notice::CreationRefused {
                name: "Testcleric".into(),
                outcome,
            },
            None,
        )
    };
    assert_eq!(
        line(CreationOutcome::NameRefused),
        [(
            Place::Status,
            "The server refused the name Testcleric.".into()
        )]
    );
    assert_eq!(
        line(CreationOutcome::CreationRefused),
        [(
            Place::Status,
            "The server approved the name Testcleric but could not create the character.".into()
        )]
    );
    assert_eq!(
        line(CreationOutcome::NotSent),
        [(
            Place::Status,
            "Testcleric was not sent: this client cannot create that character on this server."
                .into()
        )]
    );
}

#[test]
fn looted_coins_use_native_us_names_order_and_separators() {
    let messages = Messages::parse("EQST0002\n0 1\n12072 You receive %1 from the corpse.\n");
    for (amounts, words) in [
        ([1, 0, 0, 0], "1 platinum"),
        ([0, 2, 0, 0], "2 gold"),
        ([0, 0, 3, 0], "3 silver"),
        ([0, 0, 0, 4], "4 copper"),
        ([1, 2, 0, 0], "1 platinum and 2 gold"),
        ([1, 0, 3, 0], "1 platinum and 3 silver"),
        ([1, 0, 0, 4], "1 platinum and 4 copper"),
        ([0, 2, 3, 0], "2 gold and 3 silver"),
        ([0, 2, 0, 4], "2 gold and 4 copper"),
        ([0, 0, 3, 4], "3 silver and 4 copper"),
        ([1, 2, 3, 0], "1 platinum, 2 gold and 3 silver"),
        ([1, 2, 0, 4], "1 platinum, 2 gold and 4 copper"),
        ([1, 0, 3, 4], "1 platinum, 3 silver and 4 copper"),
        ([0, 2, 3, 4], "2 gold, 3 silver and 4 copper"),
        ([1, 2, 3, 4], "1 platinum, 2 gold, 3 silver and 4 copper"),
        ([0, 0, 0, 1], "1 copper"),
        ([0, 0, 0, 8], "8 copper"),
        ([0, 0, 0, 100], "100 copper"),
        ([0, 0, 15, 12], "15 silver and 12 copper"),
        ([0, 0, 0, 2_147_483_647], "2147483647 copper"),
    ] {
        let [platinum, gold, silver, copper] = amounts;
        let coins = Coins {
            platinum,
            gold,
            silver,
            copper,
        };
        assert_eq!(loot_coin_amount(coins), words);
        assert_eq!(
            wording(&Notice::LootCoins(coins), Some(&messages)),
            [(
                Place::Chat,
                Said::official(format!("You receive {words} from the corpse.")).typed(0x11d)
            )]
        );
    }
    assert_eq!(loot_coin_amount(Coins::default()), "");
}

#[test]
fn loot_replies_say_what_the_corpse_gave_or_refused() {
    let line = |notice| wording(&notice, None);
    let coins = Coins {
        platinum: 0,
        gold: 1,
        silver: 0,
        copper: 2,
    };
    assert_eq!(
        line(Notice::LootCoins(coins)),
        [(
            Place::Chat,
            Said::own("You receive 1 gold and 2 copper from the corpse.").typed(0x11d)
        )]
    );
    // With the installed strings, the official line names the coins.
    let messages = Messages::parse("EQST0002\n0 1\n12072 Took %1.\n");
    assert_eq!(
        wording(&Notice::LootCoins(coins), Some(&messages)),
        [(
            Place::Chat,
            Said::official("Took 1 gold and 2 copper.").typed(0x11d)
        )]
    );
    assert_eq!(
        line(Notice::ItemRefused),
        [(Place::Chat, "You cannot take that item.".into())]
    );
    assert_eq!(
        line(Notice::LootRefused(LootResponse::TooFar)),
        [(Place::Chat, "That corpse is out of reach.".into())]
    );
    // With the installed strings, each refusal the official client has
    // its own string for reads in it.
    let refusals = Messages::parse(
        "EQST0002
0 4
12073 Busy corpse.
12070 Not yet.
5154 Hostile near.
12390 Too far.
",
    );
    for (response, said) in [
        (LootResponse::SomeoneElse, "Busy corpse."),
        (LootResponse::NotAtThisTime, "Not yet."),
        (LootResponse::Hostiles, "Hostile near."),
        (LootResponse::TooFar, "Too far."),
    ] {
        assert_eq!(
            wording(&Notice::LootRefused(response), Some(&refusals)),
            [(Place::Chat, Said::official(said))]
        );
    }
    // An answer it has no string for stays in this client's words.
    assert_eq!(
        wording(
            &Notice::LootRefused(LootResponse::Other(9)),
            Some(&refusals)
        ),
        [(Place::Chat, "You cannot loot that corpse.".into())]
    );
    assert_eq!(
        line(Notice::ShopRefused),
        [(Place::Chat, "That merchant will not trade with you.".into())]
    );
}

#[test]
fn bandaging_speaks_in_the_installed_words_with_whom_it_names() {
    use eq_client_core::bind_wound::{BindWoundEnd, BindWoundUpdate};
    let messages = Messages::parse(
        "EQST0002
0 3
420 Closer to %1, please.
1436 Moved, failed.
12437 Wrapping %1.
",
    );
    let started = Notice::BindWound(BindWoundUpdate::Started {
        target: Some("Firiona".into()),
    });
    assert_eq!(
        wording(&started, Some(&messages)),
        [(Place::Chat, Said::official("Wrapping Firiona."))]
    );
    assert_eq!(
        wording(&started, None),
        [(Place::Chat, "You start bandaging Firiona.".into())]
    );
    let ended = Notice::BindWound(BindWoundUpdate::Ended(BindWoundEnd::YouMoved));
    assert_eq!(
        wording(&ended, Some(&messages)),
        [(Place::Chat, Said::official("Moved, failed."))]
    );
    // A string the installation lacks falls back to the session's words.
    let complete = Notice::BindWound(BindWoundUpdate::Ended(BindWoundEnd::Complete));
    assert_eq!(
        wording(&complete, Some(&messages)),
        [(Place::Chat, BindWoundEnd::Complete.text().into())]
    );
    assert_eq!(
        wording(
            &Notice::BindWound(BindWoundUpdate::Unlocked),
            Some(&messages)
        ),
        []
    );
    let far = Notice::AbilityRefused {
        reason: "Firiona is too far away to bandage".into(),
        string_id: Some(420),
        arguments: vec!["Firiona".into()],
    };
    assert_eq!(
        wording(&far, Some(&messages)),
        [(Place::Chat, Said::official("Closer to Firiona, please."))]
    );
}

#[test]
fn expired_bandaging_distinguishes_the_received_stock_from_an_unknown_result() {
    for (stock_uncertain, expected) in [
        (
            true,
            "The bandage result is unconfirmed. Wait for an inventory update before using the affected bandages.",
        ),
        (
            false,
            "Bandage stock updated. The server did not report a bandaging result in time.",
        ),
    ] {
        assert_eq!(
            wording(
                &Notice::BindWound(BindWoundUpdate::Unconfirmed { stock_uncertain }),
                None,
            ),
            [(Place::Chat, Said::own(expected))]
        );
    }
}

#[test]
fn a_refused_combine_speaks_in_the_installed_words_when_it_can() {
    let notice = Notice::CombineRefused {
        reason: "Empty the cursor first.".into(),
        string_id: Some(12024),
    };
    let messages = Messages::parse(
        "EQST0002
0 1
12024 Hands full.
",
    );
    assert_eq!(
        wording(&notice, Some(&messages)),
        [(Place::Chat, Said::official("Hands full."))]
    );
    assert_eq!(
        wording(&notice, None),
        [(Place::Chat, "Empty the cursor first.".into())]
    );
}

#[test]
fn an_interrupted_cast_says_why_in_the_chat() {
    let notice = |string_id| Notice::CastInterrupted {
        string_id,
        print: eq_client_core::world::InterruptPrint::Unread,
    };
    let messages = Messages::parse(
        "EQST0002
0 2
73 Synthetic interruption.
74 %1 interrupted.
",
    );
    assert_eq!(
        wording(&notice(73), Some(&messages)),
        [(Place::Chat, Said::official("Synthetic interruption."))]
    );
    // Without the string, or with one that needs what the server never
    // sends, the client says it in its own words.
    for (id, messages) in [(74, Some(&messages)), (73, None)] {
        assert_eq!(
            wording(&notice(id), messages),
            [(
                Place::Chat,
                Said::own(format!("Casting interrupted (server reason {id})"))
            )]
        );
    }
}

#[test]
fn a_death_in_view_reads_in_the_installed_strings_for_whom_it_names() {
    let messages = Messages::parse(
        "EQST0002
0 5
12107 Felled by %1.
12108 Felled.
12113 You felled %1.
12114 %1 felled by %2.
12115 %1 felled.
",
    );
    let (player, bear, rat) = (
        Party::Player,
        Party::Named("a bear".into()),
        Party::Named("a rat".into()),
    );
    for ((victim, killer), official, own) in [
        (
            (&player, &bear),
            "Felled by a bear.",
            "You died at the hands of a bear.",
        ),
        ((&player, &Party::Unseen), "Felled.", "You died."),
        ((&rat, &player), "You felled a rat.", "You killed a rat."),
        (
            (&rat, &bear),
            "a rat felled by a bear.",
            "a rat died at the hands of a bear.",
        ),
        ((&rat, &Party::Unseen), "a rat felled.", "a rat died."),
    ] {
        let notice = Notice::Slain {
            victim: victim.clone(),
            killer: killer.clone(),
        };
        assert_eq!(
            wording(&notice, Some(&messages)),
            [(Place::Chat, Said::official(official))]
        );
        assert_eq!(wording(&notice, None), [(Place::Chat, own.into())]);
    }
}

#[test]
fn group_news_reads_in_the_installed_strings_for_whom_it_names() {
    let messages = Messages::parse(
        "EQST0002
0 6
1399 %1 is in.
12001 Out.
12004 In.
12005 %1 is out.
12280 From %1.
12281 Answer.
",
    );
    let lines = |notice: GroupNotice, messages| {
        wording(&Notice::Group(notice), messages)
            .into_iter()
            .map(|(place, said)| {
                assert_eq!(place, Place::Chat);
                said
            })
            .collect::<Vec<_>>()
    };
    let friend = || Party::Named("Friend".into());
    for (notice, official, own) in [
        (
            GroupNotice::Joined(friend()),
            "Friend is in.",
            "Friend joined the group.",
        ),
        (
            GroupNotice::Joined(Party::Player),
            "In.",
            "You are in the group now.",
        ),
        (
            GroupNotice::Left(friend()),
            "Friend is out.",
            "Friend left the group.",
        ),
        (
            GroupNotice::Left(Party::Player),
            "Out.",
            "You are out of the group.",
        ),
    ] {
        assert_eq!(
            lines(notice.clone(), Some(&messages)),
            [Said::official(official)]
        );
        assert_eq!(lines(notice, None), [Said::own(own)]);
    }
    // An invitation says who it is from, then how to answer it.
    assert_eq!(
        lines(GroupNotice::Invited("Friend".into()), Some(&messages)),
        [Said::official("From Friend."), Said::official("Answer.")]
    );
    // A string the installation lacks reads in this client's words.
    assert_eq!(
        lines(GroupNotice::Disbanded, Some(&messages)),
        [Said::own("The group has disbanded.")]
    );
}

#[test]
fn duel_news_reads_in_the_programs_lines_and_colours() {
    use eq_client_core::{socials::DuelAutoDecline, world::DuelNotice};
    let messages = Messages::parse(
        "EQST0002
0 9
1424 Begun %1.
1426 Challenged %1.
1383 Ignored %1.
1408 Fled %1 %2 %3.
12100 Won %1 %2.
12101 Ended %1 %2.
13248 No player.
13254 Challenging %1.
13252 Accepting %1.
",
    );
    let said = |notice: DuelNotice| {
        wording(&Notice::Duel(notice), Some(&messages))
            .into_iter()
            .map(|(_, said)| said)
            .collect::<Vec<_>>()
    };
    let friend = || "Friend".to_owned();
    let cases = [
        (DuelNotice::Begun(friend()), "Begun Friend.", 15),
        (DuelNotice::Challenged(friend()), "Challenged Friend.", 15),
        (DuelNotice::Challenging(friend()), "Challenging Friend.", 15),
        (DuelNotice::Accepting(friend()), "Accepting Friend.", 15),
        (DuelNotice::NoPlayerTarget, "No player.", 0x111),
        (
            DuelNotice::Won {
                own: "Me".into(),
                over: friend(),
            },
            "Won Me Friend.",
            0x10d,
        ),
        (DuelNotice::Ended(friend()), "Ended Friend Friend.", 0x10d),
        (
            DuelNotice::TurnedDown {
                by: friend(),
                reason: Some(DuelAutoDecline::Ignored),
            },
            "Ignored Friend.",
            15,
        ),
        (
            DuelNotice::Forfeited {
                own: "Me".into(),
                opponent: friend(),
            },
            "Fled Me Friend Friend.",
            0x10d,
        ),
    ];
    for (notice, line, colour) in cases {
        assert_eq!(said(notice), [Said::official(line).typed(colour)]);
    }
    // A line the installation lacks is this client's, in the same colour.
    assert_eq!(
        said(DuelNotice::NotYourself),
        [Said::own("You cannot duel yourself.").typed(0x111)]
    );
    // A turn-down the program has no line for says nothing.
    assert_eq!(
        said(DuelNotice::TurnedDown {
            by: friend(),
            reason: None
        }),
        []
    );
}

#[test]
fn yell_reward_and_level_news_read_in_the_programs_lines() {
    use eq_client_core::{Coins, world::YellBearing};
    let messages = Messages::parse(
        "EQST0002
0 6
442 Down to %1.
443 Lost %1, now %2.
1438 %1 copper%2.
1439 , from %1
1442 %1 platinum%2.
12908 %1 behind.
",
    );
    let said = |notice: Notice| {
        wording(&notice, Some(&messages))
            .into_iter()
            .map(|(_, said)| said)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        said(Notice::YellForHelp {
            name: "Friend".into(),
            bearing: Some(YellBearing::Behind)
        }),
        [Said::official("Friend behind.").typed(0x11a)]
    );
    // A band the installation lacks is this client's words.
    assert_eq!(
        said(Notice::YellForHelp {
            name: "Friend".into(),
            bearing: Some(YellBearing::Ahead)
        }),
        [Said::own("Friend yells for help!").typed(0x11a)]
    );
    assert_eq!(
        said(Notice::QuestReward {
            coins: Coins {
                platinum: 2,
                gold: 0,
                silver: 0,
                copper: 5,
            },
            giver: "Guard".into()
        }),
        [
            Said::official("5 copper, from Guard.").typed(0x111),
            Said::official("2 platinum, from Guard.").typed(0x111)
        ]
    );
    assert_eq!(
        said(Notice::LevelLost { lost: 1, level: 9 }),
        [Said::official("Down to 9.").typed(13)]
    );
    assert_eq!(
        said(Notice::LevelLost { lost: 2, level: 8 }),
        [Said::official("Lost 2, now 8.").typed(13)]
    );
}

#[test]
fn duel_yell_stat_and_coin_news_read_in_this_clients_words() {
    use eq_client_core::{Coins, socials::DuelRefusal, world::DuelNotice};
    let said = |notice: Notice| {
        wording(&notice, None)
            .into_iter()
            .map(|(_, said)| said)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        said(Notice::Duel(DuelNotice::Challenged("Friend".into()))),
        [Said::own("Friend challenges you to a duel.").typed(15)]
    );
    assert_eq!(
        said(Notice::Duel(DuelNotice::Begun("Friend".into()))),
        [Said::own("Your duel with Friend begins.").typed(15)]
    );
    assert_eq!(
        said(Notice::Duel(DuelNotice::Refused {
            from: "Friend".into(),
            reason: DuelRefusal::Dueling
        })),
        [Said::own("Friend is already dueling.")]
    );
    assert_eq!(
        said(Notice::YellForHelp {
            name: "Friend".into(),
            bearing: None
        }),
        [Said::own("Friend yells for help!")]
    );
    assert_eq!(
        said(Notice::OthersStatChanged { lowered: true }),
        [Said::own("A stat was lowered.").typed(15)]
    );
    assert_eq!(
        said(Notice::OthersStatChanged { lowered: false }),
        [Said::own("A stat was raised.").typed(15)]
    );
    let coins = |platinum, gold, silver, copper| Coins {
        platinum,
        gold,
        silver,
        copper,
    };
    assert_eq!(
        said(Notice::Reward(coins(0, 0, 0, 7))),
        [Said::own("You receive 7 copper.")]
    );
    assert_eq!(
        said(Notice::Reward(coins(2, 0, 4, 1))),
        [Said::own("You receive 2 platinum, 4 silver and 1 copper.")]
    );
}

#[test]
fn raid_news_reads_in_the_installed_strings() {
    let messages = Messages::parse(
        "EQST0002
0 3
5059 %1 in.
5065 From %1.
5067 Answer.
",
    );
    let said = |notice| wording(&Notice::Raid(notice), Some(&messages));
    assert_eq!(
        said(RaidNotice::Joined(Party::Named("Friend".into()))),
        [(Place::Chat, Said::official("Friend in."))]
    );
    assert_eq!(
        said(RaidNotice::Invited("Friend".into())),
        [
            (Place::Chat, Said::official("From Friend.")),
            (Place::Chat, Said::official("Answer.")),
        ]
    );
    // A string the installation lacks reads in this client's words.
    assert_eq!(
        said(RaidNotice::Disbanded),
        [(Place::Chat, Said::own("The raid has ended."))]
    );
}

#[test]
fn a_roll_reads_in_the_installed_strings() {
    let messages = Messages::parse(
        "EQST0002
0 2
1086 Die by %1.
1087 From %1 to %2: %3.
",
    );
    let roll = eq_client_core::socials::Roll {
        name: "Friend".into(),
        low: 1,
        high: 6,
        result: 4,
    };
    assert_eq!(
        wording(&Notice::Roll(roll.clone()), Some(&messages)),
        [
            (Place::Chat, Said::official("Die by Friend.")),
            (Place::Chat, Said::official("From 1 to 6: 4.")),
        ]
    );
    assert_eq!(
        wording(&Notice::Roll(roll), None),
        [
            (Place::Chat, Said::own("Friend rolls a die.")),
            (Place::Chat, Said::own("Rolling 1 to 6, it came up 4.")),
        ]
    );
}

#[test]
fn submitted_anonymity_is_silent_while_received_lines_and_away_feedback_remain() {
    use eq_client_core::listing::{Anonymity, ListingChange};
    let messages =
        Messages::parse("EQST0002\n0 2\n13236 Received anonymous.\n13233 Received roleplay.\n");
    for mode in [
        Anonymity::Anonymous,
        Anonymity::Open,
        Anonymity::Roleplaying,
        Anonymity::AnonymousRoleplaying,
    ] {
        let notice = Notice::ListingRequested(ListingChange::Anonymity(mode));
        assert!(
            wording(&notice, Some(&messages)).is_empty(),
            "A submitted anonymity choice must stay silent"
        );
        assert!(
            wording(&notice, None).is_empty(),
            "A submitted anonymity choice must stay silent"
        );
    }
    for (id, line) in [
        (13236, "Received anonymous."),
        (13233, "Received roleplay."),
    ] {
        let received = Notice::ServerString {
            id,
            arguments: Vec::new(),
            message_type: None,
        };
        assert_eq!(
            wording(&received, Some(&messages)),
            [(Place::Chat, Said::official(line))]
        );
    }
    assert_eq!(
        wording(&Notice::ListingRequested(ListingChange::Away(true)), None),
        [(Place::Chat, "AFK on requested.".into())]
    );
}

#[test]
fn the_players_listing_reads_in_the_installed_strings() {
    let messages = Messages::parse(
        "EQST0002
0 2
13199 Gone.
13234 In.
",
    );
    let said = |notice| wording(&Notice::Listing(notice), Some(&messages));
    assert_eq!(
        said(ListingNotice::Away(true)),
        [(Place::Chat, Said::official("Gone."))]
    );
    assert_eq!(
        said(ListingNotice::Roleplaying(false)),
        [(Place::Chat, Said::official("In.").typed(273))]
    );
    // A string the installation lacks reads in this client's words.
    assert_eq!(
        said(ListingNotice::Away(false)),
        [(Place::Chat, Said::own("You are back at the keyboard."))]
    );
    // Looking for a group is always in this client's words (6.515).
    assert_eq!(
        said(ListingNotice::Looking(true)),
        [(Place::Chat, Said::own("You are now looking for a group."))]
    );
    assert_eq!(
        said(ListingNotice::Looking(false)),
        [(
            Place::Chat,
            Said::own("You are no longer looking for a group.")
        )]
    );
}

#[test]
fn another_casters_interruption_names_them_in_the_servers_string() {
    let notice = |string_id| Notice::OtherCastInterrupted {
        string_id,
        caster: "Examplar".into(),
        print: eq_client_core::world::InterruptPrint::Unread,
    };
    let messages = Messages::parse(
        "EQST0002
0 1
74 %1 stopped short.
",
    );
    assert_eq!(
        wording(&notice(74), Some(&messages)),
        [(Place::Chat, Said::official("Examplar stopped short."))]
    );
    // Without the string, the client says it in its own words.
    for (id, messages) in [(75, Some(&messages)), (74, None)] {
        assert_eq!(
            wording(&notice(id), messages),
            [(
                Place::Chat,
                Said::own(format!(
                    "Examplar: casting interrupted (server reason {id})"
                ))
            )]
        );
    }
}

#[test]
fn hunger_says_what_was_missing_and_what_was_kept_back() {
    let messages = Messages::parse(
        "EQST0002
0 3
12488 Out of food.
12490 Out of drink.
12491 Out of both.
",
    );
    let lines = |food, water| -> Vec<String> {
        wording(&Notice::NothingToEat { food, water }, Some(&messages))
            .into_iter()
            .map(|(place, line)| {
                assert_eq!(place, Place::Chat);
                line.words.text
            })
            .collect()
    };
    assert_eq!(
        lines(Some(Shortage::Nothing), Some(Shortage::Nothing)),
        ["Out of both."]
    );
    assert_eq!(
        lines(Some(Shortage::OnlyModified), Some(Shortage::Nothing)),
        [
            "Out of drink.",
            concat!(
                "You need food, but yours has modifiers, so it is only eaten when ",
                "you right-click it."
            )
        ]
    );
    assert_eq!(
        lines(None, Some(Shortage::OnlyModified)),
        [concat!(
            "You need a drink, but yours has modifiers, so it is only drunk when ",
            "you right-click it."
        )]
    );
    // Without the installed strings, only what was kept back is said.
    assert_eq!(
        wording(
            &Notice::NothingToEat {
                food: Some(Shortage::Nothing),
                water: None
            },
            None
        ),
        []
    );
}

#[test]
fn consents_read_for_the_owner_and_the_one_consented() {
    let messages = Messages::parse(
        "EQST0002\n0 4\n\
             1427 %1 may now drag your corpse in %2.\n\
             1428 %1 may no longer drag your corpse in %2.\n\
             2080 You may now drag %1's corpse in %2.\n\
             2103 You may no longer drag %1's corpse in %2.\n",
    );
    let line = |given, own| {
        wording(
            &Notice::Consent {
                consent: eq_client_core::corpses::Consent {
                    granted: "Helper".into(),
                    owner: "Owner".into(),
                    given,
                    zone: "The Qeynos Hills".into(),
                },
                own,
            },
            Some(&messages),
        )
    };
    let chat = |text: &str| vec![(Place::Chat, Said::official(text))];
    assert_eq!(
        line(true, true),
        chat("Helper may now drag your corpse in The Qeynos Hills.")
    );
    assert_eq!(
        line(false, true),
        chat("Helper may no longer drag your corpse in The Qeynos Hills.")
    );
    assert_eq!(
        line(true, false),
        chat("You may now drag Owner's corpse in The Qeynos Hills.")
    );
    assert_eq!(
        line(false, false),
        chat("You may no longer drag Owner's corpse in The Qeynos Hills.")
    );
}

#[test]
fn refusals_are_said_in_the_chat() {
    assert_eq!(
        wording(&Notice::TargetRefused("Too far away".into()), None),
        [(Place::Chat, "Target rejected: Too far away".into())]
    );
    // A door click sent says nothing; a refused one says why.
    let door = |error: Option<&str>| {
        wording(
            &Notice::Door {
                door_id: 4,
                error: error.map(str::to_owned),
                string_id: None,
            },
            None,
        )
    };
    assert_eq!(door(None), []);
    assert_eq!(door(Some("Locked")), [(Place::Chat, "Locked".into())]);
    // Out of reach, the session names the program's string 1462.
    let messages = Messages::parse("EQST0002\n0 1\n1462 Too far.\n");
    let far = Notice::Door {
        door_id: 4,
        error: Some("Out of reach".into()),
        string_id: Some(1462),
    };
    assert_eq!(
        wording(&far, Some(&messages)),
        [(Place::Chat, Said::official("Too far."))]
    );
    assert_eq!(wording(&far, None), [(Place::Chat, "Out of reach".into())]);
    let transfer = wording(
        &Notice::TransferRefused(eq_client_core::ZoneRejection::Cancelled),
        None,
    );
    assert_eq!(
        transfer,
        [
            (Place::Status, "".into()),
            (
                Place::Chat,
                eq_client_core::ZoneRejection::Cancelled.to_string().into()
            )
        ]
    );
    // Without the installed strings, a server string still says which it was.
    assert_eq!(
        wording(
            &Notice::ServerString {
                id: 12293,
                arguments: Vec::new(),
                message_type: None,
            },
            None
        ),
        [(Place::Chat, "Server message 12293".into())]
    );
    assert_eq!(wording(&Notice::Camp(CampStatus::Camped), None), []);
    assert_eq!(
        wording(&Notice::Camp(CampStatus::ClosedWithoutReply), None),
        [(
            Place::Chat,
            "The zone connection closed after logout; no logout reply was received.".into()
        )]
    );
}

#[test]
fn a_camp_says_its_start_and_each_five_seconds_left() {
    use eq_client_core::CampEnd;
    let messages = Messages::parse(
        "EQST0002\n0 1\n12290 Abandoned.\n12293 Camping.\n12682 Hide ended.\n12683 Stood.\n12684 %1 left.\n",
    );
    let said = |camp| wording(&Notice::Camp(camp), Some(&messages));
    // The start says 12293 alone: 12682 is not a camp's line.
    assert_eq!(
        said(CampStatus::Preparing),
        [(Place::Chat, Said::official("Camping."))]
    );
    assert_eq!(
        said(CampStatus::Countdown { seconds_left: 25 }),
        [(Place::Chat, Said::official("25 left."))]
    );
    // Standing ends it in its own words; moving and the rest in 12290.
    assert_eq!(
        said(CampStatus::Abandoned {
            by: CampEnd::Standing
        }),
        [(Place::Chat, Said::official("Stood."))]
    );
    assert_eq!(
        said(CampStatus::Abandoned {
            by: CampEnd::Stunned
        }),
        [(Place::Chat, Said::official("Stood."))]
    );
    for by in [CampEnd::Moving, CampEnd::Other] {
        assert_eq!(
            said(CampStatus::Abandoned { by }),
            [(Place::Chat, Said::official("Abandoned."))]
        );
    }
}

#[test]
fn an_arrival_names_the_zone_in_the_installed_clients_words() {
    let arrived = Notice::Arrived("The Qeynos Hills".into());
    let messages = Messages::parse("EQST0002\n0 1\n12357 Test arrival: %1\n");
    assert_eq!(
        wording(&arrived, Some(&messages)),
        [(
            Place::Chat,
            Said::official("Test arrival: The Qeynos Hills")
        )]
    );
    // Without the installed strings, in this client's words.
    assert_eq!(
        wording(&arrived, None),
        [(Place::Chat, Said::own("Arrived in The Qeynos Hills."))]
    );
}

#[test]
fn apply_poison_says_the_programs_lines_in_its_colours() {
    let messages = Messages::parse(
        "EQST0002
0 6
12381 You must be sitting.
12382 You begin applying.
12383 You lack the skill.
12497 You stop applying.
12905 You applied it.
12906 You failed.
",
    );
    let said = |notice: Notice| wording(&notice, Some(&messages));
    for (notice, text) in [
        (
            Notice::PoisonStarted { string_id: 0x305e },
            "You begin applying.",
        ),
        (
            Notice::PoisonInterrupted { string_id: 0x30d1 },
            "You stop applying.",
        ),
        (
            Notice::ApplyPoisonRefused {
                reason: "no skill".into(),
                string_id: Some(0x305f),
            },
            "You lack the skill.",
        ),
        (
            Notice::ApplyPoisonRefused {
                reason: "not sitting".into(),
                string_id: Some(0x305d),
            },
            "You must be sitting.",
        ),
    ] {
        assert_eq!(
            said(notice),
            [(Place::Chat, Said::official(text).typed(0x111))]
        );
    }
    for (applied, text) in [(true, "You applied it."), (false, "You failed.")] {
        assert_eq!(
            said(Notice::PoisonAnswered { applied }),
            [(Place::Chat, Said::official(text).typed(0x10e))]
        );
    }
    // The session's own words keep the system line's colour.
    assert_eq!(
        said(Notice::ApplyPoisonRefused {
            reason: "Take the poison out of the bag to apply it".into(),
            string_id: None,
        }),
        [(
            Place::Chat,
            Said::own("Take the poison out of the bag to apply it")
        )]
    );
}
#[test]
fn native_spell_description_and_server_numeric_message_are_independent_rows() {
    use eq_client_core::{
        chat::{ChatHistory, ChatTab},
        world::{SpellImpactFilter, SpellImpactLine},
    };
    let messages = Messages::parse(
        "EQST0002\n0 0\n9073 server=%1 target=%2 amount=%3\n434 MUST-NOT-BE-USED %1 %2\n",
    );
    let server = Notice::ServerString {
        id: 9073,
        arguments: vec!["Caster".into(), "Rat".into(), "10".into()],
        message_type: Some(283),
    };
    let native = Notice::SpellImpact {
        line: SpellImpactLine::Other {
            target: "a_rat".into(),
            text: " is synthetically struck.".into(),
        },
        filter: SpellImpactFilter::Own,
        message_type: Some(0x108),
    };
    let mut history = ChatHistory::default();
    for notice in [server, native] {
        for (place, said) in wording(&notice, Some(&messages)) {
            assert_eq!(place, Place::Chat);
            let mut row = crate::chat::system_line(said);
            row.message_type = notice.message_type();
            history.push(row);
        }
    }
    let rows = history.lines(ChatTab::All);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].1.message.text, "server=Caster target=Rat amount=10");
    assert_eq!(rows[0].1.message_type, Some(283));
    assert_eq!(rows[1].1.message.text, "A rat is synthetically struck.");
    assert_eq!(rows[1].1.message_type, Some(0x108));
    assert!(
        !rows
            .iter()
            .any(|(_, row)| row.message.text.contains("MUST-NOT-BE-USED"))
    );
}

#[test]
fn bystander_reflexive_hazard_and_stun_use_the_installed_strings() {
    use eq_client_core::{GameDialect, control::StunState};
    let messages = Messages::parse(
        "EQST0002\n0 0\n12184 strikes\n12160 for %1\n12162 %1 %2 %3 %4\n12189 herself-local\n12119 %1 fell-local\n12479 stun-local\n12498 clear-local\n",
    );
    let mut notice = melee_notice(GameDialect::Titanium, 8, 8);
    if let Notice::Damage { reflexive, .. } = &mut notice {
        *reflexive = Some(12189);
    }
    for (notice, expected) in [
        (notice, "A rat strikes herself-local for 33"),
        (
            Notice::OtherHazard {
                kind: 252,
                line: 12119,
                color: 279,
                target: "a_rat".into(),
            },
            "A rat fell-local",
        ),
        (Notice::Stun(StunState::Stunned), "stun-local"),
        (Notice::Stun(StunState::Clear), "clear-local"),
    ] {
        assert_eq!(
            wording(&notice, Some(&messages)),
            [(Place::Chat, Said::official(expected))]
        );
    }
}

#[test]
fn pending_asks_worker_feedback_suppresses_only_the_skill_hold_and_names_a_sale() {
    let msg = Messages::parse("EQST0002\n0 0\n12063 Wait for %1\n");
    let held = eq_client_core::abilities::PENDING_ASK_REASON;
    let settle = |reason: &str| Notice::CastRefused {
        spell_id: 31,
        reason: reason.into(),
        string_id: None,
    };
    assert_eq!(wording(&settle(held), Some(&msg)), [] as [(Place, Said); 0]);
    assert_eq!(wording(&settle("out of range"), Some(&msg)).len(), 1);
    let sale = wording(&Notice::MerchantSaleHeld("Lysa".into()), Some(&msg));
    assert_eq!(sale.len(), 1);
    assert_eq!(sale[0].1.words.text, "Wait for Lysa");
    assert_eq!(sale[0].1.message_type, Some(273));
}

#[test]
fn a_knights_refusal_during_a_cast_shows_the_programs_line_in_its_colour() {
    let messages = Messages::parse("EQST0002\n0 0\n12029 timer\n12442 casting\n12441 lying\n");
    for (string_id, words, colour) in [
        (12029, "timer", Some(270)),
        (12442, "casting", Some(289)),
        (12441, "lying", None),
    ] {
        let said = wording(
            &Notice::CastRefused {
                spell_id: 87,
                reason: "ours".into(),
                string_id: Some(string_id),
            },
            Some(&messages),
        );
        assert_eq!(said.len(), 1);
        assert_eq!(said[0].1.words.text, words);
        assert_eq!(said[0].1.message_type, colour);
    }
}

#[test]
fn other_cast_begin_formats_installed_ordinary_and_bard_text_and_gm_suffix() {
    use eq_client_core::filters::FilterCategory;
    use eq_client_core::world::OtherCastBegin;
    let messages = Messages::parse("EQST0002\n0 0\n12206 normal [%1]\n12207 [%1]%2\n");
    for (bard_text, gm_spell, expected) in [
        (None, None, "normal [a rat]"),
        (None, Some("Test"), "normal [a rat] (Test)"),
        (Some(" hums."), None, "[a rat] hums."),
    ] {
        let notice = Notice::OtherCastBegan(OtherCastBegin {
            caster: "a_rat01".into(),
            bard_text: bard_text.map(str::to_owned),
            gm_spell: gm_spell.map(str::to_owned),
            filter: FilterCategory::NpcSpells,
            grouped: false,
            color: 288,
        });
        assert_eq!(
            wording(&notice, Some(&messages)),
            [(Place::Chat, Said::official(expected).typed(288))]
        );
        assert_eq!(wording(&notice, None), Vec::<(Place, Said)>::new());
    }
}

#[test]
fn manual_meals_use_both_installed_lines_and_the_original_ascii_article() {
    use eq_client_core::food::Meal;
    let messages = Messages::parse(
        "EQST0002\n0 0\n8501 vowel food %1\n12075 other food %1\n8502 vowel drink %1\n12078 other drink %1\n12076 food done\n12079 drink done\n",
    );
    for name in [
        "Apple",
        "apple",
        "Egg",
        "egg",
        "Ice",
        "ice",
        "Orange",
        "orange",
        "Ume",
        "ume",
        "Bread",
        "Water",
        "",
        "\u{c9}clair",
    ] {
        let vowel = name
            .as_bytes()
            .first()
            .is_some_and(|byte| b"AEIOUaeiou".contains(byte));
        for meal in [Meal::Food, Meal::Drink] {
            let notice = Notice::ManualMealSubmitted {
                meal,
                name: name.into(),
            };
            let (first, last) = match meal {
                Meal::Food => (if vowel { "vowel food" } else { "other food" }, "food done"),
                Meal::Drink => (
                    if vowel { "vowel drink" } else { "other drink" },
                    "drink done",
                ),
            };
            assert_eq!(
                wording(&notice, Some(&messages)),
                [
                    (
                        Place::Chat,
                        Said::official(format!("{first} {name}")).typed(273)
                    ),
                    (Place::Chat, Said::official(last).typed(273)),
                ]
            );
            let (first, last) = match meal {
                Meal::Food => (
                    if vowel {
                        format!("You take a bite of {name}.")
                    } else {
                        format!("You take a bite out of a {name}.")
                    },
                    "Ahhh. That was tasty.",
                ),
                Meal::Drink => (
                    format!("You take a drink from an {name}."),
                    "Ahhh. That was refreshing.",
                ),
            };
            let fallback = vec![
                (Place::Chat, Said::own(first).typed(273)),
                (Place::Chat, Said::own(last).typed(273)),
            ];
            assert_eq!(wording(&notice, None), fallback);
            assert_eq!(wording(&notice, Some(&Messages::default())), fallback);
        }
    }
}

#[test]
fn manual_meal_lines_do_not_replace_independent_chat_or_refusals() {
    use eq_client_core::{
        chat::{ChatHistory, ChatTab},
        food::Meal,
    };
    let mut history = ChatHistory::default();
    history.push(crate::chat::system_line(Said::official(
        "Independent received line",
    )));
    for (_, said) in wording(
        &Notice::ManualMealSubmitted {
            meal: Meal::Food,
            name: "Bread".into(),
        },
        None,
    ) {
        history.push(crate::chat::system_line(said));
    }
    let rows = history.lines(ChatTab::All);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].1.message.text, "Independent received line");
    assert_eq!(
        wording(
            &Notice::ConsumeRefused {
                reason: "Original refusal".into(),
                string_id: None
            },
            None
        ),
        [(Place::Chat, Said::own("Original refusal"))]
    );
}

fn linked_argument(label: &str, id: u32) -> eq_client_core::chat::RichText {
    eq_client_core::chat::Message {
        message: None,
        message_hex: None,
        text: format!("a {label}"),
        item_links: vec![eq_client_core::chat::ItemLink {
            body: format!("{id:040X}"),
            text: label.into(),
            start: 2,
            end: 44 + label.len(),
            text_start: 2,
            text_end: 2 + label.len(),
            item_id: id,
        }],
    }
    .into()
}

#[test]
fn formatted_notices_retain_clickable_links_through_the_final_chat_line() {
    use eq_client_core::chat::Source;
    let table = Messages::parse("EQST0002\n0 2\n1 %2 / %1 / %2 / %T3\n2 %1\n");
    let arguments = vec![
        linked_argument("Épée", 7),
        linked_argument("盾", 9),
        "2".into(),
    ];
    let notice = eq_client_core::world::Notice::ServerString {
        id: 1,
        arguments,
        message_type: Some(10),
    };
    let mut lines = wording(&notice, Some(&table));
    assert_eq!(lines.len(), 1);
    let line = crate::chat::system_line(lines.remove(0).1);
    assert_eq!(line.source, Source::Official);
    assert_eq!(line.message.text, "a 盾 / a Épée / a 盾 / a Épée");
    assert_eq!(
        line.message
            .item_links
            .iter()
            .map(|link| link.item_id)
            .collect::<Vec<_>>(),
        [9, 7, 9, 7]
    );
    for link in &line.message.item_links {
        assert_eq!(
            &line.message.text[link.text_start..link.text_end],
            link.text
        );
        assert_eq!(link.body, format!("{:040X}", link.item_id));
    }
}

#[test]
fn missing_table_and_invalid_spans_keep_readable_text_without_bad_clicks() {
    let valid = linked_argument("Épée", 7);
    let mut invalid = linked_argument("盾", 9);
    invalid.item_links[0].text_start = 3; // Inside a multibyte label.
    let notice = eq_client_core::world::Notice::ServerString {
        id: 99,
        arguments: vec![valid, invalid],
        message_type: None,
    };
    let mut lines = wording(&notice, None);
    let line = crate::chat::system_line(lines.remove(0).1);
    assert_eq!(line.message.text, "Server message 99: a Épée, a 盾");
    assert_eq!(line.message.item_links.len(), 1);
    let annotation = &line.message.item_links[0];
    assert_eq!(
        &line.message.text[annotation.text_start..annotation.text_end],
        "Épée"
    );
}
