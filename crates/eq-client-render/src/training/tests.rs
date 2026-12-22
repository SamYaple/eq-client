use super::*;
use crate::online::testing;
use eq_client_core::stamp::Stamped;
use eq_client_core::{
    WorldEvent,
    training::{TrainingOffer, TrainingUpdate},
};

#[test]
fn same_trainer_reopens_when_end_and_new_offer_arrive_between_frames() {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = crate::testing::app();
    app.insert_resource(Outbox::new(Some(tx)))
        .add_systems(Update, window);
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    let offer = TrainingOffer {
        trainer: 42,
        caps: vec![100; 100],
        language_caps: Vec::new(),
        price_scale: None,
    };
    testing::news(
        &mut online,
        [eq_client_core::WorldEvent::Training(
            TrainingUpdate::Offered(offer.clone()),
        )],
    );
    testing::news(&mut online, [eq_client_core::WorldEvent::PracticePoints(2)]);
    app.insert_resource(online);
    app.update();
    assert!(app.world().resource::<Shown>().is_open(WindowId::Training));
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::Training);
    app.update();
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Skill(Stamped {
            command: SkillCommand::Train {
                request: TrainingRequest::End,
                ..
            },
            ..
        })
    ));
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        testing::news(
            &mut online,
            [eq_client_core::WorldEvent::Training(TrainingUpdate::Ended)],
        );
        testing::news(
            &mut online,
            [eq_client_core::WorldEvent::Training(
                TrainingUpdate::Offered(offer),
            )],
        );
    }
    app.update();
    assert!(app.world().resource::<Shown>().is_open(WindowId::Training));
    assert_eq!(
        practice_points(app.world().resource::<OnlineState>().world()),
        "2"
    );
    assert!(
        rx.try_recv().is_err(),
        "fresh offer must not send another Done"
    );
}

#[test]
fn selecting_a_language_is_local_and_train_posts_its_typed_subject() {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = crate::testing::app();
    app.insert_resource(Outbox::new(Some(tx)))
        .add_systems(Update, buttons);
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.skills = Some(vec![70; 100]);
    player.languages = Some(vec![20; 28]);
    testing::admit(&mut online, 1, player);
    testing::news(
        &mut online,
        [WorldEvent::Training(TrainingUpdate::Offered(
            TrainingOffer {
                trainer: 42,
                caps: vec![200; 100],
                language_caps: vec![100; 26],
                price_scale: None,
            },
        ))],
    );
    app.insert_resource(online);
    let row = app
        .world_mut()
        .spawn((
            Button,
            Interaction::None,
            SkillRow {
                subject: TrainingSubject::Language(5),
                index: 0,
            },
        ))
        .id();
    let train = app
        .world_mut()
        .spawn((Button, Interaction::None, TrainButton))
        .id();
    crate::clicks::testing::click(&mut app, row);
    assert!(rx.try_recv().is_err(), "selection alone sends no practice");
    assert_eq!(
        app.world().resource::<Chosen>().0,
        Some(TrainingSubject::Language(5))
    );
    crate::clicks::testing::click(&mut app, train);
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Skill(Stamped {
            command: SkillCommand::Train {
                request: TrainingRequest::PracticeAt {
                    trainer: 42,
                    subject: TrainingSubject::Language(5)
                },
                ..
            },
            ..
        }))
    ));
    assert!(rx.try_recv().is_err());
    let online = app.world().resource::<OnlineState>();
    assert_eq!(
        online.world().player().unwrap().skills.as_ref().unwrap()[5],
        70
    );
    assert_eq!(
        online.world().player().unwrap().languages.as_ref().unwrap()[5],
        20
    );
}

#[test]
fn language_rows_keep_their_bank_values_prices_and_received_revisions() {
    let mut app = crate::testing::app();
    app.add_systems(Update, fill);
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.skills = Some(vec![0; 100]);
    player.skills.as_mut().unwrap()[5] = 70;
    player.languages = Some(vec![20; 28]);
    player.languages.as_mut().unwrap()[25] = 0;
    testing::admit(&mut online, 1, player);
    let mut caps = vec![0; 100];
    caps[5] = 200;
    let mut language_caps = vec![0; 26];
    language_caps[5] = 100;
    language_caps[25] = 100;
    testing::news(
        &mut online,
        [WorldEvent::Training(TrainingUpdate::Offered(
            TrainingOffer {
                trainer: 42,
                caps,
                language_caps,
                price_scale: None,
            },
        ))],
    );
    app.insert_resource(online);
    let list = app.world_mut().spawn(SkillRows::new(vec![50.0; 7])).id();
    app.world_mut().resource_mut::<Chosen>().0 = Some(TrainingSubject::Language(5));
    app.update();
    let drawn = app
        .world()
        .get::<SkillRows>(list)
        .unwrap()
        .drawn
        .as_ref()
        .unwrap();
    assert_eq!(drawn.len(), 3);
    let language = drawn
        .iter()
        .find(|row| row.subject == TrainingSubject::Language(5))
        .unwrap();
    assert_eq!(language.value, Some(20));
    assert_eq!(language.cost, Some(in_coins(10)));
    assert!(language.chosen);
    assert!(
        !drawn
            .iter()
            .find(|row| row.subject == TrainingSubject::Skill(5))
            .unwrap()
            .chosen
    );
    // Unknown installed language strings remain identifiable; unlearned zero is still trainable.
    assert!(
        drawn
            .iter()
            .any(|row| row.subject == TrainingSubject::Language(25)
                && row.name == "Language 25"
                && row.value == Some(0)
                && row.cost == Some(Coins::default()))
    );
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Skill {
            skill_id: 105,
            value: 21,
        }],
    );
    app.update();
    let drawn = app
        .world()
        .get::<SkillRows>(list)
        .unwrap()
        .drawn
        .as_ref()
        .unwrap();
    assert_eq!(
        drawn
            .iter()
            .find(|row| row.subject == TrainingSubject::Language(5))
            .unwrap()
            .value,
        Some(21)
    );
    assert_eq!(
        drawn
            .iter()
            .find(|row| row.subject == TrainingSubject::Skill(5))
            .unwrap()
            .value,
        Some(70)
    );
}

#[test]
fn a_window_the_player_closes_stays_closed_until_training_ends() {
    let mut app = crate::testing::app();
    app.add_systems(Update, window);
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    testing::news(
        &mut online,
        [WorldEvent::Training(TrainingUpdate::Offered(
            TrainingOffer {
                trainer: 42,
                caps: vec![0; 100],
                language_caps: Vec::new(),
                price_scale: None,
            },
        ))],
    );
    app.insert_resource(online);
    app.update();
    assert!(app.world().resource::<Shown>().is_open(WindowId::Training));
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::Training);
    // Leaving is asked; the training lasts until the session says it
    // ended, and the window does not come back meanwhile.
    app.update();
    app.update();
    assert!(!app.world().resource::<Shown>().is_open(WindowId::Training));
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Training(TrainingUpdate::Ended)],
    );
    app.update();
    // A guildmaster's next answer opens it again.
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Training(TrainingUpdate::Offered(
            TrainingOffer {
                trainer: 42,
                caps: vec![0; 100],
                language_caps: Vec::new(),
                price_scale: None,
            },
        ))],
    );
    app.update();
    assert!(app.world().resource::<Shown>().is_open(WindowId::Training));
}

#[test]
fn the_list_names_each_skill_the_guildmaster_teaches_with_its_cost() {
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    let mut skills = vec![0; 100];
    skills[30] = 20;
    skills[10] = 5;
    player.skills = Some(skills);
    testing::admit(&mut online, 1, player);
    assert_eq!(
        rows(
            online.world(),
            None,
            &crate::hud::messages::Messages::default()
        )
        .len(),
        0
    );
    let mut caps = vec![0; 100];
    caps[30] = 200;
    caps[10] = 100;
    testing::news(
        &mut online,
        [WorldEvent::Training(TrainingUpdate::Offered(
            TrainingOffer {
                trainer: 42,
                caps,
                language_caps: Vec::new(),
                price_scale: None,
            },
        ))],
    );
    let rows = rows(
        online.world(),
        Some(TrainingSubject::Skill(30)),
        &crate::hud::messages::Messages::default(),
    );
    let names: Vec<_> = rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["Bash", "Kick"]);
    // Kick at 20: ten over ten, cubed, over a hundred is ten copper.
    assert_eq!(rows[1].cost, Some(in_coins(10)));
    assert_eq!(
        in_coins(12_345),
        Coins {
            platinum: 12,
            gold: 3,
            silver: 4,
            copper: 5
        }
    );
    assert!(rows[1].chosen && !rows[0].chosen);
    assert_eq!(rows[0].cost, Some(Coins::default()));
    assert!(
        eq_client_core::services::trains(Some(20)) && !eq_client_core::services::trains(Some(41))
    );
    assert!(!eq_client_core::services::trains(None));
}

#[test]
fn uncertain_points_are_not_shown_until_the_next_admission() {
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.practice_points = Some(3);
    testing::admit(&mut online, 1, player);
    assert_eq!(practice_points(online.world()), "3");
    testing::news(
        &mut online,
        [WorldEvent::Training(TrainingUpdate::PointsUncertain)],
    );
    assert_eq!(practice_points(online.world()), "");
    assert_eq!(online.world().player().unwrap().practice_points, Some(3));
    let mut next = testing::player(7);
    next.practice_points = Some(2);
    testing::admit(&mut online, 2, next);
    assert_eq!(practice_points(online.world()), "2");
}

#[test]
fn training_rows_follow_selection_skills_and_ended_offers() {
    let mut app = crate::testing::app();
    app.add_systems(Update, fill);
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.skills = Some(vec![0; 100]);
    testing::admit(&mut online, 1, player);
    let mut caps = vec![0; 100];
    caps[30] = 200;
    testing::news(
        &mut online,
        [WorldEvent::Training(TrainingUpdate::Offered(
            TrainingOffer {
                trainer: 42,
                caps,
                language_caps: Vec::new(),
                price_scale: None,
            },
        ))],
    );
    app.insert_resource(online);
    let list = app.world_mut().spawn(SkillRows::new(vec![50.0; 7])).id();
    app.update();
    let first = app.world().get::<Children>(list).unwrap()[0];
    app.update();
    assert_eq!(app.world().get::<Children>(list).unwrap()[0], first);
    app.world_mut().resource_mut::<Chosen>().0 = Some(TrainingSubject::Skill(30));
    app.update();
    let selected = app.world().get::<Children>(list).unwrap()[0];
    assert_eq!(
        app.world().get::<BackgroundColor>(selected).unwrap().0,
        theme::BUTTON
    );
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Training(TrainingUpdate::Trained {
            skill: 30,
            value: 3,
            cost: 0,
        })],
    );
    app.update();
    let row = &app
        .world()
        .get::<SkillRows>(list)
        .unwrap()
        .drawn
        .as_ref()
        .unwrap()[0];
    assert_eq!(row.value, Some(3));
    assert_eq!(row.cost, Some(in_coins(practice_cost(3))));
    assert!(row.chosen);
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Training(TrainingUpdate::Ended)],
    );
    app.update();
    assert!(
        app.world()
            .get::<Children>(list)
            .is_none_or(Children::is_empty)
    );
}
