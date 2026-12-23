//! What the collision world answers today, for both body models, over one
//! scene: recorded to the bit, so that a change to how a body is chosen or
//! held can be shown to change no answer. Set `EQ_RECORD_CHARACTERIZATION`
//! to write the record again after a change that is meant to move one.
use super::{
    AirborneController, BodySphere, CollisionWorld, GroundMotion, HeadroomProbe, LiquidGuard,
    MotionStep, PROVISIONAL_PHYSICS, Push, Support,
};
use glam::Vec3;
use std::fmt::Write as _;
use std::time::Duration;

type Face = [[f32; 3]; 3];

/// A rectangle on the horizontal, facing up.
fn slab(y: f32, x: (f32, f32), z: (f32, f32)) -> [Face; 2] {
    [
        [[x.0, y, z.0], [x.0, y, z.1], [x.1, y, z.1]],
        [[x.0, y, z.0], [x.1, y, z.1], [x.1, y, z.0]],
    ]
}

/// A rectangle on the horizontal, facing down.
fn ceiling(y: f32, x: (f32, f32), z: (f32, f32)) -> [Face; 2] {
    slab(y, x, z).map(|mut face| {
        face.swap(1, 2);
        face
    })
}

/// A wall across x at `x`, from `low` to `high`, seen from both sides.
fn wall(x: f32, y: (f32, f32), z: (f32, f32)) -> [Face; 4] {
    let front = [
        [[x, y.0, z.0], [x, y.1, z.0], [x, y.1, z.1]],
        [[x, y.0, z.0], [x, y.1, z.1], [x, y.0, z.1]],
    ];
    let back = front.map(|mut face| {
        face.swap(1, 2);
        face
    });
    [front[0], front[1], back[0], back[1]]
}

/// A floor with a step, a ramp, a low ceiling, a bridge, a wall and a
/// ledge over a lower floor.
fn scene() -> Vec<Face> {
    let mut faces = Vec::new();
    // The floor, and a lower one past its edge.
    faces.extend(slab(0.0, (-40.0, 40.0), (-20.0, 20.0)));
    faces.extend(slab(-12.0, (40.0, 70.0), (-20.0, 20.0)));
    // A step two high, with its riser.
    faces.extend(slab(2.0, (-30.0, -24.0), (-20.0, 20.0)));
    faces.extend(wall(-24.0, (0.0, 2.0), (-20.0, 20.0)));
    faces.extend(wall(-30.0, (0.0, 2.0), (-20.0, 20.0)));
    // A ramp rising four over eight.
    faces.push([[-16.0, 0.0, -20.0], [-16.0, 0.0, 20.0], [-8.0, 4.0, 20.0]]);
    faces.push([[-16.0, 0.0, -20.0], [-8.0, 4.0, 20.0], [-8.0, 4.0, -20.0]]);
    faces.extend(wall(-8.0, (0.0, 4.0), (-20.0, 20.0)));
    // A ceiling too low to stand under, and one with room.
    faces.extend(ceiling(5.0, (0.0, 6.0), (-20.0, 0.0)));
    faces.extend(ceiling(7.0, (0.0, 6.0), (0.0, 20.0)));
    // A bridge over the floor.
    faces.extend(slab(10.0, (12.0, 20.0), (-20.0, 20.0)));
    faces.extend(ceiling(9.5, (12.0, 20.0), (-20.0, 20.0)));
    // A wall to walk into.
    faces.extend(wall(30.0, (0.0, 20.0), (-20.0, 20.0)));
    faces
}

/// A zone with its liquids known and none anywhere.
struct Dry;
impl super::Liquids for Dry {
    fn liquid_at(&self, _: Vec3) -> Option<super::Liquid> {
        None
    }
    fn passes_through(&self, _: Vec3, _: Vec3, _: super::Liquid) -> bool {
        false
    }
    fn segment_known(&self, _: Vec3, _: Vec3) -> bool {
        true
    }
    fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn super::Liquids>> {
        Some(Box::new(Self))
    }
}

fn plain() -> CollisionWorld {
    CollisionWorld::new(scene()).unwrap().with_liquids(Dry)
}

fn sphere() -> CollisionWorld {
    let radius = 2.0;
    plain()
        .with_body_sphere(BodySphere::new(radius, 3.0, 2.0))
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

fn bits(value: Option<f32>) -> String {
    value.map_or_else(|| "-".into(), |value| format!("{:08x}", value.to_bits()))
}

fn point(value: Vec3) -> String {
    format!(
        "{:08x}.{:08x}.{:08x}",
        value.x.to_bits(),
        value.y.to_bits(),
        value.z.to_bits()
    )
}

/// Every answer for one body, one line a query.
fn record(name: &str, world: &CollisionWorld, out: &mut String) {
    const HEIGHT: f32 = 6.0;
    let xs = [-36.0, -31.0, -27.0, -23.0, -15.0, -12.0, -9.0, -4.0];
    let more = [1.0, 3.0, 8.0, 14.0, 16.0, 26.0, 29.0, 36.0, 39.5, 44.0];
    for x in xs.into_iter().chain(more) {
        for z in [-6.0, 6.0] {
            for lift in [0.0, 0.004, 0.4, 3.0] {
                let floor = world.ground(Vec3::new(x, 20.0, z), 0.0, 60.0);
                let at = Vec3::new(x, floor.unwrap_or(0.0) + lift, z);
                writeln!(
                    out,
                    "{name} at {x} {z} +{lift}: ground {} nearest {} support {} candidate {} above {} clearance {}",
                    bits(world.ground(at, 2.0, 20.0)),
                    bits(world.nearest_ground(at, 2.0, 20.0)),
                    bits(world.support(at)),
                    bits(world.body_candidate_floor(at + Vec3::Y * 3.0, 3.0)),
                    bits(world.floor_above_placement(at + Vec3::Y * 3.0, 2.0, 6.0)),
                    bits(world.clearance(at, HEIGHT, 4.0)),
                )
                .unwrap();
                if lift > 0.4 {
                    continue;
                }
                for (label, move_by) in [("east", Vec3::X * 3.0), ("west", Vec3::X * -3.0)] {
                    let required = world.step(at, move_by, HEIGHT);
                    let optional = world.walk_with_guard(
                        at,
                        move_by,
                        HEIGHT,
                        Support::Optional {
                            climb: 3.0,
                            drop: 0.0,
                        },
                        LiquidGuard::Lava,
                    );
                    writeln!(
                        out,
                        "{name} at {x} {z} +{lift} {label}: step {} walk {}",
                        point(required),
                        point(optional),
                    )
                    .unwrap();
                }
                // The still frame, the walking frame and the airborne
                // step, each for a few frames from this point.
                for forward in [false, true] {
                    let mut motion = GroundMotion::new(at);
                    let mut frames = String::new();
                    for _ in 0..4 {
                        motion = motion.and_then(|motion| {
                            motion.frame_with_physics(
                                world,
                                HEIGHT,
                                if forward {
                                    Push::lengthwise(Vec3::X * 10.0)
                                } else {
                                    Push::NONE
                                },
                                Duration::from_millis(50),
                                PROVISIONAL_PHYSICS,
                            )
                        });
                        match motion {
                            Some(motion) => write!(frames, " {}", point(motion.feet())).unwrap(),
                            None => frames.push_str(" -"),
                        }
                    }
                    writeln!(out, "{name} at {x} {z} +{lift} frame {forward}:{frames}").unwrap();
                }
                for (label, horizontal, jump) in [
                    ("rest", Vec3::ZERO, false),
                    ("east", Vec3::X * 0.5, false),
                    ("jump", Vec3::X * 0.5, true),
                ] {
                    let mut controller = AirborneController::default();
                    let mut feet = at;
                    let mut steps = String::new();
                    for step in 0..5 {
                        feet = controller.step_into_water(
                            world,
                            feet,
                            PROVISIONAL_PHYSICS,
                            MotionStep {
                                horizontal,
                                jump: jump && step == 0,
                                seconds: 0.05,
                                height: HEIGHT,
                            },
                        );
                        write!(
                            steps,
                            " {}/{:08x}",
                            point(feet),
                            controller.velocity().to_bits()
                        )
                        .unwrap();
                    }
                    writeln!(out, "{name} at {x} {z} +{lift} air {label}:{steps}").unwrap();
                }
            }
        }
    }
}

#[test]
fn both_body_models_answer_as_recorded() {
    let mut answers = String::new();
    record("plain", &plain(), &mut answers);
    record("sphere", &sphere(), &mut answers);
    record("ducked", &plain().with_collision_height(4.0), &mut answers);
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/movement/characterization.txt"
    );
    if std::env::var_os("EQ_RECORD_CHARACTERIZATION").is_some() {
        std::fs::write(path, &answers).unwrap();
    }
    let recorded = include_str!("characterization.txt");
    for (line, (now, then)) in answers.lines().zip(recorded.lines()).enumerate() {
        assert_eq!(now, then, "line {}", line + 1);
    }
    assert_eq!(answers.lines().count(), recorded.lines().count());
}
