use super::*;
use eq_client_core::StepCommand;
use eq_client_core::movement::{Liquid, Liquids};
use eq_client_core::{movement::MotionAnswer, stamp::Admitted};
use eq_client_core::{movement::MotionCommand, stamp::Stamped};

/// Water below the origin's height, west of the bank.
#[derive(Clone)]
struct Canal;

impl Liquids for Canal {
    fn liquid_at(&self, point: Vec3) -> Option<Liquid> {
        (point.y < 0.0 && point.x < 0.0).then_some(Liquid::Water)
    }

    fn region_known(&self, _: Vec3) -> bool {
        true
    }

    fn segment_known(&self, _: Vec3, _: Vec3) -> bool {
        true
    }

    fn passes_through(&self, _: Vec3, _: Vec3, _: Liquid) -> bool {
        false
    }

    fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn Liquids>> {
        Some(Box::new(self.clone()))
    }
}

/// A canal 8 deep under a bank this high.
fn world(bank: f32) -> CollisionWorld {
    let quad = |a, b, c, d| [[a, b, c], [a, c, d]];
    let triangles = [
        quad(
            [-10.0, -8.0, -10.0],
            [-10.0, -8.0, 10.0],
            [0.0, -8.0, 10.0],
            [0.0, -8.0, -10.0],
        ),
        quad(
            [0.0, bank, -10.0],
            [0.0, bank, 10.0],
            [10.0, bank, 10.0],
            [10.0, bank, -10.0],
        ),
        quad(
            [0.0, -8.0, -10.0],
            [0.0, bank, -10.0],
            [0.0, bank, 10.0],
            [0.0, -8.0, 10.0],
        ),
    ];
    CollisionWorld::new(triangles.into_iter().flatten())
        .unwrap()
        .with_liquids(Canal)
        .with_swim_origin(3.75)
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "One fixture checks the renderer, matching feedback, and worker transaction"
)]
fn blocked_swim_from_fresh_admission_can_start_shoreline_with_fly_off() {
    use crate::{Collision, OrbitCamera, Player, PlayerBody, motion::Controls, online, options};
    use bevy::prelude::{ButtonInput, IntoScheduleConfigs, KeyCode, Transform, Update, With};
    use eq_client_core::{ClientCommand, MotionCalibration, WorldEvent, world_position};
    use eq_network_game::movement::{DiagonalRates, MotionSession};

    let (mut app, commands) = super::super::tests::fixture();
    let collision = world(-2.75);
    let feet = Vec3::new(-0.431, -3.76, 0.0);
    let origin = feet + Vec3::Y * 3.75;
    let placement = world_position(origin.to_array(), 0.0);
    assert_eq!(collision.swim_depth(feet, 7.5), Some(SwimDepth::Surface));
    assert_eq!(collision.swim_step(feet, Vec3::X * 0.46, 7.5), feet);
    app.insert_resource(Collision(Some(collision)))
        .init_resource::<options::MovementSync>()
        .add_systems(Update, (options::tell_choices, super::super::input).chain());
    let set_pitch = |world: &mut bevy::prelude::World, pitch| {
        let mut camera = world.query::<&mut OrbitCamera>();
        let mut camera = camera.single_mut(world).unwrap();
        camera.yaw = crate::camera::behind(eq_client_core::render_heading(0.0));
        // The look keys set the character's pitch; the chase camera
        // keeps its own (read R13 d).
        camera.look = pitch;
    };
    {
        let world = app.world_mut();
        online::testing::place(&mut world.resource_mut::<online::OnlineState>(), placement);
        let mut player = world.query_filtered::<(&mut PlayerBody, &mut Transform), With<Player>>();
        let (mut body, mut transform) = player.single_mut(world).unwrap();
        body.feet_offset = 3.75;
        body.height = 7.5;
        transform.translation = origin;
        world.resource_mut::<Controls>().granted.speed = Some(30.0);
        world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
        set_pitch(world, 0.0);
    }
    app.update();
    assert!(
        !app.world()
            .resource::<Controls>()
            .choices
            .movement_options
            .fly
    );
    assert!(commands.try_iter().all(|command| !matches!(
        command,
        ClientCommand::Step(Stamped {
            command: StepCommand::Move(_),
            ..
        }) | ClientCommand::Motion(Stamped {
            command: MotionCommand::Options { .. },
            ..
        })
    )));

    let start = Instant::now();
    let mut worker = MotionSession::new(11, 7, placement, start)
        .unwrap()
        .with_swimming(true)
        .with_jump(Some((44.55, 160.0)));
    worker
        .calibrate(
            MotionCalibration {
                swim: None,
                swim_backward_units_per_second: None,
                units_per_second: 30.0,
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
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyW);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(swim),
    }) = commands.try_recv().unwrap()
    else {
        panic!("expected the first ordinary swim sample");
    };
    let mut swim = stamp.on(swim);
    assert_eq!(swim.command.mode, MovementMode::Swim);
    assert_eq!(
        (
            swim.command.position.x,
            swim.command.position.y,
            swim.command.position.z
        ),
        (placement.x, placement.y, placement.z)
    );
    let queue_delay = Duration::from_micros(3_500);
    let stamp = swim.stamp.created;
    // The ordinary stroke was observed at 100 ms and queued at 103 ms.
    // The worker's processing clock is later than the request stamp.
    swim.stamp.created = start + Duration::from_millis(103);
    worker
        .send_move_sample(swim.as_ref(), swim.stamp.created + queue_delay, |_| Ok(()))
        .unwrap();
    online::testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [WorldEvent::MotionAnswer(Admitted {
            session_id: 11,
            event: MotionAnswer::Sent {
                created: stamp,
                position: swim.command.position,
                refused: None,
            },
        })],
    );
    {
        let world = app.world_mut();
        set_pitch(world, 0.4);
        let mut controls = world.resource_mut::<Controls>();
        assert!(controls.moved(Some(11), stamp));
        controls.resolve_water_entry(false);
        // Set only the fixture clocks. The matching result establishes the
        // prior Swim mode in both the renderer and the worker.
        let now = Instant::now();
        controls.sample.last_accepted = now.checked_sub(Duration::from_millis(100)).unwrap();
        controls.sample.last_sent = now.checked_sub(Duration::from_millis(113));
        controls.water.shoreline.observed = now.checked_sub(Duration::from_micros(16_600));
    }
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(boost),
    }) = commands.try_recv().unwrap()
    else {
        panic!("expected a shoreline sample after the accepted blocked stroke");
    };
    let mut boost = stamp.on(boost);
    assert!(
        matches!(boost.command.mode, MovementMode::Shoreline(trace) if trace.start && !trace.finish)
    );
    assert!(boost.command.position.z > swim.command.position.z);
    assert!(commands.try_recv().is_err());
    let boost_stamp = boost.stamp.created;
    boost.stamp.created = start + Duration::from_millis(216);
    worker
        .send_move_sample(
            boost.as_ref(),
            boost.stamp.created + queue_delay,
            |_| Ok(()),
        )
        .unwrap();
    online::testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [WorldEvent::MotionAnswer(Admitted {
            session_id: 11,
            event: MotionAnswer::Sent {
                created: boost_stamp,
                position: boost.command.position,
                refused: None,
            },
        })],
    );
    {
        let mut controls = app.world_mut().resource_mut::<Controls>();
        assert_eq!(controls.sample.last_sent, Some(boost_stamp));
        assert_eq!(
            controls
                .water
                .shoreline
                .observed
                .and_then(|seen| seen.checked_sub(controls.water.shoreline.sub_millis)),
            Some(boost_stamp)
        );
        assert!(controls.moved(Some(11), boost_stamp));
        controls.resolve_water_entry(false);
    }

    // Age the clocks together before each renderer frame. Their relative
    // sample time and fractional frame remainder stay intact.
    let frame = Duration::from_micros(16_600);
    let mut aged = Duration::ZERO;
    let ClientCommand::Step(mut continued) = (0..8)
        .find_map(|_| {
            {
                let mut controls = app.world_mut().resource_mut::<Controls>();
                controls.sample.last_accepted =
                    controls.sample.last_accepted.checked_sub(frame).unwrap();
                controls.sample.last_sent = controls
                    .sample
                    .last_sent
                    .and_then(|sent| sent.checked_sub(frame));
                controls.water.shoreline.observed = controls
                    .water
                    .shoreline
                    .observed
                    .and_then(|seen| seen.checked_sub(frame));
            }
            aged += frame;
            app.update();
            commands.try_recv().ok()
        })
        .expect("next sampled shoreline frame")
    else {
        panic!("expected a continuation movement request");
    };
    let StepCommand::Move(request) = &continued.command else {
        panic!("expected a continuation movement request");
    };
    assert!(matches!(request.mode, MovementMode::Shoreline(trace) if !trace.start));
    let elapsed = continued
        .stamp
        .created
        .duration_since(boost_stamp.checked_sub(aged).unwrap());
    assert!(elapsed >= Duration::from_millis(100));
    continued.stamp.created = boost.stamp.created + elapsed;
    worker
        .send_move_sample(
            continued.stamp.on(request),
            continued.stamp.created + queue_delay,
            |_| Ok(()),
        )
        .unwrap();
}
