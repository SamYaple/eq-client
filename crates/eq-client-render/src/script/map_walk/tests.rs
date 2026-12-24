//! Walks asked for on the map, run by the production executor on a small
//! floor. No window backend, OS input or network.
use super::*;
use crate::{
    chat::ChatState,
    map::{
        MapCanvas, MapControl, MapView,
        panel::OpenPanel,
        walk::{Action, Goal, MapWalk, actions, button, marker_for_test, pick, update},
    },
    motion::Controls,
    online::{OnlineState, testing},
    options::OptionsState,
    script::{
        ClickTarget, Phase, RunStatus,
        tests::{frame_at, laid_out, native_key},
        walking::tests::{floor, pending_walk},
    },
    zone_navmesh::ZoneNavMesh,
};
use bevy::prelude::*;
use eq_client_core::{
    chat::ChatTab,
    movement::navmesh::{NavMesh, Settings},
    qol::Fix,
};
use std::{sync::atomic::AtomicBool, time::Instant};

/// A zone with a built mesh, where the player at its middle has turned the
/// option on and no script runs.
pub(super) struct Walker {
    pub(super) app: App,
    now: u64,
}

impl Walker {
    fn new() -> Self {
        let mut app = pending_walk();
        let (mesh, _) =
            NavMesh::build(&floor(), &Settings::walker(6.0), 1, &AtomicBool::new(false)).unwrap();
        app.world_mut()
            .resource_mut::<ZoneNavMesh>()
            .complete_for_test(Some(mesh));
        Self::over(app)
    }

    /// The player of this app, whose zone's mesh is built.
    pub(super) fn over(mut app: App) -> Self {
        app.world_mut().remove_resource::<Script>();
        app.init_resource::<MapWalk>()
            .init_resource::<OpenPanel>()
            .init_resource::<Controls>()
            .init_resource::<crate::navigation::NavigationKeys>()
            .add_systems(
                Update,
                (
                    crate::navigation::update,
                    crate::script::interrupt_walk,
                    update,
                )
                    .chain(),
            );
        let mut walker = Self { app, now: 0 };
        walker.option(true);
        walker.frame();
        walker
    }

    pub(super) fn option(&mut self, on: bool) {
        self.app
            .world_mut()
            .resource_mut::<OptionsState>()
            .options
            .qol
            .set(Fix::WalkFromMap, on);
    }

    pub(super) fn frame(&mut self) {
        self.now += 10;
        frame_at(&mut self.app, self.now);
    }

    pub(super) fn map(&self) -> &MapWalk {
        self.app.world().resource()
    }

    pub(super) fn ask(&mut self, goal: Goal) {
        self.app.world_mut().resource_mut::<MapWalk>().ask(goal);
        self.frame();
    }

    /// The player holds a key down.
    pub(super) fn hold(&mut self, key: KeyCode) {
        let world = self.app.world_mut();
        let window = world
            .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
            .single(world)
            .unwrap();
        native_key(&mut self.app, window, key, true);
    }

    pub(super) fn until(&mut self, done: impl Fn(&Self) -> bool) {
        let began = Instant::now();
        while !done(self) {
            assert!(
                began.elapsed() < Duration::from_secs(30),
                "{:?}",
                self.said()
            );
            self.frame();
            std::thread::yield_now();
        }
    }

    /// Puts the player's feet at this map point.
    fn stand_at(&mut self, at: Vec2) {
        let world = self.app.world_mut();
        let position = eq_client_core::WorldPosition {
            x: -at.x,
            y: -at.y,
            z: 3.75,
            heading: 0.0,
        };
        world
            .query_filtered::<&mut Transform, With<crate::Player>>()
            .single_mut(world)
            .unwrap()
            .translation = Vec3::from_array(eq_client_core::render_position(position));
        testing::place(&mut world.resource_mut::<OnlineState>(), position);
    }

    pub(super) fn said(&self) -> Vec<String> {
        self.app
            .world()
            .resource::<ChatState>()
            .history
            .lines(ChatTab::All)
            .iter()
            .map(|(_, line)| line.message.text.clone())
            .collect()
    }

    pub(super) fn last_said(&self) -> String {
        self.said().pop().unwrap_or_default()
    }

    pub(super) fn walking(&self) -> bool {
        self.app.world().contains_resource::<Script>()
    }
}

const SPOT: Vec2 = Vec2::new(12.0, 20.0);

#[test]
fn a_spot_on_the_map_is_walked_to_and_the_way_is_drawn_until_arrival() {
    let mut walker = Walker::new();
    walker
        .app
        .world_mut()
        .resource_mut::<Controls>()
        .set_autorun(true);
    walker.ask(Goal::Spot(SPOT));
    assert_eq!(
        walker.last_said(),
        "You start walking to the spot you picked. Move to stop."
    );
    assert!(!walker.app.world().resource::<Controls>().autorun());
    walker.until(|walker| !walker.map().points().is_empty());
    let way = walker.map().points().to_vec();
    assert!(way[0].distance(Vec2::ZERO) < 0.1, "{way:?}");
    assert!(way.last().unwrap().distance(SPOT) < 0.1, "{way:?}");
    let drawn = walker.map().revision();

    walker.stand_at(SPOT);
    walker.until(|walker| !walker.map().active());
    assert_eq!(walker.last_said(), "You reach the spot you picked.");
    assert_eq!(walker.map().points(), []);
    assert!(walker.map().revision() > drawn);
    walker.frame();
    assert!(!walker.walking());
}

#[test]
fn the_players_own_movement_key_ends_the_walk() {
    let mut walker = Walker::new();
    walker.ask(Goal::Spot(SPOT));
    walker.until(|walker| !walker.map().points().is_empty());
    walker.hold(KeyCode::KeyW);
    walker.until(|walker| !walker.map().active());
    assert_eq!(walker.last_said(), "You stop walking.");
    assert!(!walker.walking());
}

#[test]
fn stop_and_turning_the_option_off_both_end_the_walk() {
    for option in [false, true] {
        let mut walker = Walker::new();
        walker.ask(Goal::Spot(SPOT));
        walker.frame();
        if option {
            walker.option(false);
        } else {
            walker.app.world_mut().resource_mut::<MapWalk>().stop();
        }
        walker.until(|walker| !walker.map().active());
        assert_eq!(walker.last_said(), "You stop walking.");
        assert!(!walker.walking());
    }
}

#[test]
fn a_second_pick_replaces_the_walk_without_saying_the_first_stopped() {
    let mut walker = Walker::new();
    walker.ask(Goal::Spot(SPOT));
    walker.until(|walker| !walker.map().points().is_empty());
    let other = Vec2::new(-15.0, 5.0);
    walker.ask(Goal::Landmark("Camp".into(), [-other.x, -other.y, 3.75]));
    walker.until(|walker| {
        walker
            .map()
            .points()
            .last()
            .is_some_and(|end| end.distance(other) < 0.1)
    });
    assert_eq!(
        walker.said(),
        [
            "You start walking to the spot you picked. Move to stop.",
            "You start walking to Camp. Move to stop.",
        ]
    );
}

#[test]
fn a_character_is_walked_up_to_and_one_who_left_is_refused() {
    let mut walker = Walker::new();
    let mut guard = testing::pet(9, 0);
    guard.name = "Guard_Alrik000".into();
    guard.position = eq_client_core::WorldPosition {
        x: 15.0,
        y: 15.0,
        z: 3.0,
        heading: 0.0,
    };
    testing::spawns(
        &mut walker.app.world_mut().resource_mut::<OnlineState>(),
        vec![guard],
    );
    let guard = Goal::character(walker.app.world().resource::<OnlineState>().world(), 9).unwrap();
    walker.ask(guard.clone());
    walker.until(|walker| !walker.map().points().is_empty());
    assert_eq!(
        walker.last_said(),
        "You start walking to Guard Alrik. Move to stop."
    );
    walker.app.world_mut().resource_mut::<MapWalk>().stop();
    walker.until(|walker| !walker.map().active());
    testing::news(
        &mut walker.app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::Despawn(9)],
    );
    walker.frame();
    walker.ask(guard);
    assert_eq!(walker.last_said(), "They are no longer there.");
}

#[test]
fn no_walk_begins_with_the_option_off_or_while_a_script_runs() {
    let mut walker = Walker::new();
    walker.option(false);
    walker.ask(Goal::Spot(SPOT));
    assert!(!walker.map().active() && !walker.walking());
    assert_eq!(walker.last_said(), "");

    let mut walker = Walker::new();
    let script = Script::new(vec![Step::Wait(Duration::from_secs(60))]).offline_preview(true);
    let run = script.status().run().clone();
    walker.app.insert_resource(script);
    walker.frame();
    walker.ask(Goal::Spot(SPOT));
    assert!(!walker.map().active());
    let status = walker.app.world().resource::<Script>().status();
    assert!(std::sync::Arc::ptr_eq(status.run(), &run));
    assert_eq!(
        walker.last_said(),
        "A script is running; stop it before you walk from the map."
    );
}

#[test]
fn a_sitting_player_is_asked_to_stand_first() {
    let mut walker = Walker::new();
    testing::news(
        &mut walker.app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::Posture {
            spawn_id: 7,
            posture: eq_client_core::PostureState::Sitting,
        }],
    );
    walker.ask(Goal::Spot(SPOT));
    assert!(!walker.map().active());
    assert_eq!(walker.last_said(), "You must be standing to walk there.");
}

#[test]
fn a_map_walk_explains_a_damaging_drop_without_script_instructions() {
    let mut walker = Walker::new();
    walker.ask(Goal::Spot(SPOT));
    walker.until(|walker| !walker.map().points().is_empty());
    let script = walker.app.world().resource::<Script>();
    assert!(!script.allow_drops);
    let run = std::sync::Arc::clone(script.status().run());
    let refusal = "drop too high; use with_drops(True) to allow known damaging drops";
    // The movement owner refused this run's next step on a straight walk.
    walker
        .app
        .world_mut()
        .resource_mut::<Controls>()
        .sample
        .script_drop_refused = Some((run, Instant::now(), refusal));
    walker.until(|walker| !walker.map().active());
    assert_eq!(
        walker.last_said(),
        "You stop walking to the spot you picked: the drop would hurt you."
    );
    let status = walker.app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Failed);
    assert_eq!(status.events().back().unwrap().message, refusal);
}

#[test]
fn a_place_with_no_floor_says_why_the_walk_ended() {
    let mut walker = Walker::new();
    walker.ask(Goal::Spot(Vec2::new(500.0, 500.0)));
    walker.until(|walker| !walker.map().active());
    assert!(
        walker
            .last_said()
            .starts_with("You stop walking to the spot you picked: "),
        "{}",
        walker.last_said()
    );
    assert_eq!(
        walker.app.world().resource::<RunStatus>().phase(),
        Phase::Failed
    );
}

#[test]
fn a_zone_change_ends_the_walk_and_says_so_but_death_speaks_for_itself() {
    for dead in [false, true] {
        let mut walker = Walker::new();
        walker.ask(Goal::Spot(SPOT));
        walker.until(|walker| !walker.map().points().is_empty());
        let before = walker.said();
        let death = eq_client_core::WorldEvent::Death(eq_client_core::Death {
            spawn_id: 7,
            killer_id: 0,
            corpse_id: 7,
            bind_zone_id: 2,
            corpse_name: None,
        });
        let transfer = eq_client_core::WorldEvent::ZoneTransfer(eq_client_core::ZoneOffer {
            zone_id: 2,
            instance_id: 0,
            position: eq_client_core::WorldPosition::default(),
            reason: 0,
            to_bind: dead,
            solicited: true,
        });
        testing::news(
            &mut walker.app.world_mut().resource_mut::<OnlineState>(),
            dead.then_some(death).into_iter().chain([transfer]),
        );
        walker.until(|walker| !walker.map().active() && !walker.walking());
        let mut said = walker.said();
        said.drain(..before.len());
        if dead {
            assert_eq!(said, [""; 0]);
        } else {
            assert_eq!(
                said,
                ["You leave the zone, so your walk to the spot you picked ends."]
            );
        }
    }
}

/// The pinned character of the map a script clicks on.
const GUARD: Vec2 = Vec2::new(-20.0, 12.0);

/// A walker whose map is open, running these steps.
fn scripted(steps: Vec<Step>) -> Walker {
    let mut walker = Walker::new();
    let mut guard = testing::pet(9, 0);
    guard.position = eq_client_core::WorldPosition {
        x: -GUARD.x,
        y: -GUARD.y,
        z: 3.0,
        heading: 0.0,
    };
    let app = &mut walker.app;
    testing::spawns(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        vec![guard],
    );
    let view = MapView::centred_for_test(app.world().resource::<OnlineState>().world(), 300.0, 9);
    app.init_resource::<crate::map::Landmarks>()
        .insert_resource(view)
        .add_systems(Update, (actions, pick).chain().before(update));
    let world = app.world_mut();
    world.spawn((MapCanvas, laid_out(Vec2::new(380.0, 300.0), 300.0, 1)));
    world.spawn((
        button(Action::Pinned, "Walk"),
        laid_out(Vec2::new(300.0, 400.0), 30.0, 2),
    ));
    world.spawn((
        marker_for_test(9),
        laid_out(Vec2::new(420.0, 380.0), 12.0, 2),
    ));
    let script = Script::new(steps).offline_preview(true);
    world.insert_resource(script.status().clone());
    world.insert_resource(script);
    walker
}

/// A right click on the map there, in world coordinates.
const fn spot(x: i16, y: i16) -> Step {
    Step::RightClick(ClickTarget::MapSpot(x, y))
}

#[test]
fn a_script_walks_to_a_spot_it_right_clicks_then_goes_on() {
    let mut walker = scripted(vec![spot(-12, -20), Step::Wait(Duration::from_secs(60))]);
    let run = walker
        .app
        .world()
        .resource::<Script>()
        .status()
        .run()
        .clone();
    walker.until(|walker| !walker.map().points().is_empty());
    assert_eq!(
        walker.last_said(),
        "You start walking to the spot you picked. Move to stop."
    );
    let end = *walker.map().points().last().unwrap();
    assert!(end.distance(SPOT) < 1.0, "{end:?}");

    walker.stand_at(SPOT);
    walker.until(|walker| !walker.map().active());
    assert_eq!(walker.last_said(), "You reach the spot you picked.");
    walker.frame();
    let script = walker.app.world().resource::<Script>();
    assert!(std::sync::Arc::ptr_eq(script.status().run(), &run));
    assert!(script.status().phase().active() && !script.walking());
}

#[test]
fn a_script_walks_to_a_character_by_their_marker_or_the_walk_button() {
    let world = scripted(Vec::new()).app;
    let world = world.world().resource::<OnlineState>().world();
    let marker = MapControl::Marker {
        admission: world.session_id().unwrap(),
        id: 9,
        revision: world.spawn(9).unwrap().revision,
    };
    for step in [
        Step::RightClick(ClickTarget::MapControl(marker)),
        Step::Click(ClickTarget::MapWalk(false)),
    ] {
        let mut walker = scripted(vec![step]);
        walker.until(|walker| !walker.map().points().is_empty());
        let end = *walker.map().points().last().unwrap();
        assert!(end.distance(GUARD) < 1.0, "{end:?}");
        walker.stand_at(GUARD);
        walker.until(|walker| !walker.map().active() && !walker.walking());
        assert_eq!(
            walker.app.world().resource::<RunStatus>().phase(),
            Phase::Completed
        );
    }
}

#[test]
fn a_click_of_the_players_leaves_a_scripts_walk_alone_but_stop_ends_the_script() {
    let mut walker = scripted(vec![spot(-12, -20), Step::Wait(Duration::from_secs(60))]);
    walker.until(|walker| !walker.map().points().is_empty());
    let way = walker.map().points().to_vec();
    walker.ask(Goal::Spot(GUARD));
    walker.frame();
    assert_eq!(
        walker.last_said(),
        "A script is running; stop it before you walk from the map."
    );
    assert_eq!(walker.map().points(), way);

    walker.app.world_mut().resource_mut::<MapWalk>().stop();
    walker.until(|walker| !walker.map().active() && !walker.walking());
    assert_eq!(walker.last_said(), "You stop walking.");
    assert_eq!(
        walker.app.world().resource::<RunStatus>().phase(),
        Phase::Stopped
    );
}

#[test]
fn a_script_fails_where_its_walk_does_or_the_map_does_not_show_the_spot() {
    for (y, reason) in [(-74, None), (500, Some("the map does not show that spot"))] {
        let mut walker = scripted(vec![spot(0, y), Step::Wait(Duration::from_secs(60))]);
        walker.until(|walker| !walker.walking());
        walker.frame();
        let status = walker.app.world().resource::<RunStatus>();
        assert_eq!(status.phase(), Phase::Failed, "{y}");
        assert!(!walker.map().active());
        let event = &status.events().back().unwrap().message;
        match reason {
            Some(reason) => assert_eq!(event, reason),
            None => assert!(
                walker.last_said().ends_with(&format!(": {event}.")),
                "{} / {event}",
                walker.last_said()
            ),
        }
    }
}
