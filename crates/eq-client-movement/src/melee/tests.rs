mod lock;
mod stand_off;

use super::*;
use crate::bench::session::{self, Session};
use eq_client_core::{SpawnState, WorldEvent};
use eq_client_core::{stamp::Admitted, targets::TargetAnswer};

fn spawn(distance: f32) -> SpawnState {
    SpawnState {
        name: "MeleeFixture".into(),
        kind: SpawnKind::Npc,
        race: 1,
        size: 6.,
        pet_owner: None,
        position: WorldPosition {
            y: distance,
            z: 3.,
            ..WorldPosition::default()
        },
        ..session::pet(5, 0)
    }
}

fn select(online: &mut Session, revision: u64) {
    let request_id = online.world().next_target_request() - 1;
    online.news([WorldEvent::TargetAnswer(Admitted {
        session_id: 11,
        event: TargetAnswer::Changed {
            request_id,
            state: eq_network_game::targets::TargetState {
                revision,
                spawn_id: Some(5),
                available: true,
            },
        },
    })]);
}

fn world(distance: f32) -> Session {
    world_with_target(spawn(distance))
}

fn world_with_target(target: SpawnState) -> Session {
    let mut online = Session::new(true);
    let mut player = session::player(7);
    player.race = 1;
    player.size = 6.;
    player.position = WorldPosition {
        z: 3.,
        ..WorldPosition::default()
    };
    online.admit(11, player);
    online.spawn_entry(5, target);
    select(&mut online, 1);
    assert!(online.world().target_intent().is_some());
    online
}

fn plane() -> eq_client_core::movement::CollisionWorld {
    eq_client_core::movement::CollisionWorld::new([
        [[-300., 0., -300.], [300., 0., 300.], [300., 0., -300.]],
        [[-300., 0., -300.], [-300., 0., 300.], [300., 0., 300.]],
    ])
    .unwrap()
}

fn body(online: &Session) -> Body {
    Body {
        position: online.world().player().unwrap().position,
        height: 6.,
        offset: 3.,
        seconds: 0.1,
        speeds: (6., 3.),
        walking: false,
    }
}

fn move_target(online: &mut Session, distance: f32) {
    online.news([WorldEvent::Position {
        spawn_id: 5,
        position: WorldPosition {
            y: distance,
            z: 3.,
            ..WorldPosition::default()
        },
        velocity: [0.; 3],
        forward: 0.,
        turn: 0.0,
    }]);
}

#[test]
fn melee_range_reuses_sizes_and_turns_without_advancing_inside_reach() {
    let online = world(10.);
    let mut body = body(&online);
    body.position.heading = 128.;
    let step = Assist::default()
        .step(
            online.world(),
            &plane(),
            &online.regions,
            &body,
            Instant::now(),
        )
        .unwrap();
    assert!(!step.forward);
    assert!(
        super::super::arc(body.position.heading, step.heading).abs()
            <= crate::TURN_RATE * body.seconds + 1e-4
    );
    assert!(step.heading < body.position.heading);
    assert!(step.beyond.abs() < 1e-5);
    let small = abilities::Body {
        race: 1,
        size: 6.,
        x: 0.,
        y: 0.,
    };
    let large = abilities::Body { size: 10., ..small };
    assert!((reach(small, small) - 12.).abs() < 0.004);
    assert!((reach(small, large) - 20.).abs() < 0.004);
}

#[test]
fn melee_approach_stops_inside_reach_and_hysteresis_avoids_edge_jitter() {
    let mut online = world(30.);
    let body = body(&online);
    let floor = plane();
    let mut assist = Assist::default();
    let now = Instant::now();
    assert!(
        assist
            .step(online.world(), &floor, &online.regions, &body, now)
            .unwrap()
            .forward
    );
    move_target(&mut online, 10.5);
    assert!(
        !assist
            .step(online.world(), &floor, &online.regions, &body, now)
            .unwrap()
            .forward
    );
    move_target(&mut online, 11.8);
    assert!(
        !assist
            .step(online.world(), &floor, &online.regions, &body, now)
            .unwrap()
            .forward
    );
    move_target(&mut online, 12.2);
    assert!(
        assist
            .step(online.world(), &floor, &online.regions, &body, now)
            .unwrap()
            .forward
    );
    assert!(
        !Assist::default()
            .step(
                online.world(),
                &floor,
                &online.regions,
                &Body {
                    walking: true,
                    ..body
                },
                now
            )
            .unwrap()
            .run
    );
}

#[test]
fn melee_identity_loss_corpse_and_pending_selection_never_drive() {
    let mut online = world(30.);
    let body = body(&online);
    let mut assist = Assist::default();
    let now = Instant::now();
    assert!(
        assist
            .step(online.world(), &plane(), &online.regions, &body, now)
            .is_some()
    );
    online.select_target(Some(5));
    assert!(
        assist
            .step(online.world(), &plane(), &online.regions, &body, now)
            .is_none()
    );
    select(&mut online, 2);
    assert!(
        assist
            .step(online.world(), &plane(), &online.regions, &body, now)
            .is_some()
    );
    online.spawn_entry(5, spawn(30.));
    assert!(
        assist
            .step(online.world(), &plane(), &online.regions, &body, now)
            .is_none()
    );
    let mut corpse = spawn(30.);
    corpse.kind = SpawnKind::NpcCorpse;
    online.spawn_entry(5, corpse);
    select(&mut online, 3);
    assert!(
        assist
            .step(online.world(), &plane(), &online.regions, &body, now)
            .is_none()
    );
}

#[test]
fn melee_target_change_pauses_until_the_new_current_target_is_authoritative() {
    let mut online = world(30.);
    let body = body(&online);
    let floor = plane();
    let now = Instant::now();
    let mut assist = Assist::default();
    assert!(
        assist
            .step(online.world(), &floor, &online.regions, &body, now)
            .unwrap()
            .forward
    );

    let mut next = spawn(0.);
    next.spawn_id = 6;
    next.position.x = 30.;
    online.spawn_entry(6, next);
    online.select_target(Some(6));
    assert!(
        assist
            .step(online.world(), &floor, &online.regions, &body, now)
            .is_none()
    );
    assert!(!assist.driving());
    let request_id = online.world().next_target_request() - 1;
    online.news([WorldEvent::TargetAnswer(Admitted {
        session_id: 11,
        event: TargetAnswer::Changed {
            request_id,
            state: eq_network_game::targets::TargetState {
                revision: 2,
                spawn_id: Some(6),
                available: true,
            },
        },
    })]);
    let turning = assist
        .step(online.world(), &floor, &online.regions, &body, now)
        .unwrap();
    assert_eq!(assist.scope.unwrap().target_id, 6);
    assert!(
        !turning.forward,
        "turn toward the new target before approaching"
    );
    assert!(crate::arc(body.position.heading, turning.heading).abs() > 0.);
    online.select_target(None);
    assert!(
        assist
            .step(online.world(), &floor, &online.regions, &body, now)
            .is_none()
    );
}

#[test]
fn melee_distance_limit_stops_above_200_and_can_resume_within_range() {
    let mut online = world(200.);
    let body = body(&online);
    let floor = plane();
    let now = Instant::now();
    let mut assist = Assist::default();
    assert!(
        assist
            .step(online.world(), &floor, &online.regions, &body, now)
            .unwrap()
            .forward
    );
    move_target(&mut online, 200.01);
    assert!(
        assist
            .step(online.world(), &floor, &online.regions, &body, now)
            .is_none()
    );
    assert!(!assist.driving());
    move_target(&mut online, 190.);
    assert!(
        assist
            .step(online.world(), &floor, &online.regions, &body, now)
            .unwrap()
            .forward
    );
}

#[test]
fn melee_obstruction_stops_and_manual_input_keeps_the_release_gap() {
    let online = world(30.);
    let body = body(&online);
    let floor = plane();
    let wall = eq_client_core::movement::CollisionWorld::new([
        [[-300., 0., -300.], [300., 0., 300.], [300., 0., -300.]],
        [[-300., 0., -300.], [-300., 0., 300.], [300., 0., 300.]],
        [[5., 0., -20.], [5., 20., 20.], [5., 0., 20.]],
        [[5., 0., -20.], [5., 20., -20.], [5., 20., 20.]],
    ])
    .unwrap();
    let now = Instant::now();
    let mut assist = Assist::default();
    assert!(
        !assist
            .step(online.world(), &wall, &online.regions, &body, now)
            .unwrap()
            .forward
    );
    assist.yield_input(now);
    assert!(
        assist
            .step(
                online.world(),
                &floor,
                &online.regions,
                &body,
                now + Duration::from_millis(499)
            )
            .is_none()
    );
    assert!(
        assist
            .step(
                online.world(),
                &floor,
                &online.regions,
                &body,
                now + MANUAL_PAUSE
            )
            .unwrap()
            .forward
    );
}
