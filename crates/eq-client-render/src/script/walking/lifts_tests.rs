//! A script's walk by a lift, offline: the doors move as in play, and the
//! test stands in for the server's answer to a use and for the walker's legs.
use super::tests::{pending_walk, walker_mesh};
use super::*;
use crate::doors::{Model, Models, model_key};
use crate::online::testing;
use crate::script::{FORWARD, Phase, tests::frame_at};
use bevy::prelude::*;
use eq_client_core::ClientCommand;
use eq_client_core::doors::{Door, DoorCommand, DoorUpdate};
use eq_client_core::movement::AirborneController;
use std::collections::BTreeMap;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

const LIFT: u8 = 9;
/// Its levers, beside where it stands at the top and on the ground.
const HIGH: u8 = 10;
const LOW: u8 = 11;
/// How far the lift's deck hangs from its own place, out of use reach.
const ARM: f32 = 100.0;
/// How long the server holds a door open, in milliseconds.
const HELD: u64 = 5000;
const TRAVEL: f32 = 40.0;
/// How far the test player's origin is over their feet.
const STAND: f32 = 3.75;
/// The deck's sides, its top, and where the platform over the ground starts:
/// near enough that a walker's footprint never fits between the two, wherever
/// their steps fall.
const DECK: [f32; 2] = [10.0, 26.0];
const LIP: f32 = 0.5;
const PLATFORM: f32 = 26.5;
/// Where the wheel the lift hangs on stands while the deck is on the ground.
const WHEEL: Vec3 = Vec3::new(-30.0, 0.0, -24.0);
const WHEEL_TOP: f32 = 12.0;
/// Real time from one frame to the next, and how far a walker goes in it:
/// a whole online movement sample, which can end past the place they head for.
const FRAME: u64 = 125;
const STEP: f32 = 3.6;
/// How far they turn in it, in world headings.
const TURN: f32 = 32.0;

fn flat(y: f32, x: [f32; 2], z: [f32; 2]) -> [[[f32; 3]; 3]; 2] {
    [
        [[x[0], y, z[0]], [x[0], y, z[1]], [x[1], y, z[1]]],
        [[x[0], y, z[0]], [x[1], y, z[1]], [x[1], y, z[0]]],
    ]
}

/// Four walls about `at`, `out` from it on each side.
fn walls(at: Vec3, out: f32, high: f32) -> Vec<[[f32; 3]; 3]> {
    let corners = [[-out, -out], [out, -out], [out, out], [-out, out]];
    let point = |[x, z]: [f32; 2], y| [at.x + x, at.y + y, at.z + z];
    (0..4)
        .flat_map(|side| {
            let (a, b) = (corners[side], corners[(side + 1) % 4]);
            [
                [point(a, 0.0), point(a, high), point(b, high)],
                [point(a, 0.0), point(b, high), point(b, 0.0)],
            ]
        })
        .collect()
}

/// The ground, and a platform over it beside where the deck comes to rest.
fn zone_floors() -> Vec<[[f32; 3]; 3]> {
    [
        flat(0.0, [-40.0, 60.0], [-40.0, 40.0]),
        flat(TRAVEL, [PLATFORM, 80.0], [-20.0, 20.0]),
    ]
    .concat()
}

struct Trip {
    app: App,
    sent: Receiver<ClientCommand>,
    tick: u64,
    feet: Vec3,
    /// The way they face, in world headings.
    heading: f32,
    /// Whether the lift's rest is its raised end.
    raised: bool,
    /// Until when the server holds each door open.
    held: BTreeMap<u8, u64>,
    /// The doors the walk used, in order.
    uses: Vec<u8>,
}

impl Trip {
    /// A walk from `feet` to `goal` by a lift that rests on the ground, or
    /// `raised`, at its top.
    fn new(raised: bool, feet: Vec3, goal: Vec3) -> Self {
        let mut app = pending_walk();
        let (sender, sent) = std::sync::mpsc::sync_channel(8);
        app.insert_resource(crate::outbox::Outbox::new(Some(sender)));
        // They fall as in play, so a walk may step down off a ledge.
        app.world_mut()
            .resource_mut::<crate::motion::Controls>()
            .vertical
            .airborne = Some(AirborneController::default());
        let goal = eq_client_core::world_position(goal.to_array(), 0.0);
        app.insert_resource(
            Script::new(vec![Step::WalkPlace {
                destination: PlaceDestination::Coordinates([goal.x, goal.y, goal.z]),
                range: 4.0,
                duration: Duration::from_secs(600),
            }])
            .offline_preview(true),
        );
        app.insert_resource(crate::Collision(Some(
            CollisionWorld::new(zone_floors()).unwrap(),
        )));
        let middle = f32::midpoint(DECK[0], DECK[1]);
        let wheel = WHEEL + Vec3::X * (ARM - middle);
        let across = |at: f32| [at - 6.0, at + 6.0];
        let lid = flat(WHEEL_TOP, across(wheel.x), across(wheel.z)).to_vec();
        let mut models = Models::default();
        models.0.insert(
            model_key("TEST_LIFT"),
            Model {
                primitives: Vec::new(),
                collision: [
                    flat(LIP, DECK.map(|x| x - middle + ARM), [-8.0, 8.0]).to_vec(),
                    walls(wheel, 6.0, WHEEL_TOP),
                    lid,
                ]
                .concat(),
                pick: Vec::new(),
                radius: Some(12.0),
            },
        );
        app.insert_resource(models)
            .init_resource::<crate::doors::Hinges>()
            .init_resource::<crate::doors::LiftReach>()
            .add_systems(PreUpdate, crate::doors::reconcile);
        let door = Door {
            id: LIFT,
            model: "TEST_LIFT".into(),
            position: eq_client_core::world_position([middle - ARM, 0.0, 0.0], 0.0),
            incline: 0,
            size: 100,
            open_type: 59,
            state_at_spawn: 0,
            invert_state: u8::from(raised),
            parameter: 40,
            action: None,
        };
        let mut trip = Self {
            app,
            sent,
            tick: 0,
            feet,
            heading: 0.0,
            raised,
            held: BTreeMap::new(),
            uses: Vec::new(),
        };
        let lever = |id, at| Door {
            id,
            model: "TEST_LEVER".into(),
            position: eq_client_core::world_position(at, 0.0),
            parameter: 1,
            invert_state: 0,
            ..door.clone()
        };
        let levers = [
            lever(HIGH, [32.0, TRAVEL + 3.0, -12.0]),
            lever(LOW, [6.0, 3.0, -10.0]),
        ];
        trip.tell(&DoorUpdate::Spawn(
            [door.clone()].into_iter().chain(levers).collect(),
        ));
        if raised {
            // It went back to its rest long ago.
            trip.tell(&DoorUpdate::Move {
                id: LIFT,
                action: 2,
            });
            trip.tick = 400;
        }
        trip.stand();
        let zone = trip.online().world().zone().to_owned();
        let mut meshes = trip.app.world_mut().resource_mut::<ZoneNavMesh>();
        meshes.hold_for_test(&zone, zone_floors());
        // What play asks of the mesh, or the walk would build it anew.
        meshes.set_test_settings(crate::zone_navmesh::settings(
            eq_client_assets::ui::InstalledClient::Titanium,
            eq_client_assets::scale::ZoneScale {
                classic_reduced: false,
            },
        ));
        meshes.complete_for_test(Some(walker_mesh(&zone_floors())));
        trip
    }

    fn online(&self) -> &OnlineState {
        self.app.world().resource::<OnlineState>()
    }

    fn now(&self) -> Instant {
        self.app.world().resource::<Time<Real>>().startup()
            + Duration::from_millis(self.tick * FRAME)
    }

    fn tell(&mut self, update: &DoorUpdate) {
        let now = self.now();
        let mut online = self.app.world_mut().resource_mut::<OnlineState>();
        testing::doors(&mut online, update, now);
    }

    /// Answers a use of door `id` as `EQEmu` does: it shuts a door it holds
    /// open, and that is all; it opens any other, holds it open a while, and
    /// opens or shuts what a lever moves. Nobody is told when it lets go.
    fn turn(&mut self, id: u8) {
        let now = self.tick * FRAME;
        let held = self.held.remove(&id).is_some_and(|until| now < until);
        if !held {
            self.held.insert(id, now + HELD);
        }
        let inverted = id == LIFT && self.raised;
        let action = if held == inverted { 2 } else { 3 };
        self.tell(&DoorUpdate::Move { id, action });
        if id != LIFT && !held {
            self.turn(LIFT);
        }
    }

    /// How far the lift stands over its base.
    fn rise(&self) -> f32 {
        let doors = self.online().world().doors();
        doors.lift_offset(LIFT, self.now()).unwrap()
    }

    fn aboard(&self) -> bool {
        (DECK[0]..=DECK[1]).contains(&self.feet.x)
            && self.feet.z.abs() <= 8.0
            && (self.feet.y - self.rise() - LIP).abs() < 2.0
    }

    fn stand(&mut self) {
        let origin = self.feet + Vec3::Y * STAND;
        let world = self.app.world_mut();
        testing::place(
            &mut world.resource_mut::<OnlineState>(),
            eq_client_core::world_position(origin.to_array(), self.heading),
        );
        world
            .query_filtered::<&mut Transform, With<crate::Player>>()
            .single_mut(world)
            .unwrap()
            .translation = origin;
    }

    /// One frame: the script decides, a use is answered, and the walker
    /// goes where it heads or rides the lift.
    fn frame(&mut self) {
        let stood = self.aboard().then(|| self.rise());
        self.tick += 1;
        let now = self.now();
        self.app
            .insert_resource(eq_client_state::real_clock::TestNow(now));
        frame_at(&mut self.app, self.tick * FRAME);
        while let Ok(command) = self.sent.try_recv() {
            let ClientCommand::Door(ask) = command else {
                panic!("{command:?}")
            };
            let DoorCommand::Click { door_id, .. } = ask.command else {
                panic!("{ask:?}")
            };
            self.uses.push(door_id);
            self.turn(door_id);
        }
        // A script that ran to its end is taken away.
        let Some(script) = self.app.world().get_resource::<Script>() else {
            return;
        };
        assert_eq!(
            script.status().phase(),
            Phase::Running,
            "{:?} at {}",
            script.status().events(),
            self.feet
        );
        // The lift raises them with it, but they only fall after it.
        if let Some(stood) = stood {
            self.feet.y = stood.max(self.rise()) + LIP;
        }
        let walls = self.app.world().resource::<crate::Collision>();
        let walls = walls.0.as_ref().unwrap();
        if let Some(following) = script.following {
            let to = (following.toward - self.feet) * Vec3::new(1.0, 0.0, 1.0);
            // They turn no faster than play lets them, and go where they face.
            let turn = eq_client_core::world_heading(to.x.atan2(to.z)) - self.heading;
            let turn = (turn + 256.0).rem_euclid(512.0) - 256.0;
            self.heading = (self.heading + turn.clamp(-TURN, TURN)).rem_euclid(512.0);
            if script.acts.contains(&FORWARD) {
                let yaw = eq_client_core::render_heading(self.heading);
                let uneven = f32::from(u8::try_from(self.tick * 7 % 10).unwrap()) * 0.1;
                let part = Vec3::new(yaw.sin(), 0.0, yaw.cos()) * (STEP + uneven) / 4.0;
                let from = self.feet;
                for _ in 0..4 {
                    self.feet = walls.step(self.feet, part, 6.0);
                }
                // A grounded step stops at a ledge that a stride in play goes
                // over.
                let short = self.feet.distance(from) < part.length() * 3.9;
                if short && following.toward.y < from.y - 2.0 {
                    let over = from + part * 4.0 + Vec3::Y * 0.5;
                    if let Some(down) = walls.ray_distance(over, -Vec3::Y, 20.0) {
                        self.feet = over - Vec3::Y * down;
                    }
                }
            }
        }
        // Whatever floor is within a step, as the walker's body would take, or
        // the edge of one their footprint still stands on.
        let over = self.feet + Vec3::Y * 2.0;
        match walls.ray_distance(over, -Vec3::Y, 4.0) {
            Some(_) if stood.is_some_and(|stood| stood > self.rise()) => (),
            Some(down) => self.feet.y = over.y - down,
            None => assert!(
                walls.support(self.feet).is_some(),
                "nothing under the walker at {}",
                self.feet
            ),
        }
        self.stand();
    }

    /// Frames until the walk ends.
    fn finish(&mut self) {
        let began = Instant::now();
        while self.app.world().contains_resource::<Script>() {
            self.frame();
            assert!(
                began.elapsed() < Duration::from_secs(60),
                "at {}",
                self.feet
            );
            std::thread::yield_now();
        }
    }
}

const GROUND: Vec3 = Vec3::new(-20.0, 0.0, 10.0);
const TOP: Vec3 = Vec3::new(60.0, TRAVEL, 5.0);

#[test]
fn a_walk_rides_a_lift_up_from_where_it_rests() {
    let mut trip = Trip::new(false, GROUND, TOP);
    trip.finish();
    assert!(trip.feet.distance(TOP) < 6.0, "{}", trip.feet);
    assert_eq!(trip.uses, [LOW], "one use, from the deck");
}

#[test]
fn a_walk_calls_a_lift_that_stands_at_the_other_end_and_rides_it() {
    // Either way it goes back by itself, where another use would only call it
    // to where it stands again.
    for (raised, from, to, lever) in [(false, TOP, GROUND, HIGH), (true, GROUND, TOP, LOW)] {
        let mut trip = Trip::new(raised, from, to);
        trip.finish();
        assert!(trip.feet.distance(to) < 6.0, "{}", trip.feet);
        assert_eq!(trip.uses, [lever], "called from beside it, once");
    }
}

#[test]
fn a_walk_waits_for_the_lift_it_rode_to_leave_its_goal() {
    let mut trip = Trip::new(true, TOP, WHEEL);
    trip.finish();
    assert!(trip.feet.distance(WHEEL) < 6.0, "{}", trip.feet);
    assert_eq!(trip.uses, [HIGH], "it goes back by itself");
    assert!(trip.rise() > 0.0);
}

#[test]
fn a_walk_that_starts_on_the_wheel_of_a_lift_steps_down_from_it() {
    // It came down with the deck, and nothing leads from one to the other.
    let mut trip = Trip::new(true, WHEEL + Vec3::Y * WHEEL_TOP, TOP);
    trip.tick -= 80;
    trip.turn(LIFT);
    trip.tick += 80;
    // It would leave again while the way is found, which takes no game time.
    while trip.app.world().resource::<Script>().following.is_none() {
        trip.tick -= 1;
        trip.frame();
        std::thread::yield_now();
    }
    trip.finish();
    assert!(trip.feet.distance(TOP) < 6.0, "{}", trip.feet);
}

#[test]
fn a_walk_goes_to_a_place_on_a_lift_that_is_away() {
    // Nothing is there until the lift comes, and past its reach nothing ever
    // is.
    let deck = Vec3::new(14.0, TRAVEL + LIP, -5.0);
    for (from, lever) in [(GROUND, LOW), (TOP, HIGH)] {
        let mut trip = Trip::new(false, from, deck);
        trip.finish();
        assert!(trip.feet.distance(deck) < 6.0, "{}", trip.feet);
        assert!(trip.aboard(), "{}", trip.feet);
        assert_eq!(trip.uses, [lever], "called or ridden, once");
    }
    let mut trip = Trip::new(false, GROUND, deck + Vec3::Y * 8.0);
    let running = |trip: &Trip| {
        let script = trip.app.world().get_resource::<Script>();
        script.is_some_and(|script| script.status().phase() == Phase::Running)
    };
    while running(&trip) {
        trip.tick += 1;
        let now = trip.now();
        trip.app
            .insert_resource(eq_client_state::real_clock::TestNow(now));
        frame_at(&mut trip.app, trip.tick * FRAME);
        std::thread::yield_now();
    }
    assert_eq!(trip.feet, GROUND);
}

#[test]
fn a_walk_that_starts_on_a_lift_takes_it_or_gets_off() {
    // On the deck where it rests, with the way on by the lift and without.
    let deck = |y| Vec3::new(14.0, y + LIP, -5.0);
    for (raised, from, to, uses) in [
        (false, deck(0.0), TOP, &[LOW][..]),
        (false, deck(0.0), GROUND, &[]),
        (true, deck(TRAVEL), GROUND, &[HIGH]),
        (true, deck(TRAVEL), TOP, &[]),
    ] {
        let mut trip = Trip::new(raised, from, to);
        trip.finish();
        assert!(trip.feet.distance(to) < 6.0, "{}", trip.feet);
        assert_eq!(trip.uses, uses);
    }
}

#[test]
fn a_walk_lets_a_lift_already_on_its_way_come() {
    let mut trip = Trip::new(false, GROUND, TOP);
    trip.turn(LIFT);
    while trip.rise() < TRAVEL {
        trip.frame();
    }
    // Someone else sends it back down as the walker gets there.
    trip.turn(LIFT);
    let uses = trip.uses.len();
    while trip.rise() > 0.0 {
        trip.frame();
        assert_eq!(trip.uses.len(), uses, "a use would turn it round");
    }
    trip.finish();
    assert!(trip.feet.distance(TOP) < 6.0, "{}", trip.feet);
}
