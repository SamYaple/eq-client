use super::*;
use crate::{
    stamp::Admitted,
    tasks::{
        CompletedTask, Outcome, Rewards, Step, TaskActivity, TaskAnswer, TaskCompletion,
        TaskDescription, TaskHistory, TaskKind, TaskSlot,
    },
};

const SLOT: TaskSlot = TaskSlot {
    kind: TaskKind::Quest,
    slot: 3,
};

fn answer(session_id: u64, event: TaskAnswer) -> WorldEvent {
    WorldEvent::TaskAnswer(Admitted { session_id, event })
}

fn describe(generation: u64, at: TaskSlot, task_id: u32) -> TaskAnswer {
    TaskAnswer::Described {
        generation,
        description: TaskDescription {
            at,
            task_id,
            open_journal: generation == 1,
            title: format!("Task {task_id}"),
            duration_seconds: 60,
            duration_code: 0,
            started_at: 1_000,
            description: String::new(),
            rewards: Rewards {
                listed: true,
                coin_copper: 0,
                experience: false,
                faction: false,
                text: String::new(),
                item_link: String::new(),
            },
        },
    }
}

fn step(task_id: u32) -> TaskAnswer {
    TaskAnswer::StepUpdated {
        activity: TaskActivity {
            at: SLOT,
            task_id,
            activity_id: 0,
            group: 0,
            step: Step::Hidden { optional: false },
        },
    }
}

/// Each entry's generation, task and number of steps.
fn held(world: &ClientWorld) -> Vec<(u64, u32, usize)> {
    world
        .task_journal()
        .entries()
        .iter()
        .map(|entry| {
            (
                entry.generation,
                entry.description.task_id,
                entry.steps.len(),
            )
        })
        .collect()
}

#[test]
fn an_entry_keeps_its_steps_until_another_takes_its_slot() {
    let mut world = admitted();
    game(&mut world, answer(1, describe(1, SLOT, 7)));
    game(&mut world, answer(1, step(7)));
    // Told again, it is the same entry; a step of another task isn't its own.
    game(&mut world, answer(1, describe(1, SLOT, 7)));
    game(&mut world, answer(1, step(8)));
    assert_eq!(held(&world), [(1, 7, 1)]);
    assert_eq!(world.task_journal().open_asked(), 2);
    let entry = world.task_journal().entry(1).unwrap();
    assert_eq!(entry.seconds_left(1_010), Some(50));
    assert_eq!(entry.seconds_left(9_000), Some(0));

    // The same task taken again is another entry, without the old steps.
    game(&mut world, answer(1, describe(2, SLOT, 7)));
    assert_eq!(held(&world), [(2, 7, 0)]);
    let task = TaskSlot {
        kind: TaskKind::Task,
        slot: 0,
    };
    game(&mut world, answer(1, describe(3, task, 9)));
    assert_eq!(held(&world), [(3, 9, 0), (2, 7, 0)]);
    game(&mut world, answer(1, TaskAnswer::Removed { at: SLOT }));
    assert_eq!(held(&world), [(3, 9, 0)]);

    // The next admission starts empty and takes only its own news.
    game(&mut world, entered(2));
    assert_eq!(held(&world), []);
    assert!(game(&mut world, answer(1, describe(4, SLOT, 7))).ignored());
    assert_eq!(held(&world), []);
}

#[test]
fn an_end_is_told_with_the_title_of_an_entry_the_journal_holds() {
    let mut world = admitted();
    game(&mut world, answer(1, describe(1, SLOT, 7)));
    let ended = |task_id| {
        answer(
            1,
            TaskAnswer::Concluded {
                completion: TaskCompletion {
                    at: SLOT,
                    task_id,
                    activity_id: 0,
                    outcome: Outcome::Completed,
                    stage_completed: true,
                },
            },
        )
    };
    assert_eq!(
        game(&mut world, ended(7)).notices,
        [Notice::TaskEnded {
            title: "Task 7".into(),
            outcome: Outcome::Completed,
            stage: true,
        }]
    );
    assert_eq!(game(&mut world, ended(8)).notices, []);
}

#[test]
fn a_finished_tasks_steps_belong_to_the_list_they_were_asked_about() {
    let mut world = admitted();
    let history = |index| {
        answer(
            1,
            TaskAnswer::History {
                history: TaskHistory {
                    index,
                    steps: Vec::new(),
                },
            },
        )
    };
    let list = || {
        answer(
            1,
            TaskAnswer::Completed {
                list: vec![CompletedTask {
                    task_id: 7,
                    title: "Task 7".into(),
                    completed_at: 1,
                }],
            },
        )
    };
    game(&mut world, history(0));
    game(&mut world, list());
    assert!(world.task_journal().history(0).is_none());
    game(&mut world, history(0));
    game(&mut world, history(1));
    assert!(world.task_journal().history(0).is_some());
    assert!(world.task_journal().history(1).is_none());
    game(&mut world, list());
    assert!(world.task_journal().history(0).is_none());
    assert_eq!(world.task_journal().listed(), 2);
}

#[test]
fn the_journal_lasts_through_a_refused_transfer_and_not_into_another_zone() {
    let mut world = admitted();
    game(&mut world, answer(1, describe(1, SLOT, 7)));
    game(&mut world, transfer_offered());
    connection(&mut world, false, false);
    game(&mut world, transfer_refused(1));
    connection(&mut world, true, false);
    assert_eq!(held(&world), [(1, 7, 0)]);
    game(&mut world, entered(2));
    assert_eq!(held(&world), []);
}
