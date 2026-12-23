use super::*;
use crate::controls_base::Interaction;
use crate::hud::messages::Messages;
use crate::{
    confirm::{self, AnswerButton, Asked, QuestionText},
    online::testing,
    windows::{Shown, WindowId},
};
use bevy::prelude::*;
use eq_client_core::{
    WorldEvent,
    confirmations::{ConsentOffer, sacrifice},
    stamp::Stamped,
};
use std::{
    sync::mpsc::{Receiver, sync_channel},
    time::{Duration, Instant},
};

fn offer(sequence: u64) -> WorldEvent {
    let body = [581u32, 7, 0]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    WorldEvent::SacrificeQuestion(ConsentOffer {
        id: ConsentId {
            session_id: 1,
            kind: ConsentKind::Sacrifice,
            sequence,
        },
        offer: sacrifice(&body).unwrap(),
        expires_at: Instant::now() + Duration::from_secs(3600),
    })
}

fn admitted() -> OnlineState {
    let mut online = OnlineState::new(true);
    testing::enter_with(
        &mut online,
        1,
        testing::player(7),
        None,
        vec![eq_client_core::Capability::Sacrifice],
    );
    online
}

fn app() -> (App, Receiver<ClientCommand>, Entity, Entity) {
    let mut app = crate::testing::app();
    let (tx, rx) = sync_channel(8);
    app.insert_resource(Outbox::new(Some(tx)))
        .insert_resource(admitted())
        .init_resource::<Asked>()
        .init_resource::<crate::chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .insert_resource(Messages::parse(
            "EQST0002\n0 3\n9054 Question for %1?\n9055 Chose yes.\n9056 Chose no.\n",
        ))
        .add_systems(
            Update,
            (confirm::buttons, confirm::window, confirm::show).chain(),
        );
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = InstalledClient::Titanium;
    let yes = app
        .world_mut()
        .spawn((Interaction::None, AnswerButton(true)))
        .id();
    let text = app.world_mut().spawn((QuestionText, Text::default())).id();
    (app, rx, yes, text)
}

#[test]
fn sacrifice_question_opens_with_native_string_id_and_explicit_click_answers_once() {
    for accept in [false, true] {
        let (mut app, rx, button, text) = app();
        app.world_mut().get_mut::<AnswerButton>(button).unwrap().0 = accept;
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [offer(1)],
        );
        app.update();
        assert!(
            app.world()
                .resource::<Shown>()
                .is_open(WindowId::Confirmation)
        );
        assert_eq!(
            app.world().get::<Text>(text).unwrap().0,
            "Question for Someone?"
        );
        assert!(rx.try_recv().is_err());
        crate::clicks::testing::click(&mut app, button);
        assert!(
            matches!(rx.try_recv(),Ok(ClientCommand::Consent(Stamped{stamp,command:ConsentCommand::Sacrifice{offer_id,accept:chosen}}))
            if stamp.session_id==1 && offer_id.sequence==1 && chosen==accept)
        );
        crate::clicks::testing::click(&mut app, button);
        assert!(rx.try_recv().is_err());
        assert!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .sacrifice()
                .is_none()
        );
    }
}

#[test]
fn sacrifice_identical_replacement_and_foreign_admission_never_inherit_a_choice() {
    let mut online = admitted();
    let (tx, rx) = sync_channel(8);
    let out = Outbox::new(Some(tx));
    testing::news(&mut online, [offer(1)]);
    let old = online.world().sacrifice().unwrap().id;
    testing::news(&mut online, [offer(2)]);
    let current = online.world().sacrifice().unwrap().id;
    for stale in [
        old,
        ConsentId {
            session_id: 2,
            ..current
        },
        ConsentId {
            kind: ConsentKind::Translocate,
            ..current
        },
    ] {
        assert!(
            answer(
                &mut online,
                &out,
                stale,
                true,
                InstalledClient::Titanium,
                None
            )
            .is_err()
        );
        assert_eq!(online.world().sacrifice().unwrap().id, current);
        assert!(rx.try_recv().is_err());
    }
    assert!(
        answer(
            &mut online,
            &out,
            current,
            false,
            InstalledClient::Titanium,
            None
        )
        .is_ok()
    );
    assert!(rx.try_recv().is_ok());
    assert!(rx.try_recv().is_err());
}

#[test]
fn sacrifice_raw_observation_or_reset_does_not_authorize_an_answer() {
    let mut online = admitted();
    let (tx, rx) = sync_channel(8);
    let out = Outbox::new(Some(tx));
    let WorldEvent::SacrificeQuestion(question) = offer(1) else {
        panic!("question")
    };
    testing::news(
        &mut online,
        [WorldEvent::SacrificeOffer(question.offer.clone())],
    );
    assert!(online.world().sacrifice().is_none());
    assert!(
        answer(
            &mut online,
            &out,
            question.id,
            true,
            InstalledClient::Titanium,
            None
        )
        .is_err()
    );
    testing::news(
        &mut online,
        [WorldEvent::SacrificeQuestion(question.clone())],
    );
    testing::admit(&mut online, 2, testing::player(7));
    assert!(online.world().sacrifice().is_none());
    assert!(
        answer(
            &mut online,
            &out,
            question.id,
            true,
            InstalledClient::Titanium,
            None
        )
        .is_err()
    );
    assert!(rx.try_recv().is_err());
}

#[test]
fn sacrifice_queue_refusal_preserves_question_and_does_not_claim_a_choice() {
    let mut online = admitted();
    testing::news(&mut online, [offer(1)]);
    let id = online.world().sacrifice().unwrap().id;
    assert!(
        answer(
            &mut online,
            &Outbox::new(None),
            id,
            true,
            InstalledClient::Titanium,
            None
        )
        .is_err()
    );
    assert_eq!(online.world().sacrifice().unwrap().id, id);
}

#[test]
fn sacrifice_uses_the_named_caster_and_native_choice_strings_without_claiming_death() {
    let mut online = admitted();
    let mut caster = testing::pet(581, 7);
    caster.name = "Caster_00".into();
    testing::spawns(&mut online, vec![caster]);
    testing::news(&mut online, [offer(1)]);
    let messages =
        Messages::parse("EQST0002\n0 3\n9054 Question for %1?\n9055 Chose yes.\n9056 Chose no.\n");
    assert_eq!(
        question(online.world(), InstalledClient::Titanium, Some(&messages)),
        "Question for Caster?"
    );
    let (tx, rx) = sync_channel(8);
    let out = Outbox::new(Some(tx));
    for (sequence, accept, expected) in [(1, true, "Chose yes."), (2, false, "Chose no.")] {
        testing::news(&mut online, [offer(sequence)]);
        let id = online.world().sacrifice().unwrap().id;
        let line = answer(
            &mut online,
            &out,
            id,
            accept,
            InstalledClient::Titanium,
            Some(&messages),
        )
        .unwrap()
        .unwrap();
        assert_eq!(line.message.text, expected);
        assert!(online.in_world());
        assert!(rx.try_recv().is_ok());
    }
}

#[test]
fn sacrifice_old_click_after_replacement_cannot_answer_the_new_question() {
    let (mut app, rx, button, _) = app();
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [offer(1)],
    );
    app.update();
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [offer(2)],
    );
    crate::clicks::testing::click(&mut app, button);
    assert!(rx.try_recv().is_err());
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .sacrifice()
            .unwrap()
            .id
            .sequence,
        2
    );
    crate::clicks::testing::click(&mut app, button);
    assert!(rx.try_recv().is_ok());
    assert!(rx.try_recv().is_err());
}

#[test]
fn a_held_policy_cannot_submit_an_answer() {
    let mut online = admitted();
    testing::news(&mut online, [offer(1)]);
    testing::enter_with(&mut online, 1, testing::player(7), None, Vec::new());
    testing::news(&mut online, [offer(2)]);
    let current = online.world().sacrifice().unwrap().id;
    let (tx, held) = sync_channel(1);
    assert!(
        answer(
            &mut online,
            &Outbox::new(Some(tx)),
            current,
            true,
            InstalledClient::Titanium,
            None
        )
        .is_err()
    );
    assert!(held.try_recv().is_err());
    assert_eq!(online.world().sacrifice().unwrap().id, current);
}

#[test]
fn sacrifice_caster_name_is_frozen_across_despawn_and_id_reuse() {
    let mut online = admitted();
    let messages = Messages::parse("EQST0002\n0 1\n9054 Question for %1?\n");
    let mut caster = testing::pet(581, 7);
    caster.name = "Original00".into();
    testing::spawns(&mut online, vec![caster.clone()]);
    testing::news(&mut online, [offer(1)]);
    caster.name = "Replacement00".into();
    testing::spawns(&mut online, vec![caster]);
    assert_eq!(
        question(online.world(), InstalledClient::Titanium, Some(&messages)),
        "Question for Original?"
    );
    testing::news(&mut online, [offer(2)]);
    assert_eq!(
        question(online.world(), InstalledClient::Titanium, Some(&messages)),
        "Question for Replacement?"
    );
    let mut missing = admitted();
    testing::news(&mut missing, [offer(1)]);
    testing::spawns(&mut missing, vec![testing::pet(581, 7)]);
    assert_eq!(
        question(missing.world(), InstalledClient::Titanium, Some(&messages)),
        "Question for Someone?"
    );
}
