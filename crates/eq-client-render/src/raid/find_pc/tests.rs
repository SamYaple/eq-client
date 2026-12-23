use super::*;
use crate::online::testing;
use eq_client_core::{
    GameDialect, WorldEvent,
    chat::ChatTab,
    raid::{RaidMember, RaidUpdate},
};

fn roster() -> OnlineState {
    let mut state = OnlineState::new(true);
    testing::generation(&mut state, GameDialect::Titanium);
    testing::admit(&mut state, 7, testing::player(1));
    let roster = (0..18).map(|slot| {
        let name = match slot {
            0 => "Example".into(),
            1 => "Friend".into(),
            _ => format!("Other{slot}"),
        };
        RaidUpdate::Listed(RaidMember {
            name,
            group: None,
            class: 1,
            level: 30,
            group_leader: false,
        })
    });
    let updates = [
        RaidUpdate::DelegationExpansion {
            enabled: Some(true),
        },
        RaidUpdate::Created {
            leader: "Friend".into(),
        },
    ]
    .into_iter()
    .chain(roster)
    .chain([RaidUpdate::FindPcRank { rank: Some(1) }]);
    testing::news(&mut state, updates.map(WorldEvent::Raid));
    spawn(&mut state, 11, Some(100));
    state
}

fn spawn(state: &mut OnlineState, id: u16, hp: Option<u8>) {
    testing::spawns(
        state,
        vec![eq_client_core::SpawnState {
            name: "Friend".into(),
            kind: SpawnKind::Player,
            hp_percent: hp,
            pet_owner: None,
            ..testing::pet(id, 0)
        }],
    );
}

#[test]
fn find_pc_member_request_requires_the_selected_current_living_incarnation() {
    let mut state = roster();
    let (tx, rx) = std::sync::mpsc::sync_channel(8);
    let outbox = Outbox::new(Some(tx));
    let mut inbox = Inbox::default();
    let selected = RaidChoice(
        Some("Friend".into()),
        Some((Some(7), state.world().raid_revision())),
    );
    let click =
        |inbox: &mut Inbox, state: &OnlineState| inbox.request(state.world(), &selected, &outbox);
    assert!(eligible(state.world()));
    click(&mut inbox, &state);
    inbox.select(state.world(), "Friend");
    spawn(&mut state, 11, Some(100));
    click(&mut inbox, &state);
    assert!(rx.try_recv().is_err());
    assert_eq!(inbox.requested, None);
    inbox.select(state.world(), "Friend");
    click(&mut inbox, &state);
    assert!(matches!(rx.try_recv(), Ok(ClientCommand::Raid(stamped))
        if stamped.command == RaidCommand::FindPc{name:"Friend".into(),spawn_id:11}));
    assert_eq!(inbox.requested.take(), Some(7));
    assert!(inbox.latest.is_none());
    for hp in [Some(0), None] {
        spawn(&mut state, 11, hp);
        inbox.select(state.world(), "Friend");
        click(&mut inbox, &state);
    }
    spawn(&mut state, 11, Some(90));
    spawn(&mut state, 12, Some(80));
    inbox.select(state.world(), "Friend");
    click(&mut inbox, &state);
    assert!(rx.try_recv().is_err());
    assert_eq!(inbox.requested, None);
}

#[test]
fn find_pc_rechecks_effective_rank_and_never_arms_on_queue_failure() {
    let mut state = roster();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    drop(rx);
    let outbox = Outbox::new(Some(tx));
    let mut inbox = Inbox::default();
    inbox.select(state.world(), "Friend");
    let selected = RaidChoice(
        Some("Friend".into()),
        Some((Some(7), state.world().raid_revision())),
    );
    inbox.request(state.world(), &selected, &outbox);
    assert_eq!(inbox.requested, None);
    for update in [
        RaidUpdate::Leadership { ranks: None },
        RaidUpdate::Leader {
            name: "Example".into(),
        },
        RaidUpdate::Removed {
            member: "Other2".into(),
        },
        RaidUpdate::DelegationExpansion { enabled: None },
    ] {
        let mut current = roster();
        assert!(eligible(current.world()));
        testing::news(&mut current, [WorldEvent::Raid(update)]);
        assert!(!eligible(current.world()));
    }
    testing::generation(&mut state, GameDialect::EqMac);
    assert!(!eligible(state.world()));
}

fn path() -> Geometry {
    Geometry::Path {
        destination: Point {
            y: 120.0,
            x: -70.0,
            z: 15.0,
        },
        points: vec![
            Point {
                y: 60.0,
                x: -30.0,
                z: 9.0,
            },
            Point {
                y: 2.0,
                x: -1.0,
                z: 3.0,
            },
        ],
    }
}

#[test]
fn find_pc_preserves_raw_axes_and_received_order_until_the_draw_stage() {
    let Action::Geometry {
        admission,
        destination,
        points,
    } = route(7, path())
    else {
        panic!("expected route")
    };
    assert_eq!(admission, 7);
    assert_eq!(
        destination.map(f32::to_bits),
        [120_f32, -70.0, 15.0].map(f32::to_bits)
    );
    assert_eq!(
        points
            .into_iter()
            .map(|p| p.map(f32::to_bits))
            .collect::<Vec<_>>(),
        [[60_f32, -30.0, 9.0], [2_f32, -1.0, 3.0]].map(|p| p.map(f32::to_bits))
    );
}

#[test]
fn find_pc_end_is_local_and_late_geometry_waits_for_a_new_request() {
    let mut app = App::new();
    crate::find_path::register(&mut app);
    app.insert_resource(roster())
        .init_resource::<Inbox>()
        .init_resource::<Guide>()
        .init_resource::<ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .insert_resource(Wording::parse("EQST0002\n0 1\n6779 No route\n"))
        .add_systems(
            Update,
            (
                forward.before(PresentationSet),
                reflect.after(PresentationSet),
            ),
        );
    let deliver = |app: &mut App, session_id, event| {
        app.world_mut()
            .resource_mut::<Inbox>()
            .received(Admitted { session_id, event });
        app.update();
    };
    let request = |app: &mut App| {
        app.world_mut().resource_mut::<Inbox>().requested = Some(7);
        app.update();
    };
    let active = |app: &App| app.world().resource::<Guide>().active();
    let lines = |app: &App| {
        app.world()
            .resource::<ChatState>()
            .history
            .lines(ChatTab::System)
            .len()
    };
    deliver(&mut app, 7, path());
    assert!(!active(&app));
    request(&mut app);
    assert!(active(&app));
    deliver(&mut app, 7, path());
    assert!(app.world().resource::<Status>().active(7));
    deliver(&mut app, 8, Geometry::NoPath);
    assert!(active(&app));
    app.world_mut()
        .resource_scope(|world, mut guide: Mut<Guide>| {
            guide.end(&mut world.resource_mut::<ChatState>());
        });
    app.update();
    assert!(app.world().resource::<Status>().locally_ended(7));
    deliver(&mut app, 7, path());
    assert!(!active(&app));
    assert_eq!(lines(&app), 0);
    request(&mut app);
    deliver(&mut app, 7, Geometry::Unknown);
    assert!(!active(&app));
    assert_eq!(lines(&app), 0);
    request(&mut app);
    deliver(&mut app, 7, Geometry::NoPath);
    assert!(!active(&app));
    assert_eq!(lines(&app), 1);
    deliver(&mut app, 7, path());
    assert!(active(&app));
    testing::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        8,
        testing::player(1),
    );
    deliver(&mut app, 7, path());
    assert!(!active(&app));
}
