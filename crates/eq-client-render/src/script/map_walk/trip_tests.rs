//! Walks to another zone, picked in the map's zone picker.
use super::tests::Walker;
use crate::{
    map::{
        panel::{OpenPanel, Panel},
        travel::{self, Travel},
        walk::{Goal, MapWalk, update},
    },
    online::{OnlineState, testing},
    script::{
        ClickTarget, MapTravel, PlaceDestination, Script, Step,
        tests::laid_out,
        walking::{
            journey_tests::enter,
            tests::{exit_app_with, stand_at},
        },
    },
    zone_ways::ZoneWays,
};
use bevy::prelude::*;
use eq_client_core::{WorldEvent, atlas::Atlas, zones};
use std::time::Duration;

fn number(zone: &str) -> u16 {
    zones::number(zone).unwrap()
}

/// A player in the Qeynos Hills, whose one line leads to the Greater Faydark,
/// which is known to lead to Butcherblock.
fn traveller() -> Walker {
    let mut app = exit_app_with(PlaceDestination::ExitReference(3), true, [8.0, 12.0]);
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    online.enabled = true;
    testing::connect(&mut online, true);
    let mut atlas = Atlas::default();
    atlas.tell(number("gfaydark"), [number("butcher")]);
    atlas.tell(number("qeytoqrg"), [number("gfaydark")]);
    app.insert_resource(ZoneWays::holding(atlas));
    Walker::over(app)
}

/// The player reaches the zone line and the server sends them on: they are in
/// no zone until they enter.
fn leave(walker: &mut Walker, zone: &str) {
    stand_at(&mut walker.app, 10.0, 0.0);
    for _ in 0..5 {
        walker.frame();
    }
    testing::news(
        &mut walker.app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::ZoneTransfer(eq_client_core::ZoneOffer {
            zone_id: number(zone),
            instance_id: 0,
            position: eq_client_core::WorldPosition::default(),
            reason: 0,
            to_bind: false,
            solicited: true,
        })],
    );
    for _ in 0..5 {
        walker.frame();
    }
}

const STARTS: &str = "You start walking to Butcherblock Mountains. Move to stop.";

/// A trip to Butcherblock, on its way to the first zone line.
fn setting_out() -> Walker {
    let mut walker = traveller();
    walker
        .app
        .world_mut()
        .resource_mut::<OpenPanel>()
        .toggle(Panel::Travel);
    walker.ask(Goal::Zone(number("butcher")));
    walker.until(|walker| !walker.map().points().is_empty());
    walker
}

#[test]
fn a_trip_goes_on_through_the_zones_between_and_ends_just_inside_the_last() {
    let mut walker = setting_out();
    assert_eq!(walker.said(), [STARTS]);
    let open = walker.app.world().resource::<OpenPanel>();
    assert!(!open.is(Panel::Travel), "the map shows the way instead");
    leave(&mut walker, "gfaydark");
    assert!(walker.map().active() && walker.walking());
    // A key that moves nobody holds nothing up.
    walker.hold(KeyCode::KeyJ);
    let drawn = walker.map().revision();
    enter(&mut walker.app, 2, "gfaydark", "butcher");
    // The last zone's way goes, and this one's comes.
    walker.until(|walker| walker.map().revision() >= drawn + 2);
    assert_ne!(walker.map().points(), []);
    leave(&mut walker, "butcher");
    enter(&mut walker.app, 3, "butcher", "gfaydark");
    walker.until(|walker| !walker.map().active() && !walker.walking());
    assert_eq!(walker.said(), [STARTS, "You reach Butcherblock Mountains."]);
}

#[test]
fn a_trip_between_two_zones_ends_by_a_movement_key_stop_or_the_option() {
    for end in 0..3 {
        let mut walker = setting_out();
        leave(&mut walker, "gfaydark");
        match end {
            0 => walker.hold(KeyCode::KeyW),
            1 => walker.app.world_mut().resource_mut::<MapWalk>().stop(),
            _ => walker.option(false),
        }
        walker.until(|walker| !walker.map().active() && !walker.walking());
        assert_eq!(walker.said(), [STARTS, "You stop walking."], "{end}");
    }
}

#[test]
fn a_zone_with_no_known_way_and_the_players_own_are_refused_at_once() {
    let mut walker = traveller();
    for (zone, said) in [
        (
            "erudnext",
            "No way to walk to Erudin is known from here. \
             Boats and other players' teleports are not taken.",
        ),
        ("qeytoqrg", "You are already in The Qeynos Hills."),
    ] {
        walker.ask(Goal::Zone(number(zone)));
        assert_eq!(walker.last_said(), said);
        assert!(!walker.map().active() && !walker.walking());
    }
}

#[test]
fn a_trip_whose_line_cannot_be_walked_to_says_so() {
    let app = exit_app_with(PlaceDestination::ExitReference(3), true, [500.0, 510.0]);
    let mut walker = Walker::over(app);
    walker.app.world_mut().resource_mut::<OnlineState>().enabled = true;
    walker
        .app
        .insert_resource(ZoneWays::holding(Atlas::default()));
    // Only the server's own list, taken in as the walk begins, has this way.
    walker
        .app
        .world_mut()
        .resource_mut::<ZoneWays>()
        .atlas
        .tell(number("qeytoqrg"), [number("gfaydark")]);
    walker.ask(Goal::Zone(number("gfaydark")));
    walker.until(|walker| !walker.map().active());
    assert_eq!(
        walker.last_said(),
        "You stop walking to The Greater Faydark: no way is known that can be walked \
         from The Qeynos Hills to The Greater Faydark."
    );
}

/// A script that picks Butcherblock in the zone picker, clicks Walk there and
/// then waits, on its way to the first zone line.
fn scripted_trip() -> Walker {
    let click = |travel| Step::Click(ClickTarget::MapTravel(travel));
    let butcher = number("butcher");
    let mut walker = traveller();
    let app = &mut walker.app;
    app.init_resource::<Travel>()
        .add_systems(Update, travel::actions.before(update));
    let world = app.world_mut();
    world.spawn((
        travel::button(travel::Action::Zone(butcher), "Butcherblock Mountains"),
        laid_out(Vec2::new(300.0, 300.0), 30.0, 2),
    ));
    world.spawn((
        travel::button(travel::Action::Start, "Walk there"),
        laid_out(Vec2::new(300.0, 400.0), 30.0, 2),
    ));
    let steps = vec![
        click(MapTravel::Zone(butcher)),
        click(MapTravel::Start),
        Step::Wait(Duration::from_mins(1)),
    ];
    let script = Script::new(steps).offline_preview(true);
    world.insert_resource(script.status().clone());
    world.insert_resource(script);
    walker.until(|walker| !walker.map().points().is_empty());
    walker
}

#[test]
fn a_script_picks_a_zone_travels_there_and_goes_on() {
    let mut walker = scripted_trip();
    let run = walker
        .app
        .world()
        .resource::<Script>()
        .status()
        .run()
        .clone();
    leave(&mut walker, "gfaydark");
    let drawn = walker.map().revision();
    enter(&mut walker.app, 2, "gfaydark", "butcher");
    walker.until(|walker| walker.map().revision() >= drawn + 2);
    leave(&mut walker, "butcher");
    enter(&mut walker.app, 3, "butcher", "gfaydark");
    walker.until(|walker| !walker.map().active());
    assert_eq!(walker.said(), [STARTS, "You reach Butcherblock Mountains."]);
    walker.frame();
    let script = walker.app.world().resource::<Script>();
    assert!(std::sync::Arc::ptr_eq(script.status().run(), &run));
    assert!(script.status().phase().active() && !script.walking());
}

#[test]
fn a_zone_line_that_only_moves_the_player_is_not_the_end_of_the_trip() {
    let mut walker = scripted_trip();
    stand_at(&mut walker.app, 10.0, 0.0);
    walker.until(|walker| walker.app.world().resource::<Script>().exit_since.is_some());
    let landing = eq_client_core::world_position([-10.0, 3.75, 0.0], 256.0);
    testing::news(
        &mut walker.app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::SameZoneRelocated(
            eq_client_core::SameZoneRelocation {
                session_id: 1,
                spawn_id: 7,
                position: landing,
            },
        )],
    );
    stand_at(&mut walker.app, -10.0, 0.0);
    // Observe the search before the next frame exhausts this map's only way.
    walker.until(|walker| walker.app.world().resource::<Script>().crossing.is_none());
    let script = walker.app.world().resource::<Script>();
    assert!(script.current.is_none(), "that crossing's walk is over");
    assert!(walker.map().active());
    assert_eq!(walker.said(), [STARTS]);
    walker.until(|walker| !walker.map().active() && !walker.walking());
    assert_eq!(
        walker.said(),
        [
            STARTS,
            "You stop walking to Butcherblock Mountains: no way is known that can be walked \
             from The Qeynos Hills to Butcherblock Mountains.",
        ]
    );
}

#[test]
fn a_movement_key_between_zones_keeps_its_reason_until_the_walk_retires() {
    let mut walker = setting_out();
    leave(&mut walker, "gfaydark");
    assert!(walker.map().active() && walker.walking());
    assert_eq!(walker.said(), [STARTS]);
    walker.hold(KeyCode::KeyW);

    // The player has stopped the walk. Its removal may still be queued
    // when the guard sees that the player has left the first zone.
    let world = walker.app.world_mut();
    world.run_schedule(PreUpdate);
    let mut schedule = Schedule::default();
    schedule.add_systems(
        (
            crate::navigation::update,
            crate::script::interrupt_walk,
            crate::script::guard_scope,
        )
            .chain_ignore_deferred(),
    );
    schedule.run(world);
    assert!(!world.contains_resource::<Script>());
    walker.frame();
    assert!(!walker.map().active() && !walker.walking());
    assert_eq!(walker.said(), [STARTS, "You stop walking."]);
}

#[test]
fn a_trip_discards_a_walk_answer_that_arrives_after_the_zone_offer() {
    let mut walker = setting_out();
    let answer = crate::script::walking::tests::hold_exit_answer(&mut walker.app);
    stand_at(&mut walker.app, 10.0, 0.0);
    walker.frame();
    {
        let script = walker.app.world().resource::<Script>();
        assert!(script.place_lookup.is_some() && script.route.is_none());
        assert_eq!(
            script.walk_waiting,
            Some("finding a reachable authored zone line")
        );
    }
    testing::news(
        &mut walker.app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::ZoneTransfer(eq_client_core::ZoneOffer {
            zone_id: number("gfaydark"),
            instance_id: 0,
            position: eq_client_core::WorldPosition::default(),
            reason: 0,
            to_bind: false,
            solicited: true,
        })],
    );
    let cancelled = answer(&mut walker.app);
    walker.frame();
    assert!(cancelled.load(std::sync::atomic::Ordering::Relaxed));
    let script = walker.app.world().resource::<Script>();
    assert!(script.place_lookup.is_none() && script.place.is_none() && script.route.is_none());
    assert!(walker.map().active() && walker.walking());
    assert_eq!(walker.said(), [STARTS]);
    // The map keeps the last drawn route until the next admission.
    // Require it to clear the old route and draw a new one.
    let drawn = walker.map().revision();
    enter(&mut walker.app, 2, "gfaydark", "butcher");
    walker.until(|walker| walker.map().revision() >= drawn + 2);
    assert_ne!(walker.map().points(), []);
    leave(&mut walker, "butcher");
    enter(&mut walker.app, 3, "butcher", "gfaydark");
    walker.until(|walker| !walker.map().active() && !walker.walking());
    assert_eq!(walker.said(), [STARTS, "You reach Butcherblock Mountains."]);
}
