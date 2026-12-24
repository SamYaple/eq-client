//! Where a route's searches come from: the interface a route plans through,
//! and the grid search behind it.
//!
//! A [`Navigator`] turns a [`SearchRequest`] into an incremental
//! [`RouteSearch`]; [`super::Route`] follows whatever it finds. Each
//! implementation is free in how it searches, but every path it returns must
//! be walkable by the walker's own collision steps.

use super::{BodySphere, CollisionWorld, LiftEnd, Lifts, PadLink, PathProgress, PathSearch};
use glam::Vec3;
use std::{sync::Arc, time::Duration};

/// How much a search of the whole way weighs the distance still to go. On
/// two long city routes (9,554 and 13,849 expansions unweighted) it expanded
/// 76% and 62% fewer positions (2,321 and 5,260), for paths 2.7% and 3.5%
/// longer; every weight from 1.25 to 2 kept both within 5%. A path is never
/// more than this many times the cost of the shortest. A local search stays
/// unweighted: it is short already.
pub(super) const SEARCH_WEIGHT: f32 = 2.0;
/// Expansions a local search may take: a few rooms' worth, so it stays local
/// and never stands the walker still for long.
pub(super) const LOCAL_EXPANSIONS: usize = 3000;

/// How far a search looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The whole way to the goal.
    Whole,
    /// A short way round something near the walker, such as an opened door;
    /// it gives up rather than wander far.
    Local,
}

/// What the way to a position passes through, beyond plain walking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Passage {
    /// A closed door, opened first.
    Door(u8),
    /// A teleporter pad: the position before it is where the walker steps
    /// on, and this one is where the pad lands them.
    Pad,
    /// A step onto a lift standing at this end of its travel.
    Board(LiftEnd),
    /// A step off a lift standing at this end of its travel, or to its edge.
    Alight(LiftEnd),
    /// A ride on a lift to this end of its travel, where this position is
    /// where the walker stands.
    Ride(LiftEnd),
    /// A stretch of water, swum straight to the position at its own height.
    Swim,
    /// A stride up onto an edge higher than a step, which the walker's own
    /// body takes them over.
    Climb,
    /// A way up a ladder: to the place in it they press toward until they are
    /// as high, or from there to the floor they get off onto.
    Ladder,
    /// A running jump over a gap: the position before it is where the walker
    /// presses for it, and this one is on the far side.
    Leap,
}

impl Passage {
    /// Whether the way to the position has to be taken as it is, with no
    /// corner cut on or past it.
    #[must_use]
    pub const fn whole(self) -> bool {
        matches!(
            self,
            Self::Pad
                | Self::Board(_)
                | Self::Ride(_)
                | Self::Alight(_)
                | Self::Swim
                | Self::Climb
                | Self::Ladder
                | Self::Leap
        )
    }

    /// Whether something carries the walker to the position, so that no walk
    /// joins it to the one before.
    #[must_use]
    pub const fn carries(self) -> bool {
        matches!(self, Self::Pad | Self::Ride(_))
    }
}

/// A body that ducks by itself where it can't pass upright.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ducked {
    /// Its collision height ducked.
    pub height: f32,
    /// How far over its floor a ceiling has to be for it to walk upright.
    pub room: f32,
}

/// How far a path may go off a ledge or up one, where no floor leads down or
/// up.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ledges {
    /// How far down it may step off one; 0 for not at all.
    pub down: f32,
    /// How high an edge the walker's own stride takes them up onto; 0 for no
    /// more than a step.
    pub up: f32,
    /// Whether the walker's body slides up a ladder they press into.
    pub ladders: bool,
    /// The walker's running jump, for one who takes it over a gap where no
    /// other way leads on.
    pub leap: Option<super::Leap>,
}

impl Ledges {
    /// Off ledges as deep as `down`, and up none.
    #[must_use]
    pub const fn off(down: f32) -> Self {
        Self {
            down,
            up: 0.0,
            ladders: false,
            leap: None,
        }
    }

    /// Whether these take a way that rises `rise`, down below zero. A step
    /// either way is no ledge.
    #[must_use]
    pub fn take(self, rise: f32) -> bool {
        let step = super::MAX_GROUNDED_STEP;
        (-self.down.max(step)..=self.up.max(step)).contains(&rise)
    }
}

/// What a route asks a search for.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchRequest {
    /// The walker's feet.
    pub start: Vec3,
    /// Where to end, within `reach` of it.
    pub goal: Vec3,
    /// How near the goal counts as there.
    pub reach: f32,
    /// A known place's vertical reach; None retains the historical spawn-height allowance.
    pub goal_height: Option<f32>,
    /// The walker's collision height.
    pub height: f32,
    /// What the walker is ducked, for one who ducks where they can't pass
    /// upright.
    pub ducks: Option<Ducked>,
    /// The walker's own body, once they stood still on a way: the next has to
    /// let it through. A way is else one for a body narrower than most.
    pub body: Option<BodySphere>,
    /// Closed doors the path may pass by opening them.
    pub doors: Vec<u8>,
    /// Teleporter pads the path may take.
    pub pads: Arc<[PadLink]>,
    /// The lifts the path may ride.
    pub lifts: Arc<Lifts>,
    /// How far off or up a ledge the path may go.
    pub ledges: Ledges,
    /// How far the path may go with the walker's head under water in one go,
    /// where only a way through deep water leads there; None for one who keeps
    /// out of it.
    pub swims: Option<f32>,
    /// How far the search looks.
    pub scope: Scope,
}

impl SearchRequest {
    /// The height the walker passes under things at.
    #[must_use]
    pub fn low_height(&self) -> f32 {
        low_height(self.height, self.ducks)
    }
}

/// The height a walker `height` tall passes under things at.
pub(super) fn low_height(height: f32, ducks: Option<Ducked>) -> f32 {
    ducks.map_or(height, |ducked| ducked.height.min(height))
}

/// A search in progress, advanced a budget at a time, on the caller's thread
/// or another.
pub trait RouteSearch: Send + Sync {
    /// Advances by up to `budget` units of work in `world`.
    fn advance(&mut self, world: &CollisionWorld, budget: usize) -> PathProgress;
    /// The path to the reached position nearest the goal, for a route that
    /// ends as close as it can.
    fn closest(&self) -> Option<Vec<Vec3>>;
    /// For each position of the found path, or else of the closest one, what
    /// the way to it passes through.
    fn passages(&self) -> Vec<Option<Passage>>;
    /// Work done so far, and whether any remained when it ended, for
    /// diagnostics.
    fn searched(&self) -> (usize, bool);
    /// What planned the search, for diagnostics.
    fn planned(&self) -> Planned {
        Planned::Grid
    }
}

/// What planned a search.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Planned {
    /// The grid search, throughout.
    #[default]
    Grid,
    /// The navigation mesh, its legs checked by the walker's edge tests.
    Mesh {
        /// Legs the mesh gave.
        legs: usize,
        /// The checks made: each leg, or each piece of a cut leg.
        pieces: usize,
        /// Legs cut into pieces before their checks.
        cut: usize,
        /// Pieces partway along a leg that stood only on the floor the walk
        /// reached, more than a step off their reference height.
        loose: usize,
        /// Pieces that also kept the clearance from walls to either side.
        clear: usize,
        /// Drops off ledges the walker's own drop made.
        drops: usize,
        /// Strides up onto edges.
        climbs: usize,
        /// The legs a short grid search replaced, each as where it began
        /// and where the mesh had it end.
        repaired: Vec<(Vec3, Vec3)>,
        /// How many times it looked for another way, one that passed by the
        /// places found refused.
        again: usize,
        /// Why the mesh has no way to the goal, if it hasn't: the grid then took
        /// over, the whole search or from the nearest place to the goal on.
        fallback: Option<Fallback>,
        /// The pieces the edge tests refused, by why.
        refused: Refusals,
        /// The longest any one leg's check took.
        longest_check: Duration,
    },
}

/// Pieces of a mesh route the walker's edge tests refused, by why.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Refusals {
    /// The walk stopped short of the leg's end: a wall, a ledge or a slope.
    pub walk: usize,
    /// The walk got there, on a floor more than a step from the leg's end.
    pub height: usize,
    /// A closed door stood across it, and the walk failed with it open too.
    pub door: usize,
}

/// Why a mesh search found no way to the goal itself.
#[derive(Clone, Debug, PartialEq)]
pub enum Fallback {
    /// The start or the goal is off the mesh.
    OffMesh,
    /// The start and the goal lie on islands the mesh doesn't join.
    OtherIsland,
    /// No polygon path joins them past the doors that can't be opened.
    NoCorridor,
    /// A leg failed the walker's edge tests and a short grid search found no
    /// way between its ends.
    Leg {
        /// Where the leg began.
        from: Vec3,
        /// Where it ended.
        to: Vec3,
    },
}

/// Plans a route's searches.
pub trait Navigator: Send + Sync {
    /// Starts a search for `request`.
    fn search(&self, request: SearchRequest) -> Box<dyn RouteSearch>;
}

/// Searches a grid of positions over walkable ground, walking every edge with
/// the walker's own collision steps: [`PathSearch`].
#[derive(Clone, Copy, Debug, Default)]
pub struct GridNavigator;

impl Navigator for GridNavigator {
    fn search(&self, request: SearchRequest) -> Box<dyn RouteSearch> {
        let search = PathSearch::new(
            request.start,
            request.goal,
            request.reach,
            request.low_height(),
        )
        .with_goal_height(request.goal_height)
        .with_drops(request.ledges.down)
        .with_doors(request.doors);
        Box::new(match request.scope {
            Scope::Whole => search.with_weight(SEARCH_WEIGHT),
            Scope::Local => search
                .with_max_expansions(LOCAL_EXPANSIONS)
                .with_body(request.body),
        })
    }
}

impl RouteSearch for PathSearch {
    fn advance(&mut self, world: &CollisionWorld, budget: usize) -> PathProgress {
        Self::advance(self, world, budget)
    }

    fn closest(&self) -> Option<Vec<Vec3>> {
        Self::closest(self)
    }

    fn passages(&self) -> Vec<Option<Passage>> {
        self.doors_along()
            .into_iter()
            .map(|door| door.map(Passage::Door))
            .collect()
    }

    fn searched(&self) -> (usize, bool) {
        (self.expanded(), self.has_open())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]) -> [[[f32; 3]; 3]; 2] {
        [[a, b, c], [a, c, d]]
    }

    /// A floor with a wall across it, open at one end or shut along its length.
    fn walled(gap: bool) -> CollisionWorld {
        let mut triangles = quad(
            [-30.0, 0.0, -30.0],
            [-30.0, 0.0, 30.0],
            [30.0, 0.0, 30.0],
            [30.0, 0.0, -30.0],
        )
        .to_vec();
        let end = if gap { 10.0 } else { 30.0 };
        triangles.extend(quad(
            [-30.0, 0.0, 0.0],
            [end, 0.0, 0.0],
            [end, 10.0, 0.0],
            [-30.0, 10.0, 0.0],
        ));
        CollisionWorld::new(triangles).unwrap()
    }

    fn run(search: &mut dyn RouteSearch, world: &CollisionWorld) -> PathProgress {
        loop {
            match search.advance(world, 64) {
                PathProgress::Searching => (),
                done => break done,
            }
        }
    }

    #[test]
    fn the_grid_navigator_finds_what_the_route_searched_before_it() {
        let (start, goal) = (Vec3::new(0.0, 0.0, -10.0), Vec3::new(0.0, 0.0, 10.0));
        for gap in [true, false] {
            let world = walled(gap);
            for scope in [Scope::Whole, Scope::Local] {
                // The search a route made before it planned through a navigator.
                let before = PathSearch::new(start, goal, 3.0, 6.0)
                    .with_drops(crate::movement::HARMLESS_DROP)
                    .with_doors(vec![7]);
                let mut before = match scope {
                    Scope::Whole => before.with_weight(2.0),
                    Scope::Local => before.with_max_expansions(3000),
                };
                let mut now = GridNavigator.search(SearchRequest {
                    start,
                    goal,
                    reach: 3.0,
                    height: 6.0,
                    doors: vec![7],
                    pads: Arc::default(),
                    lifts: Arc::default(),
                    ledges: Ledges::off(crate::movement::HARMLESS_DROP),
                    swims: None,
                    ducks: None,
                    body: None,
                    scope,
                    goal_height: None,
                });
                let found = run(&mut before, &world);
                assert_eq!(run(&mut *now, &world), found, "gap {gap}, {scope:?}");
                assert_eq!(matches!(found, PathProgress::Found(_)), gap);
                assert_eq!(now.closest(), before.closest());
                assert_eq!(now.passages(), RouteSearch::passages(&before));
                assert_eq!(now.searched(), (before.expanded(), before.has_open()));
            }
        }
    }
}
