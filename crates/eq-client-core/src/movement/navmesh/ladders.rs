//! Ways up the zone's ladders, each tried at the build with the climb a
//! walking body makes (see [`super::super::ladder`]): from the floor at its
//! foot, pressed into it, and off it to every floor it leads by. There are no
//! ways down: who backs off a ladder falls, as in the program, so the way down
//! is a drop beside it where that does no harm.

use super::ledges::over;
use super::{LedgeLink, NavMesh};
use crate::movement::route::flat_to_segment;
use crate::movement::{
    AirborneController, BodySphere, CollisionWorld, HeadroomProbe, Ledges, MAX_GROUNDED_STEP,
    MotionStep, PROVISIONAL_PHYSICS, VerticalPhysics,
};
use glam::{Vec2, Vec3};
use std::ops::Range;

/// How far from the ladder's face its climbers set out, nearest first.
const BACK: [f32; 4] = [3.0, 4.0, 5.0, 6.0];
/// How far to the side of its middle they do.
const ASIDE: [f32; 3] = [0.0, 1.0, -1.0];
/// How far over or under the ladder's end the floor at its foot may lie.
const FOOT: f32 = 4.0;
/// How far a climber goes from the ladder to the floor they get off onto.
const OFF: [f32; 5] = [2.0, 3.0, 4.0, 5.0, 6.0];
/// How far over a floor they are before they do; level with it where the ladder
/// ends there and they walked on.
const OVER: Range<f32> = -0.1..2.0;
/// How far into the ladder the place lies that they press toward.
const INTO: f32 = 3.0;
/// The least two floors one ladder leads to lie apart.
const APART: f32 = 6.0;
/// A run's stride in each of the tries' steps.
const STRIDE: f32 = 1.0;
/// A walk's, at which they get off: who falls short of the floor at a walk may
/// have been let go of the ladder by a run alone.
const WALK: f32 = 0.45;
const SECONDS: f32 = 1.0 / 30.0;
/// They fall as fast as the program's players do in an ordinary zone (see
/// `eq_client_assets::falls`), so a gap that only a slow fall crosses is none.
const FALLS: VerticalPhysics = VerticalPhysics {
    gravity: 400.0,
    ..PROVISIONAL_PHYSICS
};
/// How long a climber takes for a unit at the most, and to get off, in steps.
/// A ladder that leans two degrees takes a second.
const PATIENCE: usize = 60;

/// A ladder's front: the face that leans away from who climbs it.
struct Front {
    /// The middle of its ends, the lower first.
    ends: [Vec3; 2],
    /// Out of it, to the climber.
    outward: Vec3,
}

impl Front {
    fn of(corners: &[Vec3], faces: &[[Vec3; 3]]) -> Option<Self> {
        let low = corners.iter().map(|at| at.y).fold(f32::INFINITY, f32::min);
        let high = corners.iter().map(|at| at.y).fold(low, f32::max);
        let square = |face: &[Vec3; 3]| (face[1] - face[0]).cross(face[2] - face[0]);
        // One that leans the other way, or not at all, slides nobody up.
        let (outward, face) = faces
            .iter()
            .map(|face| (square(face), face[0]))
            .filter(|(square, _)| (0.01..0.9).contains(&(square.y / square.length())))
            .max_by(|(a, _), (b, _)| a.length().total_cmp(&b.length()))?;
        let outward = outward.normalize();
        let middle = |near: f32| {
            let end = corners.iter().filter(|at| (at.y - near).abs() < 2.0);
            let least = end.clone().copied().reduce(Vec3::min)?;
            let most = end.copied().reduce(Vec3::max)?;
            let middle = ((least + most) / 2.0).with_y(near);
            Some(middle + outward * (face - middle).dot(outward))
        };
        Some(Self {
            ends: [middle(low)?, middle(high)?],
            outward: outward.with_y(0.0).normalize_or_zero(),
        })
    }

    /// The middle of the front at this height.
    fn at(&self, y: f32) -> Vec3 {
        let [low, high] = self.ends;
        low.lerp(high, (y - low.y) / (high.y - low.y))
    }
}

/// The ways up the ladders of `world` between floors of `mesh`, tried on
/// `threads` threads, and how many ladders were refused for a panic; None when
/// `cancelled` turns true first.
pub(super) fn links(
    mesh: &NavMesh,
    world: &CollisionWorld,
    threads: usize,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<(Vec<LedgeLink>, usize)> {
    // A player of the usual size, ducked where a hall is low. One the ladder
    // doesn't take up gives it up on the way.
    let body = BodySphere::new(1.78, 3.75, 1.9)?;
    let climber = world
        .clone()
        .with_titanium_walking(body.origin_height())
        .with_body_sphere(Some(body))
        .with_body_room(
            HeadroomProbe {
                floor_radius: body.origin_height() * 0.1,
                ceiling_radius: body.radius(),
                floor_bias: 0.001,
                floor_offset: 0.0,
                retreat: 0.001,
                permits_missing_floor: false,
                permits_missing_ceiling: true,
            },
            body.origin_height(),
            0.5,
        );
    over(&world.ladders, threads, cancelled, &|ladder| {
        ways_up(mesh, &climber, ladder).unwrap_or_default()
    })
}

fn ways_up(mesh: &NavMesh, world: &CollisionWorld, ladder: &Range<u32>) -> Option<Vec<LedgeLink>> {
    let terrain = &world.terrain.as_ref()?.mesh;
    let faces: Vec<[Vec3; 3]> = ladder
        .clone()
        .map(|face| terrain.triangle(face))
        .map(|face| [face.a, face.b, face.c].map(|at| Vec3::from_array(at.to_array())))
        .collect();
    let front = Front::of(faces.as_flattened(), &faces)?;
    let side = front.outward.cross(Vec3::Y);
    let foot = front.ends[0];
    let starts = BACK
        .iter()
        .flat_map(|&back| ASIDE.map(|aside| foot + front.outward * back + side * aside))
        .filter_map(|at| {
            let (from, floor) = [0.0, -FOOT / 2.0, FOOT / 2.0]
                .iter()
                .find_map(|&up| mesh.locate(at + Vec3::Y * up))?;
            let start = at.with_y(world.nearest_ground(at.with_y(floor), 1.0, 1.0)?);
            Some((from, start))
        });
    let mut ways: Vec<LedgeLink> = Vec::new();
    for (from, start) in starts {
        if !ways.iter().any(|way| serves(mesh, way.from, from)) {
            ways.extend(climbs(mesh, world, &front, (from, start)));
        }
    }
    Some(ways)
}

impl NavMesh {
    /// Whether a walker at `feet` hangs on a ladder that a walk over `ledges`
    /// to `goal` goes on up.
    #[must_use]
    pub fn climbs_from(&self, feet: Vec3, goal: Vec3, ledges: Ledges) -> bool {
        self.hangs(feet) && self.ladder_at(feet, goal, ledges).is_some()
    }

    /// Whether `feet` are more than a step over the floor of the mesh.
    pub(super) fn hangs(&self, feet: Vec3) -> bool {
        self.locate(feet)
            .is_none_or(|(_, floor)| feet.y - floor > MAX_GROUNDED_STEP)
    }

    /// The way up the ladder that a walker at `feet` hangs on, if one goes on
    /// from it over `ledges` to `goal`: the lowest, where it leads to several
    /// floors.
    pub(super) fn ladder_at(&self, feet: Vec3, goal: Vec3, ledges: Ledges) -> Option<LedgeLink> {
        /// How far to the side of the climbers' line a body still holds on to
        /// the ladder. The line runs from `BACK` before it to `INTO` in it.
        const BESIDE: f32 = 3.0;
        let (goal, _) = self.locate(goal)?;
        self.ledges
            .iter()
            .filter(|link| {
                link.rungs.is_some_and(|rungs| {
                    (link.start.y..rungs.y).contains(&feet.y)
                        && flat_to_segment(feet, link.start, rungs) <= BESIDE
                }) && self.reaches(link.to, goal, ledges)
            })
            .min_by(|a, b| a.end.y.total_cmp(&b.end.y))
            .copied()
    }
}

/// Whether polygon `a` has room for every size that `b` has room for: a way
/// from or to it is then as good for them all.
fn serves(mesh: &NavMesh, a: u32, b: u32) -> bool {
    let [a, b] = [a, b].map(|polygon| mesh.polygons[polygon as usize].fits);
    a.both(b) == Some(b)
}

/// The ways up the ladder with this `front` from `start` on polygon `from`.
fn climbs(
    mesh: &NavMesh,
    world: &CollisionWorld,
    front: &Front,
    (from, start): (u32, Vec3),
) -> Vec<LedgeLink> {
    let mut ways: Vec<LedgeLink> = Vec::new();
    let mut climber = Climber {
        feet: start,
        body: AirborneController::default(),
    };
    let (mut best, mut since) = (start.y, 0);
    while since < PATIENCE && climber.feet.y < front.ends[1].y + OVER.end {
        let into = front.at(climber.feet.y) - front.outward * INTO;
        climber.toward(world, into, STRIDE);
        since += 1;
        if climber.feet.y > best + 1.0 {
            (best, since) = (climber.feet.y, 0);
        }
        let feet = climber.feet;
        // The nearest floor: a gap there is the narrowest.
        for off in OFF {
            for way in (0_u8..8).map(|way| Vec2::from_angle(f32::from(way) * 0.785)) {
                let at = feet + Vec3::new(way.x, 0.0, way.y) * off;
                let Some((to, floor)) = mesh.locate(at) else {
                    continue;
                };
                let led = |link: &LedgeLink| {
                    serves(mesh, link.to, to)
                        && mesh.island_of(link.to) == mesh.island_of(to)
                        && (link.end.y - floor).abs() < APART
                };
                let up = floor - start.y >= APART / 2.0;
                if !up || !OVER.contains(&(feet.y - floor)) || ways.iter().any(led) {
                    continue;
                }
                if let Some(end) = climber.clone().gets_off(mesh, world, at.with_y(floor)) {
                    ways.push(LedgeLink {
                        from,
                        to,
                        start,
                        end,
                        rungs: Some(into.with_y(feet.y)),
                    });
                }
            }
        }
    }
    ways
}

#[derive(Clone)]
struct Climber {
    feet: Vec3,
    body: AirborneController,
}

impl Climber {
    fn toward(&mut self, world: &CollisionWorld, to: Vec3, stride: f32) {
        let input = MotionStep {
            horizontal: (to - self.feet).with_y(0.0).clamp_length_max(stride),
            jump: false,
            seconds: SECONDS,
            height: 6.0,
        };
        self.feet = self.body.step(world, self.feet, FALLS, input);
    }

    fn stands(&self, world: &CollisionWorld) -> bool {
        self.body.peak().is_none() && world.support(self.feet).is_some()
    }

    /// Where they stand once they went from the ladder to `to`, if that is on
    /// the same floor.
    fn gets_off(mut self, mesh: &NavMesh, world: &CollisionWorld, to: Vec3) -> Option<Vec3> {
        for _ in 0..PATIENCE {
            self.toward(world, to, WALK);
            if self.feet.y < to.y - MAX_GROUNDED_STEP {
                return None;
            }
            if (self.feet - to).with_y(0.0).length() < 0.1 && self.stands(world) {
                let (on, _) = mesh.locate(self.feet)?;
                let (there, _) = mesh.locate(to)?;
                return (mesh.island_of(on) == mesh.island_of(there)).then_some(self.feet);
            }
        }
        None
    }
}
