//! A script's walk through zones, offline: the test stands in for the server
//! that takes the player on, and for what it says of each zone's lines.
use super::tests::{exit_app_with, floor_mesh, hold_mesh, stand_at};
use super::*;
use crate::online::testing;
use crate::script::{Phase, Program, RunStatus, Script, tests::frame_at};
use crate::zone_ways::ZoneWays;
use bevy::prelude::*;
use eq_client_core::{WorldEvent, atlas::Atlas, zones};
use eq_client_core::{ZoningAnswer, stamp::Admitted};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

fn number(zone: &str) -> u16 {
    zones::number(zone).unwrap()
}

/// A run of `source` in the Qeynos Hills, whose one line leads to the Greater
/// Faydark and lies between these places on the X axis. The Greater Faydark is
/// known to lead to Butcherblock.
fn journey(source: &str, line: [f32; 2]) -> App {
    let mut app = exit_app_with(PlaceDestination::ExitReference(3), true, line);
    app.world_mut().resource_mut::<OnlineState>().enabled = true;
    let program = Program::parse(source, std::path::Path::new(".")).unwrap();
    app.insert_resource(Script::from_program(program).offline_preview(true));
    let mut atlas = Atlas::default();
    atlas.tell(number("gfaydark"), [number("butcher")]);
    app.insert_resource(ZoneWays::holding(atlas));
    app
}

/// Frames until `done`, at most half a minute of them.
fn until(app: &mut App, done: impl Fn(&App) -> bool) {
    let began = Instant::now();
    while !done(app) {
        let ms = app.world().resource::<Time<Real>>().elapsed().as_millis();
        frame_at(app, u64::try_from(ms).unwrap() + 1);
        std::thread::yield_now();
        assert!(
            began.elapsed() < Duration::from_secs(30),
            "{:?}",
            app.world().resource::<RunStatus>().events()
        );
    }
}

/// The server takes the player into `zone`, whose line 3 leads to `leads`.
pub(in crate::script) fn enter(app: &mut App, admission: u64, zone: &str, leads: &str) {
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    testing::news(
        &mut online,
        [
            WorldEvent::Entered {
                capabilities: eq_client_core::Capability::ALL.to_vec(),
                choices: Vec::new(),
                session_id: admission,
                zone: zone.into(),
                player: Box::new(testing::player(7)),
                far_clip: None,
                server: eq_client_core::server_rules::Server::EqEmu,
                zone_id: number(zone),
            },
            WorldEvent::ZoningAnswer(Admitted {
                session_id: admission,
                event: ZoningAnswer::LineZones {
                    pads: eq_network_game::zoning::PadLines::default(),
                    zones: BTreeMap::from([(3, number(leads))]),
                },
            }),
        ],
    );
    testing::connect(&mut online, true);
    hold_mesh(app, zone);
    floor_mesh(app);
    stand_at(app, 0.0, 0.0);
}

/// The zone the run is walking to the line of, if it is.
fn crossing(app: &App) -> Option<PlaceDestination> {
    let script = app.world().get_resource::<Script>()?;
    script.crossing.as_ref()?;
    script.current.as_ref().and_then(|(step, _)| exit_of(step))
}

#[test]
fn a_journey_crosses_every_zone_on_the_way_and_ends_at_the_place() {
    let mut app = journey(
        "travel_to(\"butcher\", 0, -20, 0, 2, 600000)\nwait(5000)\n",
        [8.0, 12.0],
    );
    until(&mut app, |app| {
        crossing(app) == Some(PlaceDestination::ExitZone(number("gfaydark")))
    });
    // Where the server says that zone leads now, not where it was known to.
    enter(&mut app, 2, "gfaydark", "lfaydark");
    app.world_mut()
        .resource_mut::<ZoneWays>()
        .atlas
        .tell(number("lfaydark"), [number("butcher")]);
    until(&mut app, |app| {
        crossing(app) == Some(PlaceDestination::ExitZone(number("lfaydark")))
    });
    // Another line on the way took them in: the way goes on from there.
    enter(&mut app, 3, "steamfont", "butcher");
    until(&mut app, |app| {
        crossing(app) == Some(PlaceDestination::ExitZone(number("butcher")))
    });
    enter(&mut app, 4, "butcher", "gfaydark");
    until(&mut app, |app| {
        let script = app.world().resource::<Script>();
        matches!(
            script.current,
            Some((
                Step::WalkPlace {
                    destination: PlaceDestination::Coordinates([0.0, -20.0, 0.0]),
                    ..
                },
                _
            ))
        )
    });
    let script = app.world().resource::<Script>();
    assert!(script.journey.is_none() && script.crossing.is_none());
    assert_eq!(script.status().phase(), Phase::Running);
}

#[test]
fn a_trip_keeps_the_runs_drop_choice_until_the_script_changes_it() {
    for (choice, allowed) in [("", false), ("with_drops(True)\n", true)] {
        let mut app = journey(
            &format!("{choice}travel_to(\"butcher\", 600000)\nwith_drops(False)\nwait(5000)\n"),
            [8.0, 12.0],
        );
        for (session, zone, next) in [(2, "gfaydark", "butcher"), (3, "butcher", "gfaydark")] {
            until(&mut app, |app| {
                crossing(app) == Some(PlaceDestination::ExitZone(number(zone)))
            });
            assert_eq!(
                app.world().resource::<Script>().allow_drops,
                allowed,
                "on the walk to {zone}"
            );
            enter(&mut app, session, zone, next);
        }
        until(&mut app, |app| {
            matches!(
                app.world().resource::<Script>().current,
                Some((Step::Wait(_), _))
            )
        });
        assert!(!app.world().resource::<Script>().allow_drops);
    }
}

#[test]
fn a_journey_that_ends_in_its_zone_goes_on_to_the_next_statement() {
    let mut app = journey("travel_to(\"gfaydark\", 600000)\nwait(5000)\n", [8.0, 12.0]);
    until(&mut app, |app| crossing(app).is_some());
    enter(&mut app, 2, "gfaydark", "butcher");
    until(&mut app, |app| {
        let script = app.world().resource::<Script>();
        matches!(script.current, Some((Step::Wait(_), _)))
    });
    let script = app.world().resource::<Script>();
    assert!(script.journey.is_none());
}

#[test]
fn a_journey_whose_crossing_cannot_be_walked_says_so_once_no_other_is_left() {
    // The line lies where there is no floor.
    for (zone, said) in [
        (
            "butcher",
            "that can be walked from The Qeynos Hills to Butcherblock Mountains",
        ),
        (
            "neriaka",
            "no way is known from The Qeynos Hills to Neriak - Foreign Quarter",
        ),
        ("nosuchzone", "no zone is named nosuchzone"),
    ] {
        let mut app = journey(&format!("travel_to(\"{zone}\", 600000)\n"), [500.0, 510.0]);
        let failed = |app: &App| {
            app.world()
                .get_resource::<Script>()
                .is_none_or(|script| script.status().phase() == Phase::Failed)
        };
        until(&mut app, failed);
        let script = app.world().resource::<Script>();
        let end = &script.status().events().back().unwrap().message;
        assert!(end.contains(said), "{end}");
    }
}

#[test]
fn a_crossing_that_comes_out_elsewhere_twice_is_left_out() {
    let mut app = journey("travel_to(\"butcher\", 600000)\n", [8.0, 12.0]);
    let onward = |app: &App| crossing(app) == Some(PlaceDestination::ExitZone(number("gfaydark")));
    for (admission, zone) in [(2, "steamfont"), (3, "qeytoqrg"), (4, "steamfont")] {
        until(&mut app, onward);
        enter(&mut app, admission, zone, "gfaydark");
        until(&mut app, |app| crossing(app).is_none());
    }
    until(&mut app, onward);
    enter(&mut app, 5, "qeytoqrg", "gfaydark");
    until(&mut app, |app| {
        app.world().resource::<Script>().status().phase() == Phase::Failed
    });
    let script = app.world().resource::<Script>();
    let end = &script.status().events().back().unwrap().message;
    assert!(
        end.contains("that can be walked from The Qeynos Hills to Butcherblock Mountains"),
        "{end}"
    );
}

/// The server moves the player who stands in the line to elsewhere in the zone.
fn move_within(app: &mut App) {
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    testing::news(
        &mut online,
        [WorldEvent::SameZoneRelocated(
            eq_client_core::SameZoneRelocation {
                session_id: 1,
                spawn_id: 7,
                position: eq_client_core::world_position([-10.0, 3.75, 0.0], 256.0),
            },
        )],
    );
    stand_at(app, -10.0, 0.0);
}

#[test]
fn a_crossing_whose_line_only_moves_within_the_zone_is_left_out() {
    for (source, said) in [
        ("travel_to(\"butcher\", 600000)\n", "that can be walked"),
        (
            "cross_zone(\"gfaydark\", 3, 2, 600000)\n",
            "another place in the same zone",
        ),
    ] {
        let mut app = journey(source, [8.0, 12.0]);
        until(&mut app, |app| crossing(app).is_some());
        stand_at(&mut app, 10.0, 0.0);
        until(&mut app, |app| {
            app.world().resource::<Script>().exit_since.is_some()
        });
        move_within(&mut app);
        until(&mut app, |app| {
            app.world().resource::<Script>().status().phase() == Phase::Failed
        });
        let script = app.world().resource::<Script>();
        let end = &script.status().events().back().unwrap().message;
        assert!(end.contains(said), "{end}");
    }
}
