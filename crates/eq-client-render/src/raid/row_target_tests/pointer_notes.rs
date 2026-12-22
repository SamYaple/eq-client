//! Production-generated Notes rows through the ordinary script pointer.
use super::*;

struct Notes {
    page: Entity,
    list: Entity,
    row: Entity,
}

fn fixture() -> (App, Notes, mpsc::Receiver<ClientCommand>) {
    let (mut app, synthetic, receiver) = super::fixture(RaidList::Grouped);
    app.world_mut().entity_mut(synthetic).despawn();
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    testing::news(
        &mut online,
        [WorldEvent::Raid(RaidUpdate::Listed(RaidMember {
            name: "Second".into(),
            group: None,
            class: 2,
            level: 10,
            group_leader: false,
        }))],
    );
    let mut actor = testing::pet(9, 0);
    actor.name = "Second".into();
    actor.kind = SpawnKind::Player;
    testing::spawn_entry(&mut online, 9, actor);
    testing::news(
        &mut online,
        [WorldEvent::Raid(RaidUpdate::Leader {
            name: "Friend".into(),
        })],
    );
    assert!(!online.world().leads_raid());
    let page = app
        .world_mut()
        .spawn(Node {
            position_type: PositionType::Absolute,
            left: px(100),
            top: px(100),
            width: px(220),
            height: px(48),
            ..default()
        })
        .id();
    let list = app
        .world_mut()
        .spawn((
            RaidRows::new(RaidList::Notes, vec![30.0, 100.0, 90.0]),
            crate::windows::pointer::TakesWheel,
            Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                overflow: Overflow::scroll_y(),
                ..default()
            },
            ScrollPosition::default(),
            ChildOf(page),
        ))
        .id();
    app.add_systems(
        Update,
        (
            crate::script::world_input.before(crate::windows::pointer::wheel),
            crate::windows::pointer::wheel,
            crate::raid::fill.after(buttons),
            crate::windows::pointer::scroll.after(crate::windows::pointer::wheel),
        ),
    );
    for _ in 0..5 {
        tick(&mut app);
    }
    let row = app
        .world_mut()
        .query::<(Entity, &RaidRow)>()
        .iter(app.world())
        .find_map(|(entity, row)| (row.list == RaidList::Notes && row.index == 0).then_some(entity))
        .unwrap();
    assert!(app.world().get::<crate::skinned::SkinId>(row).is_none());
    assert_eq!(app.world().get::<RaidRow>(row).unwrap().name, "Friend");
    app.world_mut().resource_mut::<Witness>().captures.clear();
    (app, Notes { page, list, row }, receiver)
}

fn execute(app: &mut App, source: &str) -> Phase {
    pointer(app, None);
    app.insert_resource(Script::from_program(
        Program::parse(source, Path::new(".")).unwrap(),
    ));
    for _ in 0..160 {
        tick(app);
    }
    app.world().resource::<RunStatus>().phase()
}

#[test]
fn raid_notes_script_left_and_right_use_real_rows_without_synthetic_ids() {
    for (scale, right) in [(0.75, false), (1.0, false), (1.5, false), (1.0, true)] {
        let (mut app, _, receiver) = fixture();
        app.world_mut().resource_mut::<UiScale>().0 = scale;
        for _ in 0..5 {
            tick(&mut app);
        }
        let command = if right { "right_click" } else { "click" };
        assert_eq!(
            execute(&mut app, &format!("{command}(\"raid_row\", \"notes\", 1)")),
            Phase::Completed
        );
        if right {
            assert!(receiver.try_recv().is_err());
        } else {
            exactly_target(&receiver);
        }
        assert_eq!(
            app.world().resource::<RaidChoice>().0.as_deref(),
            Some("Friend")
        );
        assert!(
            app.world()
                .resource::<Witness>()
                .captures
                .contains(&(!right, !right, right))
        );
    }
}

#[test]
fn raid_notes_selector_never_falls_back_to_another_list_or_missing_row() {
    for list in [RaidList::Grouped, RaidList::Ungrouped, RaidList::Looters] {
        let (mut app, notes, receiver) = fixture();
        app.world_mut().get_mut::<RaidRow>(notes.row).unwrap().list = list;
        // The second Notes row is not a fallback for the first ordinal.
        assert_eq!(
            execute(&mut app, "click(\"raid_row\", \"notes\", 1)"),
            Phase::Failed
        );
        assert!(receiver.try_recv().is_err());
        assert!(app.world().resource::<RaidChoice>().0.is_none());
    }
    let (mut app, notes, receiver) = fixture();
    app.world_mut().entity_mut(notes.row).despawn();
    assert_eq!(
        execute(&mut app, "click(\"raid_row\", \"notes\", 1)"),
        Phase::Failed
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn raid_notes_selector_keeps_hidden_pages_hidden_and_refuses_missing_lists() {
    for command in ["click", "right_click"] {
        for missing in [false, true] {
            let (mut app, notes, receiver) = fixture();
            if missing {
                app.world_mut().entity_mut(notes.list).despawn();
            } else {
                app.world_mut().get_mut::<Node>(notes.page).unwrap().display = Display::None;
            }
            tick(&mut app);
            let source = format!("{command}(\"raid_row\", \"notes\", 1)");
            assert_eq!(execute(&mut app, &source), Phase::Failed);
            assert!(receiver.try_recv().is_err());
            assert!(app.world().resource::<RaidChoice>().0.is_none());
            if !missing {
                assert_eq!(
                    app.world().get::<Node>(notes.page).unwrap().display,
                    Display::None
                );
            }
        }
    }
}

#[test]
fn raid_notes_selector_rejects_stale_session_and_roster_identity() {
    for command in ["click", "right_click"] {
        for session in [false, true] {
            let (mut app, notes, receiver) = fixture();
            let mut row = app.world_mut().get_mut::<RaidRow>(notes.row).unwrap();
            if session {
                row.identity.0 = Some(999);
            } else {
                row.identity.1 += 1;
            }
            let source = format!("{command}(\"raid_row\", \"notes\", 1)");
            assert_eq!(execute(&mut app, &source), Phase::Completed);
            assert!(receiver.try_recv().is_err());
            assert!(app.world().resource::<RaidChoice>().0.is_none());
        }
    }
}

#[test]
fn raid_notes_selector_refuses_out_of_range_and_does_not_make_hover_a_press() {
    for (source, phase) in [
        ("click(\"raid_row\", \"notes\", 3)", Phase::Failed),
        ("hover(\"raid_row\", \"notes\", 1)", Phase::Completed),
    ] {
        let (mut app, _, receiver) = fixture();
        assert_eq!(execute(&mut app, source), phase);
        assert!(receiver.try_recv().is_err());
        assert!(app.world().resource::<RaidChoice>().0.is_none());
    }
}

#[test]
fn raid_notes_script_scrolls_the_real_list_to_the_second_received_member() {
    let (mut app, notes, receiver) = fixture();
    app.world_mut().get_mut::<Node>(notes.page).unwrap().height = px(16);
    for _ in 0..5 {
        tick(&mut app);
    }
    assert_eq!(
        execute(&mut app, "click(\"raid_row\", \"notes\", 2)"),
        Phase::Completed
    );
    assert!(app.world().get::<ScrollPosition>(notes.list).unwrap().y > 0.0);
    assert!(
        matches!(receiver.try_recv(), Ok(ClientCommand::Target(stamped))
        if matches!(stamped.command, TargetCommand::Select { spawn_id: Some(9), .. }))
    );
    assert!(receiver.try_recv().is_err());
    assert_eq!(
        app.world().resource::<RaidChoice>().0.as_deref(),
        Some("Second")
    );
}

#[test]
fn raid_notes_script_safe_lock_discards_instead_of_replaying_a_target() {
    let (mut app, _, receiver) = fixture();
    app.insert_resource(crate::safe_lock::SafeLocked(true));
    assert_eq!(
        execute(&mut app, "click(\"raid_row\", \"notes\", 1)"),
        Phase::Completed
    );
    assert!(receiver.try_recv().is_err());
    app.world_mut()
        .resource_mut::<crate::safe_lock::SafeLocked>()
        .0 = false;
    for _ in 0..5 {
        tick(&mut app);
    }
    assert!(receiver.try_recv().is_err());
}
