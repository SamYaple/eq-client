use super::*;
use crate::bench::session::{self, Session};
use eq_client_core::{SpawnKind, SpawnState, WorldEvent, WorldPosition, group::GroupUpdate};
use glam::Vec3;

/// A player named Friend with this spawn ID, this far north of the
/// origin.
fn friend(spawn_id: u16, y: f32) -> SpawnState {
    SpawnState {
        body_type: None,
        name: "Friend".into(),
        kind: SpawnKind::Player,
        race: 1,
        size: 6.0,
        pet_owner: None,
        position: WorldPosition {
            y,
            ..WorldPosition::default()
        },
        ..session::pet(spawn_id, 0)
    }
}

/// The player at the origin with Friend as spawn 5, `y` away, grouped
/// or not, and targeted.
fn world(y: f32, grouped: bool) -> Session {
    let mut online = Session::new(true);
    online.admit(1, session::player(1));
    online.spawn_entry(5, friend(5, y));
    if grouped {
        online.news([WorldEvent::Group(GroupUpdate::Members {
            leader: "Friend".into(),
            members: vec!["Friend".into()],
        })]);
    }
    online.select_target(Some(5));
    online
}

#[test]
fn a_correction_or_a_servers_move_keeps_following() {
    let online = world(50.0, true);
    let mut controls = super::super::Controls {
        following: start(online.world(), true).ok(),
        ..super::super::Controls::default()
    };
    controls.reset(None);
    assert!(
        controls
            .following
            .as_ref()
            .is_some_and(|following| following.here(online.world()))
    );
}

#[test]
fn a_follower_already_walking_runs_while_the_one_followed_goes_faster() {
    let now = std::time::Instant::now();
    let bodies = Bodies {
        own: WorldPosition::default(),
        own_height: 3.75,
        speeds: (30.0, 10.0),
    };
    let mut online = world(25.0, true);
    let mut following = start(online.world(), true).unwrap();
    // Standing still, they are walked to.
    let first = following.step(online.world(), &bodies, (0.1, None, now));
    assert!(first.is_ok_and(|step| step.forward && !step.run));
    // Running away, faster than the player walks: the player runs.
    online.spawn_entry(
        5,
        SpawnState {
            body_type: None,
            velocity: [0.0, 40.0, 0.0],
            forward: 40.0,
            ..friend(5, 25.0)
        },
    );
    let spawn = online.world().spawn(5).unwrap();
    let theirs = their_speed(spawn, online.world().generation());
    assert!(theirs > 10.0, "{theirs}");
    let next = following.step(online.world(), &bodies, (0.1, None, now));
    assert!(next.is_ok_and(|step| step.forward && step.run));
}

#[test]
fn following_closes_in_walks_near_and_ends_far_away_or_on_death() {
    let now = std::time::Instant::now();
    let bodies = Bodies {
        own: WorldPosition::default(),
        own_height: 3.75,
        speeds: (30.0, 10.0),
    };
    let step = |y: f32| {
        let online = world(y, true);
        let mut following = start(online.world(), true).unwrap();
        following.step(online.world(), &bodies, (0.1, None, now))
    };
    // Both stand heights are 3.75: under 18.75 it stops, under 33.75
    // it walks, beyond it runs.
    let close = step(15.0).unwrap();
    assert!(!close.forward);
    let near = step(25.0).unwrap();
    assert!(near.forward && !near.run);
    let far = step(60.0).unwrap();
    assert!(far.forward && far.run);
    // Within 20 units the heading snaps to them, due north.
    let north = eq_client_core::world_heading({
        let to = Vec3::from_array(eq_client_core::render_position(WorldPosition {
            y: 1.0,
            ..WorldPosition::default()
        }));
        to.x.atan2(to.z)
    });
    assert!(super::super::arc(close.heading, north).abs() < 0.01);
    assert_eq!(step(201.0), Err(End::TooFar));
    let mut online = world(50.0, true);
    let mut following = start(online.world(), true).unwrap();
    online.spawn_entry(
        5,
        SpawnState {
            body_type: None,
            kind: SpawnKind::PlayerCorpse,
            ..friend(5, 50.0)
        },
    );
    assert_eq!(
        following.step(online.world(), &bodies, (0.1, None, now)),
        Err(End::Died)
    );
    online.news([WorldEvent::Despawn(5)]);
    assert_eq!(
        following.step(online.world(), &bodies, (0.1, None, now)),
        Err(End::Stopped)
    );
}

#[test]
fn the_turn_steps_as_the_program_steps_it() {
    // Within 20 units the heading snaps.
    assert_eq!(turned(0.0, 300.0, 19.0, 1), 300.0);
    // Up to 128 left, 4 a frame; beyond, 9; the last step is what is left.
    assert_eq!(turned(0.0, 100.0, 50.0, 1), 4.0);
    assert_eq!(turned(0.0, 200.0, 50.0, 1), 9.0);
    assert_eq!(turned(0.0, 6.0, 50.0, 2), 6.0);
    assert_eq!(turned(0.0, 2.5, 50.0, 1), 2.5);
    // The short way round, across the wrap.
    assert_eq!(turned(10.0, 500.0, 50.0, 1), 6.0);
    // Six frames from 140 left: 9, then 4s.
    assert_eq!(
        turned(0.0, 140.0, 50.0, 6),
        9.0 + 9.0 + 4.0 + 4.0 + 4.0 + 4.0
    );
}

#[test]
fn npc_follow_accepts_only_live_targets_and_keeps_player_group_rules() {
    for (kind, permitted) in [
        (SpawnKind::Npc, true),
        (SpawnKind::Player, false),
        (SpawnKind::NpcCorpse, false),
        (SpawnKind::PlayerCorpse, false),
    ] {
        let mut online = world(44.0, false);
        online.spawn_entry(
            5,
            SpawnState {
                kind,
                ..friend(5, 44.0)
            },
        );
        assert_eq!(start(online.world(), true).is_ok(), permitted, "{kind:?}");
    }
}

#[test]
fn npc_follow_stops_on_death_loss_replacement_or_another_admission() {
    let now = std::time::Instant::now();
    let bodies = Bodies {
        own: WorldPosition::default(),
        own_height: 3.75,
        speeds: (30.0, 10.0),
    };
    let mut online = world(87.0, false);
    online.spawn_entry(
        5,
        SpawnState {
            kind: SpawnKind::Npc,
            ..friend(5, 87.0)
        },
    );
    let following = start(online.world(), true).unwrap();
    assert!(
        following
            .clone()
            .step(online.world(), &bodies, (0.1, None, now))
            .unwrap()
            .forward
    );
    online.news([WorldEvent::Death(eq_client_core::Death {
        spawn_id: 5,
        killer_id: 1,
        corpse_id: 5,
        bind_zone_id: 0,
        corpse_name: None,
    })]);
    assert_eq!(
        following
            .clone()
            .step(online.world(), &bodies, (0.1, None, now)),
        Err(End::Died)
    );
    online.news([WorldEvent::Despawn(5)]);
    assert_eq!(
        following
            .clone()
            .step(online.world(), &bodies, (0.1, None, now)),
        Err(End::Stopped)
    );
    online.spawn_entry(
        5,
        SpawnState {
            kind: SpawnKind::Npc,
            ..friend(5, 87.0)
        },
    );
    assert_eq!(
        following
            .clone()
            .step(online.world(), &bodies, (0.1, None, now)),
        Err(End::Stopped)
    );
    online.admit(2, session::player(1));
    assert!(!following.here(online.world()));
}
