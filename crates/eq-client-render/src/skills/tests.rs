use super::*;
use crate::online::testing;

fn messages(client: InstalledClient) -> crate::hud::messages::Messages {
    let rules = client.skill_rules();
    crate::hud::messages::Messages::parse(&format!(
        "EQST0002\n12\n{} Alpha\n{} Beta\n3224 Low\n3225 Next\n3228 Middle\n3234 Last\n2161 Later %1\n3200 Test Language\n3114 Default speech\n3113 Alternate speech\n",
        rules.name_string(10).unwrap(),
        rules.name_string(30).unwrap()
    ))
}

#[test]
fn names_and_rank_words_come_from_strings_and_values_keep_their_column() {
    for client in [InstalledClient::Titanium, InstalledClient::EqMac] {
        let mut online = OnlineState::new(true);
        let mut player = testing::player(7);
        player.level = 65;
        player.class = Some(1);
        player.race = 1;
        let mut skills = vec![0; 100];
        skills[30] = 20;
        skills[10] = 5;
        skills[29] = RESET;
        player.skills = Some(skills);
        testing::admit(&mut online, 1, player);
        let rows = rows(
            online.world(),
            client,
            SkillWindowInputs::default(),
            &messages(client),
        );
        let alpha = rows.iter().find(|row| row.id == 10).unwrap();
        let beta = rows.iter().find(|row| row.id == 30).unwrap();
        assert_eq!(
            (&*alpha.name, &*alpha.rank, alpha.value),
            ("Alpha", "Low", Some(5))
        );
        assert_eq!(
            (&*beta.name, &*beta.rank, beta.value),
            ("Beta", "Next", Some(20))
        );
        assert!(!rows.iter().any(|row| row.id == 29));
    }
}

#[test]
fn skill_lists_refresh_on_changes_and_recreation_but_not_unrelated_news() {
    use eq_client_core::WorldEvent;
    let mut app = crate::testing::app();
    app.add_systems(Update, fill);
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.level = 65;
    player.class = Some(1);
    player.race = 1;
    player.skills = Some(vec![1; 100]);
    testing::admit(&mut online, 1, player);
    app.insert_resource(online);
    let list = app.world_mut().spawn(SkillsList::new(vec![100.0; 3])).id();
    app.update();
    let children = app.world().get::<Children>(list).unwrap().to_vec();
    let revision = app.world().get::<SkillsList>(list).unwrap().checked;
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Coins(eq_client_core::Coins::default())],
    );
    app.update();
    assert_eq!(
        app.world().get::<Children>(list).unwrap().to_vec(),
        children
    );
    assert_eq!(
        app.world().get::<SkillsList>(list).unwrap().checked,
        revision
    );

    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Skill {
            skill_id: 30,
            value: 7,
        }],
    );
    app.update();
    assert!(
        app.world()
            .get::<SkillsList>(list)
            .unwrap()
            .drawn
            .as_ref()
            .unwrap()
            .iter()
            .any(|row| row.id == 30 && row.value == Some(7))
    );
    assert_ne!(
        app.world().get::<Children>(list).unwrap().to_vec(),
        children
    );

    let new_list = app.world_mut().spawn(SkillsList::new(vec![100.0; 3])).id();
    app.update();
    assert_eq!(
        app.world().get::<SkillsList>(new_list).unwrap().drawn,
        app.world().get::<SkillsList>(list).unwrap().drawn
    );
    assert!(app.world().get::<Children>(new_list).is_some());
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Skill {
            skill_id: 10,
            value: 254,
        }],
    );
    app.update();
    assert!(
        app.world()
            .get::<SkillsList>(list)
            .unwrap()
            .drawn
            .as_ref()
            .unwrap()
            .iter()
            .any(|row| row.id == 10 && row.value == Some(254))
    );
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = InstalledClient::EqMac;
    app.update();
    assert!(
        !app.world()
            .get::<SkillsList>(list)
            .unwrap()
            .drawn
            .as_ref()
            .unwrap()
            .iter()
            .any(|row| row.id == 10)
    );
    app.world_mut().resource_mut::<OnlineState>().restart();
    app.update();
    for list in [list, new_list] {
        assert!(
            app.world()
                .get::<Children>(list)
                .is_none_or(Children::is_empty)
        );
    }
}

#[test]
fn known_level_changes_and_explicit_look_ahead_refresh_zero_rows() {
    use eq_client_core::WorldEvent;
    let client = InstalledClient::EqMac;
    let rules = client.skill_rules();
    let skill = (0..100)
        .find(|skill| {
            rules
                .class_rule(*skill, 1)
                .is_some_and(|rule| rule.usable() && rule.train_level > 1 && rule.train_level <= 65)
        })
        .unwrap();
    let train_level = rules.class_rule(skill, 1).unwrap().train_level;
    let mut app = crate::testing::app();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = client;
    app.add_systems(Update, fill);
    let mut player = testing::player(7);
    player.class = Some(1);
    player.race = 1;
    player.level = train_level - 1;
    player.skills = Some(vec![0; 100]);
    testing::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        1,
        player,
    );
    let list = app.world_mut().spawn(SkillsList::default()).id();
    let includes = |app: &App| {
        app.world()
            .get::<SkillsList>(list)
            .unwrap()
            .drawn
            .as_ref()
            .unwrap()
            .iter()
            .any(|row| row.id == skill && row.value == Some(0))
    };
    app.update();
    assert!(!includes(&app));
    let revision = app
        .world()
        .resource::<OnlineState>()
        .world()
        .skills_revision();
    app.insert_resource(SkillWindowInputs {
        look_ahead: LookAhead {
            player_spawn: Some(true),
            bound: Some(train_level),
        },
    });
    app.update();
    assert!(includes(&app));
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .skills_revision(),
        revision
    );
    app.world_mut().remove_resource::<SkillWindowInputs>();
    app.update();
    assert!(!includes(&app));
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Level {
            current: train_level,
            previous: train_level - 1,
            experience: 1,
        }],
    );
    app.update();
    assert!(includes(&app));
}

fn language_list(client: InstalledClient) -> (App, Entity) {
    let mut app = crate::testing::app();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = client;
    app.insert_resource(messages(client))
        .add_systems(Update, fill);
    let mut player = testing::player(7);
    player.languages = Some(vec![0; 32]);
    player.languages.as_mut().unwrap()[0] = 100;
    testing::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        1,
        player,
    );
    let list = app.world_mut().spawn(SkillsList::default()).id();
    app.update();
    (app, list)
}

fn language_name(app: &App, list: Entity) -> Option<&str> {
    app.world()
        .get::<SkillsList>(list)
        .unwrap()
        .drawn
        .as_ref()
        .unwrap()
        .iter()
        .find(|row| row.id == 100)
        .map(|row| row.name.as_str())
}

fn language_rules(client: InstalledClient, raw: u32) -> eq_client_core::WorldEvent {
    let mut body = vec![
        0;
        if client == InstalledClient::Titanium {
            264
        } else {
            244
        }
    ];
    body[..4].copy_from_slice(&raw.to_le_bytes());
    eq_client_core::WorldEvent::Rules(match client {
        InstalledClient::Titanium | InstalledClient::Rof2 => {
            eq_client_core::rules::titanium_rules(&body).unwrap()
        }
        InstalledClient::EqMac => eq_client_core::rules::eqmac_rules(&body).unwrap(),
    })
}

#[test]
fn language_events_optional_selectors_and_string_reload_refresh_the_same_list() {
    use eq_client_core::WorldEvent;
    for client in [InstalledClient::Titanium, InstalledClient::EqMac] {
        let (mut app, list) = language_list(client);
        let expected = match client {
            InstalledClient::Titanium => [
                Some("Default speech"),
                Some("Alternate speech"),
                Some("Changed"),
            ],
            InstalledClient::EqMac | InstalledClient::Rof2 => [None; 3],
        };
        assert_eq!(
            language_name(&app, list),
            (client == InstalledClient::Titanium).then_some("Language 0")
        );
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [language_rules(client, 0)],
        );
        app.update();
        assert_eq!(language_name(&app, list), expected[0]);
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [language_rules(client, 0x100)],
        );
        app.update();
        assert_eq!(language_name(&app, list), expected[1]);
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [WorldEvent::Skill {
                skill_id: 101,
                value: 10,
            }],
        );
        app.update();
        assert!(
            app.world()
                .get::<SkillsList>(list)
                .unwrap()
                .drawn
                .as_ref()
                .unwrap()
                .iter()
                .any(|row| row.id == 101
                    && row.name == "Test Language"
                    && row.rank == "Low"
                    && row.value == Some(10))
        );
        let children = app.world().get::<Children>(list).unwrap().to_vec();
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [
                language_rules(client, 0x100),
                WorldEvent::Skill {
                    skill_id: 101,
                    value: 10,
                },
            ],
        );
        app.update();
        assert_eq!(
            app.world().get::<Children>(list).unwrap().to_vec(),
            children
        );
        app.insert_resource(crate::hud::messages::Messages::parse(
            "EQST0002\n1\n3113 Changed\n",
        ));
        app.update();
        assert_eq!(language_name(&app, list), expected[2]);
    }
}

#[test]
fn skills_language_choice_survives_admission_but_is_unknown_after_restart() {
    let client = InstalledClient::Titanium;
    let (mut app, list) = language_list(client);
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [language_rules(client, u32::MAX)],
    );
    app.update();
    assert_eq!(language_name(&app, list), Some("Alternate speech"));
    let player = app
        .world()
        .resource::<OnlineState>()
        .world()
        .player()
        .unwrap()
        .clone();
    testing::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        2,
        player.clone(),
    );
    app.update();
    assert_eq!(language_name(&app, list), Some("Alternate speech"));
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [language_rules(client, 0)],
    );
    app.update();
    assert_eq!(language_name(&app, list), Some("Default speech"));

    app.world_mut().resource_mut::<OnlineState>().restart();
    testing::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        3,
        player,
    );
    app.update();
    assert_eq!(language_name(&app, list), Some("Language 0"));
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [language_rules(client, 0x8000_0000)],
    );
    app.update();
    assert_eq!(language_name(&app, list), Some("Alternate speech"));
    // The installed generation remains part of the projection. A
    // contrived retained Titanium fact cannot enable an EQMac mapping.
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = InstalledClient::EqMac;
    app.update();
    assert_eq!(language_name(&app, list), None);
}

#[test]
fn eqmac_withholds_unresolved_language_zero_without_losing_received_ranks_or_named_rows() {
    use eq_client_core::WorldEvent;
    let (mut app, list) = language_list(InstalledClient::EqMac);
    assert_eq!(language_name(&app, list), None);
    app.insert_resource(crate::hud::messages::Messages::parse(
        "EQST0002\n7\n3113 Alternate speech\n3114 Default speech\n3115 Other speech\n3200 Named speech\n3224 Low\n3228 Middle\n3234 Last\n",
    ));
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [
            WorldEvent::Skill {
                skill_id: 100,
                value: 75,
            },
            WorldEvent::Skill {
                skill_id: 101,
                value: 10,
            },
            WorldEvent::Skill {
                skill_id: 131,
                value: 50,
            },
        ],
    );
    app.update();
    let visible = app
        .world()
        .get::<SkillsList>(list)
        .unwrap()
        .drawn
        .clone()
        .unwrap();
    assert!(!visible.iter().any(|row| row.id == 100));
    assert!(
        visible
            .iter()
            .any(|row| row.id == 101 && row.name == "Named speech" && row.value == Some(10))
    );
    assert!(
        visible
            .iter()
            .any(|row| row.id == 131 && row.name == "Other speech" && row.value == Some(50))
    );
    let profile = app
        .world()
        .resource::<OnlineState>()
        .world()
        .player()
        .unwrap();
    assert_eq!(profile.languages.as_ref().unwrap()[0], 75);
    assert_eq!(profile.languages.as_ref().unwrap()[1], 10);
    assert_eq!(profile.languages.as_ref().unwrap()[31], 50);

    let children = app.world().get::<Children>(list).unwrap().to_vec();
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Skill {
            skill_id: 100,
            value: 50,
        }],
    );
    app.update();
    assert_eq!(
        app.world().get::<Children>(list).unwrap().to_vec(),
        children
    );
    assert_eq!(
        app.world().get::<SkillsList>(list).unwrap().drawn.as_ref(),
        Some(&visible)
    );
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .player()
            .unwrap()
            .languages
            .as_ref()
            .unwrap()[0],
        50
    );
    let recreated = app.world_mut().spawn(SkillsList::default()).id();
    app.update();
    assert_eq!(
        app.world()
            .get::<SkillsList>(recreated)
            .unwrap()
            .drawn
            .as_ref(),
        Some(&visible)
    );
    assert_eq!(language_name(&app, recreated), None);
}

#[test]
fn list_inputs_default_to_unknown_facts_without_resources_and_read_only_actual_resources() {
    use bevy::ecs::system::RunSystemOnce;
    let mut world = World::new();
    assert_eq!(
        world
            .run_system_once(|inputs: ListInputs| inputs.read())
            .unwrap(),
        ListFacts::default()
    );
    let mut app = crate::testing::app();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = InstalledClient::EqMac;
    let inputs = SkillWindowInputs {
        look_ahead: LookAhead {
            player_spawn: Some(false),
            bound: None,
        },
    };
    app.insert_resource(inputs);
    assert_eq!(
        app.world_mut()
            .run_system_once(|facts: ListInputs| facts.read())
            .unwrap(),
        ListFacts {
            client: InstalledClient::EqMac,
            inputs,
        }
    );
}
