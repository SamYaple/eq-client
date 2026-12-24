//! A missing region refuses the move. An admitted region with no floor lets the body fall.
use super::{Bench, floor, moved};
use eq_client_assets::regions::ZoneRegions;
use eq_client_core::movement::{AirborneController, CollisionWorld};
use eq_client_core::{
    ClientCommand, WorldEvent, WorldPosition, WorldUpdate, ZoningCommand,
    stamp::{Admitted, Stamped},
    world::NoSpells,
    zones::ZoneDescription,
};
use eq_network_game::zoning::ZoningAnswer;
use glam::Vec3;
use std::time::Duration;

pub(crate) fn header(lowest: f32) -> WorldEvent {
    WorldEvent::ZoneDescription(ZoneDescription {
        long_name: "Example Heights".into(),
        zone_type: 0,
        gravity: 0.4,
        safe_point: [1., 2., 33.],
        max_z: 1000.,
        underworld: lowest,
        min_clip: 50.,
        max_clip: 800.,
        experience_multiplier: 1.,
        weather: [eq_client_core::zones::WeatherOdds::default(); 4],
        music: None,
        sky_lock: None,
        graveyard_minutes: None,
        classic_model_scale_flag: Some(0),
    })
}

#[test]
fn a_titanium_server_placement_under_the_street_falls_then_requests_one_underworld_check() {
    let mut bench = Bench::new(CollisionWorld::new(floor(0.)).unwrap(), Vec3::Y * -6., 128.);
    bench.online.regions = ZoneRegions::test_region_above(0.);
    bench.controls.vertical.airborne = Some(AirborneController::default());
    let span = Duration::from_millis(50);
    // Receive the scale before sampling its stand height.
    bench.news([header(-1000.)]);
    let stand = crate::stance::stand_height(bench.client, &bench.online.world, &bench.body);
    let cutoff = bench.origin().y - stand;
    bench.news([header(cutoff)]);
    let mut fell = false;
    for _ in 0..12 {
        let commands = bench.frame(span);
        if commands.iter().any(|command| {
            matches!(
                command,
                ClientCommand::Zoning(Stamped {
                    command: ZoningCommand::CheckUnderworld,
                    ..
                })
            )
        }) {
            assert!(fell, "equality allowed the first fall below the street");
            assert!(bench.origin().y - stand < cutoff);
            assert_eq!(commands.len(), 1);
            assert_eq!(bench.frame(span).len(), 0);
            return;
        }
        for request in commands.into_iter().filter_map(moved) {
            bench.accept(&request);
            fell = true;
        }
    }
    panic!("the first accepted fall should cross the threshold");
}

#[test]
fn a_local_underworld_return_clears_momentum_keeps_heading_and_accepts_a_later_server_correction() {
    let mut bench = Bench::new(
        CollisionWorld::new(floor(0.)).unwrap(),
        Vec3::Y * -65.,
        128.,
    );
    bench.news([header(-50.)]);
    let from = bench.online.world.player().unwrap().position;
    let landing = WorldPosition {
        x: 1.,
        y: 2.,
        z: 33.,
        heading: from.heading,
    };
    let answer = |session_id, spawn_id| {
        WorldEvent::ZoningAnswer(Admitted {
            session_id,
            event: ZoningAnswer::UnderworldReturn {
                spawn_id,
                from,
                landing,
            },
        })
    };
    bench.news([answer(8, super::PLAYER), answer(super::SESSION, 9)]);
    assert_eq!(bench.online.world.player().unwrap().position, from);
    // Exercise the actual reducer separately to inspect its localized line
    // before the bench applies this same answer to its movement controls.
    let mut witness = Bench::new(
        CollisionWorld::new(floor(0.)).unwrap(),
        Vec3::Y * -65.,
        128.,
    );
    witness.news([header(-50.)]);
    let changes = witness.online.world.apply(
        &WorldUpdate::Game(answer(super::SESSION, super::PLAYER)),
        witness.now,
        &NoSpells,
    );
    assert!(changes.placed.is_none());
    assert_eq!(changes.underworld_return, Some(landing));
    let [
        eq_client_core::world::Notice::ProgramLine {
            string_id: 1279,
            arguments,
            ..
        },
    ] = changes.notices.as_slice()
    else {
        panic!("one localized underworld notice");
    };
    assert_eq!(
        arguments,
        &[
            String::from("The Qeynos Hills"),
            format!("{:.3}", from.x),
            format!("{:.3}", from.y),
            format!("{:.3}", from.z)
        ]
    );
    bench.controls.vertical.jump = Some(bench.now);
    bench.controls.turn.mouse_heading = Some(256.);
    bench.news([answer(super::SESSION, super::PLAYER)]);
    assert_eq!(bench.online.world.player().unwrap().position, landing);
    assert_eq!(bench.online.server_placement().unwrap().position, from);
    assert!(bench.controls.vertical.jump.is_none());
    assert!(bench.controls.turn.mouse_heading.is_none());
    assert!(bench.controls.sample.pending.is_none());
    assert_eq!(bench.controls.vertical.underworld_floor, Some(landing));
    let _ = bench.frame(Duration::from_millis(50));
    assert_eq!(bench.controls.vertical.underworld_floor, None);
    assert_eq!(bench.online.world.player().unwrap().position, landing);
    let replay = bench.online.world.apply(
        &WorldUpdate::Game(answer(super::SESSION, super::PLAYER)),
        bench.now,
        &NoSpells,
    );
    assert!(replay.ignored());
    assert!(replay.underworld_return.is_none());
    let correction = WorldPosition { x: 88., ..landing };
    bench.news([WorldEvent::Position {
        spawn_id: super::PLAYER,
        position: correction,
        velocity: [0.; 3],
        forward: 0.,
        turn: 0.0,
    }]);
    assert_eq!(bench.online.world.player().unwrap().position, correction);
    assert_eq!(
        bench.online.server_placement().unwrap().position,
        correction
    );
}

#[test]
fn an_underworld_return_drops_the_old_fall_speed_drift_and_carrier_link() {
    let mut bench = Bench::new(
        CollisionWorld::new(floor(0.)).unwrap(),
        Vec3::Y * -80.,
        128.,
    );
    let from = bench.online.world.player().unwrap().position;
    let mut fall = AirborneController::default();
    fall.carry_from_water(-36., Vec3::new(3., 0., 4.), 70.);
    bench.controls.vertical.airborne = Some(fall);
    bench.controls.carrier.riding = Some((80, bench.now, 38.));
    bench.controls.sample.moving = true;
    let landing = WorldPosition { z: 9., ..from };
    bench.news([WorldEvent::ZoningAnswer(Admitted {
        session_id: super::SESSION,
        event: ZoningAnswer::UnderworldReturn {
            spawn_id: super::PLAYER,
            from,
            landing,
        },
    })]);
    let reset = bench.controls.vertical.airborne.as_ref().unwrap();
    assert_eq!(reset.velocity().to_bits(), 0_f32.to_bits());
    assert_eq!(reset.drift(), Vec3::ZERO);
    assert_eq!(reset.peak(), None);
    assert!(bench.controls.carrier.riding.is_none());
    assert!(!bench.controls.sample.moving);
}

#[test]
fn a_fall_cannot_leave_a_region_but_can_continue_after_an_outside_placement() {
    let start = Vec3::Y * 8.;
    // The point asked about is the step's lift over the origin.
    let raised = start.y + 1.9;
    for (regions, falls) in [
        (ZoneRegions::test_region_above(raised), false),
        (ZoneRegions::test_region_above(raised.next_up()), true),
        (ZoneRegions::test_region_above(raised + 1.), true),
        (ZoneRegions::test_region_above(-100.), true),
        (ZoneRegions::default(), true),
    ] {
        let mut bench = Bench::new(CollisionWorld::new(floor(-500.)).unwrap(), start, 0.);
        bench.online.regions = regions;
        bench.controls.vertical.airborne = Some(AirborneController::default());
        for _ in 0..12 {
            for request in bench
                .frame(Duration::from_millis(50))
                .into_iter()
                .filter_map(moved)
            {
                bench.accept(&request);
            }
        }
        if falls {
            assert!(bench.origin().y < start.y);
        } else {
            assert_eq!(bench.origin(), start);
        }
    }
}

fn underworld_check(command: &ClientCommand) -> bool {
    matches!(
        command,
        ClientCommand::Zoning(Stamped {
            command: ZoningCommand::CheckUnderworld,
            ..
        })
    )
}

fn answer(event: ZoningAnswer) -> WorldEvent {
    WorldEvent::ZoningAnswer(Admitted {
        session_id: super::SESSION,
        event,
    })
}

#[test]
fn repeated_refusals_allow_ordinary_falls_and_rate_limit_retries() {
    let start = Vec3::Y * -65.;
    let mut bench = Bench::new(CollisionWorld::new(floor(-1000.)).unwrap(), start, 0.);
    bench.controls.vertical.airborne = Some(AirborneController::default());
    bench.news([header(-50.)]);
    let span = Duration::from_millis(50);
    for _ in 0..2 {
        assert_eq!(
            bench
                .frame(span)
                .iter()
                .filter(|cmd| underworld_check(cmd))
                .count(),
            1
        );
        bench.news([answer(ZoningAnswer::UnderworldRefused)]);
        let before = bench.origin();
        for _ in 0..19 {
            let commands = bench.frame(span);
            assert!(!commands.iter().any(underworld_check));
            for request in commands.into_iter().filter_map(moved) {
                bench.accept(&request);
            }
        }
        assert!(bench.origin().y < before.y);
    }
    // The same crossing can recover when the worker's missing input arrives.
    assert!(bench.frame(span).iter().any(underworld_check));
    let from = bench.online.world.player().unwrap().position;
    let landing = WorldPosition {
        x: 1.,
        y: 2.,
        z: 33.,
        ..from
    };
    bench.news([answer(ZoningAnswer::UnderworldReturn {
        spawn_id: super::PLAYER,
        from,
        landing,
    })]);
    assert_eq!(bench.online.world.player().unwrap().position, landing);
    assert!(bench.controls.sample.pending.is_none());
    assert!(!bench.frame(span).iter().any(underworld_check));
}

#[test]
fn missing_scale_waits_for_a_complete_header_then_a_new_threshold_rearms_early() {
    let mut bench = Bench::new(
        CollisionWorld::new(floor(-1000.)).unwrap(),
        Vec3::Y * -65.,
        0.,
    );
    let WorldEvent::ZoneDescription(mut incomplete) = header(-50.) else {
        unreachable!()
    };
    incomplete.classic_model_scale_flag = None;
    bench.news([WorldEvent::ZoneDescription(incomplete)]);
    let span = Duration::from_millis(50);
    for _ in 0..40 {
        let commands = bench.frame(span);
        assert!(!commands.iter().any(underworld_check));
        for request in commands.into_iter().filter_map(moved) {
            bench.accept(&request);
        }
    }
    bench.news([header(-50.)]);
    assert!(bench.frame(span).iter().any(underworld_check));
    // A refusal from an ordinary crossing cannot clear the pending underworld check.
    bench.news([answer(ZoningAnswer::LineRejected {
        reason: "unavailable".into(),
    })]);
    assert!(
        bench
            .controls
            .sample
            .pending
            .is_some_and(|p| p.kind == crate::PendingKind::Underworld)
    );
    bench.news([answer(ZoningAnswer::UnderworldRefused), header(-51.)]);
    assert!(bench.frame(span).iter().any(underworld_check));
    bench.news([answer(ZoningAnswer::UnderworldRefused)]);
    // A delayed or duplicate underworld refusal cannot finish a zone line crossing.
    bench.controls.wait_for(
        Some(super::SESSION),
        bench.now,
        crate::PendingKind::Crossing,
    );
    bench.news([answer(ZoningAnswer::UnderworldRefused)]);
    assert!(
        bench
            .controls
            .sample
            .pending
            .is_some_and(|p| p.kind == crate::PendingKind::Crossing)
    );
    bench.news([answer(ZoningAnswer::LineRejected {
        reason: "unavailable".into(),
    })]);
    assert!(bench.controls.sample.pending.is_none());
}

#[test]
fn a_body_just_over_a_floor_comes_down_with_no_key_held() {
    // Frames shorter than a step: the first applies no gravity.
    let span = Duration::from_millis(16);
    let admitted = |origin: Vec3| {
        let mut bench = Bench::new(CollisionWorld::new(floor(0.)).unwrap(), origin, 128.);
        bench.controls.vertical.airborne = Some(AirborneController::default());
        bench.news([header(-1000.)]);
        bench
    };
    let settle = |bench: &mut Bench| {
        for _ in 0..40 {
            for request in bench.frame(span).into_iter().filter_map(moved) {
                bench.accept(&request);
            }
        }
        bench.origin().y
    };
    // Where a placed body rests on this floor.
    let mut rested = admitted(Vec3::Y * 5.);
    rested.controls.same_zone_landed();
    let rest = settle(&mut rested);
    // Inside the program's on-ground band, placed by the server or not.
    for placed in [false, true] {
        let mut bench = admitted(Vec3::Y * (rest + 0.28));
        if placed {
            bench.controls.same_zone_landed();
        }
        let feet = settle(&mut bench) - rest;
        assert!(feet.abs() < 0.01, "placed {placed}: feet {feet}");
    }
}
