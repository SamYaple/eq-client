use crate::keys::Act;
#[path = "levitation_tests.rs"]
mod levitation_tests;
#[path = "sit_tests.rs"]
mod sit_tests;
use eq_client_core::money::CoinAnswer;
use eq_client_core::movement::MotionAnswer;
use eq_client_core::stamp::Stamp;
use eq_client_core::stamp::Stamped;
use eq_client_core::{inventory::InventoryAnswer, stamp::Admitted};
use eq_client_core::{
    movement::{Liquid, Liquids},
    options::Level,
};

/// Ankle-deep water over the ground at height zero: too shallow to swim in,
/// and enough to keep a walker off the ground frames, whose steps are not
/// read for water. Tests of the ordinary samples stand their player in it.
struct AnkleDeep;

impl Liquids for AnkleDeep {
    fn liquid_at(&self, point: Vec3) -> Option<Liquid> {
        (point.y < 0.5).then_some(Liquid::Water)
    }
    fn passes_through(&self, from: Vec3, to: Vec3, liquid: Liquid) -> bool {
        liquid == Liquid::Water && from.y.min(to.y) < 0.5
    }
    fn segment_known(&self, _: Vec3, _: Vec3) -> bool {
        true
    }
    fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn Liquids>> {
        Some(Box::new(Self))
    }
}

/// `world` with [`AnkleDeep`] water over it.
pub(crate) fn ankle_deep(
    world: eq_client_core::movement::CollisionWorld,
) -> eq_client_core::movement::CollisionWorld {
    world.with_liquids(AnkleDeep)
}

/// Keeps `app`'s player on the ordinary samples over dry ground, where an
/// installed `RoF2` client leaves them. The ground frames have tests of their
/// own in `ground_tests`.
pub(crate) fn ordinary_samples(app: &mut App) {
    app.world_mut()
        .resource_mut::<Controls>()
        .test
        .suppress_ground = true;
}

/// Whether a still Titanium body stays where it is with no key held.
fn rests(
    body: &eq_client_core::movement::AirborneController,
    world: &eq_client_core::movement::CollisionWorld,
    feet: Vec3,
) -> bool {
    let physics = climbing(
        physics(InstalledClient::Titanium, None),
        InstalledClient::Titanium,
        &HUMAN,
    );
    body.at_rest(world, feet, physics, HUMAN.height, false)
}

#[test]
fn a_rider_is_carried_up_through_an_overhead_surface_and_sinks_with_the_lift() {
    use eq_client_core::doors::{Door, DoorTable, DoorUpdate};
    use eq_client_core::movement::{CollisionMesh, CollisionWorld};
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };
    let deck = |y: f32| {
        Arc::new(
            CollisionMesh::new([
                [[-5.0, y, -5.0], [5.0, y, 5.0], [5.0, y, -5.0]],
                [[-5.0, y, -5.0], [-5.0, y, 5.0], [5.0, y, 5.0]],
            ])
            .unwrap(),
        )
    };
    let start = Instant::now();
    let mut doors = DoorTable::default();
    doors.apply(
        &DoorUpdate::Spawn(vec![Door {
            id: 4,
            model: "LIFT".into(),
            position: eq_client_core::WorldPosition::default(),
            incline: 0,
            size: 100,
            open_type: 59,
            state_at_spawn: 0,
            invert_state: 0,
            parameter: 90,
            action: None,
        }]),
        start,
    );
    doors.apply(&DoorUpdate::Move { id: 4, action: 2 }, start);
    let mut reach = crate::doors::LiftReach::default();
    reach.0.insert(4, (Vec3::ZERO, 310.0));
    // The zone has a surface over the shaft that the risen lift's floor
    // ends 2.5 below, inside a standing body, as at the Kelethin lift.
    let mut world = CollisionWorld::new([
        [[-50.0, 0.0, -50.0], [50.0, 0.0, 50.0], [50.0, 0.0, -50.0]],
        [[-50.0, 0.0, -50.0], [-50.0, 0.0, 50.0], [50.0, 0.0, 50.0]],
        [[-5.0, 92.5, -5.0], [5.0, 92.5, -5.0], [5.0, 92.5, 5.0]],
        [[-5.0, 92.5, -5.0], [5.0, 92.5, 5.0], [-5.0, 92.5, 5.0]],
    ])
    .unwrap();
    let solid = eq_client_core::doors::Solidity::BOTH;
    // Riding from the bottom, the last sample at 8 s with the floor at
    // 72 and the body's top under the surface; the lift arrives at 10 s.
    let since = start + Duration::from_secs(8);
    let top = start + Duration::from_secs(11);
    let ride = super::ride(Some(&reach.0), &doors, Some((4, since)), top);
    assert_eq!(ride.carried, Some(4));
    assert!((ride.rise - 18.0).abs() < 0.01, "{ride:?}");
    let feet = Vec3::new(2.0, 72.0 + ride.rise, -1.0);
    world.set_door_obstacles_with(vec![(4, deck(90.0), solid)]);
    // Stood on the lift's floor at rest, with the surface in the body.
    let still = eq_client_core::movement::AirborneController::default();
    assert!(world.clearance(feet, 6.0, 0.0).is_some_and(|c| c <= 0.0));
    assert_eq!(super::lift_support(&world, &reach.0, feet), Some(4));
    assert!(rests(&still, &world, feet));
    // When it returns the rider falls with it, past nothing of the
    // zone's, onto its floor below.
    let down = start + Duration::from_secs(31);
    let sinking = super::ride(Some(&reach.0), &doors, Some((4, top)), down);
    assert!(sinking.sinking);
    world.set_door_obstacles_with(vec![(4, deck(80.0), solid)]);
    assert!(!rests(&still, &world, feet));
    let landing = Vec3::new(feet.x, 80.0, feet.z);
    assert_eq!(super::lift_support(&world, &reach.0, landing), Some(4));
}

#[test]
fn a_walk_up_and_down_stairs_and_across_a_slope_never_rests_in_the_air() {
    // 6.648: feet that an ordinary walk's step leaves on the ground are on
    // it at rest, and a walk that stops rests on a floor: nothing on stairs
    // or a slope flickers between standing and falling.
    use eq_client_core::movement::{AirborneController, CollisionWorld};
    let titanium = climbing(
        physics(InstalledClient::Titanium, None),
        InstalledClient::Titanium,
        &HUMAN,
    );
    let quad = |x0: f32, x1: f32, y0: f32, y1: f32| {
        [
            [[x0, y0, -10.0], [x1, y1, 10.0], [x1, y1, -10.0]],
            [[x0, y0, -10.0], [x0, y0, 10.0], [x1, y1, 10.0]],
        ]
    };
    // Ten treads 1 deep and 0.75 high, up to a landing, with risers.
    let mut stairs = Vec::new();
    for tread in 0..10u8 {
        let x = f32::from(tread);
        let y = 0.75 * x;
        stairs.extend(quad(x, x + 1.0, y, y));
        stairs.push([[x, y - 0.75, -10.0], [x, y, -10.0], [x, y, 10.0]]);
        stairs.push([[x, y - 0.75, -10.0], [x, y, 10.0], [x, y - 0.75, 10.0]]);
    }
    stairs.extend(quad(-20.0, 0.0, 0.0, 0.0));
    stairs.extend(quad(10.0, 30.0, 7.5, 7.5));
    // A 30 degree slope.
    let rise = 20.0 * 30.0_f32.to_radians().tan();
    let slope = quad(-20.0, 20.0, -rise / 2.0, rise / 2.0).to_vec();
    for (name, triangles, from, to) in [
        ("stairs", stairs, Vec3::new(-2.0, 0.0, 0.0), 12.0),
        (
            "slope",
            slope,
            Vec3::new(-15.0, -0.75 * rise / 2.0, 0.0),
            15.0,
        ),
    ] {
        let world = CollisionWorld::new(triangles).unwrap();
        let on_floor = |x: f32| {
            Vec3::new(
                x,
                world.ground(Vec3::new(x, 20.0, 0.0), 0.0, 40.0).unwrap(),
                0.0,
            )
        };
        for direction in [1.0_f32, -1.0] {
            let mut airborne = AirborneController::default();
            let mut feet = on_floor(if direction > 0.0 { from.x } else { to });
            let mut grounded_steps = 0;
            for step in 0..80 {
                feet = super::fall_step(
                    &mut airborne,
                    &world,
                    titanium,
                    Some(titanium.reach()),
                    feet,
                    Vec3::X * 0.3 * direction,
                    0.1,
                    HUMAN.height,
                    false,
                );
                // A step the controller ends on the ground is on it
                // at rest too: no stand and fall flicker. A step off a
                // riser deeper than the tolerance falls, as before.
                let grounded = airborne.velocity() == 0.0 && airborne.peak().is_none();
                grounded_steps += usize::from(grounded);
                assert!(
                    !grounded || rests(&airborne, &world, feet),
                    "{name} {direction} step {step}: {feet:?}"
                );
            }
            assert!(grounded_steps > 40, "{name} {direction}: {grounded_steps}");
            // Stopped, it rests on a floor.
            for _ in 0..20 {
                feet = super::fall_step(
                    &mut airborne,
                    &world,
                    titanium,
                    Some(titanium.reach()),
                    feet,
                    Vec3::ZERO,
                    0.1,
                    HUMAN.height,
                    false,
                );
            }
            assert!(
                rests(&airborne, &world, feet),
                "{name} {direction} at rest: {feet:?}"
            );
        }
    }
}

#[test]
fn held_movement_and_prediction_continue_through_run_speed_changes() {
    let (mut app, receiver) = app();
    app.init_resource::<crate::options::MovementSync>()
        .add_systems(Update, crate::options::tell_choices.before(input));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    // Establish this admission's default options before starting to run.
    app.update();
    while receiver.try_recv().is_ok() {}
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyW);
    app.update();
    let move_sample = || match receiver.try_recv().unwrap() {
        ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(sample),
        }) => stamp.on(sample),
        command => panic!("expected movement, got {command:?}"),
    };
    let change_speed = |app: &mut App, percent| {
        app.world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .set_level(Level::RunSpeed, percent);
        app.update();
        let ClientCommand::Motion(Stamped {
            stamp: Stamp { session_id: 11, .. },
            command:
                MotionCommand::Options {
                    request_id,
                    options,
                    ..
                },
        }) = receiver.try_recv().unwrap()
        else {
            panic!("expected speed change");
        };
        assert_eq!(options.run_speed_multiplier.percent(), percent);
        (request_id, options)
    };
    let check_speed = |app: &App,
                       from: &Stamped<MovementRequest>,
                       to: &Stamped<MovementRequest>,
                       speed: f32| {
        let controls = app.world().resource::<Controls>();
        assert!(controls.display.visual.is_some());
        assert!(
            (from.command.position.x - to.command.position.x - speed * controls.sample.sent_span)
                .abs()
                < 0.001
        );
    };
    let first = move_sample();
    accept(&mut app, &first);
    let (request_id, options) = change_speed(&mut app, 140);
    let pending = move_sample();
    check_speed(&app, &first, &pending, 6.0);

    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [eq_client_core::WorldEvent::MotionAnswer(Admitted {
            session_id: 11,
            event: MotionAnswer::OptionsApplied {
                request_id,
                options,
            },
        })],
    );
    app.update();
    assert!(receiver.try_recv().is_err());
    assert_eq!(
        app.world().resource::<Controls>().sample.held,
        Some(Held::Waiting)
    );
    accept(&mut app, &pending);
    app.update();
    let boosted = move_sample();
    check_speed(&app, &pending, &boosted, 8.4);
    accept(&mut app, &boosted);

    change_speed(&mut app, 100);
    let lowered = move_sample();
    check_speed(&app, &boosted, &lowered, 6.0);
}
/// A size 6 human, standing 3.75 above its feet.
const HUMAN: super::PlayerBody = super::PlayerBody {
    feet_offset: 3.75,
    height: 6.0,
    size: 6.0,
};

/// The twelve triangles of an axis-aligned box from `low` to `high`.
fn solid_box(low: Vec3, high: Vec3) -> Vec<[[f32; 3]; 3]> {
    let corner = |x: bool, y: bool, z: bool| {
        [
            if x { high.x } else { low.x },
            if y { high.y } else { low.y },
            if z { high.z } else { low.z },
        ]
    };
    let face = |a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]| [[a, b, c], [a, c, d]];
    let mut triangles = Vec::new();
    for (a, b, c, d) in [
        // Top and bottom.
        (
            (false, true, false),
            (false, true, true),
            (true, true, true),
            (true, true, false),
        ),
        (
            (false, false, false),
            (true, false, false),
            (true, false, true),
            (false, false, true),
        ),
        // The four sides.
        (
            (false, false, false),
            (false, true, false),
            (true, true, false),
            (true, false, false),
        ),
        (
            (false, false, true),
            (true, false, true),
            (true, true, true),
            (false, true, true),
        ),
        (
            (false, false, false),
            (false, false, true),
            (false, true, true),
            (false, true, false),
        ),
        (
            (true, false, false),
            (true, true, false),
            (true, true, true),
            (true, false, true),
        ),
    ] {
        let pick = |(x, y, z): (bool, bool, bool)| corner(x, y, z);
        triangles.extend(face(pick(a), pick(b), pick(c), pick(d)));
    }
    triangles
}

use super::*;

#[test]
fn a_tired_jump_says_so_and_does_not_crouch() {
    let (mut app, receiver) = standing_jump(InstalledClient::Titanium);
    app.insert_resource(crate::hud::HudState {
        resource_estimate: Some((0, 500)),
        ..Default::default()
    });
    app.update();
    assert_eq!(stances_and_jump(&receiver), (Vec::new(), false));
    assert_eq!(app.world().resource::<Controls>().vertical.crouch, None);
    let said = app
        .world()
        .resource::<crate::chat::ChatState>()
        .history
        .lines(eq_client_core::chat::ChatTab::System)
        .into_iter()
        .any(|(_, line)| line.message.text.contains("too tired to jump"));
    assert!(said);
}

#[test]
fn a_jump_takes_a_tenth_of_the_maximum_endurance_at_most_50_at_take_off() {
    assert_eq!(jump_endurance(300), 30);
    assert_eq!(jump_endurance(500), 50);
    assert_eq!(jump_endurance(2_000), 50);
    assert_eq!(jump_endurance(9), 0);
    let (mut app, receiver) = standing_jump(InstalledClient::Titanium);
    app.insert_resource(crate::hud::HudState {
        resource_estimate: Some((0, 300)),
        ..Default::default()
    });
    crate::online::testing::resources(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        0,
        200,
    );
    app.update();
    report_posture(&mut app, eq_client_core::PostureState::Ducking);
    let earlier = Instant::now()
        .checked_sub(Duration::from_millis(1))
        .unwrap();
    app.world_mut().resource_mut::<Controls>().vertical.crouch = Some(Crouch::Until(earlier));
    app.update();
    assert_eq!(
        stances_and_jump(&receiver),
        (vec![Posture::Ducking, Posture::Standing], true)
    );
    let shown = |app: &App| {
        app.world()
            .resource::<online::OnlineState>()
            .world()
            .vitals()
            .endurance
    };
    assert_eq!(shown(&app), Some(170));
    // The server's next report replaces it.
    crate::online::testing::resources(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        0,
        175,
    );
    assert_eq!(shown(&app), Some(175));
}

#[test]
fn a_crouched_jump_launches_ducked_after_a_silently_refused_stand() {
    let (mut app, receiver) = standing_jump(InstalledClient::Titanium);
    let world = CollisionWorld::new(flat_surface(0.0).into_iter().chain(solid_box(
        Vec3::new(-20.0, 6.0, -20.0),
        Vec3::new(20.0, 7.0, 20.0),
    )))
    .unwrap();
    app.insert_resource(crate::Collision(Some(world)));
    app.add_systems(Update, crate::posture::refresh.before(super::input));
    let spawn_id = app
        .world()
        .resource::<online::OnlineState>()
        .world()
        .player()
        .unwrap()
        .spawn_id;
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [eq_client_core::WorldEvent::Posture {
            spawn_id,
            posture: eq_client_core::PostureState::Ducking,
        }],
    );
    app.world_mut().resource_mut::<Controls>().vertical.crouch = Some(Crouch::Until(
        Instant::now()
            .checked_sub(Duration::from_millis(1))
            .unwrap(),
    ));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
    let sent: Vec<_> = receiver.try_iter().collect();
    assert!(
        sent.iter().any(|command| matches!(
            command,
            ClientCommand::Posture(Stamped {
                command: PostureCommand::Jump {
                    posture: JumpPosture::Keep,
                    ..
                },
                ..
            })
        )),
        "{sent:?}"
    );
    assert!(
        !sent.iter().any(|command| matches!(
            command,
            ClientCommand::Posture(Stamped {
                command: PostureCommand::Set { .. },
                ..
            })
        )),
        "{sent:?}"
    );
    assert!(app.world().resource::<Controls>().vertical.jump.is_none());
    assert_eq!(
        app.world()
            .resource::<online::OnlineState>()
            .world()
            .posture(spawn_id),
        Some(eq_client_core::PostureState::Ducking)
    );
}

/// The session refuses a jump made too soon after the last one by their
/// commands' stamps, so the client counts the spacing from the same moment.
#[test]
fn a_jump_is_spaced_from_its_own_commands_stamp() {
    let (mut app, receiver) = standing_jump(InstalledClient::Titanium);
    app.update();
    report_posture(&mut app, eq_client_core::PostureState::Ducking);
    let earlier = Instant::now()
        .checked_sub(Duration::from_millis(1))
        .unwrap();
    app.world_mut().resource_mut::<Controls>().vertical.crouch = Some(Crouch::Until(earlier));
    app.update();
    let made = receiver
        .try_iter()
        .find_map(|command| match command {
            ClientCommand::Posture(Stamped {
                stamp,
                command: PostureCommand::Jump { .. },
            }) => Some(stamp.created),
            _ => None,
        })
        .expect("the jump is sent");
    let last = app.world().resource::<Controls>().vertical.last_jump;
    assert!(last.is_some_and(|last| last >= made));
}

#[test]
fn ducked_running_jump_launches_under_a_low_ceiling_for_keys_and_scripts() {
    use eq_client_core::{GameDialect, PostureState};
    for (client, generation) in [
        (InstalledClient::Titanium, GameDialect::Titanium),
        (InstalledClient::EqMac, GameDialect::EqMac),
    ] {
        for scripted in [false, true] {
            let (mut app, receiver) = standing_jump(client);
            online::testing::generation(
                &mut app.world_mut().resource_mut::<online::OnlineState>(),
                generation,
            );
            report_posture(&mut app, PostureState::Ducking);
            let collision = CollisionWorld::new(flat_surface(0.0).into_iter().chain(solid_box(
                Vec3::new(-20.0, 6.0, -20.0),
                Vec3::new(20.0, 7.0, 20.0),
            )))
            .unwrap();
            app.insert_resource(Collision(Some(collision)));
            app.add_systems(Update, crate::posture::refresh.before(super::input));
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
            if scripted {
                crate::script::Script::press_keys_for_test(
                    &mut app,
                    &[KeyCode::ArrowUp, KeyCode::Space],
                );
            } else {
                let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
                keys.press(KeyCode::ArrowUp);
                keys.press(KeyCode::Space);
            }
            app.update();
            let sent: Vec<_> = receiver.try_iter().collect();
            assert!(
                sent.iter().any(|command| matches!(
                    command,
                    ClientCommand::Posture(Stamped {
                        command: PostureCommand::Jump {
                            posture: JumpPosture::Keep,
                            ..
                        },
                        ..
                    })
                )),
                "{client:?} script={scripted}: {sent:?}"
            );
            assert!(
                !sent.iter().any(|command| matches!(
                    command,
                    ClientCommand::Posture(Stamped {
                        command: PostureCommand::Set { .. },
                        ..
                    })
                )),
                "{sent:?}"
            );
            assert_eq!(
                app.world()
                    .resource::<online::OnlineState>()
                    .world()
                    .posture(7),
                Some(PostureState::Ducking)
            );
        }
    }
}

/// The app of [`app`] for this installed client, the player standing
/// still on its floor where the session takes jumps, holding Jump.
pub(super) fn standing_jump(client: InstalledClient) -> (App, mpsc::Receiver<ClientCommand>) {
    let (mut app, _) = app();
    let (sender, receiver) = mpsc::sync_channel(16);
    app.insert_resource(crate::outbox::Outbox::new(Some(sender)));
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = client;
    app.world_mut().resource_mut::<Controls>().vertical.airborne =
        Some(AirborneController::default());
    let mut state = app.world_mut().resource_mut::<online::OnlineState>();
    let player = state.world().player().unwrap().clone();
    crate::online::testing::news(
        &mut state,
        [eq_client_core::WorldEvent::Entered {
            capabilities: eq_client_core::Capability::ALL.to_vec(),
            choices: Vec::new(),
            session_id: 11,
            zone: "qeytoqrg".into(),
            player: Box::new(player),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    crate::online::testing::connect(&mut state, true);
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.reset_all();
    keys.press(KeyCode::Space);
    (app, receiver)
}

/// Requested stances, including a jump's stand decision, and jump intent.
fn stances_and_jump(receiver: &mpsc::Receiver<ClientCommand>) -> (Vec<Posture>, bool) {
    let sent: Vec<ClientCommand> = receiver.try_iter().collect();
    let stances = sent
        .iter()
        .filter_map(|command| match command {
            ClientCommand::Posture(Stamped {
                command: PostureCommand::Set { posture, .. },
                ..
            }) => Some(*posture),
            ClientCommand::Posture(Stamped {
                command:
                    PostureCommand::Jump {
                        posture: JumpPosture::StandIfDucked,
                        ..
                    },
                ..
            }) => Some(Posture::Standing),
            _ => None,
        })
        .collect();
    let jumped = sent.iter().any(|command| {
        matches!(
            command,
            ClientCommand::Posture(Stamped {
                command: PostureCommand::Jump { .. },
                ..
            })
        )
    });
    (stances, jumped)
}

use std::sync::mpsc;

#[test]
fn a_failed_script_run_stops_autorun_and_a_stopped_or_completed_one_does_not() {
    use crate::script::{Phase, RunStatus};
    for (phase, runs_on) in [
        (Phase::Failed, false),
        (Phase::Stopped, true),
        (Phase::Completed, true),
    ] {
        let mut app = App::new();
        app.init_resource::<Controls>()
            .add_systems(Update, stop_autorun_after_failed_script);
        app.world_mut().resource_mut::<Controls>().choices.autorun = true;
        app.update();
        assert!(
            app.world().resource::<Controls>().choices.autorun,
            "no run yet"
        );
        app.insert_resource(RunStatus::ended(phase));
        app.update();
        assert_eq!(
            app.world().resource::<Controls>().choices.autorun,
            runs_on,
            "{phase:?}"
        );
        // The player latches it again after the run: the old outcome
        // no longer takes it off.
        app.world_mut().resource_mut::<Controls>().choices.autorun = true;
        app.update();
        assert!(
            app.world().resource::<Controls>().choices.autorun,
            "{phase:?} later"
        );
    }
}

fn flat_surface(y: f32) -> [[[f32; 3]; 3]; 2] {
    [
        [[-20.0, y, -20.0], [20.0, y, 20.0], [20.0, y, -20.0]],
        [[-20.0, y, -20.0], [-20.0, y, 20.0], [20.0, y, 20.0]],
    ]
}

fn app() -> (App, mpsc::Receiver<ClientCommand>) {
    let (mut app, receiver) = fixture();
    app.add_systems(Update, (input, spend_endurance).chain());
    (app, receiver)
}

pub(crate) fn age_pending(app: &mut App) -> Instant {
    let created = Instant::now().checked_sub(MOVE_RESULT_WAIT).unwrap();
    app.world_mut()
        .resource_mut::<Controls>()
        .sample
        .pending
        .as_mut()
        .unwrap()
        .created = created;
    created
}

/// The fixture body's Titanium walk climb: a human standing 3 high.
pub(super) fn fixture_climb() -> f32 {
    eq_client_assets::falls::TITANIUM.walk_climb(eq_client_assets::falls::EdgeBody {
        race: 1,
        stand_height: 3.0,
        size: 6.0,
        lifted: true,
    })
}

fn scripted_drop_app(
    allowed: bool,
    enabled: bool,
    walk: bool,
) -> (App, mpsc::Receiver<ClientCommand>, Vec3) {
    let (mut app, receiver) = app();
    let upper = [
        [
            [-100.0, 53.0, -100.0],
            [100.0, 53.0, 0.0],
            [100.0, 53.0, -100.0],
        ],
        [
            [-100.0, 53.0, -100.0],
            [-100.0, 53.0, 0.0],
            [100.0, 53.0, 0.0],
        ],
    ];
    app.insert_resource(Collision(Some(
        CollisionWorld::new(
            flat_surface(0.0)
                .map(|triangle| triangle.map(|[x, y, z]| [x * 10., y, z * 10.]))
                .into_iter()
                .chain(upper),
        )
        .unwrap(),
    )));
    // The footprint still has support, but this first actual input, at its
    // slowest too, leaves it. Merely crossing the center is harmless.
    let start = Vec3::new(0.0, 56.0, 0.39);
    assert!(
        app.world()
            .resource::<Collision>()
            .0
            .as_ref()
            .unwrap()
            .support(start - Vec3::Y * 3.0)
            .is_some()
    );
    let world = app.world_mut();
    world
        .query_filtered::<&mut Transform, With<Player>>()
        .single_mut(world)
        .unwrap()
        .translation = start;
    let mut player = world
        .resource::<online::OnlineState>()
        .world()
        .player()
        .unwrap()
        .clone();
    player.position = world_position(start.to_array(), 384.0);
    online::testing::admit(&mut world.resource_mut::<online::OnlineState>(), 11, player);
    world.resource_mut::<online::OnlineState>().enabled = enabled;
    world
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = InstalledClient::Titanium;
    world.resource_mut::<Controls>().vertical.airborne = Some(AirborneController::default());
    world
        .insert_resource(crate::script::Script::new(Vec::new()).drop_guard_for_test(allowed, walk));
    (app, receiver, start)
}

#[test]
fn an_actual_script_drop_refusal_names_the_current_run() {
    let (mut app, _receiver, _) = scripted_drop_app(false, true, false);
    app.update();
    let report = app
        .world()
        .resource::<Controls>()
        .sample
        .script_drop_refused
        .clone()
        .unwrap();
    let mut script = app.world_mut().resource_mut::<crate::script::Script>();
    assert!(std::sync::Arc::ptr_eq(
        &report.0,
        script.drop_policy().unwrap().0
    ));
    assert!(report.2.starts_with("drop too high"));
    assert_eq!(
        script.drop_response(Some(&report)),
        Some(crate::script::DropResponse::FindRoute)
    );
    assert_eq!(
        script.drop_response(Some(&report)),
        None,
        "the same refusal restarted its search"
    );
    let next = (
        std::sync::Arc::clone(&report.0),
        report.1 + Duration::from_millis(1),
        report.2,
    );
    assert_eq!(
        script.drop_response(Some(&next)),
        Some(crate::script::DropResponse::Stop(report.2))
    );
}

#[test]
fn explicit_drop_consent_refuses_unknown_native_damage() {
    let (mut app, _, start) = scripted_drop_app(true, true, false);
    {
        let mut online = app.world_mut().resource_mut::<online::OnlineState>();
        hold_drop(&mut online, 1_500, std::iter::empty());
        online::testing::news(
            &mut online,
            [eq_client_core::WorldEvent::CoinAnswer(Admitted {
                session_id: 11,
                event: CoinAnswer::PurseUncertain,
            })],
        );
        assert!(online.world().fall_weight().is_none());
    }
    let body = PlayerBody {
        feet_offset: 3.0,
        height: 6.0,
        size: 6.0,
    };
    let physics = walking(
        physics(InstalledClient::Titanium, None),
        InstalledClient::Titanium,
        &body,
        1,
        (true, false),
    );
    let collision = app.world().resource::<Collision>().0.as_ref().unwrap();
    let online = app.world().resource::<online::OnlineState>();
    let result = crate::script::drops::input(
        collision,
        online.world(),
        InstalledClient::Titanium,
        None,
        crate::script::drops::Probe {
            feet: start - Vec3::Y * body.feet_offset,
            delta: Vec3::Z * 1.5,
            seconds: 0.05,
            height: body.height,
            jump: None,
            physics,
        },
        true,
    );
    assert_eq!(result, Err("drop damage is unavailable"));
}

pub(crate) fn fixture() -> (App, mpsc::Receiver<ClientCommand>) {
    let (sender, receiver) = mpsc::sync_channel(2);
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    // These camera-relative motion cases choose their own controls;
    // W/A/S/D and Q/E are not the installed client's default bindings.
    for (act, key) in [
        (Act::FreeCamera, KeyCode::F9),
        (Act::CameraForward, KeyCode::KeyW),
        (Act::CameraBack, KeyCode::KeyS),
        (Act::CameraLeft, KeyCode::KeyA),
        (Act::CameraRight, KeyCode::KeyD),
        (Act::TurnLeft, KeyCode::KeyQ),
        (Act::TurnRight, KeyCode::KeyE),
    ] {
        crate::keys::testing::bind(&mut app, act, crate::keys::Chord::key(key));
    }
    let mut state = online::OnlineState::new(true);
    crate::online::testing::admit(
        &mut state,
        11,
        eq_client_core::PlayerState {
            name: "Example".into(),
            titanium_environment: None,
            titanium_profile_type: None,
            titanium_profile_expansions: None,
            titanium_aa_game_master: None,
            base_attributes: None,
            deity: None,
            class: Some(1),
            spawn_id: 7,
            race: 1,
            gender: 0,
            level: 1,
            position: world_position([0.0, 3.0, 0.0], 0.0),
            mana: 0,
            endurance: Some(0),
            skills: None,
            practice_points: None,
            languages: None,
            intoxication: None,
            disciplines: None,
            spell_refresh_ms: None,
            memorized_spells: [None; 8],
            size: 0.0,
            walk_speed: 0.0,
            run_speed: 0.0,
            hp_percent: Some(100),
            appearance: eq_client_core::outfit::Appearance::default(),
            listing: eq_client_core::listing::Listing::default(),
            name_parts: eq_client_core::names::NameParts::default(),
            posture: None,
        },
    );
    let floor = CollisionWorld::new(flat_surface(0.0)).unwrap();
    let mut keys = ButtonInput::<KeyCode>::default();
    keys.press(KeyCode::KeyW);
    let mut controls = Controls::default();
    controls.granted.speed = Some(6.0);
    controls.sample.last_accepted = Instant::now().checked_sub(Duration::from_secs(2)).unwrap();
    // The session has heard this body's Titanium walk climb a step, so the
    // samples are the only commands these tests see
    // ([`the_session_hears_the_bodys_climb_at_each_admission_and_change`]).
    controls.vertical.climb_sent = Some((11, fixture_climb()));
    app.insert_resource(state)
        .init_resource::<crate::chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .init_resource::<crate::hud::messages::Messages>()
        .init_resource::<crate::ViewerSettings>()
        .init_resource::<crate::navigation::NavigationKeys>()
        .init_resource::<crate::options::OptionsState>()
        .insert_resource(Collision(Some(floor)))
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .insert_resource(keys)
        .insert_resource(controls);
    app.world_mut().spawn((
        Player,
        Transform::from_xyz(0.0, 3.0, 0.0),
        PlayerBody {
            feet_offset: 3.0,
            height: 6.0,
            size: 6.0,
        },
    ));
    app.world_mut().spawn(OrbitCamera {
        focus: Vec3::ZERO,
        radius: 30.0,
        // Looking east, heading 384, so W walks along EQ's -X.
        yaw: eq_client_core::render_heading(384.0) + std::f32::consts::PI,
        pitch: 1.0,
        pulled: None,
        view: default(),
        look: 0.0,
    });
    app.world_mut().spawn((
        Window {
            focused: true,
            ..Window::default()
        },
        bevy::window::PrimaryWindow,
    ));
    (app, receiver)
}

fn stationary_airborne_app() -> (App, mpsc::Receiver<ClientCommand>) {
    let (mut app, receiver) = app();
    app.world_mut().resource_mut::<Controls>().vertical.airborne =
        Some(AirborneController::default());
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    (app, receiver)
}

fn rof2_placement_app() -> (App, mpsc::Receiver<ClientCommand>) {
    let (mut app, receiver) = stationary_airborne_app();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = InstalledClient::Rof2;
    (app, receiver)
}

#[test]
fn a_held_placement_turns_at_the_received_xyz_without_repeating_its_warning() {
    let (mut app, receiver) = rof2_placement_app();
    let mut player = online::testing::player(7);
    let initial_placement = world_position([2.375, -5.25, -3.625], 0.0);
    player.position = initial_placement;
    online::testing::generation(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        eq_client_core::GameDialect::Titanium,
    );
    online::testing::admit(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        12,
        player,
    );
    let warning_count = |app: &App| {
        app.world()
            .resource::<crate::chat::ChatState>()
            .history
            .lines(eq_client_core::chat::ChatTab::System)
            .into_iter()
            .filter(|(_, line)| line.message.text.contains("below the installed floor"))
            .count()
    };
    app.update();
    assert_eq!(warning_count(&app), 1);
    assert!(receiver.try_recv().is_err());

    let correction = eq_client_core::WorldPosition {
        heading: 128.0,
        ..initial_placement
    };
    online::testing::place(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        correction,
    );
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::KeyW);
        keys.press(KeyCode::Space);
    }
    app.update();
    assert_eq!(warning_count(&app), 1);
    assert!(receiver.try_recv().is_err(), "travel and jump remain held");

    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyE);
    let mut heading = correction.heading;
    for _ in 0..2 {
        app.update();
        let ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(turn),
        }) = receiver.try_recv().unwrap()
        else {
            panic!("expected the stationary turn");
        };
        let turn = stamp.on(turn);
        assert_eq!(turn.command.mode, MovementMode::Forward);
        assert_eq!(turn.command.heading, HeadingUpdate::Rate);
        assert!(arc(heading, turn.command.position.heading) < 0.0);
        assert_eq!(
            turn.command.position,
            eq_client_core::WorldPosition {
                heading: turn.command.position.heading,
                ..correction
            }
        );
        assert!(receiver.try_recv().is_err());
        heading = turn.command.position.heading;
        accept(&mut app, &turn);
    }
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.world_mut()
        .resource_mut::<Controls>()
        .turn
        .mouse_heading = Some(256.0);
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(turn),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected the stationary mouse turn");
    };
    assert_eq!(turn.heading, HeadingUpdate::Snapshot);
    assert_eq!(
        turn.position,
        eq_client_core::WorldPosition {
            heading: 256.0,
            ..correction
        }
    );
    assert!(receiver.try_recv().is_err());
    let online = app.world().resource::<online::OnlineState>();
    assert_eq!(online.server_placement().unwrap().position, correction);
    assert_eq!(warning_count(&app), 1);
}

/// The next command after any climb the step told the session first: a
/// step whose feet enter or leave liquid changes the walk's reach
/// ([`raised_walk`]) and says so before its sample.
fn past_climb(
    receiver: &std::sync::mpsc::Receiver<ClientCommand>,
) -> Result<ClientCommand, std::sync::mpsc::TryRecvError> {
    loop {
        match receiver.try_recv()? {
            ClientCommand::Motion(Stamped {
                command: MotionCommand::ClimbReach { .. },
                ..
            }) => {}
            command => return Ok(command),
        }
    }
}

struct Pool {
    top: f32,
    liquid: Liquid,
}

impl Liquids for Pool {
    fn liquid_at(&self, point: Vec3) -> Option<Liquid> {
        (point.y <= self.top).then_some(self.liquid)
    }
    fn passes_through(&self, from: Vec3, to: Vec3, liquid: Liquid) -> bool {
        liquid == self.liquid && from.y.min(to.y) <= self.top
    }
    fn first_outside(&self, from: Vec3, to: Vec3, liquid: Liquid) -> Option<std::ops::Range<f64>> {
        if liquid != self.liquid || from.y > self.top {
            return Some(0.0..1.0);
        }
        let (from, to, top) = (f64::from(from.y), f64::from(to.y), f64::from(self.top));
        (to > top).then_some(((from - top) / (from - to))..1.0)
    }
    fn water_surface_exit(&self, from: Vec3, to: Vec3) -> bool {
        self.liquid == Liquid::Water && from.y <= self.top && to.y > self.top
    }
    fn liquid_surface(&self, top: Vec3, bottom: f32) -> Option<(f32, Liquid)> {
        (top.y > self.top && bottom < self.top).then_some((self.top, self.liquid))
    }
    fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn Liquids>> {
        None
    }
}

/// Swims from `feet` facing `heading` (EQ units) for `samples` accepted
/// samples, forward held and the look pitched, under a Titanium
/// session's bound, and gives each sample's mode, feet and time, or
/// the session's refusal with the samples before it.
fn swim_from(
    world: CollisionWorld,
    feet: Vec3,
    heading: f32,
    (swim, pitch): (Option<eq_client_core::movement::SwimCalibration>, f32),
    samples: usize,
) -> Result<Vec<(MovementMode, Vec3, Duration)>, String> {
    move_from(world, feet, heading, (swim, pitch), samples, Mover::Key)
}

/// What moves the player forward in [`move_from`].
#[derive(Clone, Copy, Debug)]
enum Mover {
    /// The player holds the forward key.
    Key,
    /// A script holds forward, as its `press` steps do.
    Script,
    /// A script's `walk` steers by a route, holding forward.
    ScriptRoute,
    /// `/follow` toward a grouped player 60 ahead.
    Follow,
}

/// As [`swim_from`], moved forward by `mover`.
fn move_from(
    world: CollisionWorld,
    feet: Vec3,
    heading: f32,
    swim: (Option<eq_client_core::movement::SwimCalibration>, f32),
    samples: usize,
    mover: Mover,
) -> Result<Vec<(MovementMode, Vec3, Duration)>, String> {
    move_from_with_surface(world, feet, heading, swim, samples, mover, true)
}

/// The legacy handoff fixture can select the ordinary owner explicitly.
#[allow(clippy::too_many_lines)]
fn move_from_with_surface(
    world: CollisionWorld,
    feet: Vec3,
    heading: f32,
    (swim, pitch): (Option<eq_client_core::movement::SwimCalibration>, f32),
    samples: usize,
    mover: Mover,
    continuation: bool,
) -> Result<Vec<(MovementMode, Vec3, Duration)>, String> {
    let (mut app, receiver) = fixture();
    app.add_systems(Update, input);
    app.insert_resource(Collision(Some(world)));
    let origin = feet + Vec3::Y * 3.75;
    let placement = world_position(origin.to_array(), heading);
    // The session bounds every sample as a Titanium server's would.
    let mut now = Instant::now();
    let start = now.checked_sub(Duration::from_secs(1)).unwrap();
    let mut session = eq_network_game::movement::MotionSession::new(11, 7, placement, start)
        .unwrap()
        .with_swimming(true)
        .with_falls(true)
        .with_heading_snapshots(true)
        .with_jump(Some((44.55, 160.0)));
    let grant =
        eq_network_game::movement::titanium_speeds(&eq_network_game::movement::SpeedState {
            run: 0.7,
            walk: 0.46,
            level: 50,
            hit_points: Some((500, 500)),
            rate: 0,
            weight: 0,
            capacity: 100,
            sneaking: false,
            ducking: false,
            zone_id: 1,
            swimming_skill: Some(100),
        })
        .motion
        .unwrap();
    session.calibrate(grant, start).unwrap();
    {
        let world = app.world_mut();
        online::testing::place(&mut world.resource_mut::<online::OnlineState>(), placement);
        let mut player = world.query_filtered::<(&mut PlayerBody, &mut Transform), With<Player>>();
        let (mut body, mut transform) = player.single_mut(world).unwrap();
        body.feet_offset = 3.75;
        body.height = 7.5;
        transform.translation = origin;
        let mut camera = world.query::<&mut OrbitCamera>();
        let mut camera = camera.single_mut(world).unwrap();
        camera.yaw = crate::camera::behind(eq_client_core::render_heading(heading));
        camera.look = pitch;
        let mut controls = world.resource_mut::<Controls>();
        controls.granted.speed = Some(grant.units_per_second);
        controls.granted.swim = swim;
        controls.test.suppress_surface = !continuation;
        controls.vertical.airborne = Some(AirborneController::default());
        let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        if matches!(mover, Mover::Key) {
            keys.press(KeyCode::KeyW);
        }
    }
    let script =
        || crate::script::Script::new(Vec::new()).holding_for_test(vec![Act::Forward], None);
    match mover {
        Mover::Key => (),
        Mover::Script => {
            app.insert_resource(script());
        }
        Mover::ScriptRoute => {
            let goal =
                origin + Vec3::new(heading_ahead(heading).x, 0.0, heading_ahead(heading).z) * 60.0;
            app.insert_resource(
                script()
                    .routing_for_test(eq_client_core::movement::Route::new(feet, goal, 1.0, 6.0)),
            );
        }
        Mover::Follow => {
            use eq_client_core::{SpawnKind, SpawnState, WorldEvent, group::GroupUpdate};
            let ahead = origin + heading_ahead(heading) * 60.0;
            let mut online = app.world_mut().resource_mut::<online::OnlineState>();
            online::testing::spawn_entry(
                &mut online,
                5,
                SpawnState {
                    body_type: None,
                    name: "Friend".into(),
                    kind: SpawnKind::Player,
                    race: 1,
                    size: 6.0,
                    pet_owner: None,
                    position: world_position(ahead.to_array(), 0.0),
                    ..online::testing::pet(5, 0)
                },
            );
            online::testing::news(
                &mut online,
                [WorldEvent::Group(GroupUpdate::Members {
                    leader: "Friend".into(),
                    members: vec!["Friend".into()],
                })],
            );
            online.select_target(Some(5));
            app.world_mut()
                .resource_mut::<eq_client_state::asks::Asks>()
                .ask(crate::motion::Follow);
        }
    }
    let mut seen = Vec::new();
    for _ in 0..samples * 8 {
        now += Duration::from_millis(17);
        sample_clock(&mut app, now);
        app.update();
        while let Ok(command) = receiver.try_recv() {
            if let ClientCommand::Motion(Stamped {
                command: MotionCommand::ClimbReach { per_step, .. },
                ..
            }) = command
            {
                session.set_climb(per_step);
            }
            if let ClientCommand::Step(Stamped {
                stamp,
                command: StepCommand::Move(request),
            }) = command
            {
                let request = stamp.on(request);
                if let Err(error) = session.send_move_sample(request.as_ref(), now, |_| Ok(())) {
                    return Err(format!(
                        "{:?} {:?} at {:?}: {error}; before {seen:?}",
                        request.command.mode,
                        request.command.position,
                        request.stamp.created.duration_since(start)
                    ));
                }
                accept_now(&mut app, &request);
                let at =
                    Vec3::from_array(eq_client_core::render_position(request.command.position))
                        - Vec3::Y * 3.75;
                seen.push((
                    request.command.mode,
                    at,
                    request.stamp.created.duration_since(start),
                ));
            }
        }
        if seen.len() >= samples {
            break;
        }
    }
    Ok(seen)
}

pub(super) fn accept_now(app: &mut App, request: &Stamped<MovementRequest>) {
    let created = app
        .world()
        .resource::<Controls>()
        .sample
        .pending
        .unwrap()
        .created;
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [eq_client_core::WorldEvent::MotionAnswer(Admitted {
            session_id: request.stamp.session_id,
            event: MotionAnswer::Sent {
                created,
                position: request.command.position,
                refused: None,
            },
        })],
    );
    let world = app.world_mut();
    let mut players = world.query_filtered::<&Transform, With<Player>>();
    let drawn = crate::motion::drawn_of(players.single(world).unwrap());
    let mut controls = app.world_mut().resource_mut::<Controls>();
    let previewed = controls.reconcile_preview(
        Some(request.stamp.session_id),
        created,
        request.command.position,
        false,
    );
    assert!(controls.moved(Some(request.stamp.session_id), created));
    controls.resolve_surface(
        Some(request.stamp.session_id),
        created,
        request.command.position,
        false,
    );
    if !previewed {
        controls.display_sample(drawn, request.command.position);
    }
    controls.resolve_water_entry(false);
}

/// A deep pool of one Titanium region kind, its surface at 0.
/// The way an EQ heading faces, level, in render axes.
fn heading_ahead(heading: f32) -> Vec3 {
    let radians = eq_client_core::render_heading(heading);
    Vec3::new(radians.sin(), 0.0, radians.cos())
}

/// A zone of these triangles over a liquid of `kind` with its surface
/// at 0, its liquids as zone entry gives a Titanium player them: the
/// guarded ones, and the player's own, where lava swims.
fn kind_world(
    triangles: impl IntoIterator<Item = [[f32; 3]; 3]>,
    kind: eq_client_assets::regions::RegionKind,
) -> CollisionWorld {
    use eq_client_assets::regions::ZoneRegions;
    CollisionWorld::new(triangles)
        .unwrap()
        .with_liquids(crate::scene_collision::ZoneLiquids(
            ZoneRegions::test_kind_surface(0.0, kind).with_titanium_liquids(),
        ))
        .with_own_liquids(crate::scene_collision::ZoneLiquids(
            ZoneRegions::test_kind_surface(0.0, kind).with_titanium_own_liquids(),
        ))
        .with_swim_origin(3.75)
}

fn kind_pool(kind: eq_client_assets::regions::RegionKind) -> CollisionWorld {
    kind_world(flat_surface(-60.0), kind)
}

/// A dry shelf at 0 running to x 2, over a liquid of `kind` up to 0
/// with a floor at -40: the follow fixture's shore.
fn kind_shore(kind: eq_client_assets::regions::RegionKind) -> CollisionWorld {
    let shelf = [
        [[-20.0, 0.0, -20.0], [2.0, 0.0, 20.0], [2.0, 0.0, -20.0]],
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [2.0, 0.0, 20.0]],
    ];
    kind_world(shelf.into_iter().chain(flat_surface(-40.0)), kind)
}

#[test]
fn the_players_own_moves_enter_lava_and_swim_where_following_and_routes_stop() {
    use eq_client_assets::regions::RegionKind;
    // The Titanium program swims lava (kind 7, R33, R49-26), and Adam
    // chose its way: the player's own walk off the shelf falls in and
    // swims, by a held key or a script's (review K1). Following and a
    // script's route keep this client's guard and stop at the edge.
    let east = eq_client_core::world_heading(std::f32::consts::FRAC_PI_2);
    let start = Vec3::new(-2.0, 0.0, 0.0);
    for mover in [Mover::Key, Mover::Script, Mover::ScriptRoute, Mover::Follow] {
        let seen = move_from(
            kind_shore(RegionKind::LAVA),
            start,
            east,
            (Some(WET_SWIMMER), 0.0),
            40,
            mover,
        )
        .unwrap_or_else(|error| panic!("{mover:?}: {error}"));
        let swum = seen.iter().any(|(mode, ..)| *mode == MovementMode::Swim);
        let farthest = seen.iter().map(|(_, at, _)| at.x).fold(start.x, f32::max);
        let deepest = seen.iter().map(|(_, at, _)| at.y).fold(start.y, f32::min);
        match mover {
            Mover::Key | Mover::Script => {
                assert!(
                    swum && farthest > 4.0 && deepest < -1.0,
                    "{mover:?}: {seen:?}"
                );
            }
            Mover::ScriptRoute | Mover::Follow => {
                assert!(
                    !swum && farthest < 2.6 && deepest > -0.01,
                    "{mover:?}: {seen:?}"
                );
                assert!(farthest > start.x + 1.0, "{mover:?} never moved: {seen:?}");
            }
        }
    }
    // A body already in lava keeps swimming it whatever moves it: a
    // follow or route started there carries it on, never drops it
    // through the lava to its floor or holds it (review L2).
    let deep = Vec3::new(0.0, -8.0, 0.0);
    for mover in [Mover::Key, Mover::Script, Mover::ScriptRoute, Mover::Follow] {
        let seen = move_from(
            kind_pool(RegionKind::LAVA),
            deep,
            east,
            (Some(WET_SWIMMER), 0.0),
            30,
            mover,
        )
        .unwrap_or_else(|error| panic!("{mover:?} in lava: {error}"));
        assert!(
            seen.iter().all(|(mode, ..)| *mode == MovementMode::Swim),
            "{mover:?} in lava: {seen:?}"
        );
        let farthest = seen.iter().map(|(_, at, _)| at.x).fold(deep.x, f32::max);
        let deepest = seen.iter().map(|(_, at, _)| at.y).fold(deep.y, f32::min);
        assert!(
            farthest > deep.x + 5.0 && deepest > deep.y - 2.0,
            "{mover:?} in lava: {seen:?}"
        );
    }
    // Water is entered by every one of them, as before.
    for mover in [Mover::ScriptRoute, Mover::Follow] {
        let seen = move_from(
            kind_shore(RegionKind::WATER),
            start,
            east,
            (Some(WET_SWIMMER), 0.0),
            40,
            mover,
        )
        .unwrap_or_else(|error| panic!("{mover:?}: {error}"));
        assert!(
            seen.iter().any(|(mode, ..)| *mode == MovementMode::Swim),
            "{mover:?}: {seen:?}"
        );
    }
}

/// The level forward speed a swimmer settles at in a pool of `kind`,
/// in units a second, from the last half of 30 samples.
fn settled_swim_speed(kind: eq_client_assets::regions::RegionKind) -> f32 {
    let seen = swim_from(
        kind_pool(kind),
        Vec3::new(0.0, -20.0, 0.0),
        0.0,
        (Some(WET_SWIMMER), 0.0),
        30,
    )
    .unwrap();
    assert!(
        seen.iter().all(|(mode, _, _)| *mode == MovementMode::Swim),
        "{kind:?}: {seen:?}"
    );
    let (_, from, start) = seen[15];
    let (_, to, end) = seen[29];
    Vec2::new(to.x - from.x, to.z - from.z).length() / end.saturating_sub(start).as_secs_f32()
}

#[test]
fn every_titanium_water_kind_swims_and_slime_lava_and_velious_water_are_slower() {
    use eq_client_assets::regions::RegionKind;
    // The program swims every kind of 5 or more, and damps 6 to 8 with
    // its slower set (R33, R49-26): about two thirds of water's speed.
    let water = settled_swim_speed(RegionKind::WATER);
    for kind in [RegionKind::WATER_2, RegionKind::WATER_3] {
        let speed = settled_swim_speed(kind);
        assert!(
            (speed - water).abs() < 0.05 * water,
            "{kind:?}: {speed} vs {water}"
        );
    }
    for kind in [
        RegionKind::SLIME,
        RegionKind::LAVA,
        RegionKind::VELIOUS_WATER,
    ] {
        let speed = settled_swim_speed(kind);
        let share = speed / water;
        assert!((0.6..0.73).contains(&share), "{kind:?}: {speed} vs {water}");
    }
}

#[test]
fn every_titanium_water_kind_surfaces_into_ordinary_airborne_motion() {
    use eq_client_assets::regions::RegionKind;
    for kind in [
        RegionKind::WATER,
        RegionKind::SLIME,
        RegionKind::LAVA,
        RegionKind::VELIOUS_WATER,
        RegionKind::WATER_2,
        RegionKind::WATER_3,
    ] {
        // Exercise ZoneLiquids, not a mock whose exit already accepts
        // every wet kind. Explicitly exercise the retained ordinary
        // owner: eligible water continuation intentionally removes its
        // per-request surface handoff. The session still bounds it.
        let seen = move_from_with_surface(
            kind_pool(kind),
            Vec3::new(0.0, -3.76, 0.0),
            0.0,
            (Some(WET_SWIMMER), 0.4),
            8,
            Mover::Key,
            false,
        )
        .unwrap();
        let exit = seen
            .iter()
            .position(|(mode, feet, _)| *mode == MovementMode::Swim && feet.y + 3.75 > 0.0)
            .unwrap_or_else(|| panic!("{kind:?} never surfaced: {seen:?}"));
        assert!(
            seen[exit + 1..]
                .iter()
                .any(|(mode, _, _)| matches!(mode, MovementMode::Forward | MovementMode::Fall)),
            "{kind:?} never handed off to ordinary motion: {seen:?}"
        );
    }
}

#[test]
fn following_from_inside_lava_can_surface_into_ordinary_motion() {
    use eq_client_assets::regions::{Liquid as AssetLiquid, ZoneRegions};
    // Following supplies level input. As in the plain-water case, a
    // falling liquid surface takes that stroke into known air. The
    // guarded view is attached too, so leaving must use the own view.
    let regions = ZoneRegions::test_sloping_liquid_surface(0.0, 0.25, AssetLiquid::Lava);
    let world = CollisionWorld::new(flat_surface(-60.0))
        .unwrap()
        .with_liquids(crate::scene_collision::ZoneLiquids(
            regions.clone().with_titanium_liquids(),
        ))
        .with_own_liquids(crate::scene_collision::ZoneLiquids(
            regions.with_titanium_own_liquids(),
        ))
        .with_swim_origin(3.75);
    let seen = move_from(
        world,
        Vec3::new(0.0, -3.76, 0.0),
        0.0,
        (Some(WET_SWIMMER), 0.0),
        8,
        Mover::Follow,
    )
    .unwrap();
    let exit = seen
        .iter()
        .position(|(mode, feet, _)| {
            *mode == MovementMode::Swim && feet.y + 3.75 + 0.25 * feet.x > 0.0
        })
        .unwrap_or_else(|| panic!("following never surfaced: {seen:?}"));
    assert!(
        seen[exit + 1..]
            .iter()
            .any(|(mode, _, _)| matches!(mode, MovementMode::Forward | MovementMode::Fall)),
        "following never handed off to ordinary motion: {seen:?}"
    );
}

#[test]
fn every_titanium_water_kind_keeps_a_bank_that_stops_plain_water_solid() {
    use eq_client_assets::regions::RegionKind;
    let wall = [
        [[0.0, -60.0, -20.0], [0.0, 20.0, -20.0], [0.0, 20.0, 20.0]],
        [[0.0, -60.0, -20.0], [0.0, 20.0, 20.0], [0.0, -60.0, 20.0]],
    ];
    let mut baseline = None;
    for kind in [
        RegionKind::WATER,
        RegionKind::SLIME,
        RegionKind::LAVA,
        RegionKind::VELIOUS_WATER,
        RegionKind::WATER_2,
        RegionKind::WATER_3,
    ] {
        let mut world = kind_pool(kind);
        world.set_obstacles(vec![std::sync::Arc::new(
            eq_client_core::movement::CollisionMesh::new(wall).unwrap(),
        )]);
        let world = world.own_moves().unwrap_or(world);
        let held = world.wet_step(Vec3::new(-0.8, -3.76, 0.0), Vec3::new(1.6, 0.1, 0.0), 7.5);
        assert!(held.x < -0.4, "{kind:?}: {held:?}");
        let plain_water = *baseline.get_or_insert(held);
        assert!(held.abs_diff_eq(plain_water, 1e-6), "{kind:?}: {held:?}");
    }
}

/// The live look's three Temple of Life spots (North Qeynos), swum
/// against the installed zone's own collision and water as zone entry
/// builds them. Prints the floor and water along each spot's heading and
/// every sample, and says whether the swimmer got out. Needs an
/// `EverQuest` folder in `EQ_DIR`; reads files only.
#[test]
#[ignore = "reads an EverQuest installation named by EQ_DIR"]
#[allow(clippy::too_many_lines)] // A diagnostic printout.
fn installed_temple_of_life_rim() {
    let directory = std::path::PathBuf::from(
        std::env::var_os("EQ_DIR").expect("EQ_DIR names an EverQuest folder"),
    );
    let zone = eq_client_assets::load_zone(&directory, "qeynos2").expect("qeynos2 loads");
    let world = || {
        crate::scene_collision::collision_world(
            &zone,
            crate::scene_collision::collision_triangles(&zone),
            Some(3.75),
        )
        .expect("collision builds")
    };
    let surface: f32 = std::env::var("RIM_SURFACE")
        .ok()
        .and_then(|z| z.parse().ok())
        .unwrap_or(-2.0);
    let pitches: Vec<f32> = std::env::var("RIM_PITCHES").ok().map_or_else(
        || vec![0.0, 0.3, 0.45, 0.55],
        |list| list.split(',').filter_map(|p| p.parse().ok()).collect(),
    );
    let profile = world();
    // RIM_DUMP=x,y,z,radius prints the collision triangles (renderer
    // frame) whose every corner lies within the box around that world
    // point, for a local reproduction.
    if let Ok(dump) = std::env::var("RIM_DUMP") {
        let values: Vec<f32> = dump
            .split(',')
            .filter_map(|v| v.trim().parse().ok())
            .collect();
        if let [x, y, z, radius] = values[..] {
            let centre = Vec3::from_array(eq_client_core::render_position(
                eq_client_core::WorldPosition {
                    x,
                    y,
                    z,
                    heading: 0.0,
                },
            ));
            for triangle in crate::scene_collision::collision_triangles(&zone) {
                if triangle.iter().any(|corner| {
                    (Vec3::from_array(*corner) - centre).abs().max_element() <= radius
                }) {
                    println!("tri {triangle:?}");
                }
            }
            println!("centre {centre}");
        }
    }
    // name,x,y,z,heading;... with z empty for the surface.
    let spots: Vec<(String, f32, f32, f32, f32)> = std::env::var("RIM_SPOTS").map_or_else(
        |_| {
            [
                ("A", -306.0_f32, -191.0_f32, surface, 128.0_f32),
                ("B", -306.0, -216.0, surface, 128.0),
                ("C", -308.8, -180.0, surface, 0.0),
                ("C2", -314.02, -179.86, surface, 0.0),
                ("W", -314.15, -166.45, -1.6, 0.0),
            ]
            .into_iter()
            .map(|(name, x, y, z, heading)| (name.to_owned(), x, y, z, heading))
            .collect()
        },
        |list| {
            list.split(';')
                .filter_map(|spot| {
                    let mut parts = spot.split(',');
                    let name = parts.next()?.trim().to_owned();
                    let mut number = || parts.next().map(str::trim);
                    let x = number()?.parse().ok()?;
                    let y = number()?.parse().ok()?;
                    let z = number()?.parse().unwrap_or(surface);
                    let heading = number()?.parse().ok()?;
                    Some((name, x, y, z, heading))
                })
                .collect()
        },
    );
    for (name, x, y, z, heading) in spots {
        let ahead = Vec3::from_array(eq_client_core::render_vector([
            (heading / 512.0 * std::f32::consts::TAU).sin(),
            (heading / 512.0 * std::f32::consts::TAU).cos(),
            0.0,
        ]));
        let origin = Vec3::from_array(eq_client_core::render_position(
            eq_client_core::WorldPosition { x, y, z, heading },
        ));
        println!("spot {name}: origin {origin} ahead {ahead}");
        for step in 0..=80_u16 {
            let at = origin + ahead * (f32::from(step) * 0.25);
            let floor = profile.ground(at + Vec3::Y * 12.0, 0.0, 40.0);
            let wet = |dy: f32| profile.in_liquid(at + Vec3::Y * dy);
            let world_at = eq_client_core::world_position((at).to_array(), heading);
            let above = profile.ray_distance(at, Vec3::Y, 12.0);
            println!(
                "  d {:5.2} world ({:8.2},{:8.2}) floor {:?} ceiling {:?} liquid at origin {:?} +0.5 {:?} -0.5 {:?} -1 {:?} -3.75 {:?}",
                f32::from(step) * 0.25,
                world_at.x,
                world_at.y,
                floor.map(|f| f - origin.y + z),
                above.map(|d| z + d),
                wet(0.0),
                wet(0.5),
                wet(-0.5),
                wet(-1.0),
                wet(-3.75),
            );
        }
        for &pitch in &pitches {
            let feet = origin - Vec3::Y * 3.75;
            match swim_from(world(), feet, heading, (Some(WET_SWIMMER), pitch), 120) {
                Ok(seen) => {
                    let last = seen.last().map(|(_, at, _)| *at);
                    println!(
                        "  pitch {pitch}: {} samples, last feet {last:?}",
                        seen.len()
                    );
                    for (mode, at, time) in &seen {
                        let world_at =
                            eq_client_core::world_position((*at + Vec3::Y * 3.75).to_array(), 0.0);
                        println!(
                            "    {:>6.3}s {:?} origin ({:.2},{:.2},{:.2})",
                            time.as_secs_f32(),
                            mode,
                            world_at.x,
                            world_at.y,
                            world_at.z
                        );
                    }
                }
                Err(error) => println!("  pitch {pitch}: REFUSED {error}"),
            }
        }
    }
}

fn liquid_pool(liquid: Liquid) -> CollisionWorld {
    CollisionWorld::new(flat_surface(-12.0))
        .unwrap()
        .with_liquids(Pool { top: 0.0, liquid })
}

/// Starts real follow input toward a grouped player to the right of
/// the fixture's camera-relative forward direction.
fn follow_to(app: &mut App, origin: Vec3, distance: f32) {
    follow_kind_to(app, origin, distance, eq_client_core::SpawnKind::Player);
}

fn follow_kind_to(app: &mut App, origin: Vec3, distance: f32, kind: eq_client_core::SpawnKind) {
    use eq_client_core::{SpawnKind, SpawnState, WorldEvent, group::GroupUpdate};

    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    {
        let mut online = app.world_mut().resource_mut::<online::OnlineState>();
        online::testing::place(
            &mut online,
            world_position(
                origin.to_array(),
                eq_client_core::world_heading(std::f32::consts::FRAC_PI_2),
            ),
        );
        online::testing::spawn_entry(
            &mut online,
            5,
            SpawnState {
                body_type: None,
                name: "Friend".into(),
                kind,
                race: 1,
                size: 6.0,
                pet_owner: None,
                position: world_position((origin + Vec3::X * distance).to_array(), 0.0),
                ..online::testing::pet(5, 0)
            },
        );
        if kind == SpawnKind::Player {
            online::testing::news(
                &mut online,
                [WorldEvent::Group(GroupUpdate::Members {
                    leader: "Friend".into(),
                    members: vec!["Friend".into()],
                })],
            );
        }
        online.select_target(Some(5));
    }
    app.world_mut()
        .resource_mut::<eq_client_state::asks::Asks>()
        .ask(crate::motion::Follow);
}

#[test]
fn level_swimming_and_follow_reenter_water_after_a_surface_exit() {
    use eq_client_assets::regions::{Liquid as AssetLiquid, ZoneRegions};

    for following in [false, true] {
        let (mut app, receiver) = stationary_airborne_app();
        let regions = ZoneRegions::test_sloping_liquid_surface(0.0, 0.02, AssetLiquid::Water);
        let collision = CollisionWorld::new(flat_surface(-12.0))
            .unwrap()
            .with_liquids(crate::scene_collision::ZoneLiquids(regions))
            .with_swim_origin(3.0);
        app.insert_resource(Collision(Some(collision)));
        // Settled just inside a gently descending top, with no vertical
        // input or residual fall. A level stroke reaches known air while
        // the feet stay wet; the existing passive fall reenters water.
        let origin = Vec3::new(0.0, -0.001, 0.0);
        if following {
            follow_to(&mut app, origin, 60.0);
            crate::keys::testing::lose_window(&mut app);
        } else {
            online::testing::place(
                &mut app.world_mut().resource_mut::<online::OnlineState>(),
                world_position(
                    origin.to_array(),
                    eq_client_core::world_heading(std::f32::consts::FRAC_PI_2),
                ),
            );
            crate::keys::testing::bind(
                &mut app,
                Act::Forward,
                crate::keys::Chord::key(KeyCode::ArrowUp),
            );
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::ArrowUp);
        }
        let mut exits = 0;
        let mut reentries = 0;
        let mut previous = origin;
        for _ in 0..12 {
            app.update();
            let ClientCommand::Step(Stamped {
                stamp,
                command: StepCommand::Move(request),
            }) = past_climb(&receiver).expect("surface sample")
            else {
                panic!("surface traversal uses existing movement modes");
            };
            let request = stamp.on(request);
            let next = Vec3::from_array(eq_client_core::render_position(request.command.position));
            let delta = next - previous;
            let world = app.world().resource::<Collision>().0.as_ref().unwrap();
            let feet = next - Vec3::Y * 3.0;
            match request.command.mode {
                MovementMode::Swim => {
                    assert!(delta.x > 0.0 && delta.y.abs() < 1e-6, "{delta:?}");
                    let span = app.world().resource::<Controls>().sample.sent_span;
                    assert!(delta.length() <= swim_speed(6.0) * span + 0.001);
                    if !world.in_swimmable_water(feet, 6.0) {
                        exits += 1;
                        assert_eq!(
                            world.liquid_contact(feet, 6.0),
                            eq_client_core::movement::LiquidContact::Wading
                        );
                    }
                }
                MovementMode::Fall => {
                    assert!(delta.y < 0.0, "ordinary gravity must reenter: {delta:?}");
                    assert!(delta.x.abs() < 1e-6, "no fresh airborne input: {delta:?}");
                    assert!(world.in_swimmable_water(feet, 6.0));
                    reentries += 1;
                }
                mode => panic!("unexpected surface mode {mode:?}"),
            }
            assert!(receiver.try_recv().is_err(), "no jump or new wire action");
            assert_eq!(
                app.world().resource::<Controls>().following.is_some(),
                following
            );
            accept(&mut app, &request);
            previous = next;
        }
        assert!(exits >= 3 && reentries >= 3 && previous.x > 0.25);
    }
}

#[test]
fn fly_switch_ascends_from_unsupported_surface_water_after_worker_acceptance() {
    let (mut app, receiver) = stationary_airborne_app();
    let water = liquid_pool(Liquid::Water).with_swim_origin(3.0);
    let feet = Vec3::new(0.0, -3.5, 0.0);
    assert!(water.support(feet).is_none());
    assert_eq!(
        water.swim_depth(feet, 6.0),
        Some(eq_client_core::movement::SwimDepth::Surface)
    );
    app.insert_resource(Collision(Some(water)))
        .init_resource::<crate::options::MovementSync>()
        .add_systems(Update, crate::options::tell_choices.before(input));
    let surface = world_position([0.0, -0.5, 0.0], 0.0);
    online::testing::place(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        surface,
    );
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .qol
        .set(Fix::Fly, true);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Space);
    app.update();
    let ClientCommand::Motion(Stamped {
        command:
            MotionCommand::Options {
                request_id,
                options,
                ..
            },
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("flight policy request");
    };
    assert!(options.fly);
    let only_settings = |command| {
        !matches!(
            command,
            ClientCommand::Step(Stamped {
                command: StepCommand::Move(_),
                ..
            }) | ClientCommand::Posture(Stamped {
                command: PostureCommand::Jump { .. },
                ..
            })
        )
    };
    assert!(receiver.try_iter().all(only_settings));
    online::testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [eq_client_core::WorldEvent::MotionAnswer(Admitted {
            session_id: 11,
            event: MotionAnswer::OptionsApplied {
                request_id,
                options,
            },
        })],
    );
    app.update();
    assert!(receiver.try_iter().all(only_settings));
    app.world_mut()
        .resource_mut::<Controls>()
        .sample
        .last_accepted = Instant::now()
        .checked_sub(Duration::from_millis(100))
        .unwrap();

    let mut previous = surface.z;
    for _ in 0..2 {
        app.update();
        let ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(up),
        }) = past_climb(&receiver).expect("ascending flight sample")
        else {
            panic!("expected flight without a jump command");
        };
        let up = stamp.on(up);
        assert_eq!(up.command.mode, MovementMode::Forward);
        assert!(up.command.position.z > previous + 0.5);
        assert!(receiver.try_recv().is_err());
        accept(&mut app, &up);
        previous = up.command.position.z;
    }
}
const WET_SWIMMER: eq_client_core::movement::SwimCalibration =
    eq_client_core::movement::SwimCalibration {
        forward: 1.7,
        walk: 1.46,
        strafe: 0.7,
        backward: 0.0,
        set: eq_client_core::movement::water::LIQUID_5,
        slower: eq_client_core::movement::water::LIQUID_6_TO_8,
    };

/// The session's news of the player's posture, theirs (echoed as the
/// session sends it) or the server's: the motion system sees them alike.
fn report_posture(app: &mut App, posture: eq_client_core::PostureState) {
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [eq_client_core::WorldEvent::Posture {
            spawn_id: 7,
            posture,
        }],
    );
}

#[test]
fn a_lying_player_turns_by_mouse_in_a_chase_view_only() {
    for first_person in [false, true] {
        let (mut app, receiver, camera, player) = mouse_look_app();
        report_posture(&mut app, eq_client_core::PostureState::Lying);
        if first_person {
            app.world_mut()
                .get_mut::<OrbitCamera>(camera)
                .unwrap()
                .look_first_person_for_test();
        }
        crate::camera::testing::button(&mut app, MouseButton::Right, true);
        app.world_mut()
            .resource_mut::<Controls>()
            .sample
            .last_accepted = Instant::now();
        mouse_drag(&mut app, 80.0, 0.0);
        app.update();
        let shown = app.world().get::<Transform>(player).unwrap().rotation;
        let turned = shown.angle_between(turned_to(0.0)) > 0.1;
        assert_eq!(turned, !first_person, "first person {first_person}");
        if first_person {
            assert!(
                app.world()
                    .resource::<Controls>()
                    .turn
                    .mouse_heading
                    .is_none()
            );
            assert!(receiver.try_recv().is_err());
        }
    }
}

#[test]
fn departure_motion_waits_for_matching_local_policy_application() {
    let (mut app, receiver) = app();
    let set_fix = |app: &mut App, fix, enabled| {
        app.world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .qol
            .set(fix, enabled);
    };
    let wait_count = |app: &App| {
        app.world()
            .resource::<crate::chat::ChatState>()
            .history
            .lines(eq_client_core::chat::ChatTab::System)
            .into_iter()
            .filter(|(_, line)| {
                line.message.text == "Movement paused while your movement settings are applied."
            })
            .count()
    };
    app.init_resource::<crate::options::MovementSync>()
        .add_systems(Update, crate::options::tell_choices.before(input));
    set_fix(&mut app, Fix::Fly, true);
    app.update();
    assert_eq!(wait_count(&app), 1);
    let commands: Vec<_> = receiver.try_iter().collect();
    let (request_id, options) = commands
        .iter()
        .find_map(|command| match command {
            ClientCommand::Motion(stamped) => match stamped.command {
                MotionCommand::Options {
                    request_id,
                    options,
                } => Some((request_id, options)),
                _ => None,
            },
            _ => None,
        })
        .unwrap();
    assert!(options.fly);
    assert!(!commands.iter().any(is_move));
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [eq_client_core::WorldEvent::MotionAnswer(Admitted {
            session_id: 11,
            event: MotionAnswer::OptionsApplied {
                request_id: request_id + 1,
                options,
            },
        })],
    );
    app.update();
    assert_eq!(wait_count(&app), 1);
    assert!(!receiver.try_iter().any(|command| is_move(&command)));
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [eq_client_core::WorldEvent::MotionAnswer(Admitted {
            session_id: 11,
            event: MotionAnswer::OptionsApplied {
                request_id,
                options,
            },
        })],
    );
    app.update();
    assert_eq!(wait_count(&app), 1);
    assert!(!receiver.try_iter().any(|command| is_move(&command)));
    app.world_mut()
        .resource_mut::<Controls>()
        .sample
        .last_accepted = Instant::now()
        .checked_sub(Duration::from_millis(100))
        .unwrap();
    app.update();
    let sample = receiver
        .try_iter()
        .find_map(|command| match command {
            ClientCommand::Step(Stamped {
                command: StepCommand::Move(sample),
                ..
            }) => Some(sample),
            _ => None,
        })
        .expect("movement with flight applied");
    assert!((sample.position.x + 0.6).abs() < 0.001);
    set_fix(&mut app, Fix::Fly, false);
    app.update();
    app.update();
    assert_eq!(wait_count(&app), 2);

    // A new admission has its own wait even if the last one never cleared.
    while receiver.try_recv().is_ok() {}
    crate::online::testing::admit(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        12,
        crate::online::testing::player(7),
    );
    set_fix(&mut app, Fix::WalkWhileWinded, true);
    app.update();
    app.update();
    assert_eq!(wait_count(&app), 3);
}

/// Whether this command is an ordinary movement sample.
fn is_move(command: &ClientCommand) -> bool {
    matches!(
        command,
        ClientCommand::Step(Stamped {
            command: StepCommand::Move(_),
            ..
        })
    )
}

/// The model's rotation when it faces this heading.
fn turned_to(heading: f32) -> Quat {
    Quat::from_rotation_y(eq_client_core::render_heading(heading))
}

/// Takes the sample as the session would and draws it, then lets the next
/// sample go after a tenth of a second; returns when that wait began.
fn accept(app: &mut App, request: &Stamped<MovementRequest>) -> Instant {
    // Some guard fixtures replace the request's time with a simulated
    // clock. The host still waits on the stamp that it put in the queue.
    let created = app
        .world()
        .resource::<Controls>()
        .sample
        .pending
        .unwrap()
        .created;
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [eq_client_core::WorldEvent::MotionAnswer(Admitted {
            session_id: request.stamp.session_id,
            event: MotionAnswer::Sent {
                created,
                position: request.command.position,
                refused: None,
            },
        })],
    );
    let world = app.world_mut();
    let mut players = world.query_filtered::<&Transform, With<Player>>();
    let drawn = crate::motion::drawn_of(players.single(world).unwrap());
    let mut controls = app.world_mut().resource_mut::<Controls>();
    let previewed = controls.reconcile_preview(
        Some(request.stamp.session_id),
        created,
        request.command.position,
        false,
    );
    assert!(controls.moved(Some(request.stamp.session_id), created));
    if !previewed {
        controls.display_sample(drawn, request.command.position);
    }
    controls.sample.last_accepted = Instant::now()
        .checked_sub(Duration::from_millis(100))
        .unwrap();
    controls.sample.last_accepted
}

#[test]
fn physical_turn_keys_strafe_only_while_the_world_owns_mouse_look() {
    let heading = eq_client_core::render_heading(0.0);
    let right = Vec3::new(heading.sin(), 0.0, heading.cos()).cross(Vec3::Y);
    let origin = Vec3::new(0.0, 3.0, 0.0);
    for (act, key, side) in [
        (Act::TurnLeft, KeyCode::KeyA, -1.0),
        (Act::TurnRight, KeyCode::KeyD, 1.0),
    ] {
        for world_owns_look in [false, true] {
            let (mut app, receiver) = app();
            crate::camera::testing::install_look(&mut app);
            app.init_resource::<crate::items::ItemState>()
                .init_resource::<crate::inventory::InventoryState>();
            crate::keys::testing::bind(&mut app, act, crate::keys::Chord::key(key));
            app.world_mut()
                .resource_mut::<Controls>()
                .granted
                .strafe_speed = Some(3.0);
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
            app.world_mut()
                .resource_mut::<crate::chat::ChatState>()
                .hovered = !world_owns_look;
            crate::camera::testing::button(&mut app, MouseButton::Right, true);
            app.update();
            assert!(receiver.try_recv().is_err());
            assert_eq!(app.world().resource::<MouseLook>().held, world_owns_look);

            // Leaving the chat panel with the button held cannot start a look.
            app.world_mut()
                .resource_mut::<crate::chat::ChatState>()
                .hovered = false;
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .clear();
            app.world_mut()
                .resource_mut::<crate::keys::Typing>()
                .composing = true;
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
            app.update();
            assert!(receiver.try_recv().is_err());
            app.world_mut()
                .resource_mut::<crate::keys::Typing>()
                .composing = false;
            app.update();
            let ClientCommand::Step(Stamped {
                stamp,
                command: StepCommand::Move(request),
            }) = receiver.try_recv().unwrap()
            else {
                panic!("expected a movement proposal");
            };
            let request = stamp.on(request);
            let position =
                Vec3::from_array(eq_client_core::render_position(request.command.position));
            if world_owns_look {
                assert_eq!(request.command.mode, MovementMode::Strafe(Pace::Run));
                assert!((position - origin - right * side * 0.3).length() < 0.001);
                assert!(arc(0.0, request.command.position.heading).abs() < 0.001);
                accept(&mut app, &request);
                crate::camera::testing::button(&mut app, MouseButton::Right, false);
                app.update();
                let ClientCommand::Step(Stamped {
                    command: StepCommand::Move(turn),
                    ..
                }) = receiver.try_recv().unwrap()
                else {
                    panic!("expected turning on release");
                };
                assert!(!app.world().resource::<MouseLook>().held);
                assert_eq!(turn.mode, MovementMode::Forward);
                assert!(
                    Vec3::from_array(eq_client_core::render_position(turn.position))
                        .abs_diff_eq(position, 0.001)
                );
                assert!(arc(request.command.position.heading, turn.position.heading) * side < 0.0);
            } else {
                assert_eq!(request.command.mode, MovementMode::Forward);
                assert!(position.abs_diff_eq(origin, 0.001));
                assert!(arc(0.0, request.command.position.heading) * side < 0.0);
            }
        }
    }
}

fn mouse_look_app() -> (App, mpsc::Receiver<ClientCommand>, Entity, Entity) {
    let (mut app, receiver) = fixture();
    app.insert_resource(Collision(Some(ankle_deep(
        eq_client_core::movement::CollisionWorld::new(flat_surface(0.0)).unwrap(),
    ))));
    crate::systems::configure_stages(&mut app);
    crate::camera::testing::install_look(&mut app);
    let mut time = Time::<()>::default();
    time.advance_by(Duration::from_millis(250));
    app.insert_resource(time)
        .init_resource::<crate::items::ItemState>()
        .init_resource::<crate::inventory::InventoryState>()
        .init_resource::<crate::windows::pointer::Wheel>()
        .add_systems(
            Update,
            (crate::camera::turn, input, spend_endurance)
                .chain()
                .in_set(crate::systems::Stage::Input),
        )
        .add_systems(
            Update,
            (interpolate, crate::camera::orbit_camera)
                .chain()
                .in_set(crate::systems::Stage::Present),
        );
    let world = app.world_mut();
    world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
    let camera = world
        .query_filtered::<Entity, With<OrbitCamera>>()
        .single(world)
        .unwrap();
    world.entity_mut(camera).insert(Transform::default());
    world.get_mut::<OrbitCamera>(camera).unwrap().yaw =
        crate::camera::behind(eq_client_core::render_heading(0.0));
    world.get_mut::<OrbitCamera>(camera).unwrap().focus = Vec3::new(0.0, 3.0, 0.0);
    let player = world
        .query_filtered::<Entity, With<Player>>()
        .single(world)
        .unwrap();
    world.get_mut::<Transform>(player).unwrap().rotation = turned_to(0.0);
    app.update();
    (app, receiver, camera, player)
}

/// Sets the time the session last accepted a sample to `ago` before now.
fn accepted(app: &mut App, ago: Duration) {
    let mut controls = app.world_mut().resource_mut::<Controls>();
    controls.sample.last_accepted = Instant::now().checked_sub(ago).unwrap();
}

fn mouse_drag(app: &mut App, x: f32, y: f32) {
    app.world_mut()
        .write_message(bevy::input::mouse::MouseMotion {
            delta: Vec2::new(x, y),
        });
}

fn assert_attached_heading(app: &App, camera: Entity, player: Entity, heading: f32) {
    let world = app.world();
    let actor_forward = world.get::<Transform>(player).unwrap().rotation * Vec3::Z;
    let view_forward = world.get::<Transform>(camera).unwrap().forward();
    assert!(actor_forward.abs_diff_eq(turned_to(heading) * Vec3::Z, 0.001));
    assert!(actor_forward.abs_diff_eq(view_forward.with_y(0.0).normalize(), 0.001));
}

#[test]
fn aligned_right_press_does_not_enqueue_a_roundoff_turn() {
    let (mut app, receiver, camera, player) = mouse_look_app();
    crate::camera::testing::button(&mut app, MouseButton::Right, true);
    for _ in 0..16 {
        app.update();
        assert!(receiver.try_recv().is_err());
        assert_attached_heading(&app, camera, player, 0.0);
    }
}

#[test]
fn right_press_faces_the_existing_view_without_drag_or_camera_snap() {
    for (first_person, pitch) in [(false, -0.3), (true, 0.0), (true, 1.55)] {
        let (mut app, receiver, camera, player) = mouse_look_app();
        {
            let mut orbit = app.world_mut().get_mut::<OrbitCamera>(camera).unwrap();
            orbit.yaw = 0.83;
            orbit.pitch = pitch;
            if first_person {
                orbit.look_first_person_for_test();
                orbit.look = pitch;
            }
        }
        // Warm the actual Present stage before the press. The actor and
        // camera deliberately disagree; no MouseMotion message is sent.
        app.update();
        let rotation = app.world().get::<Transform>(camera).unwrap().rotation;
        let orbit = app.world().get::<OrbitCamera>(camera).unwrap();
        let (yaw, pitch) = (orbit.yaw, orbit.view_pitch());
        let forward = Quat::from_rotation_y(yaw) * Vec3::NEG_Z;
        let heading = eq_client_core::world_heading(forward.x.atan2(forward.z));
        assert!((turned_to(0.0) * Vec3::Z).distance(forward) > 0.5);
        app.world_mut()
            .resource_mut::<Controls>()
            .sample
            .last_accepted = Instant::now();
        crate::camera::testing::button(&mut app, MouseButton::Right, true);
        for _ in 0..3 {
            app.update();
            assert!(
                receiver.try_recv().is_err(),
                "the normal sample gate stays closed"
            );
            assert_attached_heading(&app, camera, player, heading);
            let orbit = app.world().get::<OrbitCamera>(camera).unwrap();
            assert!(
                Quat::from_rotation_y(orbit.yaw).angle_between(Quat::from_rotation_y(yaw)) < 0.001
            );
            assert!((orbit.view_pitch() - pitch).abs() < 0.0001);
            assert!(
                app.world()
                    .get::<Transform>(camera)
                    .unwrap()
                    .rotation
                    .angle_between(rotation)
                    < 0.001
            );
        }
        // One absolute turn waits for the normal opportunity. Acceptance
        // and subsequent zero-delta held frames retain the same view.
        app.world_mut()
            .resource_mut::<Controls>()
            .sample
            .last_accepted = Instant::now()
            .checked_sub(Duration::from_millis(100))
            .unwrap();
        app.update();
        let ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(request),
        }) = receiver.try_recv().unwrap()
        else {
            panic!("expected one stationary heading snapshot");
        };
        let request = stamp.on(request);
        assert_eq!(request.command.heading, HeadingUpdate::Snapshot);
        assert!(arc(heading, request.command.position.heading).abs() < 0.001);
        assert_eq!(
            Vec3::from_array(eq_client_core::render_position(request.command.position)),
            Vec3::new(0.0, 3.0, 0.0)
        );
        accept(&mut app, &request);
        for _ in 0..12 {
            app.update();
            assert!(receiver.try_recv().is_err());
            assert_attached_heading(&app, camera, player, heading);
            assert!(
                app.world()
                    .get::<Transform>(camera)
                    .unwrap()
                    .rotation
                    .angle_between(rotation)
                    < 0.001
            );
        }
    }
}

#[test]
fn right_press_applies_same_frame_drag_once_from_the_existing_camera() {
    let (mut app, receiver, camera, player) = mouse_look_app();
    app.world_mut().get_mut::<OrbitCamera>(camera).unwrap().yaw = 0.83;
    app.update();
    let yaw = app.world().get::<OrbitCamera>(camera).unwrap().yaw;
    let turn = app
        .world()
        .resource::<crate::options::OptionsState>()
        .options
        .turn_per_pixel(crate::camera::screen_width(None));
    let expected = Quat::from_rotation_y(yaw - 73.0 * turn) * Vec3::NEG_Z;
    let heading = eq_client_core::world_heading(expected.x.atan2(expected.z));
    app.world_mut()
        .resource_mut::<Controls>()
        .sample
        .last_accepted = Instant::now();
    crate::camera::testing::button(&mut app, MouseButton::Right, true);
    mouse_drag(&mut app, 73.0, 0.0);
    app.update();
    assert_attached_heading(&app, camera, player, heading);
    app.update();
    assert_attached_heading(&app, camera, player, heading);
    assert!(receiver.try_recv().is_err());
    app.world_mut()
        .resource_mut::<Controls>()
        .sample
        .last_accepted = Instant::now()
        .checked_sub(Duration::from_millis(100))
        .unwrap();
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(request),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected one dragged heading snapshot");
    };
    let request = stamp.on(request);
    assert_eq!(request.command.heading, HeadingUpdate::Snapshot);
    assert!(arc(heading, request.command.position.heading).abs() < 0.001);
    assert_eq!(
        Vec3::from_array(eq_client_core::render_position(request.command.position)),
        Vec3::new(0.0, 3.0, 0.0)
    );
    accept(&mut app, &request);
    for _ in 0..12 {
        app.update();
        assert!(receiver.try_recv().is_err());
        assert_attached_heading(&app, camera, player, request.command.position.heading);
    }
}

#[test]
fn right_press_with_held_w_moves_along_the_existing_camera_and_repress_recaptures_it() {
    let (mut app, receiver, camera, player) = keyboard_mouse_look_app();
    app.world_mut().get_mut::<OrbitCamera>(camera).unwrap().yaw = 0.83;
    app.update();
    let forward = Quat::from_rotation_y(0.83) * Vec3::NEG_Z;
    native_movement_key(&mut app, KeyCode::KeyW, true);
    crate::camera::testing::button(&mut app, MouseButton::Right, true);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(request),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected a forward sample");
    };
    let request = stamp.on(request);
    assert_eq!(request.command.heading, HeadingUpdate::Snapshot);
    let delta = Vec3::from_array(eq_client_core::render_position(request.command.position))
        - Vec3::new(0.0, 3.0, 0.0);
    assert!(delta.normalize().abs_diff_eq(forward, 0.001));
    assert!(
        (delta.length() - 6.0 * app.world().resource::<Controls>().sample.sent_span).abs() < 0.001
    );
    assert_attached_heading(&app, camera, player, request.command.position.heading);
    accept(&mut app, &request);
    native_movement_key(&mut app, KeyCode::KeyW, false);
    crate::camera::testing::button(&mut app, MouseButton::Right, false);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(stop),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected the ordinary zero-input stop");
    };
    let stop = stamp.on(stop);
    assert_eq!(stop.command.mode, MovementMode::Forward);
    assert_eq!(stop.command.heading, HeadingUpdate::Rate);
    assert_eq!(stop.command.position, request.command.position);
    accept(&mut app, &stop);
    app.update();
    app.update();
    app.world_mut().get_mut::<OrbitCamera>(camera).unwrap().yaw = 2.4;
    app.update();
    let before = app.world().get::<Transform>(camera).unwrap().rotation;
    app.world_mut()
        .resource_mut::<Controls>()
        .sample
        .last_accepted = Instant::now();
    crate::camera::testing::button(&mut app, MouseButton::Right, true);
    app.update();
    let forward = Quat::from_rotation_y(2.4) * Vec3::NEG_Z;
    let heading = eq_client_core::world_heading(forward.x.atan2(forward.z));
    assert_attached_heading(&app, camera, player, heading);
    assert!(
        app.world()
            .get::<Transform>(camera)
            .unwrap()
            .rotation
            .angle_between(before)
            < 0.001
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn idle_right_press_over_ui_owns_no_facing() {
    let (mut app, receiver, camera, player) = mouse_look_app();
    app.world_mut().get_mut::<OrbitCamera>(camera).unwrap().yaw = 0.83;
    app.world_mut()
        .resource_mut::<crate::chat::ChatState>()
        .hovered = true;
    app.update();
    let before = app.world().get::<Transform>(camera).unwrap().rotation;
    crate::camera::testing::button(&mut app, MouseButton::Right, true);
    app.update();
    assert!(app.world().resource::<MouseAim>().heading.is_none());
    assert!(
        app.world()
            .resource::<Controls>()
            .turn
            .mouse_heading
            .is_none()
    );
    assert!(
        app.world()
            .get::<Transform>(player)
            .unwrap()
            .rotation
            .angle_between(turned_to(0.0))
            < 0.001
    );
    assert!(
        app.world()
            .get::<Transform>(camera)
            .unwrap()
            .rotation
            .angle_between(before)
            < 0.001
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn right_press_preserves_detached_and_offline_orbit_ownership() {
    for detached in [false, true] {
        let (mut app, receiver, camera, player) = mouse_look_app();
        app.world_mut().get_mut::<OrbitCamera>(camera).unwrap().yaw = 0.83;
        if detached {
            app.add_systems(
                Update,
                crate::camera::toggle_free
                    .before(crate::camera::turn)
                    .in_set(crate::systems::Stage::Input),
            );
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::F9);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset(KeyCode::F9);
            assert!(
                app.world()
                    .entity(camera)
                    .contains::<crate::camera::FreeCamera>()
            );
        } else {
            app.world_mut()
                .resource_mut::<online::OnlineState>()
                .enabled = false;
            app.update();
        }
        let before = app.world().get::<Transform>(camera).unwrap().rotation;
        crate::camera::testing::button(&mut app, MouseButton::Right, true);
        mouse_drag(&mut app, 73.0, 0.0);
        app.update();
        assert!(app.world().resource::<MouseAim>().heading.is_none());
        assert!(
            app.world()
                .get::<Transform>(player)
                .unwrap()
                .rotation
                .angle_between(turned_to(0.0))
                < 0.001
        );
        let after = app.world().get::<Transform>(camera).unwrap().rotation;
        if detached {
            assert!(after.angle_between(before) < 0.001);
        } else {
            assert!(after.angle_between(before) > 0.1);
        }
        assert!(receiver.try_recv().is_err());
    }
}

#[test]
fn attached_mouse_half_turn_is_immediate_and_uses_the_normal_send_opportunity() {
    let (mut app, receiver, camera, player) = mouse_look_app();
    crate::camera::testing::button(&mut app, MouseButton::Right, true);
    mouse_drag(&mut app, 0.0, 20.0);
    app.update();
    assert!(receiver.try_recv().is_err());
    assert_attached_heading(&app, camera, player, 0.0);

    let start = Instant::now();
    let origin = world_position([0.0, 3.0, 0.0], 0.0);
    let mut session = eq_network_game::movement::MotionSession::new(11, 7, origin, start)
        .unwrap()
        .with_heading_snapshots(true);
    session
        .calibrate(
            eq_client_core::MotionCalibration {
                swim: None,
                swim_backward_units_per_second: None,
                units_per_second: 6.0,
                velocity_scale: 1.0,
                animation: 1,
                diagonal: DiagonalRates::default(),
                strafe: None,
                walk: None,
                backward: None,
            },
            start,
        )
        .unwrap();
    let pixels = std::f32::consts::PI
        / app
            .world()
            .resource::<crate::options::OptionsState>()
            .options
            .turn_per_pixel(crate::camera::screen_width(None));
    app.world_mut()
        .resource_mut::<Controls>()
        .sample
        .last_accepted = Instant::now();
    mouse_drag(&mut app, pixels, 0.0);
    app.update();
    assert!(receiver.try_recv().is_err());
    assert_attached_heading(&app, camera, player, 256.0);
    assert_eq!(
        app.world().get::<Transform>(player).unwrap().translation,
        Vec3::new(0.0, 3.0, 0.0)
    );

    // Releasing after applying the turn leaves that completed orientation
    // available for the next sample without another mouse event.
    crate::camera::testing::button(&mut app, MouseButton::Right, false);
    app.world_mut()
        .resource_mut::<Controls>()
        .sample
        .last_accepted = Instant::now()
        .checked_sub(Duration::from_millis(100))
        .unwrap();
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(first),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected a stationary mouse turn");
    };
    let mut first = stamp.on(first);
    assert_eq!(first.command.mode, MovementMode::Forward);
    assert_eq!(first.command.heading, HeadingUpdate::Snapshot);
    assert_eq!(
        (
            first.command.position.x,
            first.command.position.y,
            first.command.position.z
        ),
        (origin.x, origin.y, origin.z)
    );
    assert!(arc(256.0, first.command.position.heading).abs() < 0.001);
    assert_attached_heading(&app, camera, player, 256.0);
    first.stamp.created = start + Duration::from_millis(100);
    session
        .send_move_sample(first.as_ref(), first.stamp.created, |sample| {
            assert_eq!(sample.animation, 0);
            assert_eq!(sample.delta_heading, 0);
            Ok(())
        })
        .unwrap();
    accept(&mut app, &first);

    app.update();
    assert!(receiver.try_recv().is_err());
    assert_attached_heading(&app, camera, player, 256.0);
}

#[test]
fn a_rapid_mouse_reversal_during_forward_ignores_older_playback_yaw() {
    let (mut app, receiver, camera, player) = mouse_look_app();
    crate::camera::testing::button(&mut app, MouseButton::Right, true);
    crate::camera::testing::button(&mut app, MouseButton::Left, true);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(old),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected a forward step");
    };
    let old = stamp.on(old);
    let pixels = std::f32::consts::PI
        / app
            .world()
            .resource::<crate::options::OptionsState>()
            .options
            .turn_per_pixel(crate::camera::screen_width(None));
    mouse_drag(&mut app, -pixels, 0.0);
    app.update();
    assert_attached_heading(&app, camera, player, 256.0);
    assert!(receiver.try_recv().is_err(), "another sample is in flight");
    assert_eq!(
        app.world().get::<Transform>(player).unwrap().translation,
        Vec3::from_array(eq_client_core::render_position(old.command.position))
    );
    assert_eq!(
        app.world()
            .resource::<online::OnlineState>()
            .world()
            .player()
            .unwrap()
            .position,
        world_position([0.0, 3.0, 0.0], 0.0),
        "a drawn preview must not advance the observed position",
    );
    accept(&mut app, &old);
    app.update();
    assert_attached_heading(&app, camera, player, 256.0);
    let old_point = Vec3::from_array(eq_client_core::render_position(old.command.position));
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(reversed),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected a forward step after reversing");
    };
    assert!(
        app.world()
            .get::<Transform>(player)
            .unwrap()
            .translation
            .abs_diff_eq(
                Vec3::from_array(eq_client_core::render_position(reversed.position)),
                0.001
            )
    );
    assert_eq!(
        app.world()
            .resource::<online::OnlineState>()
            .world()
            .player()
            .unwrap()
            .position,
        old.command.position
    );
    assert_eq!(reversed.heading, HeadingUpdate::Snapshot);
    let displacement =
        Vec3::from_array(eq_client_core::render_position(reversed.position)) - old_point;
    assert!(
        displacement
            .normalize()
            .abs_diff_eq(turned_to(256.0) * Vec3::Z, 0.001)
    );
    let span = app.world().resource::<Controls>().sample.sent_span;
    assert!((displacement.length() - 6.0 * span).abs() < 0.001);
}

/// A turn drawn from the mouse while the last sample is too recent to send it.
fn unsent_mouse_turn() -> (App, mpsc::Receiver<ClientCommand>, Entity, Entity) {
    let (mut app, receiver, camera, player) = mouse_look_app();
    crate::camera::testing::button(&mut app, MouseButton::Right, true);
    accepted(&mut app, Duration::ZERO);
    mouse_drag(&mut app, 80.0, 0.0);
    app.update();
    assert!(receiver.try_recv().is_err());
    let shown = app.world().get::<Transform>(player).unwrap().rotation;
    assert!(shown.angle_between(turned_to(0.0)) > 0.1);
    (app, receiver, camera, player)
}

#[test]
fn authoritative_placement_drops_unsent_mouse_heading() {
    let (mut app, receiver, camera, player) = unsent_mouse_turn();
    let world = app.world_mut();
    crate::online::testing::place(
        &mut world.resource_mut::<online::OnlineState>(),
        world_position([0.0, 3.0, 0.0], 64.0),
    );
    world.resource_mut::<Controls>().reset(None);
    app.update();
    assert!(receiver.try_recv().is_err());
    assert_attached_heading(&app, camera, player, 64.0);
    app.world_mut().resource_mut::<Controls>().granted.speed = Some(6.0);
    app.update();
    assert!(
        receiver.try_recv().is_err(),
        "restoring a grant cannot revive the old press"
    );
    assert_attached_heading(&app, camera, player, 64.0);
}

#[test]
fn losing_the_window_keeps_an_unsent_mouse_turn_as_letting_go_does() {
    let sent = [false, true].map(|lost| {
        let (mut app, receiver, _, player) = unsent_mouse_turn();
        let shown = app.world().get::<Transform>(player).unwrap().rotation;
        if lost {
            crate::keys::testing::lose_window(&mut app);
        } else {
            crate::camera::testing::button(&mut app, MouseButton::Right, false);
        }
        app.update();
        assert!(!app.world().resource::<MouseLook>().held);
        let kept = app.world().get::<Transform>(player).unwrap().rotation;
        assert!(kept.angle_between(shown) < 0.001, "lost {lost}");
        accepted(&mut app, Duration::from_secs(1));
        app.update();
        let ClientCommand::Step(Stamped {
            command: StepCommand::Move(turn),
            ..
        }) = receiver.try_recv().unwrap()
        else {
            panic!("expected the turn");
        };
        turn.position.heading
    });
    assert!((sent[0] - sent[1]).abs() < 0.001, "{sent:?}");
}

#[test]
fn physically_held_mouse_forward_moves_each_sample_and_stops_on_either_release_or_blur() {
    for release in [Some(MouseButton::Left), Some(MouseButton::Right), None] {
        let (mut app, receiver, camera, player) = mouse_look_app();
        crate::camera::testing::button(&mut app, MouseButton::Right, true);
        app.update();
        assert!(receiver.try_recv().is_err());
        crate::camera::testing::button(&mut app, MouseButton::Left, true);
        let mut position = world_position([0.0, 3.0, 0.0], 0.0);
        for x in [0.0, 60.0, 0.0, 0.0] {
            mouse_drag(&mut app, x, 0.0);
            app.update();
            let ClientCommand::Step(Stamped {
                stamp,
                command: StepCommand::Move(request),
            }) = receiver.try_recv().unwrap()
            else {
                panic!("expected a held forward sample");
            };
            let request = stamp.on(request);
            assert_attached_heading(&app, camera, player, request.command.position.heading);
            assert_eq!(request.command.mode, MovementMode::Forward);
            let displacement =
                Vec3::from_array(eq_client_core::render_position(request.command.position))
                    - Vec3::from_array(eq_client_core::render_position(position));
            assert!(displacement.length() > 0.55);
            assert!(
                displacement
                    .normalize()
                    .abs_diff_eq(turned_to(request.command.position.heading) * Vec3::Z, 0.001)
            );
            if x != 0.0 {
                assert!(arc(position.heading, request.command.position.heading) < -1.0);
            }
            position = request.command.position;
            accept(&mut app, &request);
        }
        if let Some(button) = release {
            crate::camera::testing::button(&mut app, button, false);
        } else {
            crate::keys::testing::lose_window(&mut app);
        }
        app.update();
        assert_attached_heading(&app, camera, player, position.heading);
        let ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(stop),
        }) = receiver.try_recv().unwrap()
        else {
            panic!("expected a stop");
        };
        let stop = stamp.on(stop);
        assert_eq!(stop.command.position, position);
        accept(&mut app, &stop);
        app.update();
        assert!(receiver.try_recv().is_err());
    }
}

fn keyboard_mouse_look_app() -> (App, mpsc::Receiver<ClientCommand>, Entity, Entity) {
    use bevy::input::keyboard::{Key, KeyboardFocusLost, KeyboardInput, keyboard_input_system};
    let (mut app, receiver, camera, player) = mouse_look_app();
    app.init_resource::<ButtonInput<Key>>()
        .add_message::<KeyboardInput>()
        .add_message::<KeyboardFocusLost>()
        .add_systems(
            PreUpdate,
            (keyboard_input_system, crate::keys::presses::capture).chain(),
        );
    for (act, key) in [
        (Act::Forward, KeyCode::KeyW),
        (Act::TurnLeft, KeyCode::KeyA),
        (Act::TurnRight, KeyCode::KeyD),
    ] {
        crate::keys::testing::bind(&mut app, act, crate::keys::Chord::key(key));
    }
    let mut controls = app.world_mut().resource_mut::<Controls>();
    controls.granted.diagonal_rates.run = Some(3.0);
    controls.granted.strafe_speed = Some(4.0);
    (app, receiver, camera, player)
}

fn native_movement_key(app: &mut App, key_code: KeyCode, pressed: bool) {
    use bevy::input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    };
    let world = app.world_mut();
    let window = world
        .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
        .single(world)
        .unwrap();
    let letter = match key_code {
        KeyCode::KeyW => "w",
        KeyCode::KeyA => "a",
        KeyCode::KeyD => "d",
        _ => unreachable!("this fixture only assigns W/A/D"),
    };
    world.write_message(KeyboardInput {
        key_code,
        logical_key: Key::Character(letter.into()),
        state: if pressed {
            ButtonState::Pressed
        } else {
            ButtonState::Released
        },
        text: None,
        repeat: false,
        window,
    });
}

fn assert_diagonal_step(
    app: &App,
    from: eq_client_core::WorldPosition,
    request: &Stamped<MovementRequest>,
    side: StrafeSide,
) {
    assert_eq!(
        request.command.mode,
        MovementMode::GroundedDiagonal(GroundedDiagonal {
            along: DiagonalAlong::Run,
            side
        })
    );
    let facing = turned_to(request.command.position.heading) * Vec3::Z;
    let delta = Vec3::from_array(eq_client_core::render_position(request.command.position))
        - Vec3::from_array(eq_client_core::render_position(from));
    let span = app.world().resource::<Controls>().sample.sent_span;
    let sign = if side == StrafeSide::Left { -1.0 } else { 1.0 };
    assert!((delta.dot(facing) - 6.0 * span).abs() < 0.001);
    assert!((delta.dot(facing.cross(Vec3::Y)) - sign * 3.0 * span).abs() < 0.001);
}

fn carried_diagonal_app() -> (
    App,
    mpsc::Receiver<ClientCommand>,
    eq_client_core::WorldPosition,
) {
    use eq_client_core::{GameDialect, SpawnKind, SpawnState, WorldEvent};
    let (mut app, receiver, _, _) = keyboard_mouse_look_app();
    let origin = app
        .world()
        .resource::<online::OnlineState>()
        .world()
        .player()
        .unwrap()
        .position;
    let start = Instant::now()
        .checked_sub(Duration::from_millis(100))
        .unwrap();
    let mut carriers = eq_client_core::movement::Carriers::default();
    let spawned = carriers.observe(
        &WorldEvent::Spawns(vec![SpawnState {
            body_type: None,
            spawn_id: 8,
            race: 72,
            kind: SpawnKind::Npc,
            position: eq_client_core::WorldPosition::default(),
            class: None,
            name: String::new(),
            gender: 2,
            velocity: [0.0; 3],
            forward: 0.0,
            walk_speed: 0.0,
            run_speed: 0.0,
            size: 1.0,
            invisible: false,
            appearance: eq_client_core::outfit::Appearance::default(),
            level: 1,
            listing: eq_client_core::listing::Listing::default(),
            pet_owner: None,
            hp_percent: None,
            posture: None,
            name_parts: eq_client_core::names::NameParts::default(),
        }]),
        GameDialect::Titanium,
        start,
    );
    let riding = boats::Riding {
        sample: carriers.latest(8).unwrap().sample(),
        pose: eq_client_core::WorldPosition::default(),
        position: origin,
    };
    let pose = eq_client_core::WorldPosition {
        x: 100.0,
        ..eq_client_core::WorldPosition::default()
    };
    let moved = carriers.observe(
        &WorldEvent::Position {
            spawn_id: 8,
            position: pose,
            velocity: [0.0; 3],
            forward: 0.0,
            turn: 0.0,
        },
        GameDialect::Titanium,
        Instant::now(),
    );
    online::testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [WorldEvent::Carriers(spawned), WorldEvent::Carriers(moved)],
    );
    // Ground under the endpoint, not a deck, means this sample leaves the boat.
    app.insert_resource(Collision(Some(ankle_deep(
        CollisionWorld::new([
            [
                [-1000.0, 0.0, -1000.0],
                [1000.0, 0.0, 1000.0],
                [1000.0, 0.0, -1000.0],
            ],
            [
                [-1000.0, 0.0, -1000.0],
                [-1000.0, 0.0, 1000.0],
                [1000.0, 0.0, 1000.0],
            ],
        ])
        .unwrap(),
    ))));
    let mut controls = app.world_mut().resource_mut::<Controls>();
    controls.carrier.boat = Some(riding);
    controls.sample.last_sent = Some(start);
    controls.sample.last_accepted = start;
    let carried = eq_client_core::movement::carrier_world(pose, origin);
    (app, receiver, carried)
}

#[test]
fn a_diagonal_walk_off_a_fast_boat_keeps_both_components_and_clears_on_acceptance() {
    let (mut app, receiver, carried) = carried_diagonal_app();
    let prior = app.world().resource::<Controls>().carrier.boat.unwrap();
    crate::camera::testing::button(&mut app, MouseButton::Right, true);
    native_movement_key(&mut app, KeyCode::KeyW, true);
    native_movement_key(&mut app, KeyCode::KeyD, true);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(leaving),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected the diagonal leaving sample");
    };
    let leaving = stamp.on(leaving);
    assert_diagonal_step(&app, carried, &leaving, StrafeSide::Right);
    assert!(
        matches!(leaving.command.support, Some(Support::Spawn(sample)) if sample.spawn_id == 8)
    );
    assert!(
        app.world()
            .resource::<Controls>()
            .carrier
            .boat_pending
            .unwrap()
            .1
            .is_none()
    );
    app.world_mut().resource_mut::<Controls>().move_refused(
        Some(11),
        leaving.stamp.created,
        "synthetic refusal",
    );
    assert_eq!(
        app.world()
            .resource::<Controls>()
            .carrier
            .boat
            .unwrap()
            .position,
        prior.position
    );
    app.world_mut()
        .resource_mut::<Controls>()
        .sample
        .last_accepted = Instant::now()
        .checked_sub(Duration::from_millis(100))
        .unwrap();
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(retry),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected a fresh diagonal leaving sample");
    };
    let retry = stamp.on(retry);
    assert_diagonal_step(&app, carried, &retry, StrafeSide::Right);
    accept(&mut app, &retry);
    app.world_mut()
        .resource_mut::<Controls>()
        .resolve_carrier(retry.stamp.created, false);
    assert!(app.world().resource::<Controls>().carrier.boat.is_none());
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(ordinary),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected an ordinary diagonal after walking off");
    };
    let ordinary = stamp.on(ordinary);
    assert!(ordinary.command.support.is_none());
    assert_diagonal_step(&app, retry.command.position, &ordinary, StrafeSide::Right);
}

#[test]
fn native_diagonal_keys_start_together_or_join_forward_on_the_first_sample() {
    for (key, side) in [
        (KeyCode::KeyA, StrafeSide::Left),
        (KeyCode::KeyD, StrafeSide::Right),
    ] {
        for already_forward in [false, true] {
            let (mut app, receiver, _, player) = keyboard_mouse_look_app();
            crate::camera::testing::button(&mut app, MouseButton::Right, true);
            native_movement_key(&mut app, KeyCode::KeyW, true);
            let from = if already_forward {
                app.update();
                let ClientCommand::Step(Stamped {
                    stamp,
                    command: StepCommand::Move(forward),
                }) = receiver.try_recv().unwrap()
                else {
                    panic!("expected forward movement");
                };
                let forward = stamp.on(forward);
                assert_eq!(forward.command.mode, MovementMode::Forward);
                native_movement_key(&mut app, key, true);
                app.update();
                assert!(receiver.try_recv().is_err());
                accept(&mut app, &forward);
                forward.command.position
            } else {
                native_movement_key(&mut app, key, true);
                world_position([0.0, 3.0, 0.0], 0.0)
            };
            app.update();
            let ClientCommand::Step(Stamped {
                stamp,
                command: StepCommand::Move(chord),
            }) = receiver.try_recv().unwrap()
            else {
                panic!("expected a diagonal on the first eligible sample");
            };
            let chord = stamp.on(chord);
            assert_eq!(chord.command.heading, HeadingUpdate::Rate);
            assert_diagonal_step(&app, from, &chord, side);

            accept(&mut app, &chord);
            native_movement_key(&mut app, key, false);
            app.update();
            let ClientCommand::Step(Stamped {
                command: StepCommand::Move(released),
                ..
            }) = receiver.try_recv().unwrap()
            else {
                panic!("expected forward after strafe release");
            };
            assert_eq!(released.mode, MovementMode::Forward);
            assert!((released.position.x - chord.command.position.x).abs() < 0.001);
            assert!(released.position.y > chord.command.position.y);
            assert!(
                app.world()
                    .get::<Transform>(player)
                    .unwrap()
                    .translation
                    .abs_diff_eq(
                        Vec3::from_array(eq_client_core::render_position(released.position)),
                        0.001,
                    )
            );
        }
    }
}

#[test]
fn a_ducked_diagonal_goes_at_the_granted_rates_without_a_stand() {
    // Read R28: on Titanium a ducked forward-plus-strafe goes forward at
    // the ducked grant and sideways at the diagonal rate the grant gives,
    // the standing one; nothing halves it again or stands the player.
    let (mut app, receiver, _, _) = keyboard_mouse_look_app();
    online::testing::generation(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        eq_client_core::GameDialect::Titanium,
    );
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [eq_client_core::WorldEvent::Posture {
            spawn_id: 7,
            posture: eq_client_core::PostureState::Ducking,
        }],
    );
    crate::camera::testing::button(&mut app, MouseButton::Right, true);
    native_movement_key(&mut app, KeyCode::KeyW, true);
    native_movement_key(&mut app, KeyCode::KeyD, true);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(chord),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected a diagonal, with no stand before it");
    };
    let chord = stamp.on(chord);
    assert_diagonal_step(
        &app,
        world_position([0.0, 3.0, 0.0], 0.0),
        &chord,
        StrafeSide::Right,
    );
}

#[test]
fn settled_mouse_yaw_and_physical_diagonal_share_the_first_movement_snapshot() {
    use eq_network_game::movement::{MotionSession, TITANIUM_FLAGS, UpdateGate};
    for (key, side) in [
        (KeyCode::KeyA, StrafeSide::Left),
        (KeyCode::KeyD, StrafeSide::Right),
    ] {
        let (mut app, receiver, camera, player) = keyboard_mouse_look_app();
        crate::camera::testing::button(&mut app, MouseButton::Right, true);
        native_movement_key(&mut app, KeyCode::KeyW, true);
        native_movement_key(&mut app, key, true);
        for pixels in [2.0, 3.0, 4.0] {
            accepted(&mut app, Duration::ZERO);
            mouse_drag(&mut app, pixels, 0.0);
            app.update();
            assert!(receiver.try_recv().is_err());
        }
        let controls = app.world().resource::<Controls>();
        let pending = controls.turn.mouse_heading.unwrap();
        assert!(arc(0.0, pending) < -1.0);
        assert_attached_heading(&app, camera, player, pending);

        // RMB is still held, but this frame has zero yaw. The chord and
        // the pending facing use one sample and one displacement budget.
        accepted(&mut app, Duration::from_millis(100));
        app.update();
        assert_eq!(app.world().resource::<MouseAim>().horizontal, Some(0.0));
        let ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(chord),
        }) = receiver.try_recv().unwrap()
        else {
            panic!("expected a settled snapshot and diagonal together");
        };
        let mut chord = stamp.on(chord);
        assert_eq!(chord.command.heading, HeadingUpdate::Snapshot);
        assert!(arc(pending, chord.command.position.heading).abs() < 0.001);
        let origin = world_position([0.0, 3.0, 0.0], 0.0);
        assert_diagonal_step(&app, origin, &chord, side);

        let start = Instant::now();
        let spacing = TITANIUM_FLAGS.spacing;
        let mut session = MotionSession::new(11, 7, origin, start)
            .unwrap()
            .with_heading_snapshots(true)
            .with_gate(Some(UpdateGate::Flagged {
                pack: |sample| sample.packet(),
                rule: TITANIUM_FLAGS,
            }));
        session
            .calibrate(
                eq_client_core::MotionCalibration {
                    swim: None,
                    swim_backward_units_per_second: None,
                    units_per_second: 6.0,
                    diagonal: DiagonalRates {
                        run: Some(3.0),
                        walk: None,
                    },
                    strafe: None,
                    walk: None,
                    backward: None,
                    velocity_scale: 1.0,
                    animation: 1,
                },
                start,
            )
            .unwrap();
        chord.stamp.created = start + Duration::from_millis(100);
        session
            .send_move_sample(chord.as_ref(), chord.stamp.created, |_| {
                panic!("paced chord sent early")
            })
            .unwrap();
        assert_eq!(session.position(), chord.command.position);
        accept(&mut app, &chord);
        native_movement_key(&mut app, key, false);
        native_movement_key(&mut app, KeyCode::KeyW, false);
        app.update();
        assert_attached_heading(&app, camera, player, pending);
        let ClientCommand::Step(Stamped {
            command: StepCommand::Move(stop),
            ..
        }) = receiver.try_recv().unwrap()
        else {
            panic!("expected a stop on release");
        };
        assert_eq!(stop.position, chord.command.position);
        assert!(
            !session
                .tick_sample(start + spacing, |_| panic!("strict native spacing"))
                .unwrap()
        );
        assert!(
            session
                .tick_sample(start + spacing + Duration::from_nanos(1), |sample| {
                    assert_eq!(sample.position, chord.command.position);
                    assert_eq!((sample.animation, sample.delta_heading), (1, 0));
                    Ok(())
                })
                .unwrap()
        );
    }
}

#[test]
fn a_strafe_goes_on_as_the_mouse_turns() {
    let (mut app, receiver, _, _) = mouse_look_app();
    let mut controls = app.world_mut().resource_mut::<Controls>();
    controls.granted.diagonal_rates.run = Some(3.0);
    controls.granted.strafe_speed = Some(3.0);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyE);
    crate::camera::testing::button(&mut app, MouseButton::Right, true);
    crate::camera::testing::button(&mut app, MouseButton::Left, true);
    mouse_drag(&mut app, 50.0, 0.0);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(turn),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected a diagonal that turns");
    };
    let turn = stamp.on(turn);
    let diagonal = MovementMode::GroundedDiagonal(GroundedDiagonal {
        along: DiagonalAlong::Run,
        side: StrafeSide::Right,
    });
    assert_eq!(turn.command.mode, diagonal);
    assert_eq!(turn.command.heading, HeadingUpdate::Snapshot);
    assert!(arc(0.0, turn.command.position.heading) < -1.0);
    // The next mouse delta arrives during the previous proposal's wait.
    mouse_drag(&mut app, 2.0, 0.0);
    app.update();
    assert!(receiver.try_recv().is_err());
    accept(&mut app, &turn);

    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(combined),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected the held diagonal after the turn");
    };
    assert_eq!(combined.mode, diagonal);
    assert_eq!(combined.heading, HeadingUpdate::Snapshot);
    assert!(arc(turn.command.position.heading, combined.position.heading) < -0.5);
}

fn sample_clock(app: &mut App, now: Instant) {
    app.world_mut().resource_mut::<Controls>().test.now = Some(now);
    app.world_mut()
        .resource_mut::<crate::outbox::Outbox>()
        .set_test_time(now);
}

#[test]
fn loss_of_focus_sends_stop_without_displacing_the_character() {
    let (mut app, receiver) = app();
    app.world_mut().resource_mut::<Controls>().sample.moving = true;
    crate::keys::testing::lose_window(&mut app);
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(request),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected stop")
    };
    assert!((request.position.x).abs() < 0.0001 && request.position.y.abs() < 0.0001);
}

#[test]
fn free_camera_stops_autorun_and_sends_no_character_input() {
    let (mut app, receiver) = app();
    let world = app.world_mut();
    let mut cameras = world.query::<(Entity, &OrbitCamera)>();
    let (entity, orbit) = cameras.single(world).unwrap();
    let pose = crate::camera::orbit_transform(orbit);
    world.entity_mut(entity).insert(pose);
    app.add_systems(Update, crate::camera::toggle_free.before(input));
    app.insert_resource(MouseLook {
        held: true,
        ..default()
    });
    {
        let mut controls = app.world_mut().resource_mut::<Controls>();
        controls.granted.strafe_speed = Some(3.0);
        controls.choices.autorun = true;
        controls.sample.moving = true;
        controls.vertical.jump = Some(Instant::now());
        controls.turn.facing = Some(128.0);
    }
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        for key in [
            KeyCode::F9,
            KeyCode::KeyW,
            KeyCode::ArrowUp,
            KeyCode::KeyE,
            KeyCode::Space,
            KeyCode::NumLock,
        ] {
            keys.press(key);
        }
    }
    app.update();
    assert!(
        app.world()
            .get::<crate::camera::FreeCamera>(entity)
            .is_some()
    );
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(stop),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected a stop")
    };
    let stop = stamp.on(stop);
    assert!(
        Vec3::from_array(eq_client_core::render_position(stop.command.position))
            .abs_diff_eq(Vec3::new(0.0, 3.0, 0.0), 1e-5)
    );
    assert!(stop.command.position.heading.abs() < 1e-5);
    assert!(receiver.try_recv().is_err());
    assert!(!app.world().resource::<Controls>().choices.autorun);
    assert!(app.world().resource::<Controls>().vertical.jump.is_none());
    accept(&mut app, &stop);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    app.update();
    assert!(receiver.try_recv().is_err());
    // With every key released, returning does not resurrect autorun or a tap.
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::F9);
    }
    app.update();
    assert!(
        app.world()
            .get::<crate::camera::FreeCamera>(entity)
            .is_none()
    );
    assert!(receiver.try_recv().is_err());
}

/// The app of [`app`], standing still with the player a step above its
/// floor and falling from 100 units up; admitted with this much Safe
/// Fall, offering these capabilities.
fn landing(
    safe_fall: Option<u32>,
    capabilities: Vec<eq_client_core::Capability>,
) -> (App, mpsc::Receiver<ClientCommand>) {
    use eq_client_core::movement::{CollisionWorld, MotionStep};
    let floor = CollisionWorld::new([
        [[-20.0, 0.0, -20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, 20.0]],
    ])
    .unwrap();
    let mut airborne = AirborneController::default();
    let mut feet = Vec3::Y * 100.0;
    let mut steps = 0;
    loop {
        steps += 1;
        assert!(steps <= 200, "the fixture's fall never landed: {feet}");
        let mut next = airborne.clone();
        let below = next.step(
            &floor,
            feet,
            climbing(
                physics(InstalledClient::Titanium, None),
                InstalledClient::Titanium,
                &HUMAN,
            ),
            MotionStep {
                horizontal: Vec3::ZERO,
                jump: false,
                seconds: 0.05,
                height: 6.0,
            },
        );
        if next.take_landing().is_some() {
            break;
        }
        (feet, airborne) = (below, next);
    }
    let (mut app, receiver) = app();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.world_mut().resource_mut::<Controls>().vertical.airborne = Some(airborne);
    let mut state = app.world_mut().resource_mut::<online::OnlineState>();
    let mut player = state.world().player().unwrap().clone();
    player.position = world_position([0.0, feet.y + 3.0, 0.0], 0.0);
    // A bard old enough to use the Safe Fall value on this landing.
    player.class = Some(8);
    player.level = 59;
    player.skills = safe_fall.map(|skill| {
        let mut skills = vec![0; 75];
        skills[usize::try_from(eq_client_core::skills::SAFE_FALL).unwrap()] = skill;
        skills
    });
    crate::online::testing::news(
        &mut state,
        [eq_client_core::WorldEvent::Entered {
            capabilities,
            choices: Vec::new(),
            session_id: 11,
            zone: "qeytoqrg".into(),
            player: Box::new(player),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    crate::online::testing::connect(&mut state, true);
    (app, receiver)
}

/// The damage reported after the landing's sample, with its admission.
/// A stamp's time is the moment of the report, so it is left out.
fn take_landing_report(receiver: &mpsc::Receiver<ClientCommand>) -> Option<(u64, HazardCommand)> {
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(request),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected the landing sample")
    };
    // On the floor, three units under the player's position.
    assert!((request.position.z - 3.0).abs() < 0.001, "{request:?}");
    receiver.try_recv().ok().map(damage)
}

/// A damage report's admission and damage.
fn damage(command: ClientCommand) -> (u64, HazardCommand) {
    match command {
        ClientCommand::Hazard(Stamped { stamp, command }) => (stamp.session_id, command),
        other => panic!("expected a damage report: {other:?}"),
    }
}

#[test]
fn landing_during_a_projected_drop_uses_its_retained_weight_bound() {
    use eq_client_core::inventory::{InventorySlot, InventoryUpdate};

    for (updates, uncertain_purse, weight_tenths, amount) in [
        (vec![], false, Some(1_550), Some(195)),
        (vec![], true, Some(1_550), None),
        (
            vec![
                InventoryUpdate::Set(vec![drop_item(1, 19)]),
                InventoryUpdate::Remove(InventorySlot::CURSOR),
            ],
            false,
            Some(1_551),
            Some(195),
        ),
        (vec![InventoryUpdate::Invalidated], false, None, None),
    ] {
        let (mut app, _) = landing(Some(10), eq_client_core::Capability::ALL.to_vec());
        let mut online = app.world_mut().resource_mut::<online::OnlineState>();
        hold_drop(
            &mut online,
            50,
            std::iter::once(InventoryUpdate::Cursor(vec![drop_item(1_500, 18)])).chain(updates),
        );
        // A replacement token does not prove that the earlier 1500-
        // tenths candidate left the server cursor. Assert the retained
        // bound itself before testing the resulting landing report.
        assert_eq!(
            online
                .world()
                .worker_inventory()
                .ground_drop_weight_tenths(0),
            weight_tenths
        );
        if uncertain_purse {
            online::testing::news(
                &mut online,
                [eq_client_core::WorldEvent::CoinAnswer(Admitted {
                    session_id: 11,
                    event: CoinAnswer::PurseUncertain,
                })],
            );
            assert!(online.world().fall_weight().is_none());
        }
        let mut controls = app.world_mut().resource_mut::<Controls>();
        controls.grant(
            eq_client_core::world::MotionGrant {
                swim: None,
                units_per_second: None,
                backward_units_per_second: None,
                walk_units_per_second: None,
                strafe_units_per_second: None,
                strafe_walk_units_per_second: None,
                swim_backward_units_per_second: None,
                diagonal: eq_client_core::DiagonalRates::default(),
                falls: true,
                jump_factor: 1.0,
            },
            eq_client_core::GameDialect::Titanium.root(),
        );
        // Age the new sample window past its pacing gate and let the
        // real update reannounce the climb before the landing sample.
        controls.sample.last_accepted = Instant::now()
            .checked_sub(Duration::from_millis(100))
            .unwrap();
        let (sender, receiver) = mpsc::sync_channel(3);
        app.insert_resource(crate::outbox::Outbox::new(Some(sender)));
        app.update();
        assert!(matches!(
            receiver.try_recv(),
            Ok(ClientCommand::Motion(Stamped {
                stamp: Stamp { session_id: 11, .. },
                command: MotionCommand::ClimbReach { .. }
            }))
        ));
        assert_eq!(
            take_landing_report(&receiver),
            amount.map(|amount| (
                11,
                HazardCommand::Environmental {
                    hazard: Hazard::Falling,
                    amount,
                    safe_fall: true
                }
            ))
        );
        assert!(receiver.try_recv().is_err());
        let chat = app.world().resource::<crate::chat::ChatState>();
        assert_eq!(
            chat.newest().contains("carried weight is unknown"),
            amount.is_none()
        );
    }
}

fn drop_item(weight_tenths: u32, serial: u32) -> eq_client_core::inventory::InventoryItem {
    let mut item = crate::preview::items().remove(0);
    item.slot = eq_client_core::inventory::InventorySlot::CURSOR;
    item.bag_slots = 0;
    item.details.weight_tenths = weight_tenths;
    item.rules.ground_drop_serial = std::num::NonZeroU32::new(serial);
    item
}

fn hold_drop(
    online: &mut online::OnlineState,
    weight_tenths: u32,
    updates: impl IntoIterator<Item = eq_client_core::inventory::InventoryUpdate>,
) {
    use eq_client_core::{WorldEvent, inventory::InventoryUpdate};
    online::testing::generation(online, eq_client_core::GameDialect::Titanium);
    online::testing::empty_carried_coins(online);
    let item = drop_item(weight_tenths, 17);
    online::testing::inventory(online, InventoryUpdate::Snapshot(vec![item.clone()]));
    let revision = online.world().worker_inventory().revision();
    online::testing::news(
        online,
        [WorldEvent::InventoryAnswer(Admitted {
            session_id: 11,
            event: InventoryAnswer::Action {
                revision,
                sequence: None,
                update: Some(InventoryUpdate::GroundDropProjected(
                    eq_client_core::inventory::InventoryDropProjection {
                        revision,
                        item: Box::new(item),
                    },
                )),
                error: None,
            },
        })],
    );
    for update in updates {
        online::testing::inventory(online, update);
    }
    assert!(online.world().worker_inventory().ground_drop_projected());
}

#[test]
fn a_heavy_load_makes_a_drop_no_walk_takes_of_one_that_hurts() {
    use eq_client_core::inventory::InventoryUpdate;
    use eq_client_core::movement::{DEEPEST_DROP, MotionStep};
    let client = InstalledClient::Titanium;
    let mut online = online::OnlineState::new(true);
    online::testing::admit(&mut online, 11, online::testing::player(7));
    online::testing::generation(&mut online, eq_client_core::GameDialect::Titanium);
    online::testing::empty_carried_coins(&mut online);
    let mut limits = Vec::new();
    for tenths in [0, 1000, 2500] {
        let items = InventoryUpdate::Snapshot(vec![drop_item(tenths, 17)]);
        online::testing::inventory(&mut online, items);
        let limit = harmless_drop(client, online.world());
        limits.push(limit);
        // It lands unhurt from there, and from any lower ledge.
        for part in [0.25, 0.5, 0.75, 1.0] {
            let floor = CollisionWorld::new(flat_surface(0.0)).unwrap();
            let mut body = eq_client_core::movement::AirborneController::default();
            let mut feet = Vec3::Y * limit * part;
            let landing = (0..200)
                .find_map(|_| {
                    let still = MotionStep {
                        horizontal: Vec3::ZERO,
                        jump: false,
                        seconds: 0.05,
                        height: HUMAN.height,
                    };
                    feet = body.step(&floor, feet, physics(client, None), still);
                    body.take_landing()
                })
                .expect("it lands");
            let cost = landing_cost(client, &floor, feet, landing, online.world()).unwrap();
            assert_eq!(cost.damage, 0, "{tenths} {limit} {part}: {landing:?}");
        }
    }
    // The map holds every drop that hurts somebody no more than this.
    assert!((30.0..DEEPEST_DROP).contains(&limits[0]), "{limits:?}");
    assert!(limits[1] < limits[0] && limits[2] < limits[1], "{limits:?}");
    // By a lift in the Greater Faydark is a ledge 9.2 high, with a ramp round
    // the corner.
    assert!((6.0..9.2).contains(&limits[2]), "{limits:?}");
    // A load nobody knows may be any.
    online::testing::inventory(&mut online, InventoryUpdate::Invalidated);
    assert!(harmless_drop(client, online.world()) <= limits[2]);
}

#[test]
fn a_cursor_resync_keeps_a_52_unit_impact_harmless_at_50_weight() {
    use eq_client_core::inventory::{InventorySlot, InventoryUpdate};
    let mut online = online::OnlineState::new(true);
    online::testing::admit(&mut online, 11, online::testing::player(7));
    hold_drop(
        &mut online,
        500,
        [
            InventoryUpdate::Set(vec![drop_item(1, 18)]),
            InventoryUpdate::Remove(InventorySlot::CURSOR),
        ],
    );
    assert!(online.world().movement_weight().is_err());
    let floor = CollisionWorld::new(flat_surface(0.0)).unwrap();
    let mut impact = Landing {
        fall_distance: 10.0,
        impact_speed: 52.0,
    };
    let cost = landing_cost(
        InstalledClient::Titanium,
        &floor,
        Vec3::ZERO,
        impact,
        online.world(),
    )
    .expect("cursor resync retains a load bound");
    assert_eq!(cost, FallCost::default());
    let (sender, receiver) = mpsc::sync_channel(1);
    let outbox = crate::outbox::Outbox::new(Some(sender));
    assert!(report_fall(&outbox, online.world(), &Settings::default(), cost).is_none());
    assert!(receiver.try_recv().is_err());

    online::testing::inventory(&mut online, InventoryUpdate::Invalidated);
    assert!(online.world().fall_weight().is_none());
    // A received record can cover that instance without repairing the
    // unread inventory. Retiring its shadow must not enable the generic
    // lighter fall estimate while the rest remains unknown.
    online::testing::inventory(&mut online, InventoryUpdate::Set(vec![drop_item(500, 17)]));
    assert!(online.world().fall_weight().is_none());
    let cost = |impact| {
        landing_cost(
            InstalledClient::Titanium,
            &floor,
            Vec3::ZERO,
            impact,
            online.world(),
        )
    };
    assert_eq!(cost(impact), None);
    impact.impact_speed = 50.0;
    assert_eq!(cost(impact), Some(FallCost::default()));
    impact.impact_speed = 260.0;
    assert_eq!(
        cost(impact),
        Some(FallCost {
            damage: 20_000,
            safe_fall: false
        })
    );
}

/// A summon or GM move with a grant in force, as eq-network sends it:
/// the grant again, the relocation, then the request for inputs. Autorun,
/// a held key's tap, the turn ramp, a crouch and a queued jump go on from
/// the landing, and prediction starts afresh there (read R18, the
/// same-zone warp 0x48aaa6).
#[test]
fn a_summon_keeps_autorun_and_held_intent_through_the_sessions_events() {
    use eq_client_core::{WorldEvent, WorldUpdate};
    let mut app = crate::testing::app();
    let mut online = online::OnlineState::new(true);
    online::testing::admit(&mut online, 11, online::testing::player(7));
    let (sender, receiver) = mpsc::sync_channel(1);
    app.insert_resource(online)
        .insert_resource(online::Updates(std::sync::Mutex::new(Some(receiver))))
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .init_resource::<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>()
        .add_systems(Update, online::receive);
    let grant = || {
        WorldEvent::MotionAnswer(Admitted {
            session_id: 11,
            event: MotionAnswer::State {
                swim: None,
                units_per_second: Some(30.0),
                backward_units_per_second: None,
                walk_units_per_second: None,
                strafe_units_per_second: None,
                strafe_walk_units_per_second: None,
                swim_backward_units_per_second: None,
                diagonal: DiagonalRates::default(),
                falls: true,
                jump_factor: 1.0,
            },
        })
    };
    sender.send(WorldUpdate::Game(grant())).unwrap();
    app.update();
    let now = Instant::now();
    {
        let mut controls = app.world_mut().resource_mut::<Controls>();
        assert_eq!(controls.granted.speed, Some(30.0));
        controls.choices.autorun = true;
        controls.sample.moving = true;
        controls.vertical.crouch = Some(Crouch::Over);
        controls.vertical.jump = Some(now);
        controls.sample.taps.0.push((FORWARD_KEY, now));
        controls.turn.turn_held = Some((true, now));
    }
    let landing = world_position([40.0, 3.0, 0.0], 0.0);
    for event in [
        grant(),
        WorldEvent::SameZoneRelocated(eq_client_core::SameZoneRelocation {
            session_id: 11,
            spawn_id: 7,
            position: landing,
        }),
        WorldEvent::MotionAnswer(Admitted {
            session_id: 11,
            event: MotionAnswer::SpeedInputsRequired { revision: 2 },
        }),
    ] {
        sender.send(WorldUpdate::Game(event)).unwrap();
        app.update();
    }
    let controls = app.world().resource::<Controls>();
    assert!(controls.choices.autorun);
    assert_eq!(controls.granted.speed, Some(30.0));
    assert_eq!(controls.vertical.crouch, Some(Crouch::Over));
    assert_eq!(controls.vertical.jump, Some(now));
    assert_eq!(controls.sample.taps.0.len(), 1);
    assert_eq!(controls.turn.turn_held, Some((true, now)));
    // Prediction starts afresh at the landing.
    assert!(!controls.sample.moving);
    assert!(controls.sample.pending.is_none());
    assert_eq!(
        app.world()
            .resource::<online::OnlineState>()
            .world()
            .player()
            .map(|player| player.position),
        Some(landing)
    );
}

#[test]
fn received_placement_and_death_clear_the_preserved_descent_and_cost() {
    use eq_client_core::{WorldEvent, WorldUpdate, movement::MotionStep};

    for update in [
        WorldEvent::Position {
            spawn_id: 7,
            position: world_position([4.0, 3.0, 0.0], 0.0),
            velocity: [0.0; 3],
            forward: 0.0,
            turn: 0.0,
        },
        WorldEvent::Death(eq_client_core::Death {
            spawn_id: 7,
            killer_id: 7,
            corpse_id: 7,
            bind_zone_id: 9,
            corpse_name: None,
        }),
    ] {
        let mut app = crate::testing::app();
        let mut online = online::OnlineState::new(true);
        online::testing::admit(&mut online, 11, online::testing::player(7));
        hold_drop(&mut online, 500, []);
        let (sender, receiver) = mpsc::sync_channel(1);
        app.insert_resource(online)
            .insert_resource(online::Updates(std::sync::Mutex::new(Some(receiver))))
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>()
            .add_systems(Update, online::receive);
        let floor = CollisionWorld::new(flat_surface(0.0)).unwrap();
        let mut airborne = AirborneController::default();
        let _ = airborne.step(
            &floor,
            Vec3::Y * 100.0,
            physics(InstalledClient::Titanium, None),
            MotionStep {
                horizontal: Vec3::ZERO,
                jump: false,
                seconds: 0.1,
                height: 6.0,
            },
        );
        assert!(airborne.velocity() < 0.0 && airborne.peak().is_some());
        let peak = airborne.peak();
        let cost = FallCost {
            damage: 42,
            safe_fall: true,
        };
        let mut controls = app.world_mut().resource_mut::<Controls>();
        controls.vertical.airborne = Some(airborne);
        controls.vertical.unreported = Some(cost);
        sender
            .send(WorldUpdate::Game(WorldEvent::MotionAnswer(Admitted {
                session_id: 11,
                event: MotionAnswer::State {
                    swim: None,
                    units_per_second: None,
                    backward_units_per_second: None,
                    walk_units_per_second: None,
                    strafe_units_per_second: None,
                    strafe_walk_units_per_second: None,
                    swim_backward_units_per_second: None,
                    diagonal: DiagonalRates::default(),
                    falls: true,
                    jump_factor: 1.0,
                },
            })))
            .unwrap();
        app.update();
        let controls = app.world().resource::<Controls>();
        let fall = controls.vertical.airborne.as_ref().unwrap();
        assert!(fall.velocity() < 0.0 && fall.peak() == peak);
        assert_eq!(controls.vertical.unreported, Some(cost));

        let placed = matches!(update, WorldEvent::Position { .. });
        sender.send(WorldUpdate::Game(update)).unwrap();
        app.update();
        let controls = app.world().resource::<Controls>();
        // A server's move keeps falls with no momentum carried; death
        // ends them.
        if placed {
            let fall = controls.vertical.airborne.as_ref().unwrap();
            assert!(fall.velocity().abs() < f32::EPSILON && fall.peak().is_none());
        } else {
            assert!(controls.vertical.airborne.is_none());
        }
        assert!(controls.vertical.unreported.is_none());
    }
}

/// A script's walk holds its keys itself, with no press on the keyboard.
#[test]
fn a_jump_a_scripts_walk_holds_leaves_the_ground() {
    for (acts, starts) in [
        (
            vec![crate::keys::Act::Forward, crate::keys::Act::Jump],
            true,
        ),
        (vec![crate::keys::Act::Forward], false),
    ] {
        let (mut app, receiver) = standing_jump(InstalledClient::Titanium);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        let route = eq_client_core::movement::Route::new(Vec3::ZERO, Vec3::Z * 100., 1., 6.);
        app.insert_resource(
            crate::script::Script::new(vec![crate::script::Step::WalkPlace {
                destination: crate::script::PlaceDestination::Coordinates([0., 100., 0.]),
                range: 1.,
                duration: Duration::from_secs(60),
            }])
            .holding_for_test(acts.clone(), None)
            .routing_for_test(route),
        );
        app.update();
        let controls = app.world().resource::<Controls>();
        let (crouch, jump) = (controls.vertical.crouch, controls.vertical.jump.is_some());
        let (_, sent) = stances_and_jump(&receiver);
        assert_eq!(crouch.is_some() || jump || sent, starts, "{acts:?}");
    }
}
