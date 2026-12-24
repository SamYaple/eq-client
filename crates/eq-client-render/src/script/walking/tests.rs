//! Offline production script entry, with no OS input or network connection.
use super::*;
use crate::online::testing;
use crate::script::{
    FORWARD, Phase, RunStatus,
    tests::{background, frame_at},
};
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use eq_client_core::ZoningAnswer;
use eq_client_core::{stamp::Admitted, targets::TargetAnswer};
use std::time::{Duration, Instant};

pub(in crate::script) fn floor() -> Vec<[[f32; 3]; 3]> {
    vec![
        [[-30.0, 0.0, -30.0], [-30.0, 0.0, 30.0], [30.0, 0.0, 30.0]],
        [[-30.0, 0.0, -30.0], [30.0, 0.0, 30.0], [30.0, 0.0, -30.0]],
    ]
}

#[test]
fn an_unsupported_coordinate_refuses_before_off_mesh_fallback_can_move() {
    let mut app = pending_walk();
    app.insert_resource(
        Script::new(vec![Step::WalkPlace {
            destination: PlaceDestination::Coordinates([0.0, -40.0, 0.0]),
            range: 3.0,
            duration: Duration::from_secs(20),
        }])
        .offline_preview(true),
    );
    let mesh = NavMesh::build(
        &floor(),
        &eq_client_core::movement::navmesh::Settings::walker(6.0),
        1,
        &AtomicBool::new(false),
    )
    .unwrap()
    .0;
    app.world_mut()
        .resource_mut::<ZoneNavMesh>()
        .complete_for_test(Some(mesh));
    let began = Instant::now();
    for ms in 0.. {
        frame_at(&mut app, ms);
        let script = app.world().resource::<Script>();
        assert!(!script.acts.contains(&FORWARD));
        assert!(script.route.is_none());
        if script.status().phase() == Phase::Failed {
            assert_eq!(
                script.status().events().back().unwrap().message,
                "walk destination has no supported floor at the requested height"
            );
            break;
        }
        assert!(began.elapsed() < Duration::from_secs(30));
        std::thread::yield_now();
    }
}

#[test]
fn a_supported_coordinate_still_walks_when_the_mesh_goal_needs_grid_fallback() {
    let mut app = pending_walk();
    let from = Vec3::new(-10.0, 3.75, 0.0);
    let world = app.world_mut();
    world
        .query_filtered::<&mut Transform, With<crate::Player>>()
        .single_mut(world)
        .unwrap()
        .translation = from;
    testing::place(
        &mut world.resource_mut::<OnlineState>(),
        eq_client_core::world_position(from.to_array(), 0.0),
    );
    app.insert_resource(
        Script::new(vec![Step::WalkPlace {
            destination: PlaceDestination::Coordinates([0.0, 20.0, 0.0]),
            range: 1.0,
            duration: Duration::from_secs(20),
        }])
        .offline_preview(true),
    );
    let left = vec![
        [[-30.0, 0.0, -30.0], [-30.0, 0.0, 30.0], [0.0, 0.0, 30.0]],
        [[-30.0, 0.0, -30.0], [0.0, 0.0, 30.0], [0.0, 0.0, -30.0]],
    ];
    let mesh = NavMesh::build(
        &left,
        &eq_client_core::movement::navmesh::Settings::walker(6.0),
        1,
        &AtomicBool::new(false),
    )
    .unwrap()
    .0;
    assert!(mesh.locate(Vec3::new(-10.0, 0.0, 0.0)).is_some());
    assert!(mesh.locate(Vec3::new(20.0, 0.0, 0.0)).is_none());
    app.world_mut()
        .resource_mut::<ZoneNavMesh>()
        .complete_for_test(Some(mesh));
    let began = Instant::now();
    for ms in 0.. {
        frame_at(&mut app, ms);
        let script = app.world().resource::<Script>();
        assert_eq!(script.status().phase(), Phase::Running);
        if script.acts.contains(&FORWARD) {
            assert!(
                script
                    .status()
                    .events()
                    .iter()
                    .any(|e| e.message == "Walk fell back to grid search: OffMesh")
            );
            break;
        }
        assert!(began.elapsed() < Duration::from_secs(30));
        std::thread::yield_now();
    }
}

#[test]
fn a_mesh_walk_replans_when_its_closed_passage_first_becomes_available() {
    use eq_client_core::doors::{Door, DoorUpdate};
    use eq_client_core::movement::CollisionMesh;
    let mut app = place_walk(true);
    let (sender, receiver) = std::sync::mpsc::sync_channel(4);
    app.insert_resource(crate::outbox::Outbox::new(Some(sender)));
    let mesh = NavMesh::build(
        &floor(),
        &eq_client_core::movement::navmesh::Settings::walker(6.0),
        1,
        &AtomicBool::new(false),
    )
    .unwrap()
    .0;
    app.world_mut()
        .resource_mut::<ZoneNavMesh>()
        .complete_for_test(Some(mesh));
    let began = Instant::now();
    let mut tick = 0;
    loop {
        frame_at(&mut app, tick);
        tick += 1;
        if app.world().resource::<Script>().acts.contains(&FORWARD) {
            break;
        }
        assert!(began.elapsed() < Duration::from_secs(30));
        std::thread::yield_now();
    }
    let door = Door {
        id: 26,
        model: "TEST_DOOR".into(),
        position: eq_client_core::world_position([-3., 0., 0.], 0.),
        incline: 0,
        size: 100,
        open_type: 15,
        state_at_spawn: 0,
        invert_state: 0,
        parameter: 0,
        action: None,
    };
    let leaf = Arc::new(
        CollisionMesh::new(vec![
            [[-3., 0., -30.], [-3., 8., 30.], [-3., 0., 30.]],
            [[-3., 0., -30.], [-3., 8., -30.], [-3., 8., 30.]],
        ])
        .unwrap(),
    );
    testing::doors(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        &DoorUpdate::Spawn(vec![door]),
        Instant::now(),
    );
    app.world_mut()
        .resource_mut::<crate::Collision>()
        .0
        .as_mut()
        .unwrap()
        .set_door_obstacles(vec![(26, Arc::clone(&leaf))]);
    frame_at(&mut app, tick);
    let script = app.world().resource::<Script>();
    assert!(script.route.as_ref().unwrap().is_searching());
    assert!(!script.acts.contains(&FORWARD));
    for ms in tick + 1.. {
        frame_at(&mut app, ms);
        let script = app.world().resource::<Script>();
        if script
            .door_wait
            .is_some_and(|wait| wait.id == 26 && wait.asked.is_some())
        {
            break;
        }
        assert!(
            began.elapsed() < Duration::from_secs(10),
            "missing door request: {:?}",
            script.status().events()
        );
        std::thread::yield_now();
    }
    let eq_client_core::ClientCommand::Door(eq_client_core::stamp::Stamped {
        stamp: eq_client_core::stamp::Stamp { session_id: 1, .. },
        command:
            eq_client_core::doors::DoorCommand::Click {
                door_id: 26,
                point: Some(point),
            },
    }) = receiver.try_recv().unwrap()
    else {
        panic!("the walk clicks the door's leaf");
    };
    // On the leaf itself, which lies along x -3.
    let clicked = eq_client_core::render_position(point);
    assert!((clicked[0] + 3.0).abs() < 1e-3, "{clicked:?}");
    assert!(receiver.try_recv().is_err());
}

/// The walker's mesh over `triangles`.
pub(super) fn walker_mesh(triangles: &[[[f32; 3]; 3]]) -> NavMesh {
    NavMesh::build(
        triangles,
        &eq_client_core::movement::navmesh::Settings::walker(6.0),
        1,
        &AtomicBool::new(false),
    )
    .unwrap()
    .0
}

pub(in crate::script) fn pending_walk() -> App {
    place_walk(true)
}

pub(super) fn place_walk(mesh_pending: bool) -> App {
    let (mut app, _) = background(Vec::new());
    let body = PlayerBody {
        feet_offset: 3.75,
        height: 6.677_319_5,
        size: 6.0,
    };
    app.insert_resource(crate::Collision(Some(
        CollisionWorld::new(floor()).unwrap(),
    )));
    app.world_mut()
        .spawn((crate::Player, body, Transform::from_xyz(0.0, 3.75, 0.0)));
    let zone = {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        let mut player = testing::player(7);
        // This driver has no physical turn system. Start facing its negative-Y walk.
        player.position = eq_client_core::world_position([0.0, 3.75, 0.0], 256.0);
        testing::admit(&mut online, 1, player);
        assert!(online.world().target().selected.is_none());
        online.world().zone().to_owned()
    };
    crate::zone_navmesh::install(&mut app, mesh_pending);
    if mesh_pending {
        hold_mesh(&mut app, &zone);
    }
    app.insert_resource(
        Script::new(vec![Step::WalkPlace {
            destination: PlaceDestination::Coordinates([0.0, -20.0, 0.0]),
            range: 1.0,
            duration: Duration::from_secs(20),
        }])
        .offline_preview(true),
    );
    app
}

pub(super) fn authored_camera(app: &mut App) -> Entity {
    app.world_mut()
        .run_system_once(|mut commands: Commands| {
            crate::camera::spawn_camera(
                &mut commands,
                Transform::from_xyz(0., 3.75, 0.),
                30.,
                crate::ProjectionStyle::Perspective,
            );
        })
        .unwrap();
    let world = app.world_mut();
    let entity = world
        .query_filtered::<Entity, With<crate::OrbitCamera>>()
        .single(world)
        .unwrap();
    world.get_mut::<crate::OrbitCamera>(entity).unwrap().yaw = 0.83;
    entity
}

#[test]
fn grid_and_navmesh_walk_entry_publish_guidance_without_writing_camera_yaw() {
    for mesh in [false, true] {
        let mut app = place_walk(mesh);
        let camera = authored_camera(&mut app);
        let origin = [0.0, 3.75, 0.0];
        testing::place(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            eq_client_core::world_position(origin, 0.0),
        );
        frame_at(&mut app, 0);
        if mesh {
            let ready = NavMesh::build(
                &floor(),
                &eq_client_core::movement::navmesh::Settings::walker(6.),
                1,
                &AtomicBool::new(false),
            )
            .unwrap()
            .0;
            app.world_mut()
                .resource_mut::<ZoneNavMesh>()
                .complete_for_test(Some(ready));
        }
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut ms = 50;
        loop {
            frame_at(&mut app, ms);
            assert!(
                Instant::now() < deadline,
                "normal route did not publish guidance"
            );
            let script = app.world().resource::<Script>();
            assert_eq!(script.status().phase(), Phase::Running);
            if let Some(goal) = script.guidance {
                assert!((goal.rem_euclid(512.) - 256.).abs() < 0.001);
                assert!(!script.acts.contains(&FORWARD));
                // Supply the reached heading as the physical turn owner would.
                testing::place(
                    &mut app.world_mut().resource_mut::<OnlineState>(),
                    eq_client_core::world_position(origin, goal),
                );
                frame_at(&mut app, ms + 1);
                assert_eq!(app.world().resource::<Script>().acts(), &[FORWARD]);
                assert!(
                    (app.world().get::<crate::OrbitCamera>(camera).unwrap().yaw - 0.83).abs()
                        < 1e-5
                );
                break;
            }
            ms += 1;
            std::thread::yield_now();
        }
    }
}

#[test]
fn explicit_camera_only_face_keeps_its_existing_instant_view_semantics() {
    let mut app = place_walk(false);
    let camera = authored_camera(&mut app);
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        let mut target = testing::pet(9, 0);
        target.position = eq_client_core::world_position([20., 3.75, 0.], 0.);
        testing::spawn_entry(&mut online, 9, target);
        online.select_target(Some(9));
        let request_id = online.world().next_target_request() - 1;
        testing::news(
            &mut online,
            [eq_client_core::WorldEvent::TargetAnswer(Admitted {
                session_id: 1,
                event: TargetAnswer::Changed {
                    request_id,
                    state: eq_network_game::targets::TargetState {
                        revision: 1,
                        spawn_id: Some(9),
                        available: true,
                    },
                },
            })],
        );
    }
    app.insert_resource(Script::new(vec![Step::Face]));
    frame_at(&mut app, 0);
    let script = app.world().resource::<Script>();
    assert!(script.guidance().is_none());
    assert!((app.world().get::<crate::OrbitCamera>(camera).unwrap().yaw - 0.83).abs() > 0.1);
    let world = app.world_mut();
    let player = world
        .query_filtered::<&Transform, With<crate::Player>>()
        .single(world)
        .unwrap();
    assert!(player.rotation.angle_between(Quat::IDENTITY) < 0.001);
}

#[test]
fn a_place_walk_waits_for_the_current_build_then_plans_without_a_target() {
    let mut app = pending_walk();
    for ms in [0, 50, 100, 500] {
        frame_at(&mut app, ms);
        let script = app.world().resource::<Script>();
        assert_eq!(script.status().phase(), Phase::Running);
        assert!(script.route.is_none());
        assert!(!script.acts.contains(&FORWARD));
        assert_eq!(
            script.walk_waiting,
            Some("current-zone navigation mesh is building")
        );
    }
    let mesh = NavMesh::build(
        &floor(),
        &eq_client_core::movement::navmesh::Settings::walker(6.0),
        1,
        &AtomicBool::new(false),
    )
    .unwrap()
    .0;
    app.world_mut()
        .resource_mut::<ZoneNavMesh>()
        .complete_for_test(Some(mesh));
    let start = Instant::now();
    let mut ms = 550;
    loop {
        frame_at(&mut app, ms);
        let script = app.world().resource::<Script>();
        assert_eq!(script.status().phase(), Phase::Running);
        if script.route.is_some() {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(30));
        ms += 1;
        std::thread::yield_now();
    }
    assert!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .target()
            .selected
            .is_none()
    );
    assert!(app.world().resource::<Script>().place.is_some());
}

#[test]
fn a_pending_walk_cannot_reuse_a_route_after_an_admission_change() {
    let mut app = pending_walk();
    frame_at(&mut app, 0);
    testing::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        2,
        testing::player(7),
    );
    frame_at(&mut app, 50);
    let script = app.world().resource::<Script>();
    assert_eq!(script.status().phase(), Phase::Failed);
    assert!(script.route.is_none());
    assert!(!script.acts.contains(&FORWARD));
}

#[test]
fn a_failed_current_zone_build_does_not_silently_start_grid_search() {
    let mut app = pending_walk();
    frame_at(&mut app, 0);
    app.world_mut()
        .resource_mut::<ZoneNavMesh>()
        .complete_for_test(None);
    let start = Instant::now();
    let mut ms = 50;
    while app.world().resource::<Script>().status().phase() != Phase::Failed {
        frame_at(&mut app, ms);
        assert!(start.elapsed() < Duration::from_secs(30));
        ms += 1;
        std::thread::yield_now();
    }
    assert!(app.world().resource::<Script>().route.is_none());
}

#[test]
fn place_completion_needs_the_requested_floor_and_reports_partial_or_timeout() {
    let goal = Vec3::new(0.0, 8.0, 0.0);
    assert_eq!(end(Vec3::ZERO, goal, 1.0, false, false), Ok(false));
    assert!(end(Vec3::ZERO, goal, 1.0, true, false).is_err());
    assert!(end(Vec3::ZERO, goal, 1.0, false, true).is_err());
    assert_eq!(end(goal, goal, 1.0, true, true), Ok(true));
}

#[test]
fn exit_selection_skips_an_unreachable_nearby_floor() {
    let world = CollisionWorld::new(floor()).unwrap();
    let stop = AtomicBool::new(false);
    let goal = choose_exit(
        vec![[0.0, 8.0, 0.0], [12.0, 0.0, 0.0]],
        &world,
        None,
        Vec3::ZERO,
        (6.0, None),
        1.0,
        &[],
        &Arc::default(),
        Ledges::default(),
        None,
        &stop,
    )
    .unwrap();
    assert_eq!(goal, Vec3::new(12.0, 0.0, 0.0));
    stop.store(true, Ordering::Relaxed);
    assert!(
        choose_exit(
            vec![[12.0, 0.0, 0.0]],
            &world,
            None,
            Vec3::ZERO,
            (6.0, None),
            1.0,
            &[],
            &Arc::default(),
            Ledges::default(),
            None,
            &stop
        )
        .is_err()
    );
}

#[test]
fn a_line_over_one_long_floor_is_entered_near_its_edge() {
    // As beyond the edge of an outdoor zone: the floor's middle is far off.
    let [near, far] = [-20.0, 400.0];
    let floor = [
        [[near, 0.0, -20.0], [near, 0.0, 20.0], [far, 0.0, 20.0]],
        [[near, 0.0, -20.0], [far, 0.0, 20.0], [far, 0.0, -20.0]],
    ];
    let line = ZoneLine::Reference(3);
    let regions = ZoneRegions::test_zone_line_slab(30.0, 1000.0, line);
    let mesh = walker_mesh(&floor);
    let body = PlayerBody {
        size: 6.0,
        height: 6.677_319_5,
        feet_offset: 3.75,
    };
    let points = mesh_points(Some(&mesh), &regions, body, |at| at == line);
    assert!(points.iter().all(|at| at[0] >= 30.0));
    let nearest = points.iter().map(|at| at[0]).fold(f32::MAX, f32::min);
    assert!(nearest < 80.0, "{nearest}");
    assert_eq!(mesh_points(None, &regions, body, |_| true).len(), 0);
}

#[test]
fn zone_selection_resolves_received_references_and_preserves_absolute_and_explicit_exits() {
    use PlaceDestination::{ExitReference, ExitZone};
    let zones = [(3, 54), (54, 61)].into_iter().collect();
    assert!(matches_exit(ExitZone(54), ZoneLine::Reference(3), &zones));
    assert!(!matches_exit(ExitZone(54), ZoneLine::Reference(54), &zones));
    assert!(!matches_exit(
        ExitZone(54),
        ZoneLine::Reference(3),
        &std::collections::BTreeMap::new()
    ));
    assert!(matches_exit(
        ExitReference(3),
        ZoneLine::Reference(3),
        &std::collections::BTreeMap::new()
    ));
    assert!(matches_exit(
        ExitZone(54),
        ZoneLine::Absolute {
            zone_id: 54,
            position: [700., 800., 900.],
            heading: 999.
        },
        &std::collections::BTreeMap::new()
    ));
}

fn exit_app(destination: PlaceDestination, mapped: bool) -> App {
    exit_app_with(destination, mapped, [8.0, 12.0])
}

/// The same with a zone line between those two places on the X axis.
pub(in crate::script) fn exit_app_with(
    destination: PlaceDestination,
    mapped: bool,
    line: [f32; 2],
) -> App {
    let mut app = pending_walk();
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        online.regions = eq_client_assets::regions::ZoneRegions::test_zone_line_slab(
            line[0],
            line[1],
            ZoneLine::Reference(3),
        );
        if mapped {
            testing::news(
                &mut online,
                [eq_client_core::WorldEvent::ZoningAnswer(Admitted {
                    session_id: 1,
                    event: ZoningAnswer::LineZones {
                        pads: eq_network_game::zoning::PadLines::default(),
                        zones: [(3, 54)].into_iter().collect(),
                    },
                })],
            );
        }
    }
    app.insert_resource(
        Script::new(vec![Step::WalkPlace {
            destination,
            range: 1.,
            duration: Duration::from_secs(20),
        }])
        .offline_preview(true),
    );
    floor_mesh(&mut app);
    app
}

/// Begins a mesh for `zone` that waits for the test to finish it.
pub(super) fn hold_mesh(app: &mut App, zone: &str) {
    // Use the same header-dependent settings as production refresh so it
    // does not replace our deliberately pending task on the first frame.
    let viewer = app.world().resource::<crate::ViewerSettings>();
    let settings = crate::zone_navmesh::settings(
        viewer.0.installed_client,
        eq_client_assets::scale::ZoneScale {
            classic_reduced: false,
        },
    );
    // The helper accepts a production-shaped input without executing a bake.
    let mut mesh = app.world_mut().resource_mut::<ZoneNavMesh>();
    mesh.hold_for_test(zone, floor());
    mesh.set_test_settings(settings);
}

/// Finishes the held mesh with the floor's.
pub(super) fn floor_mesh(app: &mut App) {
    let mesh = NavMesh::build(
        &floor(),
        &eq_client_core::movement::navmesh::Settings::walker(6.0),
        1,
        &AtomicBool::new(false),
    )
    .unwrap()
    .0;
    app.world_mut()
        .resource_mut::<ZoneNavMesh>()
        .complete_for_test(Some(mesh));
}

fn finish_lookup(app: &mut App, failed: bool) {
    let start = Instant::now();
    let first =
        u64::try_from(app.world().resource::<Time<Real>>().elapsed().as_millis()).unwrap() + 1;
    for ms in first.. {
        frame_at(app, ms);
        let script = app.world().resource::<Script>();
        if failed {
            if script.status().phase() == Phase::Failed {
                assert!(!script.acts.contains(&FORWARD));
                assert!(script.place.is_none());
                return;
            }
        } else {
            assert_eq!(
                script.status().phase(),
                Phase::Running,
                "{:?}",
                script.status().events().back()
            );
            if let Some(place) = &script.place {
                assert!((8.0..=12.0).contains(&place.feet.x));
                assert!(place.feet.y.abs() < 0.01);
                assert!(script.route.is_some());
                assert!(
                    app.world()
                        .resource::<OnlineState>()
                        .world()
                        .target()
                        .selected
                        .is_none()
                );
                return;
            }
        }
        assert!(start.elapsed() < Duration::from_secs(30));
        std::thread::yield_now();
    }
}

#[test]
fn a_zone_exit_uses_local_authored_floor_then_replans_on_map_invalidation() {
    let mut app = exit_app(PlaceDestination::ExitZone(54), true);
    finish_lookup(&mut app, false);
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::ZoningAnswer(Admitted {
            session_id: 1,
            event: ZoningAnswer::LineZones {
                pads: eq_network_game::zoning::PadLines::default(),
                zones: std::collections::BTreeMap::new(),
            },
        })],
    );
    finish_lookup(&mut app, true);
}

/// Puts the player of an exit walk's app at `x` and `z` on the floor.
pub(in crate::script) fn stand_at(app: &mut App, x: f32, z: f32) {
    let at = Vec3::new(x, 3.75, z);
    let world = app.world_mut();
    testing::place(
        &mut world.resource_mut::<OnlineState>(),
        eq_client_core::world_position(at.to_array(), 256.0),
    );
    world
        .query_filtered::<&mut Transform, With<crate::Player>>()
        .single_mut(world)
        .unwrap()
        .translation = at;
}

/// An exit walk with a range of 5 whose player walked on from 7 to 8.5, just in
/// the zone line, and the time in milliseconds.
fn walk_into_the_line() -> (App, u64) {
    let mut app = exit_app(PlaceDestination::ExitReference(3), true);
    if let Step::WalkPlace {
        range, duration, ..
    } = &mut app.world_mut().resource_mut::<Script>().steps[0].step
    {
        *range = 5.0;
        *duration = Duration::from_secs(600);
    }
    finish_lookup(&mut app, false);
    let mut ms = u64::try_from(app.world().resource::<Time<Real>>().elapsed().as_millis()).unwrap();
    // Within its range of the place it heads for, but not in the line.
    stand_at(&mut app, 7.0, 0.0);
    let began = Instant::now();
    while app.world().resource::<Script>().following.is_none() {
        ms += 1;
        frame_at(&mut app, ms);
        std::thread::yield_now();
        let script = app.world().resource::<Script>();
        assert_eq!(script.status().phase(), Phase::Running);
        assert!(began.elapsed() < Duration::from_secs(30));
    }
    stand_at(&mut app, 8.5, 0.0);
    for _ in 0..10 {
        ms += 100;
        frame_at(&mut app, ms);
        let script = app.world().resource::<Script>();
        assert_eq!(script.status().phase(), Phase::Running);
        assert!(!script.acts.contains(&FORWARD));
        assert!(matches!(script.current, Some((Step::WalkPlace { .. }, _))));
    }
    (app, ms)
}

#[test]
fn an_exit_walk_goes_on_into_the_zone_line_and_waits_there_for_the_server() {
    let (mut app, ms) = walk_into_the_line();
    for i in 1..=200 {
        frame_at(&mut app, ms + i * 100);
        if app.world().resource::<Script>().status().phase() != Phase::Running {
            break;
        }
    }
    let script = app.world().resource::<Script>();
    assert_eq!(script.status().phase(), Phase::Failed);
    let end = script.status().events().back().unwrap();
    assert!(
        end.message.contains("did not take the player on"),
        "{end:?}"
    );
}

#[test]
fn an_exit_walk_goes_on_from_just_outside_a_thin_zone_line() {
    let mut app = exit_app_with(PlaceDestination::ExitReference(3), true, [8.0, 8.6]);
    let time = u64::try_from(Duration::from_secs(60).as_millis()).unwrap();
    let ms = |app: &App| {
        u64::try_from(app.world().resource::<Time<Real>>().elapsed().as_millis()).unwrap()
    };
    let began = Instant::now();
    while app.world().resource::<Script>().place.is_none() {
        let next = ms(&app) + 1;
        frame_at(&mut app, next);
        std::thread::yield_now();
        assert!(next < time && began.elapsed() < Duration::from_secs(30));
    }
    let place = app
        .world()
        .resource::<Script>()
        .place
        .as_ref()
        .unwrap()
        .feet;
    assert!((place.x - 8.3).abs() < 0.05, "{place}");
    // Nearer than any route has to come, and still outside.
    stand_at(&mut app, 7.7, place.z);
    let mut led = 0;
    while led < 5 {
        let next = ms(&app) + 1;
        frame_at(&mut app, next);
        std::thread::yield_now();
        let script = app.world().resource::<Script>();
        assert_eq!(
            script.status().phase(),
            Phase::Running,
            "{:?}",
            script.status().events()
        );
        assert!(matches!(script.current, Some((Step::WalkPlace { .. }, _))));
        led += usize::from(script.following.is_some_and(|lead| lead.toward.x > 8.0));
        assert!(began.elapsed() < Duration::from_secs(30));
    }
}

#[test]
fn a_transfer_from_outside_the_zone_line_is_no_exit_walked() {
    let mut app = exit_app(PlaceDestination::ExitReference(3), true);
    finish_lookup(&mut app, false);
    let ms = u64::try_from(app.world().resource::<Time<Real>>().elapsed().as_millis()).unwrap();
    // Summoned on the way.
    let offer = eq_client_core::ZoneOffer {
        zone_id: 12,
        instance_id: 0,
        position: WorldPosition::default(),
        reason: 0,
        to_bind: false,
        solicited: false,
    };
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::ZoneTransfer(offer)],
    );
    frame_at(&mut app, ms + 1);
    let phase = |app: &App| {
        let script = app.world().get_resource::<Script>()?;
        Some((
            script.status().phase(),
            script.status().events().back()?.message.clone(),
        ))
    };
    let offered = phase(&app);
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    testing::news(
        &mut online,
        [eq_client_core::WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 2,
            zone: "otherzone".into(),
            player: Box::new(testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 12,
        }],
    );
    testing::connect(&mut online, true);
    frame_at(&mut app, ms + 2);
    let ends = [offered, phase(&app)];
    let failed = |end: &(Phase, String)| end.0 == Phase::Failed;
    assert!(ends.iter().flatten().any(failed), "{ends:?}");
}

#[test]
fn an_exit_walk_ends_well_in_a_run_for_the_zone_it_leaves() {
    for (more, ends) in [("", Phase::Completed), ("wait(10)\n", Phase::Failed)] {
        let mut app = exit_app(PlaceDestination::ExitReference(3), true);
        app.world_mut().resource_mut::<OnlineState>().enabled = true;
        let source = format!("walk_exit(3, 1, 20000)\n{more}");
        let program = crate::script::Program::parse(&source, std::path::Path::new(".")).unwrap();
        let mut script = Script::from_program(program).offline_preview(true);
        script.progress.expected_world = app.world().resource::<OnlineState>().script_world();
        assert!(script.progress.expected_world.is_some());
        app.insert_resource(script);
        finish_lookup(&mut app, false);
        stand_at(&mut app, 10.0, 0.0);
        let mut ms =
            u64::try_from(app.world().resource::<Time<Real>>().elapsed().as_millis()).unwrap();
        ms += 1;
        frame_at(&mut app, ms);
        let offer = eq_client_core::ZoneOffer {
            zone_id: 12,
            instance_id: 0,
            position: WorldPosition::default(),
            reason: 0,
            to_bind: false,
            solicited: true,
        };
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [eq_client_core::WorldEvent::ZoneTransfer(offer)],
        );
        for _ in 0..5 {
            ms += 1;
            frame_at(&mut app, ms);
        }
        let status = app.world().resource::<RunStatus>();
        assert_eq!(status.phase(), ends, "{more}{:?}", status.events());
        assert_eq!(status.scope_refused, ends == Phase::Failed);
    }
}

#[test]
fn an_exit_walk_into_a_pad_is_done_when_the_player_is_moved() {
    let (mut app, ms) = walk_into_the_line();
    let landing = eq_client_core::world_position([-10.0, 3.75, 0.0], 256.0);
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::SameZoneRelocated(
            eq_client_core::SameZoneRelocation {
                session_id: 1,
                spawn_id: 7,
                position: landing,
            },
        )],
    );
    stand_at(&mut app, -10.0, 0.0);
    frame_at(&mut app, ms + 100);
    frame_at(&mut app, ms + 200);
    let walks = app
        .world()
        .get_resource::<Script>()
        .is_some_and(|script| script.current.is_some());
    assert!(!walks, "it would walk back to the pad");
}

#[test]
fn a_walk_that_begins_in_the_air_starts_from_the_floor_below() {
    let world = CollisionWorld::new(floor()).unwrap();
    let ways = Ways::default();
    let hung = Vec3::new(2.0, 31.0, 3.0);
    let body = PlayerBody {
        feet_offset: 3.75,
        height: 6.0,
        size: 6.0,
    };
    let feet = landing(&world, &ways, hung, body);
    assert!(feet.abs_diff_eq(Vec3::new(2.0, 0.0, 3.0), 0.01), "{feet}");
    assert_eq!(landing(&world, &ways, feet, body), feet);
    let nowhere = Vec3::new(500.0, 31.0, 0.0);
    assert_eq!(landing(&world, &ways, nowhere, body), nowhere);
    // A pad that puts the origin at the height of a platform, over lower ground.
    let lower = floor()
        .into_iter()
        .map(|face| face.map(|[x, y, z]| [x, y - 6.75, z]));
    let world = CollisionWorld::new(floor().into_iter().chain(lower)).unwrap();
    let under = Vec3::new(2.0, -3.75, 3.0);
    let feet = landing(&world, &ways, under, body);
    assert!(feet.abs_diff_eq(Vec3::new(2.0, 0.0, 3.0), 0.01), "{feet}");
}

#[test]
fn a_missing_exit_zone_map_does_not_move_but_explicit_reference_still_works() {
    finish_lookup(&mut exit_app(PlaceDestination::ExitZone(54), false), true);
    finish_lookup(
        &mut exit_app(PlaceDestination::ExitReference(3), false),
        false,
    );
}

fn a_walk_with_body(body: PlayerBody) -> App {
    let mut app = pending_walk();
    let world = app.world_mut();
    *world.query::<&mut PlayerBody>().single_mut(world).unwrap() = body;
    world
        .query_filtered::<&mut Transform, With<crate::Player>>()
        .single_mut(world)
        .unwrap()
        .translation
        .y = body.feet_offset;
    let mut player = testing::player(7);
    player.position = eq_client_core::world_position([0.0, body.feet_offset, 0.0], 256.0);
    testing::admit(&mut world.resource_mut::<OnlineState>(), 1, player);
    app
}

#[test]
fn a_script_refuses_a_body_without_a_fitting_mesh_profile_before_any_movement() {
    let ordinary = PlayerBody {
        size: 6.0,
        height: 6.677_319_5,
        feet_offset: 3.75,
    };
    for body in [
        PlayerBody {
            size: 10.0,
            ..ordinary
        },
        PlayerBody {
            feet_offset: 6.0,
            ..ordinary
        },
    ] {
        let mut app = a_walk_with_body(body);
        let mesh = NavMesh::build(
            &floor(),
            &eq_client_core::movement::navmesh::Settings::walker(6.0),
            1,
            &AtomicBool::new(false),
        )
        .unwrap()
        .0;
        app.world_mut()
            .resource_mut::<ZoneNavMesh>()
            .complete_for_test(Some(mesh));
        let start = Instant::now();
        for ms in 0.. {
            frame_at(&mut app, ms);
            let script = app.world().resource::<Script>();
            assert!(!script.acts.contains(&FORWARD));
            assert!(script.route.is_none());
            if script.status().phase() == Phase::Failed {
                assert_eq!(
                    script.status().events().back().unwrap().message,
                    "no navigation mesh profile fits this body's size and headroom"
                );
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::yield_now();
        }
    }
}

#[test]
fn explicit_grid_only_walk_still_runs_for_a_body_outside_mesh_profiles() {
    let mut app = a_walk_with_body(PlayerBody {
        size: 6.0,
        height: 12.0,
        feet_offset: 3.75,
    });
    // The disabled resource is exactly the production --no-navmesh state;
    // the existing scheduled systems remain, but no mesh task is retained.
    app.insert_resource(ZoneNavMesh::default());
    let start = Instant::now();
    for ms in 0.. {
        frame_at(&mut app, ms);
        let script = app.world().resource::<Script>();
        assert_eq!(script.status().phase(), Phase::Running);
        if script.acts.contains(&FORWARD) {
            assert!(script.route.is_some());
            assert!(script.status().events().iter().any(|event| event.message
                == "Walk uses grid search: navigation meshes are off (--no-navmesh)"));
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(30));
        std::thread::yield_now();
    }
}

#[path = "../tests/walking_movement_input.rs"]
mod movement_input;

#[test]
fn same_floor_follows_a_connected_slope_uphill_and_downhill() {
    let mut slope: Vec<_> = floor()
        .into_iter()
        .map(|triangle| triangle.map(|[x, _, z]| [x, x * 0.4, z]))
        .collect();
    // Near the uphill goal a separate lower deck is closer to our starting
    // elevation. It cannot be reached by walking along the slope.
    slope.extend(
        floor()
            .into_iter()
            .map(|triangle| triangle.map(|[x, _, z]| [15.0 + x * 0.25, -6.0, z * 0.5])),
    );
    let mesh = NavMesh::build(
        &slope,
        &eq_client_core::movement::navmesh::Settings::walker(6.0),
        1,
        &AtomicBool::new(false),
    )
    .unwrap()
    .0;
    let lower = Vec3::new(15.0, -6.0, 0.0);
    let upper = Vec3::new(15.0, 6.0, 0.0);
    assert!(!mesh.connected(mesh.locate(lower).unwrap().0, mesh.locate(upper).unwrap().0));
    for x in [-15.0, 15.0] {
        let from = Vec3::new(-x, -x * 0.4, 0.0);
        let goal = same_floor(
            &mesh,
            from,
            Vec3::new(x, from.y, 0.0),
            &Ways::default(),
            None,
        )
        .unwrap();
        assert!((goal.y - x * 0.4).abs() < 2.0);
    }
}

#[test]
fn same_floor_589_selects_the_current_deck_and_refuses_unsupported_xy() {
    let mut surfaces = floor();
    surfaces.extend(
        floor()
            .into_iter()
            .map(|triangle| triangle.map(|[x, y, z]| [x, y + 24.0, z])),
    );
    let mesh = NavMesh::build(
        &surfaces,
        &eq_client_core::movement::navmesh::Settings::walker(6.0),
        1,
        &AtomicBool::new(false),
    )
    .unwrap()
    .0;
    for y in [0.0, 24.0] {
        let from = Vec3::new(-8.0, y, 0.0);
        let goal = same_floor(
            &mesh,
            from,
            Vec3::new(8.0, 0.0, 0.0),
            &Ways::default(),
            None,
        )
        .unwrap();
        assert!((goal.y - y).abs() < 2.0);
        assert!(same_floor(&mesh, from, Vec3::new(60.0, y, 0.0), &Ways::default(), None).is_err());
    }
}

#[test]
fn crossing_589_drops_an_active_exit_walk_at_transfer_and_never_replays_it() {
    let mut app = exit_app(PlaceDestination::ExitReference(3), true);
    app.world_mut().resource_mut::<OnlineState>().enabled = true;
    let program = crate::script::Program::parse(
        "cross_zone(\"otherzone\",3,1,20000)\nwait(2000)\n",
        std::path::Path::new("."),
    )
    .unwrap();
    app.insert_resource(Script::from_program(program).offline_preview(true));
    finish_lookup(&mut app, false);
    let admission = app
        .world()
        .resource::<OnlineState>()
        .world()
        .session_id()
        .unwrap();
    let ms = u64::try_from(app.world().resource::<Time<Real>>().elapsed().as_millis()).unwrap() + 1;
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    testing::news(
        &mut online,
        [eq_client_core::WorldEvent::ZoneTransfer(
            eq_client_core::ZoneOffer {
                zone_id: 12,
                instance_id: 0,
                position: WorldPosition::default(),
                reason: 0,
                to_bind: false,
                solicited: true,
            },
        )],
    );
    frame_at(&mut app, ms);
    let script = app.world().resource::<Script>();
    assert!(script.route.is_none() && script.place.is_none() && script.current.is_none());
    assert!(!script.acts.contains(&FORWARD));
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    testing::news(
        &mut online,
        [eq_client_core::WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: admission + 1,
            zone: "otherzone".into(),
            player: Box::new(testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 12,
        }],
    );
    testing::connect(&mut online, true);
    for i in 1..5 {
        frame_at(&mut app, ms + i);
    }
    let script = app.world().resource::<Script>();
    assert_eq!(
        script.progress.expected_world.as_ref().unwrap().zone,
        "otherzone"
    );
    assert!(!script.acts.contains(&FORWARD));
    assert!(matches!(script.current, Some((Step::Wait(_), _))));
}

/// Repeat the lookup with the same ready mesh and admission. Keep just the
/// worker's answer pending so the clock can advance by exact amounts.
fn pending_exit(destination: PlaceDestination) -> (App, Arc<AtomicBool>, u64) {
    let mut app = exit_app(destination, true);
    // Anchor Time<Real> at startup before advancing to the exact deadline.
    frame_at(&mut app, 0);
    finish_lookup(&mut app, false);
    let cancelled = Arc::new(AtomicBool::new(false));
    let start = {
        let mut script = app.world_mut().resource_mut::<Script>();
        script.place = None;
        script.route = None;
        script.place_lookup = Some(FindingExit {
            cancelled: Arc::clone(&cancelled),
            task: AsyncComputeTaskPool::get().spawn(std::future::pending()),
        });
        script.current.as_ref().unwrap().1
    };
    let ms = u64::try_from(start.as_millis()).unwrap();
    frame_at(&mut app, ms + 5_000);
    assert_eq!(
        app.world().resource::<Time<Real>>().elapsed(),
        start + Duration::from_secs(5)
    );
    let script = app.world().resource::<Script>();
    assert_eq!(script.status().phase(), Phase::Running);
    assert_eq!(
        script.walk_waiting,
        Some("finding a reachable authored zone line")
    );
    assert!(!script.acts.contains(&FORWARD));
    assert!(!cancelled.load(Ordering::Relaxed));
    (app, cancelled, ms)
}

#[test]
fn a_zone_line_search_stops_and_cancels_at_the_walk_deadline() {
    for exit in [
        PlaceDestination::ExitZone(54),
        PlaceDestination::ExitReference(3),
    ] {
        let (mut app, cancelled, ms) = pending_exit(exit);
        frame_at(&mut app, ms + 19_999);
        assert!(!cancelled.load(Ordering::Relaxed));
        frame_at(&mut app, ms + 20_000);
        let script = app.world().resource::<Script>();
        assert_eq!(script.status().phase(), Phase::Failed);
        assert!(cancelled.load(Ordering::Relaxed));
        assert!(script.place_lookup.is_none() && script.route.is_none() && script.place.is_none());
        assert!(!script.acts.contains(&FORWARD));
        let end = script.status().events().back().unwrap();
        assert!(
            end.message.contains("ran out of time") && end.message.contains("zone line"),
            "{end:?}"
        );
    }
}

#[test]
fn finding_the_line_spends_part_of_the_same_walk_time() {
    let (mut app, _, ms) = pending_exit(PlaceDestination::ExitZone(54));
    frame_at(&mut app, ms + 10_000);
    // Let the normal lookup supply the answer, still well within the limit.
    app.world_mut().resource_mut::<Script>().place_lookup = None;
    finish_lookup(&mut app, false);
    let script = app.world().resource::<Script>();
    assert_eq!(
        script.current.as_ref().unwrap().1,
        Duration::from_millis(ms)
    );
    assert!(script.walk_held.is_none());
}

#[test]
fn waiting_for_the_mesh_still_has_its_own_five_minutes() {
    let mut app = pending_walk();
    frame_at(&mut app, 0);
    frame_at(&mut app, 1);
    let since = app.world().resource::<Script>().walk_held.unwrap();
    let until = u64::try_from(since.as_millis()).unwrap() + 300_000;
    frame_at(&mut app, until - 1);
    assert_eq!(
        app.world().resource::<Script>().status().phase(),
        Phase::Running
    );
    frame_at(&mut app, until);
    let script = app.world().resource::<Script>();
    assert_eq!(script.status().phase(), Phase::Failed);
    assert!(
        script
            .status()
            .events()
            .back()
            .unwrap()
            .message
            .contains("mesh")
    );
}

#[test]
fn a_zone_line_answer_first_seen_at_the_deadline_cannot_start_the_walk() {
    let (mut app, _, ms) = pending_exit(PlaceDestination::ExitZone(54));
    let answer = AsyncComputeTaskPool::get().spawn(async { Ok(Vec3::new(10.0, 0.0, 0.0)) });
    let start = Instant::now();
    while !answer.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(30));
        std::thread::yield_now();
    }
    app.world_mut()
        .resource_mut::<Script>()
        .place_lookup
        .as_mut()
        .unwrap()
        .task = answer;
    frame_at(&mut app, ms + 20_000);
    let script = app.world().resource::<Script>();
    assert_eq!(script.status().phase(), Phase::Failed);
    assert!(script.route.is_none() && script.place.is_none());
    assert!(!script.acts.contains(&FORWARD));
    let end = script.status().events().back().unwrap();
    assert!(
        end.message.contains("ran out of time") && end.message.contains("zone line"),
        "{end:?}"
    );
}

#[test]
fn exit_selection_prices_the_walk_before_limiting_nearby_choices() {
    // Two arms of a floor connected only at their far ends. The closest four
    // points on the zone line are across the gap. All five are reachable.
    let strip = |a, b, c, d| {
        [
            [[a, 0., c], [a, 0., d], [b, 0., d]],
            [[a, 0., c], [b, 0., d], [b, 0., c]],
        ]
    };
    let floor = [
        strip(-20., -5., -40., 30.),
        strip(5., 20., -40., 30.),
        strip(-20., 20., 30., 45.),
    ]
    .concat();
    let world = CollisionWorld::new(floor.clone()).unwrap();
    let mesh = Arc::new(walker_mesh(&floor));
    let from = Vec3::new(-11., 0., 0.);
    let road = Vec3::new(-11., 0., -30.);
    let across = [11., 0., 0.];
    let choose = |points| {
        choose_exit(
            points,
            &world,
            Some(Arc::clone(&mesh)),
            from,
            (6., None),
            1.,
            &[],
            &Arc::default(),
            Ledges::default(),
            None,
            &AtomicBool::new(false),
        )
        .unwrap()
    };
    assert_eq!(choose(vec![across]), Vec3::from_array(across));
    let mut choices = vec![
        across,
        [11., 0., 1.],
        [11., 0., 2.],
        [11., 0., 3.],
        road.to_array(),
    ];
    for &goal in &choices {
        let on = |feet| mesh.island_of(mesh.locate(feet).unwrap().0);
        assert_eq!(on(Vec3::from_array(goal)), on(from));
    }
    assert_eq!(choose(choices.clone()), road);
    choices.reverse();
    assert_eq!(choose(choices), road);
}

/// Give the exit search back its actual result only when the test asks.
pub(in crate::script) fn hold_exit_answer(
    app: &mut App,
) -> impl FnOnce(&mut App) -> Arc<AtomicBool> + use<> {
    let mut script = app.world_mut().resource_mut::<Script>();
    let feet = script.place.take().unwrap().feet;
    script.route = None;
    let cancelled = Arc::new(AtomicBool::new(false));
    script.place_lookup = Some(FindingExit {
        cancelled: Arc::clone(&cancelled),
        task: AsyncComputeTaskPool::get().spawn(std::future::pending()),
    });
    move |app| {
        let mut script = app.world_mut().resource_mut::<Script>();
        let answer = AsyncComputeTaskPool::get().spawn(async move { Ok(feet) });
        let start = Instant::now();
        while !answer.is_finished() {
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::yield_now();
        }
        script.place_lookup.as_mut().unwrap().task = answer;
        assert!(!cancelled.load(Ordering::Relaxed));
        cancelled
    }
}
