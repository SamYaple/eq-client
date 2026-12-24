//! The lifts a route may ride, and where a walker gets on and off each.
//!
//! A lift's model can reach far from the place the zone gives it: a deck out
//! on an arm, a hub inside a tree. So nothing is taken from that place. The
//! ways across a lift are the ones the walker's own collision finds at each
//! end of its travel, with the lift standing there.
use super::{
    BODY_REACH, CollisionMesh, CollisionWorld, HARMLESS_DROP, Ledges, MAX_GROUNDED_STEP,
    navmesh::NavMesh,
    path::{NEIGHBORS, drop, walk},
};
use crate::doors::Solidity;
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::collections::{BTreeMap, HashSet};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// How far apart the places tried on a lift's floor are.
const SPACING: f32 = 2.0;
/// How far around a place on a lift its floor has to go on, so that nobody
/// rides on an arm or a rail that only holds the deck.
const ROOM: f32 = 1.25;
/// How far off the lift a walker waits for it, so that it lands beside them
/// even where they stopped short of the place by a route's reach.
const BESIDE: f32 = 3.5;
/// How far from a place on the lift the zone's own floor is looked for: from
/// just clear of the lift to past what the mesh keeps clear of a ledge.
const OUT: [f32; 4] = [BESIDE, 5.0, 7.0, 9.0];
/// Half the longest stride of an ordinary run, which the samples of play give
/// as about 4.6: a walker making for a place always stands this near it once.
const HALF_STRIDE: f32 = 2.3;
/// How far across a lift's floor a place to step down from it is looked for.
const DOWN: f32 = 40.0;
/// How far out from there they land: a stride that ends on the edge still has
/// the way down ahead of it.
const CLEAR: f32 = 5.0;
/// How near a switch a walker can use it from: the reach of an ordinary
/// use, with room for where in it they stop and for their own height.
const SWITCH_REACH: f32 = 15.0;
/// Places tried on one lift, and pairs of them tried for one way: bounds on
/// the work for a model with a large floor.
const PLACES: usize = 512;
const PAIRS: usize = 256;
/// The least upright a face may lean and still be floor to ride on.
const FLOOR: f32 = 0.7;
/// Past any zone's edge, and near enough that a step of [`SPACING`] still
/// counts in every coordinate. A lift the server places farther is none.
const FARTHEST: f32 = 65_536.0;
/// How near its end a lift counts as standing there.
const AT_END: f32 = 0.25;
/// How far from the feet a lift's floor still holds them.
pub(super) const ABOARD: f32 = 0.5;

/// A lift as the zone places it: its solid triangles at its base, in render
/// axes, and how far it goes from there, up or down.
#[derive(Clone, Debug, PartialEq)]
pub struct Lift {
    id: u8,
    origin: Vec3,
    triangles: Vec<[[f32; 3]; 3]>,
    travel: f32,
}

/// A lift at one end of its travel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiftEnd {
    /// The lift's door ID.
    pub id: u8,
    /// Whether it is the end its travel opens to, rather than its base.
    pub open: bool,
}

/// A ride on a lift from one end of its travel to the other: the feet of a
/// walker at each point of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiftLink {
    /// The end it is boarded at.
    pub(super) from: LiftEnd,
    /// Beside the lift, where the walker waits for it.
    pub(super) wait: Vec3,
    /// On the lift, where they ride.
    pub(super) board: Vec3,
    /// The same place once the lift is at its other end.
    pub(super) arrive: Vec3,
    /// On the lift, where they step off.
    pub(super) edge: Vec3,
    /// Beside the lift, off it.
    pub(super) leave: Vec3,
}

/// The lifts of a zone, for one walker's routes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lifts {
    /// Each lift, for a goal on its floor.
    all: Vec<Lift>,
    rides: Vec<LiftLink>,
    /// The mesh's drops that land where a lift's floor comes to stand.
    shafts: HashSet<u32>,
    /// The lifts no route rides any more.
    refused: Vec<u8>,
    /// The lifts that leave where they stand by themselves, each with the end
    /// it goes to.
    leaving: Vec<LiftEnd>,
}

/// Two stops a ride may join, after how far out of use reach it leaves the
/// walker, whether a stride can miss the way off, and how far apart the two are
/// on the lift: the least is best.
type Pair = ((f32, bool, f32), Stop, Stop);

/// A place on the lift beside a floor of the zone, at one end of its travel.
#[derive(Clone, Copy)]
struct Stop {
    /// On the lift, as it stands at its base.
    on: Vec3,
    /// Off it, on the zone's floor.
    off: Vec3,
    /// The mesh island that floor lies on.
    island: u32,
    /// Whether the way off holds from all around, so that no stride toward it
    /// can miss it.
    sure: bool,
}

/// A goal on a lift's floor, as it lies while the lift stands at one end.
pub(super) struct Onto {
    /// The end it lies there at.
    pub(super) end: LiftEnd,
    /// Beside the lift, where the walker waits for it.
    pub(super) wait: Vec3,
    /// On the lift, where they get on.
    pub(super) board: Vec3,
    /// The zone with the lift standing there.
    pub(super) world: CollisionWorld,
}

/// How a walker who starts on a lift leaves it.
#[derive(Clone, Copy, Debug)]
pub(super) enum WayOff {
    /// By the last steps of this ride, once the lift stands at its end.
    Ride(LiftLink),
    /// Down from a part of the lift that no way leads to its deck from: where
    /// they step off it, and where they land.
    Down(Vec3, Vec3),
}

impl WayOff {
    /// Beside the lift, off it.
    pub(super) const fn end(self) -> Vec3 {
        match self {
            Self::Ride(ride) => ride.leave,
            Self::Down(_, landing) => landing,
        }
    }
}

impl Lifts {
    /// Every way across `lifts` that `height` of walker can take, each lift
    /// with the other places that may move it: see [`Lift::links`].
    #[must_use]
    pub fn find(
        lifts: &[(Lift, Vec<Vec3>)],
        mesh: &NavMesh,
        world: &CollisionWorld,
        height: f32,
        cancelled: &AtomicBool,
    ) -> Self {
        Self {
            all: lifts.iter().map(|(lift, _)| lift.clone()).collect(),
            rides: lifts
                .iter()
                .flat_map(|(lift, switches)| lift.links(mesh, world, switches, height, cancelled))
                .collect(),
            // The mesh is baked with no lift in the zone, so a floor under
            // one is open to it.
            shafts: mesh
                .landings()
                .filter(|(_, landing)| lifts.iter().any(|(lift, _)| lift.meets(*landing)))
                .map(|(drop, _)| drop)
                .collect(),
            refused: Vec::new(),
            leaving: Vec::new(),
        }
    }

    /// The rides a route may take.
    pub fn rides(&self) -> impl Iterator<Item = &LiftLink> {
        self.rides
            .iter()
            .filter(|ride| !self.refused.contains(&ride.from.id))
    }

    /// Whether a ride on lift `id` is known, taken or not.
    pub(super) fn has(&self, id: u8) -> bool {
        self.rides.iter().any(|ride| ride.from.id == id)
    }

    /// Whether the mesh's drop lands where a lift comes to stand: on its
    /// floor when it is there, and in its way when it isn't.
    pub(super) fn in_shaft(&self, drop: u32) -> bool {
        self.shafts.contains(&drop)
    }

    /// Rides lift `id` no more.
    pub(super) fn refuse(&mut self, id: u8) {
        self.refused.push(id);
    }

    /// How a walker gets to `goal` where it lies on a lift's floor at one end
    /// of its travel, whether or not the lift stands there now.
    pub(super) fn onto(&self, world: &CollisionWorld, goal: Vec3, height: f32) -> Option<Onto> {
        self.all.iter().find_map(|lift| {
            let ends = [0.0, lift.travel];
            let at = ends.map(|rise| lift.floor_near(goal.xz(), goal.y - rise));
            if at == [false, false] {
                return None;
            }
            let worlds = lift.worlds(world, ends)?;
            [false, true]
                .into_iter()
                .zip(at)
                .zip(worlds)
                .filter_map(|((open, at), world)| at.then_some((open, world)))
                .find_map(|(open, world)| {
                    let end = LiftEnd { id: lift.id, open };
                    self.rides()
                        .filter(|ride| ride.from == end)
                        .filter(|ride| walks(&world, ride.board, goal, height))
                        .min_by(|a, b| {
                            let to = |ride: &LiftLink| ride.board.distance_squared(goal);
                            to(a).total_cmp(&to(b))
                        })
                        .map(|ride| (ride.wait, ride.board))
                        .map(|(wait, board)| Onto {
                            end,
                            wait,
                            board,
                            world,
                        })
                })
        })
    }

    /// Whether `goal` lies on a lift's floor at an end of its travel where a
    /// ride can take a walker, whether or not the lift stands there now.
    #[must_use]
    pub fn reach(&self, world: &CollisionWorld, goal: Vec3, height: f32) -> bool {
        self.onto(world, goal, height).is_some()
    }

    /// The lifts that leave where they stand by themselves.
    pub(super) fn leaving(&self) -> &[LiftEnd] {
        &self.leaving
    }

    pub(super) fn set_leaving(&mut self, leaving: Vec<LiftEnd>) {
        self.leaving = leaving;
    }

    /// `world` once the lifts that leave by themselves have, all but `kept`;
    /// None if there are none.
    pub(super) fn gone(&self, world: &CollisionWorld, kept: Option<u8>) -> Option<CollisionWorld> {
        let ids: Vec<u8> = self
            .leaving
            .iter()
            .map(|end| end.id)
            .filter(|id| Some(*id) != kept)
            .collect();
        (!ids.is_empty()).then(|| world.without_doors(&ids))
    }

    /// The way off the lift that holds a walker's `feet`, if one does. A
    /// lift's floor is no part of the mesh, so a route from there starts where
    /// that way ends. It steps down no farther than `ledges` let the walker.
    pub(super) fn off(
        &self,
        world: &CollisionWorld,
        feet: Vec3,
        height: f32,
        ledges: Ledges,
    ) -> Option<WayOff> {
        let id = world.ground_door(feet, ABOARD, ABOARD)?;
        let ride = self
            .rides
            .iter()
            .filter(|ride| ride.from.id == id)
            .map(|ride| {
                let blocked = !walks(world, feet, ride.edge, height);
                (blocked, ride.edge.distance(feet), ride)
            })
            .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)))
            .map(|(.., ride)| *ride)?;
        // On its deck, however high that stands now, or on some other part.
        let deck = |ride: &LiftLink| {
            walk(world, feet, ride.edge.xz(), height)
                .is_some_and(|end| world.ground_door(end, ABOARD, ABOARD) == Some(id))
        };
        let down = if self.rides.iter().any(deck) {
            None
        } else {
            step_down(world, id, feet, height, ledges)
        };
        Some(down.unwrap_or(WayOff::Ride(ride)))
    }

    /// Where a walker with their feet at `feet` stands for the mesh: there,
    /// or beside the lift that holds them.
    #[must_use]
    pub fn standing(&self, world: &CollisionWorld, feet: Vec3, height: f32) -> Vec3 {
        self.off(world, feet, height, Ledges::off(HARMLESS_DROP))
            .map_or(feet, WayOff::end)
    }
}

impl Lift {
    /// A lift whose own place is `origin`, where it answers a use. None for
    /// one that moves too little to take a walker anywhere, which is how a
    /// lift's own lever looks, that has no floor, or that lies past any zone.
    #[must_use]
    pub fn new(id: u8, origin: Vec3, triangles: Vec<[[f32; 3]; 3]>, travel: f32) -> Option<Self> {
        // Neither holds for a NaN.
        let within = |at: f32| at.abs() <= FARTHEST;
        (within(travel)
            && travel.abs() > MAX_GROUNDED_STEP
            && !triangles.is_empty()
            && triangles
                .as_flattened()
                .as_flattened()
                .iter()
                .all(|at| within(*at)))
        .then_some(Self {
            id,
            origin,
            triangles,
            travel,
        })
    }

    /// Every way across this lift that `height` of walker can take: up and
    /// down, one for each two islands of `mesh` it joins. `switches` are the
    /// other places that may move it; a way that waits and boards within use
    /// of one, or of the lift itself, comes before one that doesn't.
    #[must_use]
    pub fn links(
        &self,
        mesh: &NavMesh,
        world: &CollisionWorld,
        switches: &[Vec3],
        height: f32,
        cancelled: &AtomicBool,
    ) -> Vec<LiftLink> {
        let ends = [0.0, self.travel];
        let Some(worlds) = self.worlds(world, ends) else {
            return Vec::new();
        };
        let places = self.places(&worlds, ends, height, cancelled);
        let stops = [0, 1].map(|end| {
            let rise = Vec3::Y * ends[end];
            places
                .iter()
                .take_while(|_| !cancelled.load(Ordering::Relaxed))
                .filter_map(|&on| {
                    let (off, island) = self.beside(mesh, &worlds[end], on, rise, height)?;
                    let sure = NEIGHBORS.iter().all(|&(x, z)| {
                        let way = Vec2::new(f32::from(x), f32::from(z)).normalize() * HALF_STRIDE;
                        let from = on + Vec3::new(way.x, 0.0, way.y);
                        !self.covers(from) || walks(&worlds[end], from + rise, off, height)
                    });
                    Some(Stop {
                        on,
                        off,
                        island,
                        sure,
                    })
                })
                .collect::<Vec<_>>()
        });
        let mut links = Vec::new();
        for (from, to) in [(0, 1), (1, 0)] {
            let mut ways: BTreeMap<(u32, u32), Vec<Pair>> = BTreeMap::new();
            let (start, end) = (Vec3::Y * ends[from], Vec3::Y * ends[to]);
            // How far out of use of anything that moves the lift a walker is
            // while it stands at `rise`.
            let beyond = |feet: Vec3, rise: Vec3| {
                let nearest = switches
                    .iter()
                    .map(|switch| switch.distance(feet))
                    .fold((self.origin + rise).distance(feet), f32::min);
                (nearest - SWITCH_REACH).max(0.0)
            };
            for boarding in &stops[from] {
                let call = beyond(boarding.off, end) + beyond(boarding.on + start, start);
                for leaving in &stops[to] {
                    ways.entry((boarding.island, leaving.island))
                        .or_default()
                        .push((
                            (call, !leaving.sure, boarding.on.distance(leaving.on)),
                            *boarding,
                            *leaving,
                        ));
                }
            }
            for mut pairs in ways.into_values() {
                pairs.sort_by(|(a, ..), (b, ..)| {
                    a.0.total_cmp(&b.0)
                        .then(a.1.cmp(&b.1))
                        .then(a.2.total_cmp(&b.2))
                });
                let across = pairs
                    .into_iter()
                    .take(PAIRS)
                    .find(|(_, boarding, leaving)| {
                        !cancelled.load(Ordering::Relaxed)
                            && walks(&worlds[to], boarding.on + end, leaving.on + end, height)
                    });
                links.extend(across.map(|(_, boarding, leaving)| LiftLink {
                    from: LiftEnd {
                        id: self.id,
                        open: from == 1,
                    },
                    wait: boarding.off,
                    board: boarding.on + start,
                    arrive: boarding.on + end,
                    edge: leaving.on + end,
                    leave: leaving.off,
                }));
            }
        }
        links
    }

    /// `world` with this lift alone standing at each of `ends`.
    fn worlds(&self, world: &CollisionWorld, ends: [f32; 2]) -> Option<[CollisionWorld; 2]> {
        let at = |rise: f32| {
            let raised = self
                .triangles
                .iter()
                .map(|triangle| triangle.map(|[x, y, z]| [x, y + rise, z]));
            let mesh = CollisionMesh::new(raised).ok()?;
            let mut world = world.without_doors(&[self.id]);
            let lift = (Some(self.id), Arc::new(mesh), Solidity::BOTH);
            world.obstacles = world.obstacles.iter().cloned().chain([lift]).collect();
            Some(world)
        };
        Some([at(ends[0])?, at(ends[1])?])
    }

    /// The places on the lift's floor a walker can stand at both ends of its
    /// travel, as it stands at its base.
    fn places(
        &self,
        worlds: &[CollisionWorld; 2],
        ends: [f32; 2],
        height: f32,
        cancelled: &AtomicBool,
    ) -> Vec<Vec3> {
        let mut seen = HashSet::new();
        let mut places = Vec::new();
        for triangle in self.floors() {
            let [a, b, c] = triangle;
            let (low, high) = (a.min(b).min(c), a.max(b).max(c));
            for x in spaced(low.x, high.x) {
                for z in spaced(low.z, high.z) {
                    if places.len() == PLACES || cancelled.load(Ordering::Relaxed) {
                        return places;
                    }
                    let at = Vec2::new(x, z);
                    let Some(y) = height_on(triangle, at) else {
                        continue;
                    };
                    let level = (y / MAX_GROUNDED_STEP).round() + 0.0;
                    let place = [x, z, level].map(f32::to_bits);
                    if !seen.insert(place) {
                        continue;
                    }
                    let on = Vec3::new(x, y, z);
                    let room = [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y]
                        .into_iter()
                        .all(|way| self.floor_near(at + way * ROOM, y));
                    let stands = room
                        && worlds.iter().zip(ends).all(|(world, end)| {
                            let feet = on + Vec3::Y * end;
                            world
                                .support(feet)
                                .is_some_and(|floor| (floor - feet.y).abs() <= AT_END)
                                && world
                                    .clearance(feet, height, 0.0)
                                    .is_none_or(|distance| distance >= 0.0)
                        });
                    if stands {
                        places.push(on);
                    }
                }
            }
        }
        places
    }

    /// The nearest floor of the zone beside `on`, which the walker can step
    /// to and back from while the lift stands `rise` over its base, with the
    /// island it lies on.
    fn beside(
        &self,
        mesh: &NavMesh,
        world: &CollisionWorld,
        on: Vec3,
        rise: Vec3,
        height: f32,
    ) -> Option<(Vec3, u32)> {
        let feet = on + rise;
        OUT.iter().find_map(|&out| {
            NEIGHBORS.iter().find_map(|&(x, z)| {
                let way = Vec2::new(f32::from(x), f32::from(z)).normalize();
                let way = Vec3::new(way.x, 0.0, way.y);
                let at = feet + way * out;
                if self.covers(at) || self.covers(at - way * BESIDE) {
                    return None;
                }
                let (polygon, floor) = mesh.locate(at)?;
                let off = at.with_y(world.nearest_ground(
                    at.with_y(floor),
                    MAX_GROUNDED_STEP,
                    MAX_GROUNDED_STEP,
                )?);
                (walks(world, off, feet, height) && walks(world, feet, off, height))
                    .then(|| (off, mesh.island_of(polygon)))
            })
        })
    }

    /// Whether the lift has floor at this point, level with `y`.
    fn floor_near(&self, at: Vec2, y: f32) -> bool {
        self.floors()
            .filter_map(|triangle| height_on(triangle, at))
            .any(|floor| (floor - y).abs() <= ROOM)
    }

    /// Whether the lift's floor lies over or under this point, at any height.
    fn covers(&self, at: Vec3) -> bool {
        self.floors()
            .any(|triangle| height_on(triangle, Vec2::new(at.x, at.z)).is_some())
    }

    /// Whether a body standing at this point, at any height, is over or under
    /// the lift's floor.
    fn meets(&self, at: Vec3) -> bool {
        [Vec3::ZERO, Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z]
            .into_iter()
            .any(|way| self.covers(at + way * BODY_REACH))
    }

    /// The faces a walker can stand on.
    fn floors(&self) -> impl Iterator<Item = [Vec3; 3]> + '_ {
        self.triangles
            .iter()
            .map(|triangle| triangle.map(Vec3::from_array))
            .filter(|[a, b, c]| (*b - *a).cross(*c - *a).normalize_or_zero().y >= FLOOR)
    }
}

impl LiftLink {
    /// The end it is left at.
    pub(super) const fn to(&self) -> LiftEnd {
        LiftEnd {
            open: !self.from.open,
            ..self.from
        }
    }
}

/// The multiples of [`SPACING`] from `low` to `high`, with one zero.
fn spaced(low: f32, high: f32) -> impl Iterator<Item = f32> {
    let first = (low / SPACING).ceil() * SPACING + 0.0;
    std::iter::successors(Some(first), |at| Some(at + SPACING)).take_while(move |at| *at <= high)
}

/// The nearest step down that `ledges` allow off the lift `id` that holds
/// `feet`, some way across it.
fn step_down(
    world: &CollisionWorld,
    id: u8,
    feet: Vec3,
    height: f32,
    ledges: Ledges,
) -> Option<WayOff> {
    let down = ledges.down.max(MAX_GROUNDED_STEP);
    spaced(0.0, DOWN).find_map(|out| {
        NEIGHBORS.iter().find_map(|&(x, z)| {
            let way = Vec2::new(f32::from(x), f32::from(z)).normalize();
            let rim = walk(world, feet, feet.xz() + way * out, height)?;
            // Its edge is near, and the floor goes on a stride past it.
            let [near, landing] = [SPACING + BODY_REACH, CLEAR].map(|out| {
                drop(world, rim, rim.xz() + way * out, height, down)
                    .filter(|at| world.ground_door(*at, ABOARD, ABOARD) != Some(id))
            });
            near.and(landing).map(|landing| WayOff::Down(rim, landing))
        })
    })
}

/// Whether a straight walk from `from` ends on the floor at `to`.
fn walks(world: &CollisionWorld, from: Vec3, to: Vec3, height: f32) -> bool {
    walk(world, from, Vec2::new(to.x, to.z), height)
        .is_some_and(|end| (end.y - to.y).abs() <= AT_END)
}

/// The height of an upright-facing triangle over a point, if it covers it.
fn height_on(triangle: [Vec3; 3], at: Vec2) -> Option<f32> {
    let [corner, one, other] = triangle;
    let (one, other) = (one - corner, other - corner);
    let area = one.x * other.z - one.z * other.x;
    if area == 0.0 {
        return None;
    }
    let point = at - Vec2::new(corner.x, corner.z);
    let along_one = (point.x * other.z - point.y * other.x) / area;
    let along_other = (one.x * point.y - one.z * point.x) / area;
    (along_one >= 0.0 && along_other >= 0.0 && along_one + along_other <= 1.0)
        .then_some(corner.y + one.y * along_one + other.y * along_other)
}
