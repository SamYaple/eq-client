use crate::keys::Act;
#[path = "levitation_tests.rs"]
mod levitation_tests;
#[path = "sit_tests.rs"]
mod sit_tests;
use eq_client_core::control::ControlAnswer;
use eq_client_core::money::CoinAnswer;
use eq_client_core::movement::MotionAnswer;
use eq_client_core::stamp::Stamped;
use eq_client_core::{inventory::InventoryAnswer, stamp::Admitted};
use eq_client_core::{
    movement::{Liquid, Liquids, RunSpeedMultiplier},
    options::Level,
};
use eq_client_core::{stamp::Stamp, targets::TargetCommand};

#[test]
fn a_ride_carries_the_feet_by_the_lifts_own_rise_across_any_frame_gap() {
    use eq_client_core::doors::{Door, DoorTable, DoorUpdate};
    use eq_client_core::movement::CollisionWorld;
    use std::time::{Duration, Instant};
    let start = Instant::now();
    let mut doors = DoorTable::default();
    let lift = Door {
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
    };
    doors.apply(&DoorUpdate::Spawn(vec![lift]), start);
    doors.apply(&DoorUpdate::Move { id: 4, action: 2 }, start);
    let world = CollisionWorld::new([
        [[-50.0, 0.0, -50.0], [50.0, 0.0, 50.0], [50.0, 0.0, -50.0]],
        [[-50.0, 0.0, -50.0], [-50.0, 0.0, 50.0], [50.0, 0.0, 50.0]],
    ])
    .unwrap();
    let mut reach = crate::doors::LiftReach::default();
    reach.0.insert(4, (Vec3::ZERO, 310.0));
    // A still or walking rider: the last sample stood on the lift at
    // 1 s, at 9 up; the next pass comes 600 ms later, the lift 5.4
    // higher, well past any step the sweep would take.
    let since = start + Duration::from_secs(1);
    let now = since + Duration::from_millis(600);
    let carried = super::ride(Some(&reach.0), &doors, Some((4, since)), now);
    assert_eq!(carried.carried, Some(4));
    assert!((carried.rise - 5.4).abs() < 0.01, "{carried:?}");
    assert!(!carried.sinking);
    // Carried up and stepped off onto the zone in the same pass, the
    // sample still names the lift that raised it, but the lift no
    // longer carries the next pass.
    let off = Vec3::new(30.0, 14.4, -1.0);
    assert_eq!(super::lift_support(&world, &reach.0, off), None);
    let (named, under) = super::request_support(carried, &world, Some(&reach.0), off);
    assert_eq!((named, under), (Some(4), None));
    assert_eq!(
        super::request_support(super::Ride::default(), &world, Some(&reach.0), off),
        (None, None)
    );
    // So the next pass, with the lift still rising, neither raises the
    // rider beside it nor names it, and when it later sinks a rider
    // standing on the platform beside it is not falling.
    let next = now + Duration::from_millis(500);
    let riding = under.map(|door| (door, now));
    let stepped_off = super::ride(Some(&reach.0), &doors, riding, next);
    assert_eq!(stepped_off, super::Ride::default());
    assert_eq!(
        super::request_support(stepped_off, &world, Some(&reach.0), off),
        (None, None)
    );
    let down = start + Duration::from_secs(31);
    assert!(!super::ride(Some(&reach.0), &doors, riding, down).sinking);
    // Nothing rides a door that is not a listed lift, or nothing named.
    let unlisted = crate::doors::LiftReach::default();
    assert_eq!(
        super::ride(Some(&unlisted.0), &doors, Some((4, since)), now),
        super::Ride::default()
    );
    assert_eq!(
        super::ride(Some(&reach.0), &doors, None, now),
        super::Ride::default()
    );
    // On its way back down (from 30 s), the rider falls at once.
    let down = start + Duration::from_secs(31);
    let sinking = super::ride(
        Some(&reach.0),
        &doors,
        Some((4, down)),
        down + Duration::from_millis(100),
    );
    assert_eq!(sinking.carried, None);
    assert!(sinking.sinking);
}

#[test]
fn a_still_rider_stands_on_a_risen_lift_only_inside_its_reach() {
    use eq_client_core::movement::{CollisionMesh, CollisionWorld};
    use std::sync::Arc;
    let deck = |y: f32| {
        Arc::new(
            CollisionMesh::new([
                [[-5.0, y, -5.0], [5.0, y, 5.0], [5.0, y, -5.0]],
                [[-5.0, y, -5.0], [-5.0, y, 5.0], [5.0, y, 5.0]],
            ])
            .unwrap(),
        )
    };
    let mut world = CollisionWorld::new([
        [[-50.0, 0.0, -50.0], [50.0, 0.0, 50.0], [50.0, 0.0, -50.0]],
        [[-50.0, 0.0, -50.0], [-50.0, 0.0, 50.0], [50.0, 0.0, 50.0]],
    ])
    .unwrap();
    let solid = eq_client_core::doors::Solidity::BOTH;
    world.set_door_obstacles_with(vec![(4, deck(0.5), solid)]);
    let mut lifts = crate::doors::LiftReach::default();
    lifts.0.insert(4, (Vec3::ZERO, 310.0));
    // Off the decks' diagonal seam.
    let feet = Vec3::new(2.0, 0.3, -1.0);
    let (door, raised) = super::lift_under(&world, &lifts.0, feet).unwrap();
    assert_eq!(door, 4);
    assert!(raised.distance(Vec3::new(feet.x, 0.5, feet.z)) < 0.001);
    assert_eq!(super::lift_support(&world, &lifts.0, raised), Some(4));
    // Standing level with the floor already, nothing new is sent.
    assert!(super::lift_under(&world, &lifts.0, raised).is_none());
    // Past the door's reach it carries no one.
    lifts.0.insert(4, (Vec3::new(400.0, 0.0, 0.0), 310.0));
    assert!(super::lift_under(&world, &lifts.0, feet).is_none());
    assert_eq!(super::lift_support(&world, &lifts.0, raised), None);
    // A door that is not a listed lift carries no one either.
    lifts.0.clear();
    assert!(super::lift_under(&world, &lifts.0, feet).is_none());
    // A surface inside the body's height does not keep it off the
    // floor: the program tests nothing above the rider (read R1d).
    lifts.0.insert(4, (Vec3::ZERO, 310.0));
    let mut capped = CollisionWorld::new([
        [[-50.0, 0.0, -50.0], [50.0, 0.0, 50.0], [50.0, 0.0, -50.0]],
        [[-50.0, 0.0, -50.0], [-50.0, 0.0, 50.0], [50.0, 0.0, 50.0]],
        [[-5.0, 4.0, -5.0], [5.0, 4.0, 5.0], [5.0, 4.0, -5.0]],
        [[-5.0, 4.0, -5.0], [-5.0, 4.0, 5.0], [5.0, 4.0, 5.0]],
    ])
    .unwrap();
    capped.set_door_obstacles_with(vec![(4, deck(0.5), solid)]);
    assert!(
        capped
            .clearance(Vec3::new(2.0, 0.5, -1.0), 6.0, 0.0)
            .is_some_and(|c| c <= 0.0)
    );
    let (door, raised) = super::lift_under(&capped, &lifts.0, feet).unwrap();
    assert_eq!(door, 4);
    assert!((raised.y - 0.5).abs() < 0.001, "{raised:?}");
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
    assert!(world.clearance(feet, 6.0, 0.0).is_some_and(|c| c <= 0.0));
    assert_eq!(super::lift_support(&world, &reach.0, feet), Some(4));
    assert!(!frame::unsupported(&world, feet, 0.501));
    // When it returns the rider falls with it, past nothing of the
    // zone's, onto its floor below.
    let down = start + Duration::from_secs(31);
    let sinking = super::ride(Some(&reach.0), &doors, Some((4, top)), down);
    assert!(sinking.sinking);
    world.set_door_obstacles_with(vec![(4, deck(80.0), solid)]);
    assert!(frame::unsupported(&world, feet, 0.501));
    let landing = Vec3::new(feet.x, 80.0, feet.z);
    assert_eq!(super::lift_support(&world, &reach.0, landing), Some(4));
}

#[test]
fn feet_at_rest_over_the_ground_tolerance_fall_as_the_programs_do() {
    // The programs take feet up to 0.5 + 0.001 over a floor as on it
    // (R-s). A rider a `#goto` left 1.86 above its deck (the #631
    // rerun, 6.648) is past that and falls; 0.3 over stays. A client
    // with no read physics keeps the grounded step's 2.
    let world = eq_client_core::movement::CollisionWorld::new([
        [[-50.0, 0.0, -50.0], [50.0, 0.0, 50.0], [50.0, 0.0, -50.0]],
        [[-50.0, 0.0, -50.0], [-50.0, 0.0, 50.0], [50.0, 0.0, 50.0]],
    ])
    .unwrap();
    let titanium = physics(InstalledClient::Titanium, None).ground_tolerance;
    let mac = physics(InstalledClient::EqMac, None).ground_tolerance;
    for tolerance in [titanium, mac] {
        assert!((tolerance - 0.501).abs() < 1e-6, "{tolerance}");
        assert!(!frame::unsupported(
            &world,
            Vec3::new(0.0, 0.3, 0.0),
            tolerance
        ));
        assert!(!frame::unsupported(
            &world,
            Vec3::new(0.0, 0.501, 0.0),
            tolerance
        ));
        assert!(frame::unsupported(
            &world,
            Vec3::new(0.0, 1.86, 0.0),
            tolerance
        ));
    }
    let provisional = PROVISIONAL_PHYSICS.ground_tolerance;
    assert!(!frame::unsupported(
        &world,
        Vec3::new(0.0, 1.86, 0.0),
        provisional
    ));
}

#[test]
fn a_walk_up_and_down_stairs_and_across_a_slope_never_rests_in_the_air() {
    // 6.648: with the programs' 0.501 ground tolerance, feet that an
    // ordinary walk's step leaves on the ground count as on it at rest,
    // and a walk that stops rests on a floor: nothing on stairs or a
    // slope flickers between standing and falling.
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
                    !grounded || !frame::unsupported(&world, feet, titanium.ground_tolerance),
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
                !frame::unsupported(&world, feet, titanium.ground_tolerance),
                "{name} {direction} at rest: {feet:?}"
            );
        }
    }
}

fn movement_choice(app: &mut App, fix: Fix, on: bool) {
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .qol
        .set(fix, on);
    let options = eq_client_core::movement::options(
        &app.world()
            .resource::<crate::options::OptionsState>()
            .options
            .qol,
    );
    let mut controls = app.world_mut().resource_mut::<Controls>();
    controls.choose_movement(options);
    // These motion fixtures start after the policy's new local gate. Its
    // first-frame hold is exercised separately below.
    controls.sample.last_accepted = Instant::now()
        .checked_sub(Duration::from_millis(100))
        .unwrap();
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

#[test]
fn the_run_multiplier_only_changes_granted_forward_speed() {
    let mut controls = Controls {
        granted: GrantedControls {
            speed: Some(6.0),
            backward_speed: Some(2.0),
            walk_speed: Some(1.5),
            strafe_speed: Some(3.0),
            ..Default::default()
        },
        ..Controls::default()
    };
    let map = KeyMap::for_client(InstalledClient::Titanium);
    let keys = ButtonInput::<KeyCode>::default();
    let intent = |controls: &Controls, act| {
        controls.intent_from(&keys, &map, &[act], true, (0.0, 0.0), None)
    };
    for (percent, speed) in [(100, 6.0), (110, 6.6), (120, 7.2), (140, 8.4)] {
        controls.choices.movement_options.run_speed_multiplier =
            RunSpeedMultiplier::from_percent(percent).unwrap();
        controls.choices.walking = false;
        assert!((intent(&controls, Act::Forward).speed - speed).abs() < 0.001);
        assert!((intent(&controls, Act::Back).speed - 2.0).abs() < 0.001);
        assert!((intent(&controls, Act::StrafeLeft).speed - 3.0).abs() < 0.001);
        controls.choices.walking = true;
        assert!((intent(&controls, Act::Forward).speed - 1.5).abs() < 0.001);
    }
}

#[test]
fn a_strafe_takes_the_walking_rate_with_walking_selected() {
    // Titanium strafes on the selected base speed (the R5 audit's S1):
    // the grant's strafe rate running, its walking rate walking.
    let mut controls = Controls {
        granted: GrantedControls {
            speed: Some(6.0),
            walk_speed: Some(4.0),
            strafe_speed: Some(6.0),
            strafe_walk_speed: Some(4.0),
            ..Default::default()
        },
        ..Controls::default()
    };
    let map = KeyMap::for_client(InstalledClient::Titanium);
    let keys = ButtonInput::<KeyCode>::default();
    let strafe = |controls: &Controls| {
        let intent = controls.intent_from(&keys, &map, &[Act::StrafeLeft], true, (0.0, 0.0), None);
        (intent.speed, intent.mode)
    };
    // The sample names the pace it takes, so the session bounds it by
    // the same rate (6.540).
    let (speed, mode) = strafe(&controls);
    assert!((speed - 6.0).abs() < 0.001);
    assert_eq!(mode, MovementMode::Strafe(Pace::Run));
    controls.choices.walking = true;
    let (speed, mode) = strafe(&controls);
    assert!((speed - 4.0).abs() < 0.001);
    assert_eq!(mode, MovementMode::Strafe(Pace::Walk));
    // Without a walking rate, one rate for both; still a walking strafe,
    // which the session then bounds by that one rate.
    controls.granted.strafe_walk_speed = None;
    let (speed, mode) = strafe(&controls);
    assert!((speed - 6.0).abs() < 0.001);
    assert_eq!(mode, MovementMode::Strafe(Pace::Walk));
}

#[test]
fn winded_opt_in_moves_during_stun_without_releasing_the_stun_or_jumping() {
    let (mut app, receiver) = app();
    movement_choice(&mut app, Fix::WalkWhileWinded, true);
    app.world_mut().resource_mut::<Controls>().vertical.airborne =
        Some(AirborneController::default());
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Space);
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [eq_client_core::WorldEvent::ControlAnswer(Admitted {
            session_id: 11,
            event: ControlAnswer::Stun {
                revision: 1,
                state: eq_client_core::control::StunState::Stunned,
            },
        })],
    );
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(request),
    }) = receiver.try_recv().expect("opted-in walking")
    else {
        panic!("unexpected command");
    };
    let request = stamp.on(request);
    assert!(request.command.position.x < 0.0);
    assert!(request.command.position.x.hypot(request.command.position.y) <= 0.601);
    assert!(
        app.world()
            .resource::<online::OnlineState>()
            .world()
            .is_stunned()
    );
    assert!(
        receiver.try_recv().is_err(),
        "no jump or posture send while stunned"
    );
    accept(&mut app, &request);
    movement_choice(&mut app, Fix::WalkWhileWinded, false);
    app.update();
    assert!(
        receiver.try_recv().is_err(),
        "turning the option off restores the hold"
    );
}

#[test]
fn unconscious_hp_holds_voluntary_motion_even_with_movement_departures() {
    for hp in [1, 0, -1] {
        let (mut app, receiver) = app();
        for fix in [
            Fix::WalkWhileWinded,
            Fix::MoveWhileFeigned,
            Fix::Fly,
            Fix::JesusMode,
        ] {
            movement_choice(&mut app, fix, true);
        }
        app.world_mut().resource_mut::<Controls>().choices.autorun = true;
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Space);
        crate::online::testing::news(
            &mut app.world_mut().resource_mut::<online::OnlineState>(),
            [
                eq_client_core::WorldEvent::Inventory(
                    eq_client_core::inventory::InventoryUpdate::Snapshot(Vec::new()),
                ),
                eq_client_core::WorldEvent::HitPoints {
                    spawn_id: 7,
                    current: hp,
                    maximum: 23,
                    items: eq_client_core::ItemHitPoints::LeftOut,
                },
            ],
        );
        app.update();
        let commands: Vec<_> = receiver.try_iter().collect();
        if hp > 0 {
            assert!(!commands.is_empty(), "positive 1 HP is still awake");
        } else {
            assert!(commands.is_empty(), "unconscious HP {hp}: {commands:?}");
            let controls = app.world().resource::<Controls>();
            assert!(!controls.choices.autorun);
            assert!(controls.vertical.jump.is_none());
            assert!(controls.turn.facing.is_none());
        }
    }
}

#[test]
fn flight_normalizes_diagonals_and_never_boosts_vertical_speed() {
    let mut controls = Controls {
        granted: GrantedControls {
            speed: Some(6.0),
            ..Default::default()
        },
        choices: ChoiceControls {
            movement_options: eq_client_core::movement::MovementOptions {
                fly: true,
                ..Default::default()
            },
            ..Default::default()
        },
        ..Controls::default()
    };
    let map = KeyMap::for_client(InstalledClient::Titanium);
    let keys = ButtonInput::<KeyCode>::default();
    let intent = controls.intent_from(
        &keys,
        &map,
        &[Act::Forward, Act::Jump],
        true,
        (0.0, 128.0),
        None,
    );
    assert!((intent.direction.length() - 1.0).abs() < 0.001);
    assert!(intent.direction.y > 0.7);
    let opposite = controls.intent_from(
        &keys,
        &map,
        &[Act::Jump, Act::Duck],
        true,
        (0.0, 128.0),
        None,
    );
    assert!(opposite.direction.length() < f32::EPSILON);
    controls.choices.movement_options.run_speed_multiplier = RunSpeedMultiplier::MAX;
    let up = controls.intent_from(&keys, &map, &[Act::Jump], true, (0.0, 128.0), None);
    assert!((up.direction.y * up.speed - 6.0).abs() < 0.001);
    let boosted = controls.intent_from(
        &keys,
        &map,
        &[Act::Forward, Act::Jump],
        true,
        (0.0, 128.0),
        None,
    );
    assert!(
        (boosted.direction.y * boosted.speed - intent.direction.y * intent.speed).abs() < 0.001
    );
}

#[test]
fn flight_combines_forward_and_either_strafe_without_turning_the_body() {
    let controls = Controls {
        granted: GrantedControls {
            speed: Some(6.0),
            strafe_speed: Some(3.0),
            ..Default::default()
        },
        choices: ChoiceControls {
            movement_options: eq_client_core::movement::MovementOptions {
                fly: true,
                ..Default::default()
            },
            ..Default::default()
        },
        ..Controls::default()
    };
    let map = KeyMap::for_client(InstalledClient::Titanium);
    for (act, side) in [(Act::StrafeLeft, 1.0), (Act::StrafeRight, -1.0)] {
        let input = controls.intent_from(
            &ButtonInput::default(),
            &map,
            &[Act::Forward, act],
            true,
            (0.0, 0.0),
            None,
        );
        let h = eq_client_core::render_heading(0.0);
        let f = Vec3::new(h.sin(), 0.0, h.cos());
        let expected = (f + f.cross(Vec3::Y) * (-side * 0.5)).normalize();
        assert!(
            input.direction.abs_diff_eq(expected, 1e-5),
            "{:?} vs {expected:?}",
            input.direction
        );
        assert!(input.preserve_facing);
        assert_eq!(input.mode, MovementMode::Forward);
    }
}

#[test]
fn flight_sends_both_held_axes_and_drops_the_released_axis() {
    let (mut app, rx) = app();
    movement_choice(&mut app, Fix::Fly, true);
    for (act, key) in [
        (Act::Forward, KeyCode::KeyW),
        (Act::StrafeRight, KeyCode::KeyD),
    ] {
        crate::keys::testing::bind(&mut app, act, crate::keys::Chord::key(key));
    }
    app.world_mut()
        .resource_mut::<Controls>()
        .granted
        .diagonal_rates = DiagonalRates {
        run: Some(3.0),
        walk: Some(1.5),
    };
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.reset_all();
    keys.press(KeyCode::KeyW);
    keys.press(KeyCode::KeyD);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(combined),
    }) = rx.try_recv().unwrap()
    else {
        panic!("expected flight movement")
    };
    let combined = stamp.on(combined);
    assert_eq!(combined.command.mode, MovementMode::Forward);
    assert!(
        combined.command.position.x.abs() > 0.01 && combined.command.position.y.abs() > 0.01,
        "{:?}",
        combined.command.position
    );
    accept(&mut app, &combined);
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.clear();
    keys.release(KeyCode::KeyD);
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(straight),
        ..
    }) = rx.try_recv().unwrap()
    else {
        panic!("expected forward movement")
    };
    let dx = straight.position.x - combined.command.position.x;
    let dy = straight.position.y - combined.command.position.y;
    assert!(dx.abs().min(dy.abs()) < 0.001 && dx.abs().max(dy.abs()) > 0.01);
    assert_eq!(straight.position.heading, combined.command.position.heading);
}

#[test]
fn flight_ascends_hovers_and_descends_without_jump_notices_then_resumes_gravity() {
    let (mut app, receiver) = app();
    movement_choice(&mut app, Fix::Fly, true);
    crate::keys::testing::bind(&mut app, Act::Duck, crate::keys::Chord::key(KeyCode::KeyC));
    {
        let mut online = app.world_mut().resource_mut::<online::OnlineState>();
        let mut player = online.world().player().unwrap().clone();
        player.position = world_position([0.0, 13.0, 0.0], 128.0);
        crate::online::testing::admit(&mut online, 11, player);
    }
    app.world_mut().resource_mut::<Controls>().vertical.airborne =
        Some(AirborneController::default());
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
    assert!(receiver.try_recv().is_err(), "an idle flyer hovers");
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Space);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(up),
    }) = receiver.try_recv().expect("ascending sample")
    else {
        panic!("unexpected command");
    };
    let up = stamp.on(up);
    assert!((up.command.position.z - 13.6).abs() < 0.001);
    assert!((up.command.position.heading - 128.0).abs() < 0.001);
    assert!(receiver.try_recv().is_err(), "flight sends no jump notice");
    accept(&mut app, &up);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(stop),
    }) = receiver.try_recv().expect("hover stop")
    else {
        panic!("unexpected command");
    };
    let stop = stamp.on(stop);
    assert!((stop.command.position.z - up.command.position.z).abs() < 0.001);
    accept(&mut app, &stop);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyC);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(down),
    }) = receiver.try_recv().expect("descending sample")
    else {
        panic!("unexpected command");
    };
    let down = stamp.on(down);
    assert!(
        down.command.position.z < stop.command.position.z
            && down.command.position.z >= stop.command.position.z - 0.601
    );
    assert!(receiver.try_recv().is_err());
    accept(&mut app, &down);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    movement_choice(&mut app, Fix::Fly, false);
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(fall),
        ..
    }) = receiver.try_recv().expect("gravity resumes")
    else {
        panic!("unexpected command");
    };
    assert_eq!(fall.mode, MovementMode::Fall);
    assert!(fall.position.z < down.command.position.z);
}

#[test]
fn flight_requires_a_separate_stun_opt_in_and_never_supplies_unknown_speed() {
    let (mut app, receiver) = app();
    movement_choice(&mut app, Fix::Fly, true);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Space);
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [eq_client_core::WorldEvent::ControlAnswer(Admitted {
            session_id: 11,
            event: ControlAnswer::Stun {
                revision: 1,
                state: eq_client_core::control::StunState::Stunned,
            },
        })],
    );
    app.update();
    assert!(receiver.try_recv().is_err());
    movement_choice(&mut app, Fix::WalkWhileWinded, true);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(request),
    }) = receiver.try_recv().expect("separate stun opt-in")
    else {
        panic!("unexpected command");
    };
    let request = stamp.on(request);
    assert!(
        (request.command.position.z - 3.0).abs() < 0.001,
        "winded never lifts the flight height hold"
    );
    assert!(request.command.position.x < 0.0);
    accept(&mut app, &request);
    app.world_mut().resource_mut::<Controls>().reset(None);
    app.update();
    assert!(receiver.try_recv().is_err());
}

#[test]
fn toggling_flight_at_floor_contact_keeps_height_and_restores_ground_motion() {
    let (mut app, receiver) = app();
    movement_choice(&mut app, Fix::Fly, true);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(flying),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("flight sample")
    };
    let flying = stamp.on(flying);
    assert!(flying.command.position.x < 0.0);
    assert!((flying.command.position.z - 3.0).abs() < 0.001);
    accept(&mut app, &flying);
    movement_choice(&mut app, Fix::Fly, false);
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(grounded),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("ground sample")
    };
    assert!(grounded.position.x < flying.command.position.x);
    assert!((grounded.position.z - 3.0).abs() < 0.001);
    assert!(
        receiver.try_recv().is_err(),
        "a contact transition invents no jump or damage"
    );
}

#[test]
fn every_movement_opt_in_keeps_unknown_disconnected_and_dead_gates() {
    for state in 0..3 {
        let (mut app, receiver) = app();
        app.world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .set_level(Level::RunSpeed, 140);
        for fix in [Fix::WalkWhileWinded, Fix::Fly, Fix::JesusMode] {
            movement_choice(&mut app, fix, true);
        }
        match state {
            0 => app.world_mut().resource_mut::<Controls>().reset(None),
            1 => crate::online::testing::connect(
                &mut app.world_mut().resource_mut::<online::OnlineState>(),
                false,
            ),
            _ => crate::online::testing::news(
                &mut app.world_mut().resource_mut::<online::OnlineState>(),
                [eq_client_core::WorldEvent::Death(eq_client_core::Death {
                    spawn_id: 7,
                    killer_id: 0,
                    corpse_id: 0,
                    bind_zone_id: 0,
                    corpse_name: None,
                })],
            ),
        }
        app.update();
        assert!(receiver.try_recv().is_err(), "state {state}");
        assert!(app.world().resource::<Controls>().granted.speed.is_none());
    }
}

#[test]
fn stun_pauses_autorun_and_discards_queued_input_without_banking_distance() {
    let (mut app, receiver) = app();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    {
        let mut controls = app.world_mut().resource_mut::<Controls>();
        controls.choices.autorun = true;
        controls.vertical.jump = Some(Instant::now());
        controls.vertical.crouch = Some(Crouch::Until(Instant::now()));
        controls.turn.facing = Some(256.0);
        controls.sample.taps.0.push((FORWARD_KEY, Instant::now()));
    }
    let update = |app: &mut App, revision, state| {
        let mut online = app.world_mut().resource_mut::<online::OnlineState>();
        crate::online::testing::news(
            &mut online,
            [eq_client_core::WorldEvent::ControlAnswer(Admitted {
                session_id: 11,
                event: ControlAnswer::Stun { revision, state },
            })],
        );
    };
    update(&mut app, 1, eq_client_core::control::StunState::Stunned);
    app.update();
    assert!(receiver.try_recv().is_err());
    let controls = app.world().resource::<Controls>();
    assert!(controls.granted.speed.is_some());
    assert!(
        controls.choices.autorun
            && controls.vertical.jump.is_none()
            && controls.vertical.crouch.is_none()
    );
    assert!(controls.sample.taps.0.is_empty() && controls.turn.facing.is_none());
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    update(&mut app, 2, eq_client_core::control::StunState::Clear);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(resumed),
    }) = receiver.try_recv().expect("autorun should resume")
    else {
        panic!("unexpected command");
    };
    let resumed = stamp.on(resumed);
    assert!(resumed.command.position.x.hypot(resumed.command.position.y) <= 0.601);
    assert!(app.world().resource::<Controls>().choices.autorun);
    accept(&mut app, &resumed);
    // A whole stun can pass between render frames. Its revision still
    // withdraws intent accumulated before the session's interruption.
    {
        let mut controls = app.world_mut().resource_mut::<Controls>();
        controls.vertical.jump = Some(Instant::now());
        controls.sample.last_accepted = Instant::now()
            .checked_sub(Duration::from_millis(150))
            .unwrap();
    }
    update(&mut app, 3, eq_client_core::control::StunState::Stunned);
    update(&mut app, 4, eq_client_core::control::StunState::Clear);
    app.update();
    let controls = app.world().resource::<Controls>();
    assert!(controls.choices.autorun && controls.vertical.jump.is_none());
    assert!(!receiver.try_iter().any(|command| matches!(
        command,
        ClientCommand::Posture(Stamped {
            command: PostureCommand::Jump { .. },
            ..
        })
    )));
}

#[test]
fn a_physically_held_key_resumes_after_stun_without_release_and_repress() {
    let (mut app, receiver) = app();
    let update = |app: &mut App, revision, state| {
        let mut online = app.world_mut().resource_mut::<online::OnlineState>();
        crate::online::testing::news(
            &mut online,
            [eq_client_core::WorldEvent::ControlAnswer(Admitted {
                session_id: 11,
                event: ControlAnswer::Stun { revision, state },
            })],
        );
    };
    update(&mut app, 1, eq_client_core::control::StunState::Stunned);
    app.update();
    assert!(receiver.try_recv().is_err());
    update(&mut app, 2, eq_client_core::control::StunState::Clear);
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(resumed),
        ..
    }) = receiver.try_recv().expect("held key should resume")
    else {
        panic!("unexpected command");
    };
    assert!(resumed.position.x < 0.0);
    assert!(resumed.position.x.hypot(resumed.position.y) <= 0.601);
}

#[test]
fn stun_keeps_passive_falling_and_blocks_held_horizontal_input() {
    let (mut app, receiver) = app();
    {
        let mut online = app.world_mut().resource_mut::<online::OnlineState>();
        let mut player = online.world().player().unwrap().clone();
        player.position = world_position([0.0, 53.0, 0.0], 0.0);
        crate::online::testing::admit(&mut online, 11, player);
        crate::online::testing::news(
            &mut online,
            [eq_client_core::WorldEvent::ControlAnswer(Admitted {
                session_id: 11,
                event: ControlAnswer::Stun {
                    revision: 1,
                    state: eq_client_core::control::StunState::Stunned,
                },
            })],
        );
    }
    {
        let mut controls = app.world_mut().resource_mut::<Controls>();
        controls.vertical.airborne = Some(AirborneController::default());
        controls.choices.autorun = true;
        controls.sample.last_accepted = Instant::now()
            .checked_sub(Duration::from_millis(150))
            .unwrap();
    }
    app.update();
    let commands: Vec<_> = receiver.try_iter().collect();
    let request = commands
        .iter()
        .find_map(|command| match command {
            ClientCommand::Step(Stamped {
                stamp,
                command: StepCommand::Move(request),
            }) => Some(stamp.on(request)),
            _ => None,
        })
        .expect("passive fall missing");
    assert_eq!(request.command.mode, MovementMode::Fall);
    assert!(
        request.command.position.x.abs() < f32::EPSILON
            && request.command.position.y.abs() < f32::EPSILON
    );
    assert!(request.command.position.z < 53.0);
    assert!(!commands.iter().any(|command| matches!(
        command,
        ClientCommand::Posture(Stamped {
            command: PostureCommand::Jump { .. },
            ..
        })
    )));
}

/// A size 6 human, standing 3.75 above its feet.
const HUMAN: super::PlayerBody = super::PlayerBody {
    feet_offset: 3.75,
    height: 6.0,
    size: 6.0,
};
#[test]
fn visual_motion_interpolates_without_extrapolation_and_preserves_scale() {
    let mut visual = super::VisualMotion::start(
        crate::motion::Drawn::IDENTITY,
        super::Segment {
            to: crate::motion::Drawn::from_xyz(10.0, 0.0, 0.0),
            span: 0.1,
            snap: false,
            follow_heading: false,
            pose: None,
        },
    );
    let mut transform = crate::motion::Drawn::from_scale(bevy::prelude::Vec3::splat(2.0));
    visual.advance(0.05, &mut transform);
    assert!((transform.translation.x - 5.0).abs() < 0.001);
    visual.advance(1.0, &mut transform);
    assert_eq!(transform.translation, visual.to.translation);
    assert_eq!(transform.scale, bevy::prelude::Vec3::splat(2.0));
}

#[test]
fn each_sample_plays_over_the_span_it_covers_in_turn() {
    use bevy::prelude::Vec3;
    let mut controls = super::Controls {
        sample: super::SampleControls {
            sent_span: super::MAX_CYCLE,
            ..Default::default()
        },
        ..super::Controls::default()
    };
    controls.display_sample(
        crate::motion::Drawn::IDENTITY,
        eq_client_core::world_position([10.0, 0.0, 0.0], 0.0),
    );
    // The next is accepted while the first still plays: it waits.
    controls.sample.sent_span = 0.1;
    controls.display_sample(
        crate::motion::Drawn::from_xyz(4.0, 0.0, 0.0),
        eq_client_core::world_position([14.0, 0.0, 0.0], 0.0),
    );
    let visual = controls.display.visual.as_mut().unwrap();
    assert!((visual.duration - super::MAX_CYCLE).abs() < f32::EPSILON);
    let mut shown = crate::motion::Drawn::IDENTITY;
    visual.advance(0.2, &mut shown);
    assert!((shown.translation - Vec3::new(8.0, 0.0, 0.0)).length() < 0.001);
    // Past the first's end, the time left over plays the second.
    visual.advance(0.1, &mut shown);
    assert!((shown.translation - Vec3::new(12.0, 0.0, 0.0)).length() < 0.001);
    // Never past the newest accepted position.
    visual.advance(1.0, &mut shown);
    assert!((shown.translation - Vec3::new(14.0, 0.0, 0.0)).length() < 0.001);
    assert!(visual.finished());
}

/// Runs a held run for `seconds` at 60 frames a second: a sample goes
/// out at the first frame 100 ms after the last answer, covering the
/// time since the last went out, and its answer comes back after the
/// round trip `trips` gives in frames. Each frame's shown speed comes
/// back, and `show` is told of each answer: the sample's end, the time
/// it covers and the time between the last two answers.
fn held_run(
    seconds: f32,
    trips: &[u32],
    mut show: impl FnMut(f32, f32, f32),
    mut play: impl FnMut(f32) -> f32,
) -> Vec<f32> {
    const FRAME: f32 = 1.0 / 60.0;
    const SPEED: f32 = 30.0;
    let mut speeds = Vec::new();
    let (mut sent_at, mut answered_at, mut position) = (0.0_f32, -1.0_f32, 0.0_f32);
    let mut out: Option<(u32, f32, f32)> = None;
    let mut sent = 0_usize;
    let mut shown = 0.0_f32;
    let frames = std::iter::successors(Some(0_u16), |frame| frame.checked_add(1))
        .map(|frame| (u32::from(frame), f32::from(frame) * FRAME))
        .take_while(|(_, now)| *now < seconds);
    for (frame, now) in frames {
        if let Some((due, end, span)) = out
            && frame >= due
        {
            out = None;
            show(end, span, now - answered_at);
            answered_at = now;
        }
        if out.is_none() && now - answered_at >= 0.1 - 1e-4 {
            let span = (now - sent_at).min(super::MAX_CYCLE);
            position += SPEED * span;
            sent_at = now;
            out = Some((frame + trips[sent % trips.len()], position, span));
            sent += 1;
        }
        let next = play(FRAME);
        speeds.push((next - shown) / FRAME);
        shown = next;
    }
    speeds
}

#[test]
fn the_shown_pace_holds_steady_through_jittered_round_trips() {
    use std::cell::RefCell;
    // Round trips of none to two frames, as the session's answers come.
    let trips = [1, 0, 2, 1, 1, 0, 2, 2, 0, 1];
    // The rule before 6.340, kept here as the hypothesis's check: each
    // answer eased from where the model stood over the time between the
    // last two answers. The pace swings with the round trips.
    let eased = RefCell::new((0.0_f32, 0.0_f32, 0.0_f32, 0.1_f32));
    let before = held_run(
        4.0,
        &trips,
        |end, _, between| {
            let (from, to, elapsed, duration) = *eased.borrow();
            let shown = from + (to - from) * (elapsed / duration).min(1.0);
            *eased.borrow_mut() = (shown, end, 0.0, between.clamp(0.05, super::MAX_CYCLE));
        },
        |seconds| {
            let mut state = eased.borrow_mut();
            state.2 += seconds;
            state.0 + (state.1 - state.0) * (state.2 / state.3).min(1.0)
        },
    );
    let swing = |speeds: &[f32]| {
        speeds[60..]
            .iter()
            .map(|speed| (speed / 30.0 - 1.0).abs())
            .fold(0.0_f32, f32::max)
    };
    assert!(swing(&before) > 0.1, "{}", swing(&before));
    // Played back over the time each covers, the pace stays the run's.
    let controls = RefCell::new(super::Controls::default());
    let shown = RefCell::new(crate::motion::Drawn::IDENTITY);
    let after = held_run(
        4.0,
        &trips,
        |end, span, _| {
            let mut controls = controls.borrow_mut();
            controls.sample.sent_span = span;
            let from = *shown.borrow();
            controls.display_sample(from, eq_client_core::world_position([end, 0.0, 0.0], 0.0));
        },
        |seconds| {
            let mut controls = controls.borrow_mut();
            let mut shown = shown.borrow_mut();
            if let Some(visual) = controls.display.visual.as_mut() {
                visual.advance(seconds, &mut shown);
                if visual.finished() {
                    controls.display.visual = None;
                }
            }
            shown.translation.x
        },
    );
    assert!(swing(&after) < 0.02, "{}", swing(&after));
}

#[test]
fn one_sample_never_climbs_more_than_the_movement_guard_accepts() {
    use eq_client_core::movement::{AirborneController, CollisionWorld, MAX_GROUNDED_STEP};
    // Steep stairs: each slice of a fast sample can climb a whole step.
    let mut triangles = vec![
        [[-20.0, 0.0, -10.0], [0.0, 0.0, 10.0], [0.0, 0.0, -10.0]],
        [[-20.0, 0.0, -10.0], [-20.0, 0.0, 10.0], [0.0, 0.0, 10.0]],
    ];
    for step in 0..10_u8 {
        let (x0, x1) = (f32::from(step) * 0.6, f32::from(step + 1) * 0.6);
        let (low, top) = (f32::from(step) * 1.5, f32::from(step + 1) * 1.5);
        triangles.extend([
            [[x0, top, -10.0], [x1, top, 10.0], [x1, top, -10.0]],
            [[x0, top, -10.0], [x0, top, 10.0], [x1, top, 10.0]],
            [[x0, low, -10.0], [x0, top, -10.0], [x0, top, 10.0]],
            [[x0, low, -10.0], [x0, top, 10.0], [x0, low, 10.0]],
        ]);
    }
    let world = CollisionWorld::new(triangles).unwrap();
    let mut airborne = AirborneController::default();
    let start = Vec3::new(-0.5, 0.0, 0.0);
    let end = super::fall_step(
        &mut airborne,
        &world,
        PROVISIONAL_PHYSICS,
        None,
        start,
        Vec3::X * 3.0,
        0.25,
        6.0,
        false,
    );
    assert!(end.x > start.x, "{end:?}");
    assert!(end.y - start.y <= MAX_GROUNDED_STEP, "{end:?}");
    let next = super::fall_step(
        &mut airborne,
        &world,
        PROVISIONAL_PHYSICS,
        None,
        end,
        Vec3::X * 3.0,
        0.25,
        6.0,
        false,
    );
    assert!(
        next.y > end.y && next.y - end.y <= MAX_GROUNDED_STEP,
        "{next:?}"
    );
}

#[test]
fn a_jump_starts_in_the_first_slice_and_keeps_its_arc_across_samples() {
    use eq_client_core::movement::{AirborneController, CollisionWorld};
    let world = CollisionWorld::new([
        [[-20.0, 0.0, -20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, 20.0]],
    ])
    .unwrap();
    let mut airborne = AirborneController::default();
    let still = super::fall_step(
        &mut airborne,
        &world,
        PROVISIONAL_PHYSICS,
        None,
        Vec3::ZERO,
        Vec3::ZERO,
        0.15,
        6.0,
        false,
    );
    assert!(still.y.abs() < 0.001 && airborne.velocity() == 0.0);
    let rising = super::fall_step(
        &mut airborne,
        &world,
        PROVISIONAL_PHYSICS,
        None,
        still,
        Vec3::X,
        0.15,
        6.0,
        true,
    );
    assert!(rising.y > 0.5 && rising.x > 0.9, "{rising:?}");
    assert!(airborne.velocity() > 0.0);
    // Released keys: the arc continues and lands back on the ground.
    let mut feet = rising;
    for _ in 0..10 {
        feet = super::fall_step(
            &mut airborne,
            &world,
            PROVISIONAL_PHYSICS,
            None,
            feet,
            Vec3::ZERO,
            0.15,
            6.0,
            false,
        );
    }
    assert!(
        feet.y.abs() < 0.001 && airborne.velocity() == 0.0,
        "{feet:?}"
    );
}

#[test]
fn our_own_vertical_speed_goes_while_in_the_air_and_none_on_the_ground_or_landing() {
    // The programs send their actor's vertical speed in the air and 0 on
    // the ground and on the landing (capture-derived, 6.617): a jump
    // rises, then falls, then lands; a walk off a ledge falls.
    use eq_client_core::movement::{AirborneController, CollisionWorld};
    let world = CollisionWorld::new([
        [[-20.0, 0.0, -20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, 20.0]],
    ])
    .unwrap();
    let titanium = physics(InstalledClient::Titanium, None);
    let step = |airborne: &mut AirborneController, feet, delta, jump| {
        super::fall_step(
            airborne, &world, titanium, None, feet, delta, 0.15, 6.0, jump,
        )
    };
    let mut airborne = AirborneController::default();
    let feet = step(&mut airborne, Vec3::ZERO, Vec3::X, false);
    assert_eq!(super::own_vertical_speed(Some(&airborne)), None, "a walk");
    assert_eq!(super::own_vertical_speed(None), None);
    let mut feet = step(&mut airborne, feet, Vec3::ZERO, true);
    let rising = super::own_vertical_speed(Some(&airborne)).expect("take-off");
    assert!(rising > 0.0 && rising < titanium.jump_speed, "{rising}");
    assert!((rising - airborne.velocity()).abs() < f32::EPSILON);
    let mut speeds = vec![rising];
    while airborne.peak().is_some() {
        feet = step(&mut airborne, feet, Vec3::ZERO, false);
        speeds.push(super::own_vertical_speed(Some(&airborne)).unwrap_or(0.0));
        assert!(speeds.len() < 40, "the jump lands");
    }
    assert!(feet.y.abs() < 0.001, "{feet:?}");
    assert_eq!(speeds.last(), Some(&0.0), "the landing sends none");
    assert!(speeds.iter().any(|speed| *speed < 0.0), "{speeds:?}");
    assert!(
        speeds[..speeds.len() - 1].iter().all(|speed| *speed != 0.0),
        "{speeds:?}"
    );
    // A walk off the edge falls at the fall's own speed.
    let mut falling = AirborneController::default();
    step(
        &mut falling,
        Vec3::new(19.5, 0.0, 0.0),
        Vec3::X * 3.0,
        false,
    );
    assert!(
        super::own_vertical_speed(Some(&falling)).is_some_and(|speed| speed < 0.0),
        "{}",
        falling.velocity()
    );
}

#[test]
fn a_jump_sample_carries_its_take_off_speed() {
    let (mut app, receiver) = standing_jump(InstalledClient::EqMac);
    app.update();
    app.update();
    let earlier = Instant::now()
        .checked_sub(Duration::from_millis(1))
        .unwrap();
    app.world_mut().resource_mut::<Controls>().vertical.crouch = Some(Crouch::Until(earlier));
    app.update();
    let moves: Vec<Stamped<MovementRequest>> = receiver
        .try_iter()
        .filter_map(|command| match command {
            ClientCommand::Step(Stamped {
                stamp,
                command: StepCommand::Move(request),
            }) => Some(stamp.on(request)),
            _ => None,
        })
        .collect();
    let velocity = app
        .world()
        .resource::<Controls>()
        .vertical
        .airborne
        .as_ref()
        .unwrap()
        .velocity();
    assert!(velocity > 0.0);
    assert_eq!(
        moves
            .last()
            .and_then(|sample| sample.command.vertical_speed),
        Some(velocity)
    );
}

#[test]
fn a_goto_just_over_a_steep_face_stands_up_and_climbs_it() {
    // Live's look (11-01, 85b9d33d): a goto 1 u over a 50° face, then
    // a run and a walk up it, moved 0.0 on every sample. Each sample
    // now stands up and climbs, and never rises past the reach the
    // session's guard allows it.
    use eq_client_core::movement::{
        AirborneController, CollisionWorld, climb_reach, program_steps,
    };
    let titanium = climbing(
        physics(InstalledClient::Titanium, None),
        InstalledClient::Titanium,
        &HUMAN,
    );
    for degrees in [50.0_f32, 55.0] {
        let slope = degrees.to_radians().tan();
        let world = CollisionWorld::new([
            [
                [40.0, -40.0 * slope, -40.0],
                [-40.0, 40.0 * slope, -40.0],
                [-40.0, 40.0 * slope, 40.0],
            ],
            [
                [40.0, -40.0 * slope, -40.0],
                [-40.0, 40.0 * slope, 40.0],
                [40.0, -40.0 * slope, 40.0],
            ],
        ])
        .unwrap();
        for speed in [32.0_f32, 12.8] {
            let mut feet = Vec3::new(0.0, 1.0 - HUMAN.feet_offset, 0.0);
            let mut airborne = AirborneController::default();
            let mut moved = 0.0;
            for _ in 0..10 {
                let next = fall_step(
                    &mut airborne,
                    &world,
                    titanium,
                    Some(titanium.climb),
                    feet,
                    -Vec3::X * speed * 0.1,
                    0.1,
                    HUMAN.height,
                    false,
                );
                let case = format!("{degrees}° at {speed}: {feet} to {next}");
                assert!(
                    next.y - feet.y <= climb_reach(titanium.climb, program_steps(0.1)) + 0.001,
                    "{case}"
                );
                assert!(next.y >= -next.x * slope - 0.01, "{case}");
                moved += feet.x - next.x;
                feet = next;
            }
            // A walk keeps its pace up both; a run up them goes as far as the reach lets it.
            assert!(moved > 0.5 * speed, "{degrees}° at {speed}: moved {moved}");
            if speed < 20.0 {
                assert!(
                    moved > 0.95 * speed - 0.7,
                    "{degrees}° at {speed}: moved {moved}"
                );
            }
        }
    }
}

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

/// Runs `body` along +Z from z = 0 over a floor at y = 0 with `obstacle`
/// across its way, 10 samples of 0.1 s at `speed`, checking each sample
/// against the guard's reach; returns where the feet end.
fn run_into(
    obstacle: Vec<[[f32; 3]; 3]>,
    body: &super::PlayerBody,
    raised: bool,
    speed: f32,
) -> Vec3 {
    use eq_client_core::movement::{
        AirborneController, CollisionWorld, climb_reach, program_steps,
    };
    let physics = walking(
        physics(InstalledClient::Titanium, None),
        InstalledClient::Titanium,
        body,
        1,
        (raised, false),
    );
    let mut triangles = vec![
        [[-40.0, 0.0, -40.0], [40.0, 0.0, 40.0], [40.0, 0.0, -40.0]],
        [[-40.0, 0.0, -40.0], [-40.0, 0.0, 40.0], [40.0, 0.0, 40.0]],
    ];
    triangles.extend(obstacle);
    let world = CollisionWorld::new(triangles).unwrap();
    let mut feet = Vec3::ZERO;
    let mut airborne = AirborneController::default();
    for _ in 0..10 {
        let next = fall_step(
            &mut airborne,
            &world,
            physics,
            Some(physics.reach()),
            feet,
            Vec3::Z * speed * 0.1,
            0.1,
            body.height,
            false,
        );
        assert!(
            next.y - feet.y <= climb_reach(physics.reach(), program_steps(0.1)) + 0.001,
            "{feet} to {next}"
        );
        feet = next;
    }
    feet
}

#[test]
fn a_titanium_walk_climbs_a_rail_and_its_posts_as_the_program_was_seen_to() {
    // Erudin's pier end (attended, 11-19): a solid rail 3 to 4 over the
    // dock with open space under it, and posts 5 high, both climbed by
    // a human of size 6 like stairs (6.482).
    let rail = solid_box(Vec3::new(-20.0, 3.0, 4.0), Vec3::new(20.0, 4.0, 6.0));
    let post = solid_box(Vec3::new(-20.0, 0.0, 4.0), Vec3::new(20.0, 5.0, 6.0));
    for speed in [12.8_f32, 32.0] {
        let over = run_into(rail.clone(), &HUMAN, true, speed);
        assert!(over.z > 6.5, "rail at {speed}: {over}");
        let onto = run_into(post.clone(), &HUMAN, true, speed);
        assert!(onto.z > 4.5, "post at {speed}: {onto}");
    }
}

#[test]
fn the_guard_hears_the_bodys_own_edge_climb_and_the_mesh_asks_no_more() {
    use eq_client_assets::falls::{EdgeBody, TITANIUM};
    // An ogre of size 9 and a gnome of size 3: the reach the session's
    // guard hears (`ClimbReach`) is the walk's own climb for that body.
    for (race, size) in [(10, 9.0_f32), (12, 3.0), (1, 6.0)] {
        let body = super::PlayerBody {
            feet_offset: eq_client_core::drawn_feet_offset(size / 5.0),
            height: size,
            size,
        };
        let physics = walking(
            physics(InstalledClient::Titanium, None),
            InstalledClient::Titanium,
            &body,
            race,
            (true, false),
        );
        let climb = TITANIUM.walk_climb(EdgeBody {
            race,
            stand_height: body.feet_offset,
            size,
            lifted: true,
        });
        assert!((physics.reach() - climb).abs() < 1e-5, "{race}: {climb}");
        // The zone's mesh, shared by every body, never asks a step past
        // what the body walks up.
        assert!(
            eq_client_core::movement::MAX_GROUNDED_STEP <= climb,
            "{race}: {climb}"
        );
        // Unlifted, a body keeps the floor sweep's climb, which for a
        // small one is under the mesh's step: the mesh may offer a ducking
        // or deep-water gnome an edge its walk refuses (docs/gameplay.md).
        let unlifted = TITANIUM.walk_climb(EdgeBody {
            race,
            stand_height: body.feet_offset,
            size,
            lifted: false,
        });
        assert_eq!(
            eq_client_core::movement::MAX_GROUNDED_STEP <= unlifted,
            size > 3.0,
            "{race}: {unlifted}"
        );
    }
}

#[test]
fn a_titanium_walk_stops_at_an_edge_past_the_measured_climb_or_a_wall() {
    let past = solid_box(Vec3::new(-20.0, 0.0, 4.0), Vec3::new(20.0, 5.3, 6.0));
    let wall = solid_box(Vec3::new(-20.0, 0.0, 4.0), Vec3::new(20.0, 7.0, 6.0));
    let block = solid_box(Vec3::new(-20.0, 0.0, 4.0), Vec3::new(20.0, 4.0, 6.0));
    for (name, obstacle, raised) in [
        ("an edge 5.3 high", past, true),
        ("a wall 7 high", wall, true),
        // Ducking, the body is swept at its origin: the floor sweep's
        // climb, 3.375, holds below a block 4 high.
        ("a block 4 high, ducking", block, false),
    ] {
        let stopped = run_into(obstacle, &HUMAN, raised, 32.0);
        assert!(
            stopped.z < 4.0 && stopped.y.abs() < 0.001,
            "{name}: {stopped}"
        );
    }
}

#[test]
fn a_walk_in_deep_water_keeps_the_floor_sweeps_climb_and_wading_climbs() {
    use eq_client_core::movement::CollisionWorld;
    // With the origin in liquid (+0xad of 5 or more) the program sweeps
    // the walk at the origin (L = 0 in 0x489a32), so a block 4 high
    // stops it; wading with the origin dry climbs it, as on dry ground.
    let dry = CollisionWorld::new(flat_surface(0.0)).unwrap();
    let pool = |top| {
        CollisionWorld::new(flat_surface(0.0))
            .unwrap()
            .with_liquids(Pool {
                top,
                liquid: Liquid::Water,
            })
            .with_swim_origin(HUMAN.feet_offset)
    };
    let (wading, deep) = (pool(1.5), pool(5.0));
    let feet = Vec3::ZERO;
    let height = HUMAN.height;
    assert!(raised_walk(&dry, feet, height, None));
    assert!(raised_walk(&wading, feet, height, None));
    assert!(!raised_walk(&deep, feet, height, None));
    assert!(raised_walk(&deep, feet + Vec3::Y * 2.0, height, None));
    for posture in [
        eq_client_core::PostureState::Ducking,
        eq_client_core::PostureState::Unknown(0x78),
    ] {
        assert!(!raised_walk(&dry, feet, height, Some(posture)));
    }
    let block = solid_box(Vec3::new(-20.0, 0.0, 4.0), Vec3::new(20.0, 4.0, 6.0));
    let swum = run_into(
        block.clone(),
        &HUMAN,
        raised_walk(&deep, feet, height, None),
        32.0,
    );
    assert!(swum.z < 4.0 && swum.y.abs() < 0.001, "{swum}");
    let waded = run_into(
        block,
        &HUMAN,
        raised_walk(&wading, feet, height, None),
        32.0,
    );
    assert!(waded.z > 4.5, "{waded}");
}

/// Steps `body` from `start` over `triangles` (render frame) in 50 ms
/// steps by `client`'s walking physics, each step's horizontal move and
/// jump from `input(step, feet)`; returns where the feet end and the
/// landings taken.
fn airborne_run(
    triangles: Vec<[[f32; 3]; 3]>,
    body: &super::PlayerBody,
    (client, raised): (InstalledClient, bool),
    start: Vec3,
    steps: usize,
    input: impl Fn(usize, Vec3) -> (Vec3, bool),
) -> (Vec3, Vec<eq_client_core::movement::Landing>) {
    use eq_client_core::movement::{AirborneController, CollisionWorld};
    let physics = walking(physics(client, None), client, body, 1, (raised, false));
    let world = CollisionWorld::new(triangles).unwrap();
    let mut airborne = AirborneController::default();
    let mut feet = start;
    let mut landings = Vec::new();
    for step in 0..steps {
        let (horizontal, jump) = input(step, feet);
        let next = fall_step(
            &mut airborne,
            &world,
            physics,
            client.falls().map(|_| physics.reach()),
            feet,
            horizontal,
            0.05,
            body.height,
            jump,
        );
        feet = next;
        landings.extend(airborne.take_landing());
    }
    (feet, landings)
}

/// The plank end at z 0 over a floor at y 0, open water (a deep floor at
/// y -30) for `gap`, then a deck at y 4.4 behind a side rising to `side`.
fn ship_dock(gap: f32, side: f32) -> Vec<[[f32; 3]; 3]> {
    let mut triangles = solid_box(Vec3::new(-20.0, -1.0, -40.0), Vec3::new(20.0, 0.0, 0.0));
    triangles.extend(solid_box(
        Vec3::new(-20.0, -31.0, -40.0),
        Vec3::new(20.0, -30.0, 200.0),
    ));
    triangles.extend(solid_box(
        Vec3::new(-20.0, -30.0, gap),
        Vec3::new(20.0, side, gap + 0.5),
    ));
    triangles.extend(solid_box(
        Vec3::new(-20.0, -30.0, gap + 0.5),
        Vec3::new(20.0, 4.4, 200.0),
    ));
    triangles
}

/// A run at 32 a second along +Z from z -20 that jumps once the feet
/// pass `takeoff` (never, for None).
fn run_and_jump(takeoff: Option<f32>) -> impl Fn(usize, Vec3) -> (Vec3, bool) {
    let jumped = std::cell::Cell::new(false);
    move |_, feet| {
        let jump = !jumped.get() && takeoff.is_some_and(|at| feet.z >= at);
        jumped.set(jumped.get() || jump);
        (Vec3::Z * 32.0 * 0.05, jump)
    }
}

#[test]
fn a_titanium_running_jump_lands_on_a_deck_across_the_water_as_the_program_does() {
    // Erud's Crossing (11-19 probe): the ship's deck 4.4 over the planks
    // and 10 to 13 across open water, behind a side 5 high. The program
    // sweeps a jump with the walk's raised sphere and has no lower
    // test, so the side doesn't stop it, and the floor refresh stands
    // it on the deck (R42; 6.484).
    let start = Vec3::new(0.0, 0.0, -20.0);
    let (feet, landings) = airborne_run(
        ship_dock(12.0, 5.0),
        &HUMAN,
        (InstalledClient::Titanium, true),
        start,
        60,
        run_and_jump(Some(-1.0)),
    );
    assert!(feet.z > 13.0 && (feet.y - 4.4).abs() < 0.01, "{feet}");
    // It lands once, on the deck, at the speed it came at.
    let deck = landings.last().unwrap();
    assert!(deck.fall_distance < 3.0, "{landings:?}");
}

#[test]
fn a_jump_still_stops_at_a_taller_side_and_a_walk_off_still_falls() {
    let start = Vec3::new(0.0, 0.0, -20.0);
    let titanium = (InstalledClient::Titanium, true);
    for (name, side, takeoff, raised) in [
        // A side 9 high reaches past the soles' rise (about 5.25)
        // plus 3.375.
        ("a side 9 high", 9.0, Some(-1.0), titanium),
        // Off the end with no jump, the soles are far under the side's
        // top less the reach when they meet it.
        ("a walk off the end", 5.0, None, titanium),
        // Ducking (or wet feet), the program sweeps at the origin
        // itself (L = 0): today's sweep stays.
        (
            "a ducking jump",
            5.0,
            Some(-0.5),
            (InstalledClient::Titanium, false),
        ),
        // The Mac-era client has no raised sweep here.
        (
            "a Mac-era jump",
            5.0,
            Some(-0.5),
            (InstalledClient::EqMac, true),
        ),
    ] {
        let (feet, _) = airborne_run(
            ship_dock(10.0, side),
            &HUMAN,
            raised,
            start,
            60,
            run_and_jump(takeoff),
        );
        assert!(feet.y < -10.0 && feet.z < 10.0, "{name}: {feet}");
    }
}

#[test]
fn a_jump_mounts_a_ledge_up_to_its_rise_plus_the_floor_sweeps_reach() {
    // What a standing jump against a ledge reaches: its own rise over
    // flat ground plus the floor sweep's 3.375 (6.484). Today it
    // mounted nothing it couldn't walk up.
    let floor = solid_box(Vec3::new(-20.0, -1.0, -40.0), Vec3::new(20.0, 0.0, 200.0));
    let press = |step, _| (Vec3::Z * 32.0 * 0.05, step == 0);
    let mut peak = 0.0_f32;
    {
        let physics = walking(
            physics(InstalledClient::Titanium, None),
            InstalledClient::Titanium,
            &HUMAN,
            1,
            (true, false),
        );
        let world = eq_client_core::movement::CollisionWorld::new(floor.clone()).unwrap();
        let mut airborne = eq_client_core::movement::AirborneController::default();
        let mut feet = Vec3::ZERO;
        for step in 0..30 {
            feet = fall_step(
                &mut airborne,
                &world,
                physics,
                Some(physics.reach()),
                feet,
                Vec3::ZERO,
                0.05,
                HUMAN.height,
                step == 0,
            );
            peak = peak.max(feet.y);
        }
    }
    let reach = peak + 3.375;
    for (top, mounts) in [(reach - 0.3, true), (reach + 0.3, false)] {
        let mut triangles = floor.clone();
        triangles.extend(solid_box(
            Vec3::new(-20.0, 0.0, 1.0),
            Vec3::new(20.0, top, 200.0),
        ));
        let (feet, _) = airborne_run(
            triangles,
            &HUMAN,
            (InstalledClient::Titanium, true),
            Vec3::new(0.0, 0.0, 0.5),
            40,
            press,
        );
        assert_eq!(
            (feet.y - top).abs() < 0.01,
            mounts,
            "a ledge {top} (rise {peak}): {feet}"
        );
    }
}

#[test]
fn a_fast_fall_steered_onto_a_ledge_takes_the_landing_its_speed_earns() {
    // No dodge: a run off a platform 12 up, which the air doesn't steer,
    // meets a ledge's face with the feet just under its top. They stand
    // on the top with the fall's speed, as a landing onto it would.
    let mut triangles = solid_box(Vec3::new(-20.0, 11.0, -40.0), Vec3::new(20.0, 12.0, 0.0));
    triangles.extend(solid_box(
        Vec3::new(-20.0, -61.0, -40.0),
        Vec3::new(20.0, -60.0, 200.0),
    ));
    triangles.extend(solid_box(
        Vec3::new(-20.0, -60.0, 14.5),
        Vec3::new(20.0, 0.0, 200.0),
    ));
    let (feet, landings) = airborne_run(
        triangles,
        &HUMAN,
        (InstalledClient::Titanium, true),
        Vec3::new(0.0, 12.0, -3.0),
        14,
        |_, _| (Vec3::Z * 32.0 * 0.05, false),
    );
    assert!(feet.y.abs() < 0.01 && feet.z > 14.5, "{feet}");
    let landing = landings.first().unwrap();
    assert!(
        landing.fall_distance > 11.0 && landing.impact_speed > 50.0,
        "{landings:?}"
    );
}

#[test]
fn a_wall_thinner_than_a_stride_never_boosts_a_jump() {
    // A standing jump pressed at run speed into a wall at z 1: where the
    // move ends past the top, nothing lifts the body onto it, and a lift
    // never keeps upward speed, so the feet never rise past the wall's
    // top or the plain jump's apex (reviewer F1; 6.484).
    let floor = solid_box(Vec3::new(-20.0, -1.0, -40.0), Vec3::new(20.0, 0.0, 200.0));
    let highest = |triangles: Vec<[[f32; 3]; 3]>| {
        let peak = std::cell::Cell::new(0.0_f32);
        let (feet, _) = airborne_run(
            triangles,
            &HUMAN,
            (InstalledClient::Titanium, true),
            Vec3::new(0.0, 0.0, 0.5),
            40,
            |step, feet: Vec3| {
                peak.set(peak.get().max(feet.y));
                (Vec3::Z * 32.0 * 0.05, step == 0)
            },
        );
        peak.get().max(feet.y)
    };
    let apex = highest(floor.clone());
    assert!((apex - 5.25).abs() < 0.1, "{apex}");
    for top in [3.0, 6.0, 8.0] {
        for thick in [0.1, 0.3] {
            let mut triangles = floor.clone();
            triangles.extend(solid_box(
                Vec3::new(-20.0, 0.0, 1.0),
                Vec3::new(20.0, top, 1.0 + thick),
            ));
            let peak = highest(triangles);
            assert!(
                peak <= apex.max(top) + 0.01,
                "a wall {top} high, {thick} thick: {peak} (apex {apex})"
            );
        }
    }
}

#[test]
fn a_jump_lifted_onto_a_deck_or_ledge_stays_inside_the_session_guard() {
    use eq_client_core::movement::{AirborneController, CollisionWorld, MAX_GROUNDED_STEP};
    use eq_network_game::movement::{MovementGuard, MovementMode, MovementRequest};

    // Each 50 ms step goes out as the walk sends it: Jump before the
    // sample that leaves the ground, Fall while coming down or after
    // a drop of more than a riser, else Forward. The guard hears the
    // walk's reach, the jump and the run speed, as a session does.
    let physics = walking(
        physics(InstalledClient::Titanium, None),
        InstalledClient::Titanium,
        &HUMAN,
        1,
        (true, false),
    );
    let floor = solid_box(Vec3::new(-20.0, -1.0, -40.0), Vec3::new(20.0, 0.0, 200.0));
    let mut ledge = floor;
    // Under what a standing jump mounts (about 5.25 + 3.375).
    ledge.extend(solid_box(
        Vec3::new(-20.0, 0.0, 1.0),
        Vec3::new(20.0, 8.0, 200.0),
    ));
    for (name, triangles, start, takeoff, top) in [
        ("the deck", ship_dock(12.0, 5.0), -20.0, -1.0, 4.4),
        ("a ledge 8 high", ledge, 0.5, 0.5, 8.0),
    ] {
        let world = CollisionWorld::new(triangles).unwrap();
        let begin = Instant::now();
        let at = |step: usize| begin + Duration::from_millis(50 * step as u64);
        let origin = |feet: Vec3| {
            eq_client_core::world_position((feet + Vec3::Y * HUMAN.feet_offset).to_array(), 0.0)
        };
        let mut feet = Vec3::new(0.0, 0.0, start);
        let mut guard = MovementGuard::new(12, origin(feet), at(0));
        guard.set_speed(Some(32.0), at(0));
        guard.set_climb(physics.reach());
        guard.set_jump(physics.jump_speed, physics.gravity);
        guard.set_fall_speed(physics.terminal_speed);
        let mut airborne = AirborneController::default();
        let mut jumped = false;
        let mut lifted = 0;
        for step in 1..=40 {
            let jump = !jumped && feet.z >= takeoff;
            jumped |= jump;
            let rising = airborne.velocity() > 0.0;
            let next = fall_step(
                &mut airborne,
                &world,
                physics,
                Some(physics.reach()),
                feet,
                Vec3::Z * 32.0 * 0.05,
                0.05,
                HUMAN.height,
                jump,
            );
            if !rising && airborne.velocity() > 0.0 {
                guard.jumped();
            }
            let mode = if airborne.velocity() < 0.0 || feet.y - next.y > MAX_GROUNDED_STEP {
                MovementMode::Fall
            } else {
                MovementMode::Forward
            };
            // The step that stands it on the top, higher than the
            // arc alone took it, goes out grounded.
            if (next.y - top).abs() < 0.01 && feet.y < top - 0.01 {
                lifted += 1;
                assert_eq!(mode, MovementMode::Forward, "{name}: {feet} -> {next}");
            }
            let request = Stamp {
                session_id: 12,
                created: at(step),
            }
            .on(MovementRequest::new(mode, origin(next)));
            assert!(
                guard.accept(request.as_ref(), at(step)).is_ok(),
                "{name}: step {step} {mode:?} {feet} -> {next}"
            );
            feet = next;
        }
        // The deck is low enough that the arc alone may land on it; the
        // ledge needs the lift.
        assert!(lifted <= 1 && (feet.y - top).abs() < 0.01, "{name}: {feet}");
    }
}

#[test]
fn the_raised_climb_leaves_doorways_and_stairs_as_they_were() {
    // The width is the capsule's, unchanged (6.482): a gap of 0.9 lets
    // the 0.8-wide body through, one of 0.7 doesn't.
    for (gap, passes) in [(0.9_f32, true), (0.7, false)] {
        let mut walls = solid_box(Vec3::new(-20.0, 0.0, 4.0), Vec3::new(-gap / 2.0, 12.0, 6.0));
        walls.extend(solid_box(
            Vec3::new(gap / 2.0, 0.0, 4.0),
            Vec3::new(20.0, 12.0, 6.0),
        ));
        let feet = run_into(walls, &HUMAN, true, 12.8);
        assert_eq!(feet.z > 6.5, passes, "gap {gap}: {feet}");
    }
    // A flight of 1-unit risers on 2-unit treads, climbed step by step.
    let mut stairs = Vec::new();
    for step in 0..4_u8 {
        let z = 4.0 + 2.0 * f32::from(step);
        stairs.extend(solid_box(
            Vec3::new(-20.0, 0.0, z),
            Vec3::new(20.0, f32::from(step) + 1.0, 40.0),
        ));
    }
    let feet = run_into(stairs, &HUMAN, true, 12.8);
    assert!(feet.z > 10.0 && (feet.y - 4.0).abs() < 0.01, "{feet}");
}

#[test]
fn other_bodies_climb_the_same_reach_over_their_own_origin() {
    // A gnome of size 3, origin 1.875 up: an edge to 3.125.
    let gnome = super::PlayerBody {
        feet_offset: 1.875,
        height: 3.0,
        size: 3.0,
    };
    let low = solid_box(Vec3::new(-20.0, 0.0, 4.0), Vec3::new(20.0, 3.0, 6.0));
    let high = solid_box(Vec3::new(-20.0, 0.0, 4.0), Vec3::new(20.0, 3.4, 6.0));
    assert!(run_into(low, &gnome, true, 12.8).z > 4.5);
    assert!(run_into(high, &gnome, true, 12.8).z < 4.0);
    // An ogre-sized body, origin 5.625 up: an edge to 6.875.
    let ogre = super::PlayerBody {
        feet_offset: 5.625,
        height: 9.0,
        size: 9.0,
    };
    let step = solid_box(Vec3::new(-20.0, 0.0, 4.0), Vec3::new(20.0, 6.5, 6.0));
    let wall = solid_box(Vec3::new(-20.0, 0.0, 4.0), Vec3::new(20.0, 7.2, 6.0));
    assert!(run_into(step, &ogre, true, 12.8).z > 4.5);
    assert!(run_into(wall, &ogre, true, 12.8).z < 4.0);
}

#[test]
fn a_jump_leaves_the_ground_in_the_slice_its_press_came() {
    use eq_client_core::movement::{AirborneController, CollisionWorld};
    let world = CollisionWorld::new([
        [[-20.0, 0.0, -20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, 20.0]],
    ])
    .unwrap();
    let titanium = climbing(
        physics(InstalledClient::Titanium, None),
        InstalledClient::Titanium,
        &HUMAN,
    );
    // A running jump pressed at the end of a long sample walks the span
    // before the press and reports about the take-off speed, over the
    // running jump's 1.35 a tick, so other clients' pickers play it.
    let mut late = AirborneController::default();
    let feet = super::fall_step_pressed(
        &mut late,
        &world,
        titanium,
        None,
        Vec3::ZERO,
        Vec3::X * 7.0,
        0.25,
        6.0,
        Some(0.24),
        false,
        None,
    );
    assert!(feet.x > 6.9 && feet.y < 2.5, "{feet:?}");
    assert!(
        late.velocity() >= eq_client_assets::falls::JUMP_STRENGTH,
        "{}",
        late.velocity()
    );
    // Launched from the sample's start, it reports the speed after the
    // whole span, under the running jump's: the old dating.
    let mut early = AirborneController::default();
    super::fall_step(
        &mut early,
        &world,
        titanium,
        None,
        Vec3::ZERO,
        Vec3::X * 7.0,
        0.25,
        6.0,
        true,
    );
    assert!(early.velocity() < late.velocity());
    // A press at the start is the plain jump.
    let mut pressed = AirborneController::default();
    let mut plain = AirborneController::default();
    let from_press = super::fall_step_pressed(
        &mut pressed,
        &world,
        titanium,
        None,
        Vec3::ZERO,
        Vec3::X,
        0.15,
        6.0,
        Some(0.0),
        false,
        None,
    );
    let from_start = super::fall_step(
        &mut plain,
        &world,
        titanium,
        None,
        Vec3::ZERO,
        Vec3::X,
        0.15,
        6.0,
        true,
    );
    assert_eq!(from_press, from_start);
    assert_eq!(pressed.velocity().to_bits(), plain.velocity().to_bits());
}

#[test]
fn a_titanium_jump_rises_at_its_own_speed_within_the_guards_allowance() {
    use eq_client_core::movement::{AirborneController, CollisionWorld, MAX_GROUNDED_STEP};
    let world = CollisionWorld::new([
        [[-20.0, 0.0, -20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, 20.0]],
    ])
    .unwrap();
    let titanium = climbing(
        physics(InstalledClient::Titanium, None),
        InstalledClient::Titanium,
        &HUMAN,
    );
    let mut airborne = AirborneController::default();
    let rising = super::fall_step(
        &mut airborne,
        &world,
        titanium,
        None,
        Vec3::ZERO,
        Vec3::ZERO,
        0.15,
        6.0,
        true,
    );
    // At 44.55 u/s under 160 u/s², three 50 ms steps climb well past a
    // riser (1.81 + 1.40 + 0.99), and no farther than the guard grants
    // after the notice.
    let granted = MAX_GROUNDED_STEP + super::jump_rise(44.55, titanium.gravity, 0.15);
    assert!(rising.y > MAX_GROUNDED_STEP, "{rising:?}");
    assert!(rising.y <= granted, "{rising:?} over {granted}");
    // The whole climb went: the sample was not cut short.
    let mut free = AirborneController::default();
    let mut feet = Vec3::ZERO;
    for index in 0..3 {
        feet = free.step(
            &world,
            feet,
            titanium,
            eq_client_core::movement::MotionStep {
                horizontal: Vec3::ZERO,
                jump: index == 0,
                seconds: 0.05,
                height: 6.0,
            },
        );
    }
    assert!((rising.y - feet.y).abs() < 0.001, "{rising:?} {feet:?}");
    // The rise stops at the top of the arc.
    assert!((super::jump_rise(44.55, 400.0, 1.0) - 44.55 * 44.55 / 800.0).abs() < 0.001);
}

#[test]
fn motion_reset_discards_pending_visual_transition() {
    let mut controls = super::Controls::default();
    controls.display_sample(
        crate::motion::Drawn::IDENTITY,
        eq_client_core::world_position([10.0, 0.0, 0.0], 0.0),
    );
    assert!(controls.display.visual.is_some());
    controls.reset(None);
    assert!(controls.display.visual.is_none());
}

#[test]
fn a_new_facing_shows_at_once_while_a_key_turn_eases() {
    use bevy::prelude::Quat;
    let facing = |heading| Quat::from_rotation_y(eq_client_core::render_heading(heading));
    let start = crate::motion::Drawn::from_rotation(facing(0.0));
    // In a tenth of a second the turn keys turn 24 heading units. A
    // quarter turn shows at once, and the position still eases.
    let mut controls = super::Controls::default();
    controls.display_sample(
        start,
        eq_client_core::world_position([10.0, 0.0, 0.0], 128.0),
    );
    let visual = controls.display.visual.as_mut().unwrap();
    let mut shown = start;
    visual.advance(0.0, &mut shown);
    assert!(shown.rotation.angle_between(facing(128.0)) < 0.001);
    assert!(shown.translation.length() < 0.001);
    visual.advance(0.05, &mut shown);
    assert!(shown.rotation.angle_between(facing(128.0)) < 0.001);
    assert!((shown.translation - Vec3::new(5.0, 0.0, 0.0)).length() < 0.001);
    // A turn the keys make in a cycle eases with the position.
    let mut controls = super::Controls::default();
    controls.display_sample(
        start,
        eq_client_core::world_position([10.0, 0.0, 0.0], 500.0),
    );
    let visual = controls.display.visual.as_mut().unwrap();
    let mut shown = start;
    visual.advance(0.05, &mut shown);
    assert!(shown.rotation.angle_between(facing(506.0)) < 0.001);
    assert!((shown.translation - Vec3::new(5.0, 0.0, 0.0)).length() < 0.001);
    // A turn key's next sample, before the last one's easing ends, is
    // measured from where that sample asked to face (20 units), not from
    // the facing shown (26 units), so it still eases.
    controls.display_sample(
        shown,
        eq_client_core::world_position([10.0, 0.0, 0.0], 480.0),
    );
    let visual = controls.display.visual.as_mut().unwrap();
    let mut next = shown;
    visual.advance(0.0, &mut next);
    assert!(next.rotation.angle_between(facing(506.0)) < 0.001);
}
#[test]
fn throttled_taps_survive_until_one_sample_but_not_focus_loss_or_expiry() {
    const MOVING: ActSet = eq_client_core::movement::keys::Act::MOVING;
    let start = Instant::now();
    let mut keys = ButtonInput::default();
    let mut taps = TapBuffer::default();
    let map = KeyMap::default();
    let board = |keys: &ButtonInput<KeyCode>| crate::keys::movement::keyboard(&map, keys);
    let down = |keys: Keyboard| keys.holding(ActSet::NONE).requested();
    keys.press(KeyCode::ArrowDown);
    keys.release(KeyCode::ArrowDown);
    taps.observe(&board(&keys), MOVING, true, start);
    keys.clear();
    taps.observe(
        &board(&keys),
        MOVING,
        true,
        start + Duration::from_millis(100),
    );
    assert!(down(taps.take(&board(&keys))));
    assert!(!down(taps.take(&board(&keys))));

    keys.press(KeyCode::ArrowDown);
    keys.release(KeyCode::ArrowDown);
    taps.observe(&board(&keys), MOVING, true, start);
    keys.clear();
    taps.observe(
        &board(&keys),
        MOVING,
        false,
        start + Duration::from_millis(1),
    );
    assert!(!down(taps.take(&board(&keys))));

    keys.press(KeyCode::ArrowDown);
    keys.release(KeyCode::ArrowDown);
    taps.observe(&board(&keys), MOVING, true, start);
    keys.clear();
    taps.observe(
        &board(&keys),
        MOVING,
        true,
        start + Duration::from_millis(250),
    );
    assert!(!down(taps.take(&board(&keys))));
}

use super::*;

/// The intent engine keys give, for tests: the movement state lives in
/// another crate, so this is a trait of the tests' own.
trait IntentFrom {
    /// The intent these engine keys give through this key table, read the
    /// way the input system reads them at the start of a frame.
    fn intent_from(
        &self,
        keys: &ButtonInput<KeyCode>,
        map: &KeyMap,
        scripted: &[crate::keys::Act],
        focused: bool,
        headings: (f32, f32),
        look: Option<&MouseLook>,
    ) -> MotionInput;
}

impl IntentFrom for Controls {
    fn intent_from(
        &self,
        keys: &ButtonInput<KeyCode>,
        map: &KeyMap,
        scripted: &[crate::keys::Act],
        focused: bool,
        headings: (f32, f32),
        look: Option<&MouseLook>,
    ) -> MotionInput {
        self.intent(
            &crate::keys::movement::keyboard(map, keys),
            crate::keys::movement::commands(scripted),
            focused,
            headings,
            look.copied().map(engine::look).as_ref(),
        )
    }
}

#[test]
fn each_client_falls_by_its_own_physics_and_spaces_its_jumps_its_own_way() {
    // Titanium reads the same header field with the same step and air.
    let titanium = climbing(
        physics(InstalledClient::Titanium, Some(1.0)),
        InstalledClient::Titanium,
        &HUMAN,
    );
    assert!(
        (titanium.gravity - 400.0).abs() < 0.01,
        "{}",
        titanium.gravity
    );
    // The program's own 44.55: the movement guard takes a jump's rise.
    assert!((titanium.jump_speed - 44.55).abs() < 0.001);
    // Titanium sweeps from the origin with radius 0.1 times the scaled
    // model reference. EQMac starts 0.5 above it with radius size / 4.
    let (ti, eqmac) = (
        climbing(
            physics(InstalledClient::Titanium, Some(0.4)),
            InstalledClient::Titanium,
            &HUMAN,
        ),
        climbing(
            physics(InstalledClient::EqMac, Some(0.4)),
            InstalledClient::EqMac,
            &HUMAN,
        ),
    );
    assert_eq!(
        VerticalPhysics { climb: 0.0, ..ti },
        VerticalPhysics {
            climb: 0.0,
            ..eqmac
        }
    );
    assert!((ti.climb - 3.375).abs() < 0.001, "{}", ti.climb);
    assert!((eqmac.climb - 2.75).abs() < 0.001, "{}", eqmac.climb);
    assert!(!ti.steers_in_air && !eqmac.steers_in_air);
    let mac = climbing(
        physics(InstalledClient::EqMac, None),
        InstalledClient::EqMac,
        &HUMAN,
    );
    assert!((mac.gravity - 160.0).abs() < 0.001, "{}", mac.gravity);
    // Three frames a step slow the fall to 13.2 units a step (R49-24 b),
    // well inside the session's motion guard.
    assert!(
        (mac.terminal_speed - 264.0).abs() < 0.01,
        "{}",
        mac.terminal_speed
    );
    assert!(mac.terminal_speed <= eq_client_core::movement::EQMAC_FALL_SPEED);
    // The zone header's gravity, a step at a time; none pulls nothing.
    let heavy = climbing(
        physics(InstalledClient::EqMac, Some(0.8)),
        InstalledClient::EqMac,
        &HUMAN,
    );
    assert!((heavy.gravity - 320.0).abs() < 0.01, "{}", heavy.gravity);
    // A frame's share of a heavier pull meets the air higher: 26.4 a step.
    assert!(
        (heavy.terminal_speed - 528.0).abs() < 0.01,
        "{}",
        heavy.terminal_speed
    );
    let light = climbing(
        physics(InstalledClient::EqMac, Some(0.2)),
        InstalledClient::EqMac,
        &HUMAN,
    );
    assert!(
        (light.terminal_speed - 132.0).abs() < 0.01,
        "{}",
        light.terminal_speed
    );
    assert!(
        climbing(
            physics(InstalledClient::EqMac, Some(0.0)),
            InstalledClient::EqMac,
            &HUMAN
        )
        .gravity
        .abs()
            < f32::EPSILON
    );
    let now = Instant::now();
    let ago = |ms| now.checked_sub(Duration::from_millis(ms));
    assert!(jump_too_soon(InstalledClient::Titanium, ago(1500), now));
    assert!(!jump_too_soon(InstalledClient::Titanium, ago(1501), now));
    assert!(!jump_too_soon(InstalledClient::Titanium, None, now));
    // The Mac-era client waits 1.5 s.
    assert!(jump_too_soon(InstalledClient::EqMac, ago(1500), now));
    assert!(!jump_too_soon(InstalledClient::EqMac, ago(1501), now));
}

#[test]
fn the_turn_keys_ramp_up_to_their_cap() {
    let close = |a: f32, b: f32| (a - b).abs() < 1e-3;
    // The first step turns at 20 a second, the second at 40.
    assert!(close(ramped_turn(0.0, 1.0 / 60.0, 12.0), 20.0 / 60.0));
    assert!(close(
        ramped_turn(1.0 / 60.0, 2.0 / 60.0, 12.0),
        40.0 / 60.0
    ));
    // A human reaches 240 a second after 11 steps, walking or running;
    // races 216 and 472 160 after 7, and race 141 60 (R49-24b).
    assert!(close(ramped_turn(1.0, 2.0, turn_cap(1)), 240.0));
    for race in [216, 472] {
        assert!(close(ramped_turn(1.0, 2.0, turn_cap(race)), 160.0));
    }
    assert!(close(ramped_turn(1.0, 2.0, turn_cap(141)), 60.0));
    // The whole ramp to full speed turns 20 x (1 + ... + 11) / 60.
    assert!(close(ramped_turn(0.0, 11.0 / 60.0, 12.0), 22.0));
    // A span that starts before the key was held counts from the press.
    assert!(close(
        ramped_turn(-0.5, 0.1, 12.0),
        ramped_turn(0.0, 0.1, 12.0)
    ));
    // Never faster than the cap over any span.
    for start in [0.0, 0.05, 0.13, 0.4] {
        assert!(ramped_turn(start, start + 0.25, 12.0) <= TURN_RATE * 0.25 + 1e-3);
    }
}

#[test]
fn a_released_turn_keeps_only_the_unsampled_part_and_focus_loss_discards_it() {
    let start = Instant::now();
    for left in [false, true] {
        let mut controls = Controls {
            turn: TurnControls {
                turn_held: Some((left, start)),
                ..Default::default()
            },
            sample: SampleControls {
                last_sent: Some(start + Duration::from_millis(30)),
                // An answer older than the in-flight sample cannot replay
                // the turn that sample already consumed.
                last_accepted: start,
                ..Default::default()
            },
            ..Controls::default()
        };
        let released = start + Duration::from_millis(80);
        controls.observe_turn(0.0, released, 12.0, true);
        let held = 0.08 + 1.0 / TURN_STEPS_PER_SECOND;
        let sign = if left { 1.0 } else { -1.0 };
        let expected = sign * ramped_turn(held - 0.05, held, 12.0);
        assert!((controls.turn.released_turn - expected).abs() < 1e-4);
        assert!(controls.turn.turn_held.is_none());
        controls.observe_turn(0.0, released + Duration::from_millis(10), 12.0, true);
        assert!((controls.turn.released_turn - expected).abs() < 1e-4);
        controls.observe_turn(0.0, released, 12.0, false);
        assert_eq!(controls.turn.released_turn.to_bits(), 0.0_f32.to_bits());
    }
}

#[test]
fn a_turn_released_while_the_sample_gate_is_closed_goes_with_the_next_sample() {
    let (mut app, receiver) = app();
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.reset_all();
    keys.press(KeyCode::KeyQ);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(first),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected the first key turn");
    };
    let first = stamp.on(first);
    accept(&mut app, &first);
    let now = Instant::now();
    {
        let mut controls = app.world_mut().resource_mut::<Controls>();
        controls.sample.last_accepted = now;
        controls.sample.last_sent = now.checked_sub(Duration::from_millis(40));
        controls.turn.turn_held = Some((true, now.checked_sub(Duration::from_millis(40)).unwrap()));
    }
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
    assert!(receiver.try_recv().is_err());
    assert!(app.world().resource::<Controls>().turn.released_turn > 0.0);
    app.world_mut()
        .resource_mut::<Controls>()
        .sample
        .last_accepted = now.checked_sub(Duration::from_millis(100)).unwrap();
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(released),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected the completed key turn");
    };
    let released = stamp.on(released);
    assert!(
        arc(
            first.command.position.heading,
            released.command.position.heading
        ) > 0.0
    );
    assert_eq!(
        released.command.position.x.to_bits(),
        first.command.position.x.to_bits()
    );
    assert_eq!(
        released.command.position.y.to_bits(),
        first.command.position.y.to_bits()
    );
    assert_eq!(
        app.world()
            .resource::<Controls>()
            .turn
            .released_turn
            .to_bits(),
        0.0_f32.to_bits()
    );
    accept(&mut app, &released);
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(stop),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected a stop after the completed turn");
    };
    assert_eq!(stop.position, released.command.position);
}

#[test]
fn a_tired_jump_is_refused_only_under_50_and_a_tenth_of_the_maximum() {
    assert!(too_tired_to_jump(Some(50), Some(500)));
    assert!(!too_tired_to_jump(Some(51), Some(1000)));
    assert!(!too_tired_to_jump(Some(31), Some(300)));
    assert!(too_tired_to_jump(Some(30), Some(300)));
    assert!(too_tired_to_jump(Some(0), Some(20)));
    assert!(!too_tired_to_jump(Some(3), Some(20)));
    // Without a maximum (or a reported endurance) the jump goes.
    assert!(!too_tired_to_jump(Some(0), None));
    assert!(!too_tired_to_jump(None, Some(500)));
}

#[test]
fn a_tired_jump_says_so_and_does_not_crouch() {
    let (mut app, receiver) = standing_jump(InstalledClient::Titanium);
    app.insert_resource(crate::hud::HudState {
        resource_estimate: Some((0, 500)),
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
            spell_landing_flag: None,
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

/// A seated player's or a looter's jump press does nothing and stands no
/// one: the jump waits on the can-move flag (read R19 c; 6.600).
#[test]
fn a_seated_or_kneeling_player_does_not_jump_or_stand() {
    use eq_client_core::PostureState;
    for client in [InstalledClient::Titanium, InstalledClient::EqMac] {
        for posture in [PostureState::Sitting, PostureState::Looting] {
            let (mut app, receiver) = standing_jump(client);
            report_posture(&mut app, posture);
            app.update();
            app.update();
            let sent: Vec<_> = receiver.try_iter().collect();
            assert!(
                !sent.iter().any(|command| matches!(
                    command,
                    ClientCommand::Posture(Stamped {
                        command: PostureCommand::Set { .. } | PostureCommand::Jump { .. },
                        ..
                    })
                )),
                "{client:?} {posture:?}: {sent:?}"
            );
            let controls = app.world().resource::<Controls>();
            assert_eq!(
                (controls.vertical.crouch, controls.vertical.jump),
                (None, None)
            );
        }
    }
}

/// While a feign is held standing (Move While Feigned), a jump from
/// standing still keeps its crouch's wait but sends no duck or stand, so
/// the feign holds (6.600). The jump goes no sooner than without it.
#[test]
fn a_jump_with_a_feign_held_keeps_the_crouch_wait_and_sends_no_posture() {
    for client in [InstalledClient::Titanium, InstalledClient::EqMac] {
        let (mut app, receiver) = standing_jump(client);
        crate::online::testing::news(
            &mut app.world_mut().resource_mut::<online::OnlineState>(),
            [eq_client_core::WorldEvent::FeignHeld(true)],
        );
        let before = Instant::now();
        app.update();
        assert_eq!(stances_and_jump(&receiver), (Vec::new(), false));
        let Some(Crouch::Until(due)) = app.world().resource::<Controls>().vertical.crouch else {
            panic!("{client:?}: the crouch waits");
        };
        let wait = client.standing_jump_crouch().unwrap();
        assert!(due >= before + wait, "{client:?}: no faster jump");
        // Held through the crouch, nothing goes.
        app.update();
        assert_eq!(stances_and_jump(&receiver), (Vec::new(), false));
        // Once it is over the jump goes alone.
        let earlier = Instant::now()
            .checked_sub(Duration::from_millis(1))
            .unwrap();
        app.world_mut().resource_mut::<Controls>().vertical.crouch = Some(Crouch::Until(earlier));
        app.update();
        assert_eq!(stances_and_jump(&receiver), (Vec::new(), true));
    }
}

/// Once the session says the feign ended, the crouch reports its duck
/// and stand again, as without one.
#[test]
fn a_jump_after_the_held_feign_ended_crouches_as_ever() {
    let (mut app, receiver) = standing_jump(InstalledClient::Titanium);
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [
            eq_client_core::WorldEvent::FeignHeld(true),
            eq_client_core::WorldEvent::FeignHeld(false),
        ],
    );
    app.update();
    assert_eq!(stances_and_jump(&receiver), (vec![Posture::Ducking], false));
}

/// Without Move While Feigned a feign lies the player down, and a lying
/// player's jump stays blocked (read R19 c).
#[test]
fn a_feigned_player_who_lies_does_not_jump() {
    let (mut app, receiver) = standing_jump(InstalledClient::Titanium);
    report_posture(&mut app, eq_client_core::PostureState::Lying);
    app.update();
    app.update();
    assert_eq!(stances_and_jump(&receiver), (Vec::new(), false));
    assert_eq!(app.world().resource::<Controls>().vertical.crouch, None);
}

#[test]
fn a_mac_era_jump_from_standing_still_crouches_once_then_goes() {
    let (mut app, receiver) = standing_jump(InstalledClient::EqMac);
    app.update();
    assert_eq!(stances_and_jump(&receiver), (vec![Posture::Ducking], false));
    report_posture(&mut app, eq_client_core::PostureState::Ducking);
    // Jump held through the crouch asks nothing more.
    app.update();
    assert_eq!(stances_and_jump(&receiver), (Vec::new(), false));
    // Once the crouch is over: stand, and the sample carries the jump.
    let earlier = Instant::now()
        .checked_sub(Duration::from_millis(1))
        .unwrap();
    app.world_mut().resource_mut::<Controls>().vertical.crouch = Some(Crouch::Until(earlier));
    app.update();
    assert_eq!(stances_and_jump(&receiver), (vec![Posture::Standing], true));
    let controls = app.world().resource::<Controls>();
    assert!(controls.vertical.airborne.as_ref().unwrap().velocity() > 0.0);
    assert_eq!(controls.vertical.crouch, None);
}

#[test]
fn a_titanium_jump_from_standing_still_crouches_first_too() {
    // Titanium crouches with no forward input as well (0x4acb42-0x4acb50).
    let (mut app, receiver) = standing_jump(InstalledClient::Titanium);
    app.update();
    assert_eq!(stances_and_jump(&receiver), (vec![Posture::Ducking], false));
    assert!(matches!(
        app.world().resource::<Controls>().vertical.crouch,
        Some(Crouch::Until(_))
    ));
}

#[test]
fn a_jump_from_standing_still_drops_when_the_windup_duck_cannot_be_posted() {
    for client in [InstalledClient::Titanium, InstalledClient::EqMac] {
        let (mut app, _) = standing_jump(client);
        // A full ordinary command queue refuses the duck synchronously.
        // No receiver is waiting on this zero-capacity channel.
        let (sender, receiver) = mpsc::sync_channel(0);
        app.insert_resource(crate::outbox::Outbox::new(Some(sender)));
        app.update();
        assert_eq!(stances_and_jump(&receiver), (Vec::new(), false));
        let controls = app.world().resource::<Controls>();
        assert_eq!(
            (controls.vertical.crouch, controls.vertical.jump),
            (None, None)
        );
        assert_eq!(controls.sample.held, Some(Held::Refused));
        // Releasing Jump and making the queue available cannot revive
        // the dropped request on a later frame.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        let (sender, receiver) = mpsc::sync_channel(16);
        app.insert_resource(crate::outbox::Outbox::new(Some(sender)));
        app.update();
        assert_eq!(stances_and_jump(&receiver), (Vec::new(), false));
        let controls = app.world().resource::<Controls>();
        assert_eq!(
            (controls.vertical.crouch, controls.vertical.jump),
            (None, None)
        );
    }
}

#[test]
fn a_running_drop_off_a_ledge_at_the_live_cadence_lands_at_the_read_steps_speed() {
    use eq_client_assets::falls::{FallLanding, TITANIUM};
    // The heights of live's local EQEmu drops (11-01): a run off a
    // ledge this high, the impact under the per-frame fall (R49-24 b;
    // the 11-01 impacts were the old once-a-step fall's: 90, 110.8,
    // 144.2 and 157.1, costing 2, 23, 103 and 148 unladen), at the 60
    // frames a second taken (inferred, 6.419), and the damage for a
    // carried weight of 0, 16.5 and 18: T = whole weight / 100 + v - 4.
    let expected = [
        (30.2, 80.15, [0, 0, 0]),
        (50.2, 105.88, [16, 21, 21]),
        (80.2, 128.0, [57, 65, 66]),
        (100.2, 139.77, [89, 99, 100]),
    ];
    let mut got = Vec::new();
    for (height, _, _) in expected {
        let ledge = |x0: f32, x1: f32, y: f32| {
            [
                [[x0, y, -20.0], [x1, y, 20.0], [x1, y, -20.0]],
                [[x0, y, -20.0], [x0, y, 20.0], [x1, y, 20.0]],
            ]
        };
        let [a, b] = ledge(-40.0, 0.0, height);
        let [c, d] = ledge(-40.0, 400.0, 0.0);
        let world = CollisionWorld::new([a, b, c, d]).unwrap();
        let physics = climbing(
            physics(InstalledClient::Titanium, None),
            InstalledClient::Titanium,
            &HUMAN,
        );
        let mut airborne = AirborneController::default();
        let mut feet = Vec3::new(-20.0, height, 0.0);
        // About 100 frames a second: each sample waits out the 100 ms
        // gate, then the frame that sends it, up to 21 ms.
        let spans = [0.10, 0.11, 0.12, 0.105, 0.121];
        let landing = (0..200)
            .find_map(|sample| {
                let span = spans[sample % spans.len()];
                feet = fall_step(
                    &mut airborne,
                    &world,
                    physics,
                    Some(physics.climb),
                    feet,
                    Vec3::X * 43.0 * span,
                    span,
                    HUMAN.height,
                    false,
                );
                airborne.take_landing()
            })
            .expect("the run lands");
        assert!(feet.y.abs() < 0.01, "{height}: {feet}");
        let damages = [0.0, 16.5, 18.0].map(|weight| {
            TITANIUM
                .landing_cost(FallLanding {
                    impact_speed: landing.impact_speed,
                    carried_weight: weight,
                    safe_fall: 0,
                    safe_fall_ranks: 0,
                    zone: 1,
                })
                .damage
        });
        got.push((height, landing.impact_speed, damages));
    }
    for ((height, impact, damages), (_, landed, cost)) in expected.iter().zip(&got) {
        assert!((landed - impact).abs() < 0.06, "{height}: {got:?}");
        assert_eq!(cost, damages, "{height}: {got:?}");
    }
}

#[test]
fn a_landing_costs_what_the_installed_clients_rule_says() {
    let floor = CollisionWorld::new([
        [[-20.0, 0.0, -20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, 20.0]],
    ])
    .unwrap();
    let world = ClientWorld::default();
    // 100 units down, landing at 6 units a step.
    let landing = Landing {
        fall_distance: 100.0,
        impact_speed: 120.0,
    };
    let cost = |client| landing_cost(client, &floor, Vec3::ZERO, landing, &world).unwrap();
    // Both programs': T = 6 - 2.5 - 1.5 = 2, so 40.
    assert_eq!(
        cost(InstalledClient::Titanium),
        FallCost {
            damage: 40,
            safe_fall: false
        }
    );
    assert_eq!(
        cost(InstalledClient::EqMac),
        FallCost {
            damage: 40,
            safe_fall: false
        }
    );
}

#[test]
fn recent_motion_tells_asked_moved_and_net_over_the_last_second() {
    let start = Instant::now();
    let mut recent = RecentMotion::default();
    // An old sample falls out of the window.
    recent.record(start, Vec3::X * 9.0, Vec3::X * 9.0);
    let at = |ms| start + Duration::from_millis(ms);
    // Asked 2 a sample; moved 2 one way then back.
    recent.record(at(1200), Vec3::X * 2.0, Vec3::X * 2.0);
    recent.record(at(1400), Vec3::Z * 2.0, Vec3::X * -2.0);
    // Asked, and moved nothing.
    recent.record(at(1600), Vec3::X * 2.0, Vec3::ZERO);
    let summary = recent.last_second(at(1700));
    assert_eq!(summary.samples, 3);
    assert!((summary.asked - 6.0).abs() < 1e-5);
    assert!((summary.moved - 4.0).abs() < 1e-5);
    assert!(summary.net < 1e-5);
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

#[test]
fn autorun_runs_forward_with_no_key_held_until_back_is() {
    let controls = Controls {
        granted: GrantedControls {
            speed: Some(30.0),
            backward_speed: Some(12.0),
            ..Default::default()
        },
        choices: ChoiceControls {
            autorun: true,
            ..Default::default()
        },
        ..default()
    };
    let map = KeyMap::for_client(eq_client_assets::ui::InstalledClient::Titanium);
    let mut keys = ButtonInput::default();
    // On, with nothing held, and with the keyboard elsewhere.
    for focused in [true, false] {
        let intent = controls.intent_from(&keys, &map, &[], focused, (0.0, 0.0), None);
        assert_eq!(intent.mode, MovementMode::Forward);
        // Along the player's heading.
        let radians = eq_client_core::render_heading(0.0);
        let facing = Vec3::new(radians.sin(), 0.0, radians.cos());
        assert!(
            (intent.direction - facing).length() < 1e-5,
            "{}",
            intent.direction
        );
    }
    // Turning keeps it running.
    keys.press(KeyCode::ArrowLeft);
    let intent = controls.intent_from(&keys, &map, &[], true, (0.0, 0.0), None);
    assert!(intent.direction != Vec3::ZERO && intent.turn != 0.0);
    // Back wins while held.
    keys.press(KeyCode::ArrowDown);
    let intent = controls.intent_from(&keys, &map, &[], true, (0.0, 0.0), None);
    assert_eq!(intent.mode, MovementMode::Backward);
}

#[test]
fn between_frame_taps_move_once_without_sticking_or_ignoring_focus() {
    let controls = Controls {
        granted: GrantedControls {
            speed: Some(30.0),
            backward_speed: Some(12.0),
            ..Default::default()
        },
        ..default()
    };
    let mut keys = ButtonInput::default();
    keys.press(KeyCode::ArrowUp);
    keys.release(KeyCode::ArrowUp);
    assert!(!keys.pressed(KeyCode::ArrowUp));
    assert_ne!(
        controls
            .intent_from(&keys, &KeyMap::default(), &[], true, (0.0, 0.0), None)
            .direction,
        Vec3::ZERO
    );
    assert_eq!(
        controls
            .intent_from(&keys, &KeyMap::default(), &[], false, (0.0, 0.0), None)
            .direction,
        Vec3::ZERO
    );
    keys.clear();
    assert_eq!(
        controls
            .intent_from(&keys, &KeyMap::default(), &[], true, (0.0, 0.0), None)
            .direction,
        Vec3::ZERO
    );
    keys.press(KeyCode::ArrowDown);
    keys.release(KeyCode::ArrowDown);
    assert_eq!(
        controls
            .intent_from(&keys, &KeyMap::default(), &[], true, (0.0, 0.0), None)
            .mode,
        MovementMode::Backward
    );
    assert!(!keys.pressed(KeyCode::ArrowDown));
}

#[test]
fn boundary_crossing_is_edge_triggered_and_absolute_destinations_pass_through() {
    let mut tracker = BoundaryTracker::default();
    assert!(tracker.observe(Some(ZoneLine::Reference(7))).is_none());
    assert!(tracker.observe(Some(ZoneLine::Reference(7))).is_none());
    assert!(tracker.observe(None).is_none());
    assert_eq!(
        tracker.observe(Some(ZoneLine::Reference(7))),
        Some(eq_client_core::ZoneLineDestination::Reference(7))
    );
    assert!(tracker.observe(Some(ZoneLine::Reference(7))).is_none());
    let destination = tracker.observe(Some(ZoneLine::Absolute {
        zone_id: 42,
        position: [12.0, 34.0, 56.0],
        heading: 64.0,
    }));
    assert_eq!(
        destination,
        Some(eq_client_core::ZoneLineDestination::Absolute {
            zone_id: 42,
            position: eq_client_core::WorldPosition {
                x: 12.0,
                y: 34.0,
                z: 56.0,
                heading: 64.0
            }
        })
    );
}

#[test]
fn landing_on_a_boundary_does_not_trigger_it_again() {
    let mut controls = Controls::default();
    let source = Some(ZoneLine::Reference(7));
    let destination = Some(ZoneLine::Reference(8));
    assert!(controls.sample.boundary.observe(None).is_none());
    assert!(controls.sample.boundary.observe(source).is_some());

    controls.wait_for(Some(5), Instant::now(), PendingKind::Move);
    controls.same_zone_landed();
    assert!(controls.sample.pending.is_none());
    assert!(controls.sample.boundary.observe(destination).is_none());
    assert!(controls.sample.boundary.observe(destination).is_none());
    assert!(controls.sample.boundary.observe(None).is_none());
    assert!(controls.sample.boundary.observe(destination).is_some());
}

#[test]
fn local_pad_reset_keeps_momentum_and_input_but_releases_old_support() {
    for velocity in [-12.0, 0.0, 8.0] {
        let now = Instant::now();
        let mut body = AirborneController::default();
        body.carry_from_water(velocity, Vec3::new(3.0, 0.0, 4.0), 70.0);
        let wet = eq_client_core::movement::water::WetVelocity::from_units_per_second(
            [3.0, 4.0],
            velocity,
        );
        let mut controls = Controls {
            vertical: VerticalControls {
                airborne: Some(body),
                ..Default::default()
            },
            water: WaterControls {
                wet,
                ..Default::default()
            },
            choices: ChoiceControls {
                autorun: true,
                ..Default::default()
            },
            carrier: CarrierControls {
                riding: Some((80, now, 38.0)),
                ..Default::default()
            },
            ..Controls::default()
        };
        assert!(controls.sample.boundary.observe(None).is_none());
        assert!(
            controls
                .sample
                .boundary
                .observe(Some(ZoneLine::Reference(7)))
                .is_some()
        );
        controls.wait_for(Some(5), now, PendingKind::Crossing);
        controls.local_pad_landed();
        let body = controls.vertical.airborne.as_ref().unwrap();
        assert_eq!(body.velocity(), velocity);
        assert_eq!(body.drift(), Vec3::new(3.0, 0.0, 4.0));
        assert_eq!(body.peak(), Some(70.0));
        assert_eq!(controls.water.wet, wet);
        assert!(controls.choices.autorun);
        assert!(controls.sample.pending.is_none());
        assert!(controls.carrier.riding.is_none());
        assert!(
            controls
                .sample
                .boundary
                .observe(Some(ZoneLine::Reference(8)))
                .is_none()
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
    // The footprint still has support, but this first actual 0.3-unit
    // input leaves it completely. Merely crossing the center is harmless.
    let start = Vec3::new(0.0, 56.0, 0.3);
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

fn assert_scripted_drop_sample(allowed: bool, enabled: bool) {
    for walk in [false, true] {
        let (mut app, receiver, start) = scripted_drop_app(allowed, enabled, walk);
        app.update();
        let moves: Vec<_> = receiver
            .try_iter()
            .filter_map(|command| match command {
                ClientCommand::Step(Stamped {
                    stamp,
                    command: StepCommand::Move(request),
                }) => Some(stamp.on(request)),
                _ => None,
            })
            .collect();
        if !enabled {
            assert_eq!(moves.len(), 0, "drop consent bypassed the session gate");
            continue;
        }
        let controls = app.world().resource::<Controls>();
        if allowed {
            assert_eq!(moves.len(), 1);
            let at = Vec3::from_array(eq_client_core::render_position(moves[0].command.position));
            assert!(
                at.z > start.z,
                "consented descent never moved toward the known landing"
            );
        } else {
            for request in moves {
                assert!(
                    (Vec3::from_array(eq_client_core::render_position(request.command.position))
                        - start)
                        .length()
                        < 1e-3,
                    "refused input stepped off the edge: {request:?}"
                );
            }
            assert!(
                controls
                    .vertical
                    .airborne
                    .as_ref()
                    .unwrap()
                    .peak()
                    .is_none()
            );
        }
    }
}

#[test]
fn scripted_drops_refuse_damaging_actual_input_without_consent() {
    assert_scripted_drop_sample(false, true);
}

#[test]
fn scripted_drops_with_consent_move_toward_the_known_landing() {
    assert_scripted_drop_sample(true, true);
}

#[test]
fn scripted_drops_cannot_bypass_a_disabled_session() {
    assert_scripted_drop_sample(true, false);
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
            jump: false,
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

/// Tilts the character's look by `pitch` radians, upward positive, as
/// the look keys do.
fn look_up(app: &mut App, pitch: f32) {
    let world = app.world_mut();
    world
        .query::<&mut OrbitCamera>()
        .single_mut(world)
        .unwrap()
        .look = pitch;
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

#[test]
fn titanium_recovers_a_floor_the_size_based_probe_missed_within_one_step() {
    use eq_client_core::movement::CollisionWorld;
    use eq_network_game::movement::MovementGuard;

    // Synthetic planes with the measured height differences. The lower
    // surface is far below the feet and the upper one leaves standing room.
    const FLOOR: f32 = 20.406_25;
    let body = PlayerBody {
        height: 6.506_872,
        ..HUMAN
    };
    let admitted_position = world_position([0.0, 21.0, 0.0], 0.0);
    let feet = Vec3::Y * (admitted_position.z - body.feet_offset);
    let terrain = CollisionWorld::new(
        flat_surface(FLOOR)
            .into_iter()
            .chain(flat_surface(-98.531_25))
            .chain(flat_surface(48.375)),
    )
    .unwrap();
    let corrected = climbing(
        physics(InstalledClient::Titanium, None),
        InstalledClient::Titanium,
        &body,
    );
    let step = |physics: VerticalPhysics| {
        fall_step(
            &mut AirborneController::default(),
            &terrain,
            physics,
            Some(physics.climb),
            feet,
            Vec3::ZERO,
            0.05,
            body.height,
            false,
        )
    };
    assert!(terrain.support(feet).is_none());
    assert!(
        step(VerticalPhysics {
            climb: 3.15,
            ..corrected
        })
        .y < FLOOR
    );
    let stood = step(corrected);
    assert!((stood.y - FLOOR).abs() < 0.001, "{stood:?}");
    assert!(terrain.support(stood).is_some());
    assert!(terrain.clearance(stood, body.height, 0.03).is_none());

    let (mut app, receiver) = stationary_airborne_app();
    app.world_mut().insert_resource(Collision(Some(terrain)));
    let mut bodies = app.world_mut().query::<&mut PlayerBody>();
    *bodies.single_mut(app.world_mut()).unwrap() = body;
    let mut player = online::testing::player(7);
    player.position = admitted_position;
    online::testing::admit(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        12,
        player,
    );
    app.update();
    let ClientCommand::Motion(Stamped {
        stamp: Stamp { session_id: 12, .. },
        command: MotionCommand::ClimbReach { per_step },
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected reach for the new admission");
    };
    // The walk's climb onto an edge, 1.25 over the origin (6.482).
    assert!((per_step - body.feet_offset - 1.25).abs() < 0.001);
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(request),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected an ordinary grounded move");
    };
    assert_eq!(request.mode, MovementMode::Forward);
    let (sent, admitted) = (request.position, admitted_position);
    assert_eq!(
        (sent.x, sent.y, sent.heading),
        (admitted.x, admitted.y, admitted.heading)
    );
    assert!((sent.z - (FLOOR + body.feet_offset)).abs() < 0.001);
    let start = stamp
        .created
        .checked_sub(Duration::from_millis(50))
        .unwrap();
    let mut guard = MovementGuard::new(12, admitted_position, start);
    guard.set_speed(Some(6.0), start);
    guard.set_climb(3.15);
    assert!(guard.accept(stamp.on(&request), stamp.created).is_err());
    guard.set_climb(per_step);
    assert!(guard.accept(stamp.on(&request), stamp.created).is_ok());

    let online = app.world().resource::<online::OnlineState>();
    assert_eq!(online.world().player().unwrap().position, admitted_position);
    assert_eq!(
        online.server_placement().unwrap().position,
        admitted_position
    );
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
fn an_unsupported_server_placement_holds_fall_until_a_fresh_correction() {
    let (mut app, receiver) = rof2_placement_app();
    let mut player = online::testing::player(7);
    player.position = world_position([0.0, -5.25, 0.0], 0.0);
    online::testing::admit(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        12,
        player,
    );
    app.update();
    assert_eq!(
        app.world().resource::<Controls>().sample.held,
        Some(Held::PlacementBlocked)
    );
    assert!(receiver.try_recv().is_err());

    // A new authoritative sample still on the wrong side of the floor
    // holds independently and remains the visible server evidence.
    let below = world_position([0.0, -5.0, 0.0], 0.0);
    online::testing::place(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        below,
    );
    app.update();
    let online = app.world().resource::<online::OnlineState>();
    assert_eq!(online.server_placement().unwrap().position, below);
    assert_eq!(online.world().player().unwrap().position, below);
    assert_eq!(
        app.world().resource::<Controls>().sample.held,
        Some(Held::PlacementBlocked)
    );
    assert!(receiver.try_recv().is_err());

    // The same admitted player is subsequently placed above the floor.
    // A high valid placement must still emit the ordinary fall.
    let above = world_position([0.0, 12.0, 0.0], 0.0);
    online::testing::place(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        above,
    );
    app.world_mut()
        .resource_mut::<Controls>()
        .vertical
        .climb_sent = Some((
        12,
        eq_client_assets::falls::TITANIUM.walk_climb(eq_client_assets::falls::EdgeBody {
            race: 1,
            stand_height: 3.0,
            size: 6.0,
            lifted: true,
        }),
    ));
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(fall),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected a fall from the corrected placement");
    };
    let fall = stamp.on(fall);
    assert_eq!(fall.stamp.session_id, 12);
    assert_eq!(fall.command.mode, MovementMode::Fall);
    assert!(fall.command.position.z < above.z);
    assert!(fall.command.vertical_speed.is_some_and(|speed| speed < 0.0));
    assert_eq!(
        app.world()
            .resource::<online::OnlineState>()
            .server_placement()
            .unwrap()
            .position,
        above
    );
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

#[test]
fn a_held_placement_rechecks_for_a_new_landing_surface() {
    use eq_client_core::movement::CollisionMesh;

    let (mut app, receiver) = rof2_placement_app();
    let placed = world_position([0.0, -5.0, 0.0], 0.0);
    online::testing::place(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        placed,
    );
    let world = app.world_mut();
    let body = *world.query::<&PlayerBody>().single(world).unwrap();
    let server = world.resource::<online::OnlineState>().server_placement();
    let mut check = placement::Check::default();
    // Seed the hold using the production check with a due timestamp so
    // the next input frame can retry without a sleep in the fixture.
    let held_at = Instant::now().checked_sub(Duration::from_secs(1)).unwrap();
    {
        let mut said = Vec::new();
        let collision = world.resource::<Collision>().0.as_ref().unwrap();
        assert!(check.holds(server, placed, collision, &body, &mut said, held_at));
        assert!(check.holds(
            server,
            placed,
            collision,
            &body,
            &mut said,
            held_at + Duration::from_millis(500),
        ));
    }
    world.resource_mut::<Controls>().sample.placement = check;
    world
        .resource_mut::<Collision>()
        .0
        .as_mut()
        .unwrap()
        .set_door_obstacles(vec![(
            7,
            std::sync::Arc::new(CollisionMesh::new(flat_surface(-15.0)).unwrap()),
        )]);
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(fall),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected an ordinary fall toward the new collider");
    };
    assert_eq!(fall.mode, MovementMode::Fall);
    assert!(fall.position.z < placed.z);
    let online = app.world().resource::<online::OnlineState>();
    assert_eq!(online.server_placement().unwrap().position, placed);
}

#[test]
fn a_withdrawn_movement_grant_takes_precedence_over_a_placement_hold() {
    let (mut app, receiver) = rof2_placement_app();
    let placed = world_position([0.0, -5.0, 0.0], 0.0);
    online::testing::place(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        placed,
    );
    app.update();
    assert_eq!(
        app.world().resource::<Controls>().sample.held,
        Some(Held::PlacementBlocked)
    );
    {
        let mut controls = app.world_mut().resource_mut::<Controls>();
        let last_accepted = controls.sample.last_accepted;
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
        controls.sample.last_accepted = last_accepted;
    }
    app.update();
    assert_eq!(
        app.world().resource::<Controls>().sample.held,
        Some(Held::Withdrawn)
    );
    assert!(receiver.try_recv().is_err());
    let online = app.world().resource::<online::OnlineState>();
    assert_eq!(online.world().player().unwrap().position, placed);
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

/// Water below 0 on the near side of a rim at x = 0, as a zone's pool
/// region stops at its wall.
#[derive(Clone)]
struct RimPool;

impl RimPool {
    fn wet(point: Vec3) -> bool {
        point.y < 0.0 && point.x < 0.0
    }
}

impl Liquids for RimPool {
    fn liquid_at(&self, point: Vec3) -> Option<Liquid> {
        Self::wet(point).then_some(Liquid::Water)
    }
    fn segment_known(&self, _: Vec3, _: Vec3) -> bool {
        true
    }
    fn passes_through(&self, from: Vec3, to: Vec3, liquid: Liquid) -> bool {
        liquid == Liquid::Water
            && (0..=256_u16).any(|i| Self::wet(from.lerp(to, f32::from(i) / 256.0)))
    }
    fn first_outside(&self, from: Vec3, to: Vec3, liquid: Liquid) -> Option<std::ops::Range<f64>> {
        if liquid != Liquid::Water {
            return Some(0.0..1.0);
        }
        (0..=1024)
            .map(|i| f64::from(i) / 1024.0)
            .find(|&t| !Self::wet(from.as_dvec3().lerp(to.as_dvec3(), t).as_vec3()))
            .map(|t| t..1.0)
    }
    fn water_surface_exit(&self, from: Vec3, to: Vec3) -> bool {
        Self::wet(from) && !Self::wet(to) && to.y >= 0.0
    }
    fn liquid_surface(&self, top: Vec3, bottom: f32) -> Option<(f32, Liquid)> {
        (top.x < 0.0 && top.y > 0.0 && bottom < 0.0).then_some((0.0, Liquid::Water))
    }
    fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn Liquids>> {
        Some(Box::new(self.clone()))
    }
}

/// A pool whose floor is at -8, with a rim at x = 0 rising to `rim`.
fn rim_pool(rim: f32) -> CollisionWorld {
    let quad = |a, b, c, d| [[a, b, c], [a, c, d]];
    let mut triangles = Vec::from(quad(
        [-20.0, -8.0, -10.0],
        [-20.0, -8.0, 10.0],
        [0.0, -8.0, 10.0],
        [0.0, -8.0, -10.0],
    ));
    triangles.extend(quad(
        [0.0, rim, -10.0],
        [0.0, rim, 10.0],
        [200.0, rim, 10.0],
        [200.0, rim, -10.0],
    ));
    triangles.extend(quad(
        [0.0, -8.0, -10.0],
        [0.0, rim, -10.0],
        [0.0, rim, 10.0],
        [0.0, -8.0, 10.0],
    ));
    CollisionWorld::new(triangles)
        .unwrap()
        .with_liquids(RimPool)
        .with_swim_origin(3.75)
}

/// Swims at a rim for `samples` accepted samples, forward held and the
/// look pitched, and gives each sample's mode and feet.
fn swim_at_rim(
    rim: f32,
    swim: Option<eq_client_core::movement::SwimCalibration>,
    pitch: f32,
    samples: usize,
) -> Vec<(MovementMode, Vec3, Duration)> {
    swim_from(
        rim_pool(rim),
        Vec3::new(-1.0, -3.9, 0.0),
        0.0,
        (swim, pitch),
        samples,
    )
    .unwrap_or_else(|error| panic!("rim {rim}: {error}"))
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
                .resource_mut::<crate::chat::ChatState>()
                .follow_asked = Some(FollowAsked);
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

#[test]
fn a_swimmer_hops_out_of_the_water_onto_a_rim_above_it() {
    // Temple of Life's pool (attended and local looks, 11-23): forward
    // with the view pitched up at a rim 3 to 3.3 above the water. Dry
    // ground just ahead gives the program's surface hop (read R33b 3),
    // the origin leaves the water on that frame and the fall carries
    // the rise on, passing over what the walk climbs (origin + 1.25
    // for this body) onto the rim, inside the session's bound. A rim
    // higher than the hop reaches keeps the swimmer in the pool.
    for (rim, climbs) in [
        (0.0, true),
        (1.25, true),
        (2.5, true),
        (3.3, true),
        (4.5, false),
    ] {
        let seen = swim_at_rim(rim, Some(WET_SWIMMER), 0.4, 40);
        let out = seen
            .iter()
            .find(|(_, at, _)| at.x > 0.0)
            .map(|(mode, at, _)| (*mode, *at));
        assert_eq!(out.is_some(), climbs, "rim {rim}: {seen:?}");
        if let Some((mode, at)) = out {
            assert_eq!(mode, MovementMode::Forward, "rim {rim}");
            assert!((at.y - rim).abs() < 0.01, "rim {rim}: {at}");
        }
    }
}

#[test]
fn a_swimmer_looking_up_away_from_dry_ground_does_not_hop() {
    // Open water ahead (the rim behind): no hop, so the origin rises
    // only by the stroke, a little above the surface.
    let seen = swim_from(
        rim_pool(3.0),
        Vec3::new(-1.0, -3.9, 0.0),
        256.0,
        (Some(WET_SWIMMER), 0.4),
        30,
    )
    .unwrap();
    let highest = seen
        .iter()
        .map(|(_, at, _)| at.y + 3.75)
        .fold(f32::MIN, f32::max);
    assert!(seen.iter().all(|(_, at, _)| at.x < 0.0), "{seen:?}");
    assert!(highest < 1.0, "origin rose to {highest}: {seen:?}");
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

/// A made-up ramp out of a pool whose surface is at -2: 14 wide,
/// rising from 1 below the surface at its lip to 8 above it, in two
/// overlapping faces split at a crease, with a wall along one side and
/// a floor at -16.
fn pool_ramp() -> CollisionWorld {
    let (lip, crease, far) = (-6.0, -3.0, 22.0);
    let mut triangles = vec![
        [[0.0, 1.0, 0.0], [0.0, 8.0, far], [14.0, 8.0, far]],
        [[14.0, 8.0, far], [0.0, 0.0, crease], [0.0, 1.0, 0.0]],
        [[14.0, 1.0, 0.0], [14.0, 0.0, crease], [0.0, 0.0, crease]],
        [[0.0, 0.0, crease], [14.0, 8.0, far], [14.0, 1.0, 0.0]],
        [[0.0, 1.0, 0.0], [0.0, 10.0, far], [0.0, 1.0, lip]],
        [[0.0, 10.0, far], [0.0, 1.0, 0.0], [0.0, 8.0, far]],
        [[0.0, 1.0, 0.0], [0.0, 0.0, lip], [0.0, 0.0, crease]],
        [[0.0, 0.0, lip], [0.0, 1.0, 0.0], [0.0, 1.0, lip]],
        [[14.0, -1.0, lip], [0.0, -1.0, lip], [0.0, 0.0, crease]],
        [[0.0, 0.0, crease], [14.0, 0.0, crease], [14.0, -1.0, lip]],
        [[0.0, 0.0, crease], [0.0, 0.0, lip], [0.0, -1.0, lip]],
    ];
    triangles.extend(flat_surface(-16.0));
    CollisionWorld::new(triangles)
        .unwrap()
        .with_liquids(Pool {
            top: -2.0,
            liquid: Liquid::Water,
        })
        .with_swim_origin(3.75)
}

#[test]
fn a_body_surfacing_under_a_ramp_drops_back_into_the_water() {
    // A swimmer came up under a ramp (Temple of Life, local look,
    // 11-23): its origin just out of the water, its head in the ramp's
    // underside. It must drop back in and swim on, not freeze.
    for origin in [Vec3::new(1.5, -1.6, 0.025), Vec3::new(1.55, -1.5, -0.005)] {
        let feet = origin - Vec3::Y * 3.75;
        let seen = swim_from(pool_ramp(), feet, 0.0, (Some(WET_SWIMMER), 0.0), 20).unwrap();
        assert!(
            seen.iter().any(|(_, at, _)| at.distance(feet) > 0.1),
            "frozen at {origin}: {seen:?}"
        );
        assert!(
            seen.iter().any(|(mode, _, _)| *mode == MovementMode::Swim),
            "{seen:?}"
        );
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
        .resource_mut::<crate::chat::ChatState>()
        .follow_asked = Some(FollowAsked);
}

fn unfocus(app: &mut App) {
    let world = app.world_mut();
    let mut windows = world.query::<&mut Window>();
    windows.single_mut(world).unwrap().focused = false;
}

#[test]
fn water_follow_crosses_from_land_and_keeps_swimming_while_unfocused() {
    check_water_follow(eq_client_core::SpawnKind::Player);
}

#[test]
fn npc_follow_crosses_water_and_keeps_swimming_while_unfocused() {
    check_water_follow(eq_client_core::SpawnKind::Npc);
}

fn check_water_follow(kind: eq_client_core::SpawnKind) {
    let (mut app, receiver) = stationary_airborne_app();
    // A short dry shelf ends above a deep pool. Follow must walk off,
    // fall into the mapped water, and retain its horizontal input.
    let shelf = [
        [[-20.0, 0.0, -20.0], [2.0, 0.0, 20.0], [2.0, 0.0, -20.0]],
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [2.0, 0.0, 20.0]],
    ];
    app.insert_resource(Collision(Some(
        CollisionWorld::new(shelf.into_iter().chain(flat_surface(-12.0)))
            .unwrap()
            .with_liquids(Pool {
                top: 0.0,
                liquid: Liquid::Water,
            }),
    )));
    follow_kind_to(&mut app, Vec3::Y * 3.0, 60.0, kind);
    unfocus(&mut app);
    let mut saw_land = false;
    let mut saw_fall = false;
    let mut wet_samples = 0;
    for _ in 0..20 {
        let from = app
            .world()
            .resource::<online::OnlineState>()
            .world()
            .player()
            .unwrap()
            .position;
        app.update();
        let ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(request),
        }) = past_climb(&receiver).expect("follow sample")
        else {
            panic!("follow must use ordinary movement proposals");
        };
        let request = stamp.on(request);
        saw_land |= request.command.mode == MovementMode::Forward;
        saw_fall |= request.command.mode == MovementMode::Fall;
        let moved = Vec3::from_array(eq_client_core::render_position(request.command.position))
            - Vec3::from_array(eq_client_core::render_position(from));
        assert!(
            moved.x > 0.0,
            "follow stopped at {:?}: {moved:?}",
            request.command.mode
        );
        if request.command.mode == MovementMode::Swim {
            wet_samples += 1;
            let span = app.world().resource::<Controls>().sample.sent_span;
            assert!(
                (moved.x - swim_speed(6.0) * span).abs() < 0.001,
                "{moved:?}"
            );
            assert!(
                moved.y.abs() < 0.001,
                "follow must not invent vertical input: {moved:?}"
            );
        }
        assert!(app.world().resource::<Controls>().following.is_some());
        assert!(receiver.try_recv().is_err());
        accept(&mut app, &request);
        if wet_samples == 3 {
            break;
        }
    }
    assert!(saw_land && saw_fall && wet_samples == 3);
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
            unfocus(&mut app);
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
fn water_follow_stops_within_one_swim_frame_of_reach() {
    for keyboard_owner in ["game", "another window", "chat"] {
        let (mut app, receiver) = app();
        app.insert_resource(Collision(Some(liquid_pool(Liquid::Water))));
        // Both bodies' stand offsets plus follow's ordinary 15-unit
        // reach, with only 0.01 left before it should stop.
        let reach = 3.0 + eq_client_core::z_offset(1, 6.0) + 15.0;
        let origin = Vec3::new(0.0, -4.0, 0.0);
        follow_to(&mut app, origin, reach + 0.01);
        match keyboard_owner {
            "another window" => unfocus(&mut app),
            "chat" => {
                app.world_mut()
                    .resource_mut::<crate::keys::Typing>()
                    .composing = true;
            }
            _ => (),
        }
        app.update();
        let ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(near),
        }) = receiver.try_recv().expect("closing swim sample")
        else {
            panic!("expected movement");
        };
        let near = stamp.on(near);
        assert_eq!(near.command.mode, MovementMode::Swim);
        let moved =
            Vec3::from_array(eq_client_core::render_position(near.command.position)) - origin;
        assert!(
            moved.x > 0.01 && moved.x <= 0.01 + swim_speed(6.0) / 60.0 + 0.001,
            "{moved:?}"
        );
        accept(&mut app, &near);
        app.update();
        let ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(stopped),
        }) = receiver.try_recv().expect("stop sample")
        else {
            panic!("expected movement");
        };
        let stopped = stamp.on(stopped);
        assert_eq!(stopped.command.position, near.command.position);
        assert!(app.world().resource::<Controls>().following.is_some());
        accept(&mut app, &stopped);
        app.update();
        assert!(
            receiver.try_recv().is_err(),
            "being within reach stays still"
        );
    }
}

#[test]
fn water_follow_yields_to_manual_input_and_stops_when_the_target_leaves() {
    for manual in [false, true] {
        let (mut app, receiver) = app();
        app.insert_resource(Collision(Some(liquid_pool(Liquid::Water))));
        follow_to(&mut app, Vec3::new(0.0, -4.0, 0.0), 60.0);
        app.update();
        let ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(first),
        }) = receiver.try_recv().unwrap()
        else {
            panic!("expected following movement");
        };
        let first = stamp.on(first);
        accept(&mut app, &first);
        if manual {
            {
                let world = app.world_mut();
                let mut cameras = world.query::<&mut OrbitCamera>();
                let mut camera = cameras.single_mut(world).unwrap();
                camera.yaw = std::f32::consts::FRAC_PI_2;
                camera.pitch = 0.0;
            }
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::KeyW);
        } else {
            online::testing::news(
                &mut app.world_mut().resource_mut::<online::OnlineState>(),
                [eq_client_core::WorldEvent::Despawn(5)],
            );
        }
        app.update();
        let ClientCommand::Step(Stamped {
            command: StepCommand::Move(next),
            ..
        }) = receiver.try_recv().expect("takeover or stop")
        else {
            panic!("expected movement");
        };
        assert!(app.world().resource::<Controls>().following.is_none());
        if manual {
            let from = Vec3::from_array(eq_client_core::render_position(first.command.position));
            let to = Vec3::from_array(eq_client_core::render_position(next.position));
            let moved = to - from;
            let span = app.world().resource::<Controls>().sample.sent_span;
            assert_eq!(next.mode, MovementMode::Swim);
            assert!(
                (moved.x + swim_speed(6.0) * span).abs() < 0.001,
                "the camera-relative key must take over: {from:?} to {to:?}"
            );
            assert!(moved.y.abs() < 0.001 && moved.z.abs() < 0.001, "{moved:?}");
        } else {
            assert_eq!(next.position, first.command.position);
        }
        assert!(receiver.try_recv().is_err());
    }
}

#[test]
fn water_follow_pauses_for_stun_and_resumes_without_a_jump() {
    let (mut app, receiver) = app();
    app.insert_resource(Collision(Some(liquid_pool(Liquid::Water))));
    follow_to(&mut app, Vec3::new(0.0, -4.0, 0.0), 60.0);
    unfocus(&mut app);
    for (revision, state) in [
        (1, eq_client_core::control::StunState::Stunned),
        (2, eq_client_core::control::StunState::Clear),
    ] {
        app.world_mut().resource_mut::<Controls>().vertical.jump = Some(Instant::now());
        online::testing::news(
            &mut app.world_mut().resource_mut::<online::OnlineState>(),
            [eq_client_core::WorldEvent::ControlAnswer(Admitted {
                session_id: 11,
                event: ControlAnswer::Stun { revision, state },
            })],
        );
        app.update();
        assert!(app.world().resource::<Controls>().following.is_some());
        if revision == 1 {
            assert!(receiver.try_recv().is_err());
        } else {
            let ClientCommand::Step(Stamped {
                command: StepCommand::Move(resumed),
                ..
            }) = receiver.try_recv().expect("follow resumes")
            else {
                panic!("stun recovery must not jump");
            };
            assert_eq!(resumed.mode, MovementMode::Swim);
            let position = Vec3::from_array(eq_client_core::render_position(resumed.position));
            assert!(position.x > 0.0 && (position.y + 4.0).abs() < 0.001);
            assert!(receiver.try_recv().is_err());
        }
    }
}

#[test]
fn water_follow_does_not_resume_on_a_reused_spawn_in_a_new_admission() {
    let (mut app, receiver) = app();
    app.insert_resource(Collision(Some(liquid_pool(Liquid::Water))));
    follow_to(&mut app, Vec3::new(0.0, -4.0, 0.0), 60.0);
    unfocus(&mut app);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(first),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected following movement");
    };
    let first = stamp.on(first);
    accept(&mut app, &first);
    {
        let mut online = app.world_mut().resource_mut::<online::OnlineState>();
        let player = online.world().player().unwrap().clone();
        let friend = online.world().spawn(5).unwrap().state.clone();
        online::testing::admit(&mut online, 12, player);
        online::testing::spawn_entry(&mut online, 5, friend);
    }
    app.world_mut()
        .resource_mut::<Controls>()
        .vertical
        .climb_sent = Some((
        12,
        eq_client_assets::falls::TITANIUM.walk_climb(eq_client_assets::falls::EdgeBody {
            race: 1,
            stand_height: 3.0,
            size: 6.0,
            lifted: true,
        }),
    ));
    app.update();
    assert!(app.world().resource::<Controls>().following.is_none());
    // An ordinary stop may still be due; it must spend no distance
    // toward the unrelated spawn in the new admission.
    for command in receiver.try_iter() {
        let ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(request),
        }) = command
        else {
            panic!("expected only an ordinary stop");
        };
        let request = stamp.on(request);
        assert_eq!(request.stamp.session_id, 12);
        assert_eq!(request.command.position, first.command.position);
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

#[test]
fn a_fresh_placement_between_a_bridge_and_mapped_liquid_can_fall() {
    for liquid in [Liquid::Water, Liquid::Lava] {
        let (mut app, receiver) = stationary_airborne_app();
        let bridge = CollisionWorld::new(flat_surface(0.0))
            .unwrap()
            .with_liquids(Pool { top: -9.0, liquid });
        app.insert_resource(Collision(Some(bridge)));
        let placed = world_position([0.0, -5.0, 0.0], 0.0);
        online::testing::place(
            &mut app.world_mut().resource_mut::<online::OnlineState>(),
            placed,
        );
        app.update();
        let ClientCommand::Step(Stamped {
            command: StepCommand::Move(fall),
            ..
        }) = receiver.try_recv().unwrap()
        else {
            panic!("expected an ordinary fall above {liquid:?}");
        };
        assert_eq!(fall.mode, MovementMode::Fall);
        assert!(fall.position.z < placed.z);
    }
}

#[test]
fn a_water_correction_uses_the_swim_grant_and_a_dry_correction_leaves_it() {
    let (mut app, receiver) = app();
    app.insert_resource(Collision(Some(liquid_pool(Liquid::Water))));
    look_up(&mut app, 1.0);
    let placed = world_position([0.0, -4.0, 0.0], 0.0);
    online::testing::place(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        placed,
    );
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(swim),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected a bounded swim proposal");
    };
    let swim = stamp.on(swim);
    assert_eq!(swim.command.mode, MovementMode::Swim);
    assert!(
        swim.command.position.z > placed.z,
        "the look pitch should raise a forward stroke"
    );
    assert!(swim.command.position.z - placed.z < 0.1);
    assert!(receiver.try_recv().is_err());
    accept(&mut app, &swim);

    let bank = world_position([0.0, 3.0, 0.0], 0.0);
    online::testing::place(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        bank,
    );
    {
        let mut controls = app.world_mut().resource_mut::<Controls>();
        controls.reset(Some(6.0));
        controls.sample.last_accepted = Instant::now()
            .checked_sub(Duration::from_millis(100))
            .unwrap();
    }
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(ordinary),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected ordinary motion after the new placement");
    };
    assert_eq!(ordinary.mode, MovementMode::Forward);
}

/// One stroke from deep water in the default chase view: the distance
/// moved, how much of it rose, and the span it covered.
fn one_stroke(app: &mut App, receiver: &mpsc::Receiver<ClientCommand>) -> (f32, f32, f32) {
    app.insert_resource(Collision(Some(liquid_pool(Liquid::Water))));
    let placed = world_position([0.0, -4.0, 0.0], 0.0);
    online::testing::place(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        placed,
    );
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(swim),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected a swim proposal");
    };
    assert_eq!(swim.mode, MovementMode::Swim);
    let moved = Vec3::from_array(eq_client_core::render_position(swim.position))
        - Vec3::from_array(eq_client_core::render_position(placed));
    let span = app.world().resource::<Controls>().sample.sent_span;
    (moved.length(), moved.y, span)
}

#[test]
fn the_look_keys_steer_a_swimmer_in_the_chase_view_within_the_level_speed() {
    for (pitch, rises) in [
        (0.0_f32, false),
        (std::f32::consts::FRAC_PI_4, true),
        (std::f32::consts::FRAC_PI_2, true),
        (-std::f32::consts::FRAC_PI_4, false),
    ] {
        let (mut app, receiver) = app();
        look_up(&mut app, pitch);
        let (moved, up, span) = one_stroke(&mut app, &receiver);
        let level = swim_speed(6.0) * span;
        // Never past the level stroke's reach on any pitch (6.390).
        assert!(moved <= level + 0.001, "{pitch}: {moved} > {level}");
        assert!((up - level * pitch.sin()).abs() < 0.001, "{pitch}: {up}");
        assert_eq!(up > 0.001, rises, "{pitch}");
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

/// What the program's step gives from rest over `span` for `input`.
fn wet_expected(input: eq_client_core::movement::water::WetInput, span: f32) -> ([f32; 2], f32) {
    let mut velocity = eq_client_core::movement::water::WetVelocity::default();
    velocity.advance(WET_SWIMMER.set, input, span)
}

#[test]
fn the_wet_step_keeps_full_forward_travel_and_adds_the_pitchs_climb() {
    for pitch in [
        0.0_f32,
        std::f32::consts::FRAC_PI_4,
        std::f32::consts::FRAC_PI_2,
        -std::f32::consts::FRAC_PI_4,
    ] {
        let (mut app, receiver) = app();
        app.world_mut().resource_mut::<Controls>().granted.swim = Some(WET_SWIMMER);
        look_up(&mut app, pitch);
        app.insert_resource(Collision(Some(liquid_pool(Liquid::Water))));
        let placed = world_position([0.0, -4.0, 0.0], 0.0);
        online::testing::place(
            &mut app.world_mut().resource_mut::<online::OnlineState>(),
            placed,
        );
        app.update();
        let ClientCommand::Step(Stamped {
            command: StepCommand::Move(swim),
            ..
        }) = receiver.try_recv().unwrap()
        else {
            panic!("expected a swim proposal");
        };
        assert_eq!(swim.mode, MovementMode::Swim);
        let moved = Vec3::from_array(eq_client_core::render_position(swim.position))
            - Vec3::from_array(eq_client_core::render_position(placed));
        let span = app.world().resource::<Controls>().sample.sent_span;
        let ([x, z], y) = wet_expected(
            eq_client_core::movement::water::WetInput {
                horizontal: [0.0, WET_SWIMMER.forward],
                vertical: WET_SWIMMER.forward * pitch.sin(),
                jump: false,
            },
            span,
        );
        let flat = Vec2::new(moved.x, moved.z).length();
        assert!(
            (flat - x.hypot(z)).abs() < 1e-3,
            "{pitch}: {flat} vs {}",
            x.hypot(z)
        );
        assert!((moved.y - y).abs() < 1e-3, "{pitch}: {} vs {y}", moved.y);
        assert_eq!(moved.y > 0.0, pitch > 0.0, "{pitch}");
    }
}

#[test]
fn an_idle_swimmer_sinks_with_no_input() {
    let (mut app, receiver) = app();
    app.world_mut().resource_mut::<Controls>().granted.swim = Some(WET_SWIMMER);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.insert_resource(Collision(Some(liquid_pool(Liquid::Water))));
    let placed = world_position([0.0, -4.0, 0.0], 0.0);
    online::testing::place(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        placed,
    );
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(sink),
        ..
    }) = receiver.try_recv().expect("an idle swimmer's sample")
    else {
        panic!("expected a swim proposal");
    };
    assert_eq!(sink.mode, MovementMode::Swim);
    let moved = Vec3::from_array(eq_client_core::render_position(sink.position))
        - Vec3::from_array(eq_client_core::render_position(placed));
    let span = app.world().resource::<Controls>().sample.sent_span;
    let (_, y) = wet_expected(eq_client_core::movement::water::WetInput::default(), span);
    assert!(y < 0.0 && (moved.y - y).abs() < 1e-4, "{} vs {y}", moved.y);
    assert!(Vec2::new(moved.x, moved.z).length() < 1e-5);
}

/// One production movement sample with residual eastward water velocity
/// and a body facing away from that drift. Only the chosen input is held.
fn wet_drift_sample(
    turn: Option<KeyCode>,
    forward: bool,
    autorun: bool,
    water: bool,
) -> (MovementRequest, f32) {
    let (mut app, receiver) = app();
    crate::keys::testing::bind(
        &mut app,
        Act::Forward,
        crate::keys::Chord::key(KeyCode::KeyR),
    );
    if water {
        app.insert_resource(Collision(Some(liquid_pool(Liquid::Water))));
    }
    let placed = world_position([0.0, if water { -4.0 } else { 3.0 }, 0.0], 64.0);
    online::testing::place(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        placed,
    );
    {
        let mut controls = app.world_mut().resource_mut::<Controls>();
        controls.granted.swim = Some(WET_SWIMMER);
        controls.choices.autorun = autorun;
        controls.water.wet =
            eq_client_core::movement::water::WetVelocity::from_units_per_second([0.0, 6.0], 0.0);
        controls.sample.last_accepted = Instant::now()
            .checked_sub(Duration::from_millis(100))
            .unwrap();
    }
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        if let Some(turn) = turn {
            keys.press(turn);
        }
        if forward {
            keys.press(KeyCode::KeyR);
        }
    }
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(sample),
        ..
    }) = receiver.try_recv().expect("a drift/control proposal")
    else {
        panic!("expected movement");
    };
    assert!(receiver.try_recv().is_err());
    let span = app.world().resource::<Controls>().sample.sent_span;
    (sample, span)
}

#[test]
fn wet_drift_does_not_override_turn_only_facing() {
    for (key, sign) in [(KeyCode::KeyQ, 1.0), (KeyCode::KeyE, -1.0)] {
        let (sample, _) = wet_drift_sample(Some(key), false, false, true);
        assert_eq!(sample.mode, MovementMode::Swim);
        assert_eq!(sample.heading, HeadingUpdate::Rate);
        // The first held turn frame turns at 20 heading units a second.
        assert!((sample.position.heading - (64.0 + sign * 20.0 / 60.0)).abs() < 0.001);
        // Turning does not cancel the previous stroke's displacement.
        assert!(sample.position.x < -0.01);
        assert!(sample.position.y.abs() < 1e-5);
    }
}

#[test]
fn wet_drift_with_no_input_keeps_the_bodys_heading() {
    let (sample, _) = wet_drift_sample(None, false, false, true);
    assert_eq!(sample.mode, MovementMode::Swim);
    assert_eq!(sample.position.heading, 64.0);
    assert!(sample.position.x < -0.01);
}

#[test]
fn wet_drift_keeps_forward_and_autorun_turning() {
    for (forward, autorun) in [(true, false), (false, true)] {
        let (sample, _) = wet_drift_sample(Some(KeyCode::KeyQ), forward, autorun, true);
        assert_eq!(sample.mode, MovementMode::Swim);
        assert!((sample.position.heading - (64.0 + 20.0 / 60.0)).abs() < 0.001);
        assert!(sample.position.x.hypot(sample.position.y) > 0.01);
    }
}

#[test]
fn wet_drift_does_not_change_dry_turn_or_forward_controls() {
    for (forward, autorun) in [(false, false), (true, false), (false, true)] {
        let (sample, span) = wet_drift_sample(Some(KeyCode::KeyQ), forward, autorun, false);
        assert_eq!(sample.mode, MovementMode::Forward);
        assert!((sample.position.heading - (64.0 + 20.0 / 60.0)).abs() < 0.001);
        let distance = sample.position.x.hypot(sample.position.y);
        let expected = if forward || autorun { 6.0 * span } else { 0.0 };
        assert!((distance - expected).abs() < 0.001);
        assert_eq!(sample.position.z, 3.0);
    }
}

#[test]
fn a_swimmer_rising_out_of_the_water_hands_its_velocity_to_a_fall() {
    // The origin sits under the surface and rises fast, looking
    // straight up. The sample stops just past the surface, where the
    // program's next frame finds the origin dry, and the next step is
    // an ordinary fall that carries the wet velocity (read R33).
    let (mut app, receiver) = app();
    app.world_mut().resource_mut::<Controls>().granted.swim = Some(WET_SWIMMER);
    look_up(&mut app, std::f32::consts::FRAC_PI_2);
    app.insert_resource(Collision(Some(liquid_pool(Liquid::Water))));
    let placed = world_position([0.0, -2.0, 0.0], 0.0);
    online::testing::place(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        placed,
    );
    {
        let mut controls = app.world_mut().resource_mut::<Controls>();
        controls.vertical.airborne = Some(AirborneController::default());
        controls.water.wet =
            eq_client_core::movement::water::WetVelocity::from_units_per_second([0.0, 0.0], 30.0);
        controls.sample.last_accepted = Instant::now()
            .checked_sub(Duration::from_millis(100))
            .unwrap();
    }
    app.update();
    let command = past_climb(&receiver).unwrap();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(rise),
        ..
    }) = command
    else {
        panic!("expected the rising stroke, got {command:?}");
    };
    assert_eq!(rise.mode, MovementMode::Swim);
    // The sample's position is the origin; the water's top is at 0.
    assert!(
        rise.position.z > 0.0 && rise.position.z < 0.1,
        "{}",
        rise.position.z
    );
    let controls = app.world().resource::<Controls>();
    let carried = controls
        .vertical
        .airborne
        .as_ref()
        .map(AirborneController::velocity)
        .unwrap();
    assert!(carried > 30.0, "{carried}");
    assert_eq!(
        controls.water.wet.units_per_second(),
        ([0.0, 0.0], 0.0),
        "the wet velocity moved to the fall"
    );
}

#[test]
fn a_chase_views_camera_pitch_and_mouse_look_leave_a_stroke_level() {
    // The chase camera looks down on the player and the mouse look is
    // held, but only the character's pitch steers (read R39 A).
    let (mut app, receiver) = app();
    app.insert_resource(crate::camera::MouseLook {
        held: true,
        ..default()
    });
    let (_, up, _) = one_stroke(&mut app, &receiver);
    assert!(up.abs() < 0.001, "{up}");
}

#[test]
fn a_jump_in_water_strokes_up_for_half_a_second() {
    let (mut app, receiver) = app();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Space);
    let (moved, up, span) = one_stroke(&mut app, &receiver);
    let level = swim_speed(6.0) * span;
    assert!(moved <= level + 0.001, "{moved} > {level}");
    // Forward and up together, half and half.
    assert!(
        (up - level * std::f32::consts::FRAC_1_SQRT_2).abs() < 0.001,
        "{up}"
    );

    let mut controls = Controls::default();
    let start = Instant::now();
    assert!(!controls.water_jump(false, start));
    assert!(controls.water_jump(true, start));
    // A tap strokes for 500 ms after the press.
    assert!(controls.water_jump(false, start + Duration::from_millis(499)));
    assert!(!controls.water_jump(false, start + Duration::from_millis(500)));
    // A held key starts the next.
    assert!(controls.water_jump(true, start + Duration::from_millis(600)));
    assert!(controls.water_jump(true, start + Duration::from_millis(1100)));
}

#[test]
fn jesus_mode_uses_ground_motion_and_respects_corrections_and_admission() {
    let (mut app, receiver) = app();
    let arm = |app: &mut App, session| {
        let mut controls = app.world_mut().resource_mut::<Controls>();
        controls.reset(Some(6.0));
        controls.vertical.airborne = Some(AirborneController::default());
        controls.sample.last_accepted = Instant::now()
            .checked_sub(Duration::from_millis(100))
            .unwrap();
        controls.vertical.climb_sent = Some((
            session,
            eq_client_assets::falls::TITANIUM.walk_climb(eq_client_assets::falls::EdgeBody {
                race: 1,
                stand_height: 3.0,
                size: 6.0,
                lifted: true,
            }),
        ));
    };
    let next_move = |app: &mut App, session| {
        app.update();
        let ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(proposal),
        }) = past_climb(&receiver).unwrap()
        else {
            panic!("expected a movement proposal");
        };
        let proposal = stamp.on(proposal);
        assert_eq!(proposal.stamp.session_id, session);
        proposal
    };
    app.insert_resource(Collision(Some(liquid_pool(
        eq_client_core::movement::Liquid::Water,
    ))));
    arm(&mut app, 11);
    movement_choice(&mut app, Fix::JesusMode, true);
    let walking = next_move(&mut app, 11);
    assert_eq!(walking.command.mode, MovementMode::Forward);
    assert!((walking.command.position.z - 3.0).abs() < 0.001);
    assert!(walking.command.position.x < -0.01);
    assert!(walking.command.position.x.hypot(walking.command.position.y) < 0.61);
    accept(&mut app, &walking);

    movement_choice(&mut app, Fix::JesusMode, false);
    let falling = next_move(&mut app, 11);
    assert_eq!(falling.command.mode, MovementMode::Fall);
    assert!(falling.command.position.z < walking.command.position.z);
    accept(&mut app, &falling);

    movement_choice(&mut app, Fix::JesusMode, true);
    let submerged = world_position([0.0, -4.0, 0.0], 0.0);
    online::testing::place(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        submerged,
    );
    arm(&mut app, 11);
    let swimming = next_move(&mut app, 11);
    assert_eq!(swimming.command.mode, MovementMode::Swim);
    assert!(swimming.command.position.z - submerged.z < 0.1);

    let mut online = app.world_mut().resource_mut::<online::OnlineState>();
    let mut player = online.world().player().unwrap().clone();
    player.position = world_position([0.0, 3.0, 0.0], 0.0);
    online::testing::admit(&mut online, 12, player);
    // The new zone has a floor but no mapped water at the old surface.
    let dry = CollisionWorld::new([[
        [-20.0, -12.0, -20.0],
        [0.0, -12.0, 20.0],
        [20.0, -12.0, -20.0],
    ]])
    .unwrap();
    app.insert_resource(Collision(Some(dry)));
    arm(&mut app, 12);
    let falling = next_move(&mut app, 12);
    assert_eq!(falling.command.mode, MovementMode::Fall);
    assert!(falling.command.position.z < walking.command.position.z);
}

#[test]
fn jesus_mode_moves_over_lava_with_an_ordinary_sample() {
    let (mut app, receiver) = app();
    app.insert_resource(Collision(Some(liquid_pool(
        eq_client_core::movement::Liquid::Lava,
    ))));
    app.world_mut().resource_mut::<Controls>().vertical.airborne =
        Some(AirborneController::default());
    movement_choice(&mut app, Fix::JesusMode, true);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(walking),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected a grounded movement proposal");
    };
    let walking = stamp.on(walking);
    assert_eq!(walking.command.mode, MovementMode::Forward);
    assert!((walking.command.position.z - 3.0).abs() < 0.001);
    assert!(walking.command.position.x < -0.01);
    assert!(walking.command.position.x.hypot(walking.command.position.y) < 0.61);
    assert!(receiver.try_recv().is_err());
    accept(&mut app, &walking);

    movement_choice(&mut app, Fix::JesusMode, false);
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(falling),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected ordinary gravity after disabling the option");
    };
    assert_eq!(falling.mode, MovementMode::Fall);
    assert!(falling.position.z < walking.command.position.z);
}

#[test]
fn jesus_mode_is_inert_where_the_session_withholds_gameplay_departures() {
    let (mut app, receiver) = app();
    {
        let mut state = app.world_mut().resource_mut::<online::OnlineState>();
        let capabilities: Vec<_> = eq_client_core::Capability::ALL
            .into_iter()
            .filter(|capability| *capability != eq_client_core::Capability::GameplayDepartures)
            .collect();
        let mut player = online::testing::player(7);
        player.position = world_position([0.0, 3.0, 0.0], 0.0);
        online::testing::news(
            &mut state,
            [eq_client_core::WorldEvent::Entered {
                capabilities,
                choices: Vec::new(),
                session_id: 12,
                zone: "qeytoqrg".into(),
                player: Box::new(player),
                far_clip: None,
                spell_landing_flag: None,
                zone_id: 0,
            }],
        );
        online::testing::connect(&mut state, true);
    }
    app.insert_resource(Collision(Some(liquid_pool(
        eq_client_core::movement::Liquid::Water,
    ))));
    {
        // The session has heard this body's climb for the new admission,
        // as the fixture arranges for session 11.
        let mut controls = app.world_mut().resource_mut::<Controls>();
        controls.vertical.airborne = Some(AirborneController::default());
        controls.vertical.climb_sent = Some((
            12,
            eq_client_assets::falls::TITANIUM.walk_climb(eq_client_assets::falls::EdgeBody {
                race: 1,
                stand_height: 3.0,
                size: 6.0,
                lifted: true,
            }),
        ));
    }
    movement_choice(&mut app, Fix::JesusMode, true);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(falling),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected ordinary gravity where the departure is withheld");
    };
    let falling = stamp.on(falling);
    assert_eq!(falling.stamp.session_id, 12);
    assert_eq!(falling.command.mode, MovementMode::Fall);
    assert!(falling.command.position.z < 3.0);
}

#[test]
fn strafing_is_perpendicular_to_facing_and_never_borrows_forward_speed() {
    let map = crate::keys::testing::map(&[
        (Act::StrafeLeft, crate::keys::Chord::key(KeyCode::ArrowLeft)),
        (
            Act::StrafeRight,
            crate::keys::Chord::key(KeyCode::ArrowRight),
        ),
    ]);
    for heading in [0.0, 128.0, 256.0, 384.0] {
        let radians = eq_client_core::render_heading(heading);
        let facing = Vec3::new(radians.sin(), 0.0, radians.cos());
        let mut controls = Controls {
            granted: GrantedControls {
                speed: Some(6.0),
                ..Default::default()
            },
            ..default()
        };
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::ArrowRight);
        assert_eq!(
            controls
                .intent_from(&keys, &map, &[], true, (0.0, heading), None)
                .direction,
            Vec3::ZERO
        );
        controls.granted.strafe_speed = Some(3.0);
        let right = controls.intent_from(&keys, &map, &[], true, (0.0, heading), None);
        assert_eq!(right.mode, MovementMode::Strafe(Pace::Run));
        assert!(right.preserve_facing);
        assert_eq!(right.speed, 3.0);
        assert!(right.direction.dot(facing).abs() < 0.0001);
        assert!(right.direction.dot(facing.cross(Vec3::Y)) > 0.999);
        keys.reset_all();
        keys.press(KeyCode::ArrowLeft);
        let left = controls.intent_from(&keys, &map, &[], true, (0.0, heading), None);
        assert!((left.direction + right.direction).length() < 0.0001);
        assert_eq!(
            controls
                .intent_from(&keys, &map, &[], false, (0.0, heading), None)
                .direction,
            Vec3::ZERO
        );
        keys.press(KeyCode::ArrowRight);
        assert_eq!(
            controls
                .intent_from(&keys, &map, &[], true, (0.0, heading), None)
                .direction,
            Vec3::ZERO
        );
    }
}

#[test]
fn a_scripts_held_command_moves_whatever_keys_the_table_gives_it() {
    let controls = Controls {
        granted: GrantedControls {
            speed: Some(6.0),
            ..Default::default()
        },
        ..Controls::default()
    };
    let keys = ButtonInput::<KeyCode>::default();
    let titanium = KeyMap::for_client(InstalledClient::Titanium);
    // The Titanium table gives the camera-relative forward no key, and
    // a script holding it still moves.
    assert_eq!(titanium.keys(Act::CameraForward).count(), 0);
    let held = |scripted: &[Act], focused, heading| {
        controls
            .intent_from(&keys, &titanium, scripted, focused, (0.0, heading), None)
            .direction
    };
    assert!((held(&[Act::CameraForward], true, 0.0).length() - 1.0).abs() < 1e-4);
    // Forward goes the way the player faces.
    let ahead = held(&[Act::Forward], true, 128.0);
    let radians = eq_client_core::render_heading(128.0);
    assert!((ahead - Vec3::new(radians.sin(), 0.0, radians.cos())).length() < 1e-4);
    // Without the keyboard, as without a key, nothing moves.
    assert_eq!(held(&[Act::Forward], false, 128.0), Vec3::ZERO);
    assert_eq!(held(&[], true, 128.0), Vec3::ZERO);
}

#[test]
fn walk_toggle_uses_its_grant_and_is_ignored_while_typing() {
    let (mut app, receiver) = app();
    app.world_mut()
        .resource_mut::<Controls>()
        .granted
        .walk_speed = Some(2.0);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ControlLeft);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyR);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(request),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected walking movement")
    };
    let request = stamp.on(request);
    assert_eq!(request.command.mode, MovementMode::Walk);
    assert!((request.command.position.x.hypot(request.command.position.y) - 0.2).abs() < 0.001);
    accept(&mut app, &request);
    // A server's correction, as after a gm goto, starts motion afresh
    // but leaves the toggle as the player left it (6.363), so the next
    // grant walks again.
    let mut controls = app.world_mut().resource_mut::<Controls>();
    controls.reset(None);
    assert!(controls.choices.walking);
    assert!(controls.granted.walk_speed.is_none());
    controls.grant(
        eq_client_core::world::MotionGrant {
            swim: None,
            diagonal: eq_client_core::DiagonalRates::default(),
            units_per_second: Some(6.0),
            backward_units_per_second: None,
            walk_units_per_second: Some(2.0),
            strafe_units_per_second: None,
            strafe_walk_units_per_second: None,
            swim_backward_units_per_second: None,
            falls: false,
            jump_factor: 1.0,
        },
        eq_client_core::GameDialect::Titanium.root(),
    );
    controls.sample.last_accepted = Instant::now().checked_sub(Duration::from_secs(1)).unwrap();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(request),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected walking movement after the correction")
    };
    assert_eq!(request.mode, MovementMode::Walk);
    let (mut app, _) = self::app();
    app.world_mut()
        .resource_mut::<Controls>()
        .granted
        .walk_speed = Some(2.0);
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ControlLeft);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyR);
    app.update();
    assert!(!app.world().resource::<Controls>().choices.walking);
}

#[test]
fn backing_up_preserves_facing_and_requires_its_own_grant() {
    let (mut app, receiver) = app();
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.reset_all();
    keys.press(KeyCode::ArrowDown);
    app.update();
    assert!(receiver.try_recv().is_err());
    app.world_mut()
        .resource_mut::<Controls>()
        .granted
        .backward_speed = Some(2.0);
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(request),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected backward movement")
    };
    assert_eq!(request.mode, MovementMode::Backward);
    assert!(request.position.heading.abs() < 0.001);
    assert!((request.position.y + 0.2).abs() < 0.001);
    assert!(request.position.x.abs() < 0.001);
    app.world_mut().resource_mut::<Controls>().reset(None);
    assert!(
        app.world()
            .resource::<Controls>()
            .granted
            .backward_speed
            .is_none()
    );
}

#[test]
fn a_sitting_player_stays_put_with_auto_stand_off() {
    let (mut app, receiver) = app();
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [eq_client_core::WorldEvent::Posture {
            spawn_id: 7,
            posture: eq_client_core::PostureState::Sitting,
        }],
    );
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .allow_auto_stand = false;
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.reset_all();
    keys.press(KeyCode::ArrowUp);
    app.update();
    assert!(receiver.try_recv().is_err());
    // On, as by default, the same press moves them (and the session
    // stands them first).
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .allow_auto_stand = true;
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(request),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected movement")
    };
    assert_eq!(request.mode, MovementMode::Forward);
}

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

/// One way a player or a script tries to move, turn or jump.
#[derive(Clone, Copy, Debug)]
enum Attempt {
    Key(KeyCode),
    Script(Act),
    Face(f32),
}

/// What one attempt sends, from standing still on the floor, in this
/// generation and posture.
fn attempt_sends(
    generation: eq_client_core::GameDialect,
    posture: eq_client_core::PostureState,
    attempt: Attempt,
) -> Vec<ClientCommand> {
    let (mut app, receiver) = standing_jump(InstalledClient::Titanium);
    online::testing::generation(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        generation,
    );
    crate::keys::testing::bind(
        &mut app,
        Act::StrafeRight,
        crate::keys::Chord::key(KeyCode::KeyL),
    );
    let mut controls = app.world_mut().resource_mut::<Controls>();
    controls.granted.strafe_speed = Some(4.0);
    controls.granted.backward_speed = Some(2.0);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    report_posture(&mut app, posture);
    app.update();
    let _ = receiver.try_iter().count();
    match attempt {
        Attempt::Key(key) => app
            .world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key),
        Attempt::Script(act) => {
            app.insert_resource(
                crate::script::Script::new(Vec::new()).holding_for_test(vec![act], None),
            );
        }
        Attempt::Face(heading) => {
            let mut time = Time::<()>::default();
            time.advance_by(Duration::from_nanos(16_666_667));
            app.insert_resource(time);
            app.insert_resource(
                crate::script::Script::new(Vec::new()).holding_for_test(Vec::new(), Some(heading)),
            );
        }
    }
    app.update();
    receiver.try_iter().collect()
}

#[test]
fn titanium_holds_a_lying_player_still_against_every_key_and_script() {
    use eq_client_core::{GameDialect, PostureState};
    // Read R19 c: lying, the program neither moves nor turns the player,
    // nor jumps; the keys, a script's held acts and its facing alike.
    for attempt in [
        Attempt::Key(KeyCode::ArrowUp),
        Attempt::Key(KeyCode::ArrowDown),
        Attempt::Key(KeyCode::KeyL),
        Attempt::Key(KeyCode::KeyQ),
        Attempt::Key(KeyCode::KeyE),
        Attempt::Key(KeyCode::Space),
        Attempt::Script(Act::Forward),
        Attempt::Script(Act::TurnLeft),
        Attempt::Face(128.0),
    ] {
        // Standing, each attempt sends something, so the fixture can tell.
        let standing = attempt_sends(GameDialect::Titanium, PostureState::Standing, attempt);
        assert!(!standing.is_empty(), "{attempt:?} standing sent nothing");
        let lying = attempt_sends(GameDialect::Titanium, PostureState::Lying, attempt);
        assert!(lying.is_empty(), "{attempt:?} lying sent {lying:?}");
        let kneeling = attempt_sends(GameDialect::Titanium, PostureState::Bandaging, attempt);
        assert!(
            kneeling.is_empty(),
            "{attempt:?} bandaging sent {kneeling:?}"
        );
    }
}

/// What one attempt sends from a standing Titanium player the session
/// has rooted: granted at no speed.
fn rooted_attempt_sends(attempt: Attempt) -> (Vec<ClientCommand>, eq_client_core::WorldPosition) {
    let (mut app, receiver) = standing_jump(InstalledClient::Titanium);
    let mut controls = app.world_mut().resource_mut::<Controls>();
    controls.granted.speed = Some(30.0);
    controls.grant(
        eq_client_core::world::MotionGrant {
            swim: None,
            units_per_second: Some(0.0),
            backward_units_per_second: None,
            walk_units_per_second: None,
            strafe_units_per_second: None,
            strafe_walk_units_per_second: None,
            swim_backward_units_per_second: None,
            diagonal: DiagonalRates::default(),
            falls: true,
            jump_factor: 1.0,
        },
        eq_client_core::GameDialect::Titanium.root(),
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
    let _ = receiver.try_iter().count();
    let start = app
        .world()
        .resource::<online::OnlineState>()
        .world()
        .player()
        .unwrap()
        .position;
    match attempt {
        Attempt::Key(key) => app
            .world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key),
        Attempt::Script(act) => {
            app.insert_resource(
                crate::script::Script::new(Vec::new()).holding_for_test(vec![act], None),
            );
        }
        Attempt::Face(heading) => {
            let mut time = Time::<()>::default();
            time.advance_by(Duration::from_nanos(16_666_667));
            app.insert_resource(time);
            app.insert_resource(
                crate::script::Script::new(Vec::new()).holding_for_test(Vec::new(), Some(heading)),
            );
        }
    }
    app.update();
    (receiver.try_iter().collect(), start)
}

#[test]
fn a_rooted_player_turns_moves_nowhere_and_does_not_jump() {
    // Read R22: a root zeroes the speed once and blocks nothing else;
    // the turn keys, the mouse and a script's facing still turn the
    // player, and the jump gate refuses (c). Run 2026-11-11 row 3 froze
    // the heading with a turn key held, and `face` failed.
    for attempt in [
        Attempt::Key(KeyCode::KeyQ),
        Attempt::Key(KeyCode::KeyE),
        Attempt::Script(Act::TurnLeft),
        Attempt::Face(128.0),
    ] {
        let (sent, start) = rooted_attempt_sends(attempt);
        let turned = sent.iter().find_map(|command| match command {
            ClientCommand::Step(Stamped {
                command: StepCommand::Move(request),
                ..
            }) => Some(request.position),
            _ => None,
        });
        let turned = turned.unwrap_or_else(|| panic!("{attempt:?} rooted sent {sent:?}"));
        assert_ne!(turned.heading, start.heading, "{attempt:?}");
        assert_eq!((turned.x, turned.y), (start.x, start.y), "{attempt:?}");
    }
    // Forward rooted goes nowhere.
    let (sent, start) = rooted_attempt_sends(Attempt::Key(KeyCode::ArrowUp));
    for command in &sent {
        if let ClientCommand::Step(Stamped {
            command: StepCommand::Move(request),
            ..
        }) = command
        {
            assert_eq!((request.position.x, request.position.y), (start.x, start.y));
        }
    }
    let (sent, _) = rooted_attempt_sends(Attempt::Key(KeyCode::Space));
    assert!(
        !sent.iter().any(|command| matches!(
            command,
            ClientCommand::Posture(Stamped {
                command: PostureCommand::Jump { .. },
                ..
            })
        )),
        "{sent:?}"
    );
}

#[test]
fn a_root_keeps_autorun_on_titanium_and_it_runs_again_on_the_fade() {
    use eq_client_core::GameDialect;
    // Read R22 b: Titanium's root leaves the autorun latch set, so the
    // player runs again by themselves when it ends; run 2026-11-11 row
    // 3 stayed put. The Mac-era program is unread and drops it.
    let grant = |speed| eq_client_core::world::MotionGrant {
        swim: None,
        diagonal: eq_client_core::DiagonalRates::default(),
        units_per_second: Some(speed),
        backward_units_per_second: None,
        walk_units_per_second: None,
        strafe_units_per_second: None,
        strafe_walk_units_per_second: None,
        swim_backward_units_per_second: None,
        falls: true,
        jump_factor: 1.0,
    };
    let now = Instant::now();
    let mut controls = Controls {
        granted: GrantedControls {
            speed: Some(30.0),
            ..Default::default()
        },
        choices: ChoiceControls {
            autorun: true,
            ..Default::default()
        },
        sample: SampleControls {
            moving: true,
            pending: Some(Pending {
                session_id: 11,
                created: now,
                kind: PendingKind::Move,
            }),
            ..Default::default()
        },
        vertical: VerticalControls {
            crouch: Some(Crouch::Over),
            ..Default::default()
        },
        display: DisplayControls {
            visual: Some(VisualMotion {
                from: crate::motion::Drawn::IDENTITY,
                to: crate::motion::Drawn::from_xyz(1.0, 0.0, 0.0),
                elapsed: 0.0,
                duration: 0.1,
                follow_heading: false,
                pose: None,
                queue: std::collections::VecDeque::new(),
                translation: None,
                settling: Vec::new(),
            }),
            ..Default::default()
        },
        ..Default::default()
    };
    controls.grant(grant(0.0), GameDialect::Titanium.root());
    assert!(controls.choices.autorun);
    assert_eq!(controls.granted.speed, Some(0.0));
    assert_eq!(
        controls.vertical.crouch,
        Some(Crouch::Over),
        "held intent stays"
    );
    // The sample under way still plays to where it was sent (run
    // 2026-11-11 finding 3: the withdrawal left the model one sample
    // behind the position sent).
    assert!(controls.sample.pending.is_some());
    assert!(
        controls
            .display
            .visual
            .as_ref()
            .is_some_and(|visual| (visual.to.translation.x - 1.0).abs() < f32::EPSILON)
    );
    controls.grant(grant(30.0), GameDialect::Titanium.root());
    assert!(controls.choices.autorun, "the fade runs again with no key");
    assert_eq!(
        controls.granted.speed,
        Some(0.0),
        "the sample under way stays rooted"
    );
    sent_after(&mut controls);
    assert_eq!(controls.granted.speed, Some(30.0), "the next sample runs");
    assert!(controls.choices.autorun);
    let mut mac = Controls {
        granted: GrantedControls {
            speed: Some(30.0),
            ..Default::default()
        },
        choices: ChoiceControls {
            autorun: true,
            ..Default::default()
        },
        ..Default::default()
    };
    mac.grant(grant(0.0), GameDialect::EqMac.root());
    assert!(!mac.choices.autorun);
    mac.grant(grant(30.0), GameDialect::EqMac.root());
    assert!(!mac.choices.autorun);
}

#[test]
fn the_mac_era_client_still_moves_a_lying_player() {
    use eq_client_core::{GameDialect, PostureState};
    // The Mac-era program holds no lying player still (LyingRules), so
    // this is unchanged there.
    for attempt in [Attempt::Key(KeyCode::ArrowUp), Attempt::Key(KeyCode::KeyQ)] {
        let sent = attempt_sends(GameDialect::EqMac, PostureState::Lying, attempt);
        assert!(
            sent.iter().any(|command| matches!(
                command,
                ClientCommand::Step(Stamped {
                    command: StepCommand::Move(_),
                    ..
                })
            )),
            "{attempt:?} sent {sent:?}"
        );
    }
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
fn autorun_pressed_while_sitting_neither_stands_nor_runs_them() {
    use eq_client_core::PostureState;
    let (mut app, receiver) = app();
    report_posture(&mut app, PostureState::Sitting);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
    let _ = receiver.try_iter().count();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::NumLock);
    app.update();
    assert!(receiver.try_recv().is_err(), "the press sends nothing");
    assert!(!app.world().resource::<Controls>().choices.autorun);
    let posture = {
        let world = app.world().resource::<online::OnlineState>().world();
        world.posture(world.player().unwrap().spawn_id)
    };
    assert_eq!(posture, Some(PostureState::Sitting));
    // Once they stand, nothing runs.
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    report_posture(&mut app, PostureState::Standing);
    app.update();
    app.update();
    assert!(receiver.try_recv().is_err(), "nothing runs after the stand");
    assert!(!app.world().resource::<Controls>().choices.autorun);
}

#[test]
fn autorun_pressed_while_ducked_runs_them_ducked_on_both_generations() {
    use eq_client_core::{GameDialect, PostureState};
    // Read R23: nothing stands a ducking player to move, and the autorun
    // key is gated only on can-act (R19c). Mac also stays ducked
    // (0x53f337, read 2026-11-24).
    for (generation, runs) in [(GameDialect::Titanium, true), (GameDialect::EqMac, true)] {
        let (mut app, receiver) = app();
        online::testing::generation(
            &mut app.world_mut().resource_mut::<online::OnlineState>(),
            generation,
        );
        report_posture(&mut app, PostureState::Ducking);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.update();
        let _ = receiver.try_iter().count();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::NumLock);
        app.update();
        assert_eq!(
            app.world().resource::<Controls>().choices.autorun,
            runs,
            "{generation:?}"
        );
        let sent: Vec<_> = receiver.try_iter().collect();
        assert!(
            !sent.iter().any(|command| matches!(
                command,
                ClientCommand::Posture(Stamped {
                    command: PostureCommand::Set { .. },
                    ..
                })
            )),
            "{generation:?} sent {sent:?}"
        );
        if !runs {
            assert!(sent.is_empty(), "{generation:?} sent {sent:?}");
            continue;
        }
        let Some(ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(running),
        })) = sent.first()
        else {
            panic!("expected autorun to run ducked: {sent:?}");
        };
        let running = stamp.on(running.clone());
        assert_eq!(running.command.mode, MovementMode::Forward);
        accept(&mut app, &running);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.update();
        assert!(app.world().resource::<Controls>().choices.autorun);
        // The stand a ducked jump sends first is a posture change, so it
        // ends autorun (R19).
        report_posture(&mut app, PostureState::Standing);
        app.update();
        assert!(!app.world().resource::<Controls>().choices.autorun);
    }
}

#[test]
fn any_posture_change_ends_autorun() {
    use eq_client_core::PostureState;
    // Read R19 (0x483556): every change, the player's own or one the
    // server makes, turns it off.
    for posture in [
        PostureState::Sitting,
        PostureState::Ducking,
        PostureState::Lying,
    ] {
        let (mut app, receiver) = app();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut().resource_mut::<Controls>().choices.autorun = true;
        app.update();
        let ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(running),
        }) = receiver.try_recv().unwrap()
        else {
            panic!("expected autorun to run");
        };
        let running = stamp.on(running);
        accept(&mut app, &running);
        report_posture(&mut app, posture);
        app.update();
        assert!(
            !app.world().resource::<Controls>().choices.autorun,
            "{posture:?} left autorun on"
        );
    }
}

#[test]
fn the_standing_reported_at_zone_entry_is_no_posture_change() {
    use eq_client_core::PostureState;
    let (mut app, receiver) = app();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.world_mut().resource_mut::<Controls>().choices.autorun = true;
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(running),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected autorun to run");
    };
    let running = stamp.on(running);
    accept(&mut app, &running);
    assert_eq!(app.world().resource::<Controls>().choices.posture, None);
    // The session's report of the player standing at entry (R24).
    report_posture(&mut app, PostureState::Standing);
    app.update();
    assert!(app.world().resource::<Controls>().choices.autorun);
    let sent: Vec<_> = receiver.try_iter().collect();
    assert!(
        sent.iter().all(|command| matches!(
            command,
            ClientCommand::Step(Stamped {
                command: StepCommand::Move(_),
                ..
            })
        )),
        "{sent:?}"
    );
    // A change from that known standing still ends it (R19).
    report_posture(&mut app, PostureState::Sitting);
    app.update();
    assert!(!app.world().resource::<Controls>().choices.autorun);
}

#[test]
fn an_entry_stand_that_changed_the_posture_ends_autorun() {
    use eq_client_core::PostureState;
    let (mut app, receiver) = app();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.world_mut().resource_mut::<Controls>().choices.autorun = true;
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(running),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected autorun to run");
    };
    let running = stamp.on(running);
    accept(&mut app, &running);
    assert_eq!(app.world().resource::<Controls>().choices.posture, None);
    // The record seated the player; the program's stand at entry
    // changes that (R24), and the session reports both.
    report_posture(&mut app, PostureState::Sitting);
    report_posture(&mut app, PostureState::Standing);
    app.update();
    assert!(!app.world().resource::<Controls>().choices.autorun);
}

#[test]
fn a_latch_set_while_lying_moves_nothing_and_ends_with_the_stand() {
    use eq_client_core::PostureState;
    let (mut app, receiver) = app();
    report_posture(&mut app, PostureState::Lying);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
    let _ = receiver.try_iter().count();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::NumLock);
    app.update();
    // Read R19 c: the latch may be set, and moves nothing.
    assert!(app.world().resource::<Controls>().choices.autorun);
    assert!(receiver.try_recv().is_err());
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
    assert!(receiver.try_recv().is_err());
    report_posture(&mut app, PostureState::Standing);
    app.update();
    app.update();
    assert!(!app.world().resource::<Controls>().choices.autorun);
    assert!(receiver.try_recv().is_err(), "nothing runs after the stand");
}

#[test]
fn a_ducked_strafe_is_halved_once() {
    // The Titanium speeds read (the R5 audit's S1). On Titanium the
    // session's ducked grant carries the halving (read R23), so the
    // strafe speed it grants goes as it is on both generations. The
    // network already supplies their ducked bounds; don't halve twice.
    use eq_client_core::{GameDialect, PostureState};
    for (generation, posture, moved) in [
        (GameDialect::Titanium, PostureState::Standing, 0.4),
        (GameDialect::Titanium, PostureState::Ducking, 0.4),
        (GameDialect::EqMac, PostureState::Standing, 0.4),
        (GameDialect::EqMac, PostureState::Ducking, 0.4),
    ] {
        let (mut app, receiver) = app();
        online::testing::generation(
            &mut app.world_mut().resource_mut::<online::OnlineState>(),
            generation,
        );
        crate::keys::testing::bind(
            &mut app,
            Act::StrafeRight,
            crate::keys::Chord::key(KeyCode::KeyL),
        );
        app.world_mut()
            .resource_mut::<Controls>()
            .granted
            .strafe_speed = Some(4.0);
        crate::online::testing::news(
            &mut app.world_mut().resource_mut::<online::OnlineState>(),
            [eq_client_core::WorldEvent::Posture {
                spawn_id: 7,
                posture,
            }],
        );
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::KeyL);
        app.update();
        let ClientCommand::Step(Stamped {
            command: StepCommand::Move(request),
            ..
        }) = receiver.try_recv().unwrap()
        else {
            panic!("expected a strafe")
        };
        assert_eq!(request.mode, MovementMode::Strafe(Pace::Run));
        let across = request.position.x.hypot(request.position.y);
        assert!(
            (across - moved).abs() < 0.001,
            "{generation:?} {posture:?}: {across}"
        );
    }
}

#[test]
fn a_ducked_strafe_takes_the_granted_rate_running_and_walking() {
    // Read R28: on Titanium a ducked strafe goes on the selected base,
    // halved in the session's grant, so the client takes the grant's
    // running strafe running and its walking strafe walking, as standing.
    use eq_client_core::{GameDialect, PostureState};
    for (walking, moved, pace) in [(false, 0.4, Pace::Run), (true, 0.2, Pace::Walk)] {
        let (mut app, receiver) = app();
        online::testing::generation(
            &mut app.world_mut().resource_mut::<online::OnlineState>(),
            GameDialect::Titanium,
        );
        crate::keys::testing::bind(
            &mut app,
            Act::StrafeRight,
            crate::keys::Chord::key(KeyCode::KeyL),
        );
        {
            let mut controls = app.world_mut().resource_mut::<Controls>();
            controls.granted.strafe_speed = Some(4.0);
            controls.granted.strafe_walk_speed = Some(2.0);
            controls.choices.walking = walking;
        }
        crate::online::testing::news(
            &mut app.world_mut().resource_mut::<online::OnlineState>(),
            [eq_client_core::WorldEvent::Posture {
                spawn_id: 7,
                posture: PostureState::Ducking,
            }],
        );
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::KeyL);
        app.update();
        let ClientCommand::Step(Stamped {
            command: StepCommand::Move(request),
            ..
        }) = receiver.try_recv().unwrap()
        else {
            panic!("expected a strafe, with no stand before it")
        };
        assert_eq!(request.mode, MovementMode::Strafe(pace));
        let across = request.position.x.hypot(request.position.y);
        assert!(
            (across - moved).abs() < 0.001,
            "walking {walking}: {across}"
        );
    }
}

#[test]
fn turning_in_place_changes_heading_without_displacing_the_player() {
    let (mut app, receiver) = app();
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.reset_all();
    keys.press(KeyCode::KeyE);
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(request),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected turn")
    };
    assert_eq!(request.heading, HeadingUpdate::Rate);
    // The turn ramp's first step: 20 units a second for a frame.
    assert!((request.position.heading - (512.0 - 20.0 / 60.0)).abs() < 0.001);
    assert!(request.position.x.abs() < 0.001 && request.position.y.abs() < 0.001);
    assert!((turn_toward(508.0, 4.0, 3.0) - 511.0).abs() < 0.001);
    assert!((turn_toward(4.0, 508.0, 3.0) - 1.0).abs() < 0.001);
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
fn camera_relative_keys_show_their_way_at_once_while_the_heading_sent_turns() {
    // The player faces heading 0 and the camera looks along 384. Each
    // camera-relative key shows the player facing its way from the first
    // sample, however far that is, while the heading sent turns toward it
    // at the turn keys' rate: 24 units in a first sample's tenth of a
    // second. The character-relative forward arrow keeps the facing.
    for (key, way, sent) in [
        (KeyCode::KeyW, 384.0, 488.0),
        (KeyCode::KeyS, 128.0, 24.0),
        (KeyCode::KeyA, 0.0, 0.0),
        (KeyCode::KeyD, 256.0, 488.0),
        (KeyCode::ArrowUp, 0.0, 0.0),
    ] {
        let (mut app, receiver) = app();
        let world = app.world_mut();
        let mut players = world.query_filtered::<&mut Transform, With<Player>>();
        players.single_mut(world).unwrap().rotation = turned_to(0.0);
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(key);
        app.update();
        let ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(request),
        }) = receiver.try_recv().unwrap()
        else {
            panic!("expected movement for {key:?}")
        };
        let request = stamp.on(request);
        let heading = request.command.position.heading;
        assert!(arc(sent, heading).abs() < 0.001, "{key:?} sent {heading}");
        let moved = Vec3::new(request.command.position.x, request.command.position.y, 0.0);
        assert!(moved.length() > 0.1, "{key:?} did not move");
        accept(&mut app, &request);
        let visual = app
            .world()
            .resource::<Controls>()
            .display
            .visual
            .as_ref()
            .unwrap();
        assert!(
            visual.from.rotation.angle_between(turned_to(way)) < 0.001,
            "{key:?} showed {}",
            visual.from.rotation
        );
    }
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

#[test]
fn remapped_turn_keys_respect_strafe_grants_focus_and_semantic_actions() {
    let map = crate::keys::testing::map(&[
        (Act::TurnLeft, crate::keys::Chord::key(KeyCode::KeyA)),
        (Act::StrafeRight, crate::keys::Chord::key(KeyCode::KeyE)),
    ]);
    let mut keys = ButtonInput::default();
    keys.press(KeyCode::KeyA);
    let looking = MouseLook {
        held: true,
        left: false,
    };
    let both = MouseLook {
        held: true,
        left: true,
    };
    let mut controls = Controls {
        granted: GrantedControls {
            speed: Some(6.0),
            ..Default::default()
        },
        ..default()
    };
    let intent =
        |controls: &Controls, keys: &ButtonInput<KeyCode>, scripted: &[Act], focused, look| {
            controls.intent_from(keys, &map, scripted, focused, (0.0, 0.0), Some(look))
        };

    let no_grant = intent(&controls, &keys, &[], true, &looking);
    assert_eq!(no_grant.direction, Vec3::ZERO);
    assert!(no_grant.turn.abs() < f32::EPSILON);
    controls.granted.strafe_speed = Some(3.0);
    let unfocused = intent(&controls, &keys, &[], false, &looking);
    assert_eq!(unfocused.direction, Vec3::ZERO);
    assert!(unfocused.turn.abs() < f32::EPSILON);
    controls.choices.stunned = true;
    let stunned = intent(&controls, &keys, &[], true, &looking);
    assert_eq!(stunned.direction, Vec3::ZERO);
    assert!(stunned.turn.abs() < f32::EPSILON);
    controls.choices.stunned = false;

    let forward = intent(&controls, &keys, &[], true, &both);
    assert_eq!(forward.mode, MovementMode::Forward);
    assert!(forward.direction.abs_diff_eq(Vec3::NEG_Z, 0.001));
    assert!(forward.turn.abs() < f32::EPSILON);
    keys.press(KeyCode::ArrowUp);
    let forward = intent(&controls, &keys, &[], true, &looking);
    let heading = eq_client_core::render_heading(0.0);
    assert_eq!(forward.mode, MovementMode::Forward);
    assert!(
        forward
            .direction
            .abs_diff_eq(Vec3::new(heading.sin(), 0.0, heading.cos()), 0.001)
    );
    assert!(forward.turn.abs() < f32::EPSILON);
    let turns = intent(
        &controls,
        &ButtonInput::default(),
        &[Act::TurnLeft],
        true,
        &looking,
    );
    assert_eq!(turns.direction, Vec3::ZERO);
    assert!((turns.turn - 1.0).abs() < f32::EPSILON);

    keys.reset_all();
    keys.press(KeyCode::KeyE);
    let explicit = intent(&controls, &keys, &[], true, &looking);
    assert_eq!(explicit.mode, MovementMode::Strafe(Pace::Run));
    assert!((explicit.speed - 3.0).abs() < f32::EPSILON);
    assert!(explicit.turn.abs() < f32::EPSILON);
}

#[test]
fn grounded_mouse_look_diagonals_keep_both_components_and_release_independently() {
    for (key, along, advance, walking) in [
        (KeyCode::KeyW, DiagonalAlong::Run, 0.6, false),
        (KeyCode::KeyW, DiagonalAlong::Walk, 0.4, true),
        (
            KeyCode::KeyS,
            DiagonalAlong::Backward { walking: false },
            -0.2,
            false,
        ),
        (
            KeyCode::KeyS,
            DiagonalAlong::Backward { walking: true },
            -0.2,
            true,
        ),
    ] {
        for (turn, side_key, side, sign) in [
            (Act::TurnLeft, KeyCode::KeyA, StrafeSide::Left, 1.0),
            (Act::TurnRight, KeyCode::KeyD, StrafeSide::Right, -1.0),
        ] {
            let (mut app, receiver) = app();
            for (act, key) in [
                (Act::Forward, KeyCode::KeyW),
                (Act::Back, KeyCode::KeyS),
                (turn, side_key),
            ] {
                crate::keys::testing::bind(&mut app, act, crate::keys::Chord::key(key));
            }
            app.insert_resource(MouseLook {
                held: true,
                left: false,
            });
            let mut controls = app.world_mut().resource_mut::<Controls>();
            controls.granted.backward_speed = Some(2.0);
            controls.granted.walk_speed = Some(4.0);
            // A combined movement has its own lateral allowance.
            controls.granted.strafe_speed = Some(5.0);
            controls.granted.diagonal_rates = DiagonalRates {
                run: Some(3.0),
                walk: Some(1.5),
            };
            controls.choices.walking = walking;
            let mut keyboard = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keyboard.reset_all();
            keyboard.press(key);
            keyboard.press(side_key);

            app.update();
            let ClientCommand::Step(Stamped {
                stamp,
                command: StepCommand::Move(combined),
            }) = receiver.try_recv().unwrap()
            else {
                panic!("expected a diagonal sample")
            };
            let combined = stamp.on(combined);
            assert_eq!(
                combined.command.mode,
                MovementMode::GroundedDiagonal(GroundedDiagonal { along, side })
            );
            let lateral = if walking { 0.15 } else { 0.3 };
            assert!((combined.command.position.x - sign * lateral).abs() < 0.001);
            assert!((combined.command.position.y - advance).abs() < 0.001);
            assert!(combined.command.position.heading.abs() < 0.001);
            accept(&mut app, &combined);

            let mut keyboard = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keyboard.clear();
            keyboard.release(side_key);
            app.update();
            let ClientCommand::Step(Stamped {
                stamp,
                command: StepCommand::Move(straight),
            }) = receiver.try_recv().unwrap()
            else {
                panic!("expected the remaining longitudinal sample")
            };
            let straight = stamp.on(straight);
            assert!((straight.command.position.x - combined.command.position.x).abs() < 0.001);
            assert!((straight.command.position.y - combined.command.position.y) * advance > 0.0);
            accept(&mut app, &straight);

            let mut keyboard = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keyboard.clear();
            keyboard.release(key);
            app.update();
            let ClientCommand::Step(Stamped {
                stamp,
                command: StepCommand::Move(stop),
            }) = receiver.try_recv().unwrap()
            else {
                panic!("expected the ordinary stop sample")
            };
            let stop = stamp.on(stop);
            assert_eq!(stop.command.position, straight.command.position);
            accept(&mut app, &stop);
            app.update();
            assert!(receiver.try_recv().is_err());
        }
    }
}

#[test]
fn a_diagonal_trial_that_leaves_support_uses_the_ordinary_ledge_path() {
    let (mut app, receiver) = app();
    let edge = CollisionWorld::new([
        [[-20.0, 0.0, -20.0], [0.0, 0.0, 20.0], [0.0, 0.0, -20.0]],
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [0.0, 0.0, 20.0]],
    ])
    .unwrap();
    app.insert_resource(Collision(Some(edge)))
        .insert_resource(MouseLook {
            held: true,
            left: false,
        });
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [eq_client_core::WorldEvent::MotionAnswer(Admitted {
            session_id: 11,
            event: MotionAnswer::Sent {
                created: Instant::now(),
                position: world_position([-0.05, 3.0, 0.0], 0.0),
                refused: None,
            },
        })],
    );
    let mut controls = app.world_mut().resource_mut::<Controls>();
    controls.vertical.airborne = Some(AirborneController::default());
    controls.granted.diagonal_rates = DiagonalRates {
        run: Some(3.0),
        walk: None,
    };
    crate::keys::testing::bind(
        &mut app,
        Act::Forward,
        crate::keys::Chord::key(KeyCode::KeyW),
    );
    crate::keys::testing::bind(
        &mut app,
        Act::TurnRight,
        crate::keys::Chord::key(KeyCode::KeyD),
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyD);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(crossing),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected the ordinary ledge proposal");
    };
    let crossing = stamp.on(crossing);
    assert!(!matches!(
        crossing.command.mode,
        MovementMode::GroundedDiagonal(_)
    ));
    assert!(crossing.command.position.x.abs() < 0.001);
    accept(&mut app, &crossing);
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(falling),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected the ordinary fall");
    };
    assert_eq!(falling.mode, MovementMode::Fall);
    assert!(falling.position.x.abs() < 0.001);
}

#[test]
fn diagonal_intent_keeps_axis_cancellation_and_mouse_forward_heading() {
    let map = crate::keys::testing::map(&[
        (Act::Forward, crate::keys::Chord::key(KeyCode::KeyW)),
        (Act::Back, crate::keys::Chord::key(KeyCode::KeyS)),
        (Act::StrafeLeft, crate::keys::Chord::key(KeyCode::KeyQ)),
        (Act::StrafeRight, crate::keys::Chord::key(KeyCode::KeyE)),
    ]);
    let mut controls = Controls {
        granted: GrantedControls {
            speed: Some(6.0),
            backward_speed: Some(2.0),
            strafe_speed: Some(5.0),
            diagonal_rates: DiagonalRates {
                run: Some(3.0),
                walk: None,
            },
            ..Default::default()
        },
        ..default()
    };
    let mut keys = ButtonInput::default();
    keys.press(KeyCode::KeyW);
    keys.press(KeyCode::KeyQ);
    keys.press(KeyCode::KeyE);
    let only_forward = controls.intent_from(&keys, &map, &[], true, (0.0, 0.0), None);
    assert!(only_forward.diagonal.is_none());
    assert_eq!(only_forward.mode, MovementMode::Forward);
    keys.clear();
    keys.release(KeyCode::KeyQ);
    keys.press(KeyCode::KeyS);
    let only_side = controls.intent_from(&keys, &map, &[], true, (0.0, 0.0), None);
    assert!(only_side.diagonal.is_none());
    assert_eq!(only_side.mode, MovementMode::Strafe(Pace::Run));

    keys.reset_all();
    keys.press(KeyCode::KeyE);
    controls.choices.autorun = true;
    controls.choices.movement_options.run_speed_multiplier =
        RunSpeedMultiplier::from_percent(120).unwrap();
    let autorun = controls.intent_from(&keys, &map, &[], true, (0.0, 0.0), None);
    let diagonal = autorun.diagonal.expect("forward and lateral movement");
    assert!((diagonal.longitudinal - 7.2).abs() < 0.001);
    assert!((diagonal.lateral - 3.0).abs() < 0.001);
    controls.choices.autorun = false;
    let both = MouseLook {
        held: true,
        left: true,
    };
    let yaw = eq_client_core::render_heading(0.0) + std::f32::consts::PI;
    let mouse_forward = controls.intent_from(&keys, &map, &[], true, (yaw, 0.0), Some(&both));
    assert!(mouse_forward.diagonal.is_some());
    let mismatched = controls.intent_from(&keys, &map, &[], true, (0.0, 0.0), Some(&both));
    assert!(mismatched.diagonal.is_none());
    let turn = controls.intent_from(
        &keys,
        &map,
        &[Act::TurnLeft, Act::Forward],
        true,
        (yaw, 0.0),
        None,
    );
    assert!(turn.diagonal.is_none());
    controls.granted.diagonal_rates = DiagonalRates::default();
    let ungranted = controls.intent_from(&keys, &map, &[Act::Forward], true, (yaw, 0.0), None);
    assert!(ungranted.diagonal.is_none());
    assert_eq!(ungranted.mode, MovementMode::Forward);
}

#[test]
fn the_left_button_while_looking_around_runs_the_way_the_camera_faces() {
    // The camera looks along 384; with no key held, the left button
    // alone moves nothing, and held while the right button looks
    // around (the look takes it, `MouseLook::left`) it runs that way,
    // as W does.
    for (looking, left, moves) in [
        (false, true, false),
        (true, false, false),
        (true, true, true),
    ] {
        let (mut app, receiver) = app();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.insert_resource(crate::camera::MouseLook {
            held: looking,
            left: looking && left,
        });
        app.update();
        let sent = receiver.try_recv().ok();
        assert_eq!(sent.is_some(), moves, "looking {looking}, left {left}");
        if let Some(ClientCommand::Step(Stamped {
            command: StepCommand::Move(request),
            ..
        })) = sent
        {
            assert_eq!(request.mode, MovementMode::Forward);
            assert!(request.position.x < -0.1, "{:?}", request.position);
            assert!(request.position.y.abs() < 0.01, "{:?}", request.position);
        }
    }
}

fn mouse_look_app() -> (App, mpsc::Receiver<ClientCommand>, Entity, Entity) {
    let (mut app, receiver) = fixture();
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
fn idle_right_press_over_ui_or_without_focus_owns_no_facing() {
    for over_ui in [true, false] {
        let (mut app, receiver, camera, player) = mouse_look_app();
        app.world_mut().get_mut::<OrbitCamera>(camera).unwrap().yaw = 0.83;
        if over_ui {
            app.world_mut()
                .resource_mut::<crate::chat::ChatState>()
                .hovered = true;
        } else {
            let world = app.world_mut();
            world
                .query_filtered::<&mut Window, With<bevy::window::PrimaryWindow>>()
                .single_mut(world)
                .unwrap()
                .focused = false;
        }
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

#[test]
fn blur_and_authoritative_placement_drop_unsent_mouse_heading() {
    for corrected in [false, true] {
        let (mut app, receiver, camera, player) = mouse_look_app();
        crate::camera::testing::button(&mut app, MouseButton::Right, true);
        app.world_mut()
            .resource_mut::<Controls>()
            .sample
            .last_accepted = Instant::now();
        mouse_drag(&mut app, 80.0, 0.0);
        app.update();
        assert!(receiver.try_recv().is_err());
        let shown = app.world().get::<Transform>(player).unwrap().rotation;
        assert!(shown.angle_between(turned_to(0.0)) > 0.1);
        let expected = if corrected {
            let world = app.world_mut();
            crate::online::testing::place(
                &mut world.resource_mut::<online::OnlineState>(),
                world_position([0.0, 3.0, 0.0], 64.0),
            );
            world.resource_mut::<Controls>().reset(None);
            64.0
        } else {
            let world = app.world_mut();
            world
                .query::<&mut Window>()
                .single_mut(world)
                .unwrap()
                .focused = false;
            0.0
        };
        app.update();
        assert!(receiver.try_recv().is_err());
        assert_attached_heading(&app, camera, player, expected);
        if corrected {
            app.world_mut().resource_mut::<Controls>().granted.speed = Some(6.0);
            app.update();
            assert!(
                receiver.try_recv().is_err(),
                "restoring a grant cannot revive the old press"
            );
            assert_attached_heading(&app, camera, player, expected);
        }
    }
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
        let window = app
            .world_mut()
            .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        if let Some(button) = release {
            crate::camera::testing::button(&mut app, button, false);
        } else {
            app.world_mut().get_mut::<Window>(window).unwrap().focused = false;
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
        app.world_mut().get_mut::<Window>(window).unwrap().focused = true;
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
    // Plain ground under the endpoint means this sample leaves the boat.
    app.insert_resource(Collision(Some(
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
    )));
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
#[allow(
    clippy::too_many_lines,
    reason = "two samples of one jump on a moving, turning boat"
)]
fn a_jump_on_a_moving_boat_stays_linked_and_gains_only_the_boats_motion() {
    use eq_client_core::movement::{
        CollisionInstance, CollisionMesh, carrier_local, carrier_world,
    };
    use eq_client_core::{GameDialect, SpawnKind, SpawnState, WorldEvent, WorldPosition};
    // The program's floor sweep links the first carrier below on every
    // move step, so a body in the air over the deck is carried with it
    // (read R49-27 (d), 6.611). The boat moves 5 and turns 8 between
    // samples; the jump goes straight up.
    let (mut app, receiver) = stationary_airborne_app();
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
    let boat = SpawnState {
        body_type: None,
        spawn_id: 8,
        race: 72,
        kind: SpawnKind::Npc,
        position: WorldPosition::default(),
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
    };
    let mut carriers = eq_client_core::movement::Carriers::default();
    let spawned = carriers.observe(
        &WorldEvent::Spawns(vec![boat]),
        GameDialect::Titanium,
        start,
    );
    let deck = std::sync::Arc::new(
        CollisionMesh::new([
            [
                [-200.0, 0.0, -200.0],
                [200.0, 0.0, 200.0],
                [200.0, 0.0, -200.0],
            ],
            [
                [-200.0, 0.0, -200.0],
                [-200.0, 0.0, 200.0],
                [200.0, 0.0, 200.0],
            ],
        ])
        .unwrap(),
    );
    let water_floor = [
        [
            [-2000.0, -30.0, -2000.0],
            [2000.0, -30.0, 2000.0],
            [2000.0, -30.0, -2000.0],
        ],
        [
            [-2000.0, -30.0, -2000.0],
            [-2000.0, -30.0, 2000.0],
            [2000.0, -30.0, 2000.0],
        ],
    ];
    // The boat reaches `pose`, and its collision is placed there.
    let sail = |app: &mut App, carriers: &mut eq_client_core::movement::Carriers, pose| {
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
            [WorldEvent::Carriers(moved)],
        );
        let mut world = CollisionWorld::new(water_floor).unwrap();
        world.set_spawn_instances(vec![(
            8,
            CollisionInstance::new(
                std::sync::Arc::clone(&deck),
                Vec3::from_array(eq_client_core::render_position(pose)),
                Quat::from_rotation_y(eq_client_core::static_yaw(pose.heading)),
            )
            .unwrap(),
        )]);
        app.insert_resource(Collision(Some(world)));
    };
    online::testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [WorldEvent::Carriers(spawned)],
    );
    let local = carrier_local(WorldPosition::default(), origin);
    {
        let mut controls = app.world_mut().resource_mut::<Controls>();
        controls.carrier.boat = Some(boats::Riding {
            sample: carriers.latest(8).unwrap().sample(),
            pose: WorldPosition::default(),
            position: origin,
        });
        controls.sample.last_sent = Some(start);
        controls.sample.last_accepted = start;
        // The standing jump's crouch is over, so it goes at once.
        controls.vertical.jump = Some(Instant::now());
        controls.vertical.crouch = Some(Crouch::Over);
    }
    let mut pose = WorldPosition::default();
    let mut previous = origin;
    for step in 1..=2 {
        pose = WorldPosition {
            x: pose.x + 5.0,
            heading: pose.heading + 8.0,
            ..pose
        };
        sail(&mut app, &mut carriers, pose);
        app.update();
        let request = std::iter::from_fn(|| past_climb(&receiver).ok())
            .find_map(|command| match command {
                ClientCommand::Step(Stamped {
                    stamp,
                    command: StepCommand::Move(request),
                }) => Some(stamp.on(request)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("step {step}: no sample"));
        assert!(
            matches!(request.command.support, Some(Support::Spawn(sample)) if sample.spawn_id == 8),
            "step {step}: {:?}",
            request.command.support
        );
        // Across, exactly where the boat took the rider's point; only
        // the jump's own height on top.
        let carried = carrier_world(pose, local);
        assert!(
            (request.command.position.x - carried.x).abs() < 0.001
                && (request.command.position.y - carried.y).abs() < 0.001,
            "step {step}: {:?} against {carried:?}",
            request.command.position
        );
        assert!(
            request.command.position.z > previous.z - 0.001,
            "step {step}"
        );
        // Still linked for the next pass, in the air over the deck.
        let pending = app.world().resource::<Controls>().carrier.boat_pending;
        assert!(
            pending.is_some_and(|(_, riding)| riding.is_some()),
            "step {step}: the jump unlinked"
        );
        accept(&mut app, &request);
        app.world_mut()
            .resource_mut::<Controls>()
            .resolve_carrier(request.stamp.created, false);
        app.world_mut()
            .resource_mut::<Controls>()
            .sample
            .last_accepted = Instant::now()
            .checked_sub(Duration::from_millis(100))
            .unwrap();
        previous = request.command.position;
    }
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
fn fresh_mouse_yaw_suppresses_new_strafe_only_for_its_frame() {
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
        panic!("expected a cardinal forward turn");
    };
    let turn = stamp.on(turn);
    assert_eq!(turn.command.mode, MovementMode::Forward);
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
    assert_eq!(
        combined.mode,
        MovementMode::GroundedDiagonal(GroundedDiagonal {
            along: DiagonalAlong::Run,
            side: StrafeSide::Right,
        })
    );
    assert_eq!(combined.heading, HeadingUpdate::Snapshot);
    assert!(arc(turn.command.position.heading, combined.position.heading) < -0.5);
}

#[test]
fn released_mid_turn_the_heading_sent_reaches_the_facing_then_stops() {
    // D faces 256, half a turn from 0. Released after one sample, the
    // player stays put and keeps facing 256 while the heading sent turns
    // the rest of the way, a sample each tenth of a second, then stops.
    let (mut app, receiver) = app();
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.reset_all();
    keys.press(KeyCode::KeyD);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(pressed),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected movement")
    };
    let pressed = stamp.on(pressed);
    accept(&mut app, &pressed);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    let mut heading = pressed.command.position.heading;
    let mut samples = 0;
    loop {
        app.update();
        let Ok(ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(request),
        })) = receiver.try_recv()
        else {
            break;
        };
        let request = stamp.on(request);
        samples += 1;
        assert!(samples < 20, "the heading sent never reached the facing");
        let turned = arc(heading, request.command.position.heading);
        assert!(turned.abs() <= TURN_RATE * MAX_CYCLE, "turned {turned}");
        assert!((request.command.position.x - pressed.command.position.x).abs() < 0.0001);
        assert!((request.command.position.y - pressed.command.position.y).abs() < 0.0001);
        heading = request.command.position.heading;
        accept(&mut app, &request);
        let visual = app
            .world()
            .resource::<Controls>()
            .display
            .visual
            .as_ref()
            .unwrap();
        assert!(visual.to.rotation.angle_between(turned_to(256.0)) < 0.001);
    }
    assert!(arc(heading, 256.0).abs() < 0.01, "stopped at {heading}");
    assert!(app.world().resource::<Controls>().turn.facing.is_none());
    // The 232 units left take at most ten samples, then one says it stopped.
    assert!(samples <= 11, "{samples} samples");
}

#[test]
fn a_new_way_mid_move_shows_at_once_while_the_heading_sent_keeps_its_rate() {
    // W faces 384; S, half a turn from it, shows in the next sample while
    // the heading sent keeps turning at the turn keys' rate.
    let (mut app, receiver) = app();
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(first),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected movement")
    };
    let first = stamp.on(first);
    accept(&mut app, &first);
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.reset_all();
    keys.press(KeyCode::KeyS);
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(second),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected movement")
    };
    let second = stamp.on(second);
    let turned = arc(
        first.command.position.heading,
        second.command.position.heading,
    );
    assert!(
        turned > 0.0 && turned <= TURN_RATE * MAX_CYCLE,
        "turned {turned}"
    );
    // S walks back the way W came.
    assert!(second.command.position.x > first.command.position.x);
    accept(&mut app, &second);
    let controls = app.world().resource::<Controls>();
    assert!(
        controls
            .turn
            .facing
            .is_some_and(|facing| arc(facing, 128.0).abs() < 0.001)
    );
    let visual = controls.display.visual.as_ref().unwrap();
    assert!(visual.from.rotation.angle_between(turned_to(128.0)) < 0.001);
}

#[test]
fn eq_networks_movement_session_admits_every_sample() {
    use eq_network_game::movement::MotionSession;
    // The session refuses a sample whose heading turns faster than the
    // wire's turn field holds (`heading_velocity`), and its position with
    // it. Its clock moves on between two samples at least as far as the
    // input's own span did, as it does live.
    let (mut app, receiver) = app();
    let start = Instant::now();
    let mut session =
        MotionSession::new(11, 7, world_position([0.0, 3.0, 0.0], 0.0), start).unwrap();
    session
        .calibrate(
            eq_client_core::MotionCalibration {
                swim: None,
                swim_backward_units_per_second: None,
                diagonal: eq_client_core::DiagonalRates::default(),
                strafe: None,
                walk: None,
                backward: None,
                units_per_second: 6.0,
                velocity_scale: 1.0,
                animation: 1,
            },
            start,
        )
        .unwrap();
    let mut clock = start;
    let mut waited = app.world().resource::<Controls>().sample.last_accepted;
    // W; half a turn to S; E and the forward arrow while the heading sent
    // still turns; D and A; then released until it reaches the facing.
    let keys = [KeyCode::KeyW; 3]
        .into_iter()
        .chain([KeyCode::KeyS; 2])
        .chain([KeyCode::KeyE; 2])
        .chain([KeyCode::ArrowUp; 2])
        .chain([KeyCode::KeyD; 2])
        .chain([KeyCode::KeyA])
        .map(Some)
        .chain([None; 16]);
    for key in keys {
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.reset_all();
        if let Some(key) = key {
            input.press(key);
        }
        app.update();
        let Ok(ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(request),
        })) = receiver.try_recv()
        else {
            continue;
        };
        let mut request = stamp.on(request);
        clock += waited.elapsed();
        request.stamp.created = clock;
        if let Err(error) = session.send_move(request.as_ref(), clock, |_| Ok(())) {
            panic!("{key:?}: {error}");
        }
        waited = accept(&mut app, &request);
    }
    let heading = session.position().heading;
    assert!(arc(heading, 0.0).abs() < 0.01, "stopped at {heading}");
    assert!(app.world().resource::<Controls>().turn.facing.is_none());
}

#[test]
fn stalled_frames_are_capped_and_only_one_proposal_can_be_in_flight() {
    let (mut app, receiver) = app();
    app.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(request),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected movement")
    };
    let request = stamp.on(request);
    assert_eq!(request.stamp.session_id, 11);
    assert!((request.command.position.x + 0.6).abs() < 0.0001);
    assert!((request.command.position.z - 3.0).abs() < 0.0001);
    // Rendering waits for locally accepted motion instead of predicting rejected input.
    let world = app.world_mut();
    let mut players = world.query_filtered::<&Transform, With<Player>>();
    assert_eq!(
        players.single(world).unwrap().translation,
        Vec3::new(0.0, 3.0, 0.0)
    );
    app.update();
    assert!(receiver.try_recv().is_err());
    let aged = age_pending(&mut app);
    app.update();
    assert!(app.world().resource::<Controls>().granted.speed.is_some());
    assert!(app.world().resource::<Controls>().sample.pending.is_some());
    assert!(receiver.try_recv().is_err());
    // A late answer releases only the proposal; the grant was never lost.
    let mut controls = app.world_mut().resource_mut::<Controls>();
    assert!(controls.moved(Some(request.stamp.session_id), aged));
    controls.sample.last_accepted = Instant::now().checked_sub(Duration::from_secs(2)).unwrap();
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(resumed),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected resumed movement")
    };
    // Delay does not accumulate distance to catch up.
    assert!((resumed.position.x - request.command.position.x).abs() < 0.0001);
}

fn sample_clock(app: &mut App, now: Instant) {
    app.world_mut().resource_mut::<Controls>().test.now = Some(now);
    app.world_mut()
        .resource_mut::<crate::outbox::Outbox>()
        .set_test_time(now);
}

#[test]
fn a_held_key_covers_the_grant_with_each_round_trip_included() {
    // Keep the production input/outbox/answer path, with one clock for the
    // sampler and request stamps. CPU time spent in app.update is not a
    // simulated part of the 40 ms round trip or 100 ms acceptance gate.
    let (mut app, receiver) = app();
    let start = Instant::now();
    let gate = Duration::from_millis(100);
    let round_trip = Duration::from_millis(40);
    let cycle = gate + round_trip;
    sample_clock(&mut app, start);
    app.world_mut()
        .resource_mut::<Controls>()
        .sample
        .last_accepted = start;
    let (mut held, mut moved, mut last_x) = (0.0_f32, 0.0_f32, 0.0_f32);
    let mut previous_sample = start;
    let mut sample_at = start + gate;
    let mut elapsed = 0.0_f32;
    while held < 1.0 {
        sample_clock(&mut app, sample_at);
        app.update();
        let ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(request),
        }) = receiver.try_recv().unwrap()
        else {
            panic!("expected movement")
        };
        let request = stamp.on(request);
        assert_eq!(request.stamp.created, sample_at);
        let span = sample_at.duration_since(previous_sample);
        assert_eq!(span, if moved == 0.0 { gate } else { cycle });
        held += span.as_secs_f32();
        let distance = (request.command.position.x - last_x).abs();
        assert!(distance <= 6.0 * span.as_secs_f32() + 0.0001);
        moved += distance;
        last_x = request.command.position.x;
        elapsed = sample_at.duration_since(start).as_secs_f32();
        assert!(moved <= 6.0 * elapsed + 0.0001);

        // The outstanding request still owns the slot before its answer.
        sample_clock(
            &mut app,
            (sample_at + round_trip)
                .checked_sub(Duration::from_millis(1))
                .unwrap(),
        );
        app.update();
        assert!(receiver.try_recv().is_err());
        assert_eq!(
            app.world().resource::<Controls>().sample.held,
            Some(Held::Waiting)
        );
        let answered_at = sample_at + round_trip;
        sample_clock(&mut app, answered_at);
        accept_now(&mut app, &request);
        let controls = app.world().resource::<Controls>();
        assert_eq!(controls.sample.last_accepted, answered_at);
        assert_eq!(controls.sample.last_sent, Some(sample_at));
        assert!(controls.sample.pending.is_none());
        // The next sample is still gated one millisecond before 100 ms.
        sample_clock(
            &mut app,
            (answered_at + gate)
                .checked_sub(Duration::from_millis(1))
                .unwrap(),
        );
        app.update();
        assert!(receiver.try_recv().is_err());
        assert_eq!(
            app.world().resource::<Controls>().sample.held,
            Some(Held::Gate)
        );
        previous_sample = sample_at;
        sample_at = answered_at + gate;
    }
    let granted = 6.0 * held;
    assert!(
        (moved - granted).abs() <= granted * 0.01,
        "moved {moved} in {held} s"
    );
    // Never more than the grant over the time through the latest sample.
    assert!(
        moved <= 6.0 * elapsed + 0.0001,
        "moved {moved} in {elapsed} s"
    );
}

#[test]
fn a_player_left_in_the_air_falls_with_no_key_held() {
    // The server put the player 50 units over the floor, as a #goto can.
    let (mut app, receiver) = app();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.world_mut().resource_mut::<Controls>().vertical.airborne =
        Some(AirborneController::default());
    let mut state = app.world_mut().resource_mut::<online::OnlineState>();
    let mut player = state.world().player().unwrap().clone();
    player.position = world_position([0.0, 53.0, 0.0], 0.0);
    crate::online::testing::news(
        &mut state,
        [eq_client_core::WorldEvent::Entered {
            capabilities: eq_client_core::Capability::ALL.to_vec(),
            choices: Vec::new(),
            session_id: 11,
            zone: "qeytoqrg".into(),
            player: Box::new(player),
            far_clip: None,
            spell_landing_flag: None,
            zone_id: 0,
        }],
    );
    crate::online::testing::connect(&mut state, true);
    app.update();
    let Ok(ClientCommand::Step(Stamped {
        command: StepCommand::Move(request),
        ..
    })) = receiver.try_recv()
    else {
        panic!("the player should start to fall")
    };
    assert_eq!(request.mode, MovementMode::Fall);
    assert!(request.position.z < 53.0, "{request:?}");
}

#[test]
fn withdrawn_player_input_clears_taps_and_autorun_but_keeps_falling() {
    let (mut app, receiver) = app();
    let mut state = app.world_mut().resource_mut::<online::OnlineState>();
    let mut player = state.world().player().unwrap().clone();
    player.position = world_position([0.0, 53.0, 0.0], 0.0);
    crate::online::testing::admit(&mut state, 11, player);
    let mut controls = app.world_mut().resource_mut::<Controls>();
    controls.choices.autorun = true;
    controls.vertical.jump = Some(Instant::now());
    controls.grant(
        eq_client_core::world::MotionGrant {
            swim: None,
            diagonal: eq_client_core::DiagonalRates::default(),
            units_per_second: None,
            backward_units_per_second: None,
            walk_units_per_second: None,
            strafe_units_per_second: None,
            strafe_walk_units_per_second: None,
            swim_backward_units_per_second: None,
            falls: true,
            jump_factor: 1.0,
        },
        eq_client_core::GameDialect::Titanium.root(),
    );
    assert!(!controls.choices.autorun && controls.vertical.jump.is_none());
    controls.sample.last_accepted = Instant::now()
        .checked_sub(Duration::from_millis(150))
        .unwrap();
    app.update();
    // A withdrawn grant resets the climb advertisement as well as input.
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Motion(Stamped {
            command: MotionCommand::ClimbReach { .. },
            ..
        }))
    ));
    let Ok(ClientCommand::Step(Stamped {
        command: StepCommand::Move(request),
        ..
    })) = receiver.try_recv()
    else {
        panic!("passive fall missing");
    };
    assert_eq!(request.mode, MovementMode::Fall);
    assert!(request.position.x.abs() < f32::EPSILON && request.position.y.abs() < f32::EPSILON);
    assert!(request.position.z < 53.0);
}

#[test]
fn positive_recalibration_keeps_autorun_but_a_real_withdrawal_clears_it() {
    let mut controls = Controls {
        granted: GrantedControls {
            speed: Some(10.0),
            ..Default::default()
        },
        choices: ChoiceControls {
            autorun: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let grant = |speed| eq_client_core::world::MotionGrant {
        swim: None,
        diagonal: eq_client_core::DiagonalRates::default(),
        units_per_second: speed,
        backward_units_per_second: None,
        walk_units_per_second: None,
        strafe_units_per_second: None,
        strafe_walk_units_per_second: None,
        swim_backward_units_per_second: None,
        falls: true,
        jump_factor: 1.0,
    };
    controls.grant(
        grant(Some(9.0)),
        eq_client_core::GameDialect::Titanium.root(),
    );
    assert!(controls.choices.autorun);
    assert_eq!(controls.granted.speed, Some(9.0));
    controls.grant(grant(None), eq_client_core::GameDialect::Titanium.root());
    assert!(!controls.choices.autorun);
    controls.grant(
        grant(Some(10.0)),
        eq_client_core::GameDialect::Titanium.root(),
    );
    assert!(
        !controls.choices.autorun,
        "a regrant cannot revive withdrawn intent"
    );
    controls.choices.autorun = true;
    controls.grant(
        grant(Some(f32::NAN)),
        eq_client_core::GameDialect::Titanium.root(),
    );
    assert!(!controls.choices.autorun);
}

/// A speed change for a player who already moves replaces only the
/// speeds: a queued or crouched jump, autorun and the moving state go on,
/// as the program reads its speed modifier live (read R7). A server's
/// move rebases prediction and keeps the speeds (read R18).
#[test]
fn a_speed_change_only_replaces_the_speeds_and_a_server_move_keeps_them() {
    let now = Instant::now();
    let mut controls = Controls {
        granted: GrantedControls {
            speed: Some(10.0),
            walk_speed: Some(4.0),
            ..Default::default()
        },
        choices: ChoiceControls {
            autorun: true,
            ..Default::default()
        },
        sample: SampleControls {
            moving: true,
            ..Default::default()
        },
        vertical: VerticalControls {
            jump: Some(now),
            crouch: Some(Crouch::Over),
            airborne: Some(AirborneController::default()),
            ..Default::default()
        },
        ..Default::default()
    };
    let grant = |speed, walk| eq_client_core::world::MotionGrant {
        swim: None,
        diagonal: eq_client_core::DiagonalRates::default(),
        units_per_second: speed,
        backward_units_per_second: None,
        walk_units_per_second: walk,
        strafe_units_per_second: None,
        strafe_walk_units_per_second: None,
        swim_backward_units_per_second: None,
        falls: true,
        jump_factor: 0.5,
    };
    controls.grant(
        grant(Some(13.0), Some(5.0)),
        eq_client_core::GameDialect::Titanium.root(),
    );
    // The sample under way keeps the lower speeds; the raise applies
    // from the next span.
    assert_eq!(controls.granted.speed, Some(10.0));
    assert_eq!(controls.granted.walk_speed, Some(4.0));
    assert!((controls.granted.jump_factor - 0.5).abs() < f32::EPSILON);
    assert!(controls.choices.autorun);
    assert!(controls.sample.moving);
    assert_eq!(controls.vertical.jump, Some(now));
    assert_eq!(controls.vertical.crouch, Some(Crouch::Over));
    assert!(controls.vertical.airborne.is_some());
    // A server's move starts prediction afresh with the speeds kept,
    // and autorun, the jump request and the crouch go on (read R18).
    // The raise still applies from the next span.
    controls.rebase();
    assert_eq!(controls.granted.speed, Some(10.0));
    assert!(!controls.sample.moving);
    sent_after(&mut controls);
    assert_eq!(controls.granted.speed, Some(13.0));
    assert_eq!(controls.granted.walk_speed, Some(5.0));
    assert!(controls.choices.autorun);
    assert_eq!(controls.vertical.jump, Some(now));
    assert_eq!(controls.vertical.crouch, Some(Crouch::Over));
    assert!(controls.vertical.airborne.is_some());
    // The session's grant again at once lands in place.
    controls.grant(
        grant(Some(13.0), Some(5.0)),
        eq_client_core::GameDialect::Titanium.root(),
    );
    assert!(controls.choices.autorun);
}

/// A sample goes out at the latest grant's stamp, so the next span
/// starts there even when the clock gives both events the same tick.
fn sent_after(controls: &mut Controls) {
    let sent = controls
        .granted
        .straddle
        .expect("a grant awaits the next span")
        .0;
    controls.sample.last_sent = Some(sent);
    controls.sample.last_accepted = sent;
    controls.settle(sent + Duration::from_millis(100));
}

fn speeds_grant(speed: f32, backward: Option<f32>) -> eq_client_core::world::MotionGrant {
    eq_client_core::world::MotionGrant {
        swim: None,
        diagonal: eq_client_core::DiagonalRates::default(),
        units_per_second: Some(speed),
        backward_units_per_second: backward,
        walk_units_per_second: None,
        strafe_units_per_second: None,
        strafe_walk_units_per_second: None,
        swim_backward_units_per_second: None,
        falls: true,
        jump_factor: 1.0,
    }
}

#[test]
fn a_grant_at_the_sample_start_applies_without_a_float_boundary_round_trip() {
    let titanium = eq_client_core::GameDialect::Titanium.root();
    for moving in [false, true] {
        let mut controls = Controls {
            granted: GrantedControls {
                speed: Some(20.0),
                ..Default::default()
            },
            sample: SampleControls {
                moving,
                ..Default::default()
            },
            ..Default::default()
        };
        controls.grant(speeds_grant(30.0, None), titanium);
        assert_eq!(
            controls.granted.speed,
            Some(20.0),
            "the raise initially waits"
        );
        // Consecutive Instant::now() calls may return the same tick.
        // 100 ms through f32 becomes 100,000,001 ns, which used to
        // reconstruct a start one nanosecond before the grant.
        sent_after(&mut controls);
        assert_eq!(
            controls.granted.speed,
            Some(30.0),
            "the span starts at the grant"
        );
        assert!(controls.granted.straddle.is_none());
    }
}

#[test]
fn a_grant_inside_the_sample_waits_even_when_the_float_span_rounds_down() {
    let titanium = eq_client_core::GameDialect::Titanium.root();
    let mut controls = Controls {
        granted: GrantedControls {
            speed: Some(20.0),
            ..Default::default()
        },
        sample: SampleControls {
            moving: true,
            ..Default::default()
        },
        ..Default::default()
    };
    controls.grant(speeds_grant(30.0, None), titanium);
    let arrived = controls.granted.straddle.unwrap().0;
    let sent = arrived.checked_sub(Duration::from_nanos(1)).unwrap();
    controls.sample.last_sent = Some(sent);
    controls.sample.last_accepted = sent;
    // 130 ms through f32 becomes 129,999,995 ns: reconstructing the
    // boundary from that would skip the grant's first nanosecond.
    let next = sent + Duration::from_millis(130);
    controls.settle(next);
    assert_eq!(
        controls.granted.speed,
        Some(20.0),
        "the span straddles the grant"
    );
    assert!(controls.granted.straddle.is_some());
    controls.sample.last_sent = Some(next);
    controls.sample.last_accepted = next;
    controls.settle(next + Duration::from_millis(100));
    assert_eq!(
        controls.granted.speed,
        Some(30.0),
        "the next span uses the raise"
    );
    assert!(controls.granted.straddle.is_none());
}

#[test]
fn a_grant_arrives_and_settles_on_the_controllers_own_clock() {
    // A controller whose clock runs behind the wall clock, as a test's
    // stepped clock does when a loaded machine is slow to build its
    // scene. The grant's arrival is on that clock, so the next span
    // settles it; on the wall clock it never would.
    let titanium = eq_client_core::GameDialect::Titanium.root();
    let behind = Instant::now()
        .checked_sub(Duration::from_secs(10))
        .expect("a clock ten seconds in");
    let mut controls = Controls {
        granted: GrantedControls {
            speed: Some(20.0),
            ..Default::default()
        },
        sample: SampleControls {
            moving: true,
            last_accepted: behind,
            last_sent: Some(behind),
            ..Default::default()
        },
        test: TestControls {
            now: Some(behind),
            ..Default::default()
        },
        ..Default::default()
    };
    controls.grant(speeds_grant(30.0, None), titanium);
    assert_eq!(controls.granted.straddle.unwrap().0, behind);
    let next = behind + Duration::from_millis(250);
    controls.sample.last_sent = Some(next);
    controls.sample.last_accepted = next;
    controls.settle(next + Duration::from_millis(100));
    assert_eq!(
        controls.granted.speed,
        Some(30.0),
        "the next span uses the raise"
    );
    assert!(controls.granted.straddle.is_none());
}

#[test]
fn a_grant_settles_when_the_capped_window_no_longer_straddles_it() {
    let titanium = eq_client_core::GameDialect::Titanium.root();
    for (moving, limit) in [
        (false, Duration::from_millis(100)),
        (true, Duration::from_millis(250)),
    ] {
        let mut controls = Controls {
            granted: GrantedControls {
                speed: Some(20.0),
                ..Default::default()
            },
            sample: SampleControls {
                moving,
                ..Default::default()
            },
            ..Default::default()
        };
        controls.grant(speeds_grant(30.0, None), titanium);
        let arrived = controls.granted.straddle.unwrap().0;
        controls.sample.last_accepted = arrived.checked_sub(Duration::from_millis(1)).unwrap();
        controls.sample.last_sent = arrived.checked_sub(Duration::from_millis(2));
        controls.settle(
            (arrived + limit)
                .checked_sub(Duration::from_nanos(1))
                .unwrap(),
        );
        assert_eq!(
            controls.granted.speed,
            Some(20.0),
            "the window still straddles"
        );
        controls.settle(arrived + limit);
        assert_eq!(
            controls.granted.speed,
            Some(30.0),
            "the window starts at the grant"
        );
        assert!(controls.granted.straddle.is_none());
    }
}

/// Run 2026-11-11 rows 4 and 5: the first sample after a fade's raise
/// asked the new speed over its whole span, part of it spent under the
/// snare, and the session refused it. The sample under way takes the
/// lower speed; the span after it the new one.
#[test]
fn a_raise_mid_sample_waits_for_the_next_span_and_a_lowering_applies_at_once() {
    let titanium = eq_client_core::GameDialect::Titanium.root();
    let start = Instant::now();
    let mut controls = Controls {
        granted: GrantedControls {
            speed: Some(19.41),
            ..Default::default()
        },
        sample: SampleControls {
            moving: true,
            last_sent: Some(start),
            last_accepted: start,
            ..Default::default()
        },
        ..Default::default()
    };
    controls.grant(speeds_grant(29.87, None), titanium);
    // Still inside the span that began before the grant arrived.
    controls.settle(Instant::now() + Duration::from_millis(50));
    assert_eq!(controls.granted.speed, Some(19.41));
    sent_after(&mut controls);
    assert_eq!(controls.granted.speed, Some(29.87));
    // A lowering counts at once over the whole sample.
    controls.grant(speeds_grant(19.41, None), titanium);
    assert_eq!(controls.granted.speed, Some(19.41));
    sent_after(&mut controls);
    assert_eq!(controls.granted.speed, Some(19.41));
}

/// Reviewer 11-11: per speed, not per grant. A grant that raises one
/// speed and lowers another runs the straddling sample at the lower of
/// each; a mode only one grant has is not available for it.
#[test]
fn a_mixed_grant_takes_the_lower_of_each_speed_for_the_straddling_sample() {
    let titanium = eq_client_core::GameDialect::Titanium.root();
    let mut controls = Controls {
        granted: GrantedControls {
            speed: Some(20.0),
            backward_speed: Some(12.0),
            walk_speed: Some(6.0),
            ..Default::default()
        },
        sample: SampleControls {
            moving: true,
            last_sent: Some(Instant::now()),
            ..Default::default()
        },
        ..Default::default()
    };
    let mut grant = speeds_grant(30.0, Some(8.0));
    grant.strafe_units_per_second = Some(9.0);
    controls.grant(grant, titanium);
    assert_eq!(controls.granted.speed, Some(20.0), "the raise waits");
    assert_eq!(
        controls.granted.backward_speed,
        Some(8.0),
        "the lowering counts now"
    );
    assert_eq!(
        controls.granted.walk_speed, None,
        "the new grant has no walk"
    );
    assert_eq!(
        controls.granted.strafe_speed, None,
        "the earlier one had no strafe"
    );
    sent_after(&mut controls);
    assert_eq!(controls.granted.speed, Some(30.0));
    assert_eq!(controls.granted.backward_speed, Some(8.0));
    assert_eq!(controls.granted.strafe_speed, Some(9.0));
    let lower = lower_speeds(
        eq_client_core::world::MotionGrant {
            strafe_walk_units_per_second: None,
            swim_backward_units_per_second: None,
            ..grant
        },
        eq_client_core::world::MotionGrant {
            strafe_units_per_second: Some(12.0),
            strafe_walk_units_per_second: Some(5.0),
            swim_backward_units_per_second: Some(3.0),
            diagonal: eq_client_core::DiagonalRates {
                run: Some(4.0),
                walk: None,
            },
            ..grant
        },
    );
    // A strafe walked or a swim backed that one grant leaves to its
    // strafe or stroke compares as that.
    assert_eq!(lower.strafe_units_per_second, Some(9.0));
    assert_eq!(lower.strafe_walk_units_per_second, Some(5.0));
    assert_eq!(lower.swim_backward_units_per_second, Some(3.0));
    assert_eq!(lower.diagonal.run, None);
}

/// Reviewer 11-11 item 2: grants inside one span compare with the
/// speed the span started under, not with the one pending.
#[test]
fn two_raises_inside_one_span_keep_the_speed_the_span_started_under() {
    let titanium = eq_client_core::GameDialect::Titanium.root();
    let mut controls = Controls {
        granted: GrantedControls {
            speed: Some(19.41),
            ..Default::default()
        },
        sample: SampleControls {
            moving: true,
            last_sent: Some(Instant::now()),
            ..Default::default()
        },
        ..Default::default()
    };
    controls.grant(speeds_grant(29.87, None), titanium);
    controls.grant(speeds_grant(25.0, None), titanium);
    assert_eq!(controls.granted.speed, Some(19.41));
    sent_after(&mut controls);
    assert_eq!(
        controls.granted.speed,
        Some(25.0),
        "the latest grant applies whole"
    );
    // Raise then lower below the start inside one span.
    controls.grant(speeds_grant(40.0, None), titanium);
    controls.grant(speeds_grant(10.0, None), titanium);
    assert_eq!(controls.granted.speed, Some(10.0));
    sent_after(&mut controls);
    assert_eq!(controls.granted.speed, Some(10.0));
}

/// The straddling sample and the one after, at the client's speeds and
/// stamps, both pass the real movement session's span-by-span bound.
/// Before the fix the first asked 29.87 over its whole span and was
/// refused ("movement exceeds elapsed-time budget").
#[test]
fn the_session_admits_the_straddling_sample_and_the_one_after() {
    use eq_network_game::movement::MotionSession;
    let titanium = eq_client_core::GameDialect::Titanium.root();
    let calibration = |units_per_second| eq_client_core::MotionCalibration {
        swim: None,
        swim_backward_units_per_second: None,
        units_per_second,
        velocity_scale: 1.0,
        animation: 1,
        diagonal: DiagonalRates::default(),
        strafe: None,
        walk: None,
        backward: None,
    };
    let start = Instant::now();
    let origin = world_position([0.0, 0.0, 0.0], 0.0);
    let mut session = MotionSession::new(11, 7, origin, start).unwrap();
    session.calibrate(calibration(19.41), start).unwrap();
    let mut controls = Controls {
        granted: GrantedControls {
            speed: Some(19.41),
            ..Default::default()
        },
        sample: SampleControls {
            moving: true,
            last_sent: Some(start),
            last_accepted: start,
            ..Default::default()
        },
        ..Default::default()
    };
    let at = |millis| start + Duration::from_millis(millis);
    let sends = |session: &mut MotionSession, x: f32, created| {
        let position = eq_client_core::WorldPosition { x, ..origin };
        session
            .send_move(
                (Stamp {
                    session_id: 11,
                    created,
                }
                .on(MovementRequest::new(MovementMode::Forward, position)))
                .as_ref(),
                created,
                |_| Ok(()),
            )
            .is_ok()
    };
    // The snare fades 60 ms into a 200 ms sample: the session changes
    // in place at its stamp, and the grant reaches the client too.
    session.calibrate(calibration(29.87), at(60)).unwrap();
    controls.grant(speeds_grant(29.87, None), titanium);
    controls.settle(at(200));
    let span = controls.next_span(at(200));
    assert!((span - 0.2).abs() < 1e-4);
    // Asking the new speed over the whole span is what was refused.
    assert!(!sends(&mut session, 29.87 * span, at(200)));
    let first = controls.granted.speed.unwrap() * span;
    assert!(
        sends(&mut session, first, at(200)),
        "the straddling sample at the lower speed"
    );
    controls.sample.last_sent = Some(at(200));
    controls.sample.last_accepted = at(200);
    controls.settle(at(400));
    assert_eq!(controls.granted.speed, Some(29.87));
    let second = first + controls.granted.speed.unwrap() * controls.next_span(at(400));
    assert!(
        sends(&mut session, second, at(400)),
        "the next sample at the new speed"
    );
}

#[test]
fn the_session_hears_the_bodys_climb_at_each_admission_and_change() {
    let (mut app, receiver) = app();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    let mut controls = app.world_mut().resource_mut::<Controls>();
    controls.vertical.airborne = Some(AirborneController::default());
    controls.vertical.climb_sent = None;
    app.update();
    // A stamp's time is the moment of the report, so the admission and
    // the reach are compared.
    let heard = |receiver: &mpsc::Receiver<ClientCommand>| {
        let ClientCommand::Motion(Stamped { stamp, command }) = receiver.try_recv().unwrap() else {
            panic!("expected the climb reach");
        };
        (stamp.session_id, command)
    };
    let climb = |feet: f32, size: f32| {
        let per_step =
            eq_client_assets::falls::TITANIUM.walk_climb(eq_client_assets::falls::EdgeBody {
                race: 1,
                stand_height: feet,
                size,
                lifted: true,
            });
        (11, MotionCommand::ClimbReach { per_step })
    };
    assert_eq!(heard(&receiver), climb(3.0, 6.0));
    // Once is enough while the body stays the same.
    app.update();
    assert!(receiver.try_recv().is_err());
    // A body that changes size climbs its own reach.
    let mut bodies = app.world_mut().query::<&mut PlayerBody>();
    let mut body = bodies.single_mut(app.world_mut()).unwrap();
    (body.feet_offset, body.size) = (1.875, 3.0);
    app.update();
    assert_eq!(heard(&receiver), climb(1.875, 3.0));
}

#[test]
fn a_player_on_the_floor_with_no_key_held_sends_nothing() {
    let (mut app, receiver) = app();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.world_mut().resource_mut::<Controls>().vertical.airborne =
        Some(AirborneController::default());
    app.update();
    assert!(receiver.try_recv().is_err());
}

#[test]
fn a_full_queue_preserves_the_grant_and_retries_after_drain() {
    let (mut app, _) = app();
    let (sender, receiver) = mpsc::sync_channel(1);
    sender
        .send(ClientCommand::Target(Stamp::now(11).on(
            TargetCommand::Select {
                request_id: 1,
                spawn_id: None,
                expected_pet: None,
            },
        )))
        .unwrap();
    app.insert_resource(crate::outbox::Outbox::new(Some(sender)));
    app.update();
    assert!(app.world().resource::<Controls>().granted.speed.is_some());
    assert!(app.world().resource::<Controls>().sample.pending.is_none());
    receiver.try_recv().unwrap();
    app.world_mut()
        .resource_mut::<Controls>()
        .sample
        .last_accepted = Instant::now().checked_sub(Duration::from_secs(2)).unwrap();
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(request),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected retry")
    };
    assert!((request.position.x + 0.6).abs() < 0.0001);
    assert!(app.world().resource::<Controls>().sample.pending.is_some());
}

#[test]
fn a_late_result_does_not_restore_withdrawn_movement() {
    let mut controls = Controls {
        granted: GrantedControls {
            speed: Some(6.0),
            ..Default::default()
        },
        ..default()
    };
    let created = Instant::now();
    controls.wait_for(Some(11), created, PendingKind::Move);
    controls.reset(None);
    assert!(controls.sample.pending.is_some());
    assert!(controls.moved(Some(11), created));
    assert!(controls.granted.speed.is_none());
    controls.send_failed(crate::outbox::Refusal::Ended);
    assert!(controls.granted.speed.is_none());
}

#[test]
fn visual_lag_does_not_change_outgoing_movement() {
    let (mut app, receiver) = app();
    let world = app.world_mut();
    let mut players = world.query_filtered::<&mut Transform, With<Player>>();
    players.single_mut(world).unwrap().translation = Vec3::new(10.0, 8.0, 10.0);
    app.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(request),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected movement")
    };
    assert!((request.position.x + 0.6).abs() < 0.0001);
    assert!(request.position.y.abs() < 0.0001);
    assert!((request.position.z - 3.0).abs() < 0.0001);
}

#[test]
fn disabled_disconnected_and_dead_states_cannot_produce_movement() {
    let (mut app, receiver) = app();
    app.world_mut().resource_mut::<Controls>().reset(None);
    app.update();
    assert!(receiver.try_recv().is_err());
    app.world_mut().resource_mut::<Controls>().reset(Some(6.0));
    crate::online::testing::connect(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        false,
    );
    app.update();
    assert!(app.world().resource::<Controls>().granted.speed.is_none());
    assert!(receiver.try_recv().is_err());
    let mut state = app.world_mut().resource_mut::<online::OnlineState>();
    crate::online::testing::connect(&mut state, true);
    crate::online::testing::news(
        &mut state,
        [eq_client_core::WorldEvent::Death(eq_client_core::Death {
            spawn_id: 7,
            killer_id: 0,
            corpse_id: 0,
            bind_zone_id: 0,
            corpse_name: None,
        })],
    );
    app.world_mut().resource_mut::<Controls>().reset(Some(6.0));
    app.update();
    assert!(app.world().resource::<Controls>().granted.speed.is_none());
    assert!(receiver.try_recv().is_err());
}

#[test]
fn loss_of_focus_sends_stop_without_displacing_the_character() {
    let (mut app, receiver) = app();
    app.world_mut().resource_mut::<Controls>().sample.moving = true;
    let world = app.world_mut();
    let mut windows = world.query::<&mut Window>();
    windows.single_mut(world).unwrap().focused = false;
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
        left: false,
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
            spell_landing_flag: None,
            zone_id: 0,
        }],
    );
    crate::online::testing::connect(&mut state, true);
    (app, receiver)
}

/// The damage the landing sample reported, after the sample itself.
fn reported(
    app: &mut App,
    receiver: &mpsc::Receiver<ClientCommand>,
) -> Option<(u64, HazardCommand)> {
    app.update();
    take_landing_report(receiver)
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
fn a_landing_reports_its_damage_after_the_sample_that_lands() {
    let all = eq_client_core::Capability::ALL.to_vec();
    // Safe Fall is announced where the player has it.
    for (safe_fall, amount, used) in [
        // About 7 units a step at touchdown, the per-frame fall's from
        // 100 units up (R49-24 b): trunc(10 × (v − 4)²).
        (None, 89, false),
        (Some(0), 89, false),
        // The skill takes off all of it, and is still announced.
        (Some(200), 0, true),
        (Some(254), 89, false),
    ] {
        let (mut app, receiver) = landing(safe_fall, all.clone());
        assert_eq!(
            reported(&mut app, &receiver),
            Some((
                11,
                HazardCommand::Environmental {
                    hazard: Hazard::Falling,
                    amount,
                    safe_fall: used
                }
            )),
            "{safe_fall:?}"
        );
        // The landing is reported once; the next sample only stops.
        let mut controls = app.world_mut().resource_mut::<Controls>();
        controls.finish();
        controls.sample.last_accepted = Instant::now().checked_sub(Duration::from_secs(1)).unwrap();
        app.update();
        assert!(matches!(
            receiver.try_recv(),
            Ok(ClientCommand::Step(Stamped {
                command: StepCommand::Move(_),
                ..
            }))
        ));
        assert!(receiver.try_recv().is_err());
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

#[test]
fn speed_recalibration_preserves_the_jump_at_rise_and_apex() {
    use eq_client_core::movement::{MotionStep, PROGRAM_STEP_SECONDS};

    let floor = CollisionWorld::new(flat_surface(0.0)).unwrap();
    let vertical = VerticalPhysics {
        gravity: 100.0,
        jump_speed: 25.0,
        air_factor: 1.0,
        frames_per_step: 1,
        ground_tolerance: 0.0,
        ..physics(InstalledClient::Titanium, None)
    };
    let step = |jump| MotionStep {
        horizontal: Vec3::X,
        jump,
        seconds: PROGRAM_STEP_SECONDS,
        height: 6.0,
    };
    let mut airborne = AirborneController::default();
    let mut feet = airborne.step(&floor, Vec3::ZERO, vertical, step(true));
    for expected_velocity in [20.0_f32, 15.0, 10.0, 5.0, 0.0] {
        let velocity = airborne.velocity();
        assert!((velocity - expected_velocity).abs() < f32::EPSILON);
        let peak = airborne.peak();
        assert!(peak.is_some());
        let mut controls = Controls {
            vertical: VerticalControls {
                airborne: Some(airborne.clone()),
                ..Default::default()
            },
            ..Controls::default()
        };
        controls.grant(
            eq_client_core::world::MotionGrant {
                swim: None,
                units_per_second: Some(4.0),
                backward_units_per_second: None,
                walk_units_per_second: None,
                strafe_units_per_second: None,
                strafe_walk_units_per_second: None,
                swim_backward_units_per_second: None,
                diagonal: DiagonalRates::default(),
                falls: true,
                jump_factor: 1.0,
            },
            eq_client_core::GameDialect::Titanium.root(),
        );
        let preserved = controls.vertical.airborne.unwrap();
        assert!((preserved.velocity() - velocity).abs() < f32::EPSILON);
        assert_eq!(preserved.peak(), peak);
        assert_eq!(preserved.drift(), Vec3::ZERO);
        feet = airborne.step(&floor, feet, vertical, step(false));
    }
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

#[test]
fn a_landings_damage_the_full_queue_refused_goes_before_the_next_sample() {
    let ready = |app: &mut App| {
        let mut controls = app.world_mut().resource_mut::<Controls>();
        controls.finish();
        controls.sample.last_accepted = Instant::now().checked_sub(Duration::from_secs(1)).unwrap();
    };
    let (mut app, _) = landing(None, eq_client_core::Capability::ALL.to_vec());
    let (sender, full) = mpsc::sync_channel(1);
    app.insert_resource(crate::outbox::Outbox::new(Some(sender)));
    // The landing sample takes the queue's only place, so its damage
    // waits, for as long as the queue stays full.
    app.update();
    ready(&mut app);
    app.update();
    assert_eq!(
        app.world().resource::<Controls>().vertical.unreported,
        Some(FallCost {
            damage: 89,
            safe_fall: false
        })
    );
    assert!(matches!(
        full.try_recv(),
        Ok(ClientCommand::Step(Stamped {
            command: StepCommand::Move(_),
            ..
        }))
    ));
    assert!(full.try_recv().is_err());
    // With room again, it goes before the next sample, once.
    let (sender, receiver) = mpsc::sync_channel(3);
    app.insert_resource(crate::outbox::Outbox::new(Some(sender)));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyW);
    ready(&mut app);
    app.update();
    assert_eq!(
        receiver.try_recv().ok().map(damage),
        Some((
            11,
            HazardCommand::Environmental {
                hazard: Hazard::Falling,
                amount: 89,
                safe_fall: false
            }
        ))
    );
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Step(Stamped {
            command: StepCommand::Move(_),
            ..
        }))
    ));
    assert!(receiver.try_recv().is_err());
    assert_eq!(app.world().resource::<Controls>().vertical.unreported, None);
}

#[test]
fn a_session_that_takes_no_damage_from_the_client_is_sent_none() {
    let without = eq_client_core::Capability::ALL
        .into_iter()
        .filter(|capability| *capability != eq_client_core::Capability::EnvironmentalDamage)
        .collect();
    let (mut app, receiver) = landing(None, without);
    assert_eq!(reported(&mut app, &receiver), None);
}

#[test]
fn a_player_who_turns_the_worlds_damage_off_reports_none() {
    let (mut app, receiver) = landing(None, eq_client_core::Capability::ALL.to_vec());
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .qol
        .set(Fix::IgnoreEnvironmentalDamage, true);
    assert_eq!(reported(&mut app, &receiver), None);
}
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one queued probe through busy, completion, and duplicate"
)]
fn pad_first_step_precedes_input_gate_and_retries_the_same_probe() {
    let (mut app, _) = app();
    let floor = |height| CollisionWorld::new(flat_surface(height)).unwrap();
    let (sender, receiver) = mpsc::sync_channel(1);
    sender
        .try_send(ClientCommand::Zoning(Stamp::now(11).on(
            ZoningCommand::CrossLine {
                destination: eq_client_core::ZoneLineDestination::Reference(1),
                position: eq_client_core::WorldPosition::default(),
            },
        )))
        .unwrap();
    app.insert_resource(crate::outbox::Outbox::new(Some(sender)));
    let entry = app
        .world()
        .resource::<online::OnlineState>()
        .world()
        .player()
        .unwrap()
        .position;
    let crossing = eq_client_core::LocalPadCrossing {
        session_id: 11,
        spawn_id: 7,
        revision: 1,
        entry,
        landing: eq_client_core::WorldPosition { z: 38.0, ..entry },
    };
    online::testing::news(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        [eq_client_core::WorldEvent::LocalPadCrossed(crossing)],
    );
    app.insert_resource(Collision(Some(floor(38.0))));
    {
        let mut query = app
            .world_mut()
            .query_filtered::<&mut PlayerBody, With<Player>>();
        query.single_mut(app.world_mut()).unwrap().feet_offset = 3.75;
    }
    {
        let mut controls = app.world_mut().resource_mut::<Controls>();
        let mut airborne = AirborneController::default();
        airborne.carry_from_water(-12.0, Vec3::new(3.0, 0.0, 4.0), 70.0);
        controls.vertical.airborne = Some(airborne);
        controls.begin_pad(crossing);
        controls.sample.last_accepted = Instant::now();
    }
    // A full queue leaves both authoritative origin and momentum alone.
    app.update();
    assert_eq!(
        app.world()
            .resource::<online::OnlineState>()
            .world()
            .player()
            .unwrap()
            .position,
        crossing.landing
    );
    assert!(
        (app.world()
            .resource::<Controls>()
            .vertical
            .airborne
            .as_ref()
            .unwrap()
            .velocity()
            + 12.0)
            .abs()
            < f32::EPSILON
    );
    receiver.try_recv().unwrap();
    // A moving floor cannot replace the arrival observation on retry.
    app.insert_resource(Collision(Some(floor(20.0))));
    app.update();
    let ClientCommand::Zoning(Stamped {
        stamp: Stamp {
            session_id,
            created,
        },
        command: ZoningCommand::FinishLocalPad { revision, step },
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected pad completion before ordinary input");
    };
    assert_eq!((session_id, revision), (11, 1));
    assert!((step.floor.unwrap() - 38.001).abs() < 0.0001);
    assert!((step.vertical_speed + 12.0).abs() < f32::EPSILON);
    app.update();
    assert!(receiver.try_recv().is_err(), "completion submitted twice");
    app.world_mut()
        .resource_mut::<Controls>()
        .pad_refused(2, "stale");
    app.update();
    assert!(
        receiver.try_recv().is_err(),
        "stale refusal retried current pad"
    );
    app.world_mut()
        .resource_mut::<Controls>()
        .pad_refused(1, "retryable refusal");
    app.update();
    assert_eq!(
        receiver.try_recv().unwrap(),
        ClientCommand::Zoning(
            Stamp {
                session_id,
                created
            }
            .on(ZoningCommand::FinishLocalPad { revision, step })
        )
    );
    let completed = eq_client_core::LocalPadCompletion {
        crossing,
        position: eq_client_core::WorldPosition {
            z: step.floor.unwrap() + step.stand_height,
            ..crossing.landing
        },
    };
    let mut controls = app.world_mut().resource_mut::<Controls>();
    let stale = eq_client_core::LocalPadCompletion {
        crossing: eq_client_core::LocalPadCrossing {
            revision: 2,
            ..crossing
        },
        ..completed
    };
    controls.complete_pad(stale);
    assert!(controls.pad.is_some());
    controls.complete_pad(completed);
    assert!(controls.pad.is_none());
    let airborne = controls.vertical.airborne.as_ref().unwrap();
    assert!(airborne.velocity().abs() < f32::EPSILON);
    assert_eq!(airborne.drift(), Vec3::new(3.0, 0.0, 4.0));
    assert!(controls.pad_landing.is_some());
    controls.complete_pad(completed);
    assert!(controls.pad_landing.is_some());
}

#[test]
fn pad_closed_outbox_reports_reentry_and_stops_automatic_motion() {
    let (mut app, _) = app();
    let (sender, receiver) = mpsc::sync_channel(1);
    drop(receiver);
    app.insert_resource(crate::outbox::Outbox::new(Some(sender)));
    let entry = app
        .world()
        .resource::<online::OnlineState>()
        .world()
        .player()
        .unwrap()
        .position;
    let crossing = eq_client_core::LocalPadCrossing {
        session_id: 11,
        spawn_id: 7,
        revision: 1,
        entry,
        landing: entry,
    };
    {
        let mut controls = app.world_mut().resource_mut::<Controls>();
        controls.begin_pad(crossing);
        controls.choices.autorun = true;
    }
    app.insert_resource(Collision(Some(
        CollisionWorld::new(flat_surface(0.0)).unwrap(),
    )));
    app.update();
    let controls = app.world().resource::<Controls>();
    assert!(!controls.choices.autorun);
    assert!(
        controls
            .sample
            .refused
            .as_ref()
            .unwrap()
            .contains("Use /quit")
    );
    assert!(
        controls.pad.is_some(),
        "failed submission released raw placement"
    );
    // Normal disconnect/re-entry invalidation ends the held revision.
    let mut controls = app.world_mut().resource_mut::<Controls>();
    controls.reset(None);
    assert!(controls.pad.is_none());
    assert!(controls.sample.refused.is_none());
}

#[test]
fn pad_trial_is_discarded_by_correction_and_reset() {
    for reset in [false, true] {
        let mut controls = Controls {
            vertical: VerticalControls {
                airborne: Some(AirborneController::default()),
                ..Default::default()
            },
            ..Controls::default()
        };
        let crossing = eq_client_core::LocalPadCrossing {
            session_id: 11,
            spawn_id: 7,
            revision: 1,
            entry: eq_client_core::WorldPosition::default(),
            landing: eq_client_core::WorldPosition {
                z: 38.0,
                ..Default::default()
            },
        };
        controls.begin_pad(crossing);
        controls.prepare_pad(&CollisionWorld::new(flat_surface(38.0)).unwrap(), 3.75);
        if reset {
            controls.reset(None);
        } else {
            controls.same_zone_landed();
        }
        assert!(controls.pad.is_none());
    }
}
