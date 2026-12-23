//! A still body with no key held: it comes down onto the floor its own step
//! finds, and from then on the client says nothing.

use super::{Bench, floor, stepped};
use crate::body_model::NativeBody;
use crate::{Act, Vec3};
use eq_client_assets::body::DefinitionRadius;
use eq_client_core::movement::keys::ActSet;
use eq_client_core::movement::{
    AirborneController, BodySphere, CollisionInstance, CollisionMesh, CollisionWorld,
    HeadroomProbe, Liquid, Liquids,
};
use eq_client_core::{ClientCommand, PostureState, SpawnKind, StepCommand};
use eq_network_game::appearance::{AppearanceChange, Features, Illusion};
use eq_network_game::world::WorldEvent;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

const FRAME: Duration = Duration::from_micros(16_667);

/// The body a live Titanium session gives its player: the sphere and the
/// room it needs, with the standing height of the bench's body.
pub(crate) fn with_body(world: CollisionWorld) -> CollisionWorld {
    let radius = 1.4;
    world
        .with_titanium_walking(3.0)
        .with_body_sphere(BodySphere::new(radius, 3.0, 1.9))
        .with_body_room(
            HeadroomProbe {
                floor_radius: 0.3,
                ceiling_radius: radius,
                floor_bias: 0.001,
                floor_offset: 0.0,
                retreat: 0.001,
                permits_missing_floor: false,
                permits_missing_ceiling: true,
            },
            6.0,
            0.5,
        )
}

/// Ground 200 units across through the origin, rising `degrees` toward
/// `toward` degrees: two triangles, their seam under the origin.
fn slope(degrees: f32, toward: f32) -> Vec<[[f32; 3]; 3]> {
    let rise = degrees.to_radians().tan();
    let (sin, cos) = toward.to_radians().sin_cos();
    floor(0.0)
        .into_iter()
        .map(|triangle| {
            triangle.map(|[x, _, z]| {
                let (x, z) = (x / 10.0, z / 10.0);
                [x, rise * (x * cos + z * sin), z]
            })
        })
        .collect()
}

/// A player who can fall, with the feet here.
fn placed(collision: CollisionWorld, feet: Vec3, seated: bool) -> Bench {
    let mut bench = Bench::new(collision, feet + Vec3::Y * 3.0, 0.0);
    bench.controls.vertical.airborne = Some(AirborneController::default());
    if seated {
        let spawn_id = bench.online.world.player().unwrap().spawn_id;
        bench.news([WorldEvent::Posture {
            spawn_id,
            posture: PostureState::Sitting,
        }]);
    }
    bench
}

/// Runs `frames` with no key held, each step answered, and gives what was
/// sent.
fn wait(bench: &mut Bench, frames: usize) -> Vec<ClientCommand> {
    let mut all = Vec::new();
    for _ in 0..frames {
        for command in bench.frame(FRAME) {
            all.push(command.clone());
            let Some(step) = stepped(command) else {
                continue;
            };
            match step.command {
                StepCommand::Move(request) | StepCommand::Ground { request, .. } => {
                    bench.accept(&eq_client_core::stamp::Stamped {
                        stamp: step.stamp,
                        command: request,
                    });
                }
                StepCommand::Turn { heading, .. } => bench.accept_turn(step.stamp, heading),
                StepCommand::Swim { .. } => panic!("no water here"),
            }
        }
    }
    all
}

fn feet(bench: &Bench) -> f32 {
    bench.origin().y - bench.body.feet_offset
}

#[test]
fn a_still_body_on_any_slope_settles_and_then_sends_nothing() {
    // On the seam of the slope's triangles and off it.
    for (degrees, at) in (0u8..=50)
        .step_by(5)
        .flat_map(|degrees| [(degrees, Vec3::ZERO), (degrees, Vec3::new(3.0, 0.0, 1.0))])
    {
        for toward in (0u16..360).step_by(40) {
            let slope = slope(f32::from(degrees), f32::from(toward));
            let world = with_body(CollisionWorld::new(slope).unwrap());
            let floor = world
                .body_candidate_floor(at + Vec3::Y * 20.0, 3.0)
                .unwrap();
            // 0.02 is what the step itself takes for standing, 0.12 and 0.4
            // are inside the program's on-ground test, 1.5 is past it.
            for (gap, seated) in [
                (0.02, false),
                (0.12, false),
                (0.4, false),
                (1.5, false),
                (0.02, true),
                (0.12, true),
                (0.4, true),
            ] {
                let on = format!("{degrees} toward {toward} at {at}, {gap} over, seated {seated}");
                let mut bench = placed(world.clone(), at.with_y(floor + gap), seated);
                wait(&mut bench, 60);
                let sent = wait(&mut bench, 60);
                assert!(sent.is_empty(), "{on}: {} sent, {:?}", sent.len(), sent[0]);
                let over = feet(&bench) - floor;
                assert!(over.abs() < 0.06, "{on}: rests {over} over its floor");
            }
        }
    }
}

#[test]
fn a_walk_that_stops_on_a_slope_sends_its_stop_and_then_nothing() {
    for degrees in [10u8, 25, 35, 45] {
        for toward in (0u16..360).step_by(40) {
            let slope = slope(f32::from(degrees), f32::from(toward));
            let mut bench = placed(
                with_body(CollisionWorld::new(slope).unwrap()),
                Vec3::ZERO,
                false,
            );
            wait(&mut bench, 60);
            let start = bench.origin();
            bench.hold(&[Act::Forward]);
            wait(&mut bench, 60);
            assert!((bench.origin() - start).with_y(0.0).length() > 1.0);
            bench.release();
            wait(&mut bench, 60);
            let sent = wait(&mut bench, 60);
            assert!(
                sent.is_empty(),
                "{degrees} toward {toward}: {} sent, {:?}",
                sent.len(),
                sent[0]
            );
        }
    }
}

#[test]
fn a_still_body_with_no_room_stops_asking_and_comes_down_when_it_has_room() {
    // On its floor the body needs 6.5 and has 6.4, so its own step is
    // refused, and would be again until something changes.
    let under = |ceiling: bool| {
        let slab = floor(6.4).map(|[a, b, c]| [a, c, b]);
        let room = floor(0.0)
            .into_iter()
            .chain(slab.into_iter().filter(|_| ceiling));
        with_body(CollisionWorld::new(room).unwrap())
    };
    let mut bench = placed(under(true), Vec3::new(3.0, 0.25, 1.0), false);
    let before = bench.origin();
    let sent = wait(&mut bench, 240);
    assert!(sent.is_empty(), "{} sent, {:?}", sent.len(), sent[0]);
    assert_eq!(bench.origin(), before, "no room, no move");
    bench.collision = under(false);
    wait(&mut bench, 60);
    assert!(feet(&bench).abs() < 0.01, "{}", feet(&bench));
    assert_eq!(wait(&mut bench, 60).len(), 0);
}

#[test]
fn a_jump_from_standing_still_goes_its_full_height_and_lands_at_rest() {
    for degrees in [0u8, 30] {
        let world = with_body(CollisionWorld::new(slope(f32::from(degrees), 40.0)).unwrap());
        let mut bench = placed(world, Vec3::new(3.0, 0.0, 1.0), false);
        wait(&mut bench, 120);
        let ground = feet(&bench);
        bench.hold(&[Act::Jump]);
        wait(&mut bench, 1);
        bench.release();
        let peak = (0..240).fold(ground, |peak, _| {
            wait(&mut bench, 1);
            peak.max(feet(&bench))
        });
        // The sample that takes the jump already leaves the ground.
        assert!(peak - ground > 5.2, "{degrees}: rose {}", peak - ground);
        assert!((feet(&bench) - ground).abs() < 0.05, "{degrees}");
        assert_eq!(wait(&mut bench, 60).len(), 0, "{degrees}");
    }
}

#[test]
fn a_still_body_falls_when_the_deck_it_walked_onto_goes_away() {
    let deck = || Arc::new(CollisionMesh::new(floor(0.0)).unwrap());
    let ship = || {
        CollisionInstance::new(deck(), Vec3::ZERO, glam::Quat::IDENTITY)
            .unwrap()
            .with_spawn_kind(SpawnKind::Npc)
    };
    let sphere = with_body(CollisionWorld::new(floor(-30.0)).unwrap());
    let capsule = CollisionWorld::new(floor(-30.0)).unwrap();
    for (body, sea) in [("sphere", sphere), ("capsule", capsule)] {
        for (over, door) in [("a door", true), ("a ship", false)] {
            let mut decked = sea.clone();
            if door {
                decked.set_door_obstacles(vec![(7, deck())]);
            } else {
                decked.set_spawn_instances(vec![(9, ship())]);
            }
            let mut bench = placed(decked, Vec3::new(3.0, 0.0, 1.0), false);
            wait(&mut bench, 60);
            bench.hold(&[Act::Forward]);
            wait(&mut bench, 30);
            bench.release();
            wait(&mut bench, 60);
            assert!(feet(&bench).abs() < 0.06, "{body} on {over}");
            bench.collision = sea.clone();
            wait(&mut bench, 300);
            let down = feet(&bench);
            assert!((down + 30.0).abs() < 0.06, "{body} on {over}: at {down}");
        }
    }
}

/// A zone's regions over dry land.
struct Dry;

impl Liquids for Dry {
    fn body_region(&self, _: Vec3) -> Option<u8> {
        Some(0)
    }
    fn liquid_at(&self, _: Vec3) -> Option<Liquid> {
        None
    }
    fn passes_through(&self, _: Vec3, _: Vec3, _: Liquid) -> bool {
        false
    }
    fn segment_known(&self, _: Vec3, _: Vec3) -> bool {
        true
    }
    fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn Liquids>> {
        Some(Box::new(Self))
    }
}

/// What a player's shape is taken from.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    /// The installed Titanium model of a human.
    Human,
    /// A human under a dark elf's illusion, whose origin stands lower: 3.125
    /// over the soles for 3.75.
    DarkElf,
    /// No model, as in every other client.
    Bare,
}

/// A standing player of this shape, `over` the floor of `ground` at
/// `floor`.
fn walker(ground: CollisionWorld, floor: Vec3, shape: Shape, over: f32) -> Bench {
    let stand = match shape {
        Shape::Human => 3.75,
        Shape::DarkElf => 3.125,
        Shape::Bare => 3.0,
    };
    let mut bench = Bench::new(ground, floor + Vec3::Y * (stand + over), 0.0);
    bench.controls.vertical.airborne = Some(AirborneController::default());
    if shape != Shape::Bare {
        let read = |bench: &Bench| {
            let identity = super::model_identity(&bench.online.world).unwrap();
            let key = eq_client_core::races::model(identity.form.0, identity.form.1).unwrap();
            NativeBody::read(DefinitionRadius::for_testing(3.0), "", key, identity).unwrap()
        };
        bench.body = read(&bench).dimensions(Some(0)).unwrap();
        if shape == Shape::DarkElf {
            bench.news([WorldEvent::Appearance {
                spawn_id: super::PLAYER,
                change: AppearanceChange::Illusion(Illusion {
                    race: 6,
                    gender: 0,
                    texture: None,
                    helm_texture: None,
                    size: 5.0,
                    features: Features::default(),
                }),
            }]);
        }
        bench.model = Some(read(&bench));
    }
    take(&mut bench, PostureState::Standing);
    bench
}

/// The session says the player took this posture.
fn take(bench: &mut Bench, posture: PostureState) {
    bench.news([WorldEvent::Posture {
        spawn_id: super::PLAYER,
        posture,
    }]);
}

/// The steps these frames sent: what the session hears of the body's climb
/// moves nobody.
fn steps(bench: &mut Bench, frames: usize) -> Vec<StepCommand> {
    wait(bench, frames)
        .into_iter()
        .filter_map(stepped)
        .map(|step| step.command)
        .collect()
}

#[test]
fn a_change_of_posture_moves_nobody() {
    let mut physics = BTreeSet::new();
    for (shape, marked) in [Shape::Human, Shape::DarkElf, Shape::Bare]
        .into_iter()
        .flat_map(|shape| [true, false].map(|marked| (shape, marked)))
    {
        for (degrees, toward) in [0u8, 6, 12, 25, 40]
            .into_iter()
            .flat_map(|degrees| [0u16, 40, 130, 250].map(|toward| (degrees, toward)))
        {
            let on = format!("{degrees} toward {toward}, {shape:?}, marked {marked}");
            let ground = slope(f32::from(degrees), f32::from(toward));
            let ground = zone(ground, marked);
            let (sin, cos) = f32::from(toward).to_radians().sin_cos();
            let floor = f32::from(degrees).to_radians().tan() * (3.0 * cos + sin);
            let floor = Vec3::new(3.0, floor, 1.0);
            let mut settled = walker(ground.clone(), floor, shape, 0.3);
            let start = settled.origin();
            wait(&mut settled, 120);
            let over = settled.origin().y - start.y + 0.3;
            assert!(
                (-0.1..0.4).contains(&over),
                "{on}: rests {over} over its floor"
            );
            // A fresh admission there has nothing left to draw or to stop.
            let mut bench = walker(ground, floor, shape, over);
            wait(&mut bench, 240);
            let held = bench.origin();
            for posture in [
                PostureState::Standing,
                PostureState::Sitting,
                PostureState::Standing,
                PostureState::Ducking,
                PostureState::Standing,
                PostureState::Looting,
                PostureState::Standing,
                PostureState::Lying,
                PostureState::Sitting,
            ] {
                if posture == PostureState::Sitting {
                    // As the renderer does once the seat is asked for, before
                    // the session has said the player sits.
                    bench.controls.take_seat();
                    let sent = steps(&mut bench, 3);
                    assert!(sent.is_empty(), "{on}: asked to sit, {sent:?}");
                }
                take(&mut bench, posture);
                let sent = steps(&mut bench, 60);
                assert!(sent.is_empty(), "{on}: {posture:?} sent {sent:?}");
                assert_eq!(bench.origin(), held, "{on}: {posture:?}");
                physics.extend(bench.controls.physics.last().map(|choice| {
                    let standing = posture == PostureState::Standing;
                    (standing, format!("{:?}", choice.physics))
                }));
            }
        }
    }
    let run = |standing, name: &str| physics.contains(&(standing, name.to_owned()));
    assert!(run(true, "Ground") && run(false, "Ordinary"));
}

/// This ground in a zone that marks its water, or in one that has none.
fn zone(ground: Vec<[[f32; 3]; 3]>, marked: bool) -> CollisionWorld {
    let ground = CollisionWorld::new(ground).unwrap();
    if marked {
        ground.with_liquids(Dry).with_swim_origin(3.0)
    } else {
        ground.with_body_region_source(Dry)
    }
}

/// Whether the player asked for each step these frames sent, the same for
/// all of them, or none where they sent none. The session stands a seated
/// player and ends a camp for what the player asks, and for nothing else
/// that moves them.
#[track_caller]
fn asked(bench: &mut Bench, frames: usize) -> Option<bool> {
    let sent = steps(bench, frames);
    let first = sent.first()?.asked();
    assert!(sent.iter().all(|step| step.asked() == first), "{sent:?}");
    Some(first)
}

#[test]
fn nothing_that_only_moves_the_player_asks_for_a_step() {
    for marked in [true, false] {
        let ground = zone(slope(12.0, 40.0), marked);
        // A fall onto the floor, standing and seated.
        for posture in [PostureState::Standing, PostureState::Sitting] {
            let mut bench = walker(ground.clone(), Vec3::ZERO, Shape::Human, 8.0);
            take(&mut bench, posture);
            assert_eq!(
                asked(&mut bench, 240),
                Some(false),
                "{posture:?}, marked {marked}"
            );
        }
        // A seated body that an illusion makes shorter.
        let mut bench = walker(ground.clone(), Vec3::ZERO, Shape::Human, 0.3);
        wait(&mut bench, 240);
        take(&mut bench, PostureState::Sitting);
        assert_eq!(steps(&mut bench, 60), Vec::new());
        bench.model = walker(ground, Vec3::ZERO, Shape::DarkElf, 0.3).model;
        assert_eq!(asked(&mut bench, 120), Some(false), "marked {marked}");
    }
}

#[test]
fn every_way_to_travel_asks_for_its_steps_and_a_turn_does_not() {
    type Start = fn(&mut Bench);
    let ways: [(&str, Start, bool); 10] = [
        ("forward", |b| b.hold(&[Act::Forward]), true),
        ("back", |b| b.hold(&[Act::Back]), true),
        ("strafe left", |b| b.hold(&[Act::StrafeLeft]), true),
        ("strafe right", |b| b.hold(&[Act::StrafeRight]), true),
        ("autorun", |b| b.controls.choices.autorun = true, true),
        (
            "follow",
            |b| {
                b.news([WorldEvent::Spawns(vec![super::follow::target(87.0)])]);
                b.online.world.select_target(Some(9));
                b.follow_asked = Some(crate::FollowAsked);
            },
            true,
        ),
        (
            "a script's walk",
            |b| {
                b.script.active = true;
                b.script.steers = true;
                b.script.walk = super::ScriptWalk::Own;
                b.script.acts = ActSet::of(&[Act::Forward]);
            },
            true,
        ),
        ("turn left", |b| b.hold(&[Act::TurnLeft]), false),
        ("turn right", |b| b.hold(&[Act::TurnRight]), false),
        (
            "forward and turn",
            |b| b.hold(&[Act::Forward, Act::TurnLeft]),
            true,
        ),
    ];
    for marked in [true, false] {
        for (way, start, asks) in ways {
            let mut bench = walker(zone(slope(0.0, 0.0), marked), Vec3::ZERO, Shape::Human, 0.3);
            wait(&mut bench, 240);
            bench.controls.granted.backward_speed = Some(2.0);
            bench.controls.granted.strafe_speed = Some(4.0);
            start(&mut bench);
            assert_eq!(asked(&mut bench, 60), Some(asks), "{way}, marked {marked}");
        }
        // The stop that ends a walk.
        let mut bench = walker(
            zone(slope(12.0, 40.0), marked),
            Vec3::ZERO,
            Shape::Human,
            0.3,
        );
        wait(&mut bench, 240);
        bench.hold(&[Act::Forward]);
        assert_eq!(asked(&mut bench, 60), Some(true), "marked {marked}");
        bench.release();
        // The last frame the key was down for may go out after the release.
        let sent = steps(&mut bench, 120);
        let held = usize::from(sent[0].asked());
        assert!(sent.len() > held, "marked {marked}: {sent:?}");
        assert!(
            sent[held..].iter().all(|step| !step.asked()),
            "marked {marked}: {sent:?}"
        );
    }
}

#[test]
fn a_walk_into_a_wall_still_asks_for_its_steps() {
    // Four walls five units off, each seen from both sides.
    let walls = [(5.0, 0.0), (-5.0, 0.0), (0.0, 5.0), (0.0, -5.0)]
        .into_iter()
        .flat_map(|(x, z): (f32, f32)| {
            let (along_x, along_z) = (z, x);
            let [low, high] = [-1.0, 1.0].map(|end| [x + end * along_x, z + end * along_z]);
            let at = |[x, z]: [f32; 2], y: f32| [x, y, z];
            let (a, b) = (at(low, -5.0), at(high, -5.0));
            let (c, d) = (at(high, 20.0), at(low, 20.0));
            [[a, b, c], [a, c, d], [a, c, b], [a, d, c]]
        });
    let room: Vec<_> = slope(0.0, 0.0).into_iter().chain(walls).collect();
    for marked in [true, false] {
        let mut bench = walker(zone(room.clone(), marked), Vec3::ZERO, Shape::Human, 0.3);
        wait(&mut bench, 240);
        bench.hold(&[Act::Forward]);
        assert_eq!(asked(&mut bench, 180), Some(true), "marked {marked}");
        let held = bench.origin();
        assert!(held.with_y(0.0).length() < 5.0, "marked {marked}: {held}");
        // The ground frames have told the session of the held key already and
        // say nothing twice.
        assert_eq!(asked(&mut bench, 60), None, "marked {marked}: at the wall");
        assert!(
            bench.origin().distance(held) < 0.01,
            "marked {marked}: the wall holds the body"
        );
    }
}

#[test]
fn a_seated_player_asks_only_where_the_client_lets_them_stand_by_moving() {
    // With Allow Auto-Stand off, the program's movement keys leave a seated
    // player where they are.
    for (marked, stands) in [(true, false), (true, true), (false, false), (false, true)] {
        let mut bench = walker(
            zone(slope(12.0, 40.0), marked),
            Vec3::ZERO,
            Shape::Human,
            0.3,
        );
        wait(&mut bench, 240);
        take(&mut bench, PostureState::Sitting);
        bench.auto.stand = stands;
        bench.hold(&[Act::Forward]);
        let sent = steps(&mut bench, 60);
        let on = format!("marked {marked}, stands {stands}");
        assert_eq!(
            sent.iter().any(StepCommand::asked),
            stands,
            "{on}: {sent:?}"
        );
    }
}

#[test]
fn a_step_under_the_edge_of_a_wall_is_climbed() {
    // The wall stands beside the way and begins over the walker's head, so the
    // body meets its edge as it rises onto the step. The original looks for
    // ceilings alone there, and an upright wall is none.
    let flat = |corners: [Vec3; 4]| {
        let [a, b, c, d] = corners.map(|corner| corner.to_array());
        [[a, b, c], [a, c, d]]
    };
    for rise in [1.0_f32, 2.0, 3.0] {
        for (edge, side) in [(6.0_f32, 1.0_f32), (7.0, 0.3), (7.0, 1.0), (7.6, 0.3)] {
            let mut ground = slope(0.0, 0.0);
            let near = |y: f32, z: f32| Vec3::new(8.0, y, z);
            let far = |y: f32, z: f32| Vec3::new(60.0, y, z);
            ground.extend(flat([
                near(rise, -30.0),
                near(rise, 30.0),
                far(rise, 30.0),
                far(rise, -30.0),
            ]));
            ground.extend(flat([
                near(0.0, -30.0),
                near(0.0, 30.0),
                near(rise, 30.0),
                near(rise, -30.0),
            ]));
            let wall = flat([
                near(edge, side),
                far(edge, side),
                far(edge + 30.0, side),
                near(edge + 30.0, side),
            ]);
            ground.extend(wall);
            ground.extend(wall.map(|[a, b, c]| [a, c, b]));
            let mut bench = Bench::new(
                with_body(CollisionWorld::new(ground).unwrap()),
                Vec3::Y * 3.0,
                eq_client_core::world_heading(90.0_f32.to_radians()),
            );
            bench.controls.vertical.airborne = Some(AirborneController::default());
            bench.controls.granted.speed = Some(28.0);
            bench.hold(&[Act::Forward]);
            for _ in 0..60 {
                for request in bench.frame(FRAME).into_iter().filter_map(super::moved) {
                    bench.accept(&request);
                }
            }
            let feet = bench.origin() - Vec3::Y * 3.0;
            let note = format!("{rise} up, an edge at {edge}, {side} to the side: {feet}");
            assert!(feet.x > 20.0 && (feet.y - rise).abs() < 0.01, "{note}");
        }
    }
}

#[test]
fn a_walk_along_a_wall_never_halts() {
    // A body on its way along a wall is always a hair off it. A sweep that
    // took that for a touch held it for as long as the frames kept one length.
    for lean in [0.0_f32, 4.0, 10.0] {
        for turn in [-45.0_f32, -10.0, 2.0, 10.0, 45.0] {
            for micros in [4_000, 8_000, 16_667, 33_333] {
                let mut ground = slope(0.0, 0.0);
                for side in [4.0_f32, -4.0] {
                    // Away from the walker as it goes up, and seen from both sides.
                    let at =
                        |x: f32, y: f32| [x, y, side + side.signum() * y * lean.to_radians().tan()];
                    let [a, b, c, d] = [
                        at(-90.0, 0.0),
                        at(90.0, 0.0),
                        at(90.0, 20.0),
                        at(-90.0, 20.0),
                    ];
                    ground.extend([[a, b, c], [a, c, d], [a, c, b], [a, d, c]]);
                }
                let mut bench = Bench::new(
                    with_body(CollisionWorld::new(ground).unwrap()),
                    Vec3::new(-6.0, 3.0, 0.0),
                    eq_client_core::world_heading((90.0 + turn).to_radians()),
                );
                bench.controls.vertical.airborne = Some(AirborneController::default());
                bench.keys.press(ActSet::of(&[Act::Forward]));
                let (mut at, mut still) = (bench.origin(), 0);
                for frame in 0..4_000_000 / micros {
                    for command in bench.frame(Duration::from_micros(micros)) {
                        if let Some(request) = super::moved(command) {
                            bench.accept(&request);
                        }
                    }
                    let now = bench.origin();
                    still = if now.distance(at) < 1e-6 {
                        still + 1
                    } else {
                        0
                    };
                    assert!(
                        still < 3,
                        "lean {lean}, turn {turn}, {micros} us: held at {now} from frame {frame}"
                    );
                    at = now;
                }
            }
        }
    }
}

#[test]
fn a_jump_in_a_corner_goes_up_and_comes_down() {
    // Pushed into two walls at once, a body that slides but once a step stays
    // where it is: it could not leave the floor, or hung where it was.
    for lean in [0.0_f32, 0.24, 2.0] {
        for corner in [70.0_f32, 90.0, 120.0] {
            for turn in [0.0_f32, 5.0, -13.0, 30.0] {
                for micros in [7_000, 16_667, 33_333] {
                    let mut ground = slope(0.0, 0.0);
                    for side in [1.0_f32, -1.0] {
                        // From behind the corner toward the walker, and up away
                        // from them.
                        let (sin, cos) = (corner / 2.0).to_radians().sin_cos();
                        let along = Vec3::new(-cos, 0.0, side * sin);
                        let away = Vec3::new(sin, 0.0, side * cos);
                        let up = (Vec3::Y + away * lean.to_radians().tan()) * 40.0;
                        let foot = Vec3::X * 8.0;
                        let (low, far) = (foot - along * 20.0, foot + along * 40.0);
                        let [a, b, c, d] = [low, far, far + up, low + up].map(|at| at.to_array());
                        ground.extend([[a, b, c], [a, c, d], [a, c, b], [a, d, c]]);
                    }
                    let mut bench = Bench::new(
                        with_body(CollisionWorld::new(ground).unwrap()),
                        Vec3::new(0.0, 3.0, 0.3),
                        eq_client_core::world_heading((90.0 + turn).to_radians()),
                    );
                    bench.controls.vertical.airborne = Some(AirborneController::default());
                    let mut go = |acts: &[Act], length: u64| {
                        bench.hold(acts);
                        let mut top = f32::MIN;
                        for _ in 0..length / micros {
                            for command in bench.frame(Duration::from_micros(micros)) {
                                if let Some(request) = super::moved(command) {
                                    bench.accept(&request);
                                }
                            }
                            top = top.max(bench.origin().y);
                        }
                        (top, bench.origin().y)
                    };
                    let note = format!("lean {lean}, {corner} wide, turn {turn}, {micros} us");
                    let (_, floor) = go(&[Act::Forward], 1_500_000);
                    let (first, _) = go(&[Act::Forward, Act::Jump], 70_000);
                    let (top, end) = go(&[Act::Forward], 3_000_000);
                    let top = first.max(top) - floor;
                    assert!(top > 4.0, "{note}: up by {top}");
                    assert!(end - floor < 0.6, "{note}: still {} up", end - floor);
                }
            }
        }
    }
}
