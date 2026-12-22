//! Which physics moves the player, by the choice the frames themselves note,
//! and that no window or text field changes it. Every sample passes the
//! session's own guard before it is answered.
use super::surface::Water;
use super::*;
use crate::bench::boat::{BOAT, boat};
use crate::bench::{PLAYER, SESSION, ScriptWalk, floor};
use crate::choice::{Choice, Why};
use eq_client_assets::regions::{ZoneLine, ZoneRegions};
use eq_client_core::movement::physics::{Physics, State};
use eq_client_core::outfit::FlyMode;
use eq_client_core::{StepCommand, WorldEvent, WorldPosition, movement::MotionCommand};
use eq_network_game::appearance::AppearanceChange;
use eq_network_game::movement::{GroundSampleResult, MotionSession};

const FRAME: Duration = Duration::from_millis(16);

/// A player and the session that answers them.
struct Run {
    bench: Bench,
    session: MotionSession,
    /// Each frame's choice, and where the session has the player after it.
    frames: Vec<(Option<Choice>, WorldPosition)>,
}

impl Run {
    /// A level 50 player at rest with their origin at this height, facing
    /// heading 384.
    fn new(collision: CollisionWorld, height: f32) -> Self {
        let origin = Vec3::Y * height;
        let mut bench = Bench::new(collision, origin, 384.0);
        let position = world_position(origin.to_array(), 384.0);
        let start = bench.now.checked_sub(Duration::from_secs(2)).unwrap();
        let grant = swimmer_grant();
        let mut session = MotionSession::new(SESSION, PLAYER, position, start)
            .unwrap()
            .with_swimming(true)
            .with_falls(true)
            .with_heading_snapshots(true)
            .with_jump(Some((44.55, 160.0)));
        session.calibrate(grant, start).unwrap();
        bench.news([WorldEvent::MotionAnswer(Admitted {
            session_id: SESSION,
            event: MotionAnswer::State {
                units_per_second: Some(grant.units_per_second),
                backward_units_per_second: grant.backward.map(|rate| rate.units_per_second),
                walk_units_per_second: grant.walk.map(|rate| rate.units_per_second),
                strafe_units_per_second: grant.strafe.map(|rate| rate.units_per_second),
                strafe_walk_units_per_second: grant
                    .strafe
                    .and_then(|rate| rate.walk_units_per_second),
                swim_backward_units_per_second: None,
                swim: grant.swim,
                diagonal: grant.diagonal,
                falls: true,
                jump_factor: 1.0,
            },
        })]);
        bench.controls.vertical.climb_sent = None;
        bench.controls.swim_reset_observed(SESSION, position);
        bench
            .controls
            .swim_receipt(SESSION, position, None, session.swim_basis());
        let mut run = Self {
            bench,
            session,
            frames: Vec::new(),
        };
        run.frames(20);
        run.frames.clear();
        run
    }

    /// Runs this many frames, each answered before the next.
    fn frames(&mut self, count: usize) -> &mut Self {
        for _ in 0..count {
            for command in self.bench.frame(FRAME) {
                self.answer(command);
            }
            let choice = self.bench.controls.physics.last();
            self.frames.push((choice, self.session.position()));
        }
        self
    }

    fn answer(&mut self, command: ClientCommand) {
        let now = self.bench.now;
        let (stamp, step) = match command {
            ClientCommand::Motion(Stamped {
                command: MotionCommand::ClimbReach { per_step },
                ..
            }) => return self.session.set_climb(per_step),
            ClientCommand::Posture(Stamped {
                command: PostureCommand::Jump { .. },
                ..
            }) => {
                self.session.check_jump().unwrap();
                return self.session.jumped();
            }
            ClientCommand::Step(Stamped { stamp, command }) => (stamp, command),
            other => panic!("not a movement command: {other:?}"),
        };
        let swims = matches!(step, StepCommand::Swim { .. });
        let (request, sent) = match step {
            StepCommand::Ground { request, state } => {
                let request = stamp.on(request);
                let sent = self
                    .session
                    .try_send_ground_sample(request.as_ref(), state, now, |_| Ok(()))
                    .unwrap();
                // The worker notes the keys of a frame that came too soon and
                // answers nothing; the client reports a newer one.
                if sent == GroundSampleResult::WaitingForInterval {
                    self.session
                        .observe_ground_input(
                            request.stamp.session_id,
                            request.stamp.created,
                            state.forward(),
                            now,
                        )
                        .unwrap();
                    return;
                }
                (request, Ok(()))
            }
            StepCommand::Move(request) => {
                let request = stamp.on(request);
                let sent = self
                    .session
                    .send_move_sample(request.as_ref(), now, |_| Ok(()));
                (request, sent)
            }
            StepCommand::Swim { request, controls } => {
                let request = stamp.on(request);
                let sent =
                    self.session
                        .send_swim_sample(request.as_ref(), Some(&controls), now, |_| Ok(()));
                (request, sent)
            }
            StepCommand::Turn { .. } => panic!("not a sample"),
        };
        sent.unwrap();
        self.bench.accept(&request);
        if swims {
            self.bench.controls.swim_receipt(
                SESSION,
                self.session.position(),
                Some(request.stamp.created),
                self.session.swim_basis(),
            );
        }
    }

    /// The physics of the last frame.
    fn physics(&self) -> Option<Physics> {
        Some(self.frames.last()?.0?.physics)
    }

    fn autorun(&mut self) -> &mut Self {
        self.bench.hold(&[Act::Autorun]);
        self.frames(1);
        self.bench.release();
        self
    }
}

/// A floor with this height in a zone whose water ends at 0.
fn zone(height: f32) -> CollisionWorld {
    CollisionWorld::new(floor(height))
        .unwrap()
        .with_liquids(Water)
        .with_swim_origin(3.0)
}

/// On level ground above the water.
fn dry() -> Run {
    Run::new(zone(10.0), 13.0)
}

/// Twenty units under the surface, far above the bed.
fn under_water() -> Run {
    Run::new(zone(-100.0), -20.0)
}

/// Twenty units under the surface, by the ordinary path alone.
fn under_water_the_older_way() -> Run {
    let mut run = under_water();
    run.bench.controls.test.suppress_floor_swim = true;
    run.bench.controls.test.suppress_surface = true;
    run.frames(20);
    run.frames.clear();
    run
}

#[test]
fn autorun_goes_on_by_the_same_physics_whoever_has_the_keyboard() {
    let scenes: [(fn() -> Run, Physics); 3] = [
        (dry, Physics::Ground),
        (under_water, Physics::Swim),
        (under_water_the_older_way, Physics::Ordinary),
    ];
    for (scene, physics) in scenes {
        let mut at_the_keys = scene();
        at_the_keys.autorun().frames(200);
        assert_eq!(at_the_keys.physics(), Some(physics));
        let start = at_the_keys.frames[0].1;
        let end = at_the_keys.session.position();
        assert!(
            (end.x - start.x).hypot(end.y - start.y) > 20.0,
            "{physics:?}"
        );
        let mut run = scene();
        run.autorun().frames(60);
        run.bench.typing = true;
        run.frames(80);
        run.bench.typing = false;
        run.frames(60);
        assert!(run.frames == at_the_keys.frames, "{physics:?}");
    }
}

#[test]
fn a_held_walk_ends_at_a_text_field_and_the_physics_stays() {
    for (scene, physics) in [
        (dry as fn() -> Run, Physics::Ground),
        (under_water, Physics::Swim),
    ] {
        let mut run = scene();
        run.bench.hold(&[Act::Forward]);
        run.frames(60);
        assert_eq!(run.physics(), Some(physics));
        run.bench.typing = true;
        run.frames(200);
        let taken = run.frames.len() - 200;
        assert!(
            run.frames[taken..]
                .iter()
                .all(|(choice, _)| choice.map(|choice| choice.physics) == Some(physics)),
            "{physics:?}"
        );
        // An idle swimmer sinks; neither goes on along the ground.
        let rest = run.session.position();
        run.frames(60);
        let after = run.session.position();
        let travel = (after.x - rest.x).hypot(after.y - rest.y);
        assert!(travel < 0.01, "{physics:?}: {travel}");
    }
}

#[test]
fn a_scripts_keys_are_not_read_while_a_text_field_has_the_keyboard() {
    let [idle, held] = [ActSet::NONE, ActSet::of(&[Act::Forward, Act::Jump])].map(|acts| {
        let mut run = under_water_the_older_way();
        run.bench.typing = true;
        run.bench.script.acts = acts;
        run.frames(60).session.position()
    });
    assert_eq!(idle, held);
}

/// Puts a player at rest, on land or in water, in a state.
type Enter = fn(&mut Run);

/// Turns this option on, past the frame its choice takes to come in force.
fn choose(run: &mut Run, fix: Fix) {
    run.bench.qol.set(fix, true);
    let options = eq_client_core::movement::options(&run.bench.qol);
    run.bench.controls.choose_movement(options);
}

fn stun(run: &mut Run) {
    run.bench.news([WorldEvent::ControlAnswer(Admitted {
        session_id: SESSION,
        event: ControlAnswer::Stun {
            revision: 1,
            state: eq_client_core::control::StunState::Stunned,
        },
    })]);
}

/// A hop toward a bank under way.
fn wade(run: &mut Run) {
    run.bench.controls.water.shoreline.active = Some(shoreline::tests::hop(run.bench.now));
}

/// The states any player can be in, on land and in water.
const ANYWHERE: [(State, Enter); 10] = [
    (State::Detached, |run| run.bench.viewing.detached = true),
    (State::Stunned, stun),
    (State::NoGrant, |run| {
        run.bench.controls.granted.speed = None;
    }),
    (State::StunnedWalker, |run| {
        choose(run, Fix::WalkWhileWinded);
        stun(run);
        run.frames(20);
    }),
    (State::NotStanding, |run| {
        report_posture(&mut run.bench, eq_client_core::PostureState::Sitting);
    }),
    (State::Flying, |run| {
        choose(run, Fix::Fly);
        run.frames(20);
    }),
    (State::ScriptRoute, |run| {
        run.bench.script.walk = ScriptWalk::Routed;
    }),
    (State::OnLift, |run| {
        run.bench.controls.carrier.riding = Some((1, run.bench.now, 0.0));
    }),
    (State::Following, |run| {
        let friend = crate::bench::follow::target(50.0);
        let id = friend.spawn_id;
        run.bench.news([WorldEvent::Spawns(vec![friend])]);
        run.bench.online.world.select_target(Some(id));
        run.bench.controls.following = follow::start(&run.bench.online.world, true).ok();
    }),
    (State::OnBoat, |run| {
        let mut carriers = eq_client_core::movement::Carriers::default();
        carriers.observe(
            &WorldEvent::Spawns(vec![boat()]),
            eq_client_core::GameDialect::Titanium,
            run.bench.now,
        );
        run.bench.controls.carrier.boat = Some(boats::Riding {
            sample: carriers.latest(BOAT).unwrap().sample(),
            pose: WorldPosition::default(),
            position: run.session.position(),
        });
    }),
];

/// The states only a player on land can be in.
const ON_LAND: [(State, Enter); 11] = [
    (State::Shoreline, wade),
    (State::BoatPending, |run| {
        run.bench.controls.carrier.boat_pending = Some((run.bench.now, None));
    }),
    (State::GroundUnread, |run| {
        run.bench.client = InstalledClient::EqMac;
    }),
    (State::GroundUnread, |run| {
        run.bench.news([WorldEvent::Appearance {
            spawn_id: PLAYER,
            change: AppearanceChange::FlyMode(FlyMode::Levitating),
        }]);
    }),
    (State::Airborne, |run| {
        run.bench.collision = zone(5.0);
        run.frames(20);
    }),
    (State::Crouching, |run| {
        run.bench.controls.vertical.crouch = Some(Crouch::Over);
    }),
    (State::GrantArriving, |run| {
        let speeds = run.bench.controls.speeds();
        run.bench.controls.granted.straddle = Some((run.bench.now, speeds));
    }),
    (State::OtherSpeed, |run| {
        run.bench.qol.run_speed_multiplier = eq_client_core::movement::RunSpeedMultiplier::MAX;
    }),
    (State::NotForward, |run| run.bench.hold(&[Act::Back])),
    (State::Diagonal, |run| {
        run.bench.hold(&[Act::Forward, Act::StrafeLeft]);
    }),
    (State::LandingUntold, |run| {
        run.bench.controls.vertical.unreported = Some(FallCost::default());
    }),
];

/// The states only a swimmer can be in.
const IN_WATER: [(State, Enter); 9] = [
    (State::Shoreline, wade),
    (State::GroundFrame, |run| {
        run.bench.controls.ground = dry().bench.controls.ground;
    }),
    (State::GrantUnapplied, |run| {
        let mut speeds = run.bench.controls.speeds();
        speeds.units_per_second = Some(1.0);
        run.bench.controls.granted.straddle = Some((run.bench.now, speeds));
    }),
    (State::StrokeUnread, |run| {
        run.bench.viewing.look = 0.5;
        run.bench.hold(&[Act::Forward]);
        run.bench.keys.clear();
    }),
    (State::WaterJump, |run| {
        run.bench.controls.water.water_jump = Some(run.bench.now);
    }),
    (State::SurfaceHop, |run| {
        run.bench.controls.water.surface_hop_applied = Some(run.bench.now);
    }),
    (State::TappedBetween, |run| {
        run.bench.hold(&[Act::Forward]);
        run.bench.keys.release(ActSet::of(&[Act::Forward]));
    }),
    (State::JumpHeld, |run| run.bench.hold(&[Act::Jump])),
    (State::DuckHeld, |run| run.bench.hold(&[Act::Duck])),
];

#[test]
fn a_player_in_each_state_is_moved_by_the_ordinary_path_which_names_it() {
    let rows = ANYWHERE
        .into_iter()
        .flat_map(|row| [(dry as fn() -> Run, row), (under_water, row)])
        .chain(ON_LAND.into_iter().map(|row| (dry as fn() -> Run, row)))
        .chain(IN_WATER.into_iter().map(|row| (under_water as _, row)));
    for (scene, (state, enter)) in rows {
        let mut run = scene();
        // Nothing under way that would have to hand the player back first.
        run.bench.controls.ground.retire();
        run.bench.controls.water.floor_swim.retire();
        enter(&mut run);
        run.bench.frame(FRAME);
        let choice = run.bench.controls.physics.last().unwrap();
        assert_eq!(choice.physics, Physics::Ordinary, "{state:?}");
        assert_eq!(choice.why, Some(Why::State(state)));
    }
}

/// The states that keep the surface trial from a swimmer, besides the ones it
/// shares with the swim frames.
const AT_THE_SURFACE: [(State, Enter); 6] = [
    (State::WalksOnWater, |run| {
        run.bench.qol.set(Fix::JesusMode, true);
    }),
    (State::Shoreline, wade),
    (State::WaterJumpRecent, |run| {
        run.bench.controls.water.water_jump = Some(run.bench.now);
    }),
    (State::HopRecent, |run| {
        run.bench.controls.water.surface_hop_applied = Some(run.bench.now);
    }),
    (State::SurfaceIdle, |_| ()),
    (State::NotTravelling, |run| {
        run.bench.hold(&[Act::Forward, Act::Back]);
    }),
];

#[test]
fn a_swimmer_in_each_state_the_surface_trial_leaves_has_it_named() {
    for (state, enter) in AT_THE_SURFACE {
        let mut run = under_water();
        run.bench.controls.test.suppress_floor_swim = true;
        run.bench.controls.water.floor_swim.retire();
        enter(&mut run);
        run.bench.frame(FRAME);
        let choice = run.bench.controls.physics.last().unwrap();
        assert_eq!(choice.physics, Physics::Ordinary, "{state:?}");
        assert_eq!(choice.surface, Some(Why::State(state)));
    }
}

#[test]
fn a_frame_without_a_clock_is_not_ready_for_either_frame() {
    for scene in [dry as fn() -> Run, under_water] {
        let mut run = scene();
        run.bench.controls.ground.retire();
        run.bench.controls.water.floor_swim.retire();
        run.bench.now += Duration::from_millis(100);
        run.bench.controls.test.now = Some(run.bench.now);
        run.bench.delta = None;
        run.bench.update();
        let choice = run.bench.controls.physics.last().unwrap();
        assert_eq!(choice.why, Some(Why::State(State::NotReady)));
    }
}

#[test]
fn melee_positioning_that_waits_to_move_the_player_is_named() {
    let mut bench = crate::bench::melee_gate::attacking_ahead();
    bench.frame(Duration::from_millis(100));
    let choice = bench.controls.physics.last().unwrap();
    assert_eq!(choice.physics, Physics::Ordinary);
    assert_eq!(choice.why, Some(Why::State(State::MeleeWaiting)));
}

#[test]
fn swim_frames_end_at_a_zone_line() {
    let mut run = under_water();
    run.autorun().frames(60);
    assert!(run.bench.controls.water.floor_swim.active());
    run.bench.online.regions =
        ZoneRegions::test_zone_line_slab(-1000.0, 1000.0, ZoneLine::Reference(7));
    run.bench.frame(FRAME);
    assert!(!run.bench.controls.water.floor_swim.active());
}

/// The reason a choice gives is the swim frame's in water and the ground
/// frame's on land. These two keep each to its own.
#[test]
fn a_swimmer_on_the_bed_never_takes_a_ground_frame_nor_a_walker_a_swim_frame() {
    let mut on_the_bed = Run::new(zone(-20.0), -17.0);
    on_the_bed.bench.controls.test.suppress_floor_swim = true;
    let mut walker = dry();
    walker.bench.controls.test.suppress_ground = true;
    for run in [&mut on_the_bed, &mut walker] {
        run.autorun().frames(60);
        assert_eq!(run.physics(), Some(Physics::Ordinary));
        assert!(!run.bench.controls.ground.active());
        assert!(!run.bench.controls.water.floor_swim.active());
    }
}

#[test]
fn a_jump_takes_a_runner_from_the_ground_frames() {
    let mut run = dry();
    run.autorun().frames(60);
    assert_eq!(run.physics(), Some(Physics::Ground));
    run.frames.clear();
    run.bench.hold(&[Act::Jump]);
    run.frames(1);
    run.bench.release();
    run.frames(20);
    let jumping = Some(Why::State(State::Jumping));
    assert!(
        run.frames
            .iter()
            .any(|(choice, _)| choice.is_some_and(|choice| choice.why == jumping))
    );
}

#[test]
fn a_script_moves_the_player_as_the_held_keys_do() {
    for (scene, physics) in [
        (dry as fn() -> Run, Physics::Ground),
        (under_water, Physics::Swim),
    ] {
        for acts in [
            &[Act::Forward][..],
            &[Act::Back],
            &[Act::StrafeLeft],
            &[Act::TurnLeft],
            &[Act::Forward, Act::TurnRight],
            &[Act::Forward, Act::StrafeRight],
        ] {
            let [keys, script] = [false, true].map(|scripted| {
                let mut run = scene();
                if scripted {
                    run.bench.script.active = true;
                    run.bench.script.steers = true;
                    run.bench.script.acts = ActSet::of(acts);
                } else {
                    run.bench.hold(acts);
                }
                run.frames(100);
                run.bench.release();
                run.bench.script.acts = ActSet::NONE;
                run.frames(60);
                run
            });
            assert!(keys.frames == script.frames, "{physics:?} {acts:?}");
            assert_ne!(
                script.frames[0].1,
                script.session.position(),
                "{physics:?} {acts:?}"
            );
        }
    }
}

#[test]
fn a_script_faces_the_player_on_the_path_that_moves_them() {
    for (scene, physics) in [
        (dry as fn() -> Run, Physics::Ground),
        (under_water, Physics::Swim),
    ] {
        for acts in [&[][..], &[Act::Forward]] {
            for goal in [128.0, 390.0] {
                let mut run = scene();
                let start = run.session.position();
                run.bench.script.active = true;
                run.bench.script.steers = true;
                run.bench.script.acts = ActSet::of(acts);
                run.bench.script.faces = Some(goal);
                run.frames(300);
                run.bench.script.faces = None;
                run.frames(30);
                let end = run.session.position();
                let case = format!("{physics:?} {acts:?} {goal}");
                assert!((end.heading - goal).abs() < 0.01, "{case}: {end:?}");
                assert!(
                    run.frames
                        .iter()
                        .all(|(choice, _)| choice.map(|choice| choice.physics) == Some(physics)),
                    "{case}"
                );
                let travel = (end.x - start.x).hypot(end.y - start.y);
                assert_eq!(travel > 1.0, !acts.is_empty(), "{case}: {travel}");
            }
        }
    }
}

/// Level ground at this height from `near` to `far` along the way a player
/// facing heading 384 goes, and as wide to either side.
fn stretch(near: f32, far: f32, height: f32) -> Vec<[[f32; 3]; 3]> {
    let along = Vec3::from_array(eq_client_core::render_vector([-1.0, 0.0, 0.0]));
    let side = Vec3::Y.cross(along) * 50.0;
    let [a, b, c, d] = [
        along * near - side,
        along * far - side,
        along * far + side,
        along * near + side,
    ]
    .map(|corner| (corner + Vec3::Y * height).to_array());
    vec![[a, b, c], [a, c, d]]
}

/// Where a player who walks from one dock over a ship to the next is, frame
/// by frame, by what moves them and whether they ride the ship.
fn cross_a_ship(scripted: bool) -> Vec<(Option<Choice>, WorldPosition, bool)> {
    use eq_client_core::movement::{CollisionInstance, CollisionMesh};
    // Two docks and the ship's deck between them, over deep water.
    let mut docks = stretch(-20.0, 30.0, 10.0);
    docks.extend(stretch(50.0, 120.0, 10.0));
    docks.extend(stretch(-200.0, 200.0, -40.0));
    let mut collision = CollisionWorld::new(docks)
        .unwrap()
        .with_liquids(Water)
        .with_swim_origin(3.0);
    let deck = CollisionMesh::new(stretch(30.0, 50.0, 10.0)).unwrap();
    collision.set_spawn_instances(vec![(
        BOAT,
        CollisionInstance::new(std::sync::Arc::new(deck), Vec3::ZERO, Quat::IDENTITY)
            .unwrap()
            .with_spawn_kind(eq_client_core::SpawnKind::Npc),
    )]);
    let mut run = Run::new(collision, 13.0);
    let mut carriers = eq_client_core::movement::Carriers::default();
    let spawned = WorldEvent::Spawns(vec![boat()]);
    let observed = carriers.observe(
        &spawned,
        eq_client_core::GameDialect::Titanium,
        run.bench.now,
    );
    run.bench.news([spawned, WorldEvent::Carriers(observed)]);
    let ship = carriers.latest(BOAT).unwrap().sample();
    if scripted {
        run.bench.script.active = true;
        run.bench.script.steers = true;
        run.bench.script.acts = ActSet::of(&[Act::Forward]);
    } else {
        run.bench.hold(&[Act::Forward]);
    }
    (0..180)
        .map(|_| {
            // The worker names the ship's report before each step it checks.
            run.session
                .allow_carrier(Some((ship, WorldPosition::default())));
            run.frames(1);
            let (choice, position) = *run.frames.last().unwrap();
            let controls = &run.bench.controls;
            let rides = controls.carrier.boat.or(controls.ground.carrier());
            (choice, position, rides.is_some())
        })
        .collect()
}

#[test]
fn a_script_walks_from_a_dock_over_a_ship_to_the_next_dock_as_a_player_does() {
    let [keys, script] = [false, true].map(cross_a_ship);
    assert_eq!(keys, script);
    assert!(
        script
            .iter()
            .all(|(choice, ..)| choice.map(|choice| choice.physics) == Some(Physics::Ground))
    );
    // On the ship from one dock's edge to the other's, at one height.
    for (_, position, rides) in &script {
        let gone = -position.x;
        assert_eq!(*rides, (30.0..50.0).contains(&gone), "{position:?}");
        assert!((position.z - 13.0).abs() < 0.01, "{position:?}");
    }
    assert!(script.last().unwrap().1.x < -60.0);
}
