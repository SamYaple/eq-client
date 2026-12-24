//! A navigation mesh over a zone's collision triangles: the walkable floor as
//! convex polygons, joined where the walker can step from one to the next.
//!
//! rerecast builds the polygons a square tile at a time (the `build` module); the
//! tiles are joined where their border edges meet. A built mesh is cached by
//! its input ([`cache`]). [`MeshNavigator`] plans routes over it: an A* over
//! the polygons, the funnel through their shared edges, then every leg
//! checked by the walker's own edge tests, which stay the judge of what is
//! walkable.

mod build;
pub mod cache;
mod doors;
mod holes;
mod ladders;
mod leaps;
mod ledges;
mod navigator;
mod pads;
mod plain;
mod route;
mod seams;
mod water;

use super::{CollisionWorld, Ledges};
pub use build::{BuildReport, RefusedTile};
use glam::{Vec2, Vec3};
pub use navigator::MeshNavigator;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use water::Shores;

/// How a mesh is built.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Voxel size across, in world units.
    pub cell_size: f32,
    /// Voxel size up.
    pub cell_height: f32,
    /// A tile's side, in world units.
    pub tile: f32,
    /// The walker's radius.
    pub radius: f32,
    /// The shortest walker's height: the floor it fits under is kept.
    pub height: f32,
    /// The heights of the walker sizes the floor is tagged for, shortest
    /// first: each polygon admits the sizes its headroom fits. The first is
    /// `height`.
    pub sizes: [f32; 3],
    /// How far over its feet the walker's collision capsule floats
    /// (movement.rs's `LIFT`, not the navigator's ground reach of the same
    /// name): the build asks each size for its height plus this much
    /// headroom, as the capsule's top stands that high.
    pub lift: f32,
    /// The floor-to-ceiling room each size passes in, for a generation that
    /// ducks where its own headroom test refuses it upright; 0 for the
    /// capsule's.
    pub room: [f32; 3],
    /// How far over its feet the program raises a walking body, so what
    /// stands lower never stops it; 0 when it walks as the capsule.
    pub steps_over: f32,
    /// The highest step the walker climbs.
    pub climb: f32,
    /// The lowest floor normal's up component the walker stands on.
    pub floor_normal_y: f32,
}

/// Voxel size across: the finest the probe measured, and the only one whose
/// legs all passed the walker's edge tests or a short repair on real zones.
const CELL_SIZE: f32 = 0.2;
/// A tile's side: a few hundred voxels, so a tile builds in milliseconds.
const TILE: f32 = 48.0;

/// Threads a build takes: half the machine, so the frame, the engine's own
/// pools and the network keep the rest, and at most 8.
#[must_use]
pub fn build_threads() -> usize {
    std::thread::available_parallelism()
        .map_or(1, |n| n.get() / 2)
        .clamp(1, 8)
}

impl Settings {
    /// The walker's own limits, for a body `height` tall.
    #[must_use]
    pub fn walker(height: f32) -> Self {
        Self {
            cell_size: CELL_SIZE,
            cell_height: (CELL_SIZE / 2.0).min(0.1),
            tile: TILE,
            radius: super::BODY_REACH,
            height,
            sizes: [height; 3],
            lift: super::LIFT,
            room: [0.0; 3],
            steps_over: 0.0,
            climb: super::MAX_GROUNDED_STEP,
            // What the walk's own steps are sure to get up: `climb` in every
            // unit, 63 degrees. The collision has no limit of its own.
            floor_normal_y: 0.45,
        }
    }

    /// The walker's own limits, with the floor tagged for walkers of the
    /// three `sizes` (heights, shortest first): one build serves them all.
    ///
    /// # Panics
    ///
    /// When the sizes aren't shortest first.
    #[must_use]
    pub fn sized(sizes: [f32; 3]) -> Self {
        assert!(
            sizes[0] <= sizes[1] && sizes[1] <= sizes[2],
            "sizes shortest first: {sizes:?}"
        );
        Self {
            sizes,
            ..Self::walker(sizes[0])
        }
    }

    /// These settings with the room each size passes in set by `room`, given
    /// the size's height.
    ///
    /// # Panics
    ///
    /// When the room isn't shortest first, as the sizes are.
    #[must_use]
    pub fn with_room(self, room: impl Fn(f32) -> f32) -> Self {
        let room = self.sizes.map(room);
        assert!(
            room[0] <= room[1] && room[1] <= room[2],
            "room shortest first: {room:?}"
        );
        Self { room, ..self }
    }

    /// The headroom a span needs to fit size `index`: the room set for it, or
    /// else its capsule's top.
    #[must_use]
    pub fn clearance(&self, index: usize) -> f32 {
        if self.room[index] > 0.0 {
            self.room[index]
        } else {
            self.sizes[index] + self.lift
        }
    }
}

/// Where a polygon meets another: the shared stretch of their edges.
#[derive(Clone, Debug, PartialEq)]
struct Link {
    to: u32,
    a: Vec3,
    b: Vec3,
}

#[derive(Clone, Debug, PartialEq)]
struct Polygon {
    /// Corners, counter-clockwise seen from above.
    vertices: Vec<Vec3>,
    links: Vec<Link>,
    /// The build's sizes that can use its floor.
    fits: Fits,
}

/// Which of a build's three sizes can use some floor, a bit for each: a low
/// ceiling keeps the taller ones off, deep water the shorter.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct Fits(u8);

impl Fits {
    const ALL: Self = Self(0b111);

    /// These bits, where they name some size.
    fn read(bits: u8) -> Option<Self> {
        (bits > 0 && bits <= Self::ALL.0).then_some(Self(bits))
    }

    const fn has(self, size: u8) -> bool {
        self.0 >> size & 1 == 1
    }

    /// The sizes that can use both; None when no size can.
    fn both(self, other: Self) -> Option<Self> {
        Self::read(self.0 & other.0)
    }

    /// The tallest of them, 0 to 2.
    fn tallest(self) -> u8 {
        (0..3).rev().find(|&size| self.has(size)).unwrap_or(0)
    }
}

impl Polygon {
    /// A point on the polygon's floor: the corners' average, or where that
    /// lies off a polygon that bends round it, the middle of its first
    /// corner triangle; None for a polygon with no area.
    fn point(&self) -> Option<Vec3> {
        let on_floor = |corners: &[Vec3]| {
            #[allow(clippy::cast_precision_loss)] // A polygon has a few corners.
            let middle = corners.iter().sum::<Vec3>() / corners.len() as f32;
            height_in(&self.vertices, middle).map(|y| Vec3::new(middle.x, y, middle.z))
        };
        on_floor(&self.vertices).or_else(|| on_floor(self.vertices.get(..3)?))
    }

    /// The floor's area across, seen from above.
    fn area(&self) -> f32 {
        let Some(&first) = self.vertices.first() else {
            return 0.0;
        };
        let flat = |v: Vec3| Vec2::new(v.x, v.z);
        let first = flat(first);
        self.vertices
            .windows(2)
            .skip(1)
            .map(|pair| {
                (flat(pair[0]) - first)
                    .perp_dot(flat(pair[1]) - first)
                    .abs()
                    / 2.0
            })
            .sum()
    }
}

/// A link [`NavMesh::link_faults`] finds wrong.
#[derive(Clone, Debug)]
pub struct LinkFault {
    /// The tallest sizes that can use the polygon it leaves and the one it
    /// leads to.
    pub sizes: (u8, u8),
    /// The portal's one end.
    pub a: Vec3,
    /// Its other end.
    pub b: Vec3,
    /// How far the portal lies off the far polygon's edges, seen from
    /// above, at worst.
    pub across: f32,
    /// How far it lies above or below them there, at worst.
    pub up: f32,
    /// Whether the far polygon has no link back.
    pub one_way: bool,
}

/// How far `p` lies from the nearest edge of the polygon with these
/// corners: across, seen from above, and up or down from that edge there.
fn off_boundary(vertices: &[Vec3], p: Vec3) -> (f32, f32) {
    let flat = Vec2::new(p.x, p.z);
    (0..vertices.len())
        .map(|i| {
            let (a, b) = (vertices[i], vertices[(i + 1) % vertices.len()]);
            let (a2, b2) = (Vec2::new(a.x, a.z), Vec2::new(b.x, b.z));
            let along = b2 - a2;
            let t = if along.length_squared() > 0.0 {
                ((flat - a2).dot(along) / along.length_squared()).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (flat.distance(a2 + along * t), (a.lerp(b, t).y - p.y).abs())
        })
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .unwrap_or((f32::INFINITY, f32::INFINITY))
}

/// A built mesh.
#[derive(Debug)]
pub struct NavMesh {
    polygons: Vec<Polygon>,
    /// The build refused some coverage. Kept across cache reads and size splits.
    incomplete: bool,
    /// Each polygon's island: the set of polygons joined to it.
    island: Vec<u32>,
    islands: usize,
    /// Polygons by the index cells their bounds cover.
    index: HashMap<(i32, i32), Vec<u32>>,
    /// The mesh's outline: the stretches of polygon edges no link shares.
    outline: Vec<Outline>,
    /// The outline's stretches by the index cells their bounds cover.
    walls: HashMap<(i32, i32), Vec<u32>>,
    /// Each polygon's links' stretches with a route's room, measured when a
    /// route first comes to the polygon.
    roomy: Vec<OnceLock<Vec<(Vec3, Vec3)>>>,
    /// Short walks between polygons that share no edge, by the polygon they
    /// leave.
    seams: Vec<Seam>,
    seams_from: HashMap<u32, Vec<u32>>,
    /// Ways off a ledge onto a lower polygon, by the polygon they leave.
    ledges: Vec<LedgeLink>,
    ledges_from: HashMap<u32, Vec<u32>>,
    /// The islands each island reaches over its ledges, directly, and how far
    /// the least of the ways down and up to each rises, and which it reaches up
    /// a ladder.
    ledges_to: Vec<Vec<(u32, Over)>>,
    /// The shores for each height of body a search went through water with.
    shores: Mutex<HashMap<u32, Arc<Shores>>>,
}

/// A stretch of the mesh's outline, and the polygon whose edge it is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Outline {
    a: Vec3,
    b: Vec3,
    polygon: u32,
}

/// A way over a ledge, one way only. Off it: walking from `start` on polygon
/// `from` over its edge lands the walker at `end` on polygon `to`, lower down.
/// Or up it: the stride from `start` takes them onto its edge, at `end`, or a
/// ladder does.
#[derive(Clone, Copy, Debug, PartialEq)]
struct LedgeLink {
    from: u32,
    to: u32,
    start: Vec3,
    end: Vec3,
    /// The place in the ladder that its climber presses toward until they are
    /// as high, and then gets off to `end`.
    rungs: Option<Vec3>,
}

/// What a way over a ledge takes a walker over.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Over {
    /// An edge that rises this far, below zero for one that leads down.
    Edge(f32),
    Ladder,
}

impl Over {
    /// Whether a walker who goes over `ledges` takes it.
    fn within(self, ledges: Ledges) -> bool {
        match self {
            Self::Edge(rise) => ledges.take(rise),
            Self::Ladder => ledges.ladders,
        }
    }

    /// Whether this is a way the same way as `other`, but an easier one.
    fn compare(self, other: Self) -> Option<bool> {
        match (self, other) {
            (Self::Edge(a), Self::Edge(b)) if a.is_sign_negative() == b.is_sign_negative() => {
                Some(a.abs() < b.abs())
            }
            (Self::Ladder, Self::Ladder) => Some(false),
            _ => None,
        }
    }
}

impl LedgeLink {
    /// How far up it goes, below zero for one that leads down.
    fn rise(&self) -> f32 {
        self.end.y - self.start.y
    }

    fn over(&self) -> Over {
        match self.rungs {
            Some(_) => Over::Ladder,
            None => Over::Edge(self.rise()),
        }
    }

    /// Whether the walker's own stride takes them up it.
    fn climbs(&self) -> bool {
        matches!(self.over(), Over::Edge(rise) if rise > super::MAX_GROUNDED_STEP)
    }
}

/// A short walk from `start` on polygon `from` to `end` on polygon `to` over a
/// strip that is no part of the mesh. Each has its own way back beside it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Seam {
    from: u32,
    to: u32,
    start: Vec3,
    end: Vec3,
}

impl Seam {
    /// The same walk the other way.
    const fn back(self) -> Self {
        Self {
            from: self.to,
            to: self.from,
            start: self.end,
            end: self.start,
        }
    }

    /// The sizes that can use both ends; None when no size can.
    fn fits(&self, mesh: &NavMesh) -> Option<Fits> {
        let fits = |i: u32| mesh.polygons[i as usize].fits;
        fits(self.from).both(fits(self.to))
    }
}

/// Items by the index cells their bounds cover.
type Index = HashMap<(i32, i32), Vec<u32>>;

/// The side of an index cell, in world units.
const INDEX_CELL: f32 = 8.0;

impl NavMesh {
    /// Builds a mesh over `triangles` on `threads` threads; None when `cancel`
    /// is set before it finishes.
    #[must_use]
    pub fn build(
        triangles: &[[[f32; 3]; 3]],
        settings: &Settings,
        threads: usize,
        cancel: &AtomicBool,
    ) -> Option<(Self, BuildReport)> {
        Self::build_in(triangles, None, settings, threads, cancel)
    }

    /// [`NavMesh::build`] in `world`, the zone's own world over the same
    /// `triangles`, when there is one: the ways over its ledges are tried there, and
    /// floor where the tallest size would be under water or in lava there
    /// is left out.
    #[must_use]
    pub fn build_in(
        triangles: &[[[f32; 3]; 3]],
        world: Option<&CollisionWorld>,
        settings: &Settings,
        threads: usize,
        cancel: &AtomicBool,
    ) -> Option<(Self, BuildReport)> {
        Self::build_until(triangles, world, settings, threads, &|| {
            cancel.load(Ordering::Relaxed)
        })
    }

    fn build_until(
        triangles: &[[[f32; 3]; 3]],
        world: Option<&CollisionWorld>,
        settings: &Settings,
        threads: usize,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Option<(Self, BuildReport)> {
        let (polygons, mut report) =
            build::polygons(triangles, world, settings, threads, cancelled)?;
        let mut mesh = Self::from_parts(polygons, Vec::new(), Vec::new());
        let started = std::time::Instant::now();
        let world = match world {
            // The zone's own world, water and all, as the walker falls in it;
            // doors open and shut, so the mesh leaves them out.
            Some(world) => {
                let mut world = world.clone();
                world.set_obstacles(Vec::new());
                Some(world)
            }
            // No world to walk or drop in, so no such ways; a walk there finds
            // none either.
            None => CollisionWorld::new(triangles.iter().copied()).ok(),
        };
        let mut links = Vec::new();
        if let Some(world) = world {
            let walking = world.clone().with_low_clearance(settings.steps_over);
            let (seams, refused) =
                seams::links(&mesh, &walking, settings.sizes, threads, cancelled)?;
            report.seams = seams.len() / 2;
            report.refused_stretches = refused;
            mesh = Self::from_parts(mesh.polygons, seams, Vec::new());
            // Found for the tallest size that stands above: what it can drop
            // off or climb, every size can, and each way is tried again from
            // the real feet.
            let (ledges, refused) =
                ledges::links(&mesh, &walking, settings.sizes, threads, cancelled)?;
            report.refused_stretches += refused;
            links = ledges;
            let (ladders, refused) = ladders::links(&mesh, &world, threads, cancelled)?;
            report.refused_stretches += refused;
            report.ladders = ladders.len();
            links.extend(ladders);
        }
        report.climbs = links.iter().filter(|link| link.climbs()).count();
        report.drop_links = links.len() - report.climbs - report.ladders;
        report.drop_elapsed = started.elapsed();
        report.elapsed += report.drop_elapsed;
        let mut mesh = mesh.with_ledges(links);
        mesh.incomplete = !report.refused.is_empty()
            || report.refused_stretches > 0
            || report.failed_hole_merges > 0;
        Some((mesh, report))
    }

    fn from_parts(polygons: Vec<Polygon>, seams: Vec<Seam>, ledges: Vec<LedgeLink>) -> Self {
        let mut seams_from: HashMap<u32, Vec<u32>> = HashMap::new();
        for (i, seam) in (0..).zip(&seams) {
            seams_from.entry(seam.from).or_default().push(i);
        }
        let (island, islands) = islands(&polygons, &seams);
        let index = index(&polygons);
        let (outline, walls) = walls(&polygons);
        Self {
            roomy: polygons.iter().map(|_| OnceLock::new()).collect(),
            shores: Mutex::default(),
            polygons,
            incomplete: false,
            island,
            islands,
            index,
            outline,
            walls,
            seams,
            seams_from,
            ledges: Vec::new(),
            ledges_from: HashMap::new(),
            ledges_to: Vec::new(),
        }
        .with_ledges(ledges)
    }

    /// The mesh with `ledges` as its ways off ledges and up them.
    fn with_ledges(mut self, ledges: Vec<LedgeLink>) -> Self {
        let mut ledges_from: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut ledges_to = vec![Vec::new(); self.islands];
        for (i, link) in ledges.iter().enumerate() {
            #[allow(clippy::cast_possible_truncation)] // Links are counted in u32.
            ledges_from.entry(link.from).or_default().push(i as u32);
            let (from, to) = (
                self.island[link.from as usize],
                self.island[link.to as usize],
            );
            let reached: &mut Vec<(u32, Over)> = &mut ledges_to[from as usize];
            if from == to {
                continue;
            }
            let over = link.over();
            let known = reached
                .iter_mut()
                .filter(|(island, _)| *island == to)
                .find_map(|(_, least)| Some((over.compare(*least)?, least)));
            match known {
                Some((true, least)) => *least = over,
                Some(_) => (),
                None => reached.push((to, over)),
            }
        }
        self.ledges = ledges;
        self.ledges_from = ledges_from;
        self.ledges_to = ledges_to;
        self
    }

    /// Polygons in the mesh.
    #[must_use]
    pub fn polygon_count(&self) -> usize {
        self.polygons.len()
    }

    /// Whether refused tiles, holes or ledge probes left coverage incomplete.
    #[must_use]
    pub const fn incomplete(&self) -> bool {
        self.incomplete
    }

    /// Islands: sets of polygons joined to each other and to nothing else.
    #[must_use]
    pub const fn island_count(&self) -> usize {
        self.islands
    }

    /// The polygon under `at` whose floor is nearest its height, within a few
    /// units, and that floor's height.
    #[must_use]
    pub fn locate(&self, at: Vec3) -> Option<(u32, f32)> {
        self.index
            .get(&cell_of(Vec2::new(at.x, at.z)))?
            .iter()
            .filter_map(|&i| {
                let height = height_in(&self.polygons[i as usize].vertices, at)?;
                ((height - at.y).abs() <= 3.0).then_some((i, height))
            })
            .min_by(|a, b| (a.1 - at.y).abs().total_cmp(&(b.1 - at.y).abs()))
    }

    /// Each of the ways over the mesh's ledges, with where it ends.
    pub(super) fn landings(&self) -> impl Iterator<Item = (u32, Vec3)> {
        (0..).zip(self.ledges.iter().map(|link| link.end))
    }

    /// The floor nearest `at`'s height among the polygons under it that
    /// `keep` takes, however far from that height.
    #[must_use]
    pub fn floor_among(&self, at: Vec3, keep: impl Fn(u32) -> bool) -> Option<f32> {
        self.index
            .get(&cell_of(Vec2::new(at.x, at.z)))?
            .iter()
            .filter(|&&i| keep(i))
            .filter_map(|&i| height_in(&self.polygons[i as usize].vertices, at))
            .min_by(|a, b| (a - at.y).abs().total_cmp(&(b - at.y).abs()))
    }

    /// The place nearest across to `at`, no more than `within` from it, on the
    /// polygons that `keep` takes. Of floors about as near across, such as the
    /// ground at a tree's foot and a platform round its trunk, it takes the one
    /// nearest `at`'s height.
    #[must_use]
    pub fn nearest_among(&self, at: Vec3, within: f32, keep: impl Fn(u32) -> bool) -> Option<Vec3> {
        /// How much further across still counts as about as near.
        const ABOUT: f32 = 4.0;
        let point = Vec2::new(at.x, at.z);
        let (low, high) = (
            cell_of(point - Vec2::splat(within)),
            cell_of(point + Vec2::splat(within)),
        );
        let mut near: Vec<(f32, Vec3)> = (low.0..=high.0)
            .flat_map(|x| (low.1..=high.1).filter_map(move |z| self.index.get(&(x, z))))
            .flatten()
            .filter_map(|&i| Some((i, nearest_in(&self.polygons[i as usize].vertices, at)?)))
            .map(|(i, place)| (i, place.with_y(0.0).distance(at.with_y(0.0)), place))
            // `keep` may be slow, so it is asked for the near ones alone.
            .filter(|&(i, across, _)| across <= within && keep(i))
            .map(|(_, across, place)| (across, place))
            .collect();
        let least = near
            .iter()
            .map(|(across, _)| *across)
            .min_by(f32::total_cmp)?;
        near.retain(|(across, _)| *across <= least + ABOUT);
        let off = |(across, place): &(f32, Vec3)| across + (place.y - at.y).abs();
        near.into_iter()
            .min_by(|a, b| off(a).total_cmp(&off(b)))
            .map(|(_, place)| place)
    }

    /// How far across `at` lies from the mesh's outline, where the walkable
    /// floor ends, up to `reach`; an outline a step or more above or below
    /// `at` is another floor's and doesn't count.
    pub(super) fn room_at(&self, at: Vec3, reach: f32) -> f32 {
        self.outline_near(at, reach).map_or(reach, |(room, _)| room)
    }

    /// Where from `at`, on floor that `keep` takes, a walk straight `away` first
    /// has `room` to the mesh's outline, or has the most of it: a body can't
    /// stand on the outline itself.
    pub(super) fn off_the_wall(
        &self,
        at: Vec3,
        away: Vec3,
        room: f32,
        keep: impl Fn(u32) -> bool,
    ) -> Vec3 {
        /// How finely the way there is measured, and how much less than the
        /// room still counts as having it.
        const STEP: f32 = 0.25;
        const HAIR: f32 = 0.05;
        let mut best = (self.room_at(at, room), at);
        let mut last = at;
        for share in shares(2.0 * room, STEP) {
            if best.0 >= room - HAIR {
                break;
            }
            let next = (at + away * (2.0 * room * share)).with_y(last.y);
            let Some((_, floor)) = self.locate(next).filter(|&(polygon, _)| keep(polygon)) else {
                break;
            };
            last = next.with_y(floor);
            let there = self.room_at(last, room);
            if there > best.0 {
                best = (there, last);
            }
        }
        best.1
    }

    /// The outline's nearest point across from `at` within `reach`, and how
    /// far it is.
    pub(super) fn outline_near(&self, at: Vec3, reach: f32) -> Option<(f32, Vec2)> {
        const HEIGHT: f32 = 1.0;
        let point = Vec2::new(at.x, at.z);
        let (low, high) = (
            cell_of(point - Vec2::splat(reach)),
            cell_of(point + Vec2::splat(reach)),
        );
        (low.0..=high.0)
            .flat_map(|x| (low.1..=high.1).map(move |z| (x, z)))
            .filter_map(|cell| self.walls.get(&cell))
            .flatten()
            .filter_map(|&i| {
                let Outline { a, b, .. } = self.outline[i as usize];
                let (a2, b2) = (Vec2::new(a.x, a.z), Vec2::new(b.x, b.z));
                let along = b2 - a2;
                let t = ((point - a2).dot(along) / along.length_squared()).clamp(0.0, 1.0);
                let nearest = a2 + along * t;
                ((a.lerp(b, t).y - at.y).abs() <= HEIGHT)
                    .then(|| (point.distance(nearest), nearest))
            })
            .filter(|(room, _)| *room < reach)
            .min_by(|x, y| x.0.total_cmp(&y.0))
    }

    /// The stretch a route crosses link `k` of `polygon` by, from the
    /// link's one end to its other.
    pub(super) fn roomy(&self, polygon: u32, k: usize) -> (Vec3, Vec3) {
        self.roomy[polygon as usize].get_or_init(|| {
            self.polygons[polygon as usize]
                .links
                .iter()
                .map(|link| self.stretch(link.a, link.b, crate::movement::path::CLEARANCE))
                .collect()
        })[k]
    }

    /// The stretch of the edge from `a` to `b` a route crosses it by: the
    /// part that keeps `room` from the mesh's outline, so an end in open
    /// floor keeps its place and one at a wall moves in. An edge with no
    /// such part is crossed at the one point of it farthest from the
    /// outline.
    pub(super) fn stretch(&self, a: Vec3, b: Vec3, room: f32) -> (Vec3, Vec3) {
        // How finely the edge is measured, and how much less than the room
        // still counts as having it.
        const STEP: f32 = 0.125;
        const HAIR: f32 = 0.05;
        // As a point's own measure takes an outline for its floor's.
        const HEIGHT: f32 = 1.0;
        let flat = |v: Vec3| Vec2::new(v.x, v.z);
        // The outline's stretches near enough the edge to matter: none for
        // most edges, which then keep their whole length unmeasured.
        let (low, high) = (
            flat(a).min(flat(b)) - Vec2::splat(room),
            flat(a).max(flat(b)) + Vec2::splat(room),
        );
        let (first, last) = (cell_of(low), cell_of(high));
        let near: Vec<Outline> = (first.0..=last.0)
            .flat_map(|x| (first.1..=last.1).map(move |z| (x, z)))
            .filter_map(|cell| self.walls.get(&cell))
            .flatten()
            .map(|&i| self.outline[i as usize])
            .filter(|wall| {
                let (wall_low, wall_high) = (
                    flat(wall.a).min(flat(wall.b)),
                    flat(wall.a).max(flat(wall.b)),
                );
                wall_low.cmple(high).all() && wall_high.cmpge(low).all()
            })
            .collect();
        if near.is_empty() {
            return (a, b);
        }
        let room_at = |at: Vec3| {
            let point = flat(at);
            near.iter()
                .filter_map(|wall| {
                    let (from, along) = (flat(wall.a), flat(wall.b) - flat(wall.a));
                    let t = ((point - from).dot(along) / along.length_squared()).clamp(0.0, 1.0);
                    ((wall.a.lerp(wall.b, t).y - at.y).abs() <= HEIGHT)
                        .then(|| point.distance(from + along * t))
                })
                .fold(room, f32::min)
        };
        let width = flat(a).distance(flat(b));
        let shares = shares(width, STEP);
        let measured: Vec<f32> = shares
            .iter()
            .map(|&share| room_at(a.lerp(b, share)))
            .collect();
        // The steps with the room, or with none, the roomiest.
        let most = measured.iter().copied().fold(0.0, f32::max);
        let enough = |there: &f32| *there >= most.min(room) - HAIR;
        let (first, last) = (
            measured.iter().position(enough).unwrap_or(0),
            measured.iter().rposition(enough).unwrap_or(0),
        );
        if most >= room - HAIR {
            (a.lerp(b, shares[first]), a.lerp(b, shares[last]))
        } else {
            let middle = a.lerp(b, f32::midpoint(shares[first], shares[last]));
            (middle, middle)
        }
    }

    /// The tallest size, 0 to 2, that can use polygon `i`.
    #[must_use]
    pub fn polygon_size(&self, i: u32) -> u8 {
        self.polygons[i as usize].fits.tallest()
    }

    /// Every link whose portal doesn't lie on an edge of the polygon it
    /// leads to, within `horizontal` across and `vertical` up or down, or
    /// that the polygon it leads to has no link back for: a check of the
    /// build's links, for probes.
    #[must_use]
    pub fn link_faults(&self, horizontal: f32, vertical: f32) -> (usize, Vec<LinkFault>) {
        let mut count = 0;
        let mut faults = Vec::new();
        for (from, polygon) in self.polygons.iter().enumerate() {
            for link in &polygon.links {
                count += 1;
                let to = &self.polygons[link.to as usize];
                let off = |p: Vec3| off_boundary(&to.vertices, p);
                let (across, up) = [link.a, link.b, (link.a + link.b) / 2.0]
                    .into_iter()
                    .map(off)
                    .fold((0.0_f32, 0.0_f32), |(x, y), (a, b)| (x.max(a), y.max(b)));
                #[allow(clippy::cast_possible_truncation)] // Polygons are counted in u32.
                let one_way = !to.links.iter().any(|back| back.to == from as u32);
                if across > horizontal || up > vertical || one_way {
                    faults.push(LinkFault {
                        sizes: (polygon.fits.tallest(), to.fits.tallest()),
                        a: link.a,
                        b: link.b,
                        across,
                        up,
                        one_way,
                    });
                }
            }
        }
        (count, faults)
    }

    /// The island polygon `i` lies on. For probes.
    #[must_use]
    pub fn island_of(&self, i: u32) -> u32 {
        self.island[i as usize]
    }

    /// A point on polygon `i`'s floor, as [`far_pair`](Self::far_pair)
    /// takes it.
    #[must_use]
    pub fn polygon_point(&self, i: u32) -> Option<Vec3> {
        self.polygons[i as usize].point()
    }

    /// Whether polygons `a` and `b` lie on one island, so a walk can join them.
    #[must_use]
    pub fn connected(&self, a: u32, b: u32) -> bool {
        self.island[a as usize] == self.island[b as usize]
    }

    /// Whether a walk from polygon `a` can reach polygon `b`: on one island,
    /// or through islands that ways over `ledges` lead to.
    #[must_use]
    pub fn reaches(&self, a: u32, b: u32, ledges: Ledges) -> bool {
        self.island_reaches(self.island[a as usize], self.island[b as usize], ledges)
    }

    /// Whether a walk from anywhere on island `from` can reach island `to`:
    /// the same island, or one that ways over `ledges` lead to.
    #[must_use]
    pub fn island_reaches(&self, from: u32, to: u32, ledges: Ledges) -> bool {
        self.leads(Some(from), Some(to), ledges, &[], None)
    }

    /// Whether anything at all leads from island `from` to island `to`: ways
    /// over `ledges`, a way of `links`, from one island to another, or the
    /// water between `shores`, taken for one. An end that is None is in
    /// the water itself.
    fn leads(
        &self,
        from: Option<u32>,
        to: Option<u32>,
        ledges: Ledges,
        links: &[(u32, u32)],
        shores: Option<&Shores>,
    ) -> bool {
        let (seen, swum) = self.spread(from, ledges, links, shores);
        to.map_or(swum, |to| seen[to as usize])
    }

    /// Every island that anything at all leads to from island `from`, or from
    /// the water, as for [`leads`](Self::leads), and whether anything leads
    /// into the water.
    fn spread(
        &self,
        from: Option<u32>,
        ledges: Ledges,
        links: &[(u32, u32)],
        shores: Option<&Shores>,
    ) -> (Vec<bool>, bool) {
        let mut seen = vec![false; self.islands];
        let mut swum = false;
        let mut stack = vec![from];
        while let Some(at) = stack.pop() {
            let Some(at) = at else {
                if !std::mem::replace(&mut swum, true) {
                    stack.extend(shores.into_iter().flat_map(|s| &s.out).map(|&on| Some(on)));
                }
                continue;
            };
            if std::mem::replace(&mut seen[at as usize], true) {
                continue;
            }
            if shores.is_some_and(|shores| shores.into.contains(&at)) {
                stack.push(None);
            }
            let steps = self.ledges_to[at as usize].iter();
            stack.extend(
                steps
                    .filter(|way| way.1.within(ledges))
                    .map(|way| Some(way.0)),
            );
            let over = links.iter().filter(|link| link.0 == at);
            stack.extend(over.map(|link| Some(link.1)));
        }
        (seen, swum)
    }

    /// The ways [`spread`](Self::spread) takes from one island to another, the
    /// water being None.
    fn ways<'a>(
        &'a self,
        ledges: Ledges,
        links: &'a [(u32, u32)],
        shores: Option<&'a Shores>,
    ) -> impl Iterator<Item = (Option<u32>, Option<u32>)> + 'a {
        let off = (0..).zip(&self.ledges_to).flat_map(move |(at, steps)| {
            let steps = steps.iter().filter(move |way| way.1.within(ledges));
            steps.map(move |way| (Some(at), Some(way.0)))
        });
        let over = links.iter().map(|link| (Some(link.0), Some(link.1)));
        let shores = shores.into_iter().flat_map(|shores| {
            let into = shores.into.iter().map(|&at| (Some(at), None));
            into.chain(shores.out.iter().map(|&at| (None, Some(at))))
        });
        off.chain(over).chain(shores)
    }

    /// The shores for a body `height` tall in this mesh's zone.
    fn shores(&self, world: &CollisionWorld, height: f32) -> Arc<Shores> {
        let mut known = crate::locks::lock(&self.shores);
        let shores = known
            .entry(height.to_bits())
            .or_insert_with(|| Arc::new(Shores::of(self, world, height)));
        Arc::clone(shores)
    }

    /// Two points far apart on the largest island, on its floor: from any of
    /// its polygons the farthest one, then the farthest from that. For
    /// probes, where no route is given.
    #[must_use]
    pub fn far_pair(&self) -> Option<(Vec3, Vec3)> {
        self.far_pair_where(|_| true)
    }

    /// [`far_pair`](Self::far_pair) over only the polygons whose floor
    /// centre `keep` takes, on the island most of them lie on.
    #[must_use]
    pub fn far_pair_where(&self, keep: impl Fn(Vec3) -> bool) -> Option<(Vec3, Vec3)> {
        let kept: Vec<(Vec3, u32)> = self
            .polygons
            .iter()
            .zip(&self.island)
            .filter_map(|(polygon, &island)| Some((polygon.point()?, island)))
            .filter(|&(at, _)| keep(at))
            .collect();
        let mut sizes = vec![0_usize; self.islands];
        for &(_, island) in &kept {
            sizes[island as usize] += 1;
        }
        let largest = (0..self.islands)
            .filter(|&i| sizes[i] > 0)
            .max_by_key(|&i| (sizes[i], std::cmp::Reverse(i)))?;
        let on_island: Vec<Vec3> = kept
            .into_iter()
            .filter(|&(_, island)| island as usize == largest)
            .map(|(at, _)| at)
            .collect();
        let farthest = |from: Vec3| {
            on_island
                .iter()
                .copied()
                .max_by(|a, b| a.distance(from).total_cmp(&b.distance(from)))
        };
        let a = farthest(*on_island.first()?)?;
        Some((a, farthest(a)?))
    }

    /// Ways off ledges, as where each leaves its ledge and where it lands.
    pub fn drop_links(&self) -> impl Iterator<Item = (Vec3, Vec3)> + '_ {
        self.ledges
            .iter()
            .filter(|link| link.rise() < 0.0)
            .map(|link| (link.start, link.end))
    }

    /// The floor's area across, summed over the polygons a walker of `size`
    /// (0 to 2) may use. For probes comparing builds.
    #[must_use]
    pub fn floor_area(&self, size: u8) -> f32 {
        self.polygons
            .iter()
            .filter(|polygon| polygon.fits.has(size))
            .map(Polygon::area)
            .sum()
    }

    /// The island with the most floor, by area across, and how clearly it
    /// is the zone's main one. Floor `dry` refuses (water or lava) doesn't
    /// count towards an island's area; in a zone with no dry floor at all
    /// the island with the most floor of any kind is the main one. None for
    /// a mesh without polygons. Our rule, for weighing where players walk
    /// (the select spot check), not the program's.
    #[must_use]
    pub fn main_island(&self, dry: impl Fn(Vec3) -> bool) -> Option<MainIsland> {
        let (areas, is_dry) = self.weighed_areas(dry);
        let mut order: Vec<usize> = (0..self.islands).collect();
        order.sort_by(|&a, &b| areas[b].total_cmp(&areas[a]).then(a.cmp(&b)));
        let island = *order.first()?;
        #[allow(clippy::cast_possible_truncation)] // Island counts fit u32.
        Some(MainIsland {
            island: island as u32,
            area: areas[island],
            total: areas.iter().sum(),
            runner_up: order.get(1).map_or(0.0, |&next| areas[next]),
            dry: is_dry,
        })
    }

    /// The islands whose floor, weighed as [`NavMesh::main_island`] weighs
    /// it, is at least `share` of the main island's: where a zone's players
    /// walk, since the mesh can split floors a player walks as one (a door,
    /// a lift, a teleport pad) into islands of like size. The main island
    /// first. Our rule, for the select spot check.
    #[must_use]
    pub fn walked_islands(&self, dry: impl Fn(Vec3) -> bool, share: f32) -> Vec<u32> {
        let (areas, _) = self.weighed_areas(dry);
        let Some(main) = areas.iter().copied().reduce(f32::max) else {
            return Vec::new();
        };
        let mut walked: Vec<u32> = (0..self.islands)
            .filter(|&island| areas[island] > 0.0 && areas[island] >= main * share)
            .map(|island| u32::try_from(island).unwrap_or(u32::MAX))
            .collect();
        walked.sort_by(|&a, &b| {
            areas[b as usize]
                .total_cmp(&areas[a as usize])
                .then(a.cmp(&b))
        });
        walked
    }

    /// Each island's floor area across, dry floor only where the mesh has
    /// any (and whether it has).
    fn weighed_areas(&self, dry: impl Fn(Vec3) -> bool) -> (Vec<f32>, bool) {
        let mut all = vec![0.0_f32; self.islands];
        let mut wet_free = vec![0.0_f32; self.islands];
        for (polygon, &island) in self.polygons.iter().zip(&self.island) {
            let area = polygon.area();
            all[island as usize] += area;
            if polygon.point().is_some_and(&dry) {
                wet_free[island as usize] += area;
            }
        }
        let is_dry = wet_free.iter().any(|&area| area > 0.0);
        (if is_dry { wet_free } else { all }, is_dry)
    }

    /// The floor area across of island `island`, all its polygons counted.
    #[must_use]
    pub fn island_area(&self, island: u32) -> f32 {
        self.polygons
            .iter()
            .zip(&self.island)
            .filter(|&(_, &of)| of == island)
            .map(|(polygon, _)| polygon.area())
            .sum()
    }

    /// The mesh a walker of `size` (0 to 2) uses: only the polygons that fit
    /// it, so an edge to one too low or too deep for it is outline, and only
    /// the seams and ways over ledges between them.
    #[must_use]
    pub fn for_size(&self, size: u8) -> Self {
        const GONE: u32 = u32::MAX;
        let mut kept = vec![GONE; self.polygons.len()];
        let mut polygons = Vec::new();
        for (i, polygon) in self.polygons.iter().enumerate() {
            if polygon.fits.has(size) {
                #[allow(clippy::cast_possible_truncation)] // Polygons are counted in u32.
                let at = polygons.len() as u32;
                kept[i] = at;
                polygons.push(polygon.clone());
            }
        }
        for polygon in &mut polygons {
            polygon.links.retain_mut(|link| {
                link.to = kept[link.to as usize];
                link.to != GONE
            });
        }
        let ledges = self
            .ledges
            .iter()
            .filter_map(|link| {
                let (from, to) = (kept[link.from as usize], kept[link.to as usize]);
                (from != GONE && to != GONE).then_some(LedgeLink { from, to, ..*link })
            })
            .collect();
        let seams = self
            .seams
            .iter()
            .filter_map(|seam| {
                let (from, to) = (kept[seam.from as usize], kept[seam.to as usize]);
                (from != GONE && to != GONE).then_some(Seam { from, to, ..*seam })
            })
            .collect();
        let mut sized = Self::from_parts(polygons, seams, ledges);
        sized.incomplete = self.incomplete;
        sized
    }

    /// The mesh split for the build's three walker `sizes` (heights, shortest
    /// first, as in [`Settings::sizes`]). The shortest walks on all of it,
    /// but for floor under water only a taller one can wade.
    #[must_use]
    pub fn split(self, sizes: [f32; 3]) -> SizedMeshes {
        // Sizes of one height share a mesh: a plain build tags every
        // polygon for all three. A large zone's takes seconds to sort out, so
        // each has its own thread.
        let (short, medium, tall) = std::thread::scope(|scope| {
            let this = &self;
            let kept_for = |size: u8| {
                (sizes[usize::from(size)] > sizes[usize::from(size) - 1])
                    .then(|| Arc::new(this.for_size(size)))
            };
            let deep = self.polygons.iter().any(|polygon| !polygon.fits.has(0));
            let short = scope.spawn(move || deep.then(|| Arc::new(this.for_size(0))));
            let tall = scope.spawn(move || kept_for(2));
            let medium = kept_for(1);
            let done = |thread: std::thread::ScopedJoinHandle<'_, _>| {
                thread
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            };
            (done(short), medium, done(tall))
        });
        let short = short.unwrap_or_else(|| Arc::new(self));
        let medium = medium.unwrap_or_else(|| Arc::clone(&short));
        let tall = tall.unwrap_or_else(|| Arc::clone(&medium));
        SizedMeshes {
            sizes,
            meshes: [short, medium, tall],
        }
    }
}

/// A mesh's island with the most floor ([`NavMesh::main_island`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MainIsland {
    /// The island.
    pub island: u32,
    /// Its floor area across, dry floor only where the mesh has any.
    pub area: f32,
    /// Every island's floor area across, counted the same way.
    pub total: f32,
    /// The next largest island's area, counted the same way.
    pub runner_up: f32,
    /// Whether the areas count dry floor only; false where the mesh has none.
    pub dry: bool,
}

impl MainIsland {
    /// Whether it is clearly the main one: at least half the floor, and
    /// more than twice the next largest island. Our rule.
    #[must_use]
    pub fn clear(&self) -> bool {
        self.area * 2.0 >= self.total && self.runner_up * 2.0 < self.area
    }
}

/// One build's meshes for its three walker sizes.
#[derive(Debug, Clone)]
pub struct SizedMeshes {
    sizes: [f32; 3],
    meshes: [Arc<NavMesh>; 3],
}

impl SizedMeshes {
    /// The size, 0 to 2, a walker `height` tall uses: the smallest at least
    /// its height. None for a walker taller than the tallest size, which
    /// stays on the grid rather than take a mesh for a shorter body.
    #[must_use]
    pub fn size_for(&self, height: f32) -> Option<u8> {
        // A hair of slack for heights measured from the same model twice.
        const SLACK: f32 = 1e-3;
        (0..3_u8).find(|&size| height <= self.sizes[size as usize] + SLACK)
    }

    /// The mesh a walker `height` tall uses, as [`SizedMeshes::size_for`]
    /// picks it.
    #[must_use]
    pub fn for_height(&self, height: f32) -> Option<Arc<NavMesh>> {
        self.size_for(height)
            .map(|size| Arc::clone(&self.meshes[size as usize]))
    }

    /// The three sizes' heights, shortest first.
    #[must_use]
    pub const fn sizes(&self) -> [f32; 3] {
        self.sizes
    }
}

/// Each polygon's island, and how many there are: polygons an edge or a seam
/// joins are on one.
fn islands(polygons: &[Polygon], seams: &[Seam]) -> (Vec<u32>, usize) {
    const NONE: u32 = u32::MAX;
    let mut beyond: HashMap<u32, Vec<u32>> = HashMap::new();
    for seam in seams {
        beyond.entry(seam.from).or_default().push(seam.to);
    }
    let mut island = vec![NONE; polygons.len()];
    let mut count = 0;
    for (seed, _) in (0..).zip(polygons) {
        if island[seed as usize] != NONE {
            continue;
        }
        island[seed as usize] = count;
        let mut stack = vec![seed];
        while let Some(at) = stack.pop() {
            let over = beyond.get(&at).into_iter().flatten().copied();
            for to in polygons[at as usize]
                .links
                .iter()
                .map(|link| link.to)
                .chain(over)
            {
                if island[to as usize] == NONE {
                    island[to as usize] = count;
                    stack.push(to);
                }
            }
        }
        count += 1;
    }
    (island, count as usize)
}

/// The shares, 0 to 1, of a stretch `length` long at each step of at most
/// `step` along it, both ends among them.
pub(super) fn shares(length: f32, step: f32) -> Vec<f32> {
    let steps = (length / step).ceil().max(1.0);
    let mut shares = Vec::new();
    let mut at = 0.0;
    while at <= steps {
        shares.push(at / steps);
        at += 1.0;
    }
    shares
}

#[allow(clippy::cast_possible_truncation)] // Zone coordinates are far inside i32 cells.
fn cell_of(v: Vec2) -> (i32, i32) {
    (
        (v.x / INDEX_CELL).floor() as i32,
        (v.y / INDEX_CELL).floor() as i32,
    )
}

fn index(polygons: &[Polygon]) -> HashMap<(i32, i32), Vec<u32>> {
    let mut index: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
    for (i, polygon) in polygons.iter().enumerate() {
        let (min, max) = polygon.vertices.iter().fold(
            (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
            |(min, max), v| (min.min(Vec2::new(v.x, v.z)), max.max(Vec2::new(v.x, v.z))),
        );
        let (low, high) = (cell_of(min), cell_of(max));
        for x in low.0..=high.0 {
            for z in low.1..=high.1 {
                #[allow(clippy::cast_possible_truncation)] // Polygons are counted in u32.
                index.entry((x, z)).or_default().push(i as u32);
            }
        }
    }
    index
}

/// The stretches of each polygon's edges that no link of its covers, and
/// them by the index cells their bounds cover.
fn walls(polygons: &[Polygon]) -> (Vec<Outline>, Index) {
    // How near a link's end lies to an edge to count as on it, and the
    // shortest stretch kept.
    const ON: f32 = 0.02;
    const SHORTEST: f32 = 0.01;
    let flat = |v: Vec3| Vec2::new(v.x, v.z);
    let mut outline = Vec::new();
    let mut walls = Index::new();
    for (owner, polygon) in polygons.iter().enumerate() {
        let corners = polygon.vertices.len();
        for corner in 0..corners {
            let (a, b) = (
                polygon.vertices[corner],
                polygon.vertices[(corner + 1) % corners],
            );
            let along = flat(b) - flat(a);
            let span = along.length();
            if span < SHORTEST {
                continue;
            }
            // Where along the edge, 0 to 1, a point lies, when it's on it.
            let on = |v: Vec3| {
                let share = (flat(v) - flat(a)).dot(along) / (span * span);
                let off = (flat(v) - flat(a)).perp_dot(along).abs() / span;
                (off <= ON && (-0.01..=1.01).contains(&share)).then_some(share.clamp(0.0, 1.0))
            };
            let mut covered: Vec<(f32, f32)> = polygon
                .links
                .iter()
                .filter_map(|link| {
                    let (first, second) = (on(link.a)?, on(link.b)?);
                    Some((first.min(second), first.max(second)))
                })
                .collect();
            covered.sort_by(|x, y| x.0.total_cmp(&y.0));
            let mut from = 0.0_f32;
            let mut stretches = Vec::new();
            for (start, end) in covered.into_iter().chain([(1.0, 1.0)]) {
                if (start - from) * span >= SHORTEST {
                    stretches.push((a.lerp(b, from), a.lerp(b, start)));
                }
                from = from.max(end);
            }
            for (p, q) in stretches {
                let (low, high) = (cell_of(flat(p).min(flat(q))), cell_of(flat(p).max(flat(q))));
                #[allow(clippy::cast_possible_truncation)] // Counted in u32.
                let i = outline.len() as u32;
                for x in low.0..=high.0 {
                    for z in low.1..=high.1 {
                        walls.entry((x, z)).or_default().push(i);
                    }
                }
                #[allow(clippy::cast_possible_truncation)] // Polygons are counted in u32.
                outline.push(Outline {
                    a: p,
                    b: q,
                    polygon: owner as u32,
                });
            }
        }
    }
    (outline, walls)
}

/// The height of a convex polygon's surface under `at`, from the fan triangle
/// that holds it; None when `at` is outside it.
fn height_in(vertices: &[Vec3], at: Vec3) -> Option<f32> {
    // A hair outside an edge still counts, so a point on a shared edge finds
    // a polygon on either side.
    const EDGE: f32 = -1e-3;
    let flat = |v: Vec3| Vec2::new(v.x, v.z);
    let point = flat(at);
    let first = *vertices.first()?;
    vertices.windows(2).skip(1).find_map(|pair| {
        let (second, third) = (pair[0], pair[1]);
        let area = (flat(second) - flat(first)).perp_dot(flat(third) - flat(first));
        if area.abs() < 1e-6 {
            return None;
        }
        let u = (flat(second) - point).perp_dot(flat(third) - point) / area;
        let v = (flat(third) - point).perp_dot(flat(first) - point) / area;
        let w = 1.0 - u - v;
        (u >= EDGE && v >= EDGE && w >= EDGE).then_some(u * first.y + v * second.y + w * third.y)
    })
}

/// The place of the polygon with these corners that lies nearest across to
/// `at`: there, or a hair inside its nearest edge.
fn nearest_in(vertices: &[Vec3], at: Vec3) -> Option<Vec3> {
    const HAIR: f32 = 0.01;
    if let Some(height) = height_in(vertices, at) {
        return Some(at.with_y(height));
    }
    let middle = vertices.iter().sum::<Vec3>() / f32::from(u16::try_from(vertices.len()).ok()?);
    let point = at.with_y(0.0);
    let ends = vertices.iter().zip(vertices.iter().cycle().skip(1));
    ends.map(|(&a, &b)| {
        let along = (b - a).with_y(0.0);
        let share = (point - a).with_y(0.0).dot(along) / along.length_squared().max(1e-6);
        let edge = a.lerp(b, share.clamp(0.0, 1.0));
        edge.move_towards(middle, HAIR)
    })
    .min_by(|a, b| {
        let across = |place: &Vec3| place.with_y(0.0).distance_squared(point);
        across(a).total_cmp(&across(b))
    })
}

#[cfg(test)]
mod closed_tests;
#[cfg(test)]
mod leaps_tests;
#[cfg(test)]
mod tests;
