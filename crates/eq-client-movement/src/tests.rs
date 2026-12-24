//! The movement decision's tests: most run whole frames on the [`Bench`],
//! the rest call one rule. The renderer's `motion::tests` keeps the ones
//! that need the engine's own systems.
mod carrier_floor;
mod carrier_walls;
mod handover;
mod latch;
mod physics;
mod surface;
mod surface_tail;
mod ways;

use super::*;
use crate::bench::{
    Bench, BenchScript,
    session::{self, Session},
};
use eq_client_core::control::ControlAnswer;
use eq_client_core::movement::MotionAnswer;
use eq_client_core::movement::{Liquid, Liquids, RunSpeedMultiplier, SurfaceRegion};
use eq_client_core::stamp::Admitted;
use eq_client_core::stamp::Stamped;
use eq_client_core::targets::TargetCommand;
use std::sync::mpsc;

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
    let mut reach = crate::LiftReach::default();
    reach.insert(4, (Vec3::ZERO, 310.0));
    // A still or walking rider: the last sample stood on the lift at
    // 1 s, at 9 up; the next pass comes 600 ms later, the lift 5.4
    // higher, well past any step the sweep would take.
    let since = start + Duration::from_secs(1);
    let now = since + Duration::from_millis(600);
    let carried = super::ride(Some(&reach), &doors, Some((4, since)), now);
    assert_eq!(carried.carried, Some(4));
    assert!((carried.rise - 5.4).abs() < 0.01, "{carried:?}");
    assert!(!carried.sinking);
    // Carried up and stepped off onto the zone in the same pass, the
    // sample still names the lift that raised it, but the lift no
    // longer carries the next pass.
    let off = Vec3::new(30.0, 14.4, -1.0);
    assert_eq!(super::lift_support(&world, &reach, off), None);
    let (named, under) = super::request_support(carried, &world, Some(&reach), off);
    assert_eq!((named, under), (Some(4), None));
    assert_eq!(
        super::request_support(super::Ride::default(), &world, Some(&reach), off),
        (None, None)
    );
    // So the next pass, with the lift still rising, neither raises the
    // rider beside it nor names it, and when it later sinks a rider
    // standing on the platform beside it is not falling.
    let next = now + Duration::from_millis(500);
    let riding = under.map(|door| (door, now));
    let stepped_off = super::ride(Some(&reach), &doors, riding, next);
    assert_eq!(stepped_off, super::Ride::default());
    assert_eq!(
        super::request_support(stepped_off, &world, Some(&reach), off),
        (None, None)
    );
    let down = start + Duration::from_secs(31);
    assert!(!super::ride(Some(&reach), &doors, riding, down).sinking);
    // Nothing rides a door that is not a listed lift, or nothing named.
    let unlisted = crate::LiftReach::default();
    assert_eq!(
        super::ride(Some(&unlisted), &doors, Some((4, since)), now),
        super::Ride::default()
    );
    assert_eq!(
        super::ride(Some(&reach), &doors, None, now),
        super::Ride::default()
    );
    // On its way back down (from 30 s), the rider falls at once.
    let down = start + Duration::from_secs(31);
    let sinking = super::ride(
        Some(&reach),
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
    let mut lifts = crate::LiftReach::default();
    lifts.insert(4, (Vec3::ZERO, 310.0));
    // Off the decks' diagonal seam.
    let feet = Vec3::new(2.0, 0.3, -1.0);
    let (door, raised) = super::lift_under(&world, &lifts, feet).unwrap();
    assert_eq!(door, 4);
    assert!(raised.distance(Vec3::new(feet.x, 0.5, feet.z)) < 0.001);
    assert_eq!(super::lift_support(&world, &lifts, raised), Some(4));
    // Standing level with the floor already, nothing new is sent.
    assert!(super::lift_under(&world, &lifts, raised).is_none());
    // Past the door's reach it carries no one.
    lifts.insert(4, (Vec3::new(400.0, 0.0, 0.0), 310.0));
    assert!(super::lift_under(&world, &lifts, feet).is_none());
    assert_eq!(super::lift_support(&world, &lifts, raised), None);
    // A door that is not a listed lift carries no one either.
    lifts.clear();
    assert!(super::lift_under(&world, &lifts, feet).is_none());
    // A surface inside the body's height does not keep it off the
    // floor: the program tests nothing above the rider (read R1d).
    lifts.insert(4, (Vec3::ZERO, 310.0));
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
    let (door, raised) = super::lift_under(&capped, &lifts, feet).unwrap();
    assert_eq!(door, 4);
    assert!((raised.y - 0.5).abs() < 0.001, "{raised:?}");
}

fn movement_choice(bench: &mut Bench, fix: Fix, on: bool) {
    bench.qol.set(fix, on);
    let options = eq_client_core::movement::options(&bench.qol);
    let controls = &mut bench.controls;
    controls.choose_movement(options);
    // These motion fixtures start after the policy's new local gate. Its
    // first-frame hold is exercised separately below.
    controls.sample.last_accepted = Instant::now()
        .checked_sub(Duration::from_millis(100))
        .unwrap();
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
    let keys = Keyboard::default();
    let intent = |controls: &Controls, act| {
        controls.intent(&keys, ActSet::of(&[act]), true, (0.0, 0.0), None)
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
    let keys = Keyboard::default();
    let strafe = |controls: &Controls| {
        let intent = controls.intent(
            &keys,
            ActSet::of(&[Act::StrafeLeft]),
            true,
            (0.0, 0.0),
            None,
        );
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
    let (mut bench, receiver) = walker();
    movement_choice(&mut bench, Fix::WalkWhileWinded, true);
    bench.controls.vertical.airborne = Some(AirborneController::default());
    bench.keys.press(ActSet::of(&[Act::Jump]));
    bench
        .online
        .news([eq_client_core::WorldEvent::ControlAnswer(Admitted {
            session_id: 11,
            event: ControlAnswer::Stun {
                revision: 1,
                state: eq_client_core::control::StunState::Stunned,
            },
        })]);
    bench.update();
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
    assert!(bench.online.world().is_stunned());
    assert!(
        receiver.try_recv().is_err(),
        "no jump or posture send while stunned"
    );
    accept(&mut bench, &request);
    movement_choice(&mut bench, Fix::WalkWhileWinded, false);
    bench.update();
    assert!(
        receiver.try_recv().is_err(),
        "turning the option off restores the hold"
    );
}

#[test]
fn unconscious_hp_holds_voluntary_motion_even_with_movement_departures() {
    for hp in [1, 0, -1] {
        let (mut bench, receiver) = walker();
        for fix in [
            Fix::WalkWhileWinded,
            Fix::MoveWhileFeigned,
            Fix::Fly,
            Fix::JesusMode,
        ] {
            movement_choice(&mut bench, fix, true);
        }
        bench.controls.choices.autorun = true;
        bench.keys.press(ActSet::of(&[Act::Jump]));
        bench.online.news([
            eq_client_core::WorldEvent::Inventory(
                eq_client_core::inventory::InventoryUpdate::Snapshot(Vec::new()),
            ),
            eq_client_core::WorldEvent::HitPoints {
                spawn_id: 7,
                current: hp,
                maximum: 23,
                items: eq_client_core::ItemHitPoints::LeftOut,
            },
        ]);
        bench.update();
        let commands: Vec<_> = receiver.try_iter().collect();
        if hp > 0 {
            assert!(!commands.is_empty(), "positive 1 HP is still awake");
        } else {
            assert!(commands.is_empty(), "unconscious HP {hp}: {commands:?}");
            let controls = &bench.controls;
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
    let keys = Keyboard::default();
    let intent = controls.intent(
        &keys,
        ActSet::of(&[Act::Forward, Act::Jump]),
        true,
        (0.0, 128.0),
        None,
    );
    assert!((intent.direction.length() - 1.0).abs() < 0.001);
    assert!(intent.direction.y > 0.7);
    let opposite = controls.intent(
        &keys,
        ActSet::of(&[Act::Jump, Act::Duck]),
        true,
        (0.0, 128.0),
        None,
    );
    assert!(opposite.direction.length() < f32::EPSILON);
    controls.choices.movement_options.run_speed_multiplier = RunSpeedMultiplier::MAX;
    let up = controls.intent(&keys, ActSet::of(&[Act::Jump]), true, (0.0, 128.0), None);
    assert!((up.direction.y * up.speed - 6.0).abs() < 0.001);
    let boosted = controls.intent(
        &keys,
        ActSet::of(&[Act::Forward, Act::Jump]),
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
    for (act, side) in [(Act::StrafeLeft, 1.0), (Act::StrafeRight, -1.0)] {
        let input = controls.intent(
            &Keyboard::default(),
            ActSet::of(&[Act::Forward, act]),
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
    let (mut bench, rx) = walker();
    movement_choice(&mut bench, Fix::Fly, true);
    bench.controls.granted.diagonal_rates = DiagonalRates {
        run: Some(3.0),
        walk: Some(1.5),
    };
    let keys = &mut bench.keys;
    keys.reset_all();
    keys.press(ActSet::of(&[Act::Forward]));
    keys.press(ActSet::of(&[Act::StrafeRight]));
    bench.update();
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
    accept(&mut bench, &combined);
    let keys = &mut bench.keys;
    keys.clear();
    keys.release(ActSet::of(&[Act::StrafeRight]));
    bench.update();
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
    let (mut bench, receiver) = walker();
    movement_choice(&mut bench, Fix::Fly, true);
    {
        let online = &mut bench.online;
        let mut player = online.world().player().unwrap().clone();
        player.position = world_position([0.0, 13.0, 0.0], 128.0);
        online.admit(11, player);
    }
    bench.controls.vertical.airborne = Some(AirborneController::default());
    bench.keys.reset_all();
    bench.update();
    assert!(receiver.try_recv().is_err(), "an idle flyer hovers");
    bench.keys.press(ActSet::of(&[Act::Jump]));
    bench.update();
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
    accept(&mut bench, &up);
    bench.keys.reset_all();
    bench.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(stop),
    }) = receiver.try_recv().expect("hover stop")
    else {
        panic!("unexpected command");
    };
    let stop = stamp.on(stop);
    assert!((stop.command.position.z - up.command.position.z).abs() < 0.001);
    accept(&mut bench, &stop);
    bench.keys.press(ActSet::of(&[Act::Duck]));
    bench.update();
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
    accept(&mut bench, &down);
    bench.keys.reset_all();
    movement_choice(&mut bench, Fix::Fly, false);
    bench.update();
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
    let (mut bench, receiver) = walker();
    movement_choice(&mut bench, Fix::Fly, true);
    bench.keys.press(ActSet::of(&[Act::Jump]));
    bench
        .online
        .news([eq_client_core::WorldEvent::ControlAnswer(Admitted {
            session_id: 11,
            event: ControlAnswer::Stun {
                revision: 1,
                state: eq_client_core::control::StunState::Stunned,
            },
        })]);
    bench.update();
    assert!(receiver.try_recv().is_err());
    movement_choice(&mut bench, Fix::WalkWhileWinded, true);
    bench.update();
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
    accept(&mut bench, &request);
    bench.controls.reset(None);
    bench.update();
    assert!(receiver.try_recv().is_err());
}

#[test]
fn toggling_flight_at_floor_contact_keeps_height_and_restores_ground_motion() {
    let (mut bench, receiver) = walker();
    movement_choice(&mut bench, Fix::Fly, true);
    bench.update();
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
    accept(&mut bench, &flying);
    movement_choice(&mut bench, Fix::Fly, false);
    bench.update();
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
        let (mut bench, receiver) = walker();
        bench.qol.run_speed_multiplier = RunSpeedMultiplier::from_percent(140).unwrap();
        for fix in [Fix::WalkWhileWinded, Fix::Fly, Fix::JesusMode] {
            movement_choice(&mut bench, fix, true);
        }
        match state {
            0 => bench.controls.reset(None),
            1 => bench.online.connect(false),
            _ => bench
                .online
                .news([eq_client_core::WorldEvent::Death(eq_client_core::Death {
                    spawn_id: 7,
                    killer_id: 0,
                    corpse_id: 0,
                    bind_zone_id: 0,
                    corpse_name: None,
                })]),
        }
        bench.update();
        assert!(receiver.try_recv().is_err(), "state {state}");
        assert!(bench.controls.granted.speed.is_none());
    }
}

#[test]
fn stun_pauses_autorun_and_discards_queued_input_without_banking_distance() {
    let (mut bench, receiver) = walker();
    bench.keys.reset_all();
    {
        let controls = &mut bench.controls;
        controls.choices.autorun = true;
        controls.vertical.jump = Some(Instant::now());
        controls.vertical.crouch = Some(Crouch::Until(Instant::now()));
        controls.turn.facing = Some(256.0);
        controls.sample.taps.0.push((FORWARD_KEY, Instant::now()));
    }
    let update = |bench: &mut Bench, revision, state| {
        let online = &mut bench.online;
        online.news([eq_client_core::WorldEvent::ControlAnswer(Admitted {
            session_id: 11,
            event: ControlAnswer::Stun { revision, state },
        })]);
    };
    update(&mut bench, 1, eq_client_core::control::StunState::Stunned);
    bench.update();
    assert!(receiver.try_recv().is_err());
    let controls = &bench.controls;
    assert!(controls.granted.speed.is_some());
    assert!(
        controls.choices.autorun
            && controls.vertical.jump.is_none()
            && controls.vertical.crouch.is_none()
    );
    assert!(controls.sample.taps.0.is_empty() && controls.turn.facing.is_none());
    bench.keys.reset_all();
    update(&mut bench, 2, eq_client_core::control::StunState::Clear);
    bench.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(resumed),
    }) = receiver.try_recv().expect("autorun should resume")
    else {
        panic!("unexpected command");
    };
    let resumed = stamp.on(resumed);
    assert!(resumed.command.position.x.hypot(resumed.command.position.y) <= 0.601);
    assert!(bench.controls.choices.autorun);
    accept(&mut bench, &resumed);
    // A whole stun can pass between render frames. Its revision still
    // withdraws intent accumulated before the session's interruption.
    {
        let controls = &mut bench.controls;
        controls.vertical.jump = Some(Instant::now());
        controls.sample.last_accepted = Instant::now()
            .checked_sub(Duration::from_millis(150))
            .unwrap();
    }
    update(&mut bench, 3, eq_client_core::control::StunState::Stunned);
    update(&mut bench, 4, eq_client_core::control::StunState::Clear);
    bench.update();
    let controls = &bench.controls;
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
    let (mut bench, receiver) = walker();
    let update = |bench: &mut Bench, revision, state| {
        let online = &mut bench.online;
        online.news([eq_client_core::WorldEvent::ControlAnswer(Admitted {
            session_id: 11,
            event: ControlAnswer::Stun { revision, state },
        })]);
    };
    update(&mut bench, 1, eq_client_core::control::StunState::Stunned);
    bench.update();
    assert!(receiver.try_recv().is_err());
    update(&mut bench, 2, eq_client_core::control::StunState::Clear);
    bench.update();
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
    let (mut bench, receiver) = walker();
    {
        let online = &mut bench.online;
        let mut player = online.world().player().unwrap().clone();
        player.position = world_position([0.0, 53.0, 0.0], 0.0);
        online.admit(11, player);
        online.news([eq_client_core::WorldEvent::ControlAnswer(Admitted {
            session_id: 11,
            event: ControlAnswer::Stun {
                revision: 1,
                state: eq_client_core::control::StunState::Stunned,
            },
        })]);
    }
    {
        let controls = &mut bench.controls;
        controls.vertical.airborne = Some(AirborneController::default());
        controls.choices.autorun = true;
        controls.sample.last_accepted = Instant::now()
            .checked_sub(Duration::from_millis(150))
            .unwrap();
    }
    bench.update();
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
        crate::Drawn::IDENTITY,
        super::Segment {
            to: crate::Drawn::from_xyz(10.0, 0.0, 0.0),
            span: 0.1,
            snap: false,
            follow_heading: false,
            pose: None,
        },
    );
    let mut transform = crate::Drawn::from_scale(glam::Vec3::splat(2.0));
    visual.advance(0.05, &mut transform);
    assert!((transform.translation.x - 5.0).abs() < 0.001);
    visual.advance(1.0, &mut transform);
    assert_eq!(transform.translation, visual.to.translation);
    assert_eq!(transform.scale, glam::Vec3::splat(2.0));
}

#[test]
fn each_sample_plays_over_the_span_it_covers_in_turn() {
    use glam::Vec3;
    let mut controls = super::Controls {
        sample: super::SampleControls {
            sent_span: super::MAX_CYCLE,
            ..Default::default()
        },
        ..super::Controls::default()
    };
    controls.display_sample(
        crate::Drawn::IDENTITY,
        eq_client_core::world_position([10.0, 0.0, 0.0], 0.0),
    );
    // The next is accepted while the first still plays: it waits.
    controls.sample.sent_span = 0.1;
    controls.display_sample(
        crate::Drawn::from_xyz(4.0, 0.0, 0.0),
        eq_client_core::world_position([14.0, 0.0, 0.0], 0.0),
    );
    let visual = controls.display.visual.as_mut().unwrap();
    assert!((visual.duration - super::MAX_CYCLE).abs() < f32::EPSILON);
    let mut shown = crate::Drawn::IDENTITY;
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
    let shown = RefCell::new(crate::Drawn::IDENTITY);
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
    let (mut bench, receiver) = standing_jump(InstalledClient::EqMac);
    bench.update();
    bench.update();
    let earlier = Instant::now()
        .checked_sub(Duration::from_millis(1))
        .unwrap();
    bench.controls.vertical.crouch = Some(Crouch::Until(earlier));
    bench.update();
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
    let velocity = bench
        .controls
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
        crate::Drawn::IDENTITY,
        eq_client_core::world_position([10.0, 0.0, 0.0], 0.0),
    );
    assert!(controls.display.visual.is_some());
    controls.reset(None);
    assert!(controls.display.visual.is_none());
}

#[test]
fn a_new_facing_shows_at_once_while_a_key_turn_eases() {
    use glam::Quat;
    let facing = |heading| Quat::from_rotation_y(eq_client_core::render_heading(heading));
    let start = crate::Drawn::from_rotation(facing(0.0));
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
fn throttled_taps_survive_until_one_sample_but_not_a_text_field_or_expiry() {
    const MOVING: ActSet = eq_client_core::movement::keys::Act::MOVING;
    let start = Instant::now();
    let mut keys = Keyboard::default();
    let mut taps = TapBuffer::default();
    let down = |keys: Keyboard| keys.holding(ActSet::NONE).requested();
    keys.press(ActSet::of(&[Act::Back]));
    keys.release(ActSet::of(&[Act::Back]));
    taps.observe(&keys, MOVING, true, start);
    keys.clear();
    taps.observe(&keys, MOVING, true, start + Duration::from_millis(100));
    assert!(down(taps.take(&keys)));
    assert!(!down(taps.take(&keys)));

    keys.press(ActSet::of(&[Act::Back]));
    keys.release(ActSet::of(&[Act::Back]));
    taps.observe(&keys, MOVING, true, start);
    keys.clear();
    taps.observe(&keys, MOVING, false, start + Duration::from_millis(1));
    assert!(!down(taps.take(&keys)));

    keys.press(ActSet::of(&[Act::Back]));
    keys.release(ActSet::of(&[Act::Back]));
    taps.observe(&keys, MOVING, true, start);
    keys.clear();
    taps.observe(&keys, MOVING, true, start + Duration::from_millis(250));
    assert!(!down(taps.take(&keys)));
}

#[test]
fn each_client_falls_by_its_own_physics() {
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
}

/// The samples and the shoreline hop's plan ask this one limit.
#[test]
fn a_sample_spans_the_full_cycle_only_while_moving_and_not_just_handed_back() {
    let mut controls = Controls::default();
    for (moving, handed_back, limit) in [
        (false, false, START_CYCLE_DURATION),
        (false, true, START_CYCLE_DURATION),
        (true, true, START_CYCLE_DURATION),
        (true, false, MAX_CYCLE_DURATION),
    ] {
        controls.sample.moving = moving;
        controls.ground.cold_handback = handed_back;
        assert_eq!(controls.span_limit(), limit, "{moving} {handed_back}");
    }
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
    let (mut bench, receiver) = walker();
    let keys = &mut bench.keys;
    keys.reset_all();
    keys.press(ActSet::of(&[Act::TurnLeft]));
    bench.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(first),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected the first key turn");
    };
    let first = stamp.on(first);
    accept(&mut bench, &first);
    let now = Instant::now();
    {
        let controls = &mut bench.controls;
        controls.sample.last_accepted = now;
        controls.sample.last_sent = now.checked_sub(Duration::from_millis(40));
        controls.turn.turn_held = Some((true, now.checked_sub(Duration::from_millis(40)).unwrap()));
    }
    bench.keys.reset_all();
    bench.update();
    assert!(receiver.try_recv().is_err());
    assert!(bench.controls.turn.released_turn > 0.0);
    bench.controls.sample.last_accepted = now.checked_sub(Duration::from_millis(100)).unwrap();
    bench.update();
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
        bench.controls.turn.released_turn.to_bits(),
        0.0_f32.to_bits()
    );
    accept(&mut bench, &released);
    bench.update();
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

/// The bench of [`bench`] for this installed client, the player standing
/// still on its floor where the session takes jumps, holding Jump.
pub(super) fn standing_jump(client: InstalledClient) -> (Bench, mpsc::Receiver<ClientCommand>) {
    let (mut bench, _) = walker();
    let receiver = bench.queue(16);
    bench.client = client;
    bench.controls.vertical.airborne = Some(AirborneController::default());
    let state = &mut bench.online;
    let player = state.world().player().unwrap().clone();
    state.news([eq_client_core::WorldEvent::Entered {
        capabilities: eq_client_core::Capability::ALL.to_vec(),
        choices: Vec::new(),
        session_id: 11,
        zone: "qeytoqrg".into(),
        player: Box::new(player),
        far_clip: None,
        server: eq_client_core::server_rules::Server::EqEmu,
        zone_id: 0,
    }]);
    state.connect(true);
    let keys = &mut bench.keys;
    keys.reset_all();
    keys.press(ActSet::of(&[Act::Jump]));
    (bench, receiver)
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
            let (mut bench, receiver) = standing_jump(client);
            report_posture(&mut bench, posture);
            bench.update();
            bench.update();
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
            let controls = &bench.controls;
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
        let (mut bench, receiver) = standing_jump(client);
        bench
            .online
            .news([eq_client_core::WorldEvent::FeignHeld(true)]);
        let before = Instant::now();
        bench.update();
        assert_eq!(stances_and_jump(&receiver), (Vec::new(), false));
        let Some(Crouch::Until(due)) = bench.controls.vertical.crouch else {
            panic!("{client:?}: the crouch waits");
        };
        let wait = client.standing_jump_crouch().unwrap();
        assert!(due >= before + wait, "{client:?}: no faster jump");
        // Held through the crouch, nothing goes.
        bench.update();
        assert_eq!(stances_and_jump(&receiver), (Vec::new(), false));
        // Once it is over the jump goes alone.
        let earlier = Instant::now()
            .checked_sub(Duration::from_millis(1))
            .unwrap();
        bench.controls.vertical.crouch = Some(Crouch::Until(earlier));
        bench.update();
        assert_eq!(stances_and_jump(&receiver), (Vec::new(), true));
    }
}

/// Once the session says the feign ended, the crouch reports its duck
/// and stand again, as without one.
#[test]
fn a_jump_after_the_held_feign_ended_crouches_as_ever() {
    let (mut bench, receiver) = standing_jump(InstalledClient::Titanium);
    bench.online.news([
        eq_client_core::WorldEvent::FeignHeld(true),
        eq_client_core::WorldEvent::FeignHeld(false),
    ]);
    bench.update();
    assert_eq!(stances_and_jump(&receiver), (vec![Posture::Ducking], false));
}

/// Without Move While Feigned a feign lies the player down, and a lying
/// player's jump stays blocked (read R19 c).
#[test]
fn a_feigned_player_who_lies_does_not_jump() {
    let (mut bench, receiver) = standing_jump(InstalledClient::Titanium);
    report_posture(&mut bench, eq_client_core::PostureState::Lying);
    bench.update();
    bench.update();
    assert_eq!(stances_and_jump(&receiver), (Vec::new(), false));
    assert_eq!(bench.controls.vertical.crouch, None);
}

#[test]
fn a_mac_era_jump_from_standing_still_crouches_once_then_goes() {
    let (mut bench, receiver) = standing_jump(InstalledClient::EqMac);
    bench.update();
    assert_eq!(stances_and_jump(&receiver), (vec![Posture::Ducking], false));
    report_posture(&mut bench, eq_client_core::PostureState::Ducking);
    // Jump held through the crouch asks nothing more.
    bench.update();
    assert_eq!(stances_and_jump(&receiver), (Vec::new(), false));
    // Once the crouch is over: stand, and the sample carries the jump.
    let earlier = Instant::now()
        .checked_sub(Duration::from_millis(1))
        .unwrap();
    bench.controls.vertical.crouch = Some(Crouch::Until(earlier));
    bench.update();
    assert_eq!(stances_and_jump(&receiver), (vec![Posture::Standing], true));
    let controls = &bench.controls;
    assert!(controls.vertical.airborne.as_ref().unwrap().velocity() > 0.0);
    assert_eq!(controls.vertical.crouch, None);
}

#[test]
fn a_titanium_jump_from_standing_still_crouches_first_too() {
    // Titanium crouches with no forward input as well (0x4acb42-0x4acb50).
    let (mut bench, receiver) = standing_jump(InstalledClient::Titanium);
    bench.update();
    assert_eq!(stances_and_jump(&receiver), (vec![Posture::Ducking], false));
    assert!(matches!(
        bench.controls.vertical.crouch,
        Some(Crouch::Until(_))
    ));
}

#[test]
fn a_jump_from_standing_still_drops_when_the_windup_duck_cannot_be_posted() {
    for client in [InstalledClient::Titanium, InstalledClient::EqMac] {
        let (mut bench, _) = standing_jump(client);
        // A full ordinary command queue refuses the duck synchronously.
        // No receiver is waiting on this zero-capacity channel.
        let receiver = bench.queue(0);
        bench.update();
        assert_eq!(stances_and_jump(&receiver), (Vec::new(), false));
        let controls = &bench.controls;
        assert_eq!(
            (controls.vertical.crouch, controls.vertical.jump),
            (None, None)
        );
        assert_eq!(controls.sample.held, Some(Held::Refused));
        // Releasing Jump and making the queue available cannot revive
        // the dropped request on a later frame.
        bench.keys.reset_all();
        let receiver = bench.queue(16);
        bench.update();
        assert_eq!(stances_and_jump(&receiver), (Vec::new(), false));
        let controls = &bench.controls;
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
        ..Default::default()
    };
    let mut keys = Keyboard::default();
    // On, with nothing held, and with the keyboard elsewhere.
    for focused in [true, false] {
        let intent = controls.intent(&keys, ActSet::NONE, focused, (0.0, 0.0), None);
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
    keys.press(ActSet::of(&[Act::TurnLeft]));
    let intent = controls.intent(&keys, ActSet::NONE, true, (0.0, 0.0), None);
    assert!(intent.direction != Vec3::ZERO && intent.turn != 0.0);
    // Back wins while held.
    keys.press(ActSet::of(&[Act::Back]));
    let intent = controls.intent(&keys, ActSet::NONE, true, (0.0, 0.0), None);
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
        ..Default::default()
    };
    let mut keys = Keyboard::default();
    keys.press(ActSet::of(&[Act::Forward]));
    keys.release(ActSet::of(&[Act::Forward]));
    assert!(!keys.held(Act::Forward));
    assert_ne!(
        controls
            .intent(&keys, ActSet::NONE, true, (0.0, 0.0), None)
            .direction,
        Vec3::ZERO
    );
    assert_eq!(
        controls
            .intent(&keys, ActSet::NONE, false, (0.0, 0.0), None)
            .direction,
        Vec3::ZERO
    );
    keys.clear();
    assert_eq!(
        controls
            .intent(&keys, ActSet::NONE, true, (0.0, 0.0), None)
            .direction,
        Vec3::ZERO
    );
    keys.press(ActSet::of(&[Act::Back]));
    keys.release(ActSet::of(&[Act::Back]));
    assert_eq!(
        controls
            .intent(&keys, ActSet::NONE, true, (0.0, 0.0), None)
            .mode,
        MovementMode::Backward
    );
    assert!(!keys.held(Act::Back));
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

/// The bench most of these tests start from: a player on a level floor at the
/// origin, looking along heading 384 with the key that moves along the
/// camera's heading held, whose next sample is due.
pub(crate) fn walker() -> (Bench, mpsc::Receiver<ClientCommand>) {
    let mut bench = Bench::new(
        CollisionWorld::new(flat_surface(0.0)).unwrap(),
        Vec3::new(0.0, 3.0, 0.0),
        0.0,
    );
    bench.viewing.yaw = behind(eq_client_core::render_heading(384.0));
    bench.online.admit(
        11,
        eq_client_core::PlayerState {
            size: 0.0,
            position: world_position([0.0, 3.0, 0.0], 0.0),
            ..session::player(7)
        },
    );
    bench.drawn = Drawn {
        translation: Vec3::new(0.0, 3.0, 0.0),
        ..Drawn::default()
    };
    bench.look = None;
    bench.aim = None;
    bench.auto.duck = true;
    bench.auto.stand = true;
    bench.controls.test.now = None;
    bench.hold(&[Act::CameraForward]);
    let receiver = bench.queue(2);
    (bench, receiver)
}

pub(crate) fn age_pending(bench: &mut Bench) -> Instant {
    let created = Instant::now().checked_sub(MOVE_RESULT_WAIT).unwrap();
    bench.controls.sample.pending.as_mut().unwrap().created = created;
    created
}

fn scripted_drop_bench(
    allowed: bool,
    enabled: bool,
    walk: bool,
) -> (Bench, mpsc::Receiver<ClientCommand>, Vec3) {
    let (mut bench, receiver) = walker();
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
    bench.collision = CollisionWorld::new(
        flat_surface(0.0)
            .map(|triangle| triangle.map(|[x, y, z]| [x * 10., y, z * 10.]))
            .into_iter()
            .chain(upper),
    )
    .unwrap();
    // The footprint still has support, but this first actual input, at its
    // slowest too, leaves it. Merely crossing the center is harmless.
    let start = Vec3::new(0.0, 56.0, 0.39);
    assert!(bench.collision.support(start - Vec3::Y * 3.0).is_some());
    bench.drawn.translation = start;
    let mut player = bench.online.world().player().unwrap().clone();
    player.position = world_position(start.to_array(), 384.0);
    bench.online.admit(11, player);
    bench.online.enabled = enabled;
    bench.client = InstalledClient::Titanium;
    bench.controls.vertical.airborne = Some(AirborneController::default());
    bench.script = BenchScript {
        active: true,
        steers: true,
        acts: ActSet::of(&[Act::Forward]),
        walk: if walk {
            crate::bench::ScriptWalk::Own
        } else {
            crate::bench::ScriptWalk::None
        },
        drops: Some((std::sync::Arc::new(()), allowed)),
        ..BenchScript::default()
    };
    (bench, receiver, start)
}

fn assert_scripted_drop_sample(allowed: bool, enabled: bool) {
    for walk in [false, true] {
        let (mut bench, receiver, start) = scripted_drop_bench(allowed, enabled, walk);
        bench.update();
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
        let controls = &bench.controls;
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

/// Tilts the character's look by `pitch` radians, upward positive, as
/// the look keys do.
fn look_up(bench: &mut Bench, pitch: f32) {
    bench.viewing.look = pitch;
}

fn stationary_airborne_bench() -> (Bench, mpsc::Receiver<ClientCommand>) {
    let (mut bench, receiver) = walker();
    bench.controls.vertical.airborne = Some(AirborneController::default());
    bench.keys.reset_all();
    (bench, receiver)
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

    let (mut bench, receiver) = stationary_airborne_bench();
    bench.collision = terrain;
    bench.body = body;
    let mut player = session::player(7);
    player.position = admitted_position;
    bench.online.admit(12, player);
    bench.update();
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

    let online = &bench.online;
    assert_eq!(online.world().player().unwrap().position, admitted_position);
    assert_eq!(
        online.server_placement().unwrap().position,
        admitted_position
    );
}

fn rof2_placement_bench() -> (Bench, mpsc::Receiver<ClientCommand>) {
    let (mut bench, receiver) = stationary_airborne_bench();
    bench.client = InstalledClient::Rof2;
    (bench, receiver)
}

#[test]
fn an_unsupported_server_placement_holds_fall_until_a_fresh_correction() {
    let (mut bench, receiver) = rof2_placement_bench();
    let mut player = session::player(7);
    player.position = world_position([0.0, -5.25, 0.0], 0.0);
    bench.online.admit(12, player);
    bench.update();
    assert_eq!(bench.controls.sample.held, Some(Held::PlacementBlocked));
    assert!(receiver.try_recv().is_err());

    // A new authoritative sample still on the wrong side of the floor
    // holds independently and remains the visible server evidence.
    let below = world_position([0.0, -5.0, 0.0], 0.0);
    bench.online.place(below);
    bench.update();
    let online = &bench.online;
    assert_eq!(online.server_placement().unwrap().position, below);
    assert_eq!(online.world().player().unwrap().position, below);
    assert_eq!(bench.controls.sample.held, Some(Held::PlacementBlocked));
    assert!(receiver.try_recv().is_err());

    // The same admitted player is subsequently placed above the floor.
    // A high valid placement must still emit the ordinary fall.
    let above = world_position([0.0, 12.0, 0.0], 0.0);
    bench.online.place(above);
    bench.controls.vertical.climb_sent = Some((
        12,
        eq_client_assets::falls::TITANIUM.walk_climb(eq_client_assets::falls::EdgeBody {
            race: 1,
            stand_height: 3.0,
            size: 6.0,
            lifted: true,
        }),
    ));
    bench.update();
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
    assert_eq!(bench.online.server_placement().unwrap().position, above);
}

#[test]
fn a_held_placement_rechecks_for_a_new_landing_surface() {
    use eq_client_core::movement::CollisionMesh;

    let (mut bench, receiver) = rof2_placement_bench();
    let placed = world_position([0.0, -5.0, 0.0], 0.0);
    bench.online.place(placed);
    let body = bench.body;
    let server = bench.online.server_placement();
    let mut check = placement::Check::default();
    // Seed the hold using the production check with a due timestamp so
    // the next input frame can retry without a sleep in the fixture.
    let held_at = Instant::now().checked_sub(Duration::from_secs(1)).unwrap();
    {
        let mut said = Vec::new();
        let collision = &bench.collision;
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
    bench.controls.sample.placement = check;
    bench.collision.set_door_obstacles(vec![(
        7,
        std::sync::Arc::new(CollisionMesh::new(flat_surface(-15.0)).unwrap()),
    )]);
    bench.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(fall),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected an ordinary fall toward the new collider");
    };
    assert_eq!(fall.mode, MovementMode::Fall);
    assert!(fall.position.z < placed.z);
    let online = &bench.online;
    assert_eq!(online.server_placement().unwrap().position, placed);
}

#[test]
fn a_withdrawn_movement_grant_takes_precedence_over_a_placement_hold() {
    let (mut bench, receiver) = rof2_placement_bench();
    let placed = world_position([0.0, -5.0, 0.0], 0.0);
    bench.online.place(placed);
    bench.update();
    assert_eq!(bench.controls.sample.held, Some(Held::PlacementBlocked));
    {
        let controls = &mut bench.controls;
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
    bench.update();
    assert_eq!(bench.controls.sample.held, Some(Held::Withdrawn));
    assert!(receiver.try_recv().is_err());
    let online = &bench.online;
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

#[derive(Clone)]
pub(crate) struct Pool {
    pub(crate) top: f32,
    pub(crate) liquid: Liquid,
}

impl Liquids for Pool {
    fn body_region(&self, origin: Vec3) -> Option<u8> {
        Some(if self.liquid_at(origin).is_some() {
            5
        } else {
            0
        })
    }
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
    fn within(&self, low: Vec3, _: Vec3) -> Option<Box<dyn Liquids>> {
        (low.y <= self.top).then(|| Box::new(self.clone()) as _)
    }
}

/// Water below 0 on the near side of a rim at x = 0, as a zone's pool
/// region stops at its wall, and as far as this from it.
#[derive(Clone)]
pub(crate) struct RimPool(pub f32);

impl RimPool {
    fn wet(&self, point: Vec3) -> bool {
        point.y < 0.0 && self.holds(point.x)
    }
    fn holds(&self, x: f32) -> bool {
        x < 0.0 && x > -self.0
    }
}

impl Liquids for RimPool {
    fn body_region(&self, origin: Vec3) -> Option<u8> {
        Some(if self.wet(origin) { 5 } else { 0 })
    }
    fn surface_water_identity(&self, origin: Vec3) -> Option<usize> {
        self.wet(origin).then_some(0)
    }
    fn surface_region(&self, point: Vec3) -> Option<SurfaceRegion> {
        Some(if self.wet(point) {
            SurfaceRegion::Water
        } else {
            SurfaceRegion::Air
        })
    }
    fn surface_segment(&self, _: Vec3, _: Vec3, water: SurfaceRegion) -> bool {
        water == SurfaceRegion::Water
    }
    fn surface_water_below(
        &self,
        origin: Vec3,
        bottom: f32,
        _: SurfaceRegion,
        _: usize,
    ) -> Option<f32> {
        (self.holds(origin.x) && origin.y > 0.0 && bottom < 0.0).then_some(0.0)
    }
    fn liquid_at(&self, point: Vec3) -> Option<Liquid> {
        self.wet(point).then_some(Liquid::Water)
    }
    fn segment_known(&self, _: Vec3, _: Vec3) -> bool {
        true
    }
    fn passes_through(&self, from: Vec3, to: Vec3, liquid: Liquid) -> bool {
        liquid == Liquid::Water
            && (0..=256_u16).any(|i| self.wet(from.lerp(to, f32::from(i) / 256.0)))
    }
    fn first_outside(&self, from: Vec3, to: Vec3, liquid: Liquid) -> Option<std::ops::Range<f64>> {
        if liquid != Liquid::Water {
            return Some(0.0..1.0);
        }
        (0..=1024)
            .map(|i| f64::from(i) / 1024.0)
            .find(|&t| !self.wet(from.as_dvec3().lerp(to.as_dvec3(), t).as_vec3()))
            .map(|t| t..1.0)
    }
    fn water_surface_exit(&self, from: Vec3, to: Vec3) -> bool {
        self.wet(from) && !self.wet(to) && to.y >= 0.0
    }
    fn liquid_surface(&self, top: Vec3, bottom: f32) -> Option<(f32, Liquid)> {
        (self.holds(top.x) && top.y > 0.0 && bottom < 0.0).then_some((0.0, Liquid::Water))
    }
    fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn Liquids>> {
        Some(Box::new(self.clone()))
    }
}

/// A pool whose floor is at -8, with a rim at x = 0 rising to `rim`.
fn rim_pool(rim: f32) -> CollisionWorld {
    let quad = |a, b, c, d| [[a, b, c], [a, c, d]];
    let mut triangles = Vec::from(quad(
        [-20.0, -8.0, -200.0],
        [-20.0, -8.0, 200.0],
        [0.0, -8.0, 200.0],
        [0.0, -8.0, -200.0],
    ));
    triangles.extend(quad(
        [0.0, rim, -200.0],
        [0.0, rim, 200.0],
        [300.0, rim, 200.0],
        [300.0, rim, -200.0],
    ));
    triangles.extend(quad(
        [0.0, -8.0, -200.0],
        [0.0, -8.0, 200.0],
        [0.0, rim, 200.0],
        [0.0, rim, -200.0],
    ));
    CollisionWorld::new(triangles)
        .unwrap()
        .with_liquids(RimPool(f32::INFINITY))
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

/// What a Titanium session grants an unburdened level 50 player whose
/// swimming skill is 100.
fn swimmer_grant() -> eq_client_core::MotionCalibration {
    stance_grant(false)
}

/// The same player's speeds standing or ducked.
fn stance_grant(ducking: bool) -> eq_client_core::MotionCalibration {
    eq_network_game::movement::titanium_speeds(&eq_network_game::movement::SpeedState {
        run: 0.7,
        walk: 0.46,
        level: 50,
        hit_points: Some((500, 500)),
        rate: 0,
        weight: 0,
        capacity: 100,
        sneaking: false,
        ducking,
        zone_id: 1,
        swimming_skill: Some(100),
    })
    .motion
    .unwrap()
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
    let (mut bench, receiver) = walker();
    bench.collision = world;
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
    let grant = swimmer_grant();
    session.calibrate(grant, start).unwrap();
    {
        bench.online.place(placement);
        let (body, transform) = (&mut bench.body, &mut bench.drawn);
        body.feet_offset = 3.75;
        body.height = 7.5;
        transform.translation = origin;
        let camera = &mut bench.viewing;
        camera.yaw = crate::behind(eq_client_core::render_heading(heading));
        camera.look = pitch;
        let controls = &mut bench.controls;
        controls.granted.speed = Some(grant.units_per_second);
        controls.granted.swim = swim;
        controls.vertical.airborne = Some(AirborneController::default());
        let keys = &mut bench.keys;
        keys.reset_all();
        keys.press(ActSet::of(&[Act::CameraForward]));
    }
    let mut seen = Vec::new();
    for _ in 0..samples * 8 {
        now += Duration::from_millis(17);
        sample_clock(&mut bench, now);
        bench.update();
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
                accept_now(&mut bench, &request);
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

pub(super) fn accept_now(bench: &mut Bench, request: &Stamped<MovementRequest>) {
    let created = bench.controls.sample.pending.unwrap().created;
    bench
        .online
        .news([eq_client_core::WorldEvent::MotionAnswer(Admitted {
            session_id: request.stamp.session_id,
            event: MotionAnswer::Sent {
                created,
                position: request.command.position,
                refused: None,
            },
        })]);
    let drawn = bench.drawn;
    let controls = &mut bench.controls;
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
        (4.5, true),
        (6.0, true),
        (7.0, false),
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
fn a_swimmer_with_the_programs_body_climbs_a_bank_it_meets_at_an_angle() {
    // Rivervale's bank (local look, 12-22): a rim about 2.2 over the water.
    // The hop is over in half a second, so the body has to be its own width
    // off the bank as it leaves the water, and sliding along the bank must
    // not end its rise. The session bounds each push off the bank. The body
    // is dry on most frames of a slide, so the hop has to be tried on every
    // wet one: tried once a sample, some of these starts slid by for seconds.
    // A swimmer who misses one meets the bank again some 15 samples on; the
    // unluckiest of these starts needs a fifth.
    let radius = 1.78;
    let world = rim_pool(2.2)
        .with_body_sphere(eq_client_core::movement::BodySphere::new(radius, 3.75, 1.9))
        .with_body_room(
            eq_client_core::movement::HeadroomProbe {
                floor_radius: 0.375,
                ceiling_radius: radius,
                floor_bias: 0.001,
                floor_offset: 0.0,
                retreat: 0.001,
                permits_missing_floor: true,
                permits_missing_ceiling: true,
            },
            7.5,
            0.5,
        )
        .with_body_regions(1.9, false);
    for heading in [0.0, 30.0, 60.0, 75.0, 85.0, 452.0, 482.0] {
        for pitch in [0.1, 0.5, 1.0] {
            for off in [2.0, 3.0, 3.89, 4.97, 5.0, 6.86, 7.67, 8.0] {
                let seen = swim_from(
                    world.clone(),
                    Vec3::new(-off, -3.9, 0.0),
                    heading,
                    (Some(WET_SWIMMER), pitch),
                    75,
                )
                .unwrap_or_else(|error| panic!("{heading} {pitch} {off}: {error}"));
                assert!(
                    seen.iter()
                        .any(|(_, at, _)| at.x > 0.0 && (at.y - 2.2).abs() < 0.01),
                    "heading {heading}, pitch {pitch}, {off} off: {seen:?}"
                );
            }
        }
    }
}

#[test]
fn the_first_hop_clears_a_rim_four_units_over_the_water() {
    // The hop's first frame rises 0.7 and carries the soles clear in time to
    // keep the rest of the rise. Held at the surface it stops at about 3.3.
    let seen = swim_from(
        rim_pool(4.0),
        Vec3::new(-4.0, -3.9, 0.0),
        0.0,
        (Some(WET_SWIMMER), 0.1),
        24,
    )
    .unwrap();
    assert!(
        seen.iter()
            .any(|(_, at, _)| at.x > 0.0 && (at.y - 4.0).abs() < 0.01),
        "{seen:?}"
    );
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

fn liquid_pool(liquid: Liquid) -> CollisionWorld {
    CollisionWorld::new(flat_surface(-12.0))
        .unwrap()
        .with_liquids(Pool { top: 0.0, liquid })
}

/// Starts real follow input toward a grouped player to the right of
/// the fixture's camera-relative forward direction.
fn follow_to(bench: &mut Bench, origin: Vec3, distance: f32) {
    follow_kind_to(bench, origin, distance, eq_client_core::SpawnKind::Player);
}

fn follow_kind_to(bench: &mut Bench, origin: Vec3, distance: f32, kind: eq_client_core::SpawnKind) {
    use eq_client_core::{SpawnKind, SpawnState, WorldEvent, group::GroupUpdate};

    bench.keys.reset_all();
    {
        let online = &mut bench.online;
        online.place(world_position(
            origin.to_array(),
            eq_client_core::world_heading(std::f32::consts::FRAC_PI_2),
        ));
        online.spawn_entry(
            5,
            SpawnState {
                body_type: None,
                name: "Friend".into(),
                kind,
                race: 1,
                size: 6.0,
                pet_owner: None,
                position: world_position((origin + Vec3::X * distance).to_array(), 0.0),
                ..session::pet(5, 0)
            },
        );
        if kind == SpawnKind::Player {
            online.news([WorldEvent::Group(GroupUpdate::Members {
                leader: "Friend".into(),
                members: vec!["Friend".into()],
            })]);
        }
        online.select_target(Some(5));
    }
    bench.follow_asked = Some(FollowAsked);
}

#[test]
fn water_follow_crosses_from_land_and_keeps_swimming_while_typing() {
    check_water_follow(eq_client_core::SpawnKind::Player);
}

#[test]
fn npc_follow_crosses_water_and_keeps_swimming_while_typing() {
    check_water_follow(eq_client_core::SpawnKind::Npc);
}

fn check_water_follow(kind: eq_client_core::SpawnKind) {
    let (mut bench, receiver) = stationary_airborne_bench();
    // A short dry shelf ends above a deep pool. Follow must walk off,
    // fall into the mapped water, and retain its horizontal input.
    let shelf = [
        [[-20.0, 0.0, -20.0], [2.0, 0.0, 20.0], [2.0, 0.0, -20.0]],
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [2.0, 0.0, 20.0]],
    ];
    bench.collision = CollisionWorld::new(shelf.into_iter().chain(flat_surface(-12.0)))
        .unwrap()
        .with_liquids(Pool {
            top: 0.0,
            liquid: Liquid::Water,
        });
    follow_kind_to(&mut bench, Vec3::Y * 3.0, 60.0, kind);
    bench.typing = true;
    let mut saw_land = false;
    let mut saw_fall = false;
    let mut wet_samples = 0;
    for _ in 0..20 {
        let from = bench.online.world().player().unwrap().position;
        bench.update();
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
            let span = bench.controls.sample.sent_span;
            assert!(
                (moved.x - swim_speed(6.0) * span).abs() < 0.001,
                "{moved:?}"
            );
            assert!(
                moved.y.abs() < 0.001,
                "follow must not invent vertical input: {moved:?}"
            );
        }
        assert!(bench.controls.following.is_some());
        assert!(receiver.try_recv().is_err());
        accept(&mut bench, &request);
        if wet_samples == 3 {
            break;
        }
    }
    assert!(saw_land && saw_fall && wet_samples == 3);
}

#[test]
fn water_follow_stops_within_one_swim_frame_of_reach() {
    for keyboard_owner in ["game", "chat"] {
        let (mut bench, receiver) = walker();
        bench.collision = liquid_pool(Liquid::Water);
        // Both bodies' stand offsets plus follow's ordinary 15-unit
        // reach, with only 0.01 left before it should stop.
        let reach = 3.0 + eq_client_core::z_offset(1, 6.0) + 15.0;
        let origin = Vec3::new(0.0, -4.0, 0.0);
        follow_to(&mut bench, origin, reach + 0.01);
        bench.typing = keyboard_owner == "chat";
        bench.update();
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
        accept(&mut bench, &near);
        bench.update();
        let ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(stopped),
        }) = receiver.try_recv().expect("stop sample")
        else {
            panic!("expected movement");
        };
        let stopped = stamp.on(stopped);
        assert_eq!(stopped.command.position, near.command.position);
        assert!(bench.controls.following.is_some());
        accept(&mut bench, &stopped);
        bench.update();
        assert!(
            receiver.try_recv().is_err(),
            "being within reach stays still"
        );
    }
}

#[test]
fn water_follow_yields_to_manual_input_and_stops_when_the_target_leaves() {
    for manual in [false, true] {
        let (mut bench, receiver) = walker();
        bench.collision = liquid_pool(Liquid::Water);
        follow_to(&mut bench, Vec3::new(0.0, -4.0, 0.0), 60.0);
        bench.update();
        let ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(first),
        }) = receiver.try_recv().unwrap()
        else {
            panic!("expected following movement");
        };
        let first = stamp.on(first);
        accept(&mut bench, &first);
        if manual {
            {
                let camera = &mut bench.viewing;
                camera.yaw = std::f32::consts::FRAC_PI_2;
            }
            bench.keys.press(ActSet::of(&[Act::CameraForward]));
        } else {
            bench.online.news([eq_client_core::WorldEvent::Despawn(5)]);
        }
        bench.update();
        let ClientCommand::Step(Stamped {
            command: StepCommand::Move(next),
            ..
        }) = receiver.try_recv().expect("takeover or stop")
        else {
            panic!("expected movement");
        };
        assert!(bench.controls.following.is_none());
        if manual {
            let from = Vec3::from_array(eq_client_core::render_position(first.command.position));
            let to = Vec3::from_array(eq_client_core::render_position(next.position));
            let moved = to - from;
            let span = bench.controls.sample.sent_span;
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
    let (mut bench, receiver) = walker();
    bench.collision = liquid_pool(Liquid::Water);
    follow_to(&mut bench, Vec3::new(0.0, -4.0, 0.0), 60.0);
    bench.typing = true;
    for (revision, state) in [
        (1, eq_client_core::control::StunState::Stunned),
        (2, eq_client_core::control::StunState::Clear),
    ] {
        bench.controls.vertical.jump = Some(Instant::now());
        bench
            .online
            .news([eq_client_core::WorldEvent::ControlAnswer(Admitted {
                session_id: 11,
                event: ControlAnswer::Stun { revision, state },
            })]);
        bench.update();
        assert!(bench.controls.following.is_some());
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
    let (mut bench, receiver) = walker();
    bench.collision = liquid_pool(Liquid::Water);
    follow_to(&mut bench, Vec3::new(0.0, -4.0, 0.0), 60.0);
    bench.typing = true;
    bench.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(first),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected following movement");
    };
    let first = stamp.on(first);
    accept(&mut bench, &first);
    {
        let online = &mut bench.online;
        let player = online.world().player().unwrap().clone();
        let friend = online.world().spawn(5).unwrap().state.clone();
        online.admit(12, player);
        online.spawn_entry(5, friend);
    }
    bench.controls.vertical.climb_sent = Some((
        12,
        eq_client_assets::falls::TITANIUM.walk_climb(eq_client_assets::falls::EdgeBody {
            race: 1,
            stand_height: 3.0,
            size: 6.0,
            lifted: true,
        }),
    ));
    bench.update();
    assert!(bench.controls.following.is_none());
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
fn a_fresh_placement_between_a_bridge_and_mapped_liquid_can_fall() {
    for liquid in [Liquid::Water, Liquid::Lava] {
        let (mut bench, receiver) = stationary_airborne_bench();
        let bridge = CollisionWorld::new(flat_surface(0.0))
            .unwrap()
            .with_liquids(Pool { top: -9.0, liquid });
        bench.collision = bridge;
        let placed = world_position([0.0, -5.0, 0.0], 0.0);
        bench.online.place(placed);
        bench.update();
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
    let (mut bench, receiver) = walker();
    bench.collision = liquid_pool(Liquid::Water);
    look_up(&mut bench, 1.0);
    let placed = world_position([0.0, -4.0, 0.0], 0.0);
    bench.online.place(placed);
    bench.update();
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
    accept(&mut bench, &swim);

    let bank = world_position([0.0, 3.0, 0.0], 0.0);
    bench.online.place(bank);
    {
        let controls = &mut bench.controls;
        controls.reset(Some(6.0));
        controls.sample.last_accepted = Instant::now()
            .checked_sub(Duration::from_millis(100))
            .unwrap();
    }
    bench.update();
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
fn one_stroke(bench: &mut Bench, receiver: &mpsc::Receiver<ClientCommand>) -> (f32, f32, f32) {
    bench.collision = liquid_pool(Liquid::Water);
    let placed = world_position([0.0, -4.0, 0.0], 0.0);
    bench.online.place(placed);
    bench.update();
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
    let span = bench.controls.sample.sent_span;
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
        let (mut bench, receiver) = walker();
        look_up(&mut bench, pitch);
        let (moved, up, span) = one_stroke(&mut bench, &receiver);
        let level = swim_speed(6.0) * span;
        // Never past the level stroke's reach on any pitch (6.390).
        assert!(moved <= level + 0.001, "{pitch}: {moved} > {level}");
        assert!((up - level * pitch.sin()).abs() < 0.001, "{pitch}: {up}");
        assert_eq!(up > 0.001, rises, "{pitch}");
    }
}

pub(crate) const WET_SWIMMER: eq_client_core::movement::SwimCalibration =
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
        let (mut bench, receiver) = walker();
        bench.controls.granted.swim = Some(WET_SWIMMER);
        look_up(&mut bench, pitch);
        bench.collision = liquid_pool(Liquid::Water);
        let placed = world_position([0.0, -4.0, 0.0], 0.0);
        bench.online.place(placed);
        bench.update();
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
        let span = bench.controls.sample.sent_span;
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
    let (mut bench, receiver) = walker();
    bench.controls.granted.swim = Some(WET_SWIMMER);
    bench.keys.reset_all();
    bench.collision = liquid_pool(Liquid::Water);
    let placed = world_position([0.0, -4.0, 0.0], 0.0);
    bench.online.place(placed);
    bench.update();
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
    let span = bench.controls.sample.sent_span;
    let (_, y) = wet_expected(eq_client_core::movement::water::WetInput::default(), span);
    assert!(y < 0.0 && (moved.y - y).abs() < 1e-4, "{} vs {y}", moved.y);
    assert!(Vec2::new(moved.x, moved.z).length() < 1e-5);
}

/// One production movement sample with residual eastward water velocity
/// and a body facing away from that drift. Only the chosen input is held.
fn wet_drift_sample(
    turn: Option<Act>,
    forward: bool,
    autorun: bool,
    water: bool,
) -> (MovementRequest, f32) {
    let (mut bench, receiver) = walker();
    if water {
        bench.collision = liquid_pool(Liquid::Water);
    }
    let placed = world_position([0.0, if water { -4.0 } else { 3.0 }, 0.0], 64.0);
    bench.online.place(placed);
    {
        let controls = &mut bench.controls;
        controls.granted.swim = Some(WET_SWIMMER);
        controls.choices.autorun = autorun;
        controls.water.wet =
            eq_client_core::movement::water::WetVelocity::from_units_per_second([0.0, 6.0], 0.0);
        controls.sample.last_accepted = Instant::now()
            .checked_sub(Duration::from_millis(100))
            .unwrap();
    }
    {
        let keys = &mut bench.keys;
        keys.reset_all();
        if let Some(turn) = turn {
            keys.press(ActSet::of(&[turn]));
        }
        if forward {
            keys.press(ActSet::of(&[Act::Forward]));
        }
    }
    bench.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(sample),
        ..
    }) = receiver.try_recv().expect("a drift/control proposal")
    else {
        panic!("expected movement");
    };
    assert!(receiver.try_recv().is_err());
    let span = bench.controls.sample.sent_span;
    (sample, span)
}

#[test]
fn wet_drift_does_not_override_turn_only_facing() {
    for (key, sign) in [(Act::TurnLeft, 1.0), (Act::TurnRight, -1.0)] {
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
        let (sample, _) = wet_drift_sample(Some(Act::TurnLeft), forward, autorun, true);
        assert_eq!(sample.mode, MovementMode::Swim);
        assert!((sample.position.heading - (64.0 + 20.0 / 60.0)).abs() < 0.001);
        assert!(sample.position.x.hypot(sample.position.y) > 0.01);
    }
}

#[test]
fn wet_drift_does_not_change_dry_turn_or_forward_controls() {
    for (forward, autorun) in [(false, false), (true, false), (false, true)] {
        let (sample, span) = wet_drift_sample(Some(Act::TurnLeft), forward, autorun, false);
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
    let (mut bench, receiver) = walker();
    bench.controls.granted.swim = Some(WET_SWIMMER);
    look_up(&mut bench, std::f32::consts::FRAC_PI_2);
    bench.collision = liquid_pool(Liquid::Water);
    let placed = world_position([0.0, -2.0, 0.0], 0.0);
    bench.online.place(placed);
    {
        let controls = &mut bench.controls;
        controls.vertical.airborne = Some(AirborneController::default());
        controls.water.wet =
            eq_client_core::movement::water::WetVelocity::from_units_per_second([0.0, 0.0], 30.0);
        controls.sample.last_accepted = Instant::now()
            .checked_sub(Duration::from_millis(100))
            .unwrap();
    }
    bench.update();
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
    let controls = &bench.controls;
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
    let (mut bench, receiver) = walker();
    bench.look = Some(Look {
        held: true,
        ..Default::default()
    });
    let (_, up, _) = one_stroke(&mut bench, &receiver);
    assert!(up.abs() < 0.001, "{up}");
}

#[test]
fn a_jump_in_water_strokes_up_for_half_a_second() {
    let (mut bench, receiver) = walker();
    bench.keys.press(ActSet::of(&[Act::Jump]));
    let (moved, up, span) = one_stroke(&mut bench, &receiver);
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
    let (mut bench, receiver) = walker();
    let arm = |bench: &mut Bench, session| {
        let controls = &mut bench.controls;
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
    let next_move = |bench: &mut Bench, session| {
        bench.update();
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
    bench.collision = liquid_pool(eq_client_core::movement::Liquid::Water);
    arm(&mut bench, 11);
    movement_choice(&mut bench, Fix::JesusMode, true);
    let walking = next_move(&mut bench, 11);
    assert_eq!(walking.command.mode, MovementMode::Forward);
    assert!((walking.command.position.z - 3.0).abs() < 0.001);
    assert!(walking.command.position.x < -0.01);
    assert!(walking.command.position.x.hypot(walking.command.position.y) < 0.61);
    accept(&mut bench, &walking);

    movement_choice(&mut bench, Fix::JesusMode, false);
    let falling = next_move(&mut bench, 11);
    assert_eq!(falling.command.mode, MovementMode::Fall);
    assert!(falling.command.position.z < walking.command.position.z);
    accept(&mut bench, &falling);

    movement_choice(&mut bench, Fix::JesusMode, true);
    let submerged = world_position([0.0, -4.0, 0.0], 0.0);
    bench.online.place(submerged);
    arm(&mut bench, 11);
    let swimming = next_move(&mut bench, 11);
    assert_eq!(swimming.command.mode, MovementMode::Swim);
    assert!(swimming.command.position.z - submerged.z < 0.1);

    let online = &mut bench.online;
    let mut player = online.world().player().unwrap().clone();
    player.position = world_position([0.0, 3.0, 0.0], 0.0);
    online.admit(12, player);
    // The new zone has a floor but no mapped water at the old surface.
    let dry = CollisionWorld::new([[
        [-20.0, -12.0, -20.0],
        [0.0, -12.0, 20.0],
        [20.0, -12.0, -20.0],
    ]])
    .unwrap();
    bench.collision = dry;
    arm(&mut bench, 12);
    let falling = next_move(&mut bench, 12);
    assert_eq!(falling.command.mode, MovementMode::Fall);
    assert!(falling.command.position.z < walking.command.position.z);
}

#[test]
fn jesus_mode_moves_over_lava_with_an_ordinary_sample() {
    let (mut bench, receiver) = walker();
    bench.collision = liquid_pool(eq_client_core::movement::Liquid::Lava);
    bench.controls.vertical.airborne = Some(AirborneController::default());
    movement_choice(&mut bench, Fix::JesusMode, true);
    bench.update();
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
    accept(&mut bench, &walking);

    movement_choice(&mut bench, Fix::JesusMode, false);
    bench.update();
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
    let (mut bench, receiver) = walker();
    {
        let state = &mut bench.online;
        let capabilities: Vec<_> = eq_client_core::Capability::ALL
            .into_iter()
            .filter(|capability| *capability != eq_client_core::Capability::GameplayDepartures)
            .collect();
        let mut player = session::player(7);
        player.position = world_position([0.0, 3.0, 0.0], 0.0);
        state.news([eq_client_core::WorldEvent::Entered {
            capabilities,
            choices: Vec::new(),
            session_id: 12,
            zone: "qeytoqrg".into(),
            player: Box::new(player),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }]);
        state.connect(true);
    }
    bench.collision = liquid_pool(eq_client_core::movement::Liquid::Water);
    {
        // The session has heard this body's climb for the new admission,
        // as the fixture arranges for session 11.
        let controls = &mut bench.controls;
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
    movement_choice(&mut bench, Fix::JesusMode, true);
    bench.update();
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
    for heading in [0.0, 128.0, 256.0, 384.0] {
        let radians = eq_client_core::render_heading(heading);
        let facing = Vec3::new(radians.sin(), 0.0, radians.cos());
        let mut controls = Controls {
            granted: GrantedControls {
                speed: Some(6.0),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut keys = Keyboard::default();
        keys.press(ActSet::of(&[Act::StrafeRight]));
        assert_eq!(
            controls
                .intent(&keys, ActSet::NONE, true, (0.0, heading), None)
                .direction,
            Vec3::ZERO
        );
        controls.granted.strafe_speed = Some(3.0);
        let right = controls.intent(&keys, ActSet::NONE, true, (0.0, heading), None);
        assert_eq!(right.mode, MovementMode::Strafe(Pace::Run));
        assert!(right.preserve_facing);
        assert_eq!(right.speed, 3.0);
        assert!(right.direction.dot(facing).abs() < 0.0001);
        assert!(right.direction.dot(facing.cross(Vec3::Y)) > 0.999);
        keys.reset_all();
        keys.press(ActSet::of(&[Act::StrafeLeft]));
        let left = controls.intent(&keys, ActSet::NONE, true, (0.0, heading), None);
        assert!((left.direction + right.direction).length() < 0.0001);
        assert_eq!(
            controls
                .intent(&keys, ActSet::NONE, false, (0.0, heading), None)
                .direction,
            Vec3::ZERO
        );
        keys.press(ActSet::of(&[Act::StrafeRight]));
        assert_eq!(
            controls
                .intent(&keys, ActSet::NONE, true, (0.0, heading), None)
                .direction,
            right.direction,
            "the right key wins"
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
    let keys = Keyboard::default();
    // No key is held, and a script holding the command still moves.
    let held = |scripted: &[Act], focused, heading| {
        controls
            .intent(&keys, ActSet::of(scripted), focused, (0.0, heading), None)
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
    let (mut bench, receiver) = walker();
    bench.controls.granted.walk_speed = Some(2.0);
    bench.keys.press(ActSet::of(&[Act::Walk]));
    bench.update();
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
    accept(&mut bench, &request);
    // A server's correction, as after a gm goto, starts motion afresh
    // but leaves the toggle as the player left it (6.363), so the next
    // grant walks again.
    let controls = &mut bench.controls;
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
    bench.keys.clear();
    bench.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(request),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected walking movement after the correction")
    };
    assert_eq!(request.mode, MovementMode::Walk);
    let (mut bench, _) = self::walker();
    bench.controls.granted.walk_speed = Some(2.0);
    bench.typing = true;
    bench.keys.press(ActSet::of(&[Act::Walk]));
    bench.update();
    assert!(!bench.controls.choices.walking);
}

#[test]
fn backing_up_preserves_facing_and_requires_its_own_grant() {
    let (mut bench, receiver) = walker();
    let keys = &mut bench.keys;
    keys.reset_all();
    keys.press(ActSet::of(&[Act::Back]));
    bench.update();
    assert!(receiver.try_recv().is_err());
    bench.controls.granted.backward_speed = Some(2.0);
    bench.update();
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
    bench.controls.reset(None);
    assert!(bench.controls.granted.backward_speed.is_none());
}

#[test]
fn a_sitting_player_stays_put_with_auto_stand_off() {
    let (mut bench, receiver) = walker();
    bench.online.news([eq_client_core::WorldEvent::Posture {
        spawn_id: 7,
        posture: eq_client_core::PostureState::Sitting,
    }]);
    bench.auto.stand = false;
    let keys = &mut bench.keys;
    keys.reset_all();
    keys.press(ActSet::of(&[Act::Forward]));
    bench.update();
    assert!(receiver.try_recv().is_err());
    // On, as by default, the same press moves them (and the session
    // stands them first).
    bench.auto.stand = true;
    bench.update();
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
fn report_posture(bench: &mut Bench, posture: eq_client_core::PostureState) {
    bench.online.news([eq_client_core::WorldEvent::Posture {
        spawn_id: 7,
        posture,
    }]);
}

/// One way a player or a script tries to move, turn or jump.
#[derive(Clone, Copy, Debug)]
enum Attempt {
    Key(Act),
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
    let (mut bench, receiver) = standing_jump(InstalledClient::Titanium);
    bench.online.generation(generation);
    let controls = &mut bench.controls;
    controls.granted.strafe_speed = Some(4.0);
    controls.granted.backward_speed = Some(2.0);
    bench.keys.reset_all();
    report_posture(&mut bench, posture);
    bench.update();
    let _ = receiver.try_iter().count();
    match attempt {
        Attempt::Key(key) => bench.keys.press(ActSet::of(&[key])),
        Attempt::Script(act) => {
            bench.script.acts = ActSet::of(&[act]);
            bench.script.steers = true;
            bench.script.active = true;
        }
        Attempt::Face(heading) => {
            bench.delta = Some(Duration::from_nanos(16_666_667));
            bench.script.faces = Some(heading);
            bench.script.steers = true;
            bench.script.active = true;
        }
    }
    bench.update();
    bench.update();
    receiver.try_iter().collect()
}

#[test]
fn titanium_holds_a_lying_player_still_against_every_key_and_script() {
    use eq_client_core::{GameDialect, PostureState};
    // Read R19 c: lying, the program neither moves nor turns the player,
    // nor jumps; the keys, a script's held acts and its facing alike.
    for attempt in [
        Attempt::Key(Act::Forward),
        Attempt::Key(Act::Back),
        Attempt::Key(Act::StrafeRight),
        Attempt::Key(Act::TurnLeft),
        Attempt::Key(Act::TurnRight),
        Attempt::Key(Act::Jump),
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
    let (mut bench, receiver) = standing_jump(InstalledClient::Titanium);
    let controls = &mut bench.controls;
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
    bench.keys.reset_all();
    bench.update();
    let _ = receiver.try_iter().count();
    let start = bench.online.world().player().unwrap().position;
    match attempt {
        Attempt::Key(key) => bench.keys.press(ActSet::of(&[key])),
        Attempt::Script(act) => {
            bench.script.acts = ActSet::of(&[act]);
            bench.script.steers = true;
            bench.script.active = true;
        }
        Attempt::Face(heading) => {
            bench.delta = Some(Duration::from_nanos(16_666_667));
            bench.script.faces = Some(heading);
            bench.script.steers = true;
            bench.script.active = true;
        }
    }
    bench.update();
    (receiver.try_iter().collect(), start)
}

#[test]
fn a_rooted_player_turns_moves_nowhere_and_does_not_jump() {
    // Read R22: a root zeroes the speed once and blocks nothing else;
    // the turn keys, the mouse and a script's facing still turn the
    // player, and the jump gate refuses (c). Run 2026-11-11 row 3 froze
    // the heading with a turn key held, and `face` failed.
    for attempt in [
        Attempt::Key(Act::TurnLeft),
        Attempt::Key(Act::TurnRight),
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
    let (sent, start) = rooted_attempt_sends(Attempt::Key(Act::Forward));
    for command in &sent {
        if let ClientCommand::Step(Stamped {
            command: StepCommand::Move(request),
            ..
        }) = command
        {
            assert_eq!((request.position.x, request.position.y), (start.x, start.y));
        }
    }
    let (sent, _) = rooted_attempt_sends(Attempt::Key(Act::Jump));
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
                from: crate::Drawn::IDENTITY,
                to: crate::Drawn::from_xyz(1.0, 0.0, 0.0),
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
    for attempt in [Attempt::Key(Act::Forward), Attempt::Key(Act::TurnLeft)] {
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
fn autorun_pressed_while_sitting_neither_stands_nor_runs_them() {
    use eq_client_core::PostureState;
    let (mut bench, receiver) = walker();
    report_posture(&mut bench, PostureState::Sitting);
    bench.keys.reset_all();
    bench.update();
    let _ = receiver.try_iter().count();
    bench.keys.press(ActSet::of(&[Act::Autorun]));
    bench.update();
    assert!(receiver.try_recv().is_err(), "the press sends nothing");
    assert!(!bench.controls.choices.autorun);
    let posture = {
        let world = bench.online.world();
        world.posture(world.player().unwrap().spawn_id)
    };
    assert_eq!(posture, Some(PostureState::Sitting));
    // Once they stand, nothing runs.
    bench.keys.reset_all();
    report_posture(&mut bench, PostureState::Standing);
    bench.update();
    bench.update();
    assert!(receiver.try_recv().is_err(), "nothing runs after the stand");
    assert!(!bench.controls.choices.autorun);
}

#[test]
fn autorun_pressed_while_ducked_runs_them_ducked_on_both_generations() {
    use eq_client_core::{GameDialect, PostureState};
    // Read R23: nothing stands a ducking player to move, and the autorun
    // key is gated only on can-act (R19c). Mac also stays ducked
    // (0x53f337, read 2026-11-24).
    for (generation, runs) in [(GameDialect::Titanium, true), (GameDialect::EqMac, true)] {
        let (mut bench, receiver) = walker();
        bench.online.generation(generation);
        report_posture(&mut bench, PostureState::Ducking);
        bench.keys.reset_all();
        bench.update();
        let _ = receiver.try_iter().count();
        bench.keys.press(ActSet::of(&[Act::Autorun]));
        bench.update();
        assert_eq!(bench.controls.choices.autorun, runs, "{generation:?}");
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
        accept(&mut bench, &running);
        bench.keys.reset_all();
        bench.update();
        assert!(bench.controls.choices.autorun);
        // The stand a ducked jump sends first is a posture change, so it
        // ends autorun (R19).
        report_posture(&mut bench, PostureState::Standing);
        bench.update();
        assert!(!bench.controls.choices.autorun);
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
        let (mut bench, receiver) = walker();
        bench.keys.reset_all();
        bench.controls.choices.autorun = true;
        bench.update();
        let ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(running),
        }) = receiver.try_recv().unwrap()
        else {
            panic!("expected autorun to run");
        };
        let running = stamp.on(running);
        accept(&mut bench, &running);
        report_posture(&mut bench, posture);
        bench.update();
        assert!(
            !bench.controls.choices.autorun,
            "{posture:?} left autorun on"
        );
    }
}

#[test]
fn the_standing_reported_at_zone_entry_is_no_posture_change() {
    use eq_client_core::PostureState;
    let (mut bench, receiver) = walker();
    bench.keys.reset_all();
    bench.controls.choices.autorun = true;
    bench.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(running),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected autorun to run");
    };
    let running = stamp.on(running);
    accept(&mut bench, &running);
    assert_eq!(bench.controls.choices.posture, None);
    // The session's report of the player standing at entry (R24).
    report_posture(&mut bench, PostureState::Standing);
    bench.update();
    assert!(bench.controls.choices.autorun);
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
    report_posture(&mut bench, PostureState::Sitting);
    bench.update();
    assert!(!bench.controls.choices.autorun);
}

#[test]
fn an_entry_stand_that_changed_the_posture_ends_autorun() {
    use eq_client_core::PostureState;
    let (mut bench, receiver) = walker();
    bench.keys.reset_all();
    bench.controls.choices.autorun = true;
    bench.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(running),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected autorun to run");
    };
    let running = stamp.on(running);
    accept(&mut bench, &running);
    assert_eq!(bench.controls.choices.posture, None);
    // The record seated the player; the program's stand at entry
    // changes that (R24), and the session reports both.
    report_posture(&mut bench, PostureState::Sitting);
    report_posture(&mut bench, PostureState::Standing);
    bench.update();
    assert!(!bench.controls.choices.autorun);
}

#[test]
fn a_latch_set_while_lying_moves_nothing_and_ends_with_the_stand() {
    use eq_client_core::PostureState;
    let (mut bench, receiver) = walker();
    report_posture(&mut bench, PostureState::Lying);
    bench.keys.reset_all();
    bench.update();
    let _ = receiver.try_iter().count();
    bench.keys.press(ActSet::of(&[Act::Autorun]));
    bench.update();
    // Read R19 c: the latch may be set, and moves nothing.
    assert!(bench.controls.choices.autorun);
    assert!(receiver.try_recv().is_err());
    bench.keys.reset_all();
    bench.update();
    assert!(receiver.try_recv().is_err());
    report_posture(&mut bench, PostureState::Standing);
    bench.update();
    bench.update();
    assert!(!bench.controls.choices.autorun);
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
        let (mut bench, receiver) = walker();
        bench.online.generation(generation);
        bench.controls.granted.strafe_speed = Some(4.0);
        bench.online.news([eq_client_core::WorldEvent::Posture {
            spawn_id: 7,
            posture,
        }]);
        let keys = &mut bench.keys;
        keys.reset_all();
        keys.press(ActSet::of(&[Act::StrafeRight]));
        bench.update();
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
        let (mut bench, receiver) = walker();
        bench.online.generation(GameDialect::Titanium);
        {
            let controls = &mut bench.controls;
            controls.granted.strafe_speed = Some(4.0);
            controls.granted.strafe_walk_speed = Some(2.0);
            controls.choices.walking = walking;
        }
        bench.online.news([eq_client_core::WorldEvent::Posture {
            spawn_id: 7,
            posture: PostureState::Ducking,
        }]);
        let keys = &mut bench.keys;
        keys.reset_all();
        keys.press(ActSet::of(&[Act::StrafeRight]));
        bench.update();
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
    let (mut bench, receiver) = walker();
    let keys = &mut bench.keys;
    keys.reset_all();
    keys.press(ActSet::of(&[Act::TurnRight]));
    bench.update();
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

/// The model's rotation when it faces this heading.
fn turned_to(heading: f32) -> Quat {
    Quat::from_rotation_y(eq_client_core::render_heading(heading))
}

/// Takes the sample as the session would and draws it, then lets the next
/// sample go after a tenth of a second; returns when that wait began.
fn accept(bench: &mut Bench, request: &Stamped<MovementRequest>) -> Instant {
    // Some guard fixtures replace the request's time with a simulated
    // clock. The host still waits on the stamp that it put in the queue.
    let created = bench.controls.sample.pending.unwrap().created;
    bench
        .online
        .news([eq_client_core::WorldEvent::MotionAnswer(Admitted {
            session_id: request.stamp.session_id,
            event: MotionAnswer::Sent {
                created,
                position: request.command.position,
                refused: None,
            },
        })]);
    let drawn = bench.drawn;
    let controls = &mut bench.controls;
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
        (Act::CameraForward, 384.0, 488.0),
        (Act::CameraBack, 128.0, 24.0),
        (Act::CameraLeft, 0.0, 0.0),
        (Act::CameraRight, 256.0, 488.0),
        (Act::Forward, 0.0, 0.0),
    ] {
        let (mut bench, receiver) = walker();
        bench.drawn.rotation = turned_to(0.0);
        let keys = &mut bench.keys;
        keys.reset_all();
        keys.press(ActSet::of(&[key]));
        bench.update();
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
        accept(&mut bench, &request);
        let visual = bench.controls.display.visual.as_ref().unwrap();
        assert!(
            visual.from.rotation.angle_between(turned_to(way)) < 0.001,
            "{key:?} showed {}",
            visual.from.rotation
        );
    }
}

#[test]
fn remapped_turn_keys_respect_strafe_grants_focus_and_semantic_actions() {
    let mut keys = Keyboard::default();
    keys.press(ActSet::of(&[Act::TurnLeft]));
    let looking = Look {
        held: true,
        left: false,
    };
    let both = Look {
        held: true,
        left: true,
    };
    let mut controls = Controls {
        granted: GrantedControls {
            speed: Some(6.0),
            ..Default::default()
        },
        ..Default::default()
    };
    let intent = |controls: &Controls, keys: &Keyboard, scripted: &[Act], focused, look| {
        controls.intent(keys, ActSet::of(scripted), focused, (0.0, 0.0), Some(look))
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
    keys.press(ActSet::of(&[Act::Forward]));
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
        &Keyboard::default(),
        &[Act::TurnLeft],
        true,
        &looking,
    );
    assert_eq!(turns.direction, Vec3::ZERO);
    assert!((turns.turn - 1.0).abs() < f32::EPSILON);

    keys.reset_all();
    keys.press(ActSet::of(&[Act::StrafeRight]));
    let explicit = intent(&controls, &keys, &[], true, &looking);
    assert_eq!(explicit.mode, MovementMode::Strafe(Pace::Run));
    assert!((explicit.speed - 3.0).abs() < f32::EPSILON);
    assert!(explicit.turn.abs() < f32::EPSILON);
}

#[test]
fn grounded_mouse_look_diagonals_keep_both_components_and_release_independently() {
    for (key, along, advance, walking) in [
        (Act::Forward, DiagonalAlong::Run, 0.6, false),
        (Act::Forward, DiagonalAlong::Walk, 0.4, true),
        (
            Act::Back,
            DiagonalAlong::Backward { walking: false },
            -0.2,
            false,
        ),
        (
            Act::Back,
            DiagonalAlong::Backward { walking: true },
            -0.2,
            true,
        ),
    ] {
        for (_turn, side_key, side, sign) in [
            (Act::TurnLeft, Act::TurnLeft, StrafeSide::Left, 1.0),
            (Act::TurnRight, Act::TurnRight, StrafeSide::Right, -1.0),
        ] {
            let (mut bench, receiver) = walker();
            bench.look = Some(Look {
                held: true,
                left: false,
            });
            let controls = &mut bench.controls;
            controls.granted.backward_speed = Some(2.0);
            controls.granted.walk_speed = Some(4.0);
            // A combined movement has its own lateral allowance.
            controls.granted.strafe_speed = Some(5.0);
            controls.granted.diagonal_rates = DiagonalRates {
                run: Some(3.0),
                walk: Some(1.5),
            };
            controls.choices.walking = walking;
            let keyboard = &mut bench.keys;
            keyboard.reset_all();
            keyboard.press(ActSet::of(&[key]));
            keyboard.press(ActSet::of(&[side_key]));

            bench.update();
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
            accept(&mut bench, &combined);

            let keyboard = &mut bench.keys;
            keyboard.clear();
            keyboard.release(ActSet::of(&[side_key]));
            bench.update();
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
            accept(&mut bench, &straight);

            let keyboard = &mut bench.keys;
            keyboard.clear();
            keyboard.release(ActSet::of(&[key]));
            bench.update();
            let ClientCommand::Step(Stamped {
                stamp,
                command: StepCommand::Move(stop),
            }) = receiver.try_recv().unwrap()
            else {
                panic!("expected the ordinary stop sample")
            };
            let stop = stamp.on(stop);
            assert_eq!(stop.command.position, straight.command.position);
            accept(&mut bench, &stop);
            bench.update();
            assert!(receiver.try_recv().is_err());
        }
    }
}

#[test]
fn a_diagonal_trial_that_leaves_support_uses_the_ordinary_ledge_path() {
    let (mut bench, receiver) = walker();
    let edge = CollisionWorld::new([
        [[-20.0, 0.0, -20.0], [0.0, 0.0, 20.0], [0.0, 0.0, -20.0]],
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [0.0, 0.0, 20.0]],
    ])
    .unwrap();
    bench.collision = edge;
    bench.look = Some(Look {
        held: true,
        left: false,
    });
    bench
        .online
        .news([eq_client_core::WorldEvent::MotionAnswer(Admitted {
            session_id: 11,
            event: MotionAnswer::Sent {
                created: Instant::now(),
                position: world_position([-0.05, 3.0, 0.0], 0.0),
                refused: None,
            },
        })]);
    let controls = &mut bench.controls;
    controls.vertical.airborne = Some(AirborneController::default());
    controls.granted.diagonal_rates = DiagonalRates {
        run: Some(3.0),
        walk: None,
    };
    bench.keys.reset_all();
    bench.keys.press(ActSet::of(&[Act::Forward]));
    bench.keys.press(ActSet::of(&[Act::TurnRight]));
    bench.update();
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
    accept(&mut bench, &crossing);
    bench.update();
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
fn the_right_strafe_and_back_win_and_the_mouse_keeps_its_forward_heading() {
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
        ..Default::default()
    };
    let mut keys = Keyboard::default();
    keys.press(ActSet::of(&[Act::Forward]));
    keys.press(ActSet::of(&[Act::StrafeLeft]));
    keys.press(ActSet::of(&[Act::StrafeRight]));
    let right = controls.intent(&keys, ActSet::NONE, true, (0.0, 0.0), None);
    let diagonal = right.diagonal.expect("the right key wins over the left");
    assert_eq!(diagonal.request.side, StrafeSide::Right);
    assert_eq!(right.mode, MovementMode::Forward);
    keys.clear();
    keys.release(ActSet::of(&[Act::StrafeLeft]));
    keys.press(ActSet::of(&[Act::Back]));
    let back = controls.intent(&keys, ActSet::NONE, true, (0.0, 0.0), None);
    assert_eq!(back.mode, MovementMode::Backward, "Back wins over Forward");
    keys.reset_all();
    keys.press(ActSet::of(&[Act::StrafeLeft]));
    keys.press(ActSet::of(&[Act::StrafeRight]));
    let side = controls.intent(&keys, ActSet::NONE, true, (0.0, 0.0), None);
    keys.release(ActSet::of(&[Act::StrafeLeft]));
    let alone = controls.intent(&keys, ActSet::NONE, true, (0.0, 0.0), None);
    assert_eq!(side.mode, MovementMode::Strafe(Pace::Run));
    assert_eq!(side.direction, alone.direction);

    keys.reset_all();
    keys.press(ActSet::of(&[Act::StrafeRight]));
    controls.choices.autorun = true;
    controls.choices.movement_options.run_speed_multiplier =
        RunSpeedMultiplier::from_percent(120).unwrap();
    let autorun = controls.intent(&keys, ActSet::NONE, true, (0.0, 0.0), None);
    let diagonal = autorun.diagonal.expect("forward and lateral movement");
    assert!((diagonal.longitudinal - 7.2).abs() < 0.001);
    assert!((diagonal.lateral - 3.0).abs() < 0.001);
    controls.choices.autorun = false;
    let both = Look {
        held: true,
        left: true,
    };
    let yaw = eq_client_core::render_heading(0.0) + std::f32::consts::PI;
    let mouse_forward = controls.intent(&keys, ActSet::NONE, true, (yaw, 0.0), Some(&both));
    assert!(mouse_forward.diagonal.is_some());
    let mismatched = controls.intent(&keys, ActSet::NONE, true, (0.0, 0.0), Some(&both));
    assert!(mismatched.diagonal.is_none());
    let turn = controls.intent(
        &keys,
        ActSet::of(&[Act::TurnLeft, Act::Forward]),
        true,
        (yaw, 0.0),
        None,
    );
    let turning = turn.diagonal.expect("a strafe goes on through a turn");
    assert_eq!(turning.request.side, StrafeSide::Right);
    // A script's strafe goes on through the player's turn too.
    keys.reset_all();
    keys.press(ActSet::of(&[Act::TurnRight]));
    let script = ActSet::of(&[Act::Forward, Act::StrafeLeft]);
    let scripted = controls.intent(&keys, script, true, (yaw, 0.0), None);
    let turning = scripted.diagonal.expect("a script's strafe goes on");
    assert_eq!(turning.request.side, StrafeSide::Left);
    keys.reset_all();
    keys.press(ActSet::of(&[Act::StrafeRight]));
    controls.granted.diagonal_rates = DiagonalRates::default();
    let ungranted = controls.intent(&keys, ActSet::of(&[Act::Forward]), true, (yaw, 0.0), None);
    assert!(ungranted.diagonal.is_none());
    assert_eq!(ungranted.mode, MovementMode::Forward);
}

#[test]
fn the_left_button_while_looking_around_runs_the_way_the_camera_faces() {
    // The camera looks along 384; with no key held, the left button
    // alone moves nothing, and held while the right button looks
    // around (the look takes it, `Look::left`) it runs that way,
    // as W does.
    for (looking, left, moves) in [
        (false, true, false),
        (true, false, false),
        (true, true, true),
    ] {
        let (mut bench, receiver) = walker();
        bench.keys.reset_all();
        bench.look = Some(Look {
            held: looking,
            left: looking && left,
        });
        bench.update();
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
    let (mut bench, receiver) = stationary_airborne_bench();
    let origin = bench.online.world().player().unwrap().position;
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
    let sail = |bench: &mut Bench, carriers: &mut eq_client_core::movement::Carriers, pose| {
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
        bench.online.news([WorldEvent::Carriers(moved)]);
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
        bench.collision = world;
    };
    bench.online.news([WorldEvent::Carriers(spawned)]);
    let local = carrier_local(WorldPosition::default(), origin);
    {
        let controls = &mut bench.controls;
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
        sail(&mut bench, &mut carriers, pose);
        bench.update();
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
        let pending = bench.controls.carrier.boat_pending;
        assert!(
            pending.is_some_and(|(_, riding)| riding.is_some()),
            "step {step}: the jump unlinked"
        );
        accept(&mut bench, &request);
        bench.controls.resolve_carrier(request.stamp.created, false);
        bench.controls.sample.last_accepted = Instant::now()
            .checked_sub(Duration::from_millis(100))
            .unwrap();
        previous = request.command.position;
    }
}

#[test]
fn released_mid_turn_the_heading_sent_reaches_the_facing_then_stops() {
    // D faces 256, half a turn from 0. Released after one sample, the
    // player stays put and keeps facing 256 while the heading sent turns
    // the rest of the way, a sample each tenth of a second, then stops.
    let (mut bench, receiver) = walker();
    let keys = &mut bench.keys;
    keys.reset_all();
    keys.press(ActSet::of(&[Act::CameraRight]));
    bench.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(pressed),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected movement")
    };
    let pressed = stamp.on(pressed);
    accept(&mut bench, &pressed);
    bench.keys.reset_all();
    let mut heading = pressed.command.position.heading;
    let mut samples = 0;
    loop {
        bench.update();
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
        accept(&mut bench, &request);
        let visual = bench.controls.display.visual.as_ref().unwrap();
        assert!(visual.to.rotation.angle_between(turned_to(256.0)) < 0.001);
    }
    assert!(arc(heading, 256.0).abs() < 0.01, "stopped at {heading}");
    assert!(bench.controls.turn.facing.is_none());
    // The 232 units left take at most ten samples, then one says it stopped.
    assert!(samples <= 11, "{samples} samples");
}

#[test]
fn a_new_way_mid_move_shows_at_once_while_the_heading_sent_keeps_its_rate() {
    // W faces 384; S, half a turn from it, shows in the next sample while
    // the heading sent keeps turning at the turn keys' rate.
    let (mut bench, receiver) = walker();
    bench.update();
    let ClientCommand::Step(Stamped {
        stamp,
        command: StepCommand::Move(first),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected movement")
    };
    let first = stamp.on(first);
    accept(&mut bench, &first);
    let keys = &mut bench.keys;
    keys.reset_all();
    keys.press(ActSet::of(&[Act::CameraBack]));
    bench.update();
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
    accept(&mut bench, &second);
    let controls = &bench.controls;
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
    let (mut bench, receiver) = walker();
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
    let mut waited = bench.controls.sample.last_accepted;
    // W; half a turn to S; E and the forward arrow while the heading sent
    // still turns; D and A; then released until it reaches the facing.
    let keys = [Act::CameraForward; 3]
        .into_iter()
        .chain([Act::CameraBack; 2])
        .chain([Act::TurnRight; 2])
        .chain([Act::Forward; 2])
        .chain([Act::CameraRight; 2])
        .chain([Act::CameraLeft])
        .map(Some)
        .chain([None; 16]);
    for key in keys {
        let input = &mut bench.keys;
        input.reset_all();
        if let Some(key) = key {
            input.press(ActSet::of(&[key]));
        }
        bench.update();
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
        waited = accept(&mut bench, &request);
    }
    let heading = session.position().heading;
    assert!(arc(heading, 0.0).abs() < 0.01, "stopped at {heading}");
    assert!(bench.controls.turn.facing.is_none());
}

#[test]
fn stalled_frames_are_capped_and_only_one_proposal_can_be_in_flight() {
    let (mut bench, receiver) = walker();
    bench.update();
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
    assert_eq!(bench.drawn.translation, Vec3::new(0.0, 3.0, 0.0));
    bench.update();
    assert!(receiver.try_recv().is_err());
    let aged = age_pending(&mut bench);
    bench.update();
    assert!(bench.controls.granted.speed.is_some());
    assert!(bench.controls.sample.pending.is_some());
    assert!(receiver.try_recv().is_err());
    // A late answer releases only the proposal; the grant was never lost.
    let controls = &mut bench.controls;
    assert!(controls.moved(Some(request.stamp.session_id), aged));
    controls.sample.last_accepted = Instant::now().checked_sub(Duration::from_secs(2)).unwrap();
    bench.update();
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

fn sample_clock(bench: &mut Bench, now: Instant) {
    bench.controls.test.now = Some(now);
    bench.stamp_at(now);
}

#[test]
fn a_held_key_covers_the_grant_with_each_round_trip_included() {
    // Keep the production input/outbox/answer path, with one clock for the
    // sampler and request stamps. CPU time spent in bench.update is not a
    // simulated part of the 40 ms round trip or 100 ms acceptance gate.
    let (mut bench, receiver) = walker();
    let start = Instant::now();
    let gate = Duration::from_millis(100);
    let round_trip = Duration::from_millis(40);
    let cycle = gate + round_trip;
    sample_clock(&mut bench, start);
    bench.controls.sample.last_accepted = start;
    let (mut held, mut moved, mut last_x) = (0.0_f32, 0.0_f32, 0.0_f32);
    let mut previous_sample = start;
    let mut sample_at = start + gate;
    let mut elapsed = 0.0_f32;
    while held < 1.0 {
        sample_clock(&mut bench, sample_at);
        bench.update();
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
            &mut bench,
            (sample_at + round_trip)
                .checked_sub(Duration::from_millis(1))
                .unwrap(),
        );
        bench.update();
        assert!(receiver.try_recv().is_err());
        assert_eq!(bench.controls.sample.held, Some(Held::Waiting));
        let answered_at = sample_at + round_trip;
        sample_clock(&mut bench, answered_at);
        accept_now(&mut bench, &request);
        let controls = &bench.controls;
        assert_eq!(controls.sample.last_accepted, answered_at);
        assert_eq!(controls.sample.last_sent, Some(sample_at));
        assert!(controls.sample.pending.is_none());
        // The next sample is still gated one millisecond before 100 ms.
        sample_clock(
            &mut bench,
            (answered_at + gate)
                .checked_sub(Duration::from_millis(1))
                .unwrap(),
        );
        bench.update();
        assert!(receiver.try_recv().is_err());
        assert_eq!(bench.controls.sample.held, Some(Held::Gate));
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
    let (mut bench, receiver) = walker();
    bench.keys.reset_all();
    bench.controls.vertical.airborne = Some(AirborneController::default());
    let state = &mut bench.online;
    let mut player = state.world().player().unwrap().clone();
    player.position = world_position([0.0, 53.0, 0.0], 0.0);
    state.news([eq_client_core::WorldEvent::Entered {
        capabilities: eq_client_core::Capability::ALL.to_vec(),
        choices: Vec::new(),
        session_id: 11,
        zone: "qeytoqrg".into(),
        player: Box::new(player),
        far_clip: None,
        server: eq_client_core::server_rules::Server::EqEmu,
        zone_id: 0,
    }]);
    state.connect(true);
    bench.update();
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
    let (mut bench, receiver) = walker();
    let state = &mut bench.online;
    let mut player = state.world().player().unwrap().clone();
    player.position = world_position([0.0, 53.0, 0.0], 0.0);
    state.admit(11, player);
    let controls = &mut bench.controls;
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
    bench.update();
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
    let (mut bench, receiver) = walker();
    bench.keys.reset_all();
    let controls = &mut bench.controls;
    controls.vertical.airborne = Some(AirborneController::default());
    controls.vertical.climb_sent = None;
    bench.update();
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
    bench.update();
    assert!(receiver.try_recv().is_err());
    // A body that changes size climbs its own reach.
    let body = &mut bench.body;
    (body.feet_offset, body.size) = (1.875, 3.0);
    bench.update();
    assert_eq!(heard(&receiver), climb(1.875, 3.0));
}

#[test]
fn a_player_on_the_floor_with_no_key_held_sends_nothing() {
    let (mut bench, receiver) = walker();
    bench.keys.reset_all();
    bench.controls.vertical.airborne = Some(AirborneController::default());
    bench.update();
    assert!(receiver.try_recv().is_err());
}

#[test]
fn a_full_queue_preserves_the_grant_and_retries_after_drain() {
    let (mut bench, _) = walker();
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
    bench.send_to(sender);
    bench.update();
    assert!(bench.controls.granted.speed.is_some());
    assert!(bench.controls.sample.pending.is_none());
    receiver.try_recv().unwrap();
    bench.controls.sample.last_accepted =
        Instant::now().checked_sub(Duration::from_secs(2)).unwrap();
    bench.update();
    let ClientCommand::Step(Stamped {
        command: StepCommand::Move(request),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected retry")
    };
    assert!((request.position.x + 0.6).abs() < 0.0001);
    assert!(bench.controls.sample.pending.is_some());
}

#[test]
fn a_late_result_does_not_restore_withdrawn_movement() {
    let mut controls = Controls {
        granted: GrantedControls {
            speed: Some(6.0),
            ..Default::default()
        },
        ..Default::default()
    };
    let created = Instant::now();
    controls.wait_for(Some(11), created, PendingKind::Move);
    controls.reset(None);
    assert!(controls.sample.pending.is_some());
    assert!(controls.moved(Some(11), created));
    assert!(controls.granted.speed.is_none());
    controls.send_failed(eq_client_core::outbox::Refusal::Ended);
    assert!(controls.granted.speed.is_none());
}

#[test]
fn visual_lag_does_not_change_outgoing_movement() {
    let (mut bench, receiver) = walker();
    bench.drawn.translation = Vec3::new(10.0, 8.0, 10.0);
    bench.update();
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
    let (mut bench, receiver) = walker();
    bench.controls.reset(None);
    bench.update();
    assert!(receiver.try_recv().is_err());
    bench.controls.reset(Some(6.0));
    bench.online.connect(false);
    bench.update();
    assert!(bench.controls.granted.speed.is_none());
    assert!(receiver.try_recv().is_err());
    let state = &mut bench.online;
    state.connect(true);
    state.news([eq_client_core::WorldEvent::Death(eq_client_core::Death {
        spawn_id: 7,
        killer_id: 0,
        corpse_id: 0,
        bind_zone_id: 0,
        corpse_name: None,
    })]);
    bench.controls.reset(Some(6.0));
    bench.update();
    assert!(bench.controls.granted.speed.is_none());
    assert!(receiver.try_recv().is_err());
}

/// The bench of [`bench`], standing still with the player a step above its
/// floor and falling from 100 units up; admitted with this much Safe
/// Fall, offering these capabilities.
fn landing(
    safe_fall: Option<u32>,
    capabilities: Vec<eq_client_core::Capability>,
) -> (Bench, mpsc::Receiver<ClientCommand>) {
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
    let (mut bench, receiver) = walker();
    bench.keys.reset_all();
    bench.controls.vertical.airborne = Some(airborne);
    let state = &mut bench.online;
    let mut player = state.world().player().unwrap().clone();
    player.position = world_position([0.0, feet.y + 3.0, 0.0], 0.0);
    player.skills = safe_fall.map(|skill| {
        let mut skills = vec![0; 75];
        skills[usize::try_from(eq_client_core::skills::SAFE_FALL).unwrap()] = skill;
        skills
    });
    state.news([eq_client_core::WorldEvent::Entered {
        capabilities,
        choices: Vec::new(),
        session_id: 11,
        zone: "qeytoqrg".into(),
        player: Box::new(player),
        far_clip: None,
        server: eq_client_core::server_rules::Server::EqEmu,
        zone_id: 0,
    }]);
    state.connect(true);
    (bench, receiver)
}

/// The damage the landing sample reported, after the sample itself.
fn reported(
    bench: &mut Bench,
    receiver: &mpsc::Receiver<ClientCommand>,
) -> Option<(u64, HazardCommand)> {
    bench.update();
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

fn as_bard(bench: &mut Bench) {
    let mut player = bench.online.world().player().unwrap().clone();
    player.class = Some(8);
    player.level = 59;
    bench.online.admit(11, player);
}

#[test]
fn safe_fall_uses_the_full_trained_value_for_the_landing_and_the_ledge() {
    let (mut bench, _) = landing(Some(0), eq_client_core::Capability::ALL.to_vec());
    as_bard(&mut bench);
    bench.news([eq_client_core::WorldEvent::Coins(eq_client_core::Coins {
        platinum: 56 * 40,
        gold: 0,
        silver: 0,
        copper: 0,
    })]);
    let client = bench.client;
    let limit = harmless_drop(client, bench.online.world());
    assert_eq!(bench.online.world().fall_weight(), Some(56.0));
    for skill in [270, 267, 256, 255, 254, 253, 0] {
        bench.news([eq_client_core::WorldEvent::Skill {
            skill_id: 39,
            value: skill,
        }]);
        let world = bench.online.world();
        let cost = |speed| {
            landing_cost(
                client,
                &bench.collision,
                Vec3::ZERO,
                Landing {
                    fall_distance: 30.,
                    impact_speed: speed,
                },
                world,
            )
            .unwrap()
        };
        // 56 weight, 4.28 units per step: trunc(10 * 0.84 * 0.84) = 7.
        assert_eq!(cost(85.6).damage, 7_u32.saturating_sub(skill), "{skill}");
        // A larger hit distinguishes the full value from a capped one.
        assert_eq!(cost(190.).damage, 367 - skill, "{skill}");
        assert_eq!(cost(190.).safe_fall, skill > 0);
        assert_eq!(cost(260.).damage, 20_000);
        let ledge = harmless_drop(client, world);
        assert_eq!(ledge > limit, skill > 0, "{skill}: {ledge} vs {limit}");
        assert!(ledge <= eq_client_core::movement::DEEPEST_DROP);
    }
}

#[test]
fn safe_fall_needs_a_usable_skill_and_respects_the_installed_client() {
    let (mut bench, _) = landing(Some(200), eq_client_core::Capability::ALL.to_vec());
    let mut player = bench.online.world().player().unwrap().clone();
    for (race, class, level, value, saved) in [
        (1, Some(1), 59, 200, 0),
        (1, None, 59, 200, 0),
        (1, Some(8), 21, 200, 0),
        (1, Some(8), 23, 200, 0),
        (1, Some(8), 24, 200, 200),
        (130, Some(1), 1, 50, 50),
        (1, Some(8), 59, u32::MAX, 0),
    ] {
        player.class = class;
        player.level = level;
        player.race = race;
        player.skills.as_mut().unwrap()[39] = value;
        bench.online.admit(11, player.clone());
        let cost = landing_cost(
            bench.client,
            &bench.collision,
            Vec3::ZERO,
            Landing {
                fall_distance: 100.,
                impact_speed: 190.,
            },
            bench.online.world(),
        )
        .unwrap();
        assert_eq!(cost.damage, 302 - saved, "{race} {class:?} {level} {value}");
    }
    as_bard(&mut bench);
    for client in [InstalledClient::EqMac, InstalledClient::Rof2] {
        for value in [200, 254, 255, 270] {
            bench.news([eq_client_core::WorldEvent::Skill {
                skill_id: 39,
                value,
            }]);
            let cost = landing_cost(
                client,
                &bench.collision,
                Vec3::ZERO,
                Landing {
                    fall_distance: 100.,
                    impact_speed: 190.,
                },
                bench.online.world(),
            )
            .unwrap();
            assert_eq!(cost.safe_fall, value == 200, "{client:?} {value}");
        }
    }
}

#[test]
fn safe_fall_allows_only_the_protected_walk_to_step_over_the_brink() {
    for skill in [0, 270] {
        let (mut bench, receiver, start) = scripted_drop_bench(false, true, true);
        let mut player = bench.online.world().player().unwrap().clone();
        player.skills = Some(vec![0; 100]);
        player.skills.as_mut().unwrap()[39] = skill;
        bench.online.admit(11, player);
        as_bard(&mut bench);
        bench.update();
        let stepped = receiver.try_iter().any(|command| {
            let ClientCommand::Step(Stamped {
                command: StepCommand::Move(request),
                ..
            }) = command
            else {
                return false;
            };
            let at = Vec3::from_array(eq_client_core::render_position(request.position));
            at.z > start.z + 0.001
        });
        assert_eq!(stepped, skill > 0, "{skill}");
    }
}

#[test]
fn a_landing_reports_its_damage_after_the_sample_that_lands() {
    let all = eq_client_core::Capability::ALL.to_vec();
    // The warrior has no Safe Fall. The bard has trained it.
    for (bard, safe_fall, amount, used) in [
        // About 7 units a step at touchdown, the per-frame fall's from
        // 100 units up (R49-24 b): trunc(10 × (v − 4)²).
        (false, None, 89, false),
        (false, Some(0), 89, false),
        (false, Some(254), 89, false),
        // The skill takes off all of it, and is still announced.
        (true, Some(200), 0, true),
        (true, Some(270), 0, true),
    ] {
        let (mut bench, receiver) = landing(safe_fall, all.clone());
        if bard {
            as_bard(&mut bench);
        }
        assert_eq!(
            reported(&mut bench, &receiver),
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
        let controls = &mut bench.controls;
        controls.finish();
        controls.sample.last_accepted = Instant::now().checked_sub(Duration::from_secs(1)).unwrap();
        bench.update();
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

#[test]
fn a_landings_damage_the_full_queue_refused_goes_before_the_next_sample() {
    let ready = |bench: &mut Bench| {
        let controls = &mut bench.controls;
        controls.finish();
        controls.sample.last_accepted = Instant::now().checked_sub(Duration::from_secs(1)).unwrap();
    };
    let (mut bench, _) = landing(None, eq_client_core::Capability::ALL.to_vec());
    let full = bench.queue(1);
    // The landing sample takes the queue's only place, so its damage
    // waits, for as long as the queue stays full.
    bench.update();
    ready(&mut bench);
    bench.update();
    assert_eq!(
        bench.controls.vertical.unreported,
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
    let receiver = bench.queue(3);
    bench.keys.press(ActSet::of(&[Act::CameraForward]));
    ready(&mut bench);
    bench.update();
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
    assert_eq!(bench.controls.vertical.unreported, None);
}

/// The session ends what it takes of this zone with the crossing.
#[test]
fn a_landings_damage_still_untold_goes_before_a_zone_line_is_crossed() {
    let (mut bench, _) = landing(None, eq_client_core::Capability::ALL.to_vec());
    let _full = bench.queue(1);
    // The landing sample takes the queue's only place.
    bench.update();
    assert!(bench.controls.vertical.unreported.is_some());
    let receiver = bench.queue(3);
    bench.controls.finish();
    bench.online.regions = eq_client_assets::regions::ZoneRegions::test_zone_line_slab(
        -1000.0,
        1000.0,
        ZoneLine::Reference(7),
    );
    bench.update();
    assert!(matches!(
        receiver.try_recv().ok().map(damage),
        Some((
            _,
            HazardCommand::Environmental {
                hazard: Hazard::Falling,
                amount: 89,
                ..
            }
        ))
    ));
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Zoning(Stamped {
            command: ZoningCommand::CrossLine { .. },
            ..
        }))
    ));
    assert_eq!(bench.controls.vertical.unreported, None);
}

#[test]
fn a_session_that_takes_no_damage_from_the_client_is_sent_none() {
    let without = eq_client_core::Capability::ALL
        .into_iter()
        .filter(|capability| *capability != eq_client_core::Capability::EnvironmentalDamage)
        .collect();
    let (mut bench, receiver) = landing(None, without);
    assert_eq!(reported(&mut bench, &receiver), None);
}

#[test]
fn a_player_who_turns_the_worlds_damage_off_reports_none() {
    let (mut bench, receiver) = landing(None, eq_client_core::Capability::ALL.to_vec());
    bench.qol.set(Fix::IgnoreEnvironmentalDamage, true);
    assert_eq!(reported(&mut bench, &receiver), None);
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one queued probe through busy, completion, and duplicate"
)]
fn pad_first_step_precedes_input_gate_and_retries_the_same_probe() {
    let (mut bench, _) = walker();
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
    bench.send_to(sender);
    let entry = bench.online.world().player().unwrap().position;
    let crossing = eq_client_core::LocalPadCrossing {
        session_id: 11,
        spawn_id: 7,
        revision: 1,
        entry,
        landing: eq_client_core::WorldPosition { z: 38.0, ..entry },
    };
    bench
        .online
        .news([eq_client_core::WorldEvent::LocalPadCrossed(crossing)]);
    bench.collision = floor(38.0);
    {
        bench.body.feet_offset = 3.75;
    }
    {
        let controls = &mut bench.controls;
        let mut airborne = AirborneController::default();
        airborne.carry_from_water(-12.0, Vec3::new(3.0, 0.0, 4.0), 70.0);
        controls.vertical.airborne = Some(airborne);
        controls.begin_pad(crossing);
        controls.sample.last_accepted = Instant::now();
    }
    // A full queue leaves both authoritative origin and momentum alone.
    bench.update();
    assert_eq!(
        bench.online.world().player().unwrap().position,
        crossing.landing
    );
    assert!(
        (bench
            .controls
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
    bench.collision = floor(20.0);
    bench.update();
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
    bench.update();
    assert!(receiver.try_recv().is_err(), "completion submitted twice");
    bench.controls.pad_refused(2, "stale");
    bench.update();
    assert!(
        receiver.try_recv().is_err(),
        "stale refusal retried current pad"
    );
    bench.controls.pad_refused(1, "retryable refusal");
    bench.update();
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
    let controls = &mut bench.controls;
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
    let (mut bench, _) = walker();
    let (sender, receiver) = mpsc::sync_channel(1);
    drop(receiver);
    bench.send_to(sender);
    let entry = bench.online.world().player().unwrap().position;
    let crossing = eq_client_core::LocalPadCrossing {
        session_id: 11,
        spawn_id: 7,
        revision: 1,
        entry,
        landing: entry,
    };
    {
        let controls = &mut bench.controls;
        controls.begin_pad(crossing);
        controls.choices.autorun = true;
    }
    bench.collision = CollisionWorld::new(flat_surface(0.0)).unwrap();
    bench.update();
    let controls = &bench.controls;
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
    let controls = &mut bench.controls;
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
