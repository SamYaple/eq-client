//! A script's walk across a zone's own teleporter pad, offline.
use super::tests::{pending_walk, walker_mesh};
use super::*;
use crate::online::testing;
use crate::script::{InputMode, Phase, tests::frame_at};
use bevy::prelude::*;
use eq_client_assets::regions::{ZoneLine, ZoneRegions};
use eq_client_core::{LocalPadCrossing, WorldEvent, ZoningAnswer, stamp::Admitted};
use eq_network_game::zoning::ZonePoints;
use std::time::{Duration, Instant};

/// How far the test player's origin is over their feet.
const STAND: f32 = 3.75;
/// Where the pad's zone point puts the player's origin.
const LANDING: Vec3 = Vec3::new(190.0, STAND, 5.0);

/// A floor 60 across about the origin, and another about x 200.
fn two_floors() -> Vec<[[f32; 3]; 3]> {
    let floor = |x: f32| {
        [
            [
                [x - 30.0, 0.0, -30.0],
                [x - 30.0, 0.0, 30.0],
                [x + 30.0, 0.0, 30.0],
            ],
            [
                [x - 30.0, 0.0, -30.0],
                [x + 30.0, 0.0, 30.0],
                [x + 30.0, 0.0, -30.0],
            ],
        ]
    };
    [floor(0.0), floor(200.0)].concat()
}

/// A walk to the far floor in a zone whose line 3, over x 8 to 12, the
/// server's table leads to [`LANDING`] in `zone`; `floor` leaves the
/// destination's height to the walk.
fn walk(zone: (u16, u16), floor: bool) -> App {
    let mut app = pending_walk();
    let landing = eq_client_core::world_position(LANDING.to_array(), 0.0);
    let mut table = 1_u32.to_le_bytes().to_vec();
    table.extend(3_u32.to_le_bytes());
    for field in [landing.y, landing.x, landing.z, 999.0] {
        table.extend(field.to_le_bytes());
    }
    table.extend(54_u16.to_le_bytes());
    table.extend(0_u16.to_le_bytes());
    let points = ZonePoints::decode(&table).unwrap();
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        online.regions = ZoneRegions::test_zone_line_slab(8.0, 12.0, ZoneLine::Reference(3));
        testing::news(
            &mut online,
            [WorldEvent::ZoningAnswer(Admitted {
                session_id: 1,
                event: ZoningAnswer::LineZones {
                    zones: points.zones(),
                    pads: points.pads(zone),
                },
            })],
        );
    }
    let goal = eq_client_core::world_position([210.0, 0.0, 5.0], 0.0);
    app.insert_resource(
        Script::new(vec![Step::WalkPlace {
            destination: if floor {
                PlaceDestination::SameFloor([goal.x, goal.y])
            } else {
                PlaceDestination::Coordinates([goal.x, goal.y, goal.z])
            },
            range: 1.0,
            duration: Duration::from_secs(20),
        }])
        .offline_preview(true)
        .input_mode(InputMode::Background),
    );
    app.insert_resource(crate::Collision(Some(
        CollisionWorld::new(two_floors()).unwrap(),
    )));
    let zone = app
        .world()
        .resource::<OnlineState>()
        .world()
        .zone()
        .to_owned();
    let mut meshes = app.world_mut().resource_mut::<ZoneNavMesh>();
    meshes.hold_for_test(&zone, two_floors());
    meshes.complete_for_test(Some(walker_mesh(&two_floors())));
    app
}

/// Runs frames until the walk heads somewhere past `from`, and says where.
fn heads(app: &mut App, tick: &mut u64) -> Vec3 {
    let began = Instant::now();
    loop {
        frame_at(app, *tick);
        *tick += 1;
        let script = app.world().resource::<Script>();
        assert_eq!(
            script.status().phase(),
            Phase::Running,
            "{:?}",
            script.status().events()
        );
        if let Some(following) = script.following {
            return following.toward;
        }
        assert!(began.elapsed() < Duration::from_secs(30));
        std::thread::yield_now();
    }
}

/// Puts the player's drawn body where the world has them.
fn draw_at(app: &mut App, origin: Vec3) {
    let world = app.world_mut();
    world
        .query_filtered::<&mut Transform, With<crate::Player>>()
        .single_mut(world)
        .unwrap()
        .translation = origin;
}

#[test]
fn a_walk_steps_on_a_pad_and_goes_on_from_where_the_player_arrives() {
    for floor in [false, true] {
        across(floor);
    }
}

fn across(floor: bool) {
    let mut app = walk((54, 0), floor);
    let mut tick = 0;
    let pad = heads(&mut app, &mut tick);
    assert!((8.0..=12.0).contains(&pad.x), "{pad}");
    // The player reaches the pad, and the session lands them.
    let origin = pad + Vec3::Y * STAND;
    let entry = eq_client_core::world_position(origin.to_array(), 256.0);
    let landing = eq_client_core::world_position(LANDING.to_array(), 256.0);
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        testing::place(&mut online, entry);
        let spawn_id = online.world().player().unwrap().spawn_id;
        testing::news(
            &mut online,
            [WorldEvent::LocalPadCrossed(LocalPadCrossing {
                session_id: 1,
                spawn_id,
                revision: 1,
                entry,
                landing,
            })],
        );
        assert_eq!(online.world().player().unwrap().position, landing);
    }
    draw_at(&mut app, LANDING);
    app.world_mut().resource_mut::<Script>().following = None;
    let next = heads(&mut app, &mut tick);
    assert!(next.x > LANDING.x, "{next}");
}

#[test]
fn a_place_only_another_zone_s_line_leads_to_is_refused_before_moving() {
    let mut app = walk((54, 7), true);
    let began = Instant::now();
    for tick in 0.. {
        frame_at(&mut app, tick);
        let script = app.world().resource::<Script>();
        assert!(script.following.is_none());
        if script.status().phase() == Phase::Failed {
            assert_eq!(
                script.status().events().back().unwrap().message,
                "no connected navmesh floor at that x/y"
            );
            return;
        }
        assert!(began.elapsed() < Duration::from_secs(30));
        std::thread::yield_now();
    }
}

#[test]
fn a_line_that_leaves_the_zone_is_no_way_across_it() {
    let mut app = walk((54, 7), false);
    let began = Instant::now();
    for tick in 0.. {
        frame_at(&mut app, tick);
        let script = app.world().resource::<Script>();
        assert!(
            script
                .route
                .as_ref()
                .is_none_or(|route| route.is_searching() || route.partial())
        );
        if script
            .route
            .as_ref()
            .is_some_and(|route| !route.is_searching())
            || script.status().phase() == Phase::Failed
        {
            return;
        }
        assert!(began.elapsed() < Duration::from_secs(30));
        std::thread::yield_now();
    }
}
