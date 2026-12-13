//! Ordinary entry transaction regressions; no new swim admission authority.
use super::*;
use bevy::ecs::system::RunSystemOnce;
use eq_client_core::movement::{Liquid, Liquids, water};
use eq_client_core::stamp::Stamped;
use eq_client_core::{movement::MotionAnswer, stamp::Admitted};

#[derive(Clone)]
struct Shore;

impl Liquids for Shore {
    fn liquid_at(&self, point: Vec3) -> Option<Liquid> {
        (point.x >= 0. && point.y <= 0.).then_some(Liquid::Water)
    }

    fn passes_through(&self, from: Vec3, to: Vec3, liquid: Liquid) -> bool {
        if liquid != Liquid::Water {
            return false;
        }
        let (mut enter, mut leave) = (0_f32, 1_f32);
        for (a, b) in [(from.x, to.x), (-from.y, -to.y)] {
            if a < 0. && b < 0. {
                return false;
            }
            if a < 0. {
                enter = enter.max(-a / (b - a));
            } else if b < 0. {
                leave = leave.min(-a / (b - a));
            }
        }
        enter <= leave
    }

    fn segment_known(&self, from: Vec3, to: Vec3) -> bool {
        from.is_finite() && to.is_finite()
    }

    fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn Liquids>> {
        Some(Box::new(self.clone()))
    }
}

fn prior_wet() -> water::WetVelocity {
    let mut wet = water::WetVelocity::from_units_per_second([1.2, -0.8], -2.);
    wet.advance(
        water::LIQUID_5,
        water::WetInput::default(),
        water::WET_FRAME_SECONDS * 0.37,
    );
    wet
}

type AirState = Option<(f32, Vec3, Option<f32>)>;

#[derive(Clone, Copy)]
enum Producer {
    Walk,
    WalkWithoutFall,
    Fall,
}

const PRODUCERS: [Producer; 3] = [Producer::Walk, Producer::WalkWithoutFall, Producer::Fall];

fn airborne(state: &Controls) -> AirState {
    state
        .vertical
        .airborne
        .as_ref()
        .map(|air| (air.velocity(), air.drift(), air.peak()))
}

fn ready(f: &mut Native, falls: bool) {
    let grant = f.app.world().resource::<Controls>().speeds();
    receive(
        f,
        eq_client_core::WorldEvent::MotionAnswer(Admitted {
            session_id: 11,
            event: MotionAnswer::State {
                units_per_second: grant.units_per_second,
                backward_units_per_second: grant.backward_units_per_second,
                walk_units_per_second: grant.walk_units_per_second,
                strafe_units_per_second: grant.strafe_units_per_second,
                strafe_walk_units_per_second: grant.strafe_walk_units_per_second,
                swim_backward_units_per_second: grant.swim_backward_units_per_second,
                swim: grant.swim,
                diagonal: grant.diagonal,
                falls,
                jump_factor: grant.jump_factor,
            },
        }),
    );
}

fn walking_shore(f: &mut Native) {
    // Shallow entry also exercises the ordinary no-fall walking path: the
    // origin enters water while the standing head remains in known air.
    let shore = CollisionWorld::new([
        [
            [-200., -3.85, -200.],
            [200., -3.85, 200.],
            [200., -3.85, -200.],
        ],
        [
            [-200., -3.85, -200.],
            [-200., -3.85, 200.],
            [200., -3.85, 200.],
        ],
    ])
    .unwrap()
    .with_liquids(Shore)
    .with_own_liquids(Shore)
    .with_swim_origin(3.75);
    f.app.insert_resource(Collision(Some(shore)));
    let start = world_position([-0.1, -0.1, 0.], 0.);
    online::testing::place(
        &mut f.app.world_mut().resource_mut::<online::OnlineState>(),
        start,
    );
    f.app
        .world_mut()
        .get_mut::<Transform>(f.player)
        .unwrap()
        .translation = Vec3::new(-0.1, -0.1, 0.);
    // Heading0 faces renderer+X, across the fixture's x=0 shoreline.
    latency_tests::key(&mut f.app, KeyCode::KeyW, true);
}

fn entry(
    producer: Producer,
    wet: water::WetVelocity,
) -> (Native, Stamped<MovementRequest>, AirState) {
    let falling = matches!(producer, Producer::Fall);
    let mut f = Native::new(false, if falling { 0.2 } else { -0.1 });
    // Keep actual received state consistent with the controller. A later
    // Receive pass must not silently revoke this fixture's fall controller.
    ready(&mut f, !matches!(producer, Producer::WalkWithoutFall));
    if falling {
        f.app
            .world_mut()
            .resource_mut::<Controls>()
            .vertical
            .airborne
            .as_mut()
            .unwrap()
            .carry_from_water(-8., Vec3::X * 2., 0.2 - 3.75);
    } else {
        walking_shore(&mut f);
    }
    {
        let mut controls = f.app.world_mut().resource_mut::<Controls>();
        controls.water.wet = wet;
        controls.test.suppress_surface = true;
    }
    let (request, before_air) = crossing(&mut f, falling, wet);
    (f, request, before_air)
}

fn crossing(
    f: &mut Native,
    falling: bool,
    wet: water::WetVelocity,
) -> (Stamped<MovementRequest>, AirState) {
    for _ in 0..120 {
        let before_air = airborne(f.app.world().resource::<Controls>());
        for command in f.commands_frame(0.) {
            let (request, ordinary) = match command {
                ClientCommand::Step(Stamped {
                    stamp,
                    command: StepCommand::Move(request),
                }) => (stamp.on(request), true),
                ClientCommand::Step(Stamped {
                    stamp,
                    command: StepCommand::Ground { request, .. },
                }) => (stamp.on(request), false),
                _ => continue,
            };
            let world = f.app.world();
            let body = world.get::<PlayerBody>(f.player).unwrap();
            let feet = Vec3::from_array(eq_client_core::render_position(request.command.position))
                - Vec3::Y * body.feet_offset;
            let wet_endpoint = world
                .resource::<Collision>()
                .0
                .as_ref()
                .unwrap()
                .in_swimmable_water(feet, body.height);
            if ordinary && wet_endpoint {
                assert_ne!(
                    world.resource::<Controls>().water.wet,
                    wet,
                    "the real crossing seeded a trial: {request:?}"
                );
                assert_eq!(request.command.mode == MovementMode::Fall, falling);
                return (request, before_air);
            }
            // Controlled local success echoes advance the actual dry producer.
            // This fixture tests the frontend transaction, not network admission.
            receive(
                f,
                eq_client_core::WorldEvent::MotionAnswer(Admitted {
                    session_id: request.stamp.session_id,
                    event: MotionAnswer::Sent {
                        created: request.stamp.created,
                        position: request.command.position,
                        refused: None,
                    },
                }),
            );
        }
    }
    panic!("held ordinary input did not produce a water-entry request");
}

fn receive(f: &mut Native, event: eq_client_core::WorldEvent) {
    f.news
        .send(eq_client_core::WorldUpdate::Game(event))
        .unwrap();
    // Run the production reducer without consuming a new physics frame.
    f.app.world_mut().run_system_once(online::receive).unwrap();
}

#[test]
fn ordinary_entry_acceptance_keeps_the_actual_converted_state() {
    for producer in PRODUCERS {
        let (mut f, request, _) = entry(producer, prior_wet());
        let converted = f.app.world().resource::<Controls>().water.wet;
        receive(
            &mut f,
            eq_client_core::WorldEvent::MotionAnswer(Admitted {
                session_id: 11,
                event: MotionAnswer::Sent {
                    created: request.stamp.created,
                    position: request.command.position,
                    refused: None,
                },
            }),
        );
        let controls = f.app.world().resource::<Controls>();
        assert_eq!(controls.water.wet, converted);
        assert_eq!(
            f.app
                .world()
                .resource::<online::OnlineState>()
                .world()
                .player()
                .unwrap()
                .position,
            request.command.position
        );
    }
}

fn refusals_restore(producer: Producer) {
    for discarded in [false, true] {
        for wet in [water::WetVelocity::default(), prior_wet()] {
            let (mut f, request, before_air) = entry(producer, wet);
            let origin = f
                .app
                .world()
                .resource::<online::OnlineState>()
                .world()
                .player()
                .unwrap()
                .position;
            let event = if discarded {
                eq_client_core::WorldEvent::MotionAnswer(Admitted {
                    session_id: 11,
                    event: MotionAnswer::Refused {
                        created: request.stamp.created,
                        reason: "entry fixture discarded".into(),
                    },
                })
            } else {
                eq_client_core::WorldEvent::MotionAnswer(Admitted {
                    session_id: 11,
                    event: MotionAnswer::Sent {
                        created: request.stamp.created,
                        position: origin,
                        refused: Some("entry fixture refused".into()),
                    },
                })
            };
            receive(&mut f, event);
            let controls = f.app.world().resource::<Controls>();
            assert_eq!(controls.water.wet, wet);
            assert_eq!(airborne(controls), before_air);
            assert_eq!(
                f.app
                    .world()
                    .resource::<online::OnlineState>()
                    .world()
                    .player()
                    .unwrap()
                    .position,
                origin
            );
        }
    }
}

#[test]
fn fall_entry_refusal_and_discard_restore_both_sides_of_the_conversion() {
    refusals_restore(Producer::Fall);
}

#[test]
fn walk_entry_refusal_and_discard_restore_both_sides_of_the_conversion() {
    for producer in [Producer::Walk, Producer::WalkWithoutFall] {
        refusals_restore(producer);
    }
}

#[test]
fn stale_entry_refusal_cannot_restore_state_across_a_correction() {
    for producer in PRODUCERS {
        let (mut f, request, _) = entry(producer, prior_wet());
        let trial = f.app.world().resource::<Controls>().water.wet;
        receive(
            &mut f,
            eq_client_core::WorldEvent::MotionAnswer(Admitted {
                session_id: 11,
                event: MotionAnswer::Refused {
                    created: request
                        .stamp
                        .created
                        .checked_sub(Duration::from_nanos(1))
                        .unwrap(),
                    reason: "older entry result".into(),
                },
            }),
        );
        assert_eq!(f.app.world().resource::<Controls>().water.wet, trial);
        receive(
            &mut f,
            eq_client_core::WorldEvent::Position {
                spawn_id: 7,
                position: request.command.position,
                velocity: [0.; 3],
                forward: 0.,
                turn: 0.0,
            },
        );
        receive(
            &mut f,
            eq_client_core::WorldEvent::MotionAnswer(Admitted {
                session_id: 11,
                event: MotionAnswer::Refused {
                    created: request.stamp.created,
                    reason: "retired entry result".into(),
                },
            }),
        );
        let controls = f.app.world().resource::<Controls>();
        assert_eq!(controls.water.wet, water::WetVelocity::default());
    }
}
