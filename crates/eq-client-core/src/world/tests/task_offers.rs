use super::*;
use crate::{
    stamp::Admitted,
    tasks::{OfferedTask, TaskAnswer, TaskKind, TaskOffers},
};

fn answer(session_id: u64, event: TaskAnswer) -> WorldEvent {
    WorldEvent::TaskAnswer(Admitted { session_id, event })
}

fn offered(session_id: u64, generation: u64, tasks: &[u32]) -> WorldEvent {
    answer(
        session_id,
        TaskAnswer::Offered {
            generation,
            offers: TaskOffers {
                kind: TaskKind::Quest,
                giver: 77,
                tasks: tasks
                    .iter()
                    .map(|task_id| OfferedTask {
                        task_id: *task_id,
                        duration_seconds: 0,
                        duration_code: 2,
                        title: "Synthetic offer".into(),
                        description: String::new(),
                        steps: Vec::new(),
                    })
                    .collect(),
            },
        },
    )
}

/// The generation and task ids of the offer that stands.
fn standing(world: &ClientWorld) -> Option<(u64, Vec<u32>)> {
    world.task_offer().map(|offer| {
        let ids = offer.offers.tasks.iter().map(|task| task.task_id);
        (offer.generation, ids.collect())
    })
}

#[test]
fn an_offer_stands_until_its_own_answer_the_next_offer_or_the_admissions_end() {
    let mut world = admitted();
    assert!(game(&mut world, offered(9, 1, &[1000])).ignored());
    assert_eq!(standing(&world), None);
    game(&mut world, offered(1, 1, &[1000]));
    game(&mut world, offered(1, 2, &[1001, 1002]));
    assert_eq!(standing(&world), Some((2, vec![1001, 1002])));
    let offer = world.task_offer().unwrap();
    assert!(offer.task(1002).is_some() && offer.task(1000).is_none());
    // An answer to the replaced offer leaves the new one.
    world.close_task_offer(1);
    assert_eq!(standing(&world), Some((2, vec![1001, 1002])));
    world.close_task_offer(2);
    assert_eq!(standing(&world), None);

    game(&mut world, offered(1, 3, &[1000]));
    game(&mut world, entered(2));
    assert_eq!(standing(&world), None);
    // The old admission's news is stale.
    assert!(game(&mut world, offered(1, 4, &[1000])).ignored());
    connection(&mut world, true, false);
    game(&mut world, offered(2, 1, &[1000]));
    assert_eq!(standing(&world), Some((1, vec![1000])));
    connection(&mut world, false, false);
    assert_eq!(standing(&world), None);
}

#[test]
fn a_refused_task_request_is_told_only_in_its_own_admission() {
    let mut world = admitted();
    let refused = |session_id| {
        answer(
            session_id,
            TaskAnswer::Refused {
                reason: "That task isn't offered.".into(),
            },
        )
    };
    assert_eq!(
        game(&mut world, refused(1)).notices,
        [Notice::TaskRefused("That task isn't offered.".into())]
    );
    let stale = game(&mut world, refused(9));
    assert!(stale.ignored() && stale.notices.is_empty());
}
