//! Planning over the mesh: an A* over the polygons and the drops off their
//! ledges, run a budget at a time, then the funnel through the edges they
//! share.

use super::water::{STROKE_TOLL, Stroke, Water};
use super::{LedgeLink, NavMesh};
use crate::movement::{
    CollisionWorld, Ledges, Lifts, MAX_GROUNDED_STEP, Passage,
    path::{CLEARANCE, DOOR_TOLL, LIFT_TOLL, grade_cost, step_cost},
};
use glam::{Vec2, Vec3};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::sync::Arc;

/// An edge crossed: the stretch of it that keeps the route's room from the
/// mesh's outline, its ends left then right for a walker crossing it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Portal {
    pub left: Vec3,
    pub right: Vec3,
}
#[derive(Clone, Copy, Debug)]
pub(super) struct GroundLink {
    pub passage: Option<Passage>,
    pub from: u32,
    pub to: u32,
    pub start: Vec3,
    pub end: Vec3,
}

/// What a unit walked ducked costs over one walked upright: about what the
/// slower pace does (inferred).
const DUCK_TOLL: f32 = 1.0;
/// How far apart a move is looked up from for a ceiling too low to walk
/// upright under.
const LOOK: f32 = 4.0;

/// What the way from `start` to `end` through `passage` costs: a walk its
/// length, a door a toll more, a pad the toll alone and a lift a longer one
/// for the wait, so a route takes none of them to save a few steps.
pub(super) fn passage_cost(passage: Option<Passage>, start: Vec3, end: Vec3) -> f32 {
    match passage {
        None | Some(Passage::Board(_) | Passage::Alight(_) | Passage::Climb | Passage::Ladder) => {
            start.distance(end)
        }
        Some(Passage::Door(_) | Passage::Leap) => start.distance(end) + DOOR_TOLL,
        Some(Passage::Pad) => DOOR_TOLL,
        Some(Passage::Ride(_)) => start.distance(end) + LIFT_TOLL,
        Some(Passage::Swim) => start.distance(end) * STROKE_TOLL,
    }
}

/// A polygon's best cost, where it was entered, and the polygon and way it
/// was entered by.
type Reached = (f32, Vec3, Option<(u32, Via)>);

/// How a polygon was entered from the one before.
#[derive(Clone, Copy, Debug)]
enum Via {
    /// Across the shared edge of that polygon's link.
    Link(usize),
    /// Over a strip by the mesh's seam.
    Seam(u32),
    /// Off a ledge or up one by the mesh's way.
    Ledge(u32),
    /// A collision-checked walk through a doorway, or a pad or lift.
    Ground(usize),
    /// Through water, past two places on the way.
    Swim([Vec3; 2]),
}

/// A step along a corridor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Crossing {
    /// Across an edge two polygons share.
    Edge(Portal),
    /// Off a ledge or up one: walk to `start`, then step off or stride up and
    /// stand at `end`. Or up a ladder, by the place in it that is pressed toward.
    Ledge {
        start: Vec3,
        end: Vec3,
        rungs: Option<Vec3>,
    },
    /// A grounded walk between islands, possibly through a listed doorway,
    /// or a step onto a pad and its arrival.
    Ground {
        passage: Option<Passage>,
        start: Vec3,
        end: Vec3,
    },
    /// Through water from one place to the next, past two on the way.
    Swim {
        from: Vec3,
        over: [Vec3; 2],
        to: Vec3,
    },
}

impl Crossing {
    /// The stretch it is made over: the edge's ends, or its own.
    pub const fn stretch(&self) -> (Vec3, Vec3) {
        match *self {
            Self::Edge(Portal { left, right }) => (left, right),
            Self::Ground { start, end, .. } | Self::Ledge { start, end, .. } => (start, end),
            Self::Swim { from, to, .. } => (from, to),
        }
    }
}

/// Boxes a request treats apart from the rest: doors. A move across the
/// floor that passes through one costs a toll, or can't be made. Only the
/// moves through a door's own box are marked, so the rooms on either side of
/// it stay as they are.
#[derive(Clone, Default)]
pub(super) struct Areas {
    /// Boxes, low corner then high, that cost `toll` more to pass through.
    pub tolled: Vec<(Vec3, Vec3)>,
    /// The toll.
    pub toll: f32,
    /// Boxes no move passes through.
    pub closed: Vec<(Vec3, Vec3)>,
    /// How far below a box's bottom a floor still meets it.
    pub below: f32,
    /// Moves from one polygon to the next that a walker was refused.
    pub refused: HashSet<(u32, u32)>,
    /// For a walker who ducks: the world, and how far over the floor a ceiling
    /// has to be to walk upright under it.
    pub low: Option<(CollisionWorld, f32)>,
}

impl Areas {
    /// What a straight move from `a` to `b` costs beyond its length; None
    /// when it can't be made.
    pub(super) fn cost(&self, a: Vec3, b: Vec3) -> Option<f32> {
        let through = |&(low, high): &(Vec3, Vec3)| crosses(a, b, low, high, self.below);
        if self.closed.iter().any(through) {
            return None;
        }
        let door = if self.tolled.iter().any(through) {
            self.toll
        } else {
            0.0
        };
        Some(door + self.ducked(a, b) * DUCK_TOLL)
    }

    /// How much of the move from `a` to `b` the walker goes ducked.
    fn ducked(&self, a: Vec3, b: Vec3) -> f32 {
        let Some((world, room)) = &self.low else {
            return 0.0;
        };
        let knees = MAX_GROUNDED_STEP;
        let long = a.distance(b);
        super::shares(long, LOOK)
            .windows(2)
            .filter(|share| {
                let at = a.lerp(b, f32::midpoint(share[0], share[1]));
                world
                    .ray_distance(at + Vec3::Y * knees, Vec3::Y, room - knees)
                    .is_some()
            })
            .map(|share| (share[1] - share[0]) * long)
            .sum()
    }
}

/// Whether the segment from `a` to `b` passes through the box from `low` to
/// `high` seen from above, at a height between `below` under its bottom and
/// its top.
fn crosses(a: Vec3, b: Vec3, low: Vec3, high: Vec3, below: f32) -> bool {
    if a.y.max(b.y) < low.y - below || a.y.min(b.y) > high.y {
        return false;
    }
    entry(a, b, low, high).is_some()
}

/// How far along the segment from `a` to `b`, from 0 to 1, it first enters
/// the box from `low` to `high` seen from above; None when it misses it.
pub(super) fn entry(a: Vec3, b: Vec3, low: Vec3, high: Vec3) -> Option<f32> {
    // The slab test, across x and z.
    let (mut enter, mut leave) = (0.0_f32, 1.0_f32);
    for (from, to, low, high) in [(a.x, b.x, low.x, high.x), (a.z, b.z, low.z, high.z)] {
        let delta = to - from;
        if delta.abs() < f32::EPSILON {
            if from < low || from > high {
                return None;
            }
            continue;
        }
        let (t0, t1) = ((low - from) / delta, (high - from) / delta);
        enter = enter.max(t0.min(t1));
        leave = leave.min(t0.max(t1));
        if enter > leave {
            return None;
        }
    }
    Some(enter)
}

/// An A* from the polygon under the start to the polygon under the goal.
pub(super) struct PolygonSearch {
    goal: Vec3,
    to: u32,
    weight: f32,
    areas: Areas,
    /// The estimate past which the search gives up.
    limit: f32,
    /// How far over a ledge of the mesh's the search goes.
    ledges: Ledges,
    /// The zone's lifts, which come down where some of those ways end.
    lifts: Arc<Lifts>,
    ground_links: Vec<GroundLink>,
    /// Where each pad is stepped on, and the least way on to the goal from
    /// where it lands.
    pads: Vec<(Vec3, f32)>,
    /// The zone's water, for a walker who may swim it.
    water: Option<Box<Water>>,
    best: HashMap<u32, Reached>,
    done: HashSet<u32>,
    open: BinaryHeap<Open>,
    expanded: usize,
}

/// A polygon waiting to be expanded, cheapest estimate first.
pub(super) struct Open(pub f32, pub u32);

impl PartialEq for Open {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Open {}

impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Open {
    fn cmp(&self, other: &Self) -> Ordering {
        // Reversed, so the heap pops the cheapest; ties by polygon so the
        // order never depends on insertion.
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}

/// A move the search can make from one polygon to the next.
struct Step {
    to: u32,
    /// Where on the polygon it leaves, and where it comes onto the next.
    leave: Vec3,
    entry: Vec3,
    /// What it costs from the one to the other.
    extra: f32,
    via: Via,
    /// Stands by for an entry that was refused.
    spare: bool,
}

/// How an A* slice ended.
#[derive(Debug, PartialEq)]
pub(super) enum Corridor {
    /// More slices needed.
    Searching,
    /// The steps taken, in order, from the start polygon to the goal's.
    Found(Vec<Crossing>),
    /// No polygon path joins them.
    Failed,
}

/// Use the slope of the face even when the search enters and leaves it
/// at the same height. Its normal gives rise over run across the slope.
fn ground_cost(mesh: &NavMesh, at: u32) -> f32 {
    // A swim can leave and reach points outside the floor polygons.
    let Some((&origin, corners)) = mesh
        .polygons
        .get(at as usize)
        .and_then(|p| p.vertices.split_first())
    else {
        return 1.0;
    };
    let normal = corners.windows(2).fold(Vec3::ZERO, |sum, edge| {
        sum + (edge[0] - origin).cross(edge[1] - origin)
    });
    grade_cost(normal.with_y(0.0).length_squared(), normal.y * normal.y)
}

impl PolygonSearch {
    /// A search from `start` on polygon `from` to `goal` on polygon `to`,
    /// with the distance still to go weighed `weight` times; it may
    /// go off `ledges` and up them.
    pub fn new(
        (start, from): (Vec3, u32),
        (goal, to): (Vec3, u32),
        weight: f32,
        areas: Areas,
        ledges: Ledges,
    ) -> Self {
        Self {
            goal,
            to,
            weight,
            areas,
            limit: f32::INFINITY,
            ledges,
            lifts: Arc::default(),
            ground_links: Vec::new(),
            pads: Vec::new(),
            water: None,
            best: HashMap::from([(from, (0.0, start, None))]),
            done: HashSet::new(),
            open: BinaryHeap::from([Open(weight * start.distance(goal), from)]),
            expanded: 0,
        }
    }

    pub fn with_ground_links(mut self, ground_links: Vec<GroundLink>) -> Self {
        self.ground_links = ground_links;
        let pads: Vec<_> = self
            .ground_links
            .iter()
            .filter(|link| link.passage == Some(Passage::Pad))
            .map(|link| (link.start, link.end))
            .collect();
        self.pads = pads
            .iter()
            .map(|(start, end)| (*start, end.distance(self.goal)))
            .collect();
        // One pad can lead on to the next: as often as there are pads.
        for _ in 0..pads.len() {
            let mut nearer = false;
            for (index, (_, end)) in pads.iter().enumerate() {
                let rest = self.ahead(*end);
                if rest < self.pads[index].1 {
                    self.pads[index].1 = rest;
                    nearer = true;
                }
            }
            if !nearer {
                break;
            }
        }
        self
    }

    /// The least way there can be from `at` to the goal, by a pad or without.
    fn ahead(&self, at: Vec3) -> f32 {
        self.pads
            .iter()
            .map(|(start, rest)| at.distance(*start) + rest)
            .fold(at.distance(self.goal), f32::min)
    }

    /// Takes no way over a ledge that ends under one of `lifts`.
    pub fn with_lifts(mut self, lifts: Arc<Lifts>) -> Self {
        self.lifts = lifts;
        self
    }

    /// Goes on through `water`.
    pub fn with_water(mut self, water: Option<Box<Water>>) -> Self {
        self.water = water;
        self
    }

    /// The water it went through, for the next search of the same way.
    pub const fn water_back(&mut self) -> Option<Box<Water>> {
        self.water.take()
    }

    /// Gives up once every way left is estimated longer than `limit`.
    pub const fn with_limit(mut self, limit: f32) -> Self {
        self.limit = limit;
        self
    }

    pub const fn areas(&self) -> &Areas {
        &self.areas
    }

    /// Which polygons of `mesh` it got to.
    pub fn reached(&self, mesh: &NavMesh) -> Vec<bool> {
        let polygons = 0..mesh.polygons.len();
        polygons
            .map(|polygon| u32::try_from(polygon).is_ok_and(|at| self.done.contains(&at)))
            .collect()
    }

    /// Polygons expanded so far.
    pub const fn expanded(&self) -> usize {
        self.expanded
    }

    /// Estimate several approaches in a single outward search. With zero
    /// heuristic weight the reference point only guides where an edge is
    /// crossed. Charge the final stretch separately for each destination,
    /// even when two of them share a polygon.
    pub fn order_goals(mut self, mesh: &NavMesh, goals: &mut [Vec3], cancelled: impl Fn() -> bool) {
        let points: Vec<_> = goals
            .iter()
            .copied()
            .map(|point| (point, mesh.locate(point).map(|(id, _)| id)))
            .collect();
        let mut left: HashSet<_> = points.iter().filter_map(|(_, id)| *id).collect();
        while !left.is_empty() {
            if cancelled() {
                return;
            }
            if !matches!(self.advance_toward(mesh, 500, None), Corridor::Searching) {
                break;
            }
            left.retain(|id| !self.done.contains(id));
        }
        let estimate = |&(goal, id): &(Vec3, Option<u32>)| {
            let id = id?;
            let &(cost, at, _) = self.best.get(&id)?;
            let toll = self.areas.cost(at, goal)?;
            Some(cost + at.distance(goal) * ground_cost(mesh, id) + toll)
        };
        // Stable: equal estimates and the remaining unmapped places retain
        // their previous distance order.
        let mut priced: Vec<_> = points
            .into_iter()
            .map(|point| (estimate(&point).unwrap_or(f32::INFINITY), point.0))
            .collect();
        priced.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (goal, (_, point)) in goals.iter_mut().zip(priced) {
            *goal = point;
        }
    }

    /// Expands up to `budget` polygons.
    pub fn advance(&mut self, mesh: &NavMesh, budget: usize) -> Corridor {
        self.advance_toward(mesh, budget, Some(self.to))
    }

    fn advance_toward(&mut self, mesh: &NavMesh, budget: usize, target: Option<u32>) -> Corridor {
        for _ in 0..budget.max(1) {
            let Some(Open(_, at)) = self.open.pop() else {
                return Corridor::Failed;
            };
            let (cost, point, _) = self.best[&at];
            // By the least it can come to: the estimate may weigh more.
            if cost + self.ahead(point) > self.limit {
                continue;
            }
            if Some(at) == target {
                return Corridor::Found(self.edges(mesh));
            }
            if !self.done.insert(at) {
                continue;
            }
            self.expanded += 1;
            let ground = ground_cost(mesh, at);
            // Across a shared edge, at no extra cost, where the stretch of
            // it with room lies on the shortest way on to the goal: a way's
            // cost is then near its length once straightened, where one
            // through the edges' middles would follow how the floor is cut
            // into polygons.
            let goal = self.goal;
            let links = mesh.polygons.get(at as usize).map_or(&[][..], |p| &p.links);
            let links = links.iter().enumerate().flat_map(|(k, link)| {
                let (left, right) = mesh.roomy(at, k);
                // The stretch's ends stand by for an entry a shut door
                // refuses.
                [
                    (crossing(point, goal, left, right), false),
                    (left, true),
                    (right, true),
                ]
                .map(|(entry, spare)| Step {
                    to: link.to,
                    leave: entry,
                    entry,
                    extra: 0.0,
                    via: Via::Link(k),
                    spare,
                })
            });
            let leaps = self.leaps(mesh, at);
            let strokes = self.strokes(at, point);
            let mut refused = None;
            for step in links.chain(leaps).chain(strokes) {
                let Step { to, entry, via, .. } = step;
                let edge = match via {
                    Via::Link(k) => Some(k),
                    Via::Seam(_) | Via::Ledge(_) | Via::Ground(_) | Via::Swim(_) => None,
                };
                if self.done.contains(&to)
                    || (step.spare && refused != edge)
                    || self.areas.refused.contains(&(at, to))
                {
                    continue;
                }
                // The last polygon adds the way on to the goal.
                let Some(mut toll) = self.areas.cost(point, step.leave) else {
                    refused = edge;
                    continue;
                };
                // A strip can lie in a doorway, and a grate in water.
                if matches!(via, Via::Seam(_) | Via::Swim(_)) {
                    let Some(over) = self.areas.cost(step.leave, entry) else {
                        continue;
                    };
                    toll += over;
                }
                let onward = if Some(to) == target {
                    let Some(last) = self.areas.cost(entry, self.goal) else {
                        refused = edge;
                        continue;
                    };
                    toll += last;
                    entry.distance(self.goal) * ground_cost(mesh, to)
                } else {
                    0.0
                };
                let next = cost + point.distance(step.leave) * ground + step.extra + onward + toll;
                if self.best.get(&to).is_none_or(|(old, _, _)| next < *old) {
                    self.best.insert(to, (next, entry, Some((at, via))));
                    if let (Via::Swim(over), Some(water)) = (via, &mut self.water) {
                        water.came(at, to, over, entry);
                    }
                    let estimate = next + self.weight * self.ahead(entry);
                    self.open.push(Open(estimate, to));
                }
            }
        }
        Corridor::Searching
    }

    /// Whether the walker takes the way `link` over a ledge. Up one they go
    /// upright, raised to its height before they are over it: a ducked body's
    /// stride takes it over no edge.
    fn takes(&self, link: &LedgeLink) -> bool {
        let raised = link.start.with_y(link.end.y);
        link.over().within(self.ledges)
            && (!link.climbs() || self.areas.ducked(raised, link.end) <= 0.0)
    }

    /// The moves off polygon `at` by other ways than its shared edges.
    fn leaps(&self, mesh: &NavMesh, at: u32) -> Vec<Step> {
        // Over a strip the mesh leaves out.
        let seams = mesh.seams_from.get(&at).into_iter().flatten().map(|&s| {
            let seam = &mesh.seams[s as usize];
            Step {
                to: seam.to,
                leave: seam.start,
                entry: seam.end,
                extra: seam.start.distance(seam.end),
                via: Via::Seam(s),
                spare: false,
            }
        });
        // Over a ledge: walked to where that starts, then its own way to its
        // end, as the grid charges a drop step.
        let ledges = mesh
            .ledges_from
            .get(&at)
            .into_iter()
            .flatten()
            .filter(|&&d| self.takes(&mesh.ledges[d as usize]))
            .filter(|&&d| !self.lifts.in_shaft(d))
            .map(|&d| {
                let link = &mesh.ledges[d as usize];
                Step {
                    to: link.to,
                    leave: link.start,
                    entry: link.end,
                    extra: link.start.distance(link.end),
                    via: Via::Ledge(d),
                    spare: false,
                }
            });
        // By a lift or a pad.
        let ground = self
            .ground_links
            .iter()
            .enumerate()
            .filter(|(_, link)| link.from == at)
            .map(|(index, link)| Step {
                to: link.to,
                leave: link.start,
                entry: link.end,
                extra: passage_cost(link.passage, link.start, link.end),
                via: Via::Ground(index),
                spare: false,
            });
        seams.chain(ledges).chain(ground).collect()
    }

    /// The strokes off place `at`, which the way comes to at `point`.
    fn strokes(&mut self, at: u32, point: Vec3) -> Vec<Step> {
        let Some(water) = &mut self.water else {
            return Vec::new();
        };
        let afloat = water.holds(at);
        let step = |stroke: Stroke| Step {
            to: stroke.to,
            leave: if afloat { point } else { stroke.over[0] },
            entry: stroke.entry,
            extra: stroke.cost,
            via: Via::Swim(stroke.over),
            spare: false,
        };
        water.strokes(at).into_iter().map(step).collect()
    }

    /// The steps found, with those through water as the legs a swimmer keeps
    /// to.
    pub fn swum(&self, start: Vec3, steps: Vec<Crossing>) -> Option<Vec<Crossing>> {
        match &self.water {
            Some(water) => water.straightened(start, self.goal, steps),
            None => Some(steps),
        }
    }

    /// The polygons of the corridor found, the goal's among them.
    pub fn polygons(&self) -> Vec<u32> {
        let mut polygons = vec![self.to];
        let mut at = self.to;
        while let Some(&(_, _, Some((parent, _)))) = self.best.get(&at) {
            polygons.push(parent);
            at = parent;
        }
        polygons
    }

    /// The steps taken: the edges crossed, each set left then right by the
    /// polygon it leaves (its centre lies behind the edge, so the sides never
    /// depend on how the corridor bent before it), and the ways over ledges.
    fn edges(&self, mesh: &NavMesh) -> Vec<Crossing> {
        let mut edges = Vec::new();
        let mut at = self.to;
        while let Some(&(_, _, Some((parent, via)))) = self.best.get(&at) {
            let left_for = std::mem::replace(&mut at, parent);
            let k = match via {
                Via::Link(k) => k,
                Via::Ground(index) => {
                    let link = &self.ground_links[index];
                    edges.push(Crossing::Ground {
                        passage: link.passage,
                        start: link.start,
                        end: link.end,
                    });
                    continue;
                }
                Via::Seam(s) => {
                    let seam = &mesh.seams[s as usize];
                    edges.push(Crossing::Ground {
                        passage: None,
                        start: seam.start,
                        end: seam.end,
                    });
                    continue;
                }
                Via::Swim(over) => {
                    let place = |at: u32| self.best.get(&at).map(|&(_, place, _)| place);
                    let water = self.water.as_ref();
                    let ashore = water.is_none_or(|water| !water.holds(parent));
                    edges.push(Crossing::Swim {
                        from: if ashore { None } else { place(parent) }.unwrap_or(over[0]),
                        over,
                        to: place(left_for).unwrap_or(over[1]),
                    });
                    continue;
                }
                Via::Ledge(d) => {
                    let link = &mesh.ledges[d as usize];
                    edges.push(Crossing::Ledge {
                        start: link.start,
                        end: link.end,
                        rungs: link.rungs,
                    });
                    continue;
                }
            };
            let polygon = &mesh.polygons[parent as usize];
            let link = &polygon.links[k];
            let (left, right) = mesh.roomy(parent, k);
            let (left, right) = if sided(polygon, link).0 == link.a {
                (left, right)
            } else {
                (right, left)
            };
            edges.push(Crossing::Edge(Portal { left, right }));
        }
        edges.reverse();
        edges
    }
}

/// A link's ends, left then right for a walker leaving `polygon` by it:
/// the polygon's centre lies behind the edge, so the sides never depend on
/// how the way bent before it.
fn sided(polygon: &super::Polygon, link: &super::Link) -> (Vec3, Vec3) {
    #[allow(clippy::cast_precision_loss)] // A polygon has a few corners.
    let centre = polygon.vertices.iter().sum::<Vec3>() / polygon.vertices.len() as f32;
    if left_of(centre, (link.a + link.b) / 2.0, link.a) {
        (link.a, link.b)
    } else {
        (link.b, link.a)
    }
}

/// Whether `c` lies left of the line from `a` to `b`, seen from above.
fn left_of(a: Vec3, b: Vec3, c: Vec3) -> bool {
    cross(a, b, c) >= 0.0
}

/// Positive when `c` lies left of `a`→`b`, seen from above.
fn cross(a: Vec3, b: Vec3, c: Vec3) -> f32 {
    let flat = |v: Vec3| Vec2::new(v.x, v.z);
    (flat(b) - flat(a)).perp_dot(flat(c) - flat(a))
}

/// Where on the edge from `a` to `b` the way from `from` on to `goal` is
/// shortest, seen from above: where the straight line between them, the one
/// mirrored in the edge's line when both lie on one side of it, meets the
/// edge, or the edge's end nearest that.
fn crossing(from: Vec3, goal: Vec3, a: Vec3, b: Vec3) -> Vec3 {
    let flat = |v: Vec3| Vec2::new(v.x, v.z);
    let along = flat(b) - flat(a);
    let span = along.length_squared();
    if span < f32::EPSILON {
        return a;
    }
    // Each point's share along the edge's line and its distance off it.
    let placed = |v: Vec3| {
        let to = flat(v) - flat(a);
        (to.dot(along) / span, to.perp_dot(along).abs())
    };
    let ((from_share, from_off), (goal_share, goal_off)) = (placed(from), placed(goal));
    let off = from_off + goal_off;
    let share = if off < f32::EPSILON {
        from_share
    } else {
        (from_share * goal_off + goal_share * from_off) / off
    };
    a.lerp(b, share.clamp(0.0, 1.0))
}

/// Whether a walker can go straight from `a` to `b` over the mesh: across
/// each edge on the way within the stretch of it that keeps the route's
/// room from the mesh's outline, or the room the way's own ends have where
/// that is less, to a polygon that holds `b`. The polygons it crosses, when
/// it can, and the cost along the floor at the crossed edges.
pub(super) fn straight(mesh: &NavMesh, a: Vec3, b: Vec3) -> Option<(Vec<u32>, f32)> {
    // How much less than the route's room a way's ends may have and the way
    // still be held to the route's: its corners are measured to about this.
    const ABOUT: f32 = 0.1;
    // A crossing this far outside an edge's stretch, or this far back along
    // the way, still counts: corners lie on the edges themselves.
    const NEAR: f32 = 0.05;
    let flat = |v: Vec3| Vec2::new(v.x, v.z);
    let way = flat(b) - flat(a);
    let length = way.length();
    let (mut at, _) = mesh.locate(a)?;
    let mut crossed = vec![at];
    let (mut last, mut cost) = (a, 0.0);
    let room = mesh.room_at(a, CLEARANCE).min(mesh.room_at(b, CLEARANCE));
    let (mut from, mut gone) = (None, -NEAR);
    // More polygons than any straight way crosses.
    for _ in 0..4096 {
        let polygon = &mesh.polygons[at as usize];
        if super::height_in(&polygon.vertices, b).is_some_and(|floor| (floor - b.y).abs() <= 3.0) {
            return Some((crossed, cost + step_cost(last, b)));
        }
        // The edge the way leaves by: the farthest along it.
        let leaves = polygon
            .links
            .iter()
            .enumerate()
            .filter(|(_, link)| Some(link.to) != from)
            .filter_map(|(k, link)| {
                let along = flat(link.b) - flat(link.a);
                let across = way.perp_dot(along);
                if across.abs() < f32::EPSILON {
                    return None;
                }
                let apart = flat(link.a) - flat(a);
                let (t, u) = (apart.perp_dot(along) / across, apart.perp_dot(way) / across);
                let width = along.length();
                let t = t * length;
                if t < gone - NEAR || t > length {
                    return None;
                }
                // Within the stretch kept for the route's room; a way held
                // to less room is measured where it crosses, that being
                // quicker than the edge's whole stretch for it.
                let (low, high) = mesh.roomy(at, k);
                let kept = u * width >= flat(low).distance(flat(link.a)) - NEAR
                    && u * width <= flat(high).distance(flat(link.a)) + NEAR;
                let on_edge = (-NEAR..=width + NEAR).contains(&(u * width));
                (kept
                    || (room < CLEARANCE - ABOUT
                        && on_edge
                        && mesh.room_at(link.a.lerp(link.b, u.clamp(0.0, 1.0)), room)
                            >= room - NEAR))
                    .then(|| (t, link.to, link.a.lerp(link.b, u.clamp(0.0, 1.0))))
            })
            .max_by(|x, y| x.0.total_cmp(&y.0));
        let (t, to, point) = leaves?;
        cost += step_cost(last, point);
        last = point;
        (from, gone, at) = (Some(at), t, to);
        crossed.push(at);
    }
    None
}

/// The straight legs from `start` to `goal` through `edges`: the funnel
/// (string pulling) across the ground plane, between the ends of each
/// edge's stretch, so the legs keep the route's room from the corners they
/// turn at. Each leg ends at the next corner, then at `goal`.
pub(super) fn funnel(start: Vec3, goal: Vec3, edges: &[Portal]) -> Vec<Vec3> {
    let mut portals: Vec<(Vec3, Vec3)> = vec![(start, start)];
    portals.extend(edges.iter().map(|edge| (edge.left, edge.right)));
    portals.push((goal, goal));
    let mut points = Vec::new();
    let (mut apex, mut left, mut right) = (start, start, start);
    let (mut left_index, mut right_index) = (0, 0);
    let mut i = 1;
    while i < portals.len() {
        let (next_left, next_right) = portals[i];
        // Tighten the right side, or turn at the left corner it crosses.
        if cross(apex, right, next_right) >= 0.0 {
            // On the left side's line counts as inside, so a corner the
            // straight line only touches is no turn.
            if apex == right || cross(apex, left, next_right) <= 0.0 {
                right = next_right;
                right_index = i;
            } else {
                let turn = left_index;
                apex = left;
                points.push(apex);
                (left, right) = (apex, apex);
                (left_index, right_index) = (turn, turn);
                i = turn + 1;
                continue;
            }
        }
        // Tighten the left side, or turn at the right corner it crosses.
        if cross(apex, left, next_left) <= 0.0 {
            if apex == left || cross(apex, right, next_left) >= 0.0 {
                left = next_left;
                left_index = i;
            } else {
                let turn = right_index;
                apex = right;
                points.push(apex);
                (left, right) = (apex, apex);
                (left_index, right_index) = (turn, turn);
                i = turn + 1;
                continue;
            }
        }
        i += 1;
    }
    if points.last() != Some(&goal) {
        points.push(goal);
    }
    points
}
