//! Follows a searched path from wherever the character currently stands.
//!
//! The route owns the search and the waypoints still ahead; callers only report
//! the character's feet and the goal each tick and steer toward what comes back.

use super::lift::ABOARD;
use super::navigator::{Ducked, low_height};
use super::{
    CollisionWorld, GridNavigator, Ledges, LiftEnd, Lifts, Liquid, MAX_GROUNDED_STEP, Navigator,
    Obstruction, PadLink, Passage, PathProgress, Planned, RouteSearch, Scope, SearchRequest, path,
};
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// Within this flat distance of a waypoint, about one online movement sample,
/// a follower may head straight for the one after it if that is walkable from
/// here, so a step never overshoots a corner and turns back.
const WAYPOINT_REACH: f32 = 3.5;
/// How near the walker stands to where they set out for a running jump.
const SET_OUT: f32 = 0.3;
/// A waypoint is reached within half a movement sample, so a route ends where
/// it was found to end without one step overshooting past it.
const FINAL_REACH: f32 = 1.5;
/// Following that shortens the remaining route by less than this...
const PROGRESS: f32 = 1.0;
/// ...over this much steering time has stalled, whatever stopped it: geometry
/// the search misjudged, a refused movement sample, or something in the way.
const STALL: Duration = Duration::from_secs(3);
/// The same for a swimmer hopping out at a bank. A hop up a high one doesn't
/// always carry, by where in the water's swell it starts: they try for up to
/// five seconds before one does, twice that is no luck any more. And for who
/// goes up a ladder: at a walk, one that hardly leans takes seconds a rung.
const HOPS: Duration = Duration::from_secs(10);
/// How much farther they have to get before another fresh search.
const RENEWED: f32 = 50.0;
/// The most steering time one call can add, so a pause or a long frame between
/// calls is never mistaken for a stall.
const MAX_TICK: Duration = Duration::from_millis(250);

/// How far a follower probes for a shut door or for room to turn:
/// about one online movement sample.
const STRIDE_PROBE: f32 = 4.0;
/// How near the way a door's collider must come to be the one in the way.
const DOOR_MARGIN: f32 = 2.0;
/// How many times its own length a drawbridge must leave the walker time for,
/// who may cross it at a slant or be held up on it.
const BRIDGE_SLACK: f32 = 2.0;
/// How much of one half's time down the other must have left as well for the
/// two to have come down together.
const IN_STEP: f32 = 0.9;
/// A step round an opened door rejoins the route at its first waypoint at
/// least this far from the feet, beyond the door's leaf.
const DETOUR_REJOIN: f32 = 8.0;
/// Expansions a search off the caller's thread makes between checks that its
/// route still wants it.
const BACKGROUND_CHUNK: usize = 500;

/// Each received door ID occupies one bit in the route's passage snapshot.
fn passage_bit(id: u8) -> (usize, u64) {
    (usize::from(id / 64), 1u64 << (id % 64))
}

/// Runs a route's searches away from the caller, so a long search never holds
/// up whoever steers the walker.
pub trait Background: Send + Sync {
    /// Runs `job` to completion somewhere other than the calling thread.
    fn spawn(&self, job: Box<dyn FnOnce() + Send>);
}

/// What a follower should do next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RouteStep {
    /// The search needs more ticks; stay put.
    Searching,
    /// Head for this feet position.
    Toward(Vec3),
    /// Within reach of the goal, or at the end of the nearest route found.
    Arrived,
    /// Nothing beyond the start is reachable.
    Unreachable,
    /// Following stopped making progress, and again after a fresh search from
    /// where the character stood.
    Stalled,
    /// The next leg passes through this closed door: open it, then ask again.
    OpenDoor(u8),
    /// The way on needs this lift at this end of its travel: stand still
    /// until it is there, calling it if it isn't on its way.
    Lift(LiftEnd),
    /// The way on is over this drawbridge, which would go up again before the
    /// walker is across: stand still until it has, to lower it afresh.
    Bridge(u8),
}

/// The fresh search a route may make, after a stall or a refused door: one for
/// each `RENEWED` of the way, or a long one would end at its second trouble.
#[derive(Clone, Copy, PartialEq)]
enum Replan {
    Ready,
    /// Made, by a walker who had this far to go.
    Spent(f32),
    /// A door was refused with the search already spent: the route is over.
    Stalled,
}

/// Where a search handed off spent its time, for diagnostics.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SearchTiming {
    /// Taking the world's snapshot, on the caller's thread.
    pub snapshot: Duration,
    /// Handing the search to the background runner, on the caller's thread.
    pub handoff: Duration,
    /// Waiting for a background thread to start it.
    pub queued: Duration,
    /// Searching and straightening, on the background thread.
    pub ran: Duration,
    /// Obstacles in the snapshot.
    pub obstacles: usize,
}

/// A finished search, straightened from where it began.
struct Finished {
    /// The waypoints to follow, each with what the way to it passes through;
    /// None when the search gives the route nothing to follow.
    legs: Option<Vec<(Vec3, Option<Passage>)>>,
    /// Whether the search reached its goal.
    found: bool,
    /// Expansions, and whether positions remained.
    searched: (usize, bool),
    /// What planned it.
    planned: Planned,
    /// For a search handed off, where its time went.
    timing: Option<SearchTiming>,
}

impl Finished {
    fn log_result(&self, feet: Vec3, detour: bool) {
        let (planner, fallback) = match &self.planned {
            Planned::Grid => ("grid", None),
            Planned::Mesh { fallback, .. } => ("mesh", fallback.as_ref()),
        };
        tracing::debug!(
            ?feet,
            detour,
            planner,
            ?fallback,
            found = self.found,
            steps = self.legs.as_ref().map(Vec::len),
            "Route search finished"
        );
    }

    /// Straightens what `search` found from `feet`; `partial` takes the nearest
    /// reached point when it found no way to the goal.
    fn new(
        search: &dyn RouteSearch,
        progress: PathProgress,
        world: &CollisionWorld,
        (feet, height): (Vec3, f32),
        partial: bool,
    ) -> Self {
        let found = matches!(progress, PathProgress::Found(_));
        let path = match progress {
            PathProgress::Found(path) => Some(path),
            _ if partial => search.closest(),
            _ => None,
        };
        let legs = path.map(|path| straightened(world, (feet, height), &path, &search.passages()));
        let finished = Self {
            legs,
            found,
            searched: search.searched(),
            planned: search.planned(),
            timing: None,
        };
        finished.log_result(feet, !partial);
        finished
    }
}

/// The waypoints of `path` a walk from `feet` needs, each with what the way
/// to it passes through. A pad's step, and each one by a lift, stays whole:
/// the stretches before and after it are straightened apart, so no corner is
/// cut past it.
fn straightened(
    world: &CollisionWorld,
    (mut feet, height): (Vec3, f32),
    path: &[Vec3],
    passages: &[Option<Passage>],
) -> Vec<(Vec3, Option<Passage>)> {
    let passage = |index: usize| passages.get(index).copied().flatten();
    let mut legs = Vec::new();
    let mut from = 0;
    while from < path.len() {
        let whole = (from..path.len()).find(|&index| passage(index).is_some_and(Passage::whole));
        let to = whole.unwrap_or(path.len());
        legs.extend(
            path::straightened(world, feet, &path[from..to], height)
                .into_iter()
                .map(|index| (path[from + index], passage(from + index))),
        );
        let Some(whole) = whole else { break };
        legs.push((path[whole], passage(whole)));
        feet = path[whole];
        from = whole + 1;
    }
    legs
}

/// A search started off the caller's thread, and the slot it reports into.
struct Running {
    result: Arc<Mutex<Option<Finished>>>,
    cancel: Arc<AtomicBool>,
    /// The caller's share of the handoff: snapshot, handoff and obstacles.
    timing: SearchTiming,
}

impl Running {
    /// Hands `search` and a snapshot of `world` to `background`.
    fn spawn(
        background: &dyn Background,
        mut search: Box<dyn RouteSearch>,
        world: &CollisionWorld,
        feet: (Vec3, f32),
        partial: bool,
    ) -> Self {
        let taken = Instant::now();
        let world = world.clone();
        let mut timing = SearchTiming {
            snapshot: taken.elapsed(),
            obstacles: world.obstacle_count(),
            ..SearchTiming::default()
        };
        let result: Arc<Mutex<Option<Finished>>> = Arc::default();
        let cancel = Arc::new(AtomicBool::new(false));
        let (slot, stop) = (Arc::clone(&result), Arc::clone(&cancel));
        let spawned = Instant::now();
        background.spawn(Box::new(move || {
            let began = Instant::now();
            let progress = loop {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                match search.advance(&world, BACKGROUND_CHUNK) {
                    PathProgress::Searching => (),
                    done => break done,
                }
            };
            let mut finished = Finished::new(&*search, progress, &world, feet, partial);
            finished.timing = Some(SearchTiming {
                queued: began.duration_since(spawned),
                ran: began.elapsed(),
                ..SearchTiming::default()
            });
            *crate::locks::lock(&slot) = Some(finished);
        }));
        timing.handoff = spawned.elapsed();
        Self {
            result,
            cancel,
            timing,
        }
    }

    /// The search's result once it has one. A job that ended without one
    /// (it panicked) reports nothing found.
    fn poll(&self) -> Option<Finished> {
        self.poll_with(|| crate::locks::lock(&self.result).take())
    }

    fn poll_with(&self, take: impl FnOnce() -> Option<Finished>) -> Option<Finished> {
        // Only the worker and this route own the slot. Check for a lost
        // worker before reading it: after an empty read the worker could
        // publish a path and exit before we checked. If it was still alive,
        // leave an empty poll pending and collect the path next time.
        let worker_gone = Arc::strong_count(&self.result) == 1;
        let Some(mut finished) = take() else {
            return worker_gone.then_some(Finished {
                legs: None,
                found: false,
                searched: (0, false),
                planned: Planned::Grid,
                timing: None,
            });
        };
        finished.timing = finished.timing.map(|ran| SearchTiming {
            queued: ran.queued,
            ran: ran.ran,
            ..self.timing
        });
        Some(finished)
    }
}

impl Drop for Running {
    /// A search its route no longer wants stops at its next check.
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// A search not started yet, then in progress: run a budget at a time by the
/// caller, or handed off.
enum Job {
    Queued(Box<SearchRequest>),
    Inline(Box<dyn RouteSearch>),
    Running(Running),
}

/// A route's search under way.
struct Search {
    job: Job,
    /// For a step round an opened door, how many of the waypoints ahead its
    /// path replaces; None for a search of the whole way.
    replaces: Option<usize>,
}

impl Search {
    fn new(request: SearchRequest, replaces: Option<usize>) -> Self {
        Self {
            job: Job::Queued(Box::new(request)),
            replaces,
        }
    }

    /// Starts the search through `navigator` on its first call, then advances
    /// it by `budget` positions, or hands it to `background` with a snapshot of
    /// `world`; the finished search, or the search still under way.
    fn poll(
        self,
        world: &CollisionWorld,
        door_geometry: &mut [u64; 4],
        feet: (Vec3, f32),
        budget: usize,
        (navigator, background): (&dyn Navigator, Option<&dyn Background>),
    ) -> Result<(Finished, Option<usize>), Self> {
        let Self { job, replaces } = self;
        let partial = replaces.is_none();
        let mut search = match job {
            Job::Queued(request) => {
                if replaces.is_none() {
                    // Record the same world the whole-route search starts on.
                    // A local detour replaces only part of that route.
                    *door_geometry = [0; 4];
                    for id in world
                        .door_collider_ids()
                        .filter(|id| request.doors.contains(id))
                    {
                        let (index, bit) = passage_bit(id);
                        door_geometry[index] |= bit;
                    }
                }
                tracing::debug!(
                    start = ?request.start,
                    goal = ?request.goal,
                    down = request.ledges.down,
                    up = request.ledges.up,
                    ladders = request.ledges.ladders,
                    leap = request.ledges.leap.is_some(),
                    body = request.body.is_some(),
                    detour = replaces.is_some(),
                    "Route search started"
                );
                navigator.search(*request)
            }
            Job::Inline(search) => search,
            Job::Running(running) => {
                return match running.poll() {
                    Some(finished) => Ok((finished, replaces)),
                    None => Err(Self {
                        job: Job::Running(running),
                        replaces,
                    }),
                };
            }
        };
        if let Some(background) = background {
            return Err(Self {
                job: Job::Running(Running::spawn(background, search, world, feet, partial)),
                replaces,
            });
        }
        match search.advance(world, budget) {
            PathProgress::Searching => Err(Self {
                job: Job::Inline(search),
                replaces,
            }),
            done => Ok((
                Finished::new(&*search, done, world, feet, partial),
                replaces,
            )),
        }
    }
}

/// An incremental search, then the waypoints still ahead.
pub struct Route {
    search: Option<Search>,
    leaf_exit: Option<super::LeafExit>,
    /// Where the route's searches come from.
    navigator: Box<dyn Navigator>,
    waypoints: VecDeque<Vec3>,
    /// For each waypoint, what the leg to it passes through.
    crossings: VecDeque<Option<Passage>>,
    /// Waypoints reached since the last search finished.
    reached: usize,
    /// Closed doors the route may pass by opening them.
    doors: Vec<u8>,
    /// Teleporter pads the route may take.
    pads: Arc<[PadLink]>,
    /// Rides on lifts the route may take.
    lifts: Arc<Lifts>,
    /// The one of them the walker waits for, because it stands in the way.
    in_way: Option<LiftEnd>,
    /// The drawbridges that don't stay down; see [`Route::bridges_rising`].
    rising: Vec<(u8, f32)>,
    /// The walker's own body and the doors shut now; see [`Route::walks_as`].
    walker: Option<(super::BodySphere, Vec<u8>)>,
    /// The drawbridge last asked for, whose time down starts with the answer.
    lowered: Option<u8>,
    /// Passage colliders included in the whole route or its latest refresh.
    door_geometry: [u64; 4],
    /// The doors that did not open, each with its collider as last seen: a
    /// wall for the rest of the route, also where the world has unloaded it.
    refused_doors: Vec<(u8, Option<Obstruction>)>,
    /// Where searches run when not a budget at a time in [`Route::next`].
    background: Option<Arc<dyn Background>>,
    /// Whether the last search of the whole way reached nothing beyond the start.
    unreachable: bool,
    /// Whether the last finished search was a step round a door, and whether
    /// it found one; None after a search of the whole way.
    detoured: Option<bool>,
    reach: f32,
    goal_height: Option<f32>,
    /// How near the goal the route is done; None when it leads on to the goal
    /// itself, for its caller to stop.
    done_within: Option<f32>,
    height: f32,
    partial: bool,
    /// Steering time so far, counted only while heading somewhere.
    steering: Duration,
    last_call: Option<Duration>,
    /// The shortest remaining route distance so far, and the steering time when
    /// it last shrank by a whole `PROGRESS`.
    best: Option<(f32, Duration)>,
    /// Whether the fresh search a route may make has been spent, and
    /// whether a refused door came after that.
    replan: Replan,
    /// How far off or up a ledge the route may go; see
    /// [`SearchRequest::ledges`].
    ledges: Ledges,
    /// The walker was held back from a ledge, and the way is searched afresh
    /// from where they stand; see [`Route::shun_ledge`].
    shuns: bool,
    /// How far the route may go with the head under water; see
    /// [`SearchRequest::swims`].
    swims: Option<f32>,
    /// What the walker is ducked; see [`SearchRequest::ducks`].
    ducks: Option<Ducked>,
    /// The last waypoint reached, where it ended a stretch of water.
    swum: Option<Vec3>,
    /// The last waypoint reached, where the way jumps a gap from it.
    brink: Option<Vec3>,
    /// The last place passed, if they passed it falling, from anywhere over it.
    passed: Option<Vec3>,
    /// The last finished search's expansions, and whether positions remained.
    searched: Option<(usize, bool)>,
    /// What planned the last finished search.
    planned: Option<Planned>,
    /// How long the last finished search handed off waited to start, and ran.
    timing: Option<SearchTiming>,
    /// Where the walker stood before it last moved, and where it stands now
    /// as last seen: the last sample's path, which can pass a waypoint it
    /// ends beyond.
    path: Option<(Vec3, Vec3)>,
    /// When that last changed, by the caller's clock.
    moved: Duration,
}

impl Route {
    /// Starts a search from `feet` to within `reach` of `goal` for a character of
    /// the given collision height.
    #[must_use]
    pub fn new(feet: Vec3, goal: Vec3, reach: f32, height: f32) -> Self {
        Self {
            search: Some(Search::new(
                SearchRequest {
                    start: feet,
                    goal,
                    reach,
                    height,
                    doors: Vec::new(),
                    pads: Arc::default(),
                    lifts: Arc::default(),
                    ledges: Ledges::default(),
                    swims: None,
                    ducks: None,
                    body: None,
                    scope: Scope::Whole,
                    goal_height: None,
                },
                None,
            )),
            leaf_exit: None,
            navigator: Box::new(GridNavigator),
            ledges: Ledges::default(),
            shuns: false,
            swims: None,
            ducks: None,
            swum: None,
            brink: None,
            passed: None,
            waypoints: VecDeque::new(),
            crossings: VecDeque::new(),
            doors: Vec::new(),
            pads: Arc::default(),
            lifts: Arc::default(),
            in_way: None,
            door_geometry: [0; 4],
            rising: Vec::new(),
            walker: None,
            lowered: None,
            refused_doors: Vec::new(),
            background: None,
            unreachable: false,
            detoured: None,
            reach,
            height,
            goal_height: None,
            done_within: Some(reach),
            partial: false,
            steering: Duration::ZERO,
            last_call: None,
            best: None,
            replan: Replan::Ready,
            searched: None,
            planned: None,
            timing: None,
            reached: 0,
            path: None,
            moved: Duration::ZERO,
        }
    }

    /// Lets the route go off ledges and up them as far as `ledges`, for
    /// sessions that simulate falls and climbs.
    #[must_use]
    pub fn with_ledges(mut self, ledges: Ledges) -> Self {
        self.ledges = ledges;
        self.restart(|request| request.ledges = ledges);
        self
    }

    /// Lets the route swim where no dry way leads there, with the head under
    /// water for as far as `breath` in one go. The walker holds the height
    /// [`Route::stroke`] says.
    #[must_use]
    pub fn with_swimming(mut self, breath: f32) -> Self {
        self.swims = Some(breath);
        self.restart(|request| request.swims = Some(breath));
        self
    }

    /// Lets the route lead under what the walker can pass only ducked, for one
    /// who ducks there and stands up again.
    #[must_use]
    pub fn with_ducking(mut self, ducks: Option<Ducked>) -> Self {
        self.ducks = ducks;
        self.restart(|request| request.ducks = ducks);
        self
    }

    /// The height the walker passes under things at.
    fn low_height(&self) -> f32 {
        low_height(self.height, self.ducks)
    }

    /// Lets the route pass these closed doors, for a follower that opens each
    /// one as [`RouteStep::OpenDoor`] asks.
    #[must_use]
    pub fn with_doors(mut self, doors: Vec<u8>) -> Self {
        self.restart(|request| request.doors.clone_from(&doors));
        self.doors = doors;
        self
    }

    /// Lets the route take these teleporter pads. The route leads the walker
    /// onto a pad and holds there; the one it moves starts a new route from
    /// where they really arrive.
    #[must_use]
    pub fn with_pads(mut self, pads: Arc<[PadLink]>) -> Self {
        self.restart(|request| request.pads = Arc::clone(&pads));
        self.pads = pads;
        self
    }

    /// Lets the route ride these lifts, for a follower that calls one as
    /// [`RouteStep::Lift`] asks.
    #[must_use]
    pub fn with_lifts(mut self, lifts: Arc<Lifts>) -> Self {
        self.restart(|request| request.lifts = Arc::clone(&lifts));
        self.lifts = lifts;
        self
    }

    /// A coordinate or authored exit must reach its floor, rather than using
    /// the legacy tolerance for a spawn's approximate reported height.
    #[must_use]
    pub fn with_exact_height(mut self) -> Self {
        let height = Some(self.reach.clamp(0.0, MAX_GROUNDED_STEP));
        self.restart(|request| request.goal_height = height);
        self.goal_height = height;
        self
    }

    /// Leads the walker on to the goal itself, whatever the route's reach, for
    /// a caller that stops them where they need not go farther. The route then
    /// ends only short of its goal: at the end of a partial one, or stalled.
    #[must_use]
    pub const fn with_walk_to_goal(mut self) -> Self {
        self.done_within = None;
        self
    }

    /// Runs the route's searches through `background`, each on a snapshot of
    /// the world as it stood when the search began, so a long one never holds
    /// up [`Route::next`]; the route reports [`RouteStep::Searching`] until
    /// the result arrives.
    #[must_use]
    pub fn with_background(mut self, background: Arc<dyn Background>) -> Self {
        self.background = Some(background);
        self
    }

    /// Plans the route's searches through `navigator` instead of the grid.
    #[must_use]
    pub fn with_navigator(mut self, navigator: Box<dyn Navigator>) -> Self {
        self.navigator = navigator;
        self
    }

    /// Reconfigures a search that has not started yet.
    fn restart(&mut self, change: impl FnOnce(&mut SearchRequest)) {
        if let Some(Search {
            job: Job::Queued(request),
            ..
        }) = &mut self.search
        {
            change(request);
        }
    }

    /// Says which lifts leave where they stand by themselves now, each with
    /// the end it goes to. The route is planned as if they had gone, and the
    /// walker waits for one that stands in the way.
    pub fn lifts_leaving(&mut self, leaving: Vec<LiftEnd>) {
        if self.lifts.leaving() != leaving {
            Arc::make_mut(&mut self.lifts).set_leaving(leaving);
            let lifts = Arc::clone(&self.lifts);
            self.restart(|request| request.lifts = lifts);
        }
    }

    /// Says which drawbridges are up or go up by themselves, each with how far
    /// the walker can go before that: 0 for one that is not down. The walker
    /// sets out over one only with time to get across all its halves.
    pub fn bridges_rising(&mut self, rising: Vec<(u8, f32)>) {
        self.rising = rising;
    }

    /// Says how wide the walker is, where that is known, and which doors stand
    /// shut. The way is found for a body narrower than most, so beside a leaf
    /// that stands open there can be too little room for theirs until the
    /// other leaf is opened as well.
    pub fn walks_as(&mut self, body: Option<super::BodySphere>, shut: Vec<u8>) {
        self.walker = body.map(|body| (body, shut));
    }

    /// Automatic posture recovery is waiting for its observed Duck. It is
    /// not steering time and must not spend the route's stalled replan.
    pub fn pause_steering(&mut self, now: Duration) {
        self.last_call = Some(now);
    }

    /// Follow and search with the observed movement posture's collision
    /// height. Existing waypoints stay usable; a running search for a stale
    /// height is replaced without spending the unrelated stall recovery.
    pub fn movement_height(&mut self, height: f32, feet: Vec3, goal: Vec3) {
        if (self.height - height).abs() > f32::EPSILON {
            self.height = height;
            if self.search.is_some() {
                self.replan(feet, goal);
            }
        }
    }

    /// Include newly visible, usable passage geometry in an in-flight mesh
    /// or grid plan. Receding doors and hinge motion cannot add an obstruction.
    /// An existing door refusal and the route's stall budget survive the search.
    pub fn refresh_passages(
        &mut self,
        world: &CollisionWorld,
        feet: Vec3,
        goal: Vec3,
        eligible: impl Fn(u8) -> bool,
    ) {
        if self.replan == Replan::Stalled {
            return;
        }
        let mut loaded = [0; 4];
        let mut added = Vec::new();
        for id in world.door_collider_ids() {
            let (index, bit) = passage_bit(id);
            if self.door_geometry[index] & bit != 0 {
                loaded[index] |= bit;
            } else if !self.has_refused(id) && eligible(id) {
                loaded[index] |= bit;
                added.push(id);
                if !self.doors.contains(&id) {
                    self.doors.push(id);
                }
            }
        }
        if !added.is_empty() {
            self.door_geometry = loaded;
            if let Some(Search {
                job: Job::Queued(request),
                replaces: None,
            }) = &mut self.search
            {
                request.doors.clone_from(&self.doors);
            } else if self.search.is_some()
                || self.unreachable
                || self.partial && added.iter().any(|&door| world.is_bridge(door))
                || self.passes_new_doors(world, &added, feet, goal)
            {
                self.replan(feet, goal);
            }
        }
    }

    /// A completed route only needs a new search if a newly loaded door can
    /// obstruct one of its remaining legs, including the final approach of one
    /// that gets to its goal. Nor does a door open a way that wasn't there
    /// before it, unless it is a drawbridge.
    fn passes_new_doors(
        &self,
        world: &CollisionWorld,
        doors: &[u8],
        mut from: Vec3,
        goal: Vec3,
    ) -> bool {
        let legs = self.waypoints.iter().copied().zip(self.crossings.iter());
        let last = (!self.partial).then_some((goal, &None));
        for (to, passage) in legs.chain(last) {
            if passage.is_some_and(Passage::whole) {
                from = to;
                continue;
            }
            let low = from.min(to);
            let high = from.max(to) + Vec3::Y * self.height;
            if world.door_between(doors, low, high, DOOR_MARGIN).is_some() {
                return true;
            }
            from = to;
        }
        false
    }

    /// A door the follower could not open: it is a wall from now on, and the
    /// route searches again from `feet`. Each door can be refused once, so this
    /// spends none of a stall's one replan.
    pub fn refused(&mut self, door: u8, feet: Vec3, goal: Vec3) {
        self.doors.retain(|open| *open != door);
        if self.has_refused(door) {
            self.replan = Replan::Stalled;
        } else {
            self.refused_doors.push((door, None));
            self.replan(feet, goal);
        }
    }

    /// Whether a door on the way was [refused](Self::refused).
    #[must_use]
    pub fn met_shut_door(&self) -> bool {
        !self.refused_doors.is_empty()
    }

    fn has_refused(&self, door: u8) -> bool {
        self.refused_doors.iter().any(|(id, _)| *id == door)
    }

    /// The world with the refused doors it has unloaded put back, or None
    /// where it has them all. Without them a way planned from afar would lead
    /// through the same shut door again.
    fn with_refused(&mut self, world: &CollisionWorld) -> Option<CollisionWorld> {
        let mut unloaded = Vec::new();
        for (door, seen) in &mut self.refused_doors {
            match world.obstacles.iter().find(|(id, ..)| *id == Some(*door)) {
                Some(stands) => *seen = Some(stands.clone()),
                None => unloaded.extend(seen.clone()),
            }
        }
        (!unloaded.is_empty()).then(|| {
            let obstacles = world.obstacles.iter().cloned().chain(unloaded);
            CollisionWorld {
                obstacles: obstacles.collect(),
                ..world.clone()
            }
        })
    }

    /// A lift the follower could not bring: the route takes it no more, and
    /// searches again as for a [refused](Self::refused) door.
    pub fn refused_lift(&mut self, id: u8, feet: Vec3, goal: Vec3) {
        Arc::make_mut(&mut self.lifts).refuse(id);
        if self.spend_replan(self.left(feet, goal)) {
            self.replan(feet, goal);
        } else {
            self.replan = Replan::Stalled;
        }
    }

    /// The ledge ahead was as deep as the walker takes, but where they come down
    /// off it lies deeper, on ground that slopes: the route takes none as deep
    /// from now on, and searches again. Each time it goes less deep, so this
    /// spends none of a stall's one replan. False where no ledge is ahead that
    /// another search would leave out.
    pub fn shun_ledge(&mut self) -> bool {
        let Some((_, feet)) = self.path else {
            return false;
        };
        let near = |at: &Vec3| flat(*at - feet) <= DETOUR_REJOIN;
        let mut from = feet;
        let mut depth = 0.0;
        // Who came over the brink counts as down there already, and may stand on
        // its edge again.
        let under = self.passed.filter(|at| near(at));
        for to in under.into_iter().chain(self.waypoints.iter().copied()) {
            let (leg, down) = (from, from.y - to.y);
            from = to;
            // Steeper than any floor they walk on; the grid takes a wall that
            // leans in several such steps.
            if down > flat(to - leg).max(MAX_GROUNDED_STEP) && (depth > 0.0 || near(&leg)) {
                depth += down;
            } else if depth > 0.0 {
                break;
            }
        }
        // A search that went down deeper than it may would do so again.
        if depth == 0.0 || depth > self.ledges.down + MAX_GROUNDED_STEP {
            return false;
        }
        // They may have stood a little over the brink.
        let less = depth.min(self.ledges.down) - MAX_GROUNDED_STEP;
        self.shuns = less > MAX_GROUNDED_STEP;
        if self.shuns {
            self.ledges.down = less;
        }
        self.shuns
    }

    /// Takes the fresh search with `left` to go; false when it was already spent
    /// and they got no farther since.
    fn spend_replan(&mut self, left: f32) -> bool {
        let ready = match self.replan {
            Replan::Ready => true,
            Replan::Spent(at) => left <= at - RENEWED,
            Replan::Stalled => false,
        };
        if ready {
            self.replan = Replan::Spent(left);
        }
        ready
    }

    /// A door the follower opened stands in the way as drawn: searches from
    /// `feet`, with that open leaf treated as a solid obstacle, for a
    /// short way round to a waypoint beyond it, keeping the rest of the route,
    /// as a player steps round a door that swung toward them. Outside the
    /// stall's one replan. If no short way round exists the route is left as
    /// it was, so the same door is asked for again.
    pub fn reroute(&mut self, world: &CollisionWorld, feet: Vec3, goal: Vec3, opened: u8) {
        let leaf_exit = world.obstacles.iter().find_map(|(id, mesh, solid)| {
            if *id != Some(opened) || !solid.wall {
                return None;
            }
            let exit = super::LeafExit {
                id: opened,
                origin: feet,
                mesh: Arc::clone(mesh),
            };
            exit.overlaps(world, feet, self.height).then_some(exit)
        });
        let Some(last) = self.waypoints.len().checked_sub(1) else {
            self.replan(feet, goal);
            if leaf_exit.is_some() {
                self.leaf_exit = leaf_exit;
                self.restart(|request| request.doors.retain(|id| *id != opened));
            }
            return;
        };
        self.leaf_exit = leaf_exit;
        let rejoin = self
            .waypoints
            .iter()
            .position(|waypoint| flat(*waypoint - feet) >= DETOUR_REJOIN)
            .unwrap_or(last)
            .min(
                self.next_whole()
                    .map_or(last, |next| next.saturating_sub(1)),
            );
        let request = SearchRequest {
            start: feet,
            goal: self.waypoints[rejoin],
            reach: FINAL_REACH,
            height: self.height,
            doors: self
                .doors
                .iter()
                .copied()
                .filter(|id| *id != opened)
                .collect(),
            pads: Arc::default(),
            lifts: Arc::default(),
            ledges: self.ledges,
            swims: None,
            ducks: self.ducks,
            // The leaf may leave less room beside it than a wide body needs.
            body: self.walker.as_ref().map(|(body, _)| *body),
            scope: Scope::Local,
            goal_height: None,
        };
        self.search = Some(Search::new(request, Some(rejoin + 1)));
        self.best = None;
    }

    fn replan(&mut self, feet: Vec3, goal: Vec3) {
        self.leaf_exit = None;
        // Where the walker stood still, the way may have been too narrow.
        let body = self
            .walker
            .as_ref()
            .filter(|_| matches!(self.replan, Replan::Spent(_)));
        let body = body.map(|(body, _)| *body);
        let request = SearchRequest {
            start: feet,
            goal,
            reach: self.reach,
            height: self.height,
            doors: self.doors.clone(),
            pads: Arc::clone(&self.pads),
            lifts: Arc::clone(&self.lifts),
            ledges: self.ledges,
            swims: self.swims,
            ducks: self.ducks,
            body,
            scope: Scope::Whole,
            goal_height: self.goal_height,
        };
        self.search = Some(Search::new(request, None));
        self.waypoints.clear();
        self.crossings.clear();
        self.reached = 0;
        self.swum = None;
        self.unreachable = false;
        self.partial = false;
        self.best = None;
    }

    /// Whether the search is still running.
    #[must_use]
    pub const fn is_searching(&self) -> bool {
        self.search.is_some()
    }

    /// Whether no full path existed and the route ends at the nearest reachable point.
    #[must_use]
    pub const fn partial(&self) -> bool {
        self.partial
    }

    /// The last finished search's expansions and whether positions remained
    /// unexpanded, for diagnostics; None until a search finishes.
    #[must_use]
    pub const fn searched(&self) -> Option<(usize, bool)> {
        self.searched
    }

    /// What planned the last finished search, for diagnostics; None until a
    /// search finishes.
    #[must_use]
    pub const fn planned(&self) -> Option<&Planned> {
        self.planned.as_ref()
    }

    /// Where the last finished search handed off spent its time; None for a
    /// search run in [`Route::next`].
    #[must_use]
    pub const fn search_timing(&self) -> Option<SearchTiming> {
        self.timing
    }

    /// How near the goal the route counts as arrived.
    #[must_use]
    pub const fn reach(&self) -> f32 {
        self.reach
    }

    /// The collision height the route was searched for.
    #[must_use]
    pub const fn height(&self) -> f32 {
        self.height
    }

    /// Whether the last finished search was a step round an opened door, and
    /// whether it found a way; None when it searched the whole way.
    #[must_use]
    pub const fn detoured(&self) -> Option<bool> {
        self.detoured
    }

    /// Where the waypoints still ahead end.
    #[must_use]
    pub fn end(&self) -> Option<Vec3> {
        self.waypoints.back().copied()
    }

    /// Waypoints still ahead.
    #[must_use]
    pub fn remaining(&self) -> usize {
        self.waypoints.len()
    }

    /// The waypoints still ahead, the next one first: empty while the first
    /// search runs.
    pub fn points_ahead(&self) -> impl DoubleEndedIterator<Item = Vec3> + '_ {
        self.waypoints.iter().copied()
    }

    /// Waypoints reached since the last search finished, so the one a
    /// follower heads for is this index in that search's waypoints.
    #[must_use]
    pub const fn waypoints_reached(&self) -> usize {
        self.reached
    }

    /// Flat distance still to cover from `feet`: the measure a stall is
    /// judged by.
    #[must_use]
    pub fn distance_left(&self, feet: Vec3, goal: Vec3) -> f32 {
        self.left(feet, goal)
    }

    /// Advances the search by up to `budget` positions, then says where to head
    /// from `feet`. `goal` is the target's current position; the route ends as
    /// soon as it is within reach, even before the last waypoint. `now` is any
    /// monotonic clock. Following that stops shortening the remaining route
    /// searches again from where the character stands, but only once until they
    /// get well on, and otherwise reports [`RouteStep::Stalled`].
    pub fn next(
        &mut self,
        world: &CollisionWorld,
        feet: Vec3,
        goal: Vec3,
        budget: usize,
        now: Duration,
    ) -> RouteStep {
        self.next_with(world, (feet, false), goal, budget, now)
    }

    /// [`Route::next`] for a walker that says whether it is falling. Off the
    /// ground, the next waypoint counts as passed once the feet are within
    /// about a sample of it across and not above them by more than a riser: the
    /// fall brings the height, so the walker heads on to the one after it
    /// instead of turning back under the ledge it dropped from.
    pub fn next_with(
        &mut self,
        world: &CollisionWorld,
        (feet, falling): (Vec3, bool),
        goal: Vec3,
        budget: usize,
        now: Duration,
    ) -> RouteStep {
        let tick = self.last_call.map_or(Duration::ZERO, |last| {
            now.saturating_sub(last).min(MAX_TICK)
        });
        self.last_call = Some(now);
        if self.replan == Replan::Stalled {
            return RouteStep::Stalled;
        }
        if std::mem::take(&mut self.shuns) {
            self.replan(feet, goal);
        }
        let refused_world = self.with_refused(world);
        let world = refused_world.as_ref().unwrap_or(world);
        let exit_world = self.leaf_exit.as_ref().and_then(|exit| {
            if falling || !exit.near(feet) || !exit.overlaps(world, feet, self.height) {
                return None;
            }
            Some(CollisionWorld {
                route_exit: Some(exit.clone()),
                ..world.clone()
            })
        });
        if exit_world.is_none() {
            self.leaf_exit = None;
        }
        let world = exit_world.as_ref().unwrap_or(world);
        let step = self.steer(world, (feet, falling), goal, budget);
        let RouteStep::Toward(toward) = step else {
            return step;
        };
        if !falling && self.in_way.is_none() {
            self.in_way = self.lift_underfoot(world, feet, toward);
        }
        if self.in_way.is_some() {
            self.in_way = self.lift_in_way(world, feet, toward);
            if let Some(end) = self.in_way {
                return RouteStep::Lift(end);
            }
            // The wait was no lack of progress.
            self.best = None;
        }
        if !falling && let Some(door) = self.door_beyond(world, feet, toward) {
            return RouteStep::OpenDoor(door);
        }
        self.steering += tick;
        let left = self.left(feet, goal);
        match self.best {
            Some((best, since)) if left > best - PROGRESS => {
                let climbs = self.crossings.front() == Some(&Some(Passage::Ladder));
                let patience = if climbs || self.hops_out(world, feet, toward) {
                    HOPS
                } else {
                    STALL
                };
                if self.steering.saturating_sub(since) < patience {
                    step
                } else if !falling && let Some(end) = self.lift_in_way(world, feet, toward) {
                    self.in_way = Some(end);
                    RouteStep::Lift(end)
                } else if self.spend_replan(left) {
                    // An edge their stride didn't take them onto: the new way
                    // takes none as high.
                    match (self.crossings.front(), self.waypoints.front()) {
                        (Some(Some(Passage::Climb)), Some(edge)) => {
                            self.ledges.up = (edge.y - feet.y - MAX_GROUNDED_STEP / 4.0).max(0.0);
                        }
                        (Some(Some(Passage::Ladder)), _) => self.ledges.ladders = false,
                        // A jump they didn't get to. Who missed tries once more,
                        // if a way leads back to one.
                        (Some(Some(Passage::Leap)), _) if !self.missed(feet) => {
                            self.ledges.leap = None;
                        }
                        _ => (),
                    }
                    self.replan(feet, goal);
                    RouteStep::Searching
                } else {
                    RouteStep::Stalled
                }
            }
            _ => {
                self.best = Some((left, self.steering));
                step
            }
        }
    }

    /// How steeply a swimmer at `feet` looks up or down for the stretch of
    /// water they are on, in radians; None on foot. A stroke rises by the sine
    /// of the look at about twice the speed it goes across. Toward ground over
    /// the water it keeps going across, since the hop out is made at a bank,
    /// and it doesn't rise at all while something is over them: pressed up
    /// under a pier and against the bank at once, they would hang there.
    #[must_use]
    pub fn stroke(&self, world: &CollisionWorld, feet: Vec3, goal: Vec3) -> Option<f32> {
        const RISE: f32 = 2.0;
        /// The look at a bank, in radians.
        const BANK: f32 = 0.4;
        // Nearer than this the way across no longer says how steep it is.
        const NEAR: f32 = 1.0;
        let to = match (self.waypoints.front(), self.crossings.front()) {
            (Some(to), Some(Some(Passage::Swim))) => *to,
            (None, _) if self.swum.is_some() => goal,
            _ => return None,
        };
        let steep = (to.y - feet.y) / flat(to - feet).max(NEAR);
        let look = (steep / RISE).clamp(-1.0, 1.0).asin();
        Some(if world.in_swimmable_water(to, self.height) {
            look
        } else if self.covered(world, feet, to) {
            look.min(0.0)
        } else {
            look.min(BANK)
        })
    }

    /// Whether something over a swimmer at `feet` keeps them from coming up
    /// as high as `bank`, to climb out where they are.
    fn covered(&self, world: &CollisionWorld, feet: Vec3, bank: Vec3) -> bool {
        let up = Vec3::Y * (bank.y - feet.y).max(0.0);
        up != Vec3::ZERO
            && world
                .swim_sweep(feet, up, self.height)
                .is_none_or(|(_, hit)| hit.is_some())
    }

    /// Whether the walker is on their way up onto an edge, or up a ladder.
    #[must_use]
    pub fn climbing(&self) -> bool {
        matches!(
            self.crossings.front(),
            Some(Some(Passage::Climb | Passage::Ladder))
        )
    }

    /// Where on the far side of a gap the walker is to come down, once they
    /// stand where they press for a running jump over it.
    #[must_use]
    pub fn leaps(&self) -> Option<Vec3> {
        let over = self.crossings.front() == Some(&Some(Passage::Leap));
        self.waypoints.front().copied().filter(|_| over)
    }

    /// Whether a walker who was to jump a gap is no longer where they set out.
    fn missed(&self, feet: Vec3) -> bool {
        self.brink.is_some_and(|brink| {
            flat(feet - brink) > STRIDE_PROBE || (feet.y - brink.y).abs() > MAX_GROUNDED_STEP
        })
    }

    /// Which waypoint ahead is the next one a pad or a lift leads to, if the
    /// route takes one.
    fn next_whole(&self) -> Option<usize> {
        self.crossings
            .iter()
            .position(|passage| passage.is_some_and(Passage::whole))
    }

    /// Flat distance still to cover along the waypoints, then on to the goal
    /// unless the route ends short of it. A pad's own step is no distance,
    /// nor is a ride; and the place on a lift to step off from is passed by
    /// wherever the way off holds sooner.
    fn left(&self, feet: Vec3, goal: Vec3) -> f32 {
        let (mut total, mut at) = (0.0, feet);
        let skipped = usize::from(self.stepping_off().is_some());
        let ahead = self.waypoints.iter().zip(&self.crossings).skip(skipped);
        for (waypoint, passage) in ahead {
            if matches!(passage, Some(Passage::Swim | Passage::Ladder)) {
                total += waypoint.distance(at);
            } else if !passage.is_some_and(Passage::carries) {
                total += flat(*waypoint - at);
            }
            at = *waypoint;
        }
        if self.partial {
            total
        } else {
            total + flat(goal - at)
        }
    }

    /// Whether a walker at `feet` is where the route was to bring them.
    fn done(&self, feet: Vec3, goal: Vec3) -> bool {
        let height = (feet.y - goal.y).abs();
        self.done_within
            .is_some_and(|reach| super::path::within_reach(feet, goal, reach))
            && self.goal_height.is_none_or(|most| height <= most)
    }

    fn steer(
        &mut self,
        world: &CollisionWorld,
        (feet, falling): (Vec3, bool),
        goal: Vec3,
        budget: usize,
    ) -> RouteStep {
        if self.done(feet, goal) {
            return RouteStep::Arrived;
        }
        if let Some(search) = self.search.take() {
            let planners = (&*self.navigator, self.background.as_deref());
            // All but one that holds the walker, which the search takes them
            // off first.
            let under = world.ground_door(feet, ABOARD, ABOARD);
            let gone = self.lifts.gone(world, under);
            let (finished, replaces) = match search.poll(
                gone.as_ref().unwrap_or(world),
                &mut self.door_geometry,
                (feet, self.height),
                budget,
                planners,
            ) {
                Ok(done) => done,
                Err(search) => {
                    self.search = Some(search);
                    return RouteStep::Searching;
                }
            };
            self.searched = Some(finished.searched);
            self.planned = Some(finished.planned);
            self.timing = finished.timing;
            match (replaces, finished.legs) {
                (None, None) => {
                    self.detoured = None;
                    self.unreachable = true;
                }
                (None, Some(legs)) => {
                    self.detoured = None;
                    self.partial = !finished.found;
                    // With every way tried, the one place left to go is the
                    // door that did not open.
                    let (_, untried) = finished.searched;
                    self.unreachable = self.partial && !untried && self.met_shut_door();
                    (self.waypoints, self.crossings) = legs.into_iter().unzip();
                    self.reached = 0;
                }
                (Some(spliced), legs) => {
                    self.detoured = Some(finished.found);
                    // No short way round: the route stays, and asks for the door again.
                    if let Some(legs) = legs {
                        self.waypoints.drain(..spliced.min(self.waypoints.len()));
                        self.crossings.drain(..spliced.min(self.crossings.len()));
                        for (waypoint, passage) in legs.into_iter().rev() {
                            self.waypoints.push_front(waypoint);
                            self.crossings.push_front(passage);
                        }
                        self.reached = 0;
                    }
                }
            }
        }
        if self.unreachable {
            return RouteStep::Unreachable;
        }
        self.follow_waypoints(world, (feet, falling), goal)
    }

    /// With the path chosen, check the next crossing against the current scene.
    fn follow_waypoints(
        &mut self,
        world: &CollisionWorld,
        (feet, falling): (Vec3, bool),
        goal: Vec3,
    ) -> RouteStep {
        self.advance_waypoints(world, feet, falling);
        if let Some(beside) = self.way_off(world, feet, falling) {
            return RouteStep::Toward(beside);
        }
        let height = self.low_height();
        let walk = |to: Vec3| path::walk(world, feet, Vec2::new(to.x, to.z), height);
        let toward = match (self.waypoints.front(), self.crossings.front()) {
            // A door still shut across the next leg is opened before going on. A
            // drawbridge is asked for where the floor ends, below: its leg may
            // go on over the next one, which is then near enough to ask for.
            (Some(next), Some(Some(Passage::Door(door))))
                if !world.is_bridge(*door)
                    && walk(*next).is_none_or(|end| (end.y - next.y).abs() > MAX_GROUNDED_STEP) =>
            {
                return RouteStep::OpenDoor(*door);
            }
            // The rest of a ride, until its floor is level with the end.
            (Some(next), Some(Some(Passage::Ride(end))))
                if (next.y - feet.y).abs() > MAX_GROUNDED_STEP =>
            {
                return RouteStep::Lift(*end);
            }
            (Some(next), Some(Some(Passage::Board(end)))) if !falling => {
                let Some(approach) = self.board_from(world, feet, *next, *end) else {
                    return RouteStep::Lift(*end);
                };
                approach
            }
            (Some(next), Some(Some(Passage::Alight(end))))
                if !falling
                    && walk(*next).is_none_or(|at| (at.y - next.y).abs() > MAX_GROUNDED_STEP) =>
            {
                return RouteStep::Lift(*end);
            }
            (Some(next), _) => self
                .bank_ahead(world, (feet, falling), *next)
                .unwrap_or(*next),
            // A target may move after the route ends, or the final sample
            // may overshoot. A new tail is still an edge to validate; it
            // cannot turn an empty path into permission to leave a platform.
            (None, _) if !self.partial => {
                if !falling
                    && self.swum.is_none()
                    && !walk(goal).is_some_and(|end| {
                        (end.y - goal.y).abs() <= self.goal_height.unwrap_or(MAX_GROUNDED_STEP)
                    })
                {
                    self.replan(feet, goal);
                    return RouteStep::Searching;
                }
                goal
            }
            (None, _) => return RouteStep::Arrived,
        };
        self.onward(world, (feet, falling), toward)
    }

    /// A stride can end near the planned waiting spot but behind a post.
    /// Once the deck is here, try the original approach if it is still clear.
    fn board_from(
        &self,
        world: &CollisionWorld,
        feet: Vec3,
        board: Vec3,
        end: LiftEnd,
    ) -> Option<Vec3> {
        let on_lift = |at| world.ground_door(at, ABOARD, ABOARD) == Some(end.id);
        if !on_lift(board) {
            return None;
        }
        let walks = |from: Vec3, to: Vec3| {
            path::walk(world, from, to.xz(), self.low_height())
                .is_some_and(|at| (at.y - to.y).abs() <= MAX_GROUNDED_STEP)
        };
        let fits = |from: Vec3, to: Vec3| self.fits(world, from, (to - from).with_y(0.0));
        let direct = walks(feet, board);
        if on_lift(feet) || direct && fits(feet, board) {
            return direct.then_some(board);
        }
        self.lifts
            .rides()
            .filter(|ride| ride.from == end && ride.board == board)
            .map(|ride| ride.wait)
            .find(|&wait| {
                let aside = flat(wait - feet);
                aside > path::LANDING
                    && aside <= STRIDE_PROBE
                    && walks(feet, wait)
                    && fits(feet, wait)
                    && walks(wait, board)
                    // Prefer a detour over a walkable line only if both legs fit.
                    // With no direct walk, return to the clear waiting spot and
                    // let ordinary boarding handle a slide from there.
                    && (!direct || fits(wait, board))
            })
            // Without a better approach, retain the ordinary walk and its
            // collision response. A level sphere sweep cannot predict a step up.
            .or(direct.then_some(board))
    }

    /// On toward this place, or first through the door or over the drawbridge
    /// in the next few units of the way there.
    fn onward(
        &mut self,
        world: &CollisionWorld,
        (feet, falling): (Vec3, bool),
        toward: Vec3,
    ) -> RouteStep {
        if let Some(door) = self.door_ahead(world, feet, toward) {
            if world.is_bridge(door) {
                self.lowered = Some(door);
            }
            return RouteStep::OpenDoor(door);
        }
        match self.bridge_rising(world, feet, toward) {
            Some(bridge) if !falling => RouteStep::Bridge(bridge),
            _ => RouteStep::Toward(toward),
        }
    }

    /// The drawbridge the next few units would take the walker onto, if it or
    /// one its end meets goes up before they are across. One the walk had
    /// lowered itself has all its time ahead, so that has to do for a slow
    /// walker, if the halves came down together. A walker already on one goes
    /// on over it.
    fn bridge_rising(&self, world: &CollisionWorld, feet: Vec3, toward: Vec3) -> Option<u8> {
        if self.rising.is_empty() {
            return None;
        }
        let under = |at: Vec3| {
            world
                .ground_door(at, ABOARD, ABOARD)
                .filter(|door| world.is_bridge(*door))
        };
        if under(feet).is_some() {
            return None;
        }
        // A stride can carry them past a waypoint that lies short of it.
        let stride = (toward - feet).with_y(0.0).normalize_or_zero() * STRIDE_PROBE;
        let bridge = [ahead(feet, toward), feet + stride]
            .into_iter()
            .filter_map(|to| path::walk(world, feet, to.xz(), self.low_height()))
            .find_map(under)?;
        let halves = world.opened_with(bridge, &self.doors);
        let left = |half: &u8| self.rising.iter().find(|(id, _)| id == half);
        // One that stays down is walked to its end, whatever comes after it.
        let (_, down) = *left(&bridge)?;
        let time = halves.iter().filter_map(left).map(|(_, left)| *left);
        let mut needed = BRIDGE_SLACK * (world.bridge_length(&halves) + STRIDE_PROBE);
        if self.lowered.is_some_and(|door| halves.contains(&door)) {
            needed = needed.min(IN_STEP * down);
        }
        (time.fold(f32::INFINITY, f32::min) < needed).then_some(bridge)
    }

    /// The place beside the lift, once the way there holds from where the
    /// walker stands: a stride can carry them past any one place on it.
    fn way_off(&self, world: &CollisionWorld, feet: Vec3, falling: bool) -> Option<Vec3> {
        let beside = self.stepping_off()?;
        let holds = if falling {
            world.ground_door(feet, ABOARD, MAX_GROUNDED_STEP).is_none()
        } else {
            path::walk(world, feet, beside.xz(), self.low_height())
                .is_some_and(|at| (at.y - beside.y).abs() <= MAX_GROUNDED_STEP)
        };
        holds.then_some(beside)
    }

    /// Where a swimmer about to climb out at `bank` does so from where the
    /// water carried them: as far along it, if it is level that far and nothing
    /// is over them. One who turned to the place meant would face along the
    /// bank and never hop. Once they stand on something, the way says where on.
    fn bank_ahead(
        &self,
        world: &CollisionWorld,
        (feet, falling): (Vec3, bool),
        bank: Vec3,
    ) -> Option<Vec3> {
        let from = self.swum?;
        if self.crossings.front() != Some(&Some(Passage::Swim))
            || world.in_swimmable_water(bank, self.height)
            || !falling && !world.in_swimmable_water(feet, self.height)
            || self.covered(world, feet, bank)
        {
            return None;
        }
        let across = (bank - from).with_y(0.0).normalize_or_zero();
        let drifted = (feet - from).with_y(0.0).reject_from(across);
        // Once over it, they go on in from it: nobody turns round in a hop.
        let over = (feet - bank).dot(across).max(-STRIDE_PROBE) + STRIDE_PROBE;
        let ahead = bank + drifted;
        world
            .ground(ahead, self.height, self.height)
            .filter(|floor| (floor - bank.y).abs() <= MAX_GROUNDED_STEP)
            .map(|floor| (ahead + across * over).with_y(floor))
    }

    /// Whether they are at the bank the way leaves the water by.
    fn hops_out(&self, world: &CollisionWorld, feet: Vec3, toward: Vec3) -> bool {
        self.crossings.front() == Some(&Some(Passage::Swim))
            && !world.in_swimmable_water(toward, self.height)
            && flat(toward - feet) <= 2.0 * STRIDE_PROBE
    }

    fn advance_waypoints(&mut self, world: &CollisionWorld, feet: Vec3, falling: bool) {
        // The last sample's path: from where the walker stood before its
        // last move to where it stands now.
        self.path = match self.path {
            Some((_, last)) if last != feet => {
                self.moved = self.last_call.unwrap_or_default();
                Some((last, feet))
            }
            Some(path) => Some(path),
            None => Some((feet, feet)),
        };
        let (from, _) = self.path.unwrap_or((feet, feet));
        while let Some(&front) = self.waypoints.front() {
            let waypoint = self.stepping_off().unwrap_or(front);
            // The next step is the pad's: hold on it until it moves the
            // walker. A pad that never does stalls the route like a wall.
            if self.crossings.get(1) == Some(&Some(Passage::Pad)) {
                break;
            }
            let passage = self.crossings.front().copied().flatten();
            // A lift that sets off before they reach the place meant carries
            // them from where they stand on it.
            let aboard = matches!(
                (passage, self.crossings.get(1)),
                (Some(Passage::Board(end)), Some(Some(Passage::Ride(_))))
                    if (waypoint.y - feet.y).abs() > MAX_GROUNDED_STEP
                        && world.ground_door(feet, ABOARD, ABOARD) == Some(end.id)
            );
            let near = |reach: f32| {
                flat(waypoint - feet) <= reach && (waypoint.y - feet.y).abs() <= MAX_GROUNDED_STEP
            };
            // The run before a jump is as long as it is: it starts right there.
            if self.crossings.get(1) == Some(&Some(Passage::Leap)) && (falling || !near(SET_OUT)) {
                break;
            }
            // A sample is longer than the reach circle is wide, so it can
            // end beyond a waypoint it walked through; its path counts.
            let crossed = || {
                flat_to_segment(waypoint, from, feet) <= FINAL_REACH
                    && (waypoint.y - feet.y).abs() <= MAX_GROUNDED_STEP
            };
            // Keep the corner until the body reaches or crosses it. Walking
            // straight to the following point from this sample can clear the
            // floor test yet cut under a low protrusion beside the planned leg.
            // From mid-air no walk test means anything, and the waypoint
            // may lie on the floor the fall is bringing the feet down to. A
            // sample is longer than the half-sample reach is wide, so it
            // could step over that circle and turn back; one heading straight
            // at the waypoint always lands within a sample's reach of it.
            let passed = if aboard {
                true
            } else if passage == Some(Passage::Swim) {
                // At its height too: the way on can lead through an opening.
                flat_to_segment(waypoint, from, feet) <= FINAL_REACH
                    && (waypoint.y - feet.y).abs() <= FINAL_REACH
                    || self.swum_by(world, feet, waypoint)
                    || self.dropped_in(world, feet, waypoint)
                    || !falling && self.ashore(world, feet)
            } else if passage == Some(Passage::Ladder)
                && self.crossings.get(1) == Some(&Some(Passage::Ladder))
            {
                // As high as where they get off it, or on its floor already.
                feet.y >= waypoint.y - 0.1
            } else if passage == Some(Passage::Leap) {
                // Anywhere about there, or past it, on their feet again.
                !falling && (near(STRIDE_PROBE) || crossed())
            } else if matches!(passage, Some(Passage::Ride(_))) {
                // They have arrived wherever on it they stand.
                (waypoint.y - feet.y).abs() <= MAX_GROUNDED_STEP
            } else {
                let at = if falling {
                    flat(waypoint - feet) <= WAYPOINT_REACH
                        && waypoint.y - feet.y <= MAX_GROUNDED_STEP
                } else {
                    (near(FINAL_REACH) || crossed())
                        && (passage.is_some() || !self.needs_corner(world, from, feet, waypoint))
                };
                at && self.boarded(world, feet)
                    && (passage != Some(Passage::Ladder) || self.off_ladder(world, feet))
                    || !falling
                        && (self.swum.is_some() && self.ashore(world, feet)
                            || self.under_brink(world, feet, waypoint))
            };
            if !passed {
                break;
            }
            self.waypoints.pop_front();
            self.crossings.pop_front();
            self.swum = (passage == Some(Passage::Swim)).then_some(waypoint);
            self.brink = self.leaps().map(|_| waypoint);
            self.passed = falling.then_some(waypoint);
            self.reached += 1;
        }
    }

    /// Whether the way goes down from `waypoint` to where the walker stands
    /// already, as one does who ran over the brink aside of it, or flew past.
    fn under_brink(&self, world: &CollisionWorld, feet: Vec3, waypoint: Vec3) -> bool {
        let under = |place: Vec3| place.y < waypoint.y - MAX_GROUNDED_STEP;
        self.crossings.get(1) == Some(&None)
            && under(feet)
            && self.waypoints.get(1).is_some_and(|&foot| {
                under(foot)
                    && path::walk(world, feet, foot.xz(), self.low_height())
                        .is_some_and(|at| (at.y - foot.y).abs() <= MAX_GROUNDED_STEP)
            })
    }

    /// Whether a swimmer is by `waypoint`, or as good as, or has it all but on
    /// the line to the one after it, with the straight way to that one open:
    /// they swim on from where they are, and don't turn aside for a place the
    /// water carried them past or a little beside. Not where they were
    /// to come up for air, unless they have it or are as high as counts for
    /// being there.
    fn swum_by(&self, world: &CollisionWorld, feet: Vec3, waypoint: Vec3) -> bool {
        // A place in line is left for the next one only from here on. Both
        // may be where they come up, and toward a far one they rise, or stay
        // up, too gently.
        const NEAR: f32 = 2.0 * STRIDE_PROBE;
        const WIDEST: f32 = 2.5;
        let (Some(&next), Some(Some(Passage::Swim))) =
            (self.waypoints.get(1), self.crossings.get(1))
        else {
            return false;
        };
        let under = |at: Vec3| world.liquid_at(at + Vec3::Y * self.height) == Some(Liquid::Water);
        let air = !under(feet) || under(waypoint) || waypoint.y - feet.y <= FINAL_REACH;
        let on = (next - feet).normalize_or_zero();
        let along = (waypoint - feet).dot(on).clamp(0.0, feet.distance(next));
        let in_line =
            feet.distance(waypoint) <= NEAR && waypoint.distance(feet + on * along) <= FINAL_REACH;
        // The bank holds a wide body off the place before it.
        let at_bank = feet.distance(waypoint) <= WIDEST
            && !world.in_swimmable_water(next, self.height)
            && world.swims_straight(feet, waypoint, self.height);
        at_bank
            || (in_line || air && feet.distance(next) <= waypoint.distance(next) + STRIDE_PROBE)
                && world.swims_straight(feet, next, self.height)
    }

    /// Whether a swimmer is in the water already that they were to get into from
    /// `waypoint`, a place over it: a run carries them past that, and they don't
    /// come up again for it.
    fn dropped_in(&self, world: &CollisionWorld, feet: Vec3, waypoint: Vec3) -> bool {
        let under = |next: &Vec3| flat(*next - waypoint) <= 0.1 && next.y < waypoint.y;
        self.crossings.get(1) == Some(&Some(Passage::Swim))
            && self.waypoints.get(1).is_some_and(under)
            && feet.y < waypoint.y
            && world.in_swimmable_water(feet, self.height)
            && !world.in_swimmable_water(waypoint, self.height)
    }

    /// Whether a swimmer stands on firm ground, from where the way holds to a
    /// dry place farther on: to the bank they were to climb out at, or to the
    /// first place after it, or once they are past the bank to the second. The
    /// water and the hop carry them past what lies before that, and they don't
    /// turn back for it. Not on the bed of a lake, which may well lead there on
    /// foot but far from any air.
    fn ashore(&self, world: &CollisionWorld, feet: Vec3) -> bool {
        let swims = |passage: &&Option<Passage>| **passage == Some(Passage::Swim);
        let wet = self.crossings.iter().take_while(swims).count();
        let holds = |at: usize| {
            self.waypoints.get(at).is_some_and(|to| {
                !world.in_swimmable_water(*to, self.height)
                    && path::walk(world, feet, to.xz(), self.low_height())
                        .is_some_and(|end| (end.y - to.y).abs() <= MAX_GROUNDED_STEP)
            })
        };
        let plain = |at: usize| self.crossings.get(at) == Some(&None);
        world.support(feet).is_some()
            && !world.in_swimmable_water(feet, self.height)
            && (plain(wet.max(1)) && holds(wet.max(1)) || wet > 1 && holds(wet - 1))
    }

    /// Whether the way holds from here, beside a ladder, to where it goes on: a
    /// walker who turns there before is led into the ladder's side and up it.
    fn off_ladder(&self, world: &CollisionWorld, feet: Vec3) -> bool {
        /// Closer than this they are where they were to get off to.
        const AT: f32 = 0.25;
        let there = self
            .waypoints
            .front()
            .is_some_and(|at| flat(*at - feet) <= AT);
        let on = self.waypoints.get(1).is_none_or(|&next| {
            let along = ahead(feet, next) - feet;
            self.fits(world, feet, along)
                && path::walk(world, feet, next.xz(), self.low_height())
                    .is_some_and(|end| (end.y - next.y).abs() <= MAX_GROUNDED_STEP)
        });
        there || on
    }

    /// Reaching the neighbourhood of a corner need not clear the turn.
    /// Keep it only when the planned two legs work and the shortcut does not.
    fn needs_corner(&self, world: &CollisionWorld, from: Vec3, feet: Vec3, corner: Vec3) -> bool {
        let (Some(&next), Some(None)) = (self.waypoints.get(1), self.crossings.get(1)) else {
            return false;
        };
        // A stride through the corner must not be sent back to it.
        if flat_to_segment(corner, from, feet) <= path::LANDING || flat(corner - feet) > FINAL_REACH
        {
            return false;
        }
        let clear = |at: Vec3, to: Vec3| {
            let end = ahead(at, to);
            self.fits(world, at, end - at)
                && path::walk(world, at, end.xz(), self.low_height()).is_some_and(|hit| {
                    flat(to - at) > STRIDE_PROBE || (hit.y - to.y).abs() <= MAX_GROUNDED_STEP
                })
        };
        !clear(feet, next) && clear(feet, corner) && clear(corner, next)
    }

    /// Whether the walker's own body, as far as it is known, goes `along` from
    /// `feet`.
    fn fits(&self, world: &CollisionWorld, feet: Vec3, along: Vec3) -> bool {
        /// How far a body that slides along something may end from the way.
        const ASIDE: f32 = 0.5;
        self.walker.as_ref().is_none_or(|(body, _)| {
            let world = world.clone().with_body_sphere(Some(*body));
            path::body_goes(&world, feet, along, (self.height, ASIDE))
        })
    }

    /// Whether the feet stand on the lift, where the next waypoint is the
    /// place on it to ride from. Past the deck's edge or short of it they
    /// don't: a stride that ends there has to be taken back.
    fn boarded(&self, world: &CollisionWorld, feet: Vec3) -> bool {
        match (self.crossings.front(), self.crossings.get(1)) {
            (Some(Some(Passage::Board(end))), Some(Some(Passage::Ride(_)))) => {
                world.ground_door(feet, ABOARD, ABOARD) == Some(end.id)
            }
            _ => true,
        }
    }

    /// The place beside the lift the next two waypoints step off to, if that
    /// is what they do: the one on the lift is only a place that way holds
    /// from.
    fn stepping_off(&self) -> Option<Vec3> {
        match (self.crossings.front(), self.crossings.get(1)) {
            (Some(Some(Passage::Alight(_))), Some(Some(Passage::Alight(_)))) => {
                self.waypoints.get(1).copied()
            }
            _ => None,
        }
    }

    /// While capped turning is still in progress, Forward follows the actual
    /// body. Wait if its stride would miss the planned direction by more than
    /// a search step can miss its endpoint. Each new sample then continues
    /// along the leg instead of starting another off-route arc on clear ground.
    #[must_use]
    pub fn can_advance_facing(
        &self,
        world: &CollisionWorld,
        feet: Vec3,
        toward: Vec3,
        yaw: f32,
    ) -> bool {
        let leg = (toward - feet).with_y(0.0);
        let forward = Vec3::new(yaw.sin(), 0.0, yaw.cos());
        let along = leg.normalize_or_zero();
        let stride = forward * STRIDE_PROBE;
        if self.stroke(world, feet, toward).is_some() {
            // A swimmer over or under the place goes up or down to it by
            // strokes that take them across as well, whichever way they face.
            return flat(leg) <= FINAL_REACH
                || stride.distance(along * STRIDE_PROBE) <= FINAL_REACH && !self.drifting_by(leg);
        }
        if stride.distance(along * STRIDE_PROBE) > path::LANDING {
            return false;
        }
        // One that ends at the leg's own end, as at the edge the way drops off
        // or at a ladder's foot, needs no room past it.
        let ends = self.crossings.get(1) == Some(&Some(Passage::Ladder))
            || self.stride_end(world, feet, toward, None).is_some();
        let reach = if ends {
            flat(leg).min(STRIDE_PROBE)
        } else {
            STRIDE_PROBE
        };
        let end = feet + forward * reach;
        if flat_to_segment(end, feet, feet + leg) <= path::CLEARANCE {
            return true;
        }
        // Past this leg's end but on the next, as at the foot of a ladder.
        if let (Some(&next), Some(None)) = (self.waypoints.get(1), self.crossings.get(1))
            && flat_to_segment(end, toward, next) <= path::CLEARANCE
            && path::walk(world, feet, end.xz(), self.height).is_some()
        {
            return true;
        }
        // Off the ledge the way swims on from: past it is the same water.
        if self.crossings.get(1) == Some(&Some(Passage::Swim))
            && world.falls_afloat(end, self.height)
        {
            return true;
        }
        // Up the edge the way strides onto, whose face stands in front.
        if self.climbing() {
            return true;
        }
        // Past this leg lies the edge the way strides up next: its face is no
        // wall, and the floor beyond it may be as high as it likes.
        let edge = self.crossings.get(1) == Some(&Some(Passage::Climb));
        let probe = if edge { flat(leg) } else { STRIDE_PROBE };
        // The forward sweep may meet a thin, steep face then leave it again
        // before the next floor sample. Test the full segment at step height.
        if world
            .ray_distance(
                feet + Vec3::Y * MAX_GROUNDED_STEP,
                forward,
                probe.min(STRIDE_PROBE),
            )
            .is_some()
        {
            return false;
        }
        let projected = feet + along * stride.dot(along).clamp(0.0, leg.length());
        let floor = |at| world.ground(at, self.height, self.height);
        floor(end)
            .zip(floor(projected))
            .is_some_and(|(actual, route)| {
                route - actual <= MAX_GROUNDED_STEP && (edge || actual - route <= MAX_GROUNDED_STEP)
            })
    }

    /// Where the stride toward `toward` ends at the latest, for a walker who
    /// turns there: the corner itself, since a sample can be longer than the
    /// way to it, and one that ends beyond has the walker turn too far and
    /// come back. None where the way doesn't turn on foot there, as at a pad,
    /// into open water, up an edge or in mid-air, or leads on past the goal.
    ///
    /// With `reach`, how far the stride can go, a walker who faces any way at
    /// once goes on past the corner in the same stride. It then ends that far
    /// along the way, where the straight line there stays by the corner, holds,
    /// and leads onto no drawbridge about to rise.
    #[must_use]
    pub fn stride_end(
        &self,
        world: &CollisionWorld,
        feet: Vec3,
        toward: Vec3,
        reach: Option<f32>,
    ) -> Option<Vec3> {
        /// How far a stride may pass a corner by: half the room the way
        /// keeps from walls.
        const PAST: f32 = path::CLEARANCE / 2.0;
        /// Closer than this the walker stands at the corner already, and one
        /// the route still holds to is above or below them.
        const AT: f32 = 0.25;
        let on_foot = |passage: &Option<Passage>| passage.is_none();
        let first = self.crossings.front();
        // A step back to the lift's approach must stop there to turn onto the deck.
        if matches!(first, Some(Some(Passage::Board(_)))) && self.waypoints.front() != Some(&toward)
        {
            return Some(toward);
        }
        // Off a ladder as well: the way up it ended with the waypoint before.
        let off = first == Some(&Some(Passage::Ladder)) && self.crossings.get(1) != first;
        let turns = match self.crossings.get(1) {
            // Into the water a stride goes on past the edge, where that is
            // water: a quay's corner can have a wall there.
            Some(Some(Passage::Swim)) => {
                let past = feet + (toward - feet).with_y(0.0).normalize_or_zero() * STRIDE_PROBE;
                flat(toward - feet) < STRIDE_PROBE && !world.falls_afloat(past, self.height)
            }
            Some(next) => next.is_none_or(|next| {
                matches!(next, Passage::Door(_) | Passage::Ladder | Passage::Leap)
            }),
            // A way that ends short of its goal ends right there.
            None => self.partial || self.done_within.is_some(),
        };
        if self.waypoints.front() != Some(&toward)
            || !(off || first.is_some_and(on_foot))
            || !turns
            || flat(toward - feet) <= AT
        {
            return None;
        }
        let mut left = reach.map_or(0.0, |reach| reach - flat(toward - feet));
        let (mut at, mut passed, mut end) = (toward, Vec::new(), None);
        for (&next, passage) in self.waypoints.iter().zip(&self.crossings).skip(1) {
            if left <= 0.0 || !on_foot(passage) {
                break;
            }
            passed.push(at);
            let leg = flat(next - at);
            end = Some(at.lerp(next, (left / leg.max(f32::EPSILON)).min(1.0)));
            left -= leg;
            at = next;
        }
        let end = end.filter(|&end| {
            passed
                .iter()
                .all(|&corner| flat_to_segment(corner, feet, end) <= PAST)
                && self.fits(world, feet, (end - feet).with_y(0.0))
                && path::walk(world, feet, end.xz(), self.low_height()).is_some()
                && self.bridge_rising(world, feet, end).is_none()
        });
        let end = end.unwrap_or(toward);
        // Where a drawbridge may rise, no stride goes on past where it was
        // looked for.
        let looks = !self.rising.is_empty() && flat(end - feet) > STRIDE_PROBE;
        Some(if looks { ahead(feet, end) } else { end })
    }

    /// Whether a swimmer's own way through the water carries them past the
    /// end of `leg`, near by. Strokes toward it then only bend that way into a
    /// circle round it, so they wait until the water has slowed them.
    fn drifting_by(&self, leg: Vec3) -> bool {
        /// About how far a swimmer drifts before the water stops them.
        const DRIFT: f32 = 8.0;
        /// The least one sample's drift matters by.
        const SLOW: f32 = 0.5;
        /// A sample older than this says nothing of how they move now.
        const FRESH: Duration = Duration::from_millis(500);
        let Some((from, to)) = self.path else {
            return false;
        };
        let drift = (to - from).with_y(0.0);
        let still = self
            .last_call
            .unwrap_or_default()
            .saturating_sub(self.moved)
            > FRESH;
        if still || drift.length() < SLOW || leg.length() > DRIFT {
            return false;
        }
        let ahead = leg.dot(drift.normalize()).max(0.0);
        leg.distance(drift.normalize() * ahead) > FINAL_REACH
    }

    /// A listed door shut across the next few units of the way, which the
    /// search could not see: one too far away to be loaded when the route was
    /// planned, or one standing open then. Clicked where it blocks, so the
    /// walker never pushes against it until the route stalls.
    fn door_ahead(&self, world: &CollisionWorld, feet: Vec3, toward: Vec3) -> Option<u8> {
        if self.doors.is_empty() {
            return None;
        }
        let along =
            Vec3::new(toward.x - feet.x, 0.0, toward.z - feet.z).clamp_length_max(STRIDE_PROBE);
        let ahead = feet + along;
        let passes = |world: &CollisionWorld| {
            path::walk(world, feet, Vec2::new(ahead.x, ahead.z), self.low_height()).is_some()
        };
        if passes(world) {
            return self.door_squeezing(world, feet, along);
        }
        // Of several, the one that makes the way: a lowered drawbridge
        // underfoot ends where the next one still stands raised.
        let doors: Vec<u8> = world
            .doors_between(&self.doors, feet, ahead, DOOR_MARGIN)
            .collect();
        match doors[..] {
            [] => None,
            [door] => Some(door),
            [first, ..] => doors
                .iter()
                .copied()
                .find(|door| passes(&world.with_doors_open(&[*door])))
                .or(Some(first)),
        }
    }

    /// A listed door that stands shut and leaves too little room beside it for
    /// the walker's own body to go `along`, where opening it makes the room.
    fn door_squeezing(&self, world: &CollisionWorld, feet: Vec3, along: Vec3) -> Option<u8> {
        let (body, shut) = self.walker.as_ref()?;
        let near = world.doors_between(shut, feet, feet + along, body.radius());
        let mut near = near.filter(|door| self.doors.contains(door)).peekable();
        near.peek()?;
        if self.fits(world, feet, along) {
            return None;
        }
        near.find(|door| self.fits(&world.with_doors_open(&[*door]), feet, along))
    }

    /// The lift that alone bars the next few units of the way, if it leaves by
    /// itself.
    fn lift_in_way(&self, world: &CollisionWorld, feet: Vec3, toward: Vec3) -> Option<LiftEnd> {
        let (leaving, ahead) = (self.lifts.leaving(), ahead(feet, toward));
        let clear = |world: &CollisionWorld| {
            path::walk(world, feet, ahead.xz(), self.low_height()).is_some()
        };
        if leaving.is_empty() {
            return None;
        }
        self.lift_underfoot(world, feet, toward).or_else(|| {
            (!clear(world))
                .then(|| leaving.iter().copied())?
                .find(|end| clear(&world.without_doors(&[end.id])))
        })
    }

    /// The lift whose floor the next few units would take the walker onto
    /// where the way itself goes on down or up from there, if it leaves by
    /// itself. The way was found as if it had, and doesn't go over it.
    fn lift_underfoot(&self, world: &CollisionWorld, feet: Vec3, toward: Vec3) -> Option<LiftEnd> {
        let leaving = self.lifts.leaving();
        let passage = self.crossings.front().copied().flatten();
        if leaving.is_empty() || passage.is_some_and(Passage::whole) {
            return None;
        }
        let ahead = ahead(feet, toward).xz();
        let under = |at: Vec3| world.ground_door(at, ABOARD, ABOARD);
        let onto = path::walk(world, feet, ahead, self.low_height())?;
        let end = *leaving.iter().find(|end| under(onto) == Some(end.id))?;
        let level = path::walk(
            &world.without_doors(&[end.id]),
            feet,
            ahead,
            self.low_height(),
        )
        .is_some_and(|way| (way.y - onto.y).abs() <= MAX_GROUNDED_STEP);
        (!level && under(feet) != Some(end.id)).then_some(end)
    }

    /// The door shut across the rest of a full stride, past a waypoint nearer
    /// than that. The walker can't go on to the waypoint, since the stride
    /// would take them into the door: it is opened from where they stand.
    fn door_beyond(&self, world: &CollisionWorld, feet: Vec3, toward: Vec3) -> Option<u8> {
        let next = *self.waypoints.get(1)?;
        let along = (toward - feet).with_y(0.0);
        let left = STRIDE_PROBE - along.length();
        if self.doors.is_empty() || left <= path::CLEARANCE {
            return None;
        }
        let reached = path::walk(
            world,
            feet,
            Vec2::new(toward.x, toward.z),
            self.low_height(),
        )?;
        if (reached.y - toward.y).abs() > MAX_GROUNDED_STEP {
            return None;
        }
        let direction = along.normalize_or_zero();
        let hit =
            world.ray_distance(feet + Vec3::Y * MAX_GROUNDED_STEP, direction, STRIDE_PROBE)?;
        if hit <= along.length() || hit >= STRIDE_PROBE {
            return None;
        }
        let end = reached + (next - reached).with_y(0.0).clamp_length_max(left);
        let door = world.door_between(&self.doors, reached, end, DOOR_MARGIN)?;
        let to = Vec2::new(end.x, end.z);
        if path::walk(world, reached, to, self.low_height()).is_some() {
            return None;
        }
        // A nearby eligible door must actually account for the blockage.
        let opened = world.with_doors_open(&[door]);
        path::walk(&opened, reached, to, self.low_height()).map(|_| door)
    }
}

/// The next few units of the way from `feet`.
fn ahead(feet: Vec3, toward: Vec3) -> Vec3 {
    feet + (toward - feet).with_y(0.0).clamp_length_max(STRIDE_PROBE)
}

/// Distance ignoring height.
fn flat(v: Vec3) -> f32 {
    Vec2::new(v.x, v.z).length()
}

/// Flat distance from a point to the segment between two others.
pub(super) fn flat_to_segment(point: Vec3, from: Vec3, to: Vec3) -> f32 {
    let (point, from, to) = (
        Vec2::new(point.x, point.z),
        Vec2::new(from.x, from.z),
        Vec2::new(to.x, to.z),
    );
    let along = to - from;
    let length = along.length_squared();
    if length <= f32::EPSILON {
        return point.distance(from);
    }
    let t = ((point - from).dot(along) / length).clamp(0.0, 1.0);
    point.distance(from + along * t)
}

#[cfg(test)]
mod tests;
