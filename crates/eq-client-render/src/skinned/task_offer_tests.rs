//! The task select window on synthetic SIDL, with the normal press path; no
//! server or GPU.
use super::*;
use crate::{
    clicks::testing::click,
    online::{OnlineState, testing},
    outbox::Outbox,
    task_offer::{Answer, Details, Row, TaskOfferPlugin, script_answer},
    windows::Shown,
};
use eq_client_core::{
    Capability, ClientCommand, WorldEvent,
    stamp::Admitted,
    tasks::{OfferedStep, OfferedTask, TaskAnswer, TaskCommand, TaskKind, TaskOffers},
};
use eq_client_script::parse::TaskRequest;
use std::{path::PathBuf, sync::mpsc};

const XML: &str = r#"<XML>
<Listbox item="Tasks"><ScreenID>TaskList</ScreenID><Location><X>0</X><Y>20</Y></Location><Size><CX>300</CX><CY>80</CY></Size><Columns><Width>200</Width><Heading>Name</Heading></Columns><Columns><Width>60</Width><Heading>Time</Heading></Columns></Listbox>
<Screen item="Top"><Size><CX>300</CX><CY>100</CY></Size><Pieces>Tasks</Pieces></Screen>
<STMLbox item="Words"><ScreenID>Description</ScreenID><Size><CX>300</CX><CY>50</CY></Size></STMLbox>
<VerticalLayoutBox item="Stack"><AutoStretch>true</AutoStretch><RightAnchorToLeft>false</RightAnchorToLeft><BottomAnchorToTop>false</BottomAnchorToTop><BottomAnchorOffset>60</BottomAnchorOffset><Spacing>4</Spacing><Pieces>Top</Pieces><Pieces>Words</Pieces></VerticalLayoutBox>
<Button item="Accept"><ScreenID>AcceptButton</ScreenID><Location><X>10</X><Y>210</Y></Location><Size><CX>80</CX><CY>20</CY></Size></Button>
<Button item="Decline"><ScreenID>DeclineButton</ScreenID><Location><X>100</X><Y>210</Y></Location><Size><CX>80</CX><CY>20</CY></Size></Button>
<Screen item="TaskSelectWnd"><Style_Sizable>true</Style_Sizable><Size><CX>320</CX><CY>260</CY></Size><Pieces>Stack</Pieces><Pieces>Accept</Pieces><Pieces>Decline</Pieces></Screen>
</XML>"#;

pub(crate) fn offered(session_id: u64, generation: u64, tasks: &[u32]) -> WorldEvent {
    offered_by(77, session_id, generation, tasks)
}

fn offered_by(giver: u32, session_id: u64, generation: u64, tasks: &[u32]) -> WorldEvent {
    let event = TaskAnswer::Offered {
        generation,
        offers: TaskOffers {
            kind: TaskKind::Quest,
            giver,
            tasks: tasks
                .iter()
                .map(|task_id| OfferedTask {
                    task_id: *task_id,
                    duration_seconds: if *task_id == 1001 { 3_725 } else { 0 },
                    duration_code: 2,
                    title: format!("Task {task_id}"),
                    description: format!("<c \"#ff0000\">About</c> {task_id}[2]: %1[1]: %1"),
                    steps: vec![OfferedStep {
                        index: 0,
                        activity_type: 2,
                        target_name: "a synthetic rat".into(),
                        item_list: String::new(),
                        goal: 3,
                        skill_id: 0,
                        spell_id: 0,
                        zone_id: 1,
                        description: "First step".into(),
                    }],
                })
                .collect(),
        },
    };
    WorldEvent::TaskAnswer(Admitted { session_id, event })
}

fn app(answers: bool) -> (App, mpsc::Receiver<ClientCommand>) {
    let (mut app, received) = fixture("TaskSelectWnd", XML, answers);
    app.add_plugins(TaskOfferPlugin);
    giver(&mut app, [0.0; 3]);
    app.update();
    (app, received)
}

/// Puts the NPC the offers come from this far from the player.
fn giver(app: &mut App, away: [f32; 3]) {
    let at = testing::player(7).position;
    let mut spawn = testing::pet(77, 0);
    spawn.position.x = at.x + away[0];
    spawn.position.y = at.y + away[1];
    spawn.position.z = at.z + away[2];
    hear(app, WorldEvent::Spawns(vec![spawn]));
}

/// Lets half a second pass, and the window look for the giver.
fn half_second(app: &mut App) {
    pass(app, 500);
}

/// Lets this many milliseconds pass.
pub(super) fn pass(app: &mut App, milliseconds: u64) {
    app.world_mut()
        .resource_mut::<Time<Real>>()
        .advance_by(std::time::Duration::from_millis(milliseconds));
    app.update();
    app.update();
}

/// An app that draws this window's synthetic screen, with the player admitted
/// in session 5, where tasks take answers or not.
pub(super) fn fixture(
    window: &'static str,
    xml: &str,
    answers: bool,
) -> (App, mpsc::Receiver<ClientCommand>) {
    drawn_fixture(window, xml, "<XML/>", answers)
}

/// As [`fixture`], with these pieces of artwork for the screen to name.
pub(super) fn drawn_fixture(
    window: &'static str,
    xml: &str,
    animations: &str,
    answers: bool,
) -> (App, mpsc::Receiver<ClientCommand>) {
    let mut app = crate::testing::app();
    let (sender, received) = mpsc::sync_channel(8);
    let directory = PathBuf::from("synthetic");
    app.insert_resource(Outbox::new(Some(sender)))
        .insert_resource(crate::skin::UiSkin("synthetic".into()));
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some(directory.clone());
    let library = Library::parse(animations, "<XML/>").unwrap();
    let mut screens = Screens::default();
    let key = (directory, "synthetic".to_owned());
    screens.libraries.insert(key.clone(), None);
    screens
        .screens
        .insert((key, window), Some(library.screen(xml, window).unwrap()));
    app.insert_resource(screens)
        .insert_resource(crate::window_skins::all());
    crate::systems::configure_stages(&mut app);
    app.add_systems(
        Update,
        (items::frames, apply, crate::readouts::show, stand, buttons)
            .chain()
            .in_set(crate::Stage::Present),
    );
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    if answers {
        testing::admit(&mut online, 5, testing::player(7));
    } else {
        testing::news(
            &mut online,
            [WorldEvent::Entered {
                capabilities: Capability::ALL
                    .into_iter()
                    .filter(|capability| *capability != Capability::Tasks)
                    .collect(),
                choices: Vec::new(),
                session_id: 5,
                zone: "fixture".into(),
                player: Box::new(testing::player(7)),
                far_clip: None,
                server: eq_client_core::server_rules::Server::EqEmu,
                zone_id: 0,
            }],
        );
        testing::connect(&mut online, true);
    }
    (app, received)
}

pub(super) fn hear(app: &mut App, event: WorldEvent) {
    testing::news(&mut app.world_mut().resource_mut::<OnlineState>(), [event]);
    for _ in 0..3 {
        app.update();
    }
}

fn is_open(app: &App) -> bool {
    app.world().resource::<Shown>().is_open(WindowId::TaskOffer)
}

fn press(app: &mut App, wanted: Answer) {
    let world = app.world_mut();
    let button = world
        .query::<(Entity, &Answer)>()
        .iter(world)
        .find_map(|(entity, answer)| (*answer == wanted).then_some(entity))
        .unwrap();
    click(app, button);
    app.update();
}

fn rows(app: &mut App) -> Vec<(Entity, Vec<String>, bool)> {
    let world = app.world_mut();
    let mut rows: Vec<_> = world
        .query_filtered::<(Entity, &Children, &BackgroundColor, &ChildOf), With<Row>>()
        .iter(world)
        .map(|(entity, cells, color, parent)| {
            (
                entity,
                cells.to_vec(),
                color.0 != Color::NONE,
                parent.parent(),
            )
        })
        .collect();
    let order = rows
        .first()
        .and_then(|row| world.get::<Children>(row.3))
        .map(|children| children.to_vec())
        .unwrap_or_default();
    rows.sort_by_key(|row| order.iter().position(|child| *child == row.0));
    rows.into_iter()
        .map(|(entity, cells, chosen, _)| {
            let words = cells
                .into_iter()
                .map(|cell| crate::list_cells::words(world, cell))
                .collect();
            (entity, words, chosen)
        })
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

/// What was posted, for the current admission.
pub(super) fn posted(received: &mpsc::Receiver<ClientCommand>) -> Option<TaskCommand> {
    received.try_recv().ok().map(|command| {
        let ClientCommand::Task(command) = command else {
            panic!("expected a task command: {command:?}");
        };
        assert_eq!(command.stamp.session_id, 5);
        command.command
    })
}

#[test]
fn an_offer_opens_on_its_first_task_and_accept_takes_the_chosen_one() {
    let (mut app, received) = app(true);
    assert!(!is_open(&app));
    hear(&mut app, offered(5, 1, &[1000, 1001]));
    assert!(is_open(&app));
    let shown = rows(&mut app);
    assert_eq!(shown[0].1, ["Task 1000", "Medium"]);
    assert_eq!(shown[1].1, ["Task 1001", "01:02:05"]);
    assert_eq!((shown[0].2, shown[1].2), (true, false));
    let zone = crate::task_words::zone(1).unwrap();
    assert_eq!(
        details(&mut app),
        format!("About 1000: First step\n\nThis task begins in {zone}.")
    );

    click(&mut app, shown[1].0);
    app.update();
    assert!(details(&mut app).starts_with("About 1001"));
    assert!(rows(&mut app)[1].2);
    press(&mut app, Answer::Accept);
    assert_eq!(
        posted(&received),
        Some(TaskCommand::Accept {
            generation: 1,
            task_id: 1001
        })
    );
    assert_eq!(posted(&received), None);
    assert!(!is_open(&app));
}

#[test]
fn the_text_takes_the_room_a_taller_and_wider_window_gives() {
    use bevy::ecs::system::RunSystemOnce;
    let (mut app, _received) = app(true);
    hear(&mut app, offered(5, 1, &[1000]));
    let sizes = |app: &mut App| {
        let world = app.world_mut();
        world.run_system_once(reflow::update).unwrap();
        let sized = |world: &World, entity| {
            let node = world.get::<Node>(entity).unwrap();
            let (Val::Px(width), Val::Px(height)) = (node.width, node.height) else {
                panic!("a sized box: {node:?}");
            };
            Vec2::new(width, height)
        };
        let words = world
            .query_filtered::<&ChildOf, With<Details>>()
            .single(world)
            .unwrap()
            .parent();
        let list = world
            .query_filtered::<&ChildOf, With<Row>>()
            .single(world)
            .unwrap()
            .parent();
        (sized(world, words), sized(world, list))
    };
    let before = sizes(&mut app);
    let world = app.world_mut();
    let mut node = world
        .query::<(&WindowId, &mut Node)>()
        .iter_mut(world)
        .find_map(|(id, node)| (*id == WindowId::TaskOffer).then_some(node))
        .unwrap();
    let grown = |side: Val, more: f32| {
        let Val::Px(size) = side else {
            panic!("the window has a size: {side:?}");
        };
        px(size + more)
    };
    node.width = grown(node.width, 100.0);
    node.height = grown(node.height, 60.0);
    let after = sizes(&mut app);
    assert_eq!(after.0 - before.0, Vec2::new(100.0, 60.0));
    // The list keeps the height the skin gives it.
    assert_eq!((after.1 - before.1).y, 0.0);
}

#[test]
fn declining_and_closing_the_window_both_decline_once() {
    let (mut app, received) = app(true);
    let declined = |generation| Some(TaskCommand::DeclineAll { generation });
    hear(&mut app, offered(5, 1, &[1000]));
    press(&mut app, Answer::Decline);
    assert_eq!((posted(&received), posted(&received)), (declined(1), None));
    assert!(!is_open(&app));

    hear(&mut app, offered(5, 2, &[1000]));
    assert!(is_open(&app));
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::TaskOffer);
    app.update();
    app.update();
    assert_eq!((posted(&received), posted(&received)), (declined(2), None));
    assert!(!is_open(&app));
}

#[test]
fn walking_away_from_the_giver_declines_whatever_the_height() {
    let (mut app, received) = app(true);
    hear(&mut app, offered(5, 1, &[1000]));
    giver(&mut app, [60.0, 0.0, 500.0]);
    half_second(&mut app);
    assert!(is_open(&app));
    giver(&mut app, [48.0, 37.0, 0.0]);
    assert!(is_open(&app), "it looks only twice a second");
    half_second(&mut app);
    assert!(!is_open(&app));
    let declined = Some(TaskCommand::DeclineAll { generation: 1 });
    assert_eq!((posted(&received), posted(&received)), (declined, None));
}

#[test]
fn an_offer_in_the_players_own_name_stays_and_one_in_no_name_is_declined() {
    let (mut app, received) = app(true);
    hear(&mut app, offered_by(7, 5, 1, &[1000]));
    half_second(&mut app);
    half_second(&mut app);
    assert!(is_open(&app));
    assert_eq!(posted(&received), None);
    for (giver, generation) in [(0, 2), (78, 3), (0x1_0007, 4)] {
        hear(&mut app, offered_by(giver, 5, generation, &[1000]));
        assert!(is_open(&app));
        half_second(&mut app);
        assert!(!is_open(&app), "{giver}");
        let declined = Some(TaskCommand::DeclineAll { generation });
        assert_eq!((posted(&received), posted(&received)), (declined, None));
    }
}

#[test]
fn a_script_names_each_row() {
    use crate::task_offer::TaskRow;
    use eq_client_script::parse::TaskList;
    let (mut app, _received) = app(true);
    hear(&mut app, offered(5, 1, &[1000, 1001]));
    let named = rows(&mut app)
        .into_iter()
        .map(|(row, ..)| app.world().get::<TaskRow>(row).copied().unwrap());
    let list = TaskList::Offered;
    assert!(named.eq([0, 1].map(|index| TaskRow { list, index })));
}

#[test]
fn the_next_offer_starts_again_and_a_new_admission_closes_without_an_answer() {
    let (mut app, received) = app(true);
    hear(&mut app, offered(5, 1, &[1000, 1001]));
    let second = rows(&mut app)[1].0;
    click(&mut app, second);
    hear(&mut app, offered(5, 2, &[2000, 2001]));
    assert!(rows(&mut app)[0].2);
    assert!(details(&mut app).starts_with("About 2000"));
    testing::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        6,
        testing::player(7),
    );
    app.update();
    assert!(!is_open(&app));
    assert_eq!(posted(&received), None);
}

#[test]
fn where_tasks_take_no_answer_the_offer_is_only_shown() {
    let (mut app, received) = app(false);
    hear(&mut app, offered(5, 1, &[1000]));
    assert!(is_open(&app));
    press(&mut app, Answer::Accept);
    assert!(is_open(&app));
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::TaskOffer);
    app.update();
    app.update();
    assert!(!is_open(&app));
    assert_eq!(posted(&received), None);
}

#[test]
fn a_script_answers_only_the_offer_of_its_admission() {
    let (world, mut queue) = (World::new(), bevy::ecs::world::CommandQueue::default());
    let mut commands = Commands::new(&mut queue, &world);
    let mut online = OnlineState::new(true);
    let (sender, received) = mpsc::sync_channel(4);
    let outbox = Outbox::new(Some(sender));
    testing::admit(&mut online, 5, testing::player(7));
    let accept = TaskRequest::Accept(1000);
    assert!(script_answer(accept, Some(5), &mut commands, &outbox, &mut online).is_err());
    testing::news(&mut online, [offered(5, 3, &[1000])]);
    assert!(script_answer(accept, Some(4), &mut commands, &outbox, &mut online).is_err());
    assert!(
        script_answer(
            TaskRequest::Accept(9),
            Some(5),
            &mut commands,
            &outbox,
            &mut online
        )
        .is_err()
    );
    assert_eq!(posted(&received), None);
    assert_eq!(
        script_answer(accept, Some(5), &mut commands, &outbox, &mut online),
        Ok(())
    );
    assert_eq!(
        posted(&received),
        Some(TaskCommand::Accept {
            generation: 3,
            task_id: 1000
        })
    );
    // One answer ends it.
    assert!(
        script_answer(
            TaskRequest::Decline,
            Some(5),
            &mut commands,
            &outbox,
            &mut online
        )
        .is_err()
    );
}
