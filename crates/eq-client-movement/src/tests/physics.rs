//! Which physics moves the player, by the choice the frames themselves note,
//! and that no window or text field changes it. Every sample passes the
//! session's own guard before it is answered.
use super::surface::Water;
use super::*;
use crate::bench::boat::{BOAT, boat};
use crate::bench::{PLAYER, SESSION, ScriptWalk, floor};
use crate::choice::{Choice, Why};
use eq_client_core::movement::physics::{Physics, State};
use eq_client_core::{StepCommand, WorldEvent, WorldPosition, movement::MotionCommand};
use eq_network_game::movement::MotionSession;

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
                    .map(|_| ());
                (request, sent)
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
const ON_LAND: [(State, Enter); 9] = [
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
    (State::ScriptKeys, |run| {
        run.bench.script.acts = ActSet::of(&[Act::Forward]);
    }),
    (State::ScriptFaces, |run| {
        run.bench.script.faces = Some(384.0);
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
const IN_WATER: [(State, Enter); 5] = [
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
