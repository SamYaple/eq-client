//! Routes planned over the mesh: [`MeshNavigator`]. The mesh proposes the
//! legs; every leg is then walked by the walker's own edge tests in the world
//! as it stands, and a leg they refuse is repaired by a short grid search, or
//! the whole way handed to the grid.

use super::route::{
    Areas, Corridor, Crossing, GroundLink, PolygonSearch, entry, funnel, passage_cost, straight,
};
use super::water::{STROKE_TOLL, Shores, Water};
use super::{LedgeLink, NavMesh};
use crate::movement::BODY_REACH;
use crate::movement::lift::{Onto, WayOff};
use crate::movement::navigator::LOCAL_EXPANSIONS;
use crate::movement::path::{
    CELL, CLEARANCE, DOOR_REACH, DOOR_TOLL, HEIGHT_REACH, LANDING, clear_leg, climb, drop,
    step_cost, walk,
};
use crate::movement::{
    CollisionWorld, Fallback, GridNavigator, LiftEnd, LiftLink, MAX_GROUNDED_STEP, Navigator,
    Passage, PathProgress, PathSearch, Planned, Refusals, RouteSearch, Scope, SearchRequest,
};
use glam::{Vec2, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How the polygon search weighs the distance still to go: not at all beyond
/// it, so the search finds the cheapest corridor. The grid weighs it twice
/// ([`crate::movement::navigator`]) to keep its many cells' search short; a
/// zone's mesh has few enough polygons to search them in full, and a weighted
/// search would go through a tolled door rather than a slightly longer way
/// round.
const MESH_WEIGHT: f32 = 1.0;
/// The same with water on the way, where a stroke costs more than its length.
/// An estimate that leaves that out, or only just makes up for it, sends the
/// search over a whole sea, a column at a time, for the sake of an island in
/// the way. This may take a way up to a quarter dearer than the best.
const SWIM_WEIGHT: f32 = 1.25 * STROKE_TOLL;

/// How much longer than a way through doors the search's estimate of a
/// way round them may be before it gives up on one: the estimate runs
/// through polygons' edges, longer than the legs it straightens to.
const ROUND_REACH: f32 = 1.5;

/// How near a repaired leg's end its grid search must come: within a grid
/// cell's half-diagonal, so it ends on the cell nearest the leg's end.
const REPAIR_REACH: f32 = CELL * std::f32::consts::FRAC_1_SQRT_2 + 0.1;

/// How far above or below a mesh point a leg's end looks for the floor the
/// walker stands on: a step, and the most the mesh's surface sinks under a
/// sloped floor (about 2.5 in the stress zones), with room to spare.
const LIFT: f32 = MAX_GROUNDED_STEP + 3.0;

/// The longest piece a leg is cut into before its check: one whose check
/// stays short wherever the search runs, and that a short grid search can
/// stand for within its expansions.
const PIECE: f32 = 64.0;

/// How many refused places a search looks for a way round before it gives the
/// whole way to the grid: enough for a zone's few, and few enough that a way
/// barred everywhere is soon given up.
const MOST_REFUSED: usize = 16;

/// Plans searches of the whole way over a zone's mesh; a short way round
/// stays with the grid, whose expansion cap keeps it short.
#[derive(Clone, Debug)]
pub struct MeshNavigator {
    mesh: Arc<NavMesh>,
}

impl MeshNavigator {
    /// Plans over `mesh`, built for the walker's own height.
    #[must_use]
    pub const fn new(mesh: Arc<NavMesh>) -> Self {
        Self { mesh }
    }

    /// Try the cheaper ground approaches first when choosing a zone exit.
    /// This changes only the order of the candidates. Each still needs a
    /// full route search, including any water or local repairs on the way.
    pub fn order_exits(
        &self,
        world: &CollisionWorld,
        request: SearchRequest,
        points: &mut [Vec3],
        cancelled: impl Fn() -> bool,
    ) {
        if points.len() < 2 || cancelled() {
            return;
        }
        let Some((from, _)) = self.mesh.locate(request.start) else {
            return;
        };
        let Some(goal) = points
            .iter()
            .find_map(|&at| self.mesh.locate(at).map(|(id, _)| (at, id)))
        else {
            return;
        };
        let search = MeshSearch::new(Arc::clone(&self.mesh), request);
        let request = &search.request;
        PolygonSearch::new(
            (request.start, from),
            goal,
            0.0,
            search.areas(world, &request.doors),
            request.ledges,
        )
        .with_ground_links(search.links(world, &request.doors))
        .with_lifts(Arc::clone(&request.lifts))
        .order_goals(&self.mesh, points, cancelled);
    }

    #[cfg(test)]
    pub(super) fn mesh(&self) -> &NavMesh {
        &self.mesh
    }

    /// A search already past its polygons, about to check a way whose
    /// shaped legs turn at `shaped` and whose funnel's own legs go straight
    /// to the goal.
    #[cfg(test)]
    pub(super) fn search_with_legs(
        &self,
        request: SearchRequest,
        shaped: &[Vec3],
    ) -> Box<dyn RouteSearch> {
        let leg = |to| Leg {
            to,
            drop: false,
            passage: None,
            piece: false,
            mid: false,
        };
        let goal = request.goal;
        let mut search = MeshSearch::new(Arc::clone(&self.mesh), request);
        search.plain = Some(vec![leg(goal)]);
        search.stage = Stage::Legs {
            legs: shaped.iter().copied().chain([goal]).map(leg).collect(),
            next: 0,
            repair: None,
        };
        Box::new(search)
    }
}

impl NavMesh {
    fn onto_grid(&self, world: &CollisionWorld, request: &SearchRequest) -> Option<PathSearch> {
        if self.locate(request.start).is_some()
            || request.swims.is_some() && world.floats_at(request.start, request.height).is_some()
        {
            return None;
        }
        Some(
            PathSearch::outward(request.start, request.low_height())
                .with_max_expansions(LOCAL_EXPANSIONS)
                .with_doors(request.doors.clone())
                .with_drops(request.ledges.down)
                .with_body(request.body),
        )
    }

    fn back_on(&self, world: &CollisionWorld, at: Vec3) -> bool {
        self.locate(at)
            .is_some_and(|(_, floor)| (at.y - floor).abs() <= MAX_GROUNDED_STEP)
            && world.support(at).is_some()
    }
}

impl Navigator for MeshNavigator {
    fn search(&self, request: SearchRequest) -> Box<dyn RouteSearch> {
        match request.scope {
            Scope::Local => GridNavigator.search(request),
            Scope::Whole => Box::new(MeshSearch::new(Arc::clone(&self.mesh), request)),
        }
    }
}

/// A search of the whole way over the mesh.
struct MeshSearch {
    mesh: Arc<NavMesh>,
    request: SearchRequest,
    stage: Stage,
    approach: Option<Approach>,
    /// The legs that stood so far.
    walked: Walked,
    /// Where the walker's own body came to on them.
    body_at: Vec3,
    /// How a walker who starts on a lift gets off it, first of all, and where
    /// they stand on it.
    off: Option<(WayOff, Vec3)>,
    /// The ladder a walker who starts on one goes on up, first of all.
    hung: Option<LedgeLink>,
    /// How they get onto the lift the goal lies on, last of all, and the goal.
    /// Until then the request's own goal is beside the lift.
    onto: Option<(Onto, Vec3)>,
    /// The zone they go on through from there, if a lift will have left it.
    beyond: Option<Arc<CollisionWorld>>,
    /// The polygons the corridor passes through.
    corridor: HashSet<u32>,
    /// The way's legs by the funnel's own corners, to check in place of its
    /// shaped legs should one of those be refused and no repair mend it.
    plain: Option<Vec<Leg>>,
    legs: usize,
    pieces: usize,
    cut: usize,
    loose: usize,
    clear: usize,
    /// Drops off ledges taken.
    drops: usize,
    climbs: usize,
    /// Each repaired leg's ends, as the mesh gave them.
    repaired: Vec<(Vec3, Vec3)>,
    /// The way's moves from polygon to polygon, and where each is made.
    moves: Vec<Move>,
    /// The moves the walker was refused, which no way after takes, and the
    /// first leg that failed for it.
    shut: HashSet<(u32, u32)>,
    failed: Option<Fallback>,
    fallback: Option<Fallback>,
    /// The mesh's shores, once no dry way was found for a walker who swims.
    shores: Option<Arc<Shores>>,
    /// The jumps over its gaps, looked for so often: once no other way was
    /// found for a walker who takes them, then from where those lead.
    leaps: Vec<GroundLink>,
    gaps: usize,
    /// The goal, how near counts as there and how far off in height, while the
    /// request's own goal is the nearest place to it that a way leads to.
    beyond_reach: Option<(Vec3, f32, Option<f32>)>,
    /// Whether the way leads to that place.
    short: bool,
    /// The water as the searches so far know it, with the doors they may open
    /// out of it and with every door shut.
    waters: [Option<Box<Water>>; 2],
    refused: Refusals,
    longest_check: Duration,
    /// Polygons, leg checks and repairs, in grid expansions' worth.
    expanded: usize,
}

/// A way to the first leg over the mesh. If the rest of the walk fails,
/// a local search still has the full grid to try from its start. A full
/// search has only its original partial way left.
struct Approach {
    grid: Walked,
    steps: usize,
    from_local: Option<Vec3>,
}

enum Stage {
    Start,
    Joining(Box<PathSearch>),
    /// The polygon search, and the way through doors it is to beat.
    Polygons(Box<PolygonSearch>, Option<Rival>),
    Legs {
        legs: Vec<Leg>,
        next: usize,
        repair: Option<Box<PathSearch>>,
    },
    Grid(Box<dyn RouteSearch>),
    Done(bool),
}

/// A leg the mesh gives: a straight walk to `to`, or with `drop`, a step off
/// a ledge that lands at `to`. A `piece` is part of a cut leg, never cut
/// again; a `mid` piece is one that ends partway along its leg, and a `mid`
/// leg one that ends at a corner [`rounded`] put inside a polygon: either
/// ends on the mesh's surface away from its corners, which on curved ground
/// can lie well off the floor.
#[derive(Clone, Copy, Debug)]
struct Leg {
    to: Vec3,
    drop: bool,
    passage: Option<Passage>,
    piece: bool,
    mid: bool,
}

/// A way's move from one polygon to the next, and the stretch it is made
/// over: the edge they share, or a drop's or a link's two ends.
type Move = ((u32, u32), (Vec3, Vec3));

/// How a leg's check ended.
enum Checked {
    Stood,
    /// Cut into these pieces, to check in its place.
    Cut(Vec<Leg>),
    /// Refused, and this search stands for it.
    Repair(Box<PathSearch>),
    /// Refused for an end the floor isn't at, with the funnel's own legs
    /// still to try.
    Misplaced,
    /// Refused, and no search near it would find another way: a stride up a
    /// ledge, which leads where no floor does.
    Barred,
}

/// The legs through `corridor` from `start` to `goal`: each stretch between
/// drops funnelled on its own, its last leg ending at the drop's top, then
/// the drop.
///
/// With `shaped`, each stretch's corners are then [`straightened`] and
/// [`rounded`]; without, they are the funnel's own, which never leave the
/// corridor.
fn legs(
    (mesh, areas): (&NavMesh, &Areas),
    start: Vec3,
    goal: Vec3,
    corridor: &[Crossing],
    shaped: bool,
) -> Vec<Leg> {
    let stretch = |from: Vec3, to: Vec3, portals: &[_]| {
        let mut added = Vec::new();
        let mut corners = funnel(from, to, portals);
        if shaped {
            corners = straightened(mesh, areas, from, corners);
            corners = rounded(mesh, areas, from, corners, &mut added);
            corners = straightened(mesh, areas, from, corners);
            corners = rounded(mesh, areas, from, corners, &mut added);
        }
        corners.into_iter().map(move |to| Leg {
            to,
            drop: false,
            passage: None,
            piece: false,
            mid: added.contains(&to),
        })
    };
    let mut legs = Vec::new();
    let mut from = start;
    let mut portals = Vec::new();
    for crossing in corridor {
        match *crossing {
            Crossing::Edge(portal) => portals.push(portal),
            Crossing::Ground {
                passage,
                start,
                end,
            } => {
                // Nothing lies between two strokes that meet.
                let swum = passage == Some(Passage::Swim);
                if !(swum && portals.is_empty() && from == start) {
                    legs.extend(stretch(from, start, &portals));
                }
                legs.push(Leg {
                    to: end,
                    drop: false,
                    passage,
                    piece: false,
                    mid: false,
                });
                portals.clear();
                from = end;
            }
            // Made into legs of the kind above before this.
            Crossing::Swim { .. } => (),
            Crossing::Ledge { start, end, rungs } => {
                legs.extend(stretch(from, start, &portals));
                let up = end.y - start.y > MAX_GROUNDED_STEP;
                let passage = match rungs {
                    Some(_) => Some(Passage::Ladder),
                    None => up.then_some(Passage::Climb),
                };
                legs.extend(rungs.into_iter().chain([end]).map(|to| Leg {
                    to,
                    drop: !up,
                    passage,
                    piece: false,
                    mid: false,
                }));
                portals.clear();
                from = end;
            }
        }
    }
    let there = |leg: &Leg| leg.passage == Some(Passage::Swim) && leg.to == goal;
    if !legs.last().is_some_and(there) {
        legs.extend(stretch(from, goal, &portals));
    }
    legs
}

/// The corners of a way from `from`, without those it need not turn at: a
/// corridor's funnel turns wherever the corridor does, and how the floor is
/// cut into polygons bends a corridor through open floor. A corner goes
/// when the straight way past it keeps the route's room from the mesh's
/// outline, stays within the cost of the bends along the ground and
/// passes no door the way through the corner didn't.
pub(super) fn straightened(
    mesh: &NavMesh,
    areas: &Areas,
    from: Vec3,
    corners: Vec<Vec3>,
) -> Vec<Vec3> {
    // How many corners ahead a straight way is looked for, to keep a long
    // winding way's work short.
    const AHEAD: usize = 16;
    let toll = |a: Vec3, b: Vec3| areas.cost(a, b);
    if corners.len() < 2 {
        return corners;
    }
    // Measure each leg once, on the same floor as the shortcut. If a
    // funnel edge is too tight for a straight crossing, keep its estimate.
    let legs: Vec<_> = std::iter::once(from)
        .chain(corners.iter().copied())
        .zip(&corners)
        .map(|(a, &b)| {
            let cost = straight(mesh, a, b).map_or_else(|| step_cost(a, b), |(_, cost)| cost);
            (cost, toll(a, b).unwrap_or(0.0))
        })
        .collect();
    let mut kept = Vec::new();
    let mut at = 0;
    let mut before = from;
    while at < corners.len() {
        // The farthest corner the way can make straight for.
        let to = (at + 1..corners.len().min(at + 1 + AHEAD))
            .rev()
            .find(|&next| {
                let mut paid = 0.0;
                let mut cost = 0.0;
                for &(length, charge) in &legs[at..=next] {
                    paid += charge;
                    cost += length;
                }
                toll(before, corners[next]).is_some_and(|toll| toll <= paid)
                    && straight(mesh, before, corners[next]).is_some_and(|(crossed, direct)| {
                        direct <= cost + LANDING
                            && (areas.refused.is_empty()
                                || !crossed
                                    .windows(2)
                                    .any(|pair| areas.refused.contains(&(pair[0], pair[1]))))
                    })
            })
            .unwrap_or(at);
        before = corners[to];
        kept.push(before);
        at = to + 1;
    }
    kept
}

/// The corners of a way from `from`, with one more wherever a leg cuts
/// nearer the mesh's outline between its ends than at either: round a
/// wall's end the corners keep the route's room, and the straight leg
/// between two of them cuts inside the arc. The new corner lies where the
/// leg came nearest, moved out to the route's room, and joins `new`.
pub(super) fn rounded(
    mesh: &NavMesh,
    areas: &Areas,
    from: Vec3,
    mut corners: Vec<Vec3>,
    new: &mut Vec<Vec3>,
) -> Vec<Vec3> {
    // How finely a leg is measured, how much nearer than its ends counts and
    // how far from them a corner stands, and the most corners one of the
    // way's own legs is given, its pieces' among them.
    const STEP: f32 = 0.25;
    const NEARER: f32 = 0.1;
    const MOST: usize = 3;
    let room = |at: Vec3| mesh.outline_near(at, CLEARANCE);
    // The corners given to the way's own leg being measured, and how many of
    // them are still ahead.
    let (mut at, mut added, mut ahead) = (0, 0, 0);
    while at < corners.len() {
        let before = if at == 0 { from } else { corners[at - 1] };
        let to = corners[at];
        let shares = super::shares(flat(to - before), STEP);
        let nearest = shares[1..shares.len() - 1]
            .iter()
            .map(|&share| before.lerp(to, share))
            .filter_map(|point| room(point).map(|(room, wall)| (room, wall, point)))
            .min_by(|x, y| x.0.total_cmp(&y.0));
        let ends = [before, to]
            .into_iter()
            .map(|end| room(end).map_or(CLEARANCE, |(room, _)| room))
            .fold(CLEARANCE, f32::min);
        let corner = nearest
            .filter(|_| added < MOST)
            .filter(|(room, ..)| *room < ends - NEARER)
            .and_then(|(_, wall, point)| {
                let out = (Vec2::new(point.x, point.z) - wall).try_normalize()?;
                let moved = wall + out * CLEARANCE;
                // On the mesh's own floor there: a leg's straight line
                // runs over or under the ground it crosses.
                let (_, floor) = mesh.locate(Vec3::new(moved.x, point.y, moved.y))?;
                let corner = Vec3::new(moved.x, floor, moved.y);
                let tolls = |a: Vec3, b: Vec3| areas.cost(a, b);
                // A leg that ends at a wall is pushed back to where it began.
                let apart = [before, to]
                    .into_iter()
                    .all(|end| flat(corner - end) > NEARER);
                (apart
                    && room(corner).is_none_or(|(room, _)| room >= CLEARANCE - NEARER)
                    && tolls(before, corner)
                        .zip(tolls(corner, to))
                        .map(|(a, b)| a + b)
                        == tolls(before, to))
                .then_some(corner)
            });
        if let Some(corner) = corner {
            new.push(corner);
            corners.insert(at, corner);
            added += 1;
            ahead += 1;
        } else {
            at += 1;
            if ahead == 0 {
                added = 0;
            } else {
                ahead -= 1;
            }
        }
    }
    corners
}

/// What a way of `legs` from `start` costs: its length, and a toll for
/// each door it opens.
fn cost(areas: &Areas, start: Vec3, legs: &[Leg]) -> (f32, bool) {
    let (mut from, mut cost, mut doors) = (start, 0.0, false);
    for leg in legs {
        let toll = match leg.passage {
            None => areas.cost(from, leg.to).unwrap_or(0.0),
            Some(_) => 0.0,
        };
        doors |= toll > 0.0 || matches!(leg.passage, Some(Passage::Door(_)));
        cost += passage_cost(leg.passage, from, leg.to) + toll;
        from = leg.to;
    }
    (cost, doors)
}

/// A way found through doors, kept while the search looks for one round
/// them.
struct Rival {
    legs: Vec<Leg>,
    /// The same way by the funnel's own corners, where those differ.
    plain: Option<Vec<Leg>>,
    corridor: HashSet<u32>,
    moves: Vec<Move>,
    cost: f32,
}

/// The positions walked so far, each with what the way to it passes
/// through.
#[derive(Default)]
struct Walked {
    path: Vec<Vec3>,
    passages: Vec<Option<Passage>>,
}

impl Walked {
    fn feet(&self, start: Vec3) -> Vec3 {
        self.path.last().copied().unwrap_or(start)
    }

    fn push(&mut self, feet: Vec3, passage: Option<Passage>) {
        self.path.push(feet);
        self.passages.push(passage);
    }
}

impl MeshSearch {
    fn new(mesh: Arc<NavMesh>, request: SearchRequest) -> Self {
        Self {
            mesh,
            body_at: request.start,
            request,
            stage: Stage::Start,
            approach: None,
            walked: Walked::default(),
            off: None,
            hung: None,
            onto: None,
            beyond: None,
            corridor: HashSet::new(),
            plain: None,
            legs: 0,
            pieces: 0,
            cut: 0,
            loose: 0,
            clear: 0,
            drops: 0,
            climbs: 0,
            repaired: Vec::new(),
            moves: Vec::new(),
            shut: HashSet::new(),
            failed: None,
            fallback: None,
            shores: None,
            leaps: Vec::new(),
            gaps: 0,
            beyond_reach: None,
            short: false,
            waters: [None, None],
            refused: Refusals::default(),
            longest_check: Duration::ZERO,
            expanded: 0,
        }
    }

    /// What is walked before the first leg: the way off the lift or up the
    /// ladder a walker starts on.
    fn unwalked(&self) -> Walked {
        let mut walked = Walked::default();
        if let Some(ladder) = self.hung {
            for to in ladder.rungs.into_iter().chain([ladder.end]) {
                walked.push(to, Some(Passage::Ladder));
            }
        }
        match self.off {
            Some((WayOff::Ride(ride), _)) => {
                let end = Some(Passage::Alight(ride.to()));
                walked.push(ride.edge, end);
                walked.push(ride.leave, end);
            }
            Some((WayOff::Down(rim, landing), _)) => {
                walked.push(rim, None);
                walked.push(landing, None);
            }
            None => (),
        }
        if let Some(Approach { grid, steps, .. }) = &self.approach {
            walked.path.extend_from_slice(&grid.path[..*steps]);
            walked.passages.extend_from_slice(&grid.passages[..*steps]);
        }
        walked
    }

    /// The way is found. One that gets off a lift only to board it again
    /// stays aboard, if the lift stands where they can walk over it.
    fn stay_aboard(&mut self, world: &CollisionWorld) {
        if let Some((WayOff::Ride(ride), feet)) = self.off {
            let Walked { path, passages } = &mut self.walked;
            let next = (2..path.len()).find(|&at| passages[at].is_some());
            if let Some(board) = next
                && passages[board] == Some(Passage::Board(ride.to()))
                && walk(
                    world,
                    feet,
                    Vec2::new(path[board].x, path[board].z),
                    self.request.low_height(),
                )
                .is_some_and(|end| (end.y - path[board].y).abs() <= MAX_GROUNDED_STEP)
            {
                path.drain(..board);
                passages.drain(..board);
            }
        }
    }

    /// The way is found to beside the lift the goal lies on: it goes on to the
    /// goal, once the lift stands there. One that came there on that lift
    /// stays on it.
    fn step_onto(&mut self) {
        let Some((onto, goal)) = self.onto.take() else {
            return;
        };
        let Walked { path, passages } = &mut self.walked;
        let brought = passages
            .iter()
            .rposition(|passage| *passage == Some(Passage::Ride(onto.end)))
            .filter(|&at| {
                walk(
                    &onto.world,
                    path[at],
                    Vec2::new(goal.x, goal.z),
                    self.request.low_height(),
                )
                .is_some_and(|end| (end.y - goal.y).abs() <= MAX_GROUNDED_STEP)
            });
        if let Some(at) = brought {
            path.truncate(at + 1);
            passages.truncate(at + 1);
        } else {
            self.walked.push(onto.board, Some(Passage::Board(onto.end)));
        }
        self.walked.push(goal, None);
    }

    fn fall_back(&mut self, why: Fallback) -> Stage {
        self.fallback = Some(why);
        self.ask_for_goal();
        self.walked = self.unwalked();
        self.body_at = self.request.start;
        Stage::Grid(GridNavigator.search(self.request.clone()))
    }

    /// The grid can cross a break in the map but cannot use all its ways
    /// onward, such as ladders. Its nearest point to the goal can lie
    /// past the edge of the map. Try the mesh once from the last mapped
    /// step, keeping every step and door the grid took to get there.
    fn rejoin(&mut self, world: &CollisionWorld, grid: &dyn RouteSearch) -> Option<Stage> {
        let why = self.fallback.clone()?;
        if self.short || !matches!(why, Fallback::OtherIsland | Fallback::OffMesh) {
            return None;
        }
        let path = grid.closest()?;
        let (index, end, floor) = path
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, &at)| self.mesh.locate(at).map(|(end, floor)| (i, end, floor)))?;
        let at = path[index];
        if (floor - at.y).abs() > MAX_GROUNDED_STEP
            || self
                .mesh
                .locate(self.request.start)
                .is_some_and(|(start, _)| self.mesh.connected(start, end))
        {
            return None;
        }
        let approach = Approach {
            grid: Walked {
                path,
                passages: grid.passages(),
            },
            steps: index + 1,
            from_local: None,
        };
        let stage = self.join(world, approach, &why)?;
        self.expanded += grid.searched().0;
        Some(stage)
    }

    fn join(
        &mut self,
        world: &CollisionWorld,
        approach: Approach,
        why: &Fallback,
    ) -> Option<Stage> {
        let at = *approach.grid.path.get(approach.steps.checked_sub(1)?)?;
        let start = std::mem::replace(&mut self.request.start, at);
        let Some(stage) = self.again(world, why) else {
            self.request.start = start;
            return None;
        };
        self.approach = Some(approach);
        self.walked = self.unwalked();
        Some(stage)
    }

    /// The stage once no way is left, for the reason `why`: the same search
    /// through the zone's water, for a walker who may swim, then over its gaps
    /// for one who jumps, then to the place nearest the goal, then the grid.
    /// The search that failed got to the polygons `reached`, if it tells.
    fn no_way(
        &mut self,
        world: &CollisionWorld,
        why: Fallback,
        mut reached: Option<Vec<bool>>,
    ) -> Stage {
        /// The most gaps one way lies behind.
        const MOST_GAPS: usize = 4;
        // An unsuccessful local approach leaves the whole grid search
        // available. A rejoin after that search can keep only its partial walk.
        if let Some(approach) = &mut self.approach {
            let Some(start) = approach.from_local else {
                approach.steps = approach.grid.path.len();
                self.walked = self.unwalked();
                return Stage::Done(false);
            };
            // Retry from the actual start. The polygons reached from
            // the end of the approach needn't be reachable from here.
            self.request.start = start;
            self.approach = None;
            self.walked = self.unwalked();
            self.body_at = start;
            self.shut.clear();
            reached = None;
        }
        if self.shores.is_none() && self.request.swims.is_some() && world.liquids.is_some() {
            self.shores = Some(self.mesh.shores(world, self.request.height));
            reached = None;
            if let Some(stage) = self.again(world, &why) {
                return stage;
            }
        }
        let jumps = self.request.ledges.leap.is_some() && self.beyond_reach.is_none();
        while jumps && self.gaps < MOST_GAPS {
            self.gaps += 1;
            let known = reached.take().or_else(|| self.reached(world));
            let leaps = known.map(|known| self.jumps(world, &known));
            let Some(leaps) = leaps.filter(|leaps| !leaps.is_empty()) else {
                break;
            };
            self.leaps.extend(leaps);
            if let Some(stage) = self.again(world, &why) {
                return stage;
            }
        }
        if let Some(stage) = self.nearest(world, &why, reached) {
            return stage;
        }
        self.fall_back(why)
    }

    /// An unmapped start needn't leave the whole walk to the grid. Seek
    /// nearby mapped ground through actual steps in order of walking cost.
    fn joining(
        &mut self,
        world: &CollisionWorld,
        mut grid: Box<PathSearch>,
        budget: usize,
    ) -> Stage {
        let before = grid.expanded();
        let progress = grid.advance_until(world, budget, |_, at| self.mesh.back_on(world, at));
        self.expanded += grid.expanded() - before;
        match progress {
            PathProgress::Searching => Stage::Joining(grid),
            PathProgress::Failed => self.no_way(world, Fallback::OffMesh, None),
            PathProgress::Found(path) => {
                let approach = Approach {
                    steps: path.len(),
                    grid: Walked {
                        path,
                        passages: grid.passages(),
                    },
                    from_local: Some(self.request.start),
                };
                self.join(world, approach, &Fallback::OffMesh)
                    .unwrap_or_else(|| self.no_way(world, Fallback::OffMesh, None))
            }
        }
    }

    /// The jumps over gaps from the polygons `known`.
    fn jumps(&self, world: &CollisionWorld, known: &[bool]) -> Vec<GroundLink> {
        let (mesh, ledges) = (&*self.mesh, self.request.ledges);
        let height = self.request.low_height();
        let island = |polygon| mesh.island_of(polygon);
        let reached: HashSet<u32> = (0..)
            .zip(known)
            .filter(|(_, known)| **known)
            .map(|(polygon, _)| island(polygon))
            .collect();
        let over = std::cell::OnceCell::new();
        let tried = std::cell::RefCell::new(HashMap::new());
        let leads_out = |pit: u32, sides: [u32; 2]| {
            *tried.borrow_mut().entry((pit, sides)).or_insert_with(|| {
                let over = over.get_or_init(|| self.over(&self.links(world, &self.request.doors)));
                let (out, _) = mesh.spread(Some(pit), ledges, over, self.shores.as_deref());
                sides.iter().any(|&side| out[side as usize])
            })
        };
        let reached = |island| reached.contains(&island);
        let leads = self.leading(world, &reached);
        super::leaps::links(mesh, world, ledges, height, (&reached, &leads), &leads_out)
    }

    /// The islands that may lead to the goal's over gaps, short of those
    /// `reached`.
    fn leading(&self, world: &CollisionWorld, reached: &dyn Fn(u32) -> bool) -> Vec<bool> {
        let (mesh, ledges) = (&*self.mesh, self.request.ledges);
        let to = mesh.locate(self.request.goal);
        let to = to.map(|(polygon, _)| mesh.island_of(polygon));
        let links = self.over(&self.links(world, &self.request.doors));
        let ways = mesh.ways(ledges, &links, self.shores.as_deref());
        super::leaps::leading(mesh, ledges, reached, to, ways)
    }

    /// The search to the place nearest a goal that no way leads to, such as the
    /// floor behind a shop's counter. The grid would look all over the zone for
    /// the way there; so it looks only from that place on, for one the mesh
    /// misses. Nobody jumps to a place that isn't the goal. None where no place
    /// is near, or no way was found to it.
    fn nearest(
        &mut self,
        world: &CollisionWorld,
        why: &Fallback,
        reached: Option<Vec<bool>>,
    ) -> Option<Stage> {
        /// The farthest from the goal that is still beside it.
        const BESIDE: f32 = 20.0;
        let refused = matches!(why, Fallback::Leg { .. });
        if refused || self.onto.is_some() || self.beyond_reach.is_some() {
            return None;
        }
        let over_gaps = !std::mem::take(&mut self.leaps).is_empty();
        let known = reached
            .filter(|_| !over_gaps)
            .or_else(|| self.reached(world))?;
        let goal = self.request.goal;
        let on = |polygon: u32| known[polygon as usize];
        let place = self
            .mesh
            .nearest_among(goal, BESIDE, on)
            .filter(|place| place.distance(goal) <= BESIDE)?;
        let away = (place - goal).with_y(0.0).normalize_or_zero();
        let place = self.mesh.off_the_wall(place, away, BODY_REACH, on);
        self.fallback = Some(why.clone());
        self.beyond_reach = Some((goal, self.request.reach, self.request.goal_height));
        self.request.goal = place;
        self.request.reach = self.request.reach.min(REPAIR_REACH);
        self.request.goal_height = Some(MAX_GROUNDED_STEP);
        self.waters = [None, None];
        // As to any goal, nobody swims there who can walk.
        let wet = self.shores.take();
        let dry = wet.as_ref().and_then(|_| self.again(world, why));
        dry.or_else(|| {
            self.shores = wet;
            self.again(world, why)
        })
    }

    /// No way was found from the place nearest the goal, so the walk ends
    /// there; or where the grid came to, if that is clearly nearer.
    fn stay_beside(&mut self) {
        /// How much nearer that is.
        const CLEARLY: f32 = 2.0 * CELL;
        let (goal, start) = (self.request.goal, self.request.start);
        let beside = self.walked.feet(start).distance(goal) - CLEARLY;
        let Stage::Grid(search) = &self.stage else {
            return;
        };
        let nearer = search
            .closest()
            .is_some_and(|path| path.last().is_some_and(|end| end.distance(goal) < beside));
        if !nearer {
            self.expanded += search.searched().0;
            self.stage = Stage::Done(false);
        }
    }

    /// Asks for the goal itself again, and no longer for the place nearest it.
    /// True where that place was asked for.
    fn ask_for_goal(&mut self) -> bool {
        let Some((goal, reach, height)) = self.beyond_reach.take() else {
            return false;
        };
        self.request.goal = goal;
        self.request.reach = reach;
        self.request.goal_height = height;
        true
    }

    /// The polygons of every island that something leads to from the start;
    /// None where that takes in the goal's.
    fn reached(&self, world: &CollisionWorld) -> Option<Vec<bool>> {
        let island = |at| Some(self.mesh.island_of(self.mesh.locate(at)?.0));
        let (from, to) = (island(self.request.start), island(self.request.goal));
        let over = self.over(&self.links(world, &self.request.doors));
        let (ledges, shores) = (self.request.ledges, self.shores.as_deref());
        let (islands, wet) = self.mesh.spread(from, ledges, &over, shores);
        (!to.map_or(wet, |to| islands[to as usize])).then(|| {
            let on = self.mesh.island.iter();
            on.map(|&island| islands[island as usize]).collect()
        })
    }

    /// The search from its start once more, with more ways than it had; None
    /// where they don't lead to the goal either.
    fn again(&mut self, world: &CollisionWorld, why: &Fallback) -> Option<Stage> {
        self.shut.clear();
        let doors = self.request.doors.clone();
        let search = self.polygons(world, &doors).ok()?;
        self.failed = Some(why.clone());
        self.walked = self.unwalked();
        self.body_at = self.request.start;
        self.repaired.clear();
        Some(Stage::Polygons(Box::new(search), None))
    }

    /// The ways between polygons but over floor, ledges and through water: the
    /// `doors` that may be opened, pads, lifts, and jumps once they are looked
    /// for.
    fn links(&self, world: &CollisionWorld, doors: &[u8]) -> Vec<GroundLink> {
        let (mesh, height) = (&*self.mesh, self.request.low_height());
        let mut links = super::doors::links(mesh, world, doors, height);
        links.extend(super::pads::links(mesh, world, &self.request.pads, height));
        links.extend(super::pads::rides(mesh, &self.request.lifts));
        links.extend(&self.leaps);
        links
    }

    /// The islands these lead from and to.
    fn over(&self, links: &[GroundLink]) -> Vec<(u32, u32)> {
        let island = |polygon| self.mesh.island_of(polygon);
        links
            .iter()
            .map(|link| (island(link.from), island(link.to)))
            .collect()
    }

    /// The doors' boxes: a listed door's widened by the walker's reach and
    /// costing a toll to pass, one that can't be opened closed. A lift the way
    /// may ride has none: its box takes in all the floor its arms reach over,
    /// where it is boarded too, and it won't stand there for long. The legs
    /// are still walked against it.
    fn areas(&self, world: &CollisionWorld, doors: &[u8]) -> Areas {
        let mut areas = Areas {
            toll: DOOR_TOLL,
            below: MAX_GROUNDED_STEP,
            refused: self.shut.clone(),
            low: self
                .request
                .ducks
                .map(|ducked| (world.with_doors_open(doors), ducked.room)),
            ..Areas::default()
        };
        for (door, low, high) in world.door_bounds() {
            if doors.contains(&door) {
                let widen = Vec3::new(BODY_REACH, 0.0, BODY_REACH);
                areas.tolled.push((low - widen, high + widen));
            } else if !self.request.lifts.has(door) {
                areas.closed.push((low, high));
            }
        }
        areas
    }

    fn start(&mut self, world: &CollisionWorld) -> Stage {
        let SearchRequest { start, height, .. } = self.request;
        let off = self
            .request
            .lifts
            .off(world, start, height, self.request.ledges);
        if let Some(off) = off {
            self.off = Some((off, start));
            self.request.start = off.end();
            self.walked = self.unwalked();
            self.body_at = self.request.start;
            self.beyond = self.request.lifts.gone(world, None).map(Arc::new);
        }
        // One who hangs on a ladder, over the floor at its foot, goes on up it.
        let start = self.request.start;
        if self.off.is_none()
            && self.request.ledges.ladders
            && self.mesh.hangs(start)
            && let Some(ladder) = self
                .mesh
                .ladder_at(start, self.request.goal, self.request.ledges)
        {
            self.hung = Some(ladder);
            self.request.start = ladder.end;
            self.walked = self.unwalked();
            self.body_at = self.request.start;
        }
        // One who bobs out of the water, or falls to it, sets out afloat.
        let start = self.request.start;
        if self.request.swims.is_some()
            && self.mesh.locate(start).is_none()
            && let Some(afloat) = world.floats_at(start, height)
        {
            self.request.start = afloat;
        }
        let beyond = self.beyond.clone();
        let world = beyond.as_deref().unwrap_or(world);
        // A lift's floor is no part of the mesh, so a goal there is one beside
        // it first.
        let goal = self.request.goal;
        let on_mesh = self
            .mesh
            .locate(goal)
            .is_some_and(|(_, floor)| (floor - goal.y).abs() <= MAX_GROUNDED_STEP);
        if !on_mesh && let Some(onto) = self.request.lifts.onto(world, goal, height) {
            self.request.goal = onto.wait;
            self.request.reach = self.request.reach.min(REPAIR_REACH);
            self.request.goal_height = None;
            self.onto = Some((onto, goal));
        }
        // A gap at the start needn't send a dry walk looking for shores
        // or jumps. Try the mapped way on foot before any of those.
        if on_mesh
            && self.off.is_none()
            && self.hung.is_none()
            && self.onto.is_none()
            && let Some(grid) = self.mesh.onto_grid(world, &self.request)
        {
            return Stage::Joining(Box::new(grid));
        }
        let doors = self.request.doors.clone();
        match self.polygons(world, &doors) {
            Ok(search) => Stage::Polygons(Box::new(search), None),
            Err(why) => self.no_way(world, why, None),
        }
    }

    /// A polygon search of the whole way that may open `doors` and no
    /// others.
    fn polygons(
        &mut self,
        world: &CollisionWorld,
        doors: &[u8],
    ) -> Result<PolygonSearch, Fallback> {
        let SearchRequest { start, goal, .. } = self.request;
        let known = self.waters[usize::from(doors.is_empty())].take();
        let mut water = self.shores.as_ref().zip(self.request.swims).map(|way| {
            if let Some(known) = known {
                return known;
            }
            let (shores, breath) = (Arc::clone(way.0), way.1);
            let world = world.with_doors_open(doors);
            let height = self.request.height;
            Box::new(Water::new(&self.mesh, shores, world, height, breath))
        });
        // On the mesh, or else in water.
        let mut place = |at| match self.mesh.locate(at) {
            Some((polygon, _)) => Some(polygon),
            None => water.as_mut()?.end(at),
        };
        let (Some(from), Some(to)) = (place(start), place(goal)) else {
            return Err(Fallback::OffMesh);
        };
        if let Some(water) = &mut water {
            water.sets_out((start, from), (goal, to));
        }
        let links = self.links(world, doors);
        let weight = if water.is_some() {
            SWIM_WEIGHT
        } else {
            MESH_WEIGHT
        };
        let island = |place| {
            let afloat = water.as_ref().is_some_and(|water| water.holds(place));
            (!afloat).then(|| self.mesh.island_of(place))
        };
        let over = self.over(&links);
        let shores = water.as_ref().and(self.shores.as_deref());
        let ledges = self.request.ledges;
        if !self
            .mesh
            .leads(island(from), island(to), ledges, &over, shores)
        {
            return Err(Fallback::OtherIsland);
        }
        Ok(PolygonSearch::new(
            (start, from),
            (goal, to),
            weight,
            self.areas(world, doors),
            self.request.ledges,
        )
        .with_ground_links(links)
        .with_water(water)
        .with_lifts(Arc::clone(&self.request.lifts)))
    }

    /// The stage after the polygon search found `corridor`, or with None,
    /// found no way. A way that opens a door first sends the search out
    /// again with every door shut: the search prices a way by its polygons,
    /// which depends on how the floor is cut, so whether a door is worth
    /// its toll is settled between the two ways' straightened legs.
    fn found(
        &mut self,
        world: &CollisionWorld,
        search: &PolygonSearch,
        corridor: Option<Vec<Crossing>>,
        rival: Option<Rival>,
    ) -> Stage {
        let SearchRequest { start, goal, .. } = self.request;
        let found = corridor.and_then(|corridor| {
            let way = (&*self.mesh, search.areas());
            let swum = search.swum(start, corridor.clone())?;
            let plain = legs(way, start, goal, &swum, false);
            let legs = legs(way, start, goal, &swum, true);
            let (cost, doors) = cost(search.areas(), start, &legs);
            // The corridor, and the polygons its straightened legs cross
            // beside it: a long leg's pieces are checked against them.
            let mut polygons = search.polygons();
            polygons.reverse();
            let moves = polygons
                .windows(2)
                .map(|pair| (pair[0], pair[1]))
                .zip(corridor.iter().map(Crossing::stretch))
                .collect();
            let mut corridor: HashSet<u32> = polygons.into_iter().collect();
            let mut from = start;
            for leg in &legs {
                if !leg.drop && leg.passage.is_none() {
                    if let Some((crossed, _)) = straight(&self.mesh, from, leg.to) {
                        corridor.extend(crossed);
                    }
                    corridor.extend(self.mesh.locate(leg.to).map(|(polygon, _)| polygon));
                }
                from = leg.to;
            }
            let plain = (plain.len() != legs.len()
                || plain.iter().zip(&legs).any(|(a, b)| a.to != b.to))
            .then_some(plain);
            let way = Rival {
                legs,
                plain,
                corridor,
                moves,
                cost,
            };
            // A way whose straightened legs pass a door that stays shut
            // is no way.
            let shut = std::iter::once(start)
                .chain(way.legs.iter().map(|leg| leg.to))
                .collect::<Vec<_>>()
                .windows(2)
                .zip(&way.legs)
                .any(|(ends, leg)| {
                    leg.passage.is_none() && search.areas().cost(ends[0], ends[1]).is_none()
                });
            (!shut).then_some((way, doors))
        });
        let way = match (found, rival) {
            (Some((way, true)), None) => {
                return match self.polygons(world, &[]) {
                    Ok(round) => Stage::Polygons(
                        Box::new(round.with_limit(way.cost * ROUND_REACH)),
                        Some(way),
                    ),
                    Err(_) => self.take(way),
                };
            }
            (Some((way, _)), Some(rival)) => {
                if way.cost <= rival.cost {
                    way
                } else {
                    rival
                }
            }
            (Some((way, _)), None) | (None, Some(way)) => way,
            (None, None) => {
                let why = self.failed.take().unwrap_or(Fallback::NoCorridor);
                let reached = search.reached(&self.mesh);
                return self.no_way(world, why, Some(reached));
            }
        };
        self.take(way)
    }

    fn take(&mut self, way: Rival) -> Stage {
        self.corridor = way.corridor;
        self.plain = way.plain;
        self.moves = way.moves;
        self.legs = way.legs.len();
        Stage::Legs {
            legs: way.legs,
            next: 0,
            repair: None,
        }
    }

    /// Strides up from `from` onto the edge at `to`, from near enough to it.
    /// Upright: a ducked body's stride takes it over no edge.
    fn strides_up(&mut self, world: &CollisionWorld, from: Vec3, to: Vec3) -> bool {
        let SearchRequest { height, ledges, .. } = self.request;
        let near = flat(to - from) <= CELL + REPAIR_REACH;
        let Some(edge) = climb(world, from, to, height, ledges.up).filter(|_| near) else {
            return false;
        };
        self.climbs += 1;
        self.walked.push(edge, Some(Passage::Climb));
        true
    }

    /// The ride of a lift to its stop `end`, which the walker leaves at `to`.
    fn rides(&mut self, from: Vec3, to: Vec3, end: LiftEnd) -> Checked {
        // As for a pad: the last leg ended where the walker waits.
        let ride = self
            .request
            .lifts
            .rides()
            .filter(|ride| ride.to() == end && ride.leave == to)
            .min_by(|a, b| {
                let near = |ride: &LiftLink| ride.wait.distance_squared(from);
                near(a).total_cmp(&near(b))
            });
        let Some(ride) = ride.copied() else {
            return Checked::Repair(self.repair(from, to));
        };
        self.walked
            .push(ride.board, Some(Passage::Board(ride.from)));
        self.walked.push(ride.arrive, Some(Passage::Ride(end)));
        self.walked.push(ride.edge, Some(Passage::Alight(end)));
        self.walked.push(ride.leave, Some(Passage::Alight(end)));
        Checked::Stood
    }

    /// Checks the next leg, from where the last one ended: a long leg is
    /// first cut into pieces, and a leg or piece the edge tests refuse
    /// starts a repair.
    fn check(&mut self, world: &CollisionWorld, leg: Leg) -> Checked {
        let height = self.request.low_height();
        let from = self.walked.feet(self.request.start);
        if let Some(Passage::Pad | Passage::Swim | Passage::Ladder | Passage::Leap) = leg.passage {
            // No walk joins a pad to where it lands: the last leg ended on
            // the pad, and the link was checked where it was made. A stretch
            // of water was swept where it was found, a ladder climbed at the
            // build, and a jump flown where it was found.
            self.walked.push(leg.to, leg.passage);
            return Checked::Stood;
        }
        if let Some(Passage::Ride(end)) = leg.passage {
            return self.rides(from, leg.to, end);
        }
        if leg.passage == Some(Passage::Climb) {
            return if self.strides_up(world, from, leg.to) {
                Checked::Stood
            } else {
                Checked::Barred
            };
        }
        if !leg.drop && !leg.piece && flat(leg.to - from) > PIECE {
            self.cut += 1;
            return Checked::Cut(self.pieces(from, leg));
        }
        self.pieces += 1;
        // The route's own goal is where the walker was sent; a mesh point is
        // where the mesh's surface lies, which can sit under the floor.
        let to = if leg.drop || leg.to == self.request.goal {
            leg.to
        } else {
            on_floor(world, leg.to)
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // A leg's length.
        let cost = (flat(to - from) / CELL).ceil() as usize + 1;
        self.expanded += cost;
        if leg.drop {
            if self.steps_down(world, from, to) {
                return Checked::Stood;
            }
            return Checked::Repair(self.repair(from, to));
        }
        let walked = walk(world, from, Vec2::new(to.x, to.z), height);
        // A piece ending partway along its leg ends on the floor the walk
        // reached there, so long as that floor and a corridor polygon over it
        // both lie within the reach a search's own end has: its reference
        // height comes from a polygon's corners, which on curved ground can
        // sit several units off the floor. A leg's own end, a drop and the
        // goal stay strict.
        let loose = |end: &Vec3| {
            leg.mid
                && (end.y - to.y).abs() <= HEIGHT_REACH
                && self
                    .mesh
                    .floor_among(*end, |polygon| self.corridor.contains(&polygon))
                    .is_some_and(|floor| (floor - end.y).abs() <= HEIGHT_REACH)
        };
        if let Some(end) = walked {
            let allowed = if to == self.request.goal {
                self.request.goal_height.unwrap_or(MAX_GROUNDED_STEP)
            } else {
                MAX_GROUNDED_STEP
            };
            let strict = (end.y - to.y).abs() <= allowed;
            if strict || loose(&end) {
                self.loose += usize::from(!strict);
                let to = if strict {
                    to
                } else {
                    Vec3::new(to.x, end.y, to.z)
                };
                // The plain walk is the bar, as for the grid's own hops; legs
                // that also keep the clearance are counted, for the looks.
                if clear_leg(world, from, to, height) {
                    self.clear += 1;
                }
                let through = self.body_goes(world, from, end);
                self.body_at = through.unwrap_or_else(|stopped| stopped);
                if through.is_err() {
                    self.refused.walk += 1;
                    return Checked::Barred;
                }
                self.walked.push(end, None);
                return Checked::Stood;
            }
        }
        let door = match leg.passage {
            Some(Passage::Door(door)) => Some(door),
            _ => world.door_between(&self.request.doors, from, to, DOOR_REACH),
        };
        if let Some(door) = door {
            if self.through_door(world, door, to) {
                return Checked::Stood;
            }
            self.refused.door += 1;
        } else if walked.is_none() {
            self.refused.walk += 1;
        } else {
            self.refused.height += 1;
            // The walk got there and the floor was not where a shaped leg
            // put its end: a repair would look for that end too, so the
            // funnel's own legs come at once.
            if self.plain.is_some() {
                return Checked::Misplaced;
            }
        }
        Checked::Repair(self.repair(from, to))
    }

    /// Where the walker's own body comes to on the walk from `from` to `to`, or
    /// where it stays behind. It may slide along what stands beside the way.
    fn body_goes(&self, world: &CollisionWorld, from: Vec3, to: Vec3) -> Result<Vec3, Vec3> {
        let Some(body) = self.request.body else {
            return Ok(to);
        };
        let (radius, height) = (body.radius(), self.request.low_height());
        let world = world.clone().with_body_sphere(Some(body));
        // Beside the last leg's end, or past a stretch no walk checks.
        let beside = flat(self.body_at - from) <= radius;
        let mut at = if beside { self.body_at } else { from };
        for share in super::shares(flat(to - from), CELL / 2.0) {
            let next = from.lerp(to, share);
            let feet = at.with_y(world.nearest_ground(at, LIFT, LIFT).unwrap_or(next.y));
            let end = world.body_segment(feet, (next - at).with_y(0.0), height);
            at = end.unwrap_or(feet);
            if flat(next - at) > radius {
                return Err(at);
            }
        }
        Ok(at)
    }

    /// The walker's own drop from where it stands, taken where it lands where
    /// the mesh's drop did.
    fn steps_down(&mut self, world: &CollisionWorld, from: Vec3, to: Vec3) -> bool {
        let (height, drops) = (self.request.low_height(), self.request.ledges.down);
        let landing = drop(world, from, Vec2::new(to.x, to.z), height, drops).filter(|landing| {
            flat(*landing - to) <= REPAIR_REACH && (landing.y - to.y).abs() <= MAX_GROUNDED_STEP
        });
        if let Some(landing) = landing {
            self.drops += 1;
            self.walked.push(landing, None);
        }
        landing.is_some()
    }

    /// The leg from `from` to `to` cut into pieces of at most [`PIECE`]
    /// across, each ending on the corridor's floor at its place, the last
    /// at `to`.
    fn pieces(&self, from: Vec3, Leg { to, mid, .. }: Leg) -> Vec<Leg> {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // A leg's length.
        let count = (flat(to - from) / PIECE).ceil() as u32;
        (1..=count)
            .map(|k| {
                #[allow(clippy::cast_precision_loss)] // A few hundred pieces at most.
                let along = from.lerp(to, k as f32 / count as f32);
                // The straight line's height drifts far from a hilly floor;
                // the corridor's own floor at that place is the reference.
                let floor = self
                    .mesh
                    .floor_among(along, |polygon| self.corridor.contains(&polygon));
                Leg {
                    to: if k == count {
                        to
                    } else {
                        Vec3::new(along.x, floor.unwrap_or(along.y), along.z)
                    },
                    drop: false,
                    passage: None,
                    piece: true,
                    mid: k != count || mid,
                }
            })
            .collect()
    }

    /// A short grid search from `from` to `to`, with the route's doors and
    /// drops, to stand for a leg the edge tests refused.
    fn repair(&self, from: Vec3, to: Vec3) -> Box<PathSearch> {
        // The last leg ends anywhere within the route's reach, as the grid's
        // search does.
        let last = to == self.request.goal;
        let reach = if last {
            self.request.reach
        } else {
            REPAIR_REACH
        };
        Box::new(
            PathSearch::new(from, to, reach, self.request.low_height())
                .with_drops(self.request.ledges.down)
                .with_doors(self.request.doors.clone())
                .with_goal_height(if last { self.request.goal_height } else { None })
                .with_max_expansions(LOCAL_EXPANSIONS),
        )
    }

    /// Walks the leg to `to` through `door`, as the grid keeps a door's step:
    /// a position a cell short of the door, then the step through it, so the
    /// door is asked for from there. A leg that starts nearer the door than
    /// that moves its start back along its own line. False when the walk
    /// fails even with the door open.
    fn through_door(&mut self, world: &CollisionWorld, door: u8, to: Vec3) -> bool {
        let height = self.request.low_height();
        let from = self.walked.feet(self.request.start);
        let Some((_, low, high)) = world.door_bounds().into_iter().find(|(id, ..)| *id == door)
        else {
            return false;
        };
        let way = Vec3::new(to.x - from.x, 0.0, to.z - from.z).normalize_or_zero();
        let met = entry(from, to, low, high).unwrap_or(0.0) * flat(to - from);
        let short = from + way * (met - CELL);
        // Where the step through the door starts: the leg's own start, or a
        // cell short of the door, reached from the position before.
        let before = self
            .walked
            .path
            .len()
            .checked_sub(2)
            .map_or(self.request.start, |i| self.walked.path[i]);
        // A start that is itself a door's step stays: moving it back would
        // undo that door's step.
        let movable = self.walked.passages.last().is_some_and(Option::is_none);
        let stop = if met > CELL {
            walk(world, from, Vec2::new(short.x, short.z), height).map(|stop| (stop, false))
        } else if movable {
            walk(world, before, Vec2::new(short.x, short.z), height).map(|stop| (stop, true))
        } else {
            None
        };
        let opened = world.with_doors_open(&world.opened_with(door, &self.request.doors));
        let start = stop.map_or(from, |(stop, _)| stop);
        let Some(end) = walk(&opened, start, Vec2::new(to.x, to.z), height).filter(|end| {
            let allowed = if to == self.request.goal {
                self.request.goal_height.unwrap_or(MAX_GROUNDED_STEP)
            } else {
                MAX_GROUNDED_STEP
            };
            (end.y - to.y).abs() <= allowed
        }) else {
            return false;
        };
        match stop {
            Some((stop, true)) => {
                if let Some(last) = self.walked.path.last_mut() {
                    *last = stop;
                }
            }
            Some((stop, _)) => self.walked.push(stop, None),
            None => (),
        }
        // A leg that starts in the doorway the last step went through is
        // still that one crossing.
        let door = Some(Passage::Door(door));
        let again = self.walked.passages.last() == Some(&door);
        self.walked.push(end, door.filter(|_| !again));
        true
    }

    /// The funnel's own legs to check from the start, with nothing kept of
    /// the shaped legs' walk.
    fn plainly(&mut self, plain: Vec<Leg>) -> (Vec<Leg>, usize) {
        self.walked = self.unwalked();
        self.body_at = self.request.start;
        self.repaired.clear();
        self.legs = plain.len();
        (plain, 0)
    }

    /// The stage after `leg` from `from` failed for good: a search for a way
    /// that doesn't make the move it failed at. The mesh took that move for
    /// walkable and the walker isn't let through, which says nothing of the
    /// rest of the zone. The grid, which can't search that far, has the way
    /// only once there is no other.
    fn pass_by(&mut self, world: &CollisionWorld, from: Vec3, leg: Leg) -> Stage {
        let to = leg.to;
        let why = self.failed.take().unwrap_or(Fallback::Leg { from, to });
        let stopped = if leg.drop {
            from
        } else if self.request.body.is_some() && leg.passage.is_none() {
            self.body_at
        } else {
            self.stop(world, from, to)
        };
        let nearest = self
            .moves
            .iter()
            .filter(|(pair, _)| !self.shut.contains(pair))
            .min_by(|(_, a), (_, b)| apart(stopped, *a).total_cmp(&apart(stopped, *b)))
            .map(|&(pair, _)| pair);
        if self.shut.len() < MOST_REFUSED
            && let Some(pair) = nearest
        {
            self.shut.insert(pair);
            let doors = self.request.doors.clone();
            if let Ok(search) = self.polygons(world, &doors) {
                self.failed = Some(why);
                self.walked = self.unwalked();
                self.body_at = self.request.start;
                self.repaired.clear();
                return Stage::Polygons(Box::new(search), None);
            }
        }
        self.no_way(world, why, None)
    }

    /// Where a walker sent straight from `from` to `to` comes to a stop.
    fn stop(&self, world: &CollisionWorld, from: Vec3, to: Vec3) -> Vec3 {
        let mut at = from;
        for share in super::shares(flat(to - from), CELL / 2.0) {
            let next = from.lerp(to, share);
            let Some(end) = walk(
                world,
                at,
                Vec2::new(next.x, next.z),
                self.request.low_height(),
            ) else {
                break;
            };
            at = end;
        }
        at
    }

    /// Advances the leg checks by up to `budget`; the stage that follows.
    fn legs(
        &mut self,
        world: &CollisionWorld,
        budget: usize,
        (mut legs, mut next, mut repair): (Vec<Leg>, usize, Option<Box<PathSearch>>),
    ) -> Stage {
        let spent = self.expanded + budget;
        while self.expanded < spent {
            if let Some(mut search) = repair.take() {
                let from = self.walked.feet(self.request.start);
                let before = search.expanded();
                let progress = search.advance(world, spent - self.expanded);
                self.expanded += search.expanded() - before;
                match progress {
                    PathProgress::Searching => repair = Some(search),
                    PathProgress::Found(path) => {
                        for (feet, passage) in path.into_iter().zip(search.passages()) {
                            self.walked.push(feet, passage);
                        }
                        self.repaired.push((from, legs[next].to));
                        next += 1;
                    }
                    PathProgress::Failed => {
                        // A shaped leg no repair mends: the funnel's own
                        // legs, which stay in the corridor, from the start.
                        let Some(plain) = self.plain.take() else {
                            return self.pass_by(world, from, legs[next]);
                        };
                        (legs, next) = self.plainly(plain);
                    }
                }
                continue;
            }
            let Some(&leg) = legs.get(next) else {
                return Stage::Done(true);
            };
            let began = Instant::now();
            let checked = self.check(world, leg);
            self.longest_check = self.longest_check.max(began.elapsed());
            match checked {
                Checked::Stood => next += 1,
                Checked::Cut(pieces) => {
                    legs.splice(next..=next, pieces);
                }
                Checked::Repair(search) => repair = Some(search),
                Checked::Misplaced => {
                    if let Some(plain) = self.plain.take() {
                        (legs, next) = self.plainly(plain);
                    }
                }
                Checked::Barred => {
                    let from = self.walked.feet(self.request.start);
                    return self.pass_by(world, from, leg);
                }
            }
        }
        Stage::Legs { legs, next, repair }
    }
}

/// `at` moved onto the collision floor nearest it within [`LIFT`], where the
/// walker stands; as it is where there's none.
fn on_floor(world: &CollisionWorld, at: Vec3) -> Vec3 {
    world
        .nearest_ground(at, LIFT, LIFT)
        .map_or(at, |y| Vec3::new(at.x, y, at.z))
}

/// How far `at` lies from the stretch between two points.
fn apart(at: Vec3, (a, b): (Vec3, Vec3)) -> f32 {
    let along = b - a;
    let share = (at - a).dot(along) / along.length_squared().max(f32::EPSILON);
    at.distance(a + along * share.clamp(0.0, 1.0))
}

fn flat(v: Vec3) -> f32 {
    Vec2::new(v.x, v.z).length()
}

impl RouteSearch for MeshSearch {
    fn advance(&mut self, world: &CollisionWorld, budget: usize) -> PathProgress {
        // A stage that ends inside the call hands on what is left of it.
        let (began, budget) = (self.expanded, budget.max(1));
        // The lift they start on holds them only until they are off it.
        let aboard = world;
        loop {
            let beyond = self.beyond.clone();
            let world = beyond.as_deref().unwrap_or(aboard);
            let left = budget.saturating_sub(self.expanded - began);
            let working = matches!(
                self.stage,
                Stage::Polygons(..) | Stage::Legs { .. } | Stage::Grid(_) | Stage::Joining(_)
            );
            if working && left == 0 {
                return PathProgress::Searching;
            }
            self.stage = match std::mem::replace(&mut self.stage, Stage::Done(false)) {
                Stage::Start => self.start(aboard),
                Stage::Joining(grid) => self.joining(world, grid, left),
                Stage::Polygons(mut search, rival) => {
                    let before = search.expanded();
                    let progress = search.advance(&self.mesh, left);
                    self.expanded += search.expanded() - before;
                    let corridor = match progress {
                        Corridor::Searching => {
                            self.stage = Stage::Polygons(search, rival);
                            return PathProgress::Searching;
                        }
                        Corridor::Failed => None,
                        Corridor::Found(corridor) => Some(corridor),
                    };
                    let shut = rival.is_some() || self.request.doors.is_empty();
                    let stage = self.found(world, &search, corridor, rival);
                    self.waters[usize::from(shut)] = search.water_back();
                    stage
                }
                Stage::Legs { legs, next, repair } => {
                    match self.legs(world, left, (legs, next, repair)) {
                        stage @ Stage::Legs { .. } => {
                            self.stage = stage;
                            return PathProgress::Searching;
                        }
                        Stage::Done(true) => {
                            self.step_onto();
                            self.stay_aboard(aboard);
                            self.short = self.ask_for_goal();
                            if self.short {
                                let from = self.walked.feet(self.request.start);
                                Stage::Grid(self.repair(from, self.request.goal))
                            } else {
                                Stage::Done(true)
                            }
                        }
                        stage => stage,
                    }
                }
                Stage::Grid(mut search) => {
                    let progress = search.advance(world, left);
                    if matches!(progress, PathProgress::Failed)
                        && let Some(stage) = self.rejoin(world, &*search)
                    {
                        self.stage = stage;
                        continue;
                    }
                    self.stage = Stage::Grid(search);
                    return match progress {
                        PathProgress::Found(path) => {
                            // What is walked before a grid search is the way
                            // off a lift, or to the place nearest the goal.
                            PathProgress::Found([self.walked.path.clone(), path].concat())
                        }
                        PathProgress::Failed if self.short => {
                            self.stay_beside();
                            PathProgress::Failed
                        }
                        progress => progress,
                    };
                }
                Stage::Done(true) => {
                    self.stage = Stage::Done(true);
                    return PathProgress::Found(self.walked.path.clone());
                }
                Stage::Done(false) => {
                    self.stage = Stage::Done(false);
                    return PathProgress::Failed;
                }
            };
        }
    }

    fn closest(&self) -> Option<Vec<Vec3>> {
        match &self.stage {
            Stage::Grid(search) => search
                .closest()
                .map(|path| [self.walked.path.clone(), path].concat()),
            _ => (!self.walked.path.is_empty()).then(|| self.walked.path.clone()),
        }
    }

    fn passages(&self) -> Vec<Option<Passage>> {
        match &self.stage {
            Stage::Grid(search) => [self.walked.passages.clone(), search.passages()].concat(),
            _ => self.walked.passages.clone(),
        }
    }

    fn searched(&self) -> (usize, bool) {
        match &self.stage {
            Stage::Grid(search) => {
                let (expanded, open) = search.searched();
                // From beside the goal it looks for what the mesh misses, which
                // has no more to look at itself.
                (self.expanded + expanded, open && !self.short)
            }
            _ => (self.expanded, false),
        }
    }

    fn planned(&self) -> Planned {
        Planned::Mesh {
            legs: self.legs,
            pieces: self.pieces,
            cut: self.cut,
            loose: self.loose,
            clear: self.clear,
            drops: self.drops,
            climbs: self.climbs,
            repaired: self.repaired.clone(),
            again: self.shut.len(),
            fallback: self.fallback.clone(),
            refused: self.refused,
            longest_check: self.longest_check,
        }
    }
}
