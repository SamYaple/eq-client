//! The Quest Journal on synthetic SIDL, with the normal press path; no server
//! or GPU.
use super::{
    task_offer_tests::{fixture, hear, pass, posted},
    *,
};
use crate::{
    clicks::testing::click,
    confirm::Asked,
    online::OnlineState,
    outbox::Outbox,
    task_journal::{Details, RemoveButton, Rows, TaskJournalPlugin, script_history, script_remove},
    windows::Shown,
};
use bevy::ecs::system::RunSystemOnce;
use eq_client_core::{
    ClientCommand, WorldEvent,
    stamp::Admitted,
    tasks::{
        CompletedTask, DoneStep, Objective, Rewards, Step, TaskActivity, TaskAnswer, TaskCommand,
        TaskDescription, TaskHistory, TaskKind, TaskSlot,
    },
};
use std::sync::mpsc;

const XML: &str = r#"<XML>
<Listbox item="Held"><ScreenID>TASK_TaskList</ScreenID><Location><X>0</X><Y>0</Y></Location><Size><CX>300</CX><CY>80</CY></Size><Columns><Width>25</Width></Columns><Columns><Width>200</Width></Columns><Columns><Width>60</Width></Columns></Listbox>
<Listbox item="Steps"><ScreenID>TASK_TaskElementList</ScreenID><Location><X>0</X><Y>90</Y></Location><Size><CX>300</CX><CY>80</CY></Size><Columns><Width>180</Width></Columns><Columns><Width>60</Width></Columns><Columns><Width>60</Width></Columns></Listbox>
<STMLbox item="Words"><ScreenID>TASK_Description</ScreenID><Location><X>0</X><Y>180</Y></Location><Size><CX>300</CX><CY>50</CY></Size></STMLbox>
<Button item="Remove"><ScreenID>TASK_AbandonButton</ScreenID><Location><X>10</X><Y>240</Y></Location><Size><CX>80</CX><CY>20</CY></Size></Button>
<Listbox item="Finished"><ScreenID>QUEST_TaskList</ScreenID><Location><X>0</X><Y>270</Y></Location><Size><CX>300</CX><CY>80</CY></Size><Columns><Width>25</Width></Columns><Columns><Width>200</Width></Columns><Columns><Width>60</Width></Columns></Listbox>
<Listbox item="Done"><ScreenID>QUEST_TaskElementList</ScreenID><Location><X>0</X><Y>360</Y></Location><Size><CX>300</CX><CY>80</CY></Size><Columns><Width>180</Width></Columns><Columns><Width>60</Width></Columns><Columns><Width>60</Width></Columns></Listbox>
<Screen item="TaskWnd"><Size><CX>320</CX><CY>460</CY></Size><Pieces>Held</Pieces><Pieces>Steps</Pieces><Pieces>Words</Pieces><Pieces>Remove</Pieces><Pieces>Finished</Pieces><Pieces>Done</Pieces></Screen>
</XML>"#;

pub(crate) const TASK: TaskSlot = TaskSlot {
    kind: TaskKind::Task,
    slot: 0,
};

pub(crate) const fn quest(slot: u32) -> TaskSlot {
    TaskSlot {
        kind: TaskKind::Quest,
        slot,
    }
}

fn told(event: TaskAnswer) -> WorldEvent {
    WorldEvent::TaskAnswer(Admitted {
        session_id: 5,
        event,
    })
}

pub(crate) fn described(
    generation: u64,
    at: TaskSlot,
    title: &str,
    open_journal: bool,
) -> WorldEvent {
    told(TaskAnswer::Described {
        generation,
        description: TaskDescription {
            at,
            task_id: 1000 + u32::try_from(generation).unwrap(),
            open_journal,
            title: title.into(),
            duration_seconds: 0,
            duration_code: 0,
            started_at: 0,
            description: format!("{title} begins.[1] Now: %1.[2] Then: %2."),
            rewards: Rewards {
                listed: true,
                coin_copper: 1_203,
                experience: true,
                faction: false,
                text: "A synthetic hat".into(),
                item_link: String::new(),
            },
        },
    })
}

fn step(generation: u64, at: TaskSlot, activity_id: u32, step: Step) -> WorldEvent {
    told(TaskAnswer::StepUpdated {
        activity: TaskActivity {
            at,
            task_id: 1000 + u32::try_from(generation).unwrap(),
            activity_id,
            group: activity_id,
            step,
        },
    })
}

fn objective(done: i32) -> Step {
    Step::Shown(Objective {
        activity_type: 2,
        optional: false,
        target_name: "rats".into(),
        item_list: String::new(),
        goal: 3,
        skill_id: 0,
        spell_id: 0,
        zone_id: 1,
        description: "find rats".into(),
        done,
    })
}

/// The journal with a task and two quests, opened by the server.
fn journal() -> (App, mpsc::Receiver<ClientCommand>) {
    let (mut app, received) = fixture("TaskWnd", XML, true);
    app.add_plugins(TaskJournalPlugin);
    app.update();
    hear(&mut app, described(1, quest(0), "Zebra", false));
    assert!(!is_open(&app), "only the server's request opens it");
    hear(&mut app, described(2, quest(1), "Apple", false));
    hear(&mut app, described(3, TASK, "Work", true));
    assert!(is_open(&app));
    hear(&mut app, step(3, TASK, 0, objective(1)));
    hear(&mut app, step(3, TASK, 1, Step::Hidden { optional: false }));
    (app, received)
}

fn is_open(app: &App) -> bool {
    app.world()
        .resource::<Shown>()
        .is_open(WindowId::TaskJournal)
}

/// A list's rows, in the skin's order of the lists.
fn rows(app: &mut App, list: usize) -> Vec<(Entity, Vec<String>)> {
    let world = app.world_mut();
    let mut lists: Vec<_> = world
        .query_filtered::<(&ChildOf, Option<&Children>), With<Rows>>()
        .iter(world)
        .map(|(frame, rows)| {
            (
                frame.parent(),
                rows.map(|rows| rows.to_vec()).unwrap_or_default(),
            )
        })
        .collect();
    lists.sort_by(|left, right| {
        let top = |frame| match world.get::<Node>(frame).unwrap().top {
            Val::Px(top) => top,
            other => panic!("a placed list: {other:?}"),
        };
        top(left.0).total_cmp(&top(right.0))
    });
    lists[list]
        .1
        .iter()
        .map(|row| {
            let cells = world
                .get::<Children>(*row)
                .map(|cells| cells.to_vec())
                .unwrap_or_default();
            let words = cells
                .into_iter()
                .map(|cell| world.get::<Text>(cell).unwrap().0.clone())
                .collect();
            (*row, words)
        })
        .collect()
}

fn words(rows: &[(Entity, Vec<String>)]) -> Vec<Vec<&str>> {
    rows.iter()
        .map(|(_, cells)| cells.iter().map(String::as_str).collect())
        .collect()
}

fn details(app: &mut App) -> String {
    let world = app.world_mut();
    let spans: Vec<_> = world
        .query_filtered::<&Children, With<Details>>()
        .iter(world)
        .flat_map(|children| children.to_vec())
        .collect();
    spans
        .into_iter()
        .map(|span| world.get::<TextSpan>(span).unwrap().0.clone())
        .collect()
}

fn press_remove(app: &mut App) {
    let world = app.world_mut();
    let button = world
        .query_filtered::<Entity, With<RemoveButton>>()
        .single(world)
        .unwrap();
    click(app, button);
    app.update();
}

#[test]
fn the_task_comes_before_the_quests_by_title_with_its_steps_and_reward() {
    let (mut app, _received) = journal();
    let held = rows(&mut app, 0);
    assert_eq!(
        words(&held),
        [
            vec!["T", "Work", "Unlimited"],
            vec![],
            vec!["Q", "Apple", "Unlimited"],
            vec!["Q", "Zebra", "Unlimited"],
        ]
    );
    // A script counts them without the blank row.
    let named: Vec<_> = held
        .iter()
        .filter_map(|(row, _)| app.world().get::<crate::task_offer::TaskRow>(*row))
        .map(|row| row.index)
        .collect();
    assert_eq!(named, [0, 1, 2]);
    let zone = crate::task_words::zone(1).unwrap();
    let steps = rows(&mut app, 1);
    assert_eq!(
        words(&steps),
        [
            vec!["Find rats", "1/3", zone],
            vec![],
            vec!["???", "", "???"]
        ]
    );
    // The second section waits for its step.
    assert_eq!(
        details(&mut app),
        "Work begins. Now: find rats.\n\nReward:\n1 platinum, 2 gold, 3 copper\n\
         You gain experience.\nA synthetic hat\n"
    );
    hear(&mut app, step(3, TASK, 0, objective(3)));
    let steps = rows(&mut app, 1);
    assert_eq!(words(&steps)[0], ["Find rats", "Done", zone]);
    assert!(details(&mut app).starts_with("Work begins.\n"));

    // The blank row chooses the one below it.
    click(&mut app, held[1].0);
    app.update();
    assert!(details(&mut app).starts_with("Apple begins."));
    assert_eq!(rows(&mut app, 1), []);
}

#[test]
fn remove_asks_first_and_names_the_entry_it_asked_about() {
    let (mut app, received) = journal();
    press_remove(&mut app);
    assert_eq!(posted(&received), None);
    app.world_mut().resource_mut::<Asked>().give(false);
    app.update();
    assert_eq!(posted(&received), None);

    press_remove(&mut app);
    app.world_mut().resource_mut::<Asked>().give(true);
    app.update();
    assert_eq!(
        posted(&received),
        Some(TaskCommand::Cancel {
            generation: 3,
            at: TASK
        })
    );
    assert_eq!(posted(&received), None);
    // The entry stays until the server takes it out.
    assert_eq!(rows(&mut app, 0).len(), 4);
}

#[test]
fn the_question_goes_with_its_entry_even_when_the_same_task_takes_its_slot() {
    let (mut app, received) = journal();
    press_remove(&mut app);
    assert!(app.world().resource::<Asked>().question().is_some());
    hear(&mut app, told(TaskAnswer::Removed { at: TASK }));
    assert_eq!(app.world().resource::<Asked>().question(), None);

    hear(&mut app, described(4, TASK, "Work", false));
    let held = rows(&mut app, 0);
    click(&mut app, held[0].0);
    app.update();
    press_remove(&mut app);
    app.world_mut().resource_mut::<Asked>().give(true);
    // The answer and the slot's next task arrive together.
    hear(&mut app, described(5, TASK, "Next", false));
    assert_eq!(posted(&received), None);
}

/// The server's list of finished quests.
fn finished(titles: &[&str]) -> WorldEvent {
    told(TaskAnswer::Completed {
        list: titles
            .iter()
            .map(|title| CompletedTask {
                task_id: 7,
                title: (*title).into(),
                completed_at: 1_000_000,
            })
            .collect(),
    })
}

#[test]
fn a_second_finished_quest_chosen_at_once_waits_its_turn_and_a_silent_one_is_given_up() {
    let (mut app, received) = journal();
    hear(&mut app, finished(&["Older", "Newer"]));
    let ask = |index| Some(TaskCommand::AskHistory { index });
    for index in [0, 1] {
        let row = rows(&mut app, 2)[index].0;
        click(&mut app, row);
        app.update();
    }
    assert_eq!((posted(&received), posted(&received)), (ask(0), None));
    pass(&mut app, 1000);
    assert_eq!(posted(&received), None, "the session would refuse it");
    for _ in 0..3 {
        pass(&mut app, 1500);
        assert_eq!((posted(&received), posted(&received)), (ask(1), None));
    }
    pass(&mut app, 1500);
    assert_eq!(posted(&received), None);
}

#[test]
fn a_closed_journal_has_no_lists_to_fill() {
    let (mut app, _received) = journal();
    let lists = |app: &mut App| {
        let world = app.world_mut();
        world.query::<&Rows>().iter(world).count() + world.query::<&Details>().iter(world).count()
    };
    assert_eq!(lists(&mut app), 5);
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::TaskJournal);
    app.update();
    app.update();
    assert_eq!(lists(&mut app), 0);
}

#[test]
fn a_finished_quest_asks_for_its_steps_once() {
    let (mut app, received) = journal();
    hear(&mut app, finished(&["Older", "Newer"]));
    let ask = Some(TaskCommand::AskHistory { index: 1 });
    let row = rows(&mut app, 2)[1].0;
    click(&mut app, row);
    app.update();
    assert_eq!(posted(&received), ask);
    assert_eq!(rows(&mut app, 3), []);
    let row = rows(&mut app, 2)[1].0;
    click(&mut app, row);
    app.update();
    assert_eq!(posted(&received), None);
    hear(
        &mut app,
        told(TaskAnswer::History {
            history: TaskHistory {
                index: 1,
                steps: vec![DoneStep {
                    activity_type: 4,
                    target_name: "a synthetic guard".into(),
                    item_list: String::new(),
                    goal: 1,
                    zone_id: 0,
                    description: String::new(),
                }],
            },
        }),
    );
    let steps = rows(&mut app, 3);
    assert_eq!(
        words(&steps),
        [["Speak with a synthetic guard", "Done", "All"]]
    );
    // The next list has its own places, so the choice goes.
    hear(&mut app, finished(&["Newest", "Older", "Newer"]));
    assert_eq!(rows(&mut app, 3), []);
}

#[test]
fn a_script_names_its_task_by_id_and_only_in_its_admission() {
    let (app, _received) = journal();
    let (sender, received) = mpsc::sync_channel(4);
    let outbox = Outbox::new(Some(sender));
    let world = app.world().resource::<OnlineState>().world();
    let remove = |task_id, admission| script_remove(task_id, Some(admission), &outbox, world);
    assert!(remove(1003, 4).is_err());
    assert!(remove(9, 5).is_err());
    assert_eq!(posted(&received), None);
    assert_eq!(remove(1002, 5), Ok(()));
    assert_eq!(
        posted(&received),
        Some(TaskCommand::Cancel {
            generation: 2,
            at: quest(1)
        })
    );
}

#[test]
fn a_script_and_the_window_ask_for_a_finished_quests_steps_in_one_line() {
    let (mut app, received) = journal();
    let mut list = finished(&["Older", "Newer"]);
    if let WorldEvent::TaskAnswer(Admitted {
        event: TaskAnswer::Completed { list },
        ..
    }) = &mut list
    {
        list[1].task_id = 8;
    }
    hear(&mut app, list);
    let script = |app: &mut App, task_id, admission| {
        let asked = app
            .world_mut()
            .run_system_once(move |mut commands: Commands, online: Res<OnlineState>| {
                script_history(task_id, Some(admission), &mut commands, online.world())
            })
            .unwrap();
        app.update();
        asked
    };
    assert!(script(&mut app, 9, 5).is_err());
    assert!(script(&mut app, 8, 4).is_err());
    assert_eq!(posted(&received), None);
    let ask = |index| Some(TaskCommand::AskHistory { index });
    let row = rows(&mut app, 2)[0].0;
    click(&mut app, row);
    app.update();
    assert_eq!(script(&mut app, 8, 5), Ok(()));
    assert_eq!((posted(&received), posted(&received)), (ask(0), None));
    pass(&mut app, 1500);
    assert_eq!((posted(&received), posted(&received)), (ask(1), None));
}
