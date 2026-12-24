//! Walks over a gap, as the client's own frames press for them.
use super::tests::{place_walk, walker_mesh};
use super::*;
use crate::keys::Act;
use crate::online::testing;
use crate::script::tests::frame_at;
use bevy::prelude::*;
use std::time::{Duration, Instant};

type Triangles = Vec<[[f32; 3]; 3]>;

/// Where the gap begins and ends along x; the walk goes down x.
const GAP: [f32; 2] = [-10.0, -20.0];

/// Two floors with a gap between them, `deep` down in it a floor that nothing
/// leads out of, and a wall along their side at z `beside`.
fn ground(deep: f32, beside: f32) -> Triangles {
    let floor = |y: f32, a: f32, b: f32| {
        [
            [[a, y, beside], [a, y, 30.0], [b, y, 30.0]],
            [[a, y, beside], [b, y, 30.0], [b, y, beside]],
        ]
    };
    let upright = |a: [f32; 2], b: [f32; 2], low: f32, top: f32| {
        let ([ax, az], [bx, bz]) = (a, b);
        [
            [[ax, low, az], [bx, low, bz], [bx, top, bz]],
            [[ax, low, az], [bx, top, bz], [ax, top, az]],
        ]
    };
    let [brink, far] = GAP;
    [
        floor(0.0, brink, 20.0),
        floor(0.0, -60.0, far),
        floor(-deep, far, brink),
        upright([brink, 30.0], [brink, beside], -deep, 0.0),
        upright([far, beside], [far, 30.0], -deep, 0.0),
        upright([20.0, beside], [-60.0, beside], -deep, 12.0),
    ]
    .concat()
}

/// A walk from one floor to the other, once it is planned: the player is put at
/// each place it asks for. Where they stood when it pressed for the jump and
/// where that was to end, or None for one that didn't jump.
fn jumped(ground: &Triangles, drops: bool) -> Option<(Vec3, Vec3)> {
    let mut app = place_walk(true);
    app.insert_resource(crate::Collision(Some(
        CollisionWorld::new(ground.clone()).unwrap(),
    )));
    let mut controls = app.world_mut().resource_mut::<crate::motion::Controls>();
    controls.granted.speed = Some(29.6);
    // They fall, as online.
    controls.vertical.airborne = Some(eq_client_core::movement::AirborneController::default());
    app.insert_resource(
        Script::new(vec![
            Step::WithDrops(drops),
            Step::WalkPlace {
                destination: PlaceDestination::Coordinates([0.0, -40.0, 0.0]),
                range: 1.0,
                duration: Duration::from_secs(600),
            },
        ])
        .offline_preview(true),
    );
    frame_at(&mut app, 0);
    app.world_mut()
        .resource_mut::<ZoneNavMesh>()
        .complete_for_test(Some(walker_mesh(ground)));
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut feet = Vec3::ZERO;
    for frame in 50.. {
        frame_at(&mut app, frame * 20);
        let script = app.world().get_resource::<Script>()?;
        if script.acts.contains(&Act::Jump) {
            assert!(script.acts.contains(&Act::Forward));
            return Some((feet, script.stride.over?));
        }
        let route = script.route.as_ref();
        if script.stride.over.is_none()
            && let Some(next) = route.and_then(|route| route.points_ahead().next())
        {
            feet = next;
            testing::place(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                eq_client_core::world_position((feet + Vec3::Y * 3.75).to_array(), 256.0),
            );
        }
        assert!(Instant::now() < deadline, "still at {feet}");
        std::thread::yield_now();
    }
    None
}

#[test]
fn a_scripts_walk_presses_for_a_jump_and_tells_the_step_where_it_ends() {
    let (from, over) = jumped(&ground(6.0, -30.0), true).expect("it jumps");
    assert!((-10.0..-7.0).contains(&from.x), "{from}");
    assert!(over.x < GAP[1], "{over}");
    // Nothing leads out of the gap, so only one with leave for any drop.
    assert_eq!(jumped(&ground(6.0, -30.0), false), None);
}

/// Whether a script plans a whole way down a ledge 25 high, for a player who
/// carries this many weights of coin.
fn steps_down(weight: u32, drops: bool) -> bool {
    use eq_client_core::{Coins, GameDialect, WorldEvent};
    let ground = ground(25.0, -30.0);
    let mut app = place_walk(true);
    app.insert_resource(crate::Collision(Some(
        CollisionWorld::new(ground.clone()).unwrap(),
    )));
    let mut controls = app.world_mut().resource_mut::<crate::motion::Controls>();
    controls.vertical.airborne = Some(eq_client_core::movement::AirborneController::default());
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    testing::generation(&mut online, GameDialect::Titanium);
    let coins = Coins {
        platinum: weight * 40,
        gold: 0,
        silver: 0,
        copper: 0,
    };
    testing::news(&mut online, [WorldEvent::Coins(coins)]);
    app.insert_resource(
        Script::new(vec![
            Step::WithDrops(drops),
            Step::WalkPlace {
                destination: PlaceDestination::Coordinates([0.0, -15.0, -25.0]),
                range: 1.0,
                duration: Duration::from_secs(600),
            },
        ])
        .offline_preview(true),
    );
    frame_at(&mut app, 0);
    app.world_mut()
        .resource_mut::<ZoneNavMesh>()
        .complete_for_test(Some(walker_mesh(&ground)));
    let deadline = Instant::now() + Duration::from_secs(30);
    for frame in 50.. {
        frame_at(&mut app, frame * 20);
        let script = app.world().resource::<Script>();
        let planned = script.route.as_ref().filter(|route| !route.is_searching());
        if let Some(route) = planned {
            return !route.partial();
        }
        assert!(Instant::now() < deadline, "{weight} {drops}");
        std::thread::yield_now();
    }
    false
}

#[test]
fn a_scripts_walk_steps_down_as_deep_as_its_player_takes_unless_it_may_hurt_them() {
    assert!(steps_down(0, false));
    assert!(!steps_down(100, false));
    assert!(steps_down(100, true));
}
