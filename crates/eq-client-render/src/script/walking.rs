//! Current-zone destinations and waiting on the existing mesh build.
use super::{PlaceDestination, Script, Step, openable_doors, walk_ends};
use crate::{
    PlayerBody,
    online::OnlineState,
    zone_navmesh::{GridReason, ZoneNavMesh},
};
use bevy::prelude::Vec3;
use bevy::tasks::{AsyncComputeTaskPool, Task, TaskPool, block_on, poll_once};
use eq_client_assets::{
    regions::{ZoneLine, ZoneRegions},
    ui::InstalledClient,
};
use eq_client_core::{
    WorldPosition,
    movement::{
        CollisionWorld, Ducked, GridNavigator, Leap, Ledges, Navigator, PathProgress, Route,
        Scope as SearchScope, SearchRequest,
        navmesh::{MeshNavigator, NavMesh},
        water::WetCaps,
    },
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

mod carried;
use carried::Ways;
#[cfg(test)]
pub(crate) use carried::find as zone_pads;
pub(super) use carried::{Carried, Moves};
#[cfg(test)]
mod beside_tests;
#[cfg(test)]
pub(super) mod journey_tests;
#[cfg(test)]
mod leap_tests;
#[cfg(test)]
mod lifts_tests;
#[cfg(test)]
mod pads_tests;
#[cfg(test)]
pub(super) mod tests;
#[cfg(test)]
mod water_tests;

/// How far across from a place nobody can stand on, such as the middle of a
/// trunk or a house's wall, a walk to it still ends.
const BESIDE: f32 = 20.0;
/// The least range that a walk is given to end in.
const ARRIVAL: f32 = 1.0;
const NO_FLOOR: &str = "no floor there can be reached from where you stand";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Scope {
    admission: u64,
    zone: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Generation {
    mesh: Option<u64>,
    /// What the server said of the zone's lines: where they lead and land.
    lines: Option<u64>,
}

impl Scope {
    pub(super) fn capture(online: &OnlineState) -> Result<Self, String> {
        let world = online.world();
        let admission = world
            .session_id()
            .filter(|_| world.connected() && !world.is_dead())
            .ok_or("walk needs a current admission")?;
        Ok(Self {
            admission,
            zone: world.zone().to_owned(),
        })
    }
}

pub(super) struct PlaceGoal {
    scope: Scope,
    pub feet: Vec3,
    /// How far across this lies from the place a script asked for, where nobody
    /// can stand on that one.
    aside: f32,
}
impl PlaceGoal {
    /// How near the walk has to end to this place to end within `range` of the
    /// one asked for.
    pub(super) const fn within(&self, range: f32) -> f32 {
        range - self.aside
    }

    pub(super) fn current(&self, online: &OnlineState) -> Option<Vec3> {
        (Scope::capture(online).ok().as_ref() == Some(&self.scope)).then_some(self.feet)
    }
}

pub(super) struct FindingExit {
    cancelled: Arc<AtomicBool>,
    task: Task<Result<Vec3, String>>,
}
impl Drop for FindingExit {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

fn wait(script: &mut Script, reason: &'static str) {
    if script.walk_waiting != Some(reason) {
        script.progress.event(format!("Walk waiting: {reason}"));
        script.walk_waiting = Some(reason);
    }
}

pub(super) fn scene_ready(script: &mut Script, online: &OnlineState) -> Result<bool, String> {
    let scope = Scope::capture(online)?;
    if script.walk_scope.as_ref().is_some_and(|old| *old != scope) {
        return Err("walk cancelled by a zone or admission change".into());
    }
    script.walk_scope = Some(scope);
    if online.scene_loading() {
        wait(script, "current-zone geometry is loading");
        Ok(false)
    } else {
        Ok(true)
    }
}

/// How near the chosen place in a zone line a walk's route must come: that
/// place lies inside it, and the walk ends in it, whatever its own range.
const EXIT_REACH: f32 = 1.0;
/// How many places in a zone line are tried on each part of the mesh that
/// holds some, since any one can lie behind something.
const EXIT_TRIES: usize = 4;
/// How many are tried in all.
const EXIT_POINTS: usize = 64;
/// How far down the floor under a walker in the air is looked for.
const FALL: f32 = 1000.0;
/// How long a walker stands in a zone line for the server to take them on.
pub(super) const EXIT_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

/// The share of a full breath a walk counts on, for the turns it makes under
/// water and the strokes a wall takes.
const BREATH: f32 = 0.6;

/// How far a walk may take the player with the head under water in one go;
/// None where the session doesn't swim as the program does.
pub(super) fn swims(
    online: &OnlineState,
    controls: &crate::motion::Controls,
    spells: Option<&crate::spellbook::SpellNames>,
) -> Option<f32> {
    let swim = controls.granted.swim?;
    let speed = [swim.set, swim.slower]
        .map(|set| WetCaps::new(set, swim.forward, 0.0).horizontal)
        .into_iter()
        .fold(f32::MAX, f32::min);
    Some(
        crate::breath::seconds(online.world(), spells?)
            .map_or(f32::MAX, |held| held * speed * BREATH),
    )
}

/// The zone line a step walks into, if it is a walk to one.
pub(super) const fn exit_of(step: &Step) -> Option<PlaceDestination> {
    match step {
        Step::WalkPlace {
            destination: exit @ (PlaceDestination::ExitReference(_) | PlaceDestination::ExitZone(_)),
            ..
        } => Some(*exit),
        _ => None,
    }
}

fn in_line(online: &OnlineState, exit: PlaceDestination, at: WorldPosition) -> bool {
    online
        .regions
        .zone_line_at(eq_client_core::render_position(at))
        .is_some_and(|line| matches_exit(exit, line, online.world().zone_line_zones()))
}

/// Looks at a walk to `exit` this frame. Whether the player stands in it, where
/// the session asks the server for the crossing.
pub(super) fn watch_exit(
    script: &mut Script,
    online: &OnlineState,
    exit: PlaceDestination,
    now: std::time::Duration,
) -> bool {
    let inside = online
        .world()
        .player()
        .is_some_and(|player| in_line(online, exit, player.position));
    script.exit_since = inside.then(|| script.exit_since.unwrap_or(now));
    inside
}

/// What a zone line did with the player who walked to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Taken {
    No,
    /// They are between two zones.
    Leaving,
    /// To another zone, or elsewhere in this one.
    On,
}

/// Whether the zone line `exit` took the player on, which is what a walk to it
/// is for. Only from within the line: a summons, or another line on the way,
/// ends the walk as any change of zone does.
pub(super) fn taken(script: &Script, online: &OnlineState, exit: PlaceDestination) -> Taken {
    let world = online.world();
    if world.is_dead() || world.ended() {
        return Taken::No;
    }
    let (Some(began), Some(old)) = (&script.walk_scope, script.walk_moves) else {
        return Taken::No;
    };
    let moves = Moves::of(online);
    let entry = world.last_local_pad().filter(|_| old.pad != moves.pad);
    if entry.is_some_and(|pad| in_line(online, exit, pad.entry)) {
        return Taken::On;
    }
    // The player can step into the line and be taken on between two frames.
    let inside = script.exit_since.is_some()
        || world
            .player()
            .is_some_and(|player| in_line(online, exit, player.position));
    let current = world.session_id().filter(|_| world.connected());
    match (world.pending_transfer(), current) {
        _ if !inside => Taken::No,
        (Some(offer), _) if offer.to_bind => Taken::No,
        (Some(_), _) => Taken::On,
        (None, None) => Taken::Leaving,
        (None, Some(session)) if session != began.admission || old.placed != moves.placed => {
            Taken::On
        }
        (None, Some(_)) => Taken::No,
    }
}

/// A queued request is not yet a route. Building waits without injecting
/// Forward; failure stays distinct from Disabled's explicit grid fallback.
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "one current-zone route preparation transition"
)]
pub(super) fn prepare(
    script: &mut Script,
    step: &Step,
    online: &OnlineState,
    client: InstalledClient,
    body: PlayerBody,
    world: &CollisionWorld,
    meshes: Option<&ZoneNavMesh>,
    models: Option<&crate::doors::Models>,
    falls: bool,
    leap: Option<Leap>,
    swims: Option<f32>,
    range: f32,
) -> Result<bool, String> {
    // How far down it may step off a ledge. One that hurts would be held back
    // at the edge, so without leave for that no way takes it.
    let ledges = if falls {
        let down = if script.allow_drops {
            eq_client_core::movement::DEEPEST_DROP
        } else {
            eq_client_movement::harmless_drop(client, online.world())
        };
        // With leave to take harm, whatever gap it may fall into.
        let leap = leap.map(|leap| {
            if script.allow_drops {
                leap.over_any_gap()
            } else {
                leap
            }
        });
        Ledges {
            leap,
            ..eq_client_movement::ledges(client, online.world(), &body, down)
        }
    } else {
        Ledges::default()
    };
    let ducks = crate::motion::stance::ducked(client, online.world(), &body);
    // A zone line is walked into, not up to.
    let range = exit_of(step).map_or(range, |_| range.min(EXIT_REACH));
    let scope = Scope::capture(online)?;
    if script.walk_scope.as_ref().is_some_and(|old| *old != scope) {
        return Err("walk cancelled by a zone or admission change".into());
    }
    script.walk_scope = Some(scope.clone());
    // The server's word on the zone's lines matters to a walk to one of them,
    // and to any that may take a pad: one the mesh plans, but no chase, which
    // follows its target on foot, by pads and lifts alike.
    let to_zone = matches!(
        step,
        Step::WalkPlace {
            destination: PlaceDestination::ExitZone(_),
            ..
        }
    );
    let takes_ways = !matches!(step, Step::Chase(..));
    let generation = Generation {
        mesh: meshes.map(ZoneNavMesh::generation),
        lines: (to_zone || takes_ways && meshes.is_some())
            .then(|| online.world().zone_line_zones_revision()),
    };
    // With neither there is nothing to invalidate a route against.
    let generation =
        (generation.mesh.is_some() || generation.lines.is_some()).then_some(generation);
    if script.walk_generation != generation {
        script.route = None;
        script.place_lookup = None;
        if matches!(
            step,
            Step::WalkPlace {
                destination: PlaceDestination::ExitReference(_)
                    | PlaceDestination::ExitZone(_)
                    | PlaceDestination::SameFloor(_)
                    | PlaceDestination::Picked(_),
                ..
            }
        ) {
            script.place = None;
        }
        script.walk_generation = generation;
    }
    // A pad or the server moved the player: the way on starts where they
    // are now, for the same destination.
    let moves = Moves::of(online);
    if script
        .walk_moves
        .replace(moves)
        .is_some_and(|old| old != moves)
    {
        script.route = None;
        script.place_lookup = None;
    }
    if script.route.is_some() {
        return Ok(true);
    }
    let (mesh, grid) = match meshes
        .map(|meshes| meshes.for_zone_walker(&scope.zone, meshes.walker_size(body, client)))
    {
        Some(Ok(mesh)) => (Some(mesh), None),
        Some(Err(GridReason::Building)) => {
            wait(script, "current-zone navigation mesh is building");
            return Ok(false);
        }
        Some(Err(
            reason @ (GridReason::Failed
            | GridReason::Missing
            | GridReason::NoFloor
            | GridReason::TooTall),
        )) => {
            return Err(reason.describe().into());
        }
        Some(Err(reason)) => (None, Some(reason)),
        None => (None, Some(GridReason::Missing)),
    };
    // Only the mesh plans across pads and lifts.
    let ways = match meshes.zip(mesh.as_ref()) {
        Some(mesh) if takes_ways => {
            let found = carried::ready(script, &scope, online, body, world, mesh, models);
            let Some(ways) = found else {
                wait(script, "finding the zone's teleporter pads and lifts");
                return Ok(false);
            };
            ways
        }
        _ => Ways::default(),
    };
    if let Step::WalkPlace { destination, .. } = step
        && script.place.is_none()
    {
        let mut aside = 0.0;
        let feet = match *destination {
            PlaceDestination::Coordinates([x, y, z]) => {
                Vec3::from_array(eq_client_core::render_position(WorldPosition {
                    x,
                    y,
                    z,
                    heading: 0.0,
                }))
            }
            PlaceDestination::SameFloor([x, y]) | PlaceDestination::Picked([x, y]) => {
                let mesh = mesh
                    .as_deref()
                    .ok_or("walk_to without height needs the current zone navigation mesh")?;
                let player = online.world().player().ok_or("walk needs a player")?;
                let from = Vec3::from_array(eq_client_core::render_position(player.position))
                    - Vec3::Y * body.feet_offset;
                let goal = Vec3::from_array(eq_client_core::render_position(WorldPosition {
                    x,
                    y,
                    z: from.y,
                    heading: 0.0,
                }));
                let from =
                    ways.lifts
                        .standing(world, landing(world, &ways, from, body), body.height);
                let water = swims.map(|_| (world, body.height));
                let found = same_floor(mesh, from, goal, &ways, water)?;
                let off = (found - goal).with_y(0.0).length();
                if off > 0.0 {
                    script.progress.event(format!(
                        "Nobody can stand there; the nearest place is {off:.0} away"
                    ));
                }
                if matches!(destination, PlaceDestination::SameFloor(_)) {
                    aside = off;
                    if off > range - ARRIVAL {
                        return Err(NO_FLOOR.into());
                    }
                }
                found
            }
            exit => {
                if script.place_lookup.is_none() {
                    let player = online.world().player().ok_or("walk needs a player")?;
                    let from = Vec3::from_array(eq_client_core::render_position(player.position))
                        - Vec3::Y * body.feet_offset;
                    let from = landing(world, &ways, from, body);
                    let floors = meshes
                        .and_then(|mesh| mesh.floors(&scope.zone))
                        .unwrap_or_else(|| Arc::new(world.terrain_triangles()));
                    let regions = online.regions.clone();
                    let exit_zones = online.world().zone_line_zones().clone();
                    let snapshot = world.clone();
                    let mesh = mesh.clone();
                    let doors = openable_doors(online);
                    let ways = ways.clone();
                    let cancelled = Arc::new(AtomicBool::new(false));
                    let cancellation = Arc::clone(&cancelled);
                    let task = AsyncComputeTaskPool::get_or_init(TaskPool::new).spawn(async move {
                        let keep = |line| matches_exit(exit, line, &exit_zones);
                        let mut points = regions.zone_line_floor_points(
                            &floors,
                            body.feet_offset,
                            keep,
                            &|| cancellation.load(Ordering::Relaxed),
                        );
                        points.extend(mesh_points(mesh.as_deref(), &regions, body, keep));
                        if swims.is_some() {
                            for point in &mut points {
                                *point = shallowest(&snapshot, &regions, body, *point, keep);
                            }
                        }
                        choose_exit(
                            points,
                            &snapshot,
                            mesh,
                            from,
                            (body.height, ducks),
                            range,
                            &doors,
                            &ways,
                            ledges,
                            swims,
                            &cancellation,
                        )
                    });
                    script.place_lookup = Some(FindingExit { cancelled, task });
                }
                let finding = script.place_lookup.as_mut().expect("started above");
                let Some(result) = block_on(poll_once(&mut finding.task)) else {
                    wait(script, "finding a reachable authored zone line");
                    return Ok(false);
                };
                script.place_lookup = None;
                result?
            }
        };
        script.place = Some(PlaceGoal {
            scope: scope.clone(),
            feet,
            aside,
        });
    }
    let range = script
        .place
        .as_ref()
        .map_or(range, |place| place.within(range));
    let (feet, goal) = walk_ends(
        online,
        client,
        body,
        script.approached,
        script.place.as_ref(),
        Some(world),
        matches!(step, Step::Chase(..))
            .then_some(script.awaited)
            .flatten(),
    )
    .ok_or("walk needs its current destination and collision")?;
    // OffMesh can mean a missing bake polygon on otherwise usable ground.
    // Refuse a coordinate with no actual floor before either planner moves
    // toward a closest partial route. Keep the same floor tolerance as end().
    if matches!(
        step,
        Step::WalkPlace {
            destination: PlaceDestination::Coordinates(_)
                | PlaceDestination::SameFloor(_)
                | PlaceDestination::Picked(_),
            ..
        }
    ) {
        let tolerance = range.min(eq_client_core::movement::MAX_GROUNDED_STEP);
        let water_goal = matches!(
            step,
            Step::WalkPlace {
                destination: PlaceDestination::Coordinates(_),
                ..
            }
        ) && world.in_swimmable_water(goal, body.height);
        if world.ground(goal, tolerance, tolerance).is_none()
            && !water_goal
            && !ways.lifts.reach(world, goal, body.height)
        {
            return Err("walk destination has no supported floor at the requested height".into());
        }
    }
    // Who hangs on a ladder goes on up it, if it leads there.
    let hangs = mesh
        .as_ref()
        .is_some_and(|mesh| mesh.climbs_from(feet, goal, ledges));
    let feet = if hangs {
        feet
    } else {
        landing(world, &ways, feet, body)
    };
    let standing = ways.lifts.standing(world, feet, body.height);
    let mut route = Route::new(feet, goal, range, body.height)
        .with_ledges(ledges)
        .with_doors(openable_doors(online))
        .with_pads(ways.pads)
        .with_lifts(ways.lifts)
        .with_background(Arc::new(crate::background::ComputePool));
    if script.place.is_some() || matches!(step, Step::Chase(..)) {
        route = route.with_exact_height();
    }
    if exit_of(step).is_some() {
        route = route.with_walk_to_goal();
    }
    if let Some(breath) = swims {
        route = route.with_swimming(breath);
    }
    route = route.with_ducking(ducks);
    if let Some(mesh) = mesh {
        if mesh.locate(standing).is_none() {
            script.progress.event(
                "Walk start is off the mesh; this is a projection issue, not a door connection"
                    .to_owned(),
            );
        }
        if mesh.locate(goal).is_none() {
            script
                .progress
                .event("Walk goal is off the mesh".to_owned());
        }
        if mesh.incomplete() {
            script.progress.event(
                "Walk uses a partial navigation mesh; each leg still needs collision validation"
                    .to_owned(),
            );
        }
        route = route.with_navigator(Box::new(MeshNavigator::new(mesh)));
    } else if let Some(reason) = grid {
        script
            .progress
            .event(format!("Walk uses grid search: {}", reason.describe()));
    }
    if script.walk_waiting.take().is_some() {
        script
            .progress
            .event("Walk destination and current-zone mesh resolved; planning route".to_owned());
    }
    script.route = Some(route);
    script.door_wait = None;
    script.lift_wait = None;
    script.following = None;
    script.quiet = None;
    Ok(true)
}

/// At the requested XY, prefer the floor closest in elevation to the player
/// among the polygons connected to their standing surface, or else among
/// those the zone's pads and lifts lead to from there. Where neither has one,
/// a swimmer takes the nearest floor or water there, but no floor closed to
/// all, such as one in a hollow trunk. Where nobody can stand, inside a trunk
/// or a wall, it is the nearest such floor beside it.
fn same_floor(
    mesh: &eq_client_core::movement::navmesh::NavMesh,
    from: Vec3,
    goal: Vec3,
    ways: &Ways,
    water: Option<(&CollisionWorld, f32)>,
) -> Result<Vec3, &'static str> {
    let source = mesh.locate(from);
    if source.is_none() && water.is_none() {
        return Err("no mapped floor under your feet to start from");
    }
    let level = source.map_or(from.y, |(_, height)| height);
    let endpoint = Vec3::new(goal.x, level, goal.z);
    let carried = source.map(|(source, _)| mesh.islands_carried(source, &ways.pads, &ways.lifts));
    let leads = |polygon| {
        let on = mesh.island_of(polygon);
        carried
            .as_ref()
            .is_some_and(|islands| islands.contains(&on))
    };
    let dry = source.and_then(|(source, _)| {
        mesh.floor_among(endpoint, |polygon| mesh.connected(source, polygon))
            .or_else(|| mesh.floor_among(endpoint, leads))
    });
    // Whether one who swims comes onto the polygon, by its island.
    let known = std::cell::RefCell::new(std::collections::HashMap::new());
    let joins = std::cell::OnceCell::<Vec<(u32, u32)>>::new();
    let swum = |polygon| {
        water.is_some_and(|(world, height)| {
            let reached = carried.as_deref().unwrap_or_default();
            let joins =
                || &**joins.get_or_init(|| mesh.joins(world, height, &ways.pads, &ways.lifts));
            let mut known = known.borrow_mut();
            *known
                .entry(mesh.island_of(polygon))
                .or_insert_with(|| mesh.opens_to(polygon, reached, joins, world, height))
        })
    };
    let there = dry
        .or_else(|| {
            let (world, height) = water?;
            let floor = mesh.floor_among(endpoint, swum);
            let afloat = world.swimmer_at(endpoint, height).map(|at| at.y);
            floor
                .into_iter()
                .chain(afloat)
                .min_by(|a, b| (a - level).abs().total_cmp(&(b - level).abs()))
        })
        .map(|y| goal.with_y(y));
    there
        .or_else(|| {
            let connected = |polygon| source.is_some_and(|(on, _)| mesh.connected(on, polygon));
            mesh.nearest_among(endpoint, BESIDE, connected)
                .or_else(|| mesh.nearest_among(endpoint, BESIDE, leads))
                .or_else(|| mesh.nearest_among(endpoint, BESIDE, swum))
        })
        .ok_or(NO_FLOOR)
}

fn matches_exit(
    wanted: PlaceDestination,
    line: ZoneLine,
    zones: &std::collections::BTreeMap<u32, u16>,
) -> bool {
    match (wanted, line) {
        (PlaceDestination::ExitReference(wanted), ZoneLine::Reference(actual)) => wanted == actual,
        (PlaceDestination::ExitZone(wanted), ZoneLine::Reference(reference)) => {
            zones.get(&reference) == Some(&wanted)
        }
        (PlaceDestination::ExitZone(wanted), ZoneLine::Absolute { zone_id, .. }) => {
            wanted == zone_id
        }
        _ => false,
    }
}

pub(super) fn end(
    feet: Vec3,
    goal: Vec3,
    range: f32,
    arrived: bool,
    out_of_time: bool,
) -> Result<bool, String> {
    let flat = bevy::prelude::Vec2::new(feet.x - goal.x, feet.z - goal.z).length();
    let right_floor =
        (feet.y - goal.y).abs() <= range.min(eq_client_core::movement::MAX_GROUNDED_STEP);
    if flat <= range && right_floor {
        Ok(true)
    } else if arrived {
        Err("no walkable route reaches the requested place and floor".into())
    } else if out_of_time {
        Err("walk ran out of time before reaching the requested place".into())
    } else {
        Ok(false)
    }
}

/// Where a walk by someone at `feet` starts: there, or on the floor under them
/// if they hang in the air, as they may on entering a zone until they move. A
/// pad may put the origin at a floor's own height, with the feet a stand under
/// it: the body then stands on that floor with its next step, so it is looked
/// for from over the origin, as the program does. A lift that carries them is
/// no part of `world`, and the way off it is the route's to find.
fn landing(world: &CollisionWorld, ways: &Ways, feet: Vec3, body: PlayerBody) -> Vec3 {
    if world.support(feet).is_some()
        || world.in_swimmable_water(feet, body.height)
        || ways.lifts.standing(world, feet, body.height) != feet
    {
        return feet;
    }
    let origin = feet + Vec3::Y * body.feet_offset;
    world
        .pad_arrival(origin, body.feet_offset)
        .and_then(|arrival| arrival.floor())
        .filter(|floor| feet.y - floor <= FALL)
        .map_or(feet, |floor| feet.with_y(floor))
}

/// The places of the mesh in the zone lines `keep` takes. A line can lie over
/// one floor that runs on for miles, whose middle is nowhere near the way in.
fn mesh_points(
    mesh: Option<&NavMesh>,
    regions: &ZoneRegions,
    body: PlayerBody,
    keep: impl Fn(ZoneLine) -> bool,
) -> Vec<[f32; 3]> {
    let Some(mesh) = mesh else {
        return Vec::new();
    };
    (0..u32::try_from(mesh.polygon_count()).unwrap_or(u32::MAX))
        .filter_map(|polygon| mesh.polygon_point(polygon))
        .filter(|feet| {
            let origin = *feet + Vec3::Y * body.feet_offset;
            regions.zone_line_at(origin.to_array()).is_some_and(&keep)
        })
        .map(|feet| feet.to_array())
        .collect()
}

/// The highest place over `floor` in the zone lines `keep` takes that is all
/// water from there up, where a swimmer needs no deeper dive; `floor` itself
/// out of water.
fn shallowest(
    world: &CollisionWorld,
    regions: &ZoneRegions,
    body: PlayerBody,
    floor: [f32; 3],
    keep: impl Fn(ZoneLine) -> bool,
) -> [f32; 3] {
    let mut at = Vec3::from_array(floor);
    let within = |feet: Vec3| {
        let origin = feet + Vec3::Y * body.feet_offset;
        world.in_swimmable_water(feet, body.height)
            && regions.zone_line_at(origin.to_array()).is_some_and(&keep)
    };
    while within(at + Vec3::Y) {
        at += Vec3::Y;
    }
    at.to_array()
}

/// Candidate selection is background route work, not a second mesh bake.
/// No nearby point is guessed to be reachable, since a wall may stand before it.
/// Rank approaches by estimated walking cost before limiting the attempts
/// per island. Try connected islands first and keep straight-line distance
/// as a fallback. The actual route is re-evaluated from current feet.
#[allow(
    clippy::too_many_arguments,
    reason = "one bounded exit search snapshot"
)]
fn choose_exit(
    points: Vec<[f32; 3]>,
    world: &CollisionWorld,
    mesh: Option<Arc<NavMesh>>,
    from: Vec3,
    (height, ducks): (f32, Option<Ducked>),
    range: f32,
    doors: &[u8],
    ways: &Ways,
    ledges: Ledges,
    swims: Option<f32>,
    cancelled: &AtomicBool,
) -> Result<Vec3, String> {
    if points.is_empty() {
        return Err("this zone has no such zone line, or no floor in it".into());
    }
    let opened = world.without_doors(doors);
    let mut points: Vec<_> = points
        .into_iter()
        .map(Vec3::from_array)
        .filter(|point| {
            (opened.support(*point).is_some()
                || swims.is_some() && opened.in_swimmable_water(*point, height))
                && opened
                    .clearance(*point, ducks.map_or(height, |ducked| ducked.height), 0.0)
                    .is_none_or(|distance| distance >= 0.0)
        })
        .collect();
    if points.is_empty() {
        return Err("no place in that zone line has room to stand".into());
    }
    points.sort_by(|a, b| {
        a.distance_squared(from)
            .total_cmp(&b.distance_squared(from))
    });
    points.dedup_by(|a, b| a.distance_squared(*b) < 0.01);
    let request = |goal| SearchRequest {
        start: from,
        goal,
        reach: range,
        height,
        doors: doors.to_vec(),
        pads: Arc::clone(&ways.pads),
        lifts: Arc::clone(&ways.lifts),
        ledges,
        swims,
        ducks,
        body: None,
        scope: SearchScope::Whole,
        goal_height: Some(range.min(eq_client_core::movement::MAX_GROUNDED_STEP)),
    };
    if let Some(mesh) = &mesh {
        MeshNavigator::new(Arc::clone(mesh)).order_exits(
            world,
            request(points[0]),
            &mut points,
            || cancelled.load(Ordering::Relaxed),
        );
        let part = |at| Some(mesh.island_of(mesh.locate(at)?.0));
        let start = ways.lifts.standing(world, from, height);
        let joined = mesh
            .locate(start)
            .map(|(polygon, _)| mesh.islands_carried(polygon, &ways.pads, &ways.lifts))
            .unwrap_or_default();
        let mut tried = std::collections::BTreeMap::new();
        let mut order: Vec<_> = points
            .into_iter()
            .map(|point| {
                let part = part(point);
                let turn: &mut usize = tried.entry(part).or_default();
                *turn += 1;
                let apart = part.is_none_or(|part| !joined.contains(&part));
                ((apart, *turn), point)
            })
            .filter(|((_, turn), _)| *turn <= EXIT_TRIES)
            .collect();
        order.sort_by_key(|(order, _)| *order);
        points = order.into_iter().map(|(_, point)| point).collect();
    }
    points.truncate(EXIT_POINTS);
    let planner: Box<dyn Navigator> = mesh.map_or_else(
        || Box::new(GridNavigator) as Box<dyn Navigator>,
        |mesh| Box::new(MeshNavigator::new(mesh)),
    );
    for goal in points {
        if cancelled.load(Ordering::Relaxed) {
            return Err("exit lookup cancelled".into());
        }
        let mut search = planner.search(request(goal));
        loop {
            if cancelled.load(Ordering::Relaxed) {
                return Err("exit lookup cancelled".into());
            }
            match search.advance(world, 500) {
                PathProgress::Searching => (),
                PathProgress::Found(_) => return Ok(goal),
                PathProgress::Failed => break,
            }
        }
    }
    Err("no way was found from here to that zone line".into())
}

/// Only routed destination walks have movement-only native takeover, a journey
/// between two of its walks included.
pub(super) fn is_step(step: &Step) -> bool {
    matches!(
        step,
        Step::Walk(..) | Step::WalkObject { .. } | Step::WalkPlace { .. } | Step::Travel { .. }
    )
}
