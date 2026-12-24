//! Bounded grid search over walkable ground using the player's own collision steps.
//!
//! Every edge is walked with [`CollisionWorld::step`], so a found path only uses
//! slopes, stairs and gaps that local movement can actually traverse. Where a
//! walk stops at a ledge, the edge may instead drop to the floor below, simulated
//! with the same airborne controller online falls use.

use super::{
    AirborneController, BodySphere, CollisionWorld, MAX_GROUNDED_STEP, MotionStep,
    PROVISIONAL_PHYSICS,
};
use glam::{Vec2, Vec3};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

/// Horizontal spacing between searched positions.
pub(super) const CELL: f32 = 2.0;
/// Longest single collision step, keeping slopes within the grounded step limit.
const SUBSTEP: f32 = 1.0;
/// A step shorter than this got nowhere, and the same step after it won't.
const STILL: f32 = 1e-3;
/// Floors closer together than this share a grid level.
const LEVEL: f32 = 4.0;
/// Expansions after which a search gives up.
const MAX_EXPANSIONS: usize = 60_000;
/// How near its target a walk must end to count as reaching it.
pub(super) const LANDING: f32 = 0.25;
/// How far above or below a goal's height feet still reach it: the most a
/// search's end, or a walk to a mesh piece's end, may stand off the height
/// it was given.
pub(super) const HEIGHT_REACH: f32 = 10.0;
/// How near a blocked step a door must come to be the one in its way.
pub(super) const DOOR_REACH: f32 = CELL;
/// How far across the ground every probe of one expansion reaches from its
/// feet, which lie within `LANDING` of their cell's centre: a diagonal step
/// to a neighbour's centre, then the body's own reach, or a door's when a
/// blocked step looks for one. Obstacles farther away can't change any of
/// them.
const NEAR: f32 = CELL * std::f32::consts::SQRT_2
    + LANDING
    + if super::BODY_REACH > DOOR_REACH {
        super::BODY_REACH
    } else {
        DOOR_REACH
    };
/// Deepest ledge any path drops off, in world units. How deep one walker's
/// may be, for the harm it does them, is [`super::SearchRequest::drops`].
pub(super) const MAX_DROP: f32 = super::DEEPEST_DROP;
/// Room a straightened leg keeps from walls on either side, so a route runs
/// down the middle of a room rather than along its walls: the cell's length,
/// the room the search's wall toll keeps.
pub(super) const CLEARANCE: f32 = CELL;
/// Extra cost of leaving a position beside a wall or ledge: two cells' length,
/// so a route along a wall prefers a parallel line a cell away, and one through
/// a doorway its middle rather than a jamb.
const WALL_TOLL: f32 = 2.0 * CELL;
/// Extra cost of a step through a closed door the player can open: four
/// cells' length, so a short way round beats stopping to open a door.
pub(super) const DOOR_TOLL: f32 = 4.0 * CELL;
/// Extra cost of a step the walker's own body gets stuck on: any way round it
/// a search may take is better.
const TIGHT_TOLL: f32 = 40.0;
/// Extra cost of a ride on a lift, over how far it goes: what a runner covers
/// in the few seconds it usually takes to come (inferred).
pub(super) const LIFT_TOLL: f32 = 150.0;
/// Waypoints a straightened leg may skip at most, bounding its cost.
const LOOKAHEAD: usize = 32;
/// Airborne slice length, matching the controller's integration limit.
const SLICE: f32 = 0.05;
pub(super) const NEIGHBORS: [(i16, i16); 8] = [
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (1, -1),
    (-1, 1),
    (-1, -1),
];

type Key = (i16, i16, i16);
type Step = (i16, i16, Vec3, Option<u8>);

/// When looking for a way off unmapped ground, count the climb and the
/// slope across the step. A short walk along a steep hillside can leave
/// the walker sliding sideways. The two perpendicular steps already
/// tested give the height change across the same distance.
fn outward_cost(from: Vec3, to: Vec3, index: usize, steps: &[Option<Step>]) -> f32 {
    let (dx, dz) = NEIGHBORS[index];
    let mut across = 0.0_f32;
    for ((x, z), step) in NEIGHBORS.into_iter().zip(steps) {
        if x * dx + z * dz == 0
            && let Some((_, _, feet, _)) = step
        {
            across = across.max((feet.y - from.y).abs());
        }
    }
    (to.y - from.y).max(0.0) + from.distance(to).hypot(across)
}

/// Progress of an incremental path search.
#[derive(Debug, PartialEq)]
pub enum PathProgress {
    /// The search needs more calls.
    Searching,
    /// Feet positions after the start, ending within reach of the goal.
    Found(Vec<Vec3>),
    /// No walkable path exists within the search limits.
    Failed,
}

struct Node {
    feet: Vec3,
    cost: f32,
    parent: Option<Key>,
    closed: bool,
    /// The closed door the step to this position passes through.
    door: Option<u8>,
}

struct Open {
    estimate: f32,
    key: Key,
}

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
    // Reversed so the binary heap pops the lowest estimate first.
    fn cmp(&self, other: &Self) -> Ordering {
        other.estimate.total_cmp(&self.estimate)
    }
}

/// A* search that expands a bounded number of positions per call, so callers can
/// spread it across frames.
pub struct PathSearch {
    origin: Vec2,
    goal: Vec3,
    reach: f32,
    goal_height: Option<f32>,
    height: f32,
    nodes: HashMap<Key, Node>,
    open: BinaryHeap<Open>,
    expanded: usize,
    /// Expansions after which the search gives up.
    max_expansions: usize,
    /// Extra cost of leaving a position beside a wall or ledge.
    wall_toll: f32,
    /// Closed doors a route may pass by opening them.
    doors: Vec<u8>,
    /// Where a found path ends.
    found: Option<Key>,
    /// Whether routes may step off ledges and fall to the floor below.
    /// How far down a step off a ledge may go; 0 for no such step.
    drops: f32,
    /// How much the distance still to go counts against what a position cost.
    /// None while looking outward for mapped ground in any direction.
    weight: Option<f32>,
    /// The walker's own body; see [`Self::with_body`].
    body: Option<BodySphere>,
}

impl PathSearch {
    /// Starts a search from the feet position `start` to within `reach` of `goal`
    /// (horizontally) for a character of the given collision height.
    #[must_use]
    pub fn new(start: Vec3, goal: Vec3, reach: f32, height: f32) -> Self {
        let key = (0, 0, level(start.y));
        let mut nodes = HashMap::new();
        nodes.insert(
            key,
            Node {
                feet: start,
                cost: 0.0,
                parent: None,
                closed: false,
                door: None,
            },
        );
        let mut open = BinaryHeap::new();
        open.push(Open {
            estimate: start.distance(goal),
            key,
        });
        Self {
            origin: Vec2::new(start.x, start.z),
            goal,
            reach: reach.max(0.5),
            goal_height: None,
            height,
            nodes,
            open,
            expanded: 0,
            max_expansions: MAX_EXPANSIONS,
            wall_toll: WALL_TOLL,
            doors: Vec::new(),
            found: None,
            drops: 0.0,
            weight: Some(1.0),
            body: None,
        }
    }

    /// Keeps routes to where the walker's own body gets through, which may be
    /// wider than the one steps are walked with, as long as there is such a
    /// way.
    #[must_use]
    pub const fn with_body(mut self, body: Option<BodySphere>) -> Self {
        self.body = body;
        self
    }

    /// Lets routes pass these closed doors, at a cost, for a walker that opens
    /// each as it reaches it.
    #[must_use]
    pub fn with_doors(mut self, doors: Vec<u8>) -> Self {
        self.doors = doors;
        self
    }

    /// Tightens only final goal height for a place whose floor is known.
    #[must_use]
    pub fn with_goal_height(mut self, height: Option<f32>) -> Self {
        self.goal_height = height.map(|height| {
            if height.is_finite() {
                height.max(0.0)
            } else {
                0.0
            }
        });
        self
    }

    /// Gives up after this many expansions instead of the usual cap, for a
    /// short search that should stay short.
    #[must_use]
    pub fn with_max_expansions(mut self, max_expansions: usize) -> Self {
        self.max_expansions = max_expansions;
        self
    }

    /// Overrides the expansion cap and switches the wall toll, for diagnosing
    /// searches that give up; routes the client walks never call it.
    #[doc(hidden)]
    #[must_use]
    pub fn with_limits(mut self, max_expansions: usize, wall_toll: bool) -> Self {
        self.max_expansions = max_expansions;
        self.wall_toll = if wall_toll { WALL_TOLL } else { 0.0 };
        self
    }

    /// Weighs the distance still to go by `weight` (at least 1): fewer
    /// expansions, for a path at most `weight` times the cost of the shortest.
    #[must_use]
    pub fn with_weight(mut self, weight: f32) -> Self {
        self.weight = Some(weight.max(1.0));
        self
    }

    /// Lets routes step off ledges and fall as far as `drops`, for sessions
    /// that simulate falls; without falls, grounded movement stops at every
    /// ledge a drop would need.
    #[must_use]
    pub const fn with_drops(mut self, drops: f32) -> Self {
        self.drops = drops;
        self
    }

    /// The collision height the search walks for.
    #[must_use]
    pub const fn height(&self) -> f32 {
        self.height
    }

    /// Expands up to `budget` positions.
    pub fn advance(&mut self, world: &CollisionWorld, budget: usize) -> PathProgress {
        self.advance_until(world, budget, Self::arrived)
    }

    /// A search whose destination isn't known until a step gets there.
    /// Without a distance estimate, the cheapest position comes first.
    pub(super) fn outward(start: Vec3, height: f32) -> Self {
        let mut search = Self::new(start, start, 0.0, height);
        search.weight = None;
        search
    }

    pub(super) fn advance_until(
        &mut self,
        world: &CollisionWorld,
        budget: usize,
        arrived: impl Fn(&Self, Vec3) -> bool,
    ) -> PathProgress {
        for _ in 0..budget {
            let Some(Open { key, .. }) = self.open.pop() else {
                return PathProgress::Failed;
            };
            let (feet, cost) = match self.nodes.get_mut(&key) {
                Some(node) if !node.closed => {
                    node.closed = true;
                    (node.feet, node.cost)
                }
                _ => continue,
            };
            if arrived(self, feet) {
                self.found = Some(key);
                return PathProgress::Found(self.trace(key));
            }
            self.expanded += 1;
            if self.expanded > self.max_expansions {
                return PathProgress::Failed;
            }
            // Every walk below stays within reach of the feet, so only nearby
            // obstacles are tested: the same answers, without visiting every
            // door's mesh on every probe.
            let wide = self.body.map(|body| {
                let near = world.near(feet, NEAR + body.radius());
                near.with_body_sphere(Some(body))
            });
            let world = &world.near(feet, NEAR);
            let opened = (!self.doors.is_empty()).then(|| world.with_doors_open(&self.doors));
            let steps = NEIGHBORS.map(|(di, dj)| {
                let (i, j) = (key.0.checked_add(di)?, key.1.checked_add(dj)?);
                let target = self.origin + Vec2::new(f32::from(i), f32::from(j)) * CELL;
                let next_feet = walk_floor(world, feet, target, self.height)?;
                Some((i, j, next_feet, None))
            });
            // A position a wall or ledge stands beside costs more to leave, so
            // routes keep to the middle of rooms where there is room to.
            let beside_wall = steps.iter().any(Option::is_none);
            let toll = if beside_wall { self.wall_toll } else { 0.0 };
            for (index, step) in steps.into_iter().enumerate() {
                let Some((i, j, next_feet, door)) = step.or_else(|| {
                    let (di, dj) = NEIGHBORS[index];
                    let (i, j) = (key.0.checked_add(di)?, key.1.checked_add(dj)?);
                    let target = self.origin + Vec2::new(f32::from(i), f32::from(j)) * CELL;
                    self.through_door(world, opened.as_ref(), feet, target)
                        .map(|(landing, door)| (i, j, landing, Some(door)))
                        .or_else(|| {
                            (self.drops > 0.0)
                                .then(|| drop(world, feet, target, self.height, self.drops))
                                .flatten()
                                .map(|landing| (i, j, landing, None))
                        })
                }) else {
                    continue;
                };
                let next = (i, j, level(next_feet.y));
                let door_toll = if door.is_some() { DOOR_TOLL } else { 0.0 };
                let tight = wide.as_ref().is_some_and(|wide| {
                    let along = (next_feet - feet).with_y(0.0);
                    door.is_none() && !body_goes(wide, feet, along, (self.height, CELL / 2.0))
                });
                let tight_toll = if tight { TIGHT_TOLL } else { 0.0 };
                let distance = if self.weight.is_some() {
                    feet.distance(next_feet)
                } else {
                    outward_cost(feet, next_feet, index, &steps)
                };
                let next_cost = cost + distance + toll + door_toll + tight_toll;
                if self
                    .nodes
                    .get(&next)
                    .is_some_and(|node| node.closed || node.cost <= next_cost)
                {
                    continue;
                }
                self.nodes.insert(
                    next,
                    Node {
                        feet: next_feet,
                        cost: next_cost,
                        parent: Some(key),
                        closed: false,
                        door,
                    },
                );
                self.open.push(Open {
                    estimate: self
                        .weight
                        .map_or(next_cost, |w| next_cost + w * next_feet.distance(self.goal)),
                    key: next,
                });
            }
        }
        PathProgress::Searching
    }

    /// A step blocked only by one of the openable doors: where the walk ends
    /// with that door out of the way, and which door it was.
    fn through_door(
        &self,
        world: &CollisionWorld,
        opened: Option<&CollisionWorld>,
        feet: Vec3,
        target: Vec2,
    ) -> Option<(Vec3, u8)> {
        let to = Vec3::new(target.x, feet.y, target.y);
        let door = world.door_between(&self.doors, feet, to, DOOR_REACH)?;
        Some((walk(opened?, feet, target, self.height)?, door))
    }

    fn closest_key(&self) -> Option<Key> {
        let flat = |feet: Vec3| Vec2::new(feet.x - self.goal.x, feet.z - self.goal.z).length();
        self.nodes
            .iter()
            .filter(|(_, node)| node.parent.is_some())
            .min_by(|(_, a), (_, b)| flat(a.feet).total_cmp(&flat(b.feet)))
            .map(|(key, _)| *key)
    }

    /// The path to the reached position nearest the goal, for when no full path
    /// exists; None when nothing beyond the start was reachable.
    #[must_use]
    pub fn closest(&self) -> Option<Vec<Vec3>> {
        self.closest_key().map(|key| self.trace(key))
    }

    /// For each position of the found path, or else of [`Self::closest`], the
    /// door the step to it passes through.
    #[must_use]
    pub fn doors_along(&self) -> Vec<Option<u8>> {
        let Some(mut key) = self.found.or_else(|| self.closest_key()) else {
            return Vec::new();
        };
        let mut doors = Vec::new();
        while let Some(node) = self.nodes.get(&key) {
            let Some(parent) = node.parent else {
                break;
            };
            doors.push(node.door);
            key = parent;
        }
        doors.reverse();
        doors
    }

    /// How many positions the search has reached.
    #[must_use]
    pub fn reached(&self) -> usize {
        self.nodes.len()
    }

    /// How many positions the search has expanded, for diagnostics.
    #[must_use]
    pub fn expanded(&self) -> usize {
        self.expanded
    }

    /// Whether positions remain to expand: false after a failure means every
    /// walkable position from the start was searched; true means it gave up.
    #[must_use]
    pub fn has_open(&self) -> bool {
        !self.open.is_empty()
    }

    /// Every feet position the search has reached, for diagnostics.
    pub fn positions(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.nodes.values().map(|node| node.feet)
    }

    fn arrived(&self, feet: Vec3) -> bool {
        within_reach(feet, self.goal, self.reach)
            && self
                .goal_height
                .is_none_or(|height| (feet.y - self.goal.y).abs() <= height)
    }

    fn trace(&self, mut key: Key) -> Vec<Vec3> {
        let mut path = Vec::new();
        while let Some(node) = self.nodes.get(&key) {
            let Some(parent) = node.parent else {
                break;
            };
            path.push(node.feet);
            key = parent;
        }
        path.reverse();
        path
    }
}

#[allow(clippy::cast_possible_truncation)] // Zone heights are far inside i16 levels.
fn level(y: f32) -> i16 {
    (y / LEVEL).round() as i16
}

/// Walks toward a horizontal position in short collision steps; None when a wall,
/// ledge or steep slope stops the character short of it. A gap narrower than a
/// stride doesn't, on a walk straight ahead.
pub(super) fn walk(world: &CollisionWorld, from: Vec3, to: Vec2, height: f32) -> Option<Vec3> {
    walk_over(world, (from, to), height, CELL).map(|(end, _)| end)
}

/// [`walk`] for one step of a search, which may turn at the next: no walker
/// turns between a ladder's rungs, so a gap stops it.
fn walk_floor(world: &CollisionWorld, from: Vec3, to: Vec2, height: f32) -> Option<Vec3> {
    walk_over(world, (from, to), height, 0.0).map(|(end, _)| end)
}

/// A capsule sweep can lose contact against a large, thin triangle.
/// A walk through the wall would also take the centre of the capsule
/// through its face. Check that short segment against the same walls.
/// Keep the direction of one-sided walls. The sphere has its own
/// contact calculation and does not use the capsule sweep.
fn through_wall(world: &CollisionWorld, from: Vec3, to: Vec3, height: f32) -> bool {
    if world.body.sphere().is_some() || from == to {
        return false;
    }
    let (pose, _) = super::body_from(from, world.body.base(), world.body.height_or(height));
    let ray = super::Ray::new(
        pose.translation,
        super::Vector::from_array((to - from).to_array()),
    );
    world
        .labelled_wall_meshes_for(super::SweepPurpose::Walking)
        .any(|(_, mesh)| {
            if !world.body.one_sided() {
                return mesh.cast_ray(&ray, 1.0, false).is_some();
            }
            let local = ray.inverse_transform_by(&mesh.pose);
            super::facing::Facing {
                mesh: mesh.mesh,
                from: local.origin,
                along: local.dir,
                radius: 0.0,
            }
            .crosses()
        })
}

/// [`walk`] over gaps up to `gap` wide, with the cost along the ground.
fn walk_over(
    world: &CollisionWorld,
    (from, to): (Vec3, Vec2),
    height: f32,
    gap: f32,
) -> Option<(Vec3, f32)> {
    let mut feet = from;
    let mut length = 0.0;
    if let Some(exit) = &world.route_exit
        && exit.near(feet)
        && let Some(released) = exit.released(world, feet, height)
    {
        let goal = Vec3::new(to.x, from.y, to.y);
        let mut delta = goal - from;
        let mut budget = 2.0 * std::f32::consts::SQRT_2 * CELL;
        // A full grid substep can leave one face and cut through a second
        // face on the same model. Restore ordinary collision at the first
        // clear position, sampling no farther apart than the contact skin.
        loop {
            let part = delta.clamp_length_max(super::SKIN);
            budget -= part.length();
            if budget < 0.0 || !exit.near(feet + part) || delta.length_squared() <= f32::EPSILON {
                return None;
            }
            let next = released.step(feet, part, height);
            if (next - feet).with_y(0.0).dot(part) < 0.5 * part.length_squared() {
                return None;
            }
            length += step_cost(feet, next);
            feet = next;
            if !exit.overlaps(world, feet, height) {
                break;
            }
            delta = (goal - feet).with_y(0.0);
        }
    }
    // A step that crosses a riser ends early, at the height one sample may
    // change by, and the next goes on from there: the walk is then short of
    // its end by what those steps left out, by more or less with where its
    // steps fell on the riser. So what is left is walked again, for as long
    // as a pass still gets nearer along the walk's own line: a walk a wall
    // turned aside is not helped round it.
    let (line_from, line) = (
        Vec2::new(feet.x, feet.z),
        (to - Vec2::new(feet.x, feet.z)).normalize_or_zero(),
    );
    for pass in 0..PASSES {
        let delta = Vec3::new(to.x - feet.x, 0.0, to.y - feet.z);
        let left = delta.length();
        // The first pass always steps, however short the leg, so the feet
        // it returns are ones a step settled.
        if pass > 0 && left < LANDING {
            break;
        }
        // Counted wide enough for a mesh leg across a zone, so no step is
        // ever longer than SUBSTEP.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // A zone's width.
        let steps = (left / SUBSTEP).ceil().max(1.0) as u32;
        #[allow(clippy::cast_precision_loss)] // Far inside f32's whole numbers.
        let part = delta / steps as f32;
        for _ in 0..steps {
            let mut next = world.step(feet, part, height);
            if next.distance_squared(feet) < STILL * STILL {
                // It stands at a gap, as between two rungs of a ladder. A body
                // on its way is over one narrower than this before it falls.
                let left = Vec3::new(to.x - feet.x, 0.0, to.y - feet.z);
                next = world.step(feet, left.clamp_length_max(gap), height);
                if next.distance_squared(feet) < SUBSTEP * SUBSTEP {
                    break;
                }
            }
            if through_wall(world, feet, next, height) {
                return None;
            }
            length += step_cost(feet, next);
            feet = next;
        }
        // A pass that gained less than a landing's width, or left the
        // line, met a wall or a ledge, not a riser.
        let aside = (Vec2::new(feet.x, feet.z) - line_from).perp_dot(line).abs();
        if left - Vec2::new(feet.x - to.x, feet.z - to.y).length() < LANDING || aside >= LANDING {
            break;
        }
    }
    (Vec2::new(feet.x - to.x, feet.z - to.y).length() < LANDING).then_some((feet, length))
}

/// The most times a walk goes on for what its steps left out.
const PASSES: usize = 8;

/// Straightens a grid path found from `start` into fewer, longer legs: each
/// leg runs from one kept waypoint to the farthest later one that a straight
/// walk reaches with [`CLEARANCE`] to spare on both sides. Where no such leg
/// exists, such as through a doorway narrower than twice the clearance or over
/// a drop, the grid's own hop is kept, so the result is walkable wherever the
/// path was.
/// A closed door on the path blocks every leg across it, so the hop through it
/// is always kept, with the position before it.
#[cfg(test)]
#[must_use]
pub(super) fn straighten(
    world: &CollisionWorld,
    start: Vec3,
    path: &[Vec3],
    height: f32,
) -> Vec<Vec3> {
    straightened(world, start, path, height)
        .into_iter()
        .map(|index| path[index])
        .collect()
}

/// The indices of the path positions [`straighten`] keeps.
pub(super) fn straightened(
    world: &CollisionWorld,
    start: Vec3,
    path: &[Vec3],
    height: f32,
) -> Vec<usize> {
    if path.len() < 2 {
        return (0..path.len()).collect();
    }
    // A grid leg can itself span a hill. Measure its steps as for
    // the shortcut. Keep the estimate for a hop that needs a door or drop.
    let cost = |a: Vec3, b: Vec3| {
        walk_over(world, (a, Vec2::new(b.x, b.z)), height, CELL)
            .filter(|(end, _)| (end.y - b.y).abs() <= MAX_GROUNDED_STEP)
            .map_or_else(|| step_cost(a, b), |(_, cost)| cost)
    };
    let mut kept = Vec::new();
    let (mut from, mut next) = (start, 0);
    while next < path.len() {
        // Scan forward while the leg stays clear: the first leg that is not
        // ends the stretch, since one past a corner rarely clears again.
        // A straight line can go down into a ravine and back up, further
        // than following the bends. Allow the same slack as a landing.
        let mut length = cost(from, path[next]);
        let to = (next + 1..path.len().min(next + 1 + LOOKAHEAD))
            .take_while(|&later| {
                length += cost(path[later - 1], path[later]);
                clear_within(world, from, path[later], height, length + LANDING)
            })
            .last()
            .unwrap_or(next);
        from = path[to];
        kept.push(to);
        next = to + 1;
    }
    kept
}

/// Prefer gentler ground in both the mesh search and its shortcuts.
/// A runner covers less ground on steep slopes. Past one up in one
/// across, charge by grade up to twice the distance (inferred).
pub(super) fn grade_cost(rise_squared: f32, run_squared: f32) -> f32 {
    if rise_squared <= run_squared {
        1.0
    } else if rise_squared >= 4.0 * run_squared {
        2.0
    } else {
        (rise_squared / run_squared).sqrt()
    }
}

pub(super) fn step_cost(from: Vec3, to: Vec3) -> f32 {
    let d = to - from;
    d.length() * grade_cost(d.y * d.y, d.with_y(0.0).length_squared())
}

/// Whether a straight walk from `from` reaches `to` on its floor, and so do the
/// walks beside it, [`CLEARANCE`] to either side.
pub(super) fn clear_leg(world: &CollisionWorld, from: Vec3, to: Vec3, height: f32) -> bool {
    clear_within(world, from, to, height, f32::INFINITY)
}

fn clear_within(world: &CollisionWorld, from: Vec3, to: Vec3, height: f32, limit: f32) -> bool {
    let reach = |from: Vec3, to: Vec3, budget: f32| {
        walk_over(world, (from, Vec2::new(to.x, to.z)), height, CELL)
            .filter(|(end, cost)| *cost <= budget && (end.y - to.y).abs() <= MAX_GROUNDED_STEP)
            .map(|(end, _)| end)
    };
    let along = Vec2::new(to.x - from.x, to.z - from.z);
    let side = along.perp().normalize_or_zero() * CLEARANCE;
    reach(from, to, limit).is_some()
        && [side, -side].into_iter().all(|side| {
            let offset = Vec3::new(side.x, 0.0, side.y);
            // Sideways first, so a wall between the leg and its neighbour fails.
            reach(from, from + offset, f32::INFINITY)
                .is_some_and(|beside| reach(beside, to + offset, f32::INFINITY).is_some())
        })
}

/// Whether the body sphere `world` holds goes `along` from `feet`. It may slide
/// along what stands beside the way, but no farther than `aside` from it.
pub(super) fn body_goes(
    world: &CollisionWorld,
    feet: Vec3,
    along: Vec3,
    (height, aside): (f32, f32),
) -> bool {
    let end = world.body_segment(feet, along, height);
    end.is_some_and(|end| (feet + along - end).with_y(0.0).length() <= aside)
}

/// Whether feet are close enough to a goal: within `reach` across, and on its
/// floor rather than one far above or below.
pub(super) fn within_reach(feet: Vec3, goal: Vec3, reach: f32) -> bool {
    Vec2::new(feet.x - goal.x, feet.z - goal.z).length() <= reach
        && (feet.y - goal.y).abs() <= reach.max(HEIGHT_REACH)
}

/// Steps off a ledge toward a horizontal position and falls to the floor below;
/// None when a wall blocks the way or the drop exceeds `most`.
pub(super) fn drop(
    world: &CollisionWorld,
    from: Vec3,
    to: Vec2,
    height: f32,
    most: f32,
) -> Option<Vec3> {
    let mut airborne = AirborneController::default();
    let step = |airborne: &mut AirborneController, feet, horizontal| {
        airborne.step(
            world,
            feet,
            PROVISIONAL_PHYSICS,
            MotionStep {
                horizontal,
                jump: false,
                seconds: SLICE,
                height,
            },
        )
    };
    let delta = Vec3::new(to.x - from.x, 0.0, to.y - from.z);
    let mut feet = from;
    for _ in 0..4 {
        let next = step(&mut airborne, feet, delta / 4.0);
        if through_wall(world, feet, next, height) {
            return None;
        }
        feet = next;
    }
    if Vec2::new(feet.x - to.x, feet.z - to.y).length() >= LANDING {
        return None;
    }
    // Two seconds of falling reaches terminal speed well past the drop limit.
    for _ in 0..40 {
        if let Some(landing) = airborne.take_landing() {
            return (landing.fall_distance <= most).then_some(feet);
        }
        // Already on the floor below, where the stride never left the ground.
        if airborne.peak().is_none() {
            return Some(feet);
        }
        if from.y - feet.y > most {
            return None;
        }
        feet = step(&mut airborne, feet, Vec3::ZERO);
    }
    None
}

/// Strides up from `from` onto an edge at `to`, at most `most` higher: None
/// where the body, lifted that high, has no room to pass over the edge and
/// stand there. A program sweeps a walking body well over its soles, so an
/// edge under it is passed over and the feet come up onto it.
pub(super) fn climb(
    world: &CollisionWorld,
    from: Vec3,
    to: Vec3,
    height: f32,
    most: f32,
) -> Option<Vec3> {
    /// How far over the edge the body passes, clear of its rounding.
    const OVER: f32 = 0.05;
    let rise = to.y - from.y;
    if !(0.0..=most).contains(&rise) {
        return None;
    }
    let lifted = from + Vec3::Y * (rise + OVER);
    let passes = |at: Vec3, delta: Vec3| matches!(world.sweep(at, delta, height), Ok(None));
    let over = to + Vec3::Y * OVER;
    if !passes(from, lifted - from) || !passes(lifted, over - lifted) {
        return None;
    }
    world.support(over).map(|_| to)
}

#[cfg(test)]
mod tests;
