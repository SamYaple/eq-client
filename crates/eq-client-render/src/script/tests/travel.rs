//! Admission changes and observations using the ordinary script driver.
use super::{background, frame_at};
use crate::controls_base::{Button, Interaction};
use crate::online::{OnlineState, testing};
use crate::script::{Phase, Program, RunStatus, Script};
use bevy::prelude::*;
use eq_client_core::{PlayerState, WorldEvent, WorldPosition, ZoneOffer};
use std::path::Path;

fn enter(app: &mut App, admission: u64, zone: &str) {
    enter_with_health(app, admission, zone, 100);
}

fn enter_with_health(app: &mut App, admission: u64, zone: &str, spawn_hp: u8) {
    let mut player = testing::player(7);
    player.hp_percent = Some(spawn_hp);
    enter_with_player(app, admission, zone, player);
}

fn enter_at(app: &mut App, admission: u64, zone: &str, height: f32) {
    let mut player = testing::player(7);
    player.position.z = height;
    enter_with_player(app, admission, zone, player);
}

fn enter_with_player(app: &mut App, admission: u64, zone: &str, player: PlayerState) {
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    testing::news(
        &mut online,
        [WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: admission,
            zone: zone.to_owned(),
            player: Box::new(player),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    testing::connect(&mut online, true);
}

fn start(source: &str) -> App {
    let (mut app, _) = background(Vec::new());
    app.insert_resource(OnlineState::new(true));
    enter(&mut app, 1, "qeynos");
    let program = Program::parse(source, Path::new(".")).unwrap();
    app.insert_resource(Script::from_program(program));
    app
}

#[test]
fn crossing_589_releases_a_latched_key_and_binds_only_the_new_destination() {
    let mut app = start(
        "abort_if(\"disconnect\")\nkey_down(\"w\")\ncross_zone(\"qeynos2\", 1000)\nwait(1000)\n",
    );
    for ms in 0..10 {
        frame_at(&mut app, ms);
    }
    let script = app.world().resource::<Script>();
    assert!(script.crossing.is_some());
    assert_eq!(script.latched, Vec::<KeyCode>::new());
    assert!(
        !app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW)
    );
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    testing::news(
        &mut online,
        [WorldEvent::ZoneTransfer(ZoneOffer {
            zone_id: 2,
            instance_id: 0,
            position: WorldPosition::default(),
            reason: 0,
            to_bind: false,
            solicited: true,
        })],
    );
    testing::connect(&mut online, false);
    frame_at(&mut app, 12);
    assert!(app.world().resource::<Script>().crossing.is_some());
    enter(&mut app, 2, "qeynos2");
    frame_at(&mut app, 13);
    let script = app.world().resource::<Script>();
    assert!(script.crossing.is_none());
    assert_eq!(
        script
            .status()
            .expected_world
            .as_ref()
            .unwrap()
            .admission_id,
        2
    );
    assert!(
        !app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW)
    );
}

#[test]
fn crossing_589_rejects_wrong_zone_reconnect_and_timeout_before_next_input() {
    for case in 0..3 {
        let mut app = start("cross_zone(\"qeynos2\", 100)\nkey_down(\"w\")\n");
        for ms in 0..4 {
            frame_at(&mut app, ms);
        }
        match case {
            0 => enter(&mut app, 2, "freportw"),
            1 => {
                app.world_mut()
                    .resource_mut::<OnlineState>()
                    .connection_revision += 1;
                enter(&mut app, 2, "qeynos2");
            }
            _ => (),
        }
        for ms in 101..105 {
            frame_at(&mut app, ms);
        }
        assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Failed);
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyW)
        );
    }
}

#[test]
fn guards_589_abort_a_held_action_on_observed_hp_height_popup_or_disconnect() {
    use eq_client_core::popups::{Popup, PopupOffer};
    for (guard, case) in [
        ("\"hp_below\", 50", 0),
        ("\"height_rise\", 5", 1),
        ("\"popup\"", 2),
        ("\"disconnect\"", 3),
    ] {
        let mut app = start(&format!("abort_if({guard})\nkey_down(\"w\")\nwait(2000)\n"));
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [WorldEvent::HealthPercent {
                spawn_id: 7,
                percent: 50,
            }],
        );
        for ms in 0..10 {
            frame_at(&mut app, ms);
        }
        assert!(
            app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyW),
            "{guard}"
        );
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        match case {
            0 => testing::news(
                &mut online,
                [WorldEvent::HealthPercent {
                    spawn_id: 7,
                    percent: 49,
                }],
            ),
            1 => testing::place_axis(&mut online, |position| position.z += 5.0),
            2 => testing::news(
                &mut online,
                [WorldEvent::PopupOpened(PopupOffer {
                    session_id: 1,
                    serial: 1,
                    expires_at: None,
                    popup: Popup {
                        title: String::new(),
                        text: String::new(),
                        buttons: 1,
                        duration: None,
                        popup_id: 1,
                        negative_id: 0,
                        timeout_id: 0,
                    },
                })],
            ),
            _ => testing::connect(&mut online, false),
        }
        for ms in 11..16 {
            frame_at(&mut app, ms);
        }
        assert_eq!(
            app.world().resource::<RunStatus>().phase(),
            Phase::Failed,
            "{guard}"
        );
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyW)
        );
    }
}

fn height_frame(app: &mut App, ms: u64, height: f32) {
    testing::place_axis(&mut app.world_mut().resource_mut::<OnlineState>(), |pos| {
        pos.z = height;
    });
    let now = app.world().resource::<Time<Real>>().startup() + std::time::Duration::from_millis(ms);
    app.insert_resource(crate::real_clock::TestNow(now));
    frame_at(app, ms);
}

#[test]
fn height_guard_606_allows_long_slopes_and_releases_input_on_a_short_rise() {
    let mut app = start("abort_if(\"height_rise\", 8)\nkey_down(\"w\")\nwait(10000)\n");
    for ms in 0..10 {
        height_frame(&mut app, ms, 24.18);
    }
    // The s194 false stop used a similar cadence and climbed over 8 units
    // over the run. Its sub-half-second gains were much smaller.
    for sample in 1_u16..=20 {
        height_frame(&mut app, u64::from(sample) * 117, 24.18 + f32::from(sample));
    }
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW)
    );

    // Expire the earlier slope. Several individually small upward reports
    // still count when they are all part of a single short rise.
    height_frame(&mut app, 3000, 44.0);
    height_frame(&mut app, 3100, 47.0);
    height_frame(&mut app, 3200, 50.0);
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW)
    );
    height_frame(&mut app, 3500, 52.0);
    frame_at(&mut app, 3501);
    assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Failed);
    assert!(
        !app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW)
    );
}

#[test]
fn height_guard_606_does_not_compare_stale_or_prearm_samples() {
    let mut app = start("wait(100)\nabort_if(\"height_rise\", 8)\nkey_down(\"w\")\nwait(3000)\n");
    height_frame(&mut app, 0, 10.0);
    for ms in 101..110 {
        height_frame(&mut app, ms, 30.0);
    }
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW)
    );

    height_frame(&mut app, 610, 39.0);
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW)
    );
    height_frame(&mut app, 611, 47.0);
    frame_at(&mut app, 612);
    assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Failed);
}

#[test]
fn height_guard_606_restarts_only_after_the_expected_destination_is_admitted() {
    let mut app = start(
        "abort_if(\"height_rise\", 8)\ncross_zone(\"qeynos2\", 1000)\nkey_down(\"w\")\nwait(3000)\n",
    );
    for ms in 0..10 {
        height_frame(&mut app, ms, 10.0);
    }
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::ZoneTransfer(ZoneOffer {
            zone_id: 2,
            instance_id: 0,
            position: WorldPosition::default(),
            reason: 0,
            to_bind: false,
            solicited: true,
        })],
    );
    height_frame(&mut app, 10, 50.0);
    assert!(app.world().resource::<Script>().crossing.is_some());
    enter_at(&mut app, 2, "qeynos2", 100.0);
    for ms in 11..20 {
        height_frame(&mut app, ms, 100.0);
    }
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW)
    );

    height_frame(&mut app, 20, 108.0);
    frame_at(&mut app, 21);
    assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Failed);
    assert!(
        !app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW)
    );
}

#[test]
fn crossing_scope_changed_after_guard_retires_in_drive_and_cancels_held_input() {
    use crate::script::{drive, guard_scope};
    use bevy::ecs::system::RunSystemOnce;

    let mut app = start("cross_zone(\"qeynos2\", 1000)\nkey_down(\"w\")\n");
    for ms in 0..4 {
        frame_at(&mut app, ms);
    }
    let button = app
        .world_mut()
        .spawn((Button, Interaction::Pressed, crate::tooltip::ScriptPressed))
        .id();
    {
        let mut script = app.world_mut().resource_mut::<Script>();
        assert!(script.crossing.is_some());
        script.held.push(KeyCode::KeyA);
        script.clicked = Some(MouseButton::Left);
        script.pressed = Some(button);
    }
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyA);
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.world_mut().run_system_once(guard_scope).unwrap();
    assert!(app.world().contains_resource::<Script>());
    // A different admission arrives after that system observed the valid source.
    enter(&mut app, 2, "freportw");
    app.world_mut().run_system_once(drive).unwrap();
    assert!(!app.world().contains_resource::<Script>());
    let status = app.world().resource::<RunStatus>();
    assert!(status.scope_refused);
    assert_eq!(status.phase(), Phase::Failed);
    assert_eq!(
        status.events().back().unwrap().message,
        "cross_zone arrived in an unexpected admission or zone"
    );
    assert!(
        app.world()
            .get::<crate::tooltip::ScriptPressed>(button)
            .is_none()
    );
    assert!(
        !app.world()
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Left)
    );
    let keys = app.world().resource::<ButtonInput<KeyCode>>();
    assert!(!keys.pressed(KeyCode::KeyA));
    assert!(!keys.pressed(KeyCode::KeyW));
}
fn own_hp(current: i32) -> WorldEvent {
    WorldEvent::HitPoints {
        spawn_id: 7,
        current,
        maximum: 205,
        items: eq_client_core::ItemHitPoints::LeftOut,
    }
}

fn observe(app: &mut App, event: WorldEvent) {
    testing::news(&mut app.world_mut().resource_mut::<OnlineState>(), [event]);
}

fn start_hp_guarded_crossing(source: &str) -> App {
    let mut app = start(source);
    observe(&mut app, own_hp(205));
    for ms in 0..10 {
        frame_at(&mut app, ms);
    }
    assert!(app.world().resource::<Script>().crossing.is_some());
    app
}

#[test]
fn hp_guard_603_ignores_own_spawn_placeholder_on_both_cross_zone_arrivals() {
    let mut app = start_hp_guarded_crossing(
        "abort_if(\"hp_below\", 50)\ncross_zone(\"qeynos2\", 1000)\nwait(100)\ncross_zone(\"qeynos\", 1000)\nwait(100)\n",
    );
    for (admission, zone, arrival) in [(2, "qeynos2", 10), (3, "qeynos", 140)] {
        // EQEmu overwrites its own-spawn OP_ZoneEntry percentage with 1.
        // The real 205/205 report reaches the driver in another batch.
        enter_with_health(&mut app, admission, zone, 1);
        let world = app.world().resource::<OnlineState>().world();
        assert_eq!(world.health(7), Some(1));
        assert_eq!(world.observed_player_health(), None);
        assert_eq!(world.hit_points(), None);
        frame_at(&mut app, arrival);
        let script = app.world().resource::<Script>();
        assert!(script.crossing.is_none());
        assert_eq!(
            script
                .status()
                .expected_world
                .as_ref()
                .unwrap()
                .admission_id,
            admission
        );

        observe(&mut app, own_hp(205));
        let world = app.world().resource::<OnlineState>().world();
        assert_eq!(world.observed_player_health(), Some(100));
        for ms in arrival + 1..arrival + 130 {
            frame_at(&mut app, ms);
        }
    }
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed
    );
}

#[test]
fn hp_guard_603_stops_on_first_live_low_zero_or_death_at_the_destination() {
    use eq_client_core::{ZoningAnswer, stamp::Admitted};

    for (event, reason) in [
        (own_hp(100), "abort_if: HP below threshold"),
        (own_hp(0), "abort_if: HP below threshold"),
        (
            WorldEvent::HealthPercent {
                spawn_id: 7,
                percent: 0,
            },
            "abort_if: HP below threshold",
        ),
        (
            WorldEvent::ZoningAnswer(Admitted {
                session_id: 2,
                event: ZoningAnswer::DeathBind,
            }),
            "cross_zone lost its original character",
        ),
    ] {
        let mut app = start_hp_guarded_crossing(
            "abort_if(\"hp_below\", 50)\ncross_zone(\"qeynos2\", 1000)\nkey_down(\"w\")\nwait(1000)\n",
        );
        // A full-looking entry snapshot must not mask a worse own update
        // in the first destination batch.
        enter(&mut app, 2, "qeynos2");
        observe(&mut app, event);
        frame_at(&mut app, 10);
        let status = app.world().resource::<RunStatus>();
        assert_eq!(status.phase(), Phase::Failed);
        assert_eq!(status.events().back().unwrap().message, reason);
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyW)
        );
    }
}

#[test]
fn hp_guard_603_cannot_arm_using_only_the_spawn_snapshot() {
    let mut app = start("abort_if(\"hp_below\", 50)\nwait(1000)\n");
    frame_at(&mut app, 0);
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Failed);
    assert_eq!(
        status.events().back().unwrap().message,
        "abort_if needs the player's reported HP"
    );
}
