use super::*;
use std::time::Duration;

fn offer(session_id: u64, sequence: u64) -> WorldEvent {
    let body = [5u32, 9, 0]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    WorldEvent::SacrificeQuestion(ConsentOffer {
        id: ConsentId {
            session_id,
            kind: ConsentKind::Sacrifice,
            sequence,
        },
        offer: crate::confirmations::sacrifice(&body).unwrap(),
        expires_at: Instant::now() + Duration::from_secs(3600),
    })
}

#[test]
fn sacrifice_only_registered_current_admission_questions_are_presented() {
    let mut world = admitted();
    let WorldEvent::SacrificeQuestion(question) = offer(1, 1) else {
        panic!("question")
    };
    assert!(
        game(
            &mut world,
            WorldEvent::SacrificeOffer(question.offer.clone())
        )
        .ignored()
    );
    assert!(world.sacrifice().is_none());
    assert!(game(&mut world, offer(2, 1)).ignored());
    game(&mut world, offer(1, 1));
    assert_eq!(world.sacrifice().unwrap().id, question.id);
    let mut invalid = question.clone();
    invalid.id.kind = ConsentKind::Translocate;
    assert!(game(&mut world, WorldEvent::SacrificeQuestion(invalid)).ignored());
    assert_eq!(world.sacrifice().unwrap().id, question.id);
    game(&mut world, entered(2));
    assert!(world.sacrifice().is_none());
    assert!(game(&mut world, offer(1, 2)).ignored());
}

#[test]
fn sacrifice_old_closure_or_refusal_does_not_dismiss_an_identical_replacement() {
    let mut world = admitted();
    game(&mut world, offer(1, 1));
    let old = world.sacrifice().unwrap().id;
    game(&mut world, offer(1, 2));
    let current = world.sacrifice().unwrap().id;
    game(
        &mut world,
        WorldEvent::ConsentClosed {
            id: old,
            closure: ConsentClosure::AnswerSent { accept: true },
        },
    );
    assert_eq!(world.sacrifice().unwrap().id, current);
    game(
        &mut world,
        WorldEvent::OfferAnswer(Admitted {
            session_id: 1,
            event: OfferAnswer::SacrificeRefused {
                offer_id: old,
                reason: "stale".into(),
            },
        }),
    );
    assert_eq!(world.sacrifice().unwrap().id, current);
    world.dismiss_consent(old);
    assert_eq!(world.sacrifice().unwrap().id, current);
    world.dismiss_consent(current);
    assert!(world.sacrifice().is_none());
}
