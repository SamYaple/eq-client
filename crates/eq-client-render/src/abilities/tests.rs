use super::*;
use crate::controls_base::{Button, Interaction};
use crate::online::testing;
use eq_client_core::{stamp::Admitted, targets::TargetAnswer};
use eq_client_core::{stamp::Stamped, targets::TargetCommand};

fn bandage_app(class: u32) -> (App, Entity, std::sync::mpsc::Receiver<ClientCommand>) {
    let mut online = OnlineState::new(true);
    testing::generation(&mut online, eq_client_core::GameDialect::Titanium);
    let mut player = testing::player(7);
    player.class = Some(class);
    testing::admit(&mut online, 1, player);
    let button = AbilityButton {
        page: Page::Abilities,
        index: 0,
    };
    let mut choices = Choices::default();
    choices.choose(online.world(), button, choices::Slot::Skill(9));
    let (sender, receiver) = std::sync::mpsc::sync_channel(4);
    let mut app = crate::testing::app();
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(sender)))
        .insert_resource(choices)
        .init_resource::<picker::Picker>()
        .init_resource::<crate::chat::ChatState>()
        .insert_resource(crate::hud::messages::Messages::parse(
            "EQST0002\n0 0\n12938 Cast active\n",
        ))
        .add_systems(Update, input);
    let row = app
        .world_mut()
        .spawn((Button, button, Interaction::None))
        .id();
    (app, row, receiver)
}

fn bandage_line(app: &mut App, line: &str) {
    let world = app.world_mut();
    let mut online = world.remove_resource::<OnlineState>().unwrap();
    let mut chat = world.remove_resource::<crate::chat::ChatState>().unwrap();
    let outbox = world.remove_resource::<Outbox>().unwrap();
    crate::chat::submit_typed_line(
        line,
        &mut chat,
        &mut online,
        &outbox,
        &eq_client_core::qol::Settings::default(),
    )
    .unwrap();
    world.insert_resource(online);
    world.insert_resource(chat);
    world.insert_resource(outbox);
    app.update();
}

fn a_bandage_command(receiver: &std::sync::mpsc::Receiver<ClientCommand>) -> bool {
    matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Skill(Stamped {
            command: SkillCommand::Use {
                ability: Ability::BindWound,
                ..
            },
            ..
        }))
    )
}

#[test]
fn direct_bandage_and_doability_preserve_the_selected_player_and_admission() {
    use eq_client_core::{SpawnKind, WorldEvent, targets::TargetState};

    for direct in [false, true] {
        for selected in [7, 9] {
            let (mut app, row, receiver) = bandage_app(2);
            let target = TargetState {
                revision: 17,
                spawn_id: Some(selected),
                available: true,
            };
            {
                let world = app.world_mut();
                let mut online = world.remove_resource::<OnlineState>().unwrap();
                let outbox = world.resource::<Outbox>();
                let mut other = testing::pet(9, 0);
                other.kind = SpawnKind::Player;
                other.name = "Other".into();
                testing::spawn_entry(&mut online, 9, other);
                crate::target::select(&mut online, outbox, Some(selected));
                let ClientCommand::Target(Stamped {
                    stamp,
                    command:
                        TargetCommand::Select {
                            request_id,
                            spawn_id,
                            ..
                        },
                }) = receiver.try_recv().unwrap()
                else {
                    panic!("the normal target selection must leave first");
                };
                assert_eq!(stamp.session_id, 1);
                assert_eq!(spawn_id, Some(selected));
                // Controlled received acknowledgement, through the normal projection owner.
                testing::news(
                    &mut online,
                    [WorldEvent::TargetAnswer(Admitted {
                        session_id: stamp.session_id,
                        event: TargetAnswer::Sent {
                            request_id,
                            state: target,
                        },
                    })],
                );
                assert_eq!(online.world().target_intent(), Some(target));
                world.insert_resource(online);
            }
            if direct {
                crate::clicks::testing::click(&mut app, row);
            } else {
                bandage_line(&mut app, "/doability 1");
            }
            let ClientCommand::Skill(Stamped {
                stamp,
                command:
                    SkillCommand::Use {
                        ability,
                        target: actual,
                        ..
                    },
            }) = receiver.try_recv().unwrap()
            else {
                panic!("direct={direct}, selected={selected}: Bind Wound must leave");
            };
            assert_eq!(stamp.session_id, 1);
            assert_eq!(ability, Ability::BindWound);
            assert_eq!(actual, Some(target));
            assert_eq!(
                app.world()
                    .resource::<OnlineState>()
                    .world()
                    .target()
                    .selected,
                Some(selected)
            );
            assert!(
                receiver.try_recv().is_err(),
                "no retargeting or duplicate action"
            );
        }
    }
}

#[test]
fn direct_bandage_and_typed_doability_keep_distinct_cast_inputs() {
    for (active, pending) in [(false, false), (false, true), (true, false), (true, true)] {
        for enabled in [false, true] {
            for direct in [false, true] {
                let (mut app, row, receiver) = bandage_app(2);
                {
                    let mut online = app.world_mut().resource_mut::<OnlineState>();
                    testing::casting_options(&mut online, enabled);
                    if active {
                        testing::spell(
                            &mut online,
                            eq_client_core::SpellUpdate::Began {
                                caster_id: 7,
                                spell_id: 42,
                                duration_ms: 1000,
                            },
                        );
                    }
                    testing::pending_cast(&mut online, pending.then_some(43));
                }
                if direct {
                    crate::clicks::testing::click(&mut app, row);
                } else {
                    bandage_line(&mut app, "/doability 1");
                }
                let refused = !direct && active && !enabled;
                assert_eq!(
                    a_bandage_command(&receiver),
                    !refused,
                    "{direct}/{active}/{pending}/{enabled}"
                );
                assert!(receiver.try_recv().is_err());
                if refused {
                    assert_eq!(
                        app.world().resource::<crate::chat::ChatState>().newest(),
                        "Cast active"
                    );
                }
            }
        }
    }
}

#[test]
fn doability_exempts_only_a_verified_installed_class_eight_spell() {
    for (class, flag, exempt) in [
        (8, "0", true),
        (8, "1", false),
        (8, "", false),
        (2, "0", false),
    ] {
        let (mut app, _, receiver) = bandage_app(class);
        let mut fields = vec!["0"; 169];
        fields[0] = "42";
        fields[111] = "1";
        fields[168] = flag;
        app.insert_resource(crate::spellbook::SpellNames::parse(&fields.join("^")));
        testing::spell(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            eq_client_core::SpellUpdate::Began {
                caster_id: 7,
                spell_id: 42,
                duration_ms: 1000,
            },
        );
        bandage_line(&mut app, "/doability 1");
        assert_eq!(a_bandage_command(&receiver), exempt);
        assert!(receiver.try_recv().is_err());
    }
}

#[test]
fn non_titanium_and_unrelated_skill_producers_do_not_acquire_a_bandage_cast_rule() {
    let (mut app, _, receiver) = bandage_app(2);
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        testing::generation(&mut online, eq_client_core::GameDialect::EqMac);
        testing::spell(
            &mut online,
            eq_client_core::SpellUpdate::Began {
                caster_id: 7,
                spell_id: 42,
                duration_ms: 1000,
            },
        );
    }
    bandage_line(&mut app, "/doability 1");
    assert!(
        a_bandage_command(&receiver),
        "unchanged producer, not proof of Mac encoding"
    );
    testing::generation(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        eq_client_core::GameDialect::Titanium,
    );
    let state = app.world().resource::<OnlineState>().world();
    let mut choices = Choices::default();
    choices.choose(
        state,
        AbilityButton {
            page: Page::Abilities,
            index: 0,
        },
        choices::Slot::Skill(29),
    );
    app.insert_resource(choices);
    bandage_line(&mut app, "/doability 1");
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Skill(Stamped {
            command: SkillCommand::Use {
                ability: Ability::Hide,
                ..
            },
            ..
        }))
    ));
}

/// An admitted monk with every strike, taunt, feign death and mend.
fn monk() -> OnlineState {
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    let mut skills = vec![0; 100];
    for ability in [
        Ability::Kick,
        Ability::FlyingKick,
        Ability::RoundKick,
        Ability::TigerClaw,
        Ability::EagleStrike,
        Ability::Taunt,
        Ability::FeignDeath,
        Ability::Mend,
    ] {
        skills[usize::try_from(ability.skill()).unwrap()] = 1;
    }
    player.skills = Some(skills);
    testing::admit(&mut online, 1, player);
    online
}

#[test]
fn doability_numbers_one_to_six_the_abilities_page_and_seven_to_ten_combat() {
    let button = |page, index| Some(AbilityButton { page, index });
    assert_eq!(numbered("1"), button(Page::Abilities, 0));
    assert_eq!(numbered(" 6"), button(Page::Abilities, 5));
    assert_eq!(numbered("7"), button(Page::Combat, 0));
    assert_eq!(numbered("10"), button(Page::Combat, 3));
    // Read as atoi reads it.
    assert_eq!(numbered("3 then more"), button(Page::Abilities, 2));
    assert_eq!(numbered("+8"), button(Page::Combat, 1));
    for words in ["", "0", "11", "-1", "kick", "99999999999999999999"] {
        assert_eq!(numbered(words), None, "{words}");
    }
}

/// `/doability` runs what a click on the button runs, is silent on an
/// empty button, and says the program's line for a number outside 1-10.
#[test]
fn doability_presses_the_button_and_is_silent_on_an_empty_one() {
    let mut app = crate::testing::app();
    let (queue, received) = std::sync::mpsc::sync_channel(4);
    app.insert_resource(monk())
        .insert_resource(Outbox::new(Some(queue)))
        .init_resource::<Choices>()
        .init_resource::<picker::Picker>()
        .init_resource::<crate::chat::ChatState>()
        .add_systems(Update, input);
    let run = |app: &mut App, words: &str| {
        app.world_mut()
            .resource_mut::<crate::chat::ChatState>()
            .doability = Some(words.into());
        app.update();
    };
    // 7: the Combat page's first button, Kick for a monk.
    run(&mut app, "7");
    assert!(matches!(
        received.try_recv(),
        Ok(ClientCommand::Skill(Stamped {
            command: SkillCommand::Use {
                ability: Ability::Kick,
                ..
            },
            ..
        }))
    ));
    assert!(received.try_recv().is_err());
    // A button chosen empty (the program's -1): no line, no send, no
    // picker.
    let empty = AbilityButton {
        page: Page::Abilities,
        index: 5,
    };
    let mut chosen = Choices::default();
    chosen.choose(monk().world(), empty, choices::Slot::Empty);
    app.insert_resource(chosen);
    let before = app
        .world()
        .resource::<crate::chat::ChatState>()
        .history
        .lines(eq_client_core::chat::ChatTab::All)
        .len();
    run(&mut app, "6");
    assert!(received.try_recv().is_err());
    assert_eq!(
        format!("{:?}", app.world().resource::<picker::Picker>()),
        format!("{:?}", picker::Picker::default())
    );
    let chat = app.world().resource::<crate::chat::ChatState>();
    assert_eq!(
        chat.history.lines(eq_client_core::chat::ChatTab::All).len(),
        before
    );
    for words in ["11", ""] {
        run(&mut app, words);
        assert!(received.try_recv().is_err());
        assert_eq!(
            app.world().resource::<crate::chat::ChatState>().newest(),
            "Use /doability 1 through 10."
        );
    }
}

#[test]
fn a_knight_action_can_be_bound_from_the_combat_page() {
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.class = Some(3);
    player.level = 1;
    testing::admit(&mut online, 1, player);
    let button = AbilityButton {
        page: Page::Combat,
        index: 0,
    };
    assert_eq!(
        assigned(online.world(), &Choices::default(), button),
        Some(Binding::KnightAbility(KnightAbility::LayOnHands))
    );
}

#[test]
fn a_session_without_knight_abilities_keeps_the_combat_page_unchanged() {
    use eq_client_core::{Capability, WorldEvent};
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.class = Some(3);
    player.level = 1;
    testing::news(
        &mut online,
        [WorldEvent::Entered {
            capabilities: Capability::ALL
                .into_iter()
                .filter(|capability| {
                    !matches!(
                        capability,
                        Capability::KnightAbilities | Capability::UsingDisciplines
                    )
                })
                .collect(),
            choices: Vec::new(),
            session_id: 1,
            zone: "qeytoqrg".into(),
            player: Box::new(player),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    let button = AbilityButton {
        page: Page::Combat,
        index: 0,
    };
    assert_ne!(
        assigned(online.world(), &Choices::default(), button),
        Some(Binding::KnightAbility(KnightAbility::LayOnHands))
    );
}

#[test]
fn a_button_needs_the_ability_it_holds() {
    use crate::outbox::Needs;
    use eq_client_core::{Capability, WorldEvent};
    let mut online = monk();
    // The server offers everything but feign death.
    testing::news(
        &mut online,
        [WorldEvent::AbilitiesOffered(
            Ability::ALL
                .into_iter()
                .filter(|ability| *ability != Ability::FeignDeath)
                .collect(),
        )],
    );
    let mut choices = Choices::default();
    choices.choose(
        online.world(),
        AbilityButton {
            page: Page::Abilities,
            index: 3,
        },
        choices::Slot::Skill(Ability::FeignDeath.skill()),
    );
    let mut app = crate::testing::app();
    app.insert_resource(choices).add_systems(Update, needs);
    app.insert_resource(online);
    let button = |page, index| {
        (
            AbilityButton { page, index },
            Needs::Capability(Capability::Abilities),
        )
    };
    let kick = app.world_mut().spawn(button(Page::Combat, 0)).id();
    let feign = app.world_mut().spawn(button(Page::Abilities, 3)).id();
    let empty = app.world_mut().spawn(button(Page::Abilities, 6)).id();
    app.update();
    let needs = |entity| *app.world().get::<Needs>(entity).unwrap();
    assert_eq!(needs(kick), Needs::Ability(Ability::Kick));
    assert_eq!(needs(feign), Needs::Ability(Ability::FeignDeath));
    assert_eq!(needs(empty), Needs::Capability(Capability::Abilities));
    let world = app.world().resource::<OnlineState>().world();
    assert!(needs(kick).offered(world));
    assert!(!needs(feign).offered(world));
}

#[test]
fn combat_keeps_four_default_strikes_and_abilities_waits_for_manual_assignment() {
    let online = monk();
    let on = |page, index| match assigned(
        online.world(),
        &Choices::default(),
        AbilityButton { page, index },
    ) {
        Some(Binding::Ability(ability)) => Some(ability),
        _ => None,
    };
    assert_eq!(
        (0..4)
            .map(|index| on(Page::Combat, index))
            .collect::<Vec<_>>(),
        [
            Some(Ability::Kick),
            Some(Ability::FlyingKick),
            Some(Ability::RoundKick),
            Some(Ability::TigerClaw)
        ]
    );
    assert_eq!(
        (0..7)
            .map(|index| on(Page::Abilities, index))
            .collect::<Vec<_>>(),
        [None; 7]
    );
}

#[test]
fn queued_abilities_name_the_displayed_authority_and_pending_choices_have_no_token() {
    use eq_client_core::{WorldEvent, targets::TargetState};
    let mut online = monk();
    testing::spawns(&mut online, vec![testing::pet(42, 7), testing::pet(43, 7)]);
    let (sender, receive) = std::sync::mpsc::sync_channel(8);
    let outbox = Outbox::new(Some(sender));
    let state = |revision, spawn_id| TargetState {
        revision,
        spawn_id,
        available: true,
    };
    for (revision, spawn_id) in [(1, Some(42)), (2, Some(43)), (3, None)] {
        let target = state(revision, spawn_id);
        testing::news(
            &mut online,
            [WorldEvent::TargetAnswer(Admitted {
                session_id: 1,
                event: TargetAnswer::Changed {
                    request_id: 0,
                    state: target,
                },
            })],
        );
        assert_eq!(online.world().target().selected, spawn_id);
        use_ability(Ability::Taunt, &online, &outbox, false);
        assert!(matches!(receive.try_recv().unwrap(),
            ClientCommand::Skill(Stamped { command: SkillCommand::Use { target: Some(actual), .. }, .. }) if actual == target));
        assert!(
            receive.try_recv().is_err(),
            "incoming projection never sends a target request"
        );
    }
    crate::target::select(&mut online, &outbox, Some(42));
    assert!(matches!(
        receive.try_recv().unwrap(),
        ClientCommand::Target(Stamped {
            command: TargetCommand::Select {
                request_id: 1,
                spawn_id: Some(42),
                ..
            },
            ..
        })
    ));
    use_ability(Ability::Taunt, &online, &outbox, false);
    assert!(matches!(
        receive.try_recv().unwrap(),
        ClientCommand::Skill(Stamped {
            command: SkillCommand::Use { target: None, .. },
            ..
        })
    ));
    assert_eq!(online.world().target().selected, Some(42));
    assert!(!online.world().target().sent);
    let target = state(4, Some(42));
    testing::news(
        &mut online,
        [WorldEvent::TargetAnswer(Admitted {
            session_id: 1,
            event: TargetAnswer::Sent {
                request_id: 1,
                state: target,
            },
        })],
    );
    use_ability(Ability::Taunt, &online, &outbox, false);
    assert!(matches!(receive.try_recv().unwrap(),
        ClientCommand::Skill(Stamped { command: SkillCommand::Use { target: Some(actual), .. }, .. }) if actual == target));
}

#[test]
fn a_received_stealth_cancel_releases_the_assigned_actions_button() {
    use crate::outbox::Needs;
    use eq_client_core::abilities::AbilityAnswer;
    use eq_client_core::{Capability, WorldEvent};
    let mut online = OnlineState::new(true);
    let mut player = testing::player(9);
    let mut skills = vec![0; 100];
    skills[29] = 100;
    skills[42] = 100;
    player.skills = Some(skills);
    testing::admit(&mut online, 1, player);
    testing::generation(&mut online, eq_client_core::GameDialect::Titanium);
    let mut choices = Choices::default();
    let hide = AbilityButton {
        page: Page::Abilities,
        index: 0,
    };
    let sneak = AbilityButton {
        page: Page::Abilities,
        index: 1,
    };
    for (button, skill) in [(hide, 29), (sneak, 42)] {
        choices.choose(online.world(), button, choices::Slot::Skill(skill));
    }
    testing::news(
        &mut online,
        [
            WorldEvent::AbilityAnswer(Admitted {
                session_id: 1,
                event: AbilityAnswer::Used {
                    ability: Ability::Hide,
                    ready_in: std::time::Duration::from_secs(30),
                    string_id: None,
                },
            }),
            WorldEvent::Appearance {
                spawn_id: 9,
                change: eq_network_game::appearance::AppearanceChange::Sneaking(true),
            },
        ],
    );
    let mut app = crate::testing::app();
    app.insert_resource(online)
        .insert_resource(choices)
        .add_systems(Update, needs);
    let ids = [hide, sneak].map(|button| {
        app.world_mut()
            .spawn((button, Needs::Capability(Capability::Abilities)))
            .id()
    });
    app.update();
    for id in ids {
        assert!(app.world().get::<StealthSelected>(id).is_some());
    }
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::HideAndSneakEnded],
    );
    app.update();
    for id in ids {
        assert!(app.world().get::<StealthSelected>(id).is_none());
    }
}

#[test]
fn pending_asks_silently_hold_both_knight_specials() {
    use eq_client_core::{knights::KnightAbility, stamp::Stamp};
    for (class, ability) in [
        (3, KnightAbility::LayOnHands),
        (5, KnightAbility::HarmTouch),
    ] {
        let mut online = OnlineState::new(true);
        testing::generation(&mut online, eq_client_core::GameDialect::Titanium);
        let mut player = testing::player(7);
        player.class = Some(class);
        player.level = 20;
        testing::admit(&mut online, 1, player);
        testing::spawns(&mut online, vec![testing::pet(9, 7)]);
        testing::news(
            &mut online,
            [eq_client_core::WorldEvent::TargetAnswer(Admitted {
                session_id: 1,
                event: TargetAnswer::Changed {
                    request_id: 0,
                    state: eq_client_core::targets::TargetState {
                        revision: 1,
                        spawn_id: Some(9),
                        available: true,
                    },
                },
            })],
        );
        let stamp = Stamp {
            session_id: 1,
            created: std::time::Instant::now(),
        };
        testing::pending_asks(&mut online, 1, 1);
        assert!(
            knight_command(ability, online.world(), stamp)
                .unwrap()
                .is_none()
        );
        testing::pending_asks(&mut online, 1, 0);
        assert!(
            matches!(knight_command(ability, online.world(), stamp), Ok(Some(ClientCommand::Casting(Stamped { command: CastCommand::KnightAbility { ability: sent, .. }, .. }))) if sent == ability)
        );
    }
}

#[test]
fn ability_labels_present_numbers_until_an_explicit_choice_and_after_clearing_it() {
    let mut app = crate::testing::app();
    app.insert_resource(monk())
        .init_resource::<Choices>()
        .init_resource::<crate::spellbook::SpellNames>()
        .add_systems(Update, present);
    let labels: Vec<_> = (0..choices::ABILITY_BUTTONS)
        .map(|index| {
            let button = AbilityButton {
                page: Page::Abilities,
                index,
            };
            app.world_mut()
                .spawn((
                    AbilityLabel(button),
                    Text::new(""),
                    TextColor(theme::INK_BRIGHT),
                ))
                .id()
        })
        .collect();
    app.update();
    for (index, entity) in labels.iter().enumerate() {
        assert_eq!(
            app.world().get::<Text>(*entity).unwrap().0,
            (index + 1).to_string()
        );
    }
    let place = AbilityButton {
        page: Page::Abilities,
        index: 0,
    };
    for (slot, caption) in [
        (choices::Slot::Skill(9), "Bind Wound"),
        (choices::Slot::Empty, "1"),
    ] {
        app.world_mut()
            .resource_scope(|world, mut chosen: Mut<Choices>| {
                chosen.choose(world.resource::<OnlineState>().world(), place, slot);
            });
        app.update();
        assert_eq!(app.world().get::<Text>(labels[0]).unwrap().0, caption);
        for (index, entity) in labels.iter().enumerate().skip(1) {
            assert_eq!(
                app.world().get::<Text>(*entity).unwrap().0,
                (index + 1).to_string()
            );
        }
    }
}
