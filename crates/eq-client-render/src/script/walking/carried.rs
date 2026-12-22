//! The current zone's teleporter pads and lifts, as links a walk may take.
//!
//! A pad is a line of the installed zone that the session says lands within
//! the same zone. Where a walker steps on it comes from the floor under that
//! line, and where they come out from the session. A lift is a door that
//! rises or sinks and holds the player up, from the server's door table; where
//! a walker gets on and off comes from its model and the floors beside it. So
//! no zone is named here.
use super::{Scope, openable_doors};
use crate::{PlayerBody, online::OnlineState, zone_navmesh::ZoneNavMesh};
use bevy::prelude::Vec3;
use bevy::tasks::{AsyncComputeTaskPool, Task, TaskPool, block_on, poll_once};
use eq_client_assets::regions::{ZoneLine, ZoneRegions};
use eq_client_core::{
    PadLines, WorldPosition,
    doors::Door,
    movement::{CollisionWorld, Lift, LiftLink, PadLink, navmesh::NavMesh},
};
use eq_client_movement::line_destination;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// The last pad and the last server placement that moved the player within
/// the zone, by their counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::script) struct Moves {
    pad: Option<u64>,
    placed: Option<u64>,
}

impl Moves {
    pub(super) fn of(online: &OnlineState) -> Self {
        let world = online.world();
        Self {
            pad: world.last_local_pad().map(|pad| pad.revision),
            placed: world
                .last_same_zone_relocation()
                .map(|(revision, _)| revision),
        }
    }
}

/// What carries a walker in the zone, for a route to take.
#[derive(Clone, Default)]
pub(super) struct Ways {
    pub(super) pads: Arc<[PadLink]>,
    pub(super) lifts: Arc<[LiftLink]>,
}

/// The ways found for one walker in one zone visit, or the search for them.
pub(in crate::script) struct Carried {
    key: Key,
    found: Found,
}

/// What the ways found depend on.
#[derive(PartialEq)]
struct Key {
    scope: Scope,
    mesh: u64,
    lines: u64,
    /// The lifts, and what may move each, as the server placed them.
    lifts: Vec<Door>,
    /// Whether each lift's model is here yet, without which it is no way.
    modeled: Vec<bool>,
    size: [f32; 2],
}

enum Found {
    Finding {
        cancelled: Arc<AtomicBool>,
        task: Task<Ways>,
    },
    Ready(Ways),
}

impl Drop for Carried {
    fn drop(&mut self) {
        if let Found::Finding { cancelled, .. } = &self.found {
            cancelled.store(true, Ordering::Relaxed);
        }
    }
}

/// The zone's pads and lifts, or None while they are looked for off the
/// frame. A zone with neither is ready at once.
pub(super) fn ready(
    script: &mut crate::script::Script,
    scope: &Scope,
    online: &OnlineState,
    body: PlayerBody,
    world: &CollisionWorld,
    (meshes, mesh): (&ZoneNavMesh, &Arc<NavMesh>),
    models: Option<&crate::doors::Models>,
) -> Option<Ways> {
    let lines = online.world().zone_pads();
    let pads = online
        .regions
        .zone_lines()
        .any(|line| lands(lines, line, Vec3::ZERO).is_some());
    let floors = meshes.floors(&scope.zone).filter(|_| pads);
    let doors = online.world().doors();
    let lifts: Vec<u8> = doors
        .entries()
        .keys()
        .copied()
        .filter(|id| doors.is_rideable_lift(*id))
        .collect();
    if floors.is_none() && lifts.is_empty() {
        script.carried = None;
        return Some(Ways::default());
    }
    let key = Key {
        scope: scope.clone(),
        mesh: meshes.generation(),
        lines: online.world().zone_line_zones_revision(),
        lifts: lifts
            .iter()
            .flat_map(|id| doors.lift_movers(*id))
            .map(|door| Door {
                action: None,
                ..door.clone()
            })
            .collect(),
        modeled: lifts
            .iter()
            .map(|id| {
                models.is_some_and(|models| {
                    let model = crate::doors::model_key(&doors.entries()[id].model);
                    models.0.contains_key(&model)
                })
            })
            .collect(),
        size: [body.feet_offset, body.height],
    };
    if script
        .carried
        .as_ref()
        .is_none_or(|carried| carried.key != key)
    {
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancellation = Arc::clone(&cancelled);
        let lifts: Vec<(Lift, Vec<Vec3>)> = lifts
            .iter()
            .filter_map(|id| {
                let switches = doors
                    .lift_movers(*id)
                    .skip(1)
                    .map(|door| Vec3::from_array(eq_client_core::render_position(door.position)));
                Some((crate::doors::lift(models?, doors, *id)?, switches.collect()))
            })
            .collect();
        let (regions, lines, mesh) = (online.regions.clone(), lines.clone(), Arc::clone(mesh));
        // A door that opens doesn't stand between a lift and its landing.
        let opened = world.without_doors(&openable_doors(online));
        let task = AsyncComputeTaskPool::get_or_init(TaskPool::new).spawn(async move {
            Ways {
                pads: floors.map_or_else(Arc::default, |floors| {
                    let stand = body.feet_offset;
                    find(&regions, &lines, &floors, &opened, stand, &cancellation)
                }),
                lifts: lifts
                    .iter()
                    .flat_map(|(lift, switches)| {
                        lift.links(&mesh, &opened, switches, body.height, &cancellation)
                    })
                    .collect(),
            }
        });
        script.carried = Some(Carried {
            key,
            found: Found::Finding { cancelled, task },
        });
    }
    let carried = script.carried.as_mut().expect("started above");
    if let Found::Finding { task, .. } = &mut carried.found {
        let ways = block_on(poll_once(task))?;
        bevy::log::info!(
            pad_entrances = ways.pads.len(),
            lift_rides = ways.lifts.len(),
            "Script walk found the zone's pads and lifts"
        );
        carried.found = Found::Ready(ways);
    }
    match &carried.found {
        Found::Ready(ways) => Some(ways.clone()),
        Found::Finding { .. } => None,
    }
}

/// Every place on `floors` where a walker enters a pad, with where it lands.
fn find(
    regions: &ZoneRegions,
    lines: &PadLines,
    floors: &[[[f32; 3]; 3]],
    world: &CollisionWorld,
    stand: f32,
    cancelled: &AtomicBool,
) -> Arc<[PadLink]> {
    regions
        .zone_line_floor_points(
            floors,
            stand,
            |line| lands(lines, line, Vec3::ZERO).is_some(),
            &|| cancelled.load(Ordering::Relaxed),
        )
        .into_iter()
        .map(Vec3::from_array)
        .filter_map(|feet| {
            let origin = feet + Vec3::Y * stand;
            let line = regions.zone_line_at(origin.to_array())?;
            world.pad_link(feet, lands(lines, line, origin)?, stand)
        })
        .collect()
}

/// Where a player whose origin enters `line` at `origin` comes out.
fn lands(lines: &PadLines, line: ZoneLine, origin: Vec3) -> Option<Vec3> {
    let entry: WorldPosition = eq_client_core::world_position(origin.to_array(), 0.0);
    lines
        .landing(&line_destination(line), entry)
        .map(|landing| Vec3::from_array(eq_client_core::render_position(landing)))
}
