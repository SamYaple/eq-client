//! Melee positioning at a zone line, run through the whole step: with auto
//! attack on and a target past the line, the positioning never walks the
//! player into it, a held key still does, and the crossing is then asked
//! for as on any walk.
use super::{Bench, SESSION, floor, moved};
use crate::Attack;
use eq_client_assets::regions::{ZoneLine, ZoneRegions};
use eq_client_core::{
    ClientCommand, SpawnKind, SpawnState, WorldEvent, WorldPosition, ZoneLineDestination,
    ZoningCommand,
    movement::{CollisionWorld, keys::Act},
    qol::Fix,
    render_position,
    stamp::{Admitted, Stamped},
    targets::TargetAnswer,
};
use glam::Vec3;
use std::time::Duration;

/// The target's spawn.
const TARGET: u16 = 5;

/// Whether the command asks to cross zone line 7.
fn crosses_line_seven(command: &ClientCommand) -> bool {
    matches!(
        command,
        ClientCommand::Zoning(Stamped {
            command: ZoningCommand::CrossLine {
                destination: ZoneLineDestination::Reference(7),
                ..
            },
            ..
        })
    )
}

/// A player facing a targeted spawn 30 away, auto attack on and melee
/// positioning chosen, with zone line 7 a step ahead between them.
fn attacking_across_a_line() -> Bench {
    let mut bench = Bench::new(
        CollisionWorld::new(floor(0.0)).unwrap(),
        Vec3::new(0.0, 3.0, 0.0),
        0.0,
    );
    bench.online.regions = ZoneRegions::test_zone_line_slab(0.2, 0.3, ZoneLine::Reference(7));
    let request_id = bench.online.world.next_target_request() - 1;
    bench.news([
        WorldEvent::Spawns(vec![SpawnState {
            body_type: None,
            class: Some(1),
            spawn_id: TARGET,
            name: "MeleeFixture".into(),
            kind: SpawnKind::Npc,
            race: 1,
            gender: 2,
            position: WorldPosition {
                y: 30.0,
                z: 3.0,
                ..WorldPosition::default()
            },
            velocity: [0.0; 3],
            forward: 0.0,
            walk_speed: 0.0,
            run_speed: 0.0,
            size: 6.0,
            invisible: false,
            appearance: eq_client_core::outfit::Appearance::default(),
            level: 1,
            listing: eq_client_core::listing::Listing::default(),
            name_parts: eq_client_core::names::NameParts::default(),
            pet_owner: None,
            hp_percent: Some(100),
            posture: None,
        }]),
        WorldEvent::TargetAnswer(Admitted {
            session_id: SESSION,
            event: TargetAnswer::Changed {
                request_id,
                state: eq_network_game::targets::TargetState {
                    revision: 1,
                    spawn_id: Some(TARGET),
                    available: true,
                },
            },
        }),
    ]);
    assert!(bench.online.world.target_intent().is_some());
    bench.qol.set(Fix::MeleePositioning, true);
    bench.attack = Some(Attack {
        requested: true,
        intent: 1,
    });
    bench.controls.sample.last_accepted =
        bench.now.checked_sub(Duration::from_millis(100)).unwrap();
    bench.controls.sample.last_sent = None;
    bench.controls.test.sampling.span = Some(0.1);
    bench
}

#[test]
fn melee_positioning_never_walks_into_a_zone_line() {
    let mut bench = attacking_across_a_line();
    let sent = bench.frame(Duration::ZERO);
    let moving: Vec<_> = sent.into_iter().filter_map(moved).collect();
    assert!(
        moving.is_empty(),
        "positioning must not ask for a step into the line: {moving:?}"
    );
}

#[test]
fn a_held_key_still_walks_into_the_line_and_the_crossing_is_asked_for() {
    let mut bench = attacking_across_a_line();
    bench.hold(&[Act::Forward]);
    let sent = bench.frame(Duration::ZERO);
    let moving = sent
        .into_iter()
        .find_map(moved)
        .expect("a held key still enters the line");
    assert!(
        bench
            .online
            .regions
            .zone_line_at(render_position(moving.command.position))
            .is_some(),
        "the step lands in the line: {moving:?}"
    );
    bench.accept(&moving);
    // The crossing is asked for once the step's result is in and the
    // ordinary 100 ms between samples has passed.
    let mut after = bench.frame(Duration::from_millis(200));
    after.extend(bench.frame(Duration::from_millis(100)));
    assert!(
        after.iter().any(crosses_line_seven),
        "the crossing after the step's result: {after:?}"
    );
}

/// The same fight with no zone line between them.
pub(crate) fn attacking_ahead() -> Bench {
    let mut bench = attacking_across_a_line();
    bench.online.regions = ZoneRegions::default();
    bench
}

/// The first move melee positioning asks for, within a second.
fn approach(
    bench: &mut Bench,
) -> Option<eq_client_core::stamp::Stamped<eq_client_core::MovementRequest>> {
    (0..10).find_map(|_| {
        bench
            .frame(Duration::from_millis(100))
            .into_iter()
            .find_map(moved)
    })
}

#[test]
fn melee_positioning_waits_while_a_line_is_typed() {
    let mut bench = attacking_ahead();
    bench.typing = true;
    assert!(approach(&mut bench).is_none(), "a text field has the keys");
    bench.typing = false;
    let step = approach(&mut bench).expect("positioning goes on after the line");
    assert!(
        step.command.position.y > 0.0,
        "it steps toward the target: {step:?}"
    );
}

#[test]
fn a_running_script_stands_positioning_down_only_while_it_steers() {
    // A run that attacks and waits holds nothing: positioning goes on.
    let mut bench = attacking_ahead();
    bench.script.active = true;
    assert!(
        approach(&mut bench).is_some(),
        "a script that only runs leaves positioning be"
    );
    // A run that steers takes the move, as the player's own keys do.
    let mut bench = attacking_ahead();
    bench.script.active = true;
    bench.script.steers = true;
    assert!(
        approach(&mut bench).is_none(),
        "a steering script owns the move"
    );
}
