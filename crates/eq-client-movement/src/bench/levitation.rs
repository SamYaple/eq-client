use super::{Bench, PLAYER, floor, moved};
use crate::AirborneController;
use eq_client_core::{
    WorldEvent,
    movement::{CollisionWorld, keys::Act},
    outfit::FlyMode,
};
use eq_network_game::appearance::AppearanceChange;
use glam::Vec3;
use std::time::Duration;

fn run(bench: &mut Bench, frames: usize) {
    for _ in 0..frames {
        for request in bench
            .frame(Duration::from_millis(50))
            .into_iter()
            .filter_map(moved)
        {
            bench.accept(&request);
        }
    }
}

#[test]
fn own_levitation_settles_without_gravity_damage_and_expires_into_an_ordinary_fall() {
    let mut bench = Bench::new(CollisionWorld::new(floor(0.)).unwrap(), Vec3::Y * 36.7, 0.);
    bench.controls.vertical.airborne = Some(AirborneController::default());
    let appearance = |mode| WorldEvent::Appearance {
        spawn_id: PLAYER,
        change: AppearanceChange::FlyMode(mode),
    };
    bench.news([appearance(FlyMode::Levitating)]);
    run(&mut bench, 20);
    let settling = bench.origin();
    assert!((30.0..36.7).contains(&settling.y), "{settling:?}");
    bench.hold(&[Act::Forward]);
    run(&mut bench, 20);
    let steered = bench.origin();
    assert!(steered.with_y(0.0).distance(settling.with_y(0.0)) > 1.0);
    bench.release();
    assert!(bench.controls.vertical.unreported.is_none());
    bench.news([appearance(FlyMode::Off)]);
    run(&mut bench, 40);
    assert!(
        (bench.origin().y - 3.0).abs() < 0.01,
        "{:?}",
        bench.origin()
    );
}

#[test]
fn received_flight_holds_the_corrected_height_until_the_server_clears_it() {
    let mut bench = Bench::new(CollisionWorld::new(floor(0.)).unwrap(), Vec3::Y * 3., 0.);
    bench.controls.vertical.airborne = Some(AirborneController::default());
    let appearance = |mode| WorldEvent::Appearance {
        spawn_id: PLAYER,
        change: AppearanceChange::FlyMode(mode),
    };
    let mut position = bench.online.world.player().unwrap().position;
    position.z = 120.;
    bench.news([
        appearance(FlyMode::Flying),
        WorldEvent::Position {
            spawn_id: PLAYER,
            position,
            velocity: [0.; 3],
            forward: 0.,
            turn: 0.,
        },
    ]);
    run(&mut bench, 40);
    let held = bench.origin();
    assert!((held.y - 120.).abs() < 0.01, "idle flight {held:?}");
    bench.hold(&[Act::Forward]);
    run(&mut bench, 15);
    bench.release();
    let steered = bench.origin();
    assert!((steered.y - held.y).abs() < 0.01, "{steered:?}");
    assert!(steered.distance(held) > 1.);
    assert!(!bench.controls.choices.movement_options.fly);
    assert!(bench.controls.vertical.unreported.is_none());

    bench.news([appearance(FlyMode::Off)]);
    run(&mut bench, 20);
    assert!(bench.origin().y < 110.);
}

#[test]
fn another_players_flight_does_not_suspend_our_fall() {
    let mut bench = Bench::new(CollisionWorld::new(floor(0.)).unwrap(), Vec3::Y * 60., 0.);
    bench.controls.vertical.airborne = Some(AirborneController::default());
    bench.news([WorldEvent::Appearance {
        spawn_id: PLAYER + 1,
        change: AppearanceChange::FlyMode(FlyMode::Flying),
    }]);
    run(&mut bench, 20);
    assert!(bench.origin().y < 50.);
}
