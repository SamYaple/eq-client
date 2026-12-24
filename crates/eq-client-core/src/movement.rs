//! Conservative ground locomotion and continuous collision queries.

mod airborne;
mod body_response;
pub use body_response::BodyRoomRefusal;
mod body;
mod body_sphere;
pub use body_sphere::BodySphere;
mod bridges;
mod carrier_filter;
use carrier_filter::SweepPurpose;
#[cfg(test)]
mod carrier_walls;
mod choices;
mod facing;
mod falls;
mod flight;
pub mod frame;
mod ground;
pub use ground::{GroundMotion, Push};
mod headroom;
pub use headroom::{HeadroomBounds, HeadroomHit, HeadroomProbe};
mod instances;
mod jesus_mode;
pub mod keys;
mod ladder;
mod library;
pub use instances::CollisionInstance;
use instances::Surface;
pub use ladder::smooth as smooth_ladder;
mod leap;
pub use leap::Leap;
mod lift;
mod liquids;
mod navigator;
mod swim_scene;
pub use swim_scene::SwimCollision;
mod observations;
pub use observations::{ContactReport, MotionObservation};
pub mod navmesh;
mod pace;
mod pad;
mod path;
pub mod physics;
mod route;
mod sphere_contact;
mod surface;
mod swimming;
mod terrain_cache;
pub use airborne::{
    AirborneController, ArrivalFloor, Landing, MotionStep, PROVISIONAL_PHYSICS, VerticalPhysics,
};
pub use choices::{offered_options, options};
use eq_network_game::doors::titanium::Solidity;
pub use eq_network_game::movement::{
    CARRIER_REACH, CarrierSample, Carriers, MotionAnswer, MotionCommand, MovementOptions,
    MovementPath, MovementPoint, PostureOptions, RunSpeedMultiplier, carrier_local, carrier_world,
};
/// The session guard's own limits, which the host paces its samples by.
pub use eq_network_game::movement::{FRAME_CAP, MAX_SAMPLE_INTERVAL, MIN_SAMPLE_INTERVAL};
pub use eq_network_game::movement::{
    SHORELINE_COOLDOWN, SHORELINE_FRAME_MILLIS, SHORELINE_FRAMES, ShorelineFrame, ShorelineStroke,
    ShorelineTrace, ShorelineVelocity,
};
pub use eq_network_game::movement::{
    SwimBasis, SwimControl, SwimControls, SwimInput, SwimSceneHandle, SwimSceneMotion,
};
pub use falls::{DEEPEST_DROP, HARMLESS_DROP, fall_damage};
pub use lift::{Lift, LiftEnd, LiftLink, Lifts};
use liquids::LiquidGuard;
pub use liquids::{GuardView, Liquid, Liquids, SurfaceRegion};
pub use navigator::{
    Ducked, Fallback, GridNavigator, Ledges, Navigator, Passage, Planned, Refusals, RouteSearch,
    Scope, SearchRequest,
};
pub use pace::{ANIMATION_UNITS_PER_SECOND, record_speed, runs};
pub use pad::{PadArrival, PadLink};
pub use path::{PathProgress, PathSearch};
pub use route::{Background, Route, RouteStep, SearchTiming};
pub use surface::{HopLook, SurfaceClock, SurfaceDecline, SurfacePlan, SurfaceStroke};
pub use swimming::{LiquidContact, ShorelineStep, SwimDepth};
pub use terrain_cache::TerrainCache;

#[derive(Clone, Copy)]
enum Support {
    /// Ground under every stride, within a riser up or down.
    Required,
    /// Standing on the ground as the airborne controller walks: a stride
    /// keeps the feet on a floor no more than `drop` below them, and past
    /// it moves across at their height, leaving the drop to the fall. It
    /// steps up onto a floor no more than `climb` above them, and the whole
    /// walk (one step's) rises no further. In the programs a step stands
    /// the feet on the first surface the floor sweep from the origin meets
    /// (read 6.344); what stops a move short of that is their horizontal
    /// collision, a sphere swept a lift height above the origin, which this
    /// client still makes with its own capsule, never letting the player
    /// past what the capsule meets (6.344 remainder: the capsule against the
    /// raised sphere, the engine's slide or stop, TAKP's twin of 0x48acef,
    /// the model's own step value).
    Optional { drop: f32, climb: f32 },
    /// In the air: no ground is kept, and a face whose top is no more than
    /// `clear` above the feet doesn't stop the move, which steps onto that
    /// top instead (the program's raised sweep, read R42; 6.484).
    Airborne { clear: f32 },
}

struct LavaContact;

pub use eq_network_game::movement::{
    Carried, EQMAC_FALL_SPEED, MAX_FALL_SPEED, MAX_GROUNDED_STEP, PROGRAM_STEP_SECONDS,
    SwimCalibration, ZBetween, between_reports, carry, climb_reach, program_steps, swim_speed,
    water,
};
use glam::Vec3;
use parry3d::{
    math::{Pose, Vector},
    query::{PointQuery, Ray, ShapeCastOptions},
    shape::{Capsule, Shape, TriMesh},
};
use std::sync::Arc;

/// How far the collision capsule's base floats above the feet, so floors, stairs
/// and uneven ground never register as walls.
const LIFT: f32 = 0.85;

/// The collision capsule's radius.
const CAPSULE_RADIUS: f32 = 0.4;

/// Radius of the ordinary collision capsule used by local movement.
#[must_use]
pub const fn capsule_radius() -> f32 {
    CAPSULE_RADIUS
}
/// How far a sweep stops short of what it hits.
const SKIN: f32 = 0.03;
/// How far from the capsule's centre the ground under it is sampled.
const SUPPORT_SPREAD: f32 = 0.4;
const SUPPORT_UP: f32 = 0.01;
const SUPPORT_DOWN: f32 = 0.05;
const SUPPORT_OFFSETS: [(f32, f32); 9] = [
    (0.0, 0.0),
    (SUPPORT_SPREAD, 0.0),
    (-SUPPORT_SPREAD, 0.0),
    (0.0, SUPPORT_SPREAD),
    (0.0, -SUPPORT_SPREAD),
    (0.282_842_7, 0.282_842_7),
    (-0.282_842_7, 0.282_842_7),
    (0.282_842_7, -0.282_842_7),
    (-0.282_842_7, -0.282_842_7),
];
/// How far across the ground from the feet any one movement probe reaches,
/// beyond the distance moved: the capsule with its skin, or the ground
/// samples around it.
pub(super) const BODY_REACH: f32 = if CAPSULE_RADIUS + SKIN > SUPPORT_SPREAD {
    CAPSULE_RADIUS + SKIN
} else {
    SUPPORT_SPREAD
};

/// The character's collision capsule at `feet`, floating `LIFT` above them.
fn body(feet: Vec3, height: f32) -> (Pose, Capsule) {
    body_from(feet, LIFT, height)
}

/// [`body`] with its top where it is and its base `base` over the feet, or
/// as near that as leaves it a capsule.
fn body_from(feet: Vec3, base: f32, height: f32) -> (Pose, Capsule) {
    let radius = CAPSULE_RADIUS;
    let raise = (base - LIFT).min(height - 2.0 * radius).max(0.0);
    let half = (height - raise) * 0.5;
    let center = feet + Vec3::Y * (half + LIFT + raise);
    (
        Pose::translation(center.x, center.y, center.z),
        Capsule::new_y(half - radius, radius),
    )
}

/// Maps the program's ducked room onto this client's capsule. The need,
/// margin and zero ducked lift are read on Titanium and Mac; using a capsule
/// with its existing radius and base lift is ours, stricter than their shape.
/// The top never falls below either that room or S plus the host's estimated
/// native sphere radius. That estimate is distinct from the unchanged capsule
/// width and is supplied from the same source as the standing-sweep estimate.
#[must_use]
pub fn ducked_height(
    stand_height: f32,
    room: f32,
    sphere_radius: f32,
    standing_height: f32,
) -> f32 {
    if !stand_height.is_finite()
        || !room.is_finite()
        || !sphere_radius.is_finite()
        || sphere_radius < 0.0
    {
        return standing_height;
    }
    (room.max(stand_height + sphere_radius) - LIFT).max(1.0_f32.max(2.0 * CAPSULE_RADIUS))
}

/// Shared solid geometry accelerated by Parry's triangle-mesh BVH.
pub struct CollisionMesh {
    mesh: TriMesh,
}

impl CollisionMesh {
    fn overlaps(&self, pose: &Pose, capsule: &dyn Shape) -> bool {
        library::contact(pose, capsule, (&Pose::IDENTITY, &self.mesh), 0.0)
            .ok()
            .flatten()
            .is_some_and(|contact| contact.dist < 0.0)
            || library::overlap(pose, capsule, (&Pose::IDENTITY, &self.mesh)).unwrap_or(false)
    }

    /// Builds reusable geometry from already transformed, Y-up solid triangles.
    ///
    /// # Errors
    /// Rejects empty geometry, excessive vertex counts, and invalid meshes.
    pub fn new(triangles: impl IntoIterator<Item = [[f32; 3]; 3]>) -> Result<Self, String> {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for triangle in triangles {
            if triangle.iter().flatten().any(|v| !v.is_finite()) {
                return Err("non-finite collision triangle".into());
            }
            let base = u32::try_from(vertices.len()).map_err(|_| "too many collision vertices")?;
            if base > u32::MAX - 3 {
                return Err("too many collision vertices".into());
            }
            vertices.extend(triangle.map(Vector::from_array));
            indices.push([base, base + 1, base + 2]);
        }
        TriMesh::new(vertices, indices)
            .map(|mesh| Self { mesh })
            .map_err(|error| error.to_string())
    }
}

/// What a body sweep touched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Obstacle {
    /// The zone's own geometry.
    Terrain,
    /// A ladder of the zone's.
    Ladder,
    /// A door, by its id.
    Door(u8),
    /// A placed obstacle that belongs to no door.
    Static,
    /// A carrier spawn's model, by its spawn id.
    Carrier(u16),
}

/// The first wall a body sweep meets, for diagnostics.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    /// What was met.
    pub obstacle: Obstacle,
    /// The contact normal on the body, in render axes.
    pub normal: Vec3,
    /// The fraction of the sweep reached before contact.
    pub time_of_impact: f32,
}

/// A placed obstacle: the door it belongs to, if any, its mesh, and how
/// solid it is.
type Obstruction = (Option<u8>, Arc<CollisionMesh>, Solidity);

/// Only the pose that actually swung into this route's starting capsule.
#[derive(Clone)]
struct LeafExit {
    id: u8,
    origin: Vec3,
    mesh: Arc<CollisionMesh>,
}

impl LeafExit {
    fn overlaps(&self, world: &CollisionWorld, feet: Vec3, height: f32) -> bool {
        if !feet.is_finite() || !height.is_finite() || height < 1.0 {
            return false;
        }
        // An updated pose or replacement under the same door ID ends the exit.
        if !world.obstacles.iter().any(|(id, mesh, solid)| {
            *id == Some(self.id) && solid.wall && Arc::ptr_eq(mesh, &self.mesh)
        }) {
            return false;
        }
        let (pose, shape) = world.query_body(feet, height);
        self.mesh.overlaps(&pose, shape.as_ref())
    }

    fn released(&self, world: &CollisionWorld, feet: Vec3, height: f32) -> Option<CollisionWorld> {
        world.releasing_doors(feet, height, |id, mesh| {
            id == self.id && Arc::ptr_eq(mesh, &self.mesh)
        })
    }

    fn near(&self, feet: Vec3) -> bool {
        // The first grid edge can be diagonal. Never borrow the release to
        // travel along the inside of a leaf beyond that first neighbourhood.
        (feet - self.origin).with_y(0.0).length_squared() <= 2.0 * path::CELL.powi(2)
    }
}

// Identity follows this installation of the terrain, even when another entry
// can reuse its immutable index. Cloning a world retains the identity used by
// swim and surface continuity checks.
struct Terrain {
    mesh: Arc<TriMesh>,
}

/// Zone geometry without the models separately placed in it. An object-only
/// zone has no terrain triangles, but can still contain doors or carriers.
#[derive(Clone)]
pub struct ZoneTerrain(Option<Arc<Terrain>>);

impl ZoneTerrain {
    /// Indexes the zone's own solid triangles for player movement.
    ///
    /// # Errors
    /// Returns an error if the supplied nonempty geometry cannot be indexed.
    pub fn new(triangles: &[[[f32; 3]; 3]]) -> Result<Self, String> {
        if triangles.is_empty() {
            return Ok(Self(None));
        }
        let mesh = CollisionMesh::new(triangles.iter().copied())?.mesh;
        Ok(Self::indexed(Arc::new(mesh)))
    }

    fn indexed(mesh: Arc<TriMesh>) -> Self {
        Self(Some(Arc::new(Terrain { mesh })))
    }
}

/// Static zone geometry plus replaceable nearby obstacles, and the zone's
/// water and lava where they are known. A clone shares all of it, so a
/// snapshot for another thread costs a few reference counts.
#[derive(Clone)]
pub struct CollisionWorld {
    /// Optional, per-trial observations; never part of geometry or movement rules.
    observation: Option<MotionObservation>,
    terrain: Option<Arc<Terrain>>,
    route_exit: Option<LeafExit>,
    /// Each obstacle with the door it belongs to, if any, and whether it
    /// holds the player up and stops them walking.
    obstacles: Arc<[Obstruction]>,
    /// Drawbridges' colliders as they lie lowered (see [`Self::set_bridges`]).
    bridges: Arc<[(u8, Arc<CollisionMesh>)]>,
    /// Which of the terrain's triangles are ladders' (see [`ladder`]).
    ladders: Arc<[std::ops::Range<u32>]>,
    /// Actual model geometry of nearby received carrier spawns.
    spawn_obstacles: Arc<[(u16, CollisionInstance)]>,
    liquids: Option<Arc<dyn Liquids>>,
    /// The zone's liquids as the player's own moves meet them, where they
    /// differ: the Titanium program swims lava (R49-26), so its walks,
    /// falls and strokes enter lava as water, while routes this client
    /// chooses keep [`Self::liquids`] and refuse it.
    own_liquids: Option<Arc<dyn Liquids>>,
    /// The zone's regions for the body's own region read, where the zone
    /// marks no liquid and so has no [`Self::liquids`].
    body_regions: Option<Arc<dyn Liquids>>,
    liquid_support: bool,
    swim_origin: Option<f32>,
    /// A per-move shape override; liquid probes still receive their original
    /// body height and origin. Never part of the static navigation world.
    body: body::Body,
    titanium_walking_origin: Option<f32>,
}

impl CollisionWorld {
    /// Builds the immutable part of a collision world.
    ///
    /// # Errors
    /// Rejects empty geometry, excessive vertex counts, and invalid meshes.
    pub fn new(triangles: impl IntoIterator<Item = [[f32; 3]; 3]>) -> Result<Self, String> {
        let mesh = CollisionMesh::new(triangles)?.mesh;
        Ok(Self::indexed(Arc::new(mesh)))
    }

    fn indexed(mesh: Arc<TriMesh>) -> Self {
        Self {
            terrain: Some(Arc::new(Terrain { mesh })),
            obstacles: Arc::new([]),
            bridges: Arc::new([]),
            ladders: Arc::new([]),
            spawn_obstacles: Arc::new([]),
            liquids: None,
            own_liquids: None,
            body_regions: None,
            liquid_support: false,
            swim_origin: None,
            body: body::Body::default(),
            titanium_walking_origin: None,
            observation: None,
            route_exit: None,
        }
    }

    /// A movement snapshot with the selected static geometry and only the
    /// doors that should still collide (such as lifts). Dynamic carriers and
    /// liquid regions retain their ordinary geometry and identity.
    #[must_use]
    pub fn for_object_passthrough(
        &self,
        terrain: Option<&ZoneTerrain>,
        keep_door: impl Fn(u8) -> bool,
    ) -> Self {
        let mut view = self.clone();
        if let Some(terrain) = terrain {
            view.terrain.clone_from(&terrain.0);
            view.ladders = Arc::new([]);
        }
        if self
            .obstacles
            .iter()
            .any(|(id, ..)| id.is_some_and(|id| !keep_door(id)))
        {
            view.obstacles = self
                .obstacles
                .iter()
                .filter(|(id, ..)| id.is_none_or(&keep_door))
                .cloned()
                .collect();
        }
        view
    }

    fn same_terrain(&self, other: &Self) -> bool {
        match (&self.terrain, &other.terrain) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }

    fn terrain_surface(&self) -> Option<Surface<'_>> {
        self.terrain.as_ref().map(|terrain| Surface {
            mesh: &terrain.mesh,
            pose: Pose::IDENTITY,
        })
    }

    /// Uses a posture's collision height without changing liquid/head probes,
    /// the origin, capsule radius or the base lift. Invalid heights leave the
    /// shape unchanged. The caller keeps this snapshot local to its move.
    #[must_use]
    pub fn with_collision_height(mut self, height: f32) -> Self {
        self.body
            .set_height((height.is_finite() && height >= 1.0).then_some(height));
        self
    }

    /// Lets the capsule pass over whatever stands less than `clears` over the
    /// feet, as a program's raised body does. Its top stays where it is, and
    /// a height under the capsule's own base changes nothing.
    #[must_use]
    pub fn with_low_clearance(mut self, clears: f32) -> Self {
        self.body.set_clears((clears > LIFT).then_some(clears));
        self
    }

    /// Uses Titanium's ordinary walking object filter for lateral strides.
    /// The caller keeps this view local to its dry walking move and supplies
    /// the actor origin above its feet for the separate ceiling query.
    /// An invalid offset keeps NPC carrier walls enabled.
    #[must_use]
    pub fn with_titanium_walking(mut self, feet_offset: f32) -> Self {
        self.titanium_walking_origin =
            (feet_offset.is_finite() && feet_offset >= 0.0).then_some(feet_offset);
        self
    }

    /// Replaces dynamic obstacles without rebuilding the zone's acceleration structure.
    pub fn set_obstacles(&mut self, obstacles: Vec<Arc<CollisionMesh>>) {
        self.obstacles = obstacles
            .into_iter()
            .map(|mesh| (None, mesh, Solidity::BOTH))
            .collect();
    }

    /// Replaces dynamic obstacles with doors' colliders, each with its door id,
    /// so a route search can tell which door stands in its way, and its
    /// solidity: a door the floor sweep skips holds no one up, and one the
    /// wall contact skips stops no one.
    pub fn set_door_obstacles(&mut self, doors: Vec<(u8, Arc<CollisionMesh>)>) {
        self.set_door_obstacles_with(
            doors
                .into_iter()
                .map(|(id, mesh)| (id, mesh, Solidity::BOTH))
                .collect(),
        );
    }

    /// Replaces the door colliders, each solid only where its rule says: on
    /// Titanium most doors are walls nobody stands on, and a few types are
    /// neither (see [`crate::doors::Solidity::of`]).
    pub fn set_door_obstacles_with(&mut self, doors: Vec<(u8, Arc<CollisionMesh>, Solidity)>) {
        self.obstacles = doors
            .into_iter()
            .map(|(id, mesh, solidity)| (Some(id), mesh, solidity))
            .collect();
    }

    /// Replaces carrier colliders independently of doors. Their floor sweep
    /// identifies the spawn underfoot; no generic NPC gains collision.
    pub fn set_spawn_obstacles(&mut self, spawns: Vec<(u16, Arc<CollisionMesh>)>) {
        self.spawn_obstacles = spawns
            .into_iter()
            .map(|(id, mesh)| (id, CollisionInstance::identity(mesh)))
            .collect();
    }

    /// Whether this carrier's collider is loaded.
    #[must_use]
    pub fn has_spawn(&self, id: u16) -> bool {
        self.spawn_obstacles.iter().any(|(spawn, _)| *spawn == id)
    }

    /// Replaces carrier placements while sharing their authored geometry and
    /// acceleration structures. No triangles are rebuilt to move an instance.
    pub fn set_spawn_instances(&mut self, spawns: Vec<(u16, CollisionInstance)>) {
        self.spawn_obstacles = spawns.into();
    }

    /// The same world with these doors' colliders left out, sharing its
    /// geometry, as if they stood open.
    #[must_use]
    pub fn without_doors(&self, doors: &[u8]) -> Self {
        Self {
            terrain: self.terrain.clone(),
            obstacles: self
                .obstacles
                .iter()
                .filter(|(door, ..)| door.is_none_or(|door| !doors.contains(&door)))
                .cloned()
                .collect(),
            bridges: self.bridges.clone(),
            ladders: self.ladders.clone(),
            spawn_obstacles: self.spawn_obstacles.clone(),
            liquids: self.liquids.clone(),
            own_liquids: self.own_liquids.clone(),
            body_regions: self.body_regions.clone(),
            liquid_support: self.liquid_support,
            swim_origin: self.swim_origin,
            body: self.body,
            titanium_walking_origin: self.titanium_walking_origin,
            observation: self.observation.clone(),
            route_exit: self.route_exit.clone(),
        }
    }

    /// The same world keeping only the obstacles that come within `reach` of
    /// `center` across the ground, sharing its geometry. Any movement that
    /// stays within `reach` of `center` meets exactly what it would in the
    /// whole world.
    #[must_use]
    pub fn near(&self, center: Vec3, reach: f32) -> Self {
        Self {
            terrain: self.terrain.clone(),
            obstacles: self
                .obstacles
                .iter()
                .filter(|(_, mesh, _)| {
                    let bounds = mesh.mesh.local_aabb();
                    center.x >= bounds.mins.x - reach
                        && center.x <= bounds.maxs.x + reach
                        && center.z >= bounds.mins.z - reach
                        && center.z <= bounds.maxs.z + reach
                })
                .cloned()
                .collect(),
            bridges: self.bridges.clone(),
            ladders: self.ladders.clone(),
            spawn_obstacles: self.spawn_obstacles.clone(),
            liquids: self.liquids.clone(),
            own_liquids: self.own_liquids.clone(),
            body_regions: self.body_regions.clone(),
            liquid_support: self.liquid_support,
            swim_origin: self.swim_origin,
            body: self.body,
            titanium_walking_origin: self.titanium_walking_origin,
            observation: self.observation.clone(),
            route_exit: self.route_exit.clone(),
        }
    }

    /// The zone's own triangles, without the obstacles, as a zone's mesh is
    /// built from them.
    #[must_use]
    pub fn terrain_triangles(&self) -> Vec<[[f32; 3]; 3]> {
        let Some(terrain) = &self.terrain else {
            return Vec::new();
        };
        let mesh = &terrain.mesh;
        let vertices = mesh.vertices();
        mesh.indices()
            .iter()
            .map(|triangle| triangle.map(|i| vertices[i as usize].into()))
            .collect()
    }

    /// Door definitions whose geometry is present for route planning. Hinge motion
    /// leaves membership unchanged, as do unrelated carriers.
    fn door_collider_ids(&self) -> impl Iterator<Item = u8> + '_ {
        self.obstacles.iter().filter_map(|(id, _, _)| *id)
    }

    /// Each door collider's id and bounds, low corner then high.
    #[must_use]
    pub fn door_bounds(&self) -> Vec<(u8, Vec3, Vec3)> {
        self.obstacles
            .iter()
            .filter_map(|(door, mesh, _)| {
                let (low, high) = bridges::bounds(mesh);
                Some(((*door)?, low, high))
            })
            .collect()
    }

    /// How many obstacles stand in the world, for diagnostics.
    #[must_use]
    pub fn obstacle_count(&self) -> usize {
        self.obstacles.len() + self.spawn_obstacles.len()
    }

    /// The first of these doors whose collider comes within `margin` of the box
    /// spanning `from` and `to`, or would once the door is lowered.
    #[must_use]
    pub fn door_between(&self, doors: &[u8], from: Vec3, to: Vec3, margin: f32) -> Option<u8> {
        self.doors_between(doors, from, to, margin).next()
    }

    /// The point of a door's collider nearest to `at`, as the door stands now;
    /// None where it has none here.
    #[must_use]
    pub fn door_point(&self, id: u8, at: Vec3) -> Option<Vec3> {
        let (_, mesh, _) = self.obstacles.iter().find(|(door, ..)| *door == Some(id))?;
        let near = mesh.mesh.project_local_point(at, false);
        Some(near.point)
    }

    fn meshes(&self) -> impl Iterator<Item = Surface<'_>> {
        self.terrain_surface()
            .into_iter()
            .chain(
                self.obstacles
                    .iter()
                    .map(|(_, mesh, _)| Surface::identity(mesh)),
            )
            .chain(
                self.spawn_obstacles
                    .iter()
                    .map(|(_, instance)| instance.surface()),
            )
    }

    /// The zone and the obstacles that hold the player up.
    fn floor_meshes(&self) -> impl Iterator<Item = Surface<'_>> {
        self.terrain_surface()
            .into_iter()
            .chain(
                self.obstacles
                    .iter()
                    .filter(|(.., solidity)| solidity.floor)
                    .map(|(_, mesh, _)| Surface::identity(mesh)),
            )
            .chain(
                self.spawn_obstacles
                    .iter()
                    .map(|(_, instance)| instance.surface()),
            )
    }

    /// The zone and the obstacles that stop the player walking.
    /// This world without the walls of each door the body at `feet`
    /// overlaps, if any, so the player can walk out rather than be held in
    /// every direction. Its floor still holds them up: the capsule rides
    /// above the feet, so a floor it stands on does not count.
    ///
    /// Only a door or the world moving the body can make such an overlap,
    /// never the player walking: every sweep stops `SKIN` short of a wall,
    /// so pressing or sliding into a door never releases it (see the test
    /// `pressing_or_sliding_into_a_door_never_releases_it`). The ways the body
    /// is placed without a sweep are: a door that moves into it (a lift
    /// landing around a player beside it, a hinged door swinging shut on
    /// them); the server placing it (a summon, a `#goto`, a zone-in); and a
    /// change of size beside a door. A lift's carry moves the body only where
    /// it fits, by the same clearance, so it cannot carry it into another
    /// door. The airborne controller's falls and jumps are swept like a walk.
    /// What the program does with a body a door moves into is unread
    /// (recording checklist 6.439, inferred).
    #[must_use]
    pub fn releasing_overlapped_doors(&self, feet: Vec3, height: f32) -> Option<Self> {
        self.releasing_doors(feet, height, |_, _| true)
    }

    fn releasing_doors(
        &self,
        feet: Vec3,
        height: f32,
        eligible: impl Fn(u8, &Arc<CollisionMesh>) -> bool,
    ) -> Option<Self> {
        if !feet.is_finite() || !height.is_finite() || height < 1.0 {
            return None;
        }
        let (pose, shape) = self.query_body(feet, height);
        let mut released = false;
        let obstacles = self
            .obstacles
            .iter()
            .map(|(door, mesh, solidity)| {
                let mut solidity = *solidity;
                if door.is_some_and(|id| eligible(id, mesh))
                    && solidity.wall
                    && mesh.overlaps(&pose, shape.as_ref())
                {
                    solidity.wall = false;
                    released = true;
                }
                (*door, Arc::clone(mesh), solidity)
            })
            .collect();
        released.then(|| Self {
            obstacles,
            ..self.clone()
        })
    }

    fn wall_meshes(&self) -> impl Iterator<Item = Surface<'_>> {
        self.labelled_wall_meshes().map(|(_, surface)| surface)
    }

    /// The walls, each with what it belongs to.
    fn labelled_wall_meshes(&self) -> impl Iterator<Item = (Obstacle, Surface<'_>)> {
        self.labelled_wall_meshes_for(SweepPurpose::Body)
    }

    fn labelled_wall_meshes_for(
        &self,
        purpose: SweepPurpose,
    ) -> impl Iterator<Item = (Obstacle, Surface<'_>)> {
        self.terrain_surface()
            .into_iter()
            .map(|surface| (Obstacle::Terrain, surface))
            .chain(
                self.obstacles
                    .iter()
                    .filter(|(.., solidity)| solidity.wall)
                    .map(|(door, mesh, _)| {
                        (
                            door.map_or(Obstacle::Static, Obstacle::Door),
                            Surface::identity(mesh),
                        )
                    }),
            )
            .chain(
                self.spawn_obstacles
                    .iter()
                    .filter(move |(_, instance)| self.carrier_blocks(purpose, instance))
                    .map(|(id, instance)| (Obstacle::Carrier(*id), instance.surface())),
            )
            .filter(move |(obstacle, _)| {
                !matches!(purpose, SweepPurpose::Doors) || matches!(obstacle, Obstacle::Door(_))
            })
    }

    /// What the body would touch first sweeping `delta` from `feet`, and the
    /// contact normal, for diagnostics only: movement never calls it. It
    /// sweeps the whole delta on one straight line, while the mover steps
    /// and slides in parts, so it names the first obstacle on that line,
    /// which is not always the one that stopped the move.
    #[must_use]
    pub fn first_contact(&self, feet: Vec3, delta: Vec3, height: f32) -> Option<Contact> {
        if !feet.is_finite() || !delta.is_finite() || delta.length_squared() < 1e-12 {
            return None;
        }
        self.labelled_sweep(feet, delta, height)
            .ok()
            .flatten()
            .map(|(obstacle, hit)| Contact {
                obstacle,
                normal: Vec3::from_array(hit.normal1.to_array()),
                time_of_impact: hit.time_of_impact,
            })
    }

    /// The door whose floor holds the player up at `position`, between
    /// `step_up` above it and `drop` below, if the floor found there is a
    /// door's: the floor [`Self::ground`] finds, when it is solid.
    #[must_use]
    pub fn ground_door(&self, position: Vec3, step_up: f32, drop: f32) -> Option<u8> {
        const EDGE: f32 = 0.000_1;
        let origin = Vector::from_array((position + Vec3::Y * (step_up + EDGE)).to_array());
        let ray = Ray::new(origin, -Vector::Y);
        let reach = step_up + drop + 2.0 * EDGE;
        let terrain = self
            .terrain_surface()
            .and_then(|surface| surface.cast_floor(&ray, reach));
        let (door, time) = self
            .obstacles
            .iter()
            .filter(|(door, _, solidity)| door.is_some() && solidity.floor)
            .filter_map(|(door, mesh, _)| {
                Some(((*door)?, Surface::identity(mesh).cast_floor(&ray, reach)?))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        terrain.is_none_or(|ground| time <= ground).then_some(door)
    }

    /// The carrier whose actual model floor wins the ordinary downward
    /// floor probe. Terrain and door floors keep priority when higher.
    #[must_use]
    pub fn ground_spawn(&self, position: Vec3, step_up: f32, drop: f32) -> Option<u16> {
        self.spawn_floor(position, step_up, drop).map(|(id, _)| id)
    }

    /// The carrier [`Self::ground_spawn`] finds, with the height of the
    /// floor it holds the footprint up at.
    #[must_use]
    pub fn spawn_floor(&self, position: Vec3, step_up: f32, drop: f32) -> Option<(u16, f32)> {
        const EDGE: f32 = 0.000_1;
        let supported = self.support_height(position, step_up, drop)?;
        for (x, z) in SUPPORT_OFFSETS {
            let sample = position + Vec3::new(x, step_up + EDGE, z);
            let ray = Ray::new(Vector::from_array(sample.to_array()), -Vector::Y);
            for (id, instance) in self.spawn_obstacles.iter() {
                if let Some(time) = instance
                    .surface()
                    .cast_floor(&ray, step_up + drop + 2.0 * EDGE)
                    && (sample.y - time - supported).abs() <= EDGE
                {
                    return Some((*id, supported));
                }
            }
        }
        None
    }

    /// [`Self::spawn_floor`], keeping the carrier a rider is linked to: while
    /// the first floor straight down under any part of the footprint is
    /// still `current`'s, it stays the link, with the height of the highest
    /// such floor, though another carrier's floor stands higher or level
    /// under the rest. Only once no part of the footprint meets it does
    /// the link go to whichever floor [`Self::spawn_floor`] finds. So a
    /// ship passing alongside never takes the rider off the deck it stands
    /// on. The program's choice between two carriers is unread: this is
    /// inferred, and the stricter side (6.611).
    ///
    /// Ground that is no carrier's ends the link once the feet stand on it:
    /// the program links only the first floor under the feet (0x48a0fc,
    /// 0x42cf54), so a rider who has stepped onto a dock is not kept by the
    /// part of the footprint that still overhangs the deck below.
    #[must_use]
    pub fn spawn_floor_keeping(
        &self,
        position: Vec3,
        step_up: f32,
        drop: f32,
        current: Option<u16>,
    ) -> Option<(u16, f32)> {
        const EDGE: f32 = 0.000_1;
        // How far over a floor the feet still stand on it: the on-ground band.
        const STANDING: f32 = 0.5;
        let ashore = || {
            let origin = position + Vec3::Y * (step_up + EDGE);
            let ray = Ray::new(Vector::from_array(origin.to_array()), -Vector::Y);
            let reach = step_up + drop + 2.0 * EDGE;
            let fixed = self
                .terrain_surface()
                .into_iter()
                .chain(
                    self.obstacles
                        .iter()
                        .filter(|(.., solidity)| solidity.floor)
                        .map(|(_, mesh, _)| Surface::identity(mesh)),
                )
                .filter_map(|mesh| mesh.cast_floor(&ray, reach))
                .min_by(f32::total_cmp);
            let carried = self
                .spawn_obstacles
                .iter()
                .filter_map(|(_, instance)| instance.surface().cast_floor(&ray, reach))
                .min_by(f32::total_cmp);
            fixed.is_some_and(|fixed| {
                fixed <= step_up + EDGE + STANDING && carried.is_none_or(|deck| fixed < deck - EDGE)
            })
        };
        let kept = current.filter(|_| !ashore()).and_then(|current| {
            let (_, instance) = self.spawn_obstacles.iter().find(|(id, _)| *id == current)?;
            SUPPORT_OFFSETS
                .into_iter()
                .filter_map(|(x, z)| {
                    let sample = position + Vec3::new(x, step_up + EDGE, z);
                    let ray = Ray::new(Vector::from_array(sample.to_array()), -Vector::Y);
                    let reach = step_up + drop + 2.0 * EDGE;
                    let time = instance.surface().cast_floor(&ray, reach)?;
                    let first = self
                        .floor_meshes()
                        .filter_map(|mesh| mesh.cast_floor(&ray, reach))
                        .min_by(f32::total_cmp)?;
                    (time <= first + EDGE).then_some(sample.y - time)
                })
                .max_by(f32::total_cmp)
                .map(|height| (current, height))
        });
        kept.or_else(|| self.spawn_floor(position, step_up, drop))
    }

    /// Returns the nearest solid obstruction along a normalized viewing ray.
    pub fn ray_distance(&self, origin: Vec3, direction: Vec3, max_distance: f32) -> Option<f32> {
        if !origin.is_finite()
            || !direction.is_finite()
            || !max_distance.is_finite()
            || max_distance <= 0.0
            || (direction.length_squared() - 1.0).abs() > 0.001
        {
            return None;
        }
        let ray = Ray::new(
            Vector::from_array(origin.to_array()),
            Vector::from_array(direction.to_array()),
        );
        self.meshes()
            .filter_map(|mesh| mesh.cast_ray(&ray, max_distance, false))
            .min_by(f32::total_cmp)
    }

    /// Finds nearby ground, never a roof above the permitted step height: the
    /// first surface straight down from `step_up` above `position`, down to
    /// `drop` below it, at any angle. Both generations' programs find a floor
    /// so and their on-ground test compares
    /// heights only (Titanium 0x48a0fc and 0x48a2f4, `EQMac` 0x4b3a84 and
    /// 0x50ba07; read, Decompile R-s, 11-01), so a face too steep to have
    /// been floor before is floor at its height. The Titanium floor query
    /// skips downward-facing faces (read 0x10185790 / 0x10192400, 6.651);
    /// the same eligibility on Mac is inferred. They sweep a sphere down
    /// where this casts a ray (checklist 6.336).
    pub fn ground(&self, position: Vec3, step_up: f32, drop: f32) -> Option<f32> {
        self.solid_ground(position, step_up, drop)
            .into_iter()
            .chain(self.liquid_ground(position, step_up, drop))
            .max_by(f32::total_cmp)
    }

    fn solid_ground(&self, position: Vec3, step_up: f32, drop: f32) -> Option<f32> {
        self.solid_ground_using(position, step_up, drop, |surface, ray, reach| {
            surface
                .cast_floor(ray, reach)
                .map(|time| ray.origin.y - time)
        })
    }

    fn solid_ground_using<'world>(
        &'world self,
        position: Vec3,
        step_up: f32,
        drop: f32,
        height: impl Fn(Surface<'world>, &Ray, f32) -> Option<f32>,
    ) -> Option<f32> {
        // Both window edges are inclusive: the ray starts a hair above the top one,
        // since a ray starting on a surface can miss it, and runs a hair past the
        // bottom one, since mesh traversal can discard an endpoint contact.
        const EDGE: f32 = 0.000_1;
        let origin = Vector::from_array((position + Vec3::Y * (step_up + EDGE)).to_array());
        let ray = Ray::new(origin, -Vector::Y);
        let floor = self
            .floor_meshes()
            .filter_map(|mesh| height(mesh, &ray, step_up + drop + 2.0 * EDGE))
            .max_by(f32::total_cmp)?;
        (floor >= position.y - drop - EDGE && floor <= position.y + step_up + EDGE)
            .then(|| floor.clamp(position.y - drop, position.y + step_up))
    }

    /// Finds the floor nearest `position`'s height between `step_up` above
    /// it and `drop` below, each surface straight down at any angle, as
    /// [`Self::ground`] takes one. Where floors are stacked in that window,
    /// as a bridge over the ground, the one closest to `position` wins, not
    /// simply the highest.
    pub fn nearest_ground(&self, position: Vec3, step_up: f32, drop: f32) -> Option<f32> {
        // The window's edges are inclusive, as in `ground`; each next ray
        // starts a hair under the surface the last one met.
        const EDGE: f32 = 0.000_1;
        const SURFACES: usize = 32;
        let bottom = position.y - drop - EDGE;
        let mut from = position.y + step_up + EDGE;
        let mut nearest: Option<f32> = None;
        for _ in 0..SURFACES {
            if from <= bottom {
                break;
            }
            let origin = Vector::from_array(Vec3::new(position.x, from, position.z).to_array());
            let Some(time) = self
                .floor_meshes()
                .filter_map(|mesh| {
                    mesh.cast_floor(&Ray::new(origin, -Vector::Y), from - bottom + EDGE)
                })
                .min_by(f32::total_cmp)
            else {
                break;
            };
            let met = from - time;
            if met < bottom {
                break;
            }
            let floor = met.clamp(position.y - drop, position.y + step_up);
            if nearest.is_none_or(|best| (floor - position.y).abs() < (best - position.y).abs()) {
                nearest = Some(floor);
            }
            from = met - EDGE;
        }
        nearest
    }

    /// Legacy point-ray geometric diagnostic, not the active movement or
    /// posture policy (see [`Self::probe_headroom`]). Support has the ordinary
    /// floor rules; the upward ray takes
    /// authored ceiling fronts, including carriers (Titanium 0x43a0a0).
    /// Rays approximate the native floor and model-radius sphere probes.
    /// Missing and unusable surfaces collapse to unknown in this diagnostic.
    #[must_use]
    pub fn headroom_bounds(&self, origin: Vec3) -> Option<(f32, f32)> {
        const REACH: f32 = 32_767.0;
        if !origin.is_finite() {
            return None;
        }
        let floor = self.solid_ground(origin, 0.0, REACH)?;
        let ceiling = self.ceiling(origin)?;
        (ceiling > floor).then_some((floor, ceiling))
    }

    /// Shared by movement and ordinary posture, including the latter's
    /// extra ceiling-minus-origin test. Titanium 0x43a0a0 keeps carrier
    /// fronts and excludes doors; the same eligibility on Mac is inferred.
    fn ceiling(&self, origin: Vec3) -> Option<f32> {
        const REACH: f32 = 32_767.0;
        let up = Ray::new(Vector::from_array(origin.to_array()), Vector::Y);
        self.labelled_wall_meshes()
            .filter(|(obstacle, _)| !matches!(obstacle, Obstacle::Door(_)))
            .filter_map(|(_, mesh)| mesh.cast_ceiling(&up, REACH))
            .min_by(f32::total_cmp)
            .map(|distance| origin.y + distance)
    }

    /// Strict point-ray room diagnostic. Missing or unusable bounds pass
    /// here; active headroom uses [`HeadroomProbe::fits`] to distinguish them.
    #[must_use]
    pub fn headroom(&self, origin: Vec3, room: f32) -> bool {
        !room.is_finite()
            || self
                .headroom_bounds(origin)
                .is_none_or(|(floor, ceiling)| floor + room < ceiling)
    }

    /// Legacy point-ray posture-clearance diagnostic: strict room, then
    /// ceiling minus origin at least S. The active transition policy uses
    /// [`Self::probe_headroom`] and the generation's distinct missing rules.
    #[must_use]
    pub fn posture_clearance(&self, origin: Vec3, stand_height: f32, room: f32) -> bool {
        const REACH: f32 = 32_767.0;
        if !origin.is_finite() || !stand_height.is_finite() || !room.is_finite() {
            return false;
        }
        let Some(ceiling) = self.ceiling(origin) else {
            return true;
        };
        let fits = self
            .solid_ground(origin, 0.0, REACH)
            .is_none_or(|floor| ceiling <= floor || ceiling - floor > room);
        fits && ceiling - origin.y >= stand_height
    }

    /// Signed distance from the character's collision capsule to the nearest solid
    /// within `range`; a negative value is how deep the capsule overlaps it.
    pub fn clearance(&self, feet: Vec3, height: f32, range: f32) -> Option<f32> {
        if !feet.is_finite()
            || !height.is_finite()
            || height < 1.0
            || !range.is_finite()
            || range < 0.0
        {
            self.observe_unknown();
            return None;
        }
        if self.body.sphere().is_some() {
            let (pose, shape) = self.query_body(feet, height);
            self.wall_meshes()
                .filter_map(|mesh| {
                    let result =
                        library::contact(&pose, shape.as_ref(), (&mesh.pose, mesh.mesh), range);
                    self.observe_sweep(&result);
                    result.ok().flatten()
                })
                .map(|contact| contact.dist)
                .min_by(f32::total_cmp)
        } else {
            let height = self.body.height_or(height);
            self.capsule_clearance(&body_from(feet, self.body.base(), height), range)
        }
    }

    /// Contact at the exact swimming/flight capsule, with no walk lift or
    /// posture override. Unsupported queries remain visible to a trial token.
    #[must_use]
    pub fn swim_clearance(&self, feet: Vec3, height: f32) -> Option<f32> {
        if !feet.is_finite() || !height.is_finite() || height < 1.0 {
            self.observe_unknown();
            return None;
        }
        self.capsule_clearance(&body(feet - Vec3::Y * LIFT, height), 0.0)
    }

    fn capsule_clearance(&self, (pose, capsule): &(Pose, Capsule), range: f32) -> Option<f32> {
        self.wall_meshes()
            .filter_map(|mesh| {
                let result = library::contact(pose, capsule, (&mesh.pose, mesh.mesh), range);
                self.observe_sweep(&result);
                result.ok().flatten()
            })
            .map(|contact| contact.dist)
            .min_by(f32::total_cmp)
    }

    /// Sweeps the character capsule and slides along walls without crossing cliffs or steep slopes.
    /// Movement stops rather than attempting automatic jumps, swimming, or falling, and
    /// before deep water or lava where the world knows the zone's liquids.
    pub fn step(&self, feet: Vec3, displacement: Vec3, height: f32) -> Vec3 {
        self.walk(feet, displacement, height, Support::Required)
    }

    /// Finds a nearby solid surface above a fresh placement's whole footprint
    /// when the placement probe has no floor below it. This is evidence that
    /// gravity cannot land the body in place. `probe_lift` is measured from
    /// the received origin and `body_size` bounds the upward diagnosis.
    #[must_use]
    pub fn floor_above_placement(
        &self,
        origin: Vec3,
        probe_lift: f32,
        body_size: f32,
    ) -> Option<f32> {
        if !origin.is_finite() || !body_size.is_finite() || !(0.0..body_size).contains(&probe_lift)
        {
            return None;
        }
        let probe = origin + Vec3::Y * probe_lift;
        let range = body_size - probe_lift;
        let bottom = self
            .meshes()
            .map(Surface::minimum_y)
            .fold(probe.y, f32::min);
        let drop = probe.y - bottom;
        let mut center = None;
        for (x, z) in SUPPORT_OFFSETS {
            let sample = probe + Vec3::new(x, 0.0, z);
            let ray = Ray::new(Vector::from_array(sample.to_array()), Vector::Y);
            let height = sample.y + self.terrain_surface()?.cast_floor(&ray, range)?;
            // A lower floor can be a tunnel or the landing of an ordinary fall.
            if self.ground(sample, 0.0, drop).is_some() {
                return None;
            }
            // A ledge or uneven overhead obstruction is ambiguous. Require
            // one coherent surface across the same probes used for support.
            let floor = *center.get_or_insert(height);
            if (height - floor).abs() > 0.5 {
                return None;
            }
        }
        center
    }

    /// The floor the airborne controller stands feet here on, as its step
    /// finds it: under the footprint, from just above the feet to a little
    /// below them. None means the next step falls.
    #[must_use]
    pub fn support(&self, feet: Vec3) -> Option<f32> {
        self.support_height(feet, SUPPORT_UP, SUPPORT_DOWN)
    }

    /// Samples support under the capsule footprint, including contact before its center reaches a stair.
    fn support_height(&self, position: Vec3, step_up: f32, drop: f32) -> Option<f32> {
        self.footprint_support(position, |point| self.ground(point, step_up, drop))
    }

    fn footprint_support(
        &self,
        position: Vec3,
        sample: impl Fn(Vec3) -> Option<f32>,
    ) -> Option<f32> {
        let floor = SUPPORT_OFFSETS
            .into_iter()
            .filter_map(|(x, z)| sample(position + Vec3::new(x, 0.0, z)))
            .max_by(f32::total_cmp);
        self.observe_support(floor.is_some());
        floor
    }

    /// Walks a displacement in strides shorter than a stair tread, so a sample that
    /// crosses several steps climbs or descends them one at a time. The whole walk
    /// stays within one sample's grounded height budget, which the network guard
    /// enforces; a flight too steep for it continues on the next sample.
    fn walk(&self, feet: Vec3, displacement: Vec3, height: f32, support: Support) -> Vec3 {
        self.walk_with_guard(feet, displacement, height, support, LiquidGuard::All)
    }

    fn walk_with_guard(
        &self,
        feet: Vec3,
        displacement: Vec3,
        height: f32,
        support: Support,
        liquids: LiquidGuard,
    ) -> Vec3 {
        const STRIDE: f32 = 0.5;
        if self.body.coupled().is_some() {
            let guarded = !self.inside_guarded_liquid(feet, height, liquids);
            return self
                .sphere_stride(feet, displacement, height, support, liquids, guarded)
                .unwrap_or(feet);
        }
        if !feet.is_finite() || !displacement.is_finite() || !height.is_finite() || height < 1.0 {
            return feet;
        }
        // Feet in deep water or lava now may go anywhere, so they can leave.
        let guarded = !self.inside_guarded_liquid(feet, height, liquids);
        if matches!(support, Support::Airborne { .. }) {
            // In the air, a move whose fall would end in deep water or lava is not made.
            return self
                .guarded_stride(feet, displacement, height, support, liquids, guarded)
                .unwrap_or(feet);
        }
        let horizontal = Vec3::new(displacement.x, 0.0, displacement.z);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // Clamped.
        let count = (horizontal.length() / STRIDE).ceil().clamp(1.0, 64.0) as u8;
        let part = horizontal / f32::from(count);
        let mut position = feet;
        for _ in 0..count {
            let next = self.guarded_stride(position, part, height, support, liquids, guarded);
            let wet = next.is_none();
            let next =
                next.unwrap_or_else(|| self.dry_part(position, part, height, support, liquids));
            // A walk on the ground keeps to a riser a sample up and down. One
            // the airborne controller makes (a step's) descends a stride at a
            // time within its drop, and past it the controller falls, so only
            // its climb is held, to the step's.
            let rise = next.y - feet.y;
            let (held, limit) = match support {
                Support::Optional { climb, .. } => (rise, climb),
                _ => (rise.abs(), MAX_GROUNDED_STEP),
            };
            if held > limit + 0.001 {
                break;
            }
            let moved = next.distance_squared(position) > 1e-10;
            position = next;
            if !moved
                || wet
                || liquids == LiquidGuard::Lava && self.in_swimmable_water(position, height)
            {
                break;
            }
        }
        position
    }

    /// One stride: to the ground under its end, sliding along walls, stepping up
    /// a riser the capsule can clear, and stepping down across then down.
    #[allow(clippy::too_many_lines)]
    fn stride(
        &self,
        feet: Vec3,
        displacement: Vec3,
        height: f32,
        support: Support,
        liquids: LiquidGuard,
        check_lava: bool,
    ) -> Result<Vec3, LavaContact> {
        let entry = |from, to| {
            let water = if liquids == LiquidGuard::Lava {
                self.water_entry(from, to, height)
            } else {
                None
            };
            // Only the portion reached by the solid sweep and before any
            // transition to swimming is part of this movement leg.
            if check_lava && !self.clear(from, water.unwrap_or(to), height, LiquidGuard::Lava) {
                return Err(LavaContact);
            }
            Ok(water)
        };
        let mut position = feet;
        let mut remaining = Vec3::new(displacement.x, 0.0, displacement.z);
        // The ordinary on-foot move keeps the same lateral object filter
        // when jumping or falling. Floor and headroom queries are separate.
        let purpose = SweepPurpose::Walking;
        for _ in 0..3 {
            let desired = position + remaining;
            // Sliding shares one height budget with the original proposal. Re-basing
            // the ground probe on each contact could exceed the network guard's limit.
            let probe = Vec3::new(desired.x, feet.y, desired.z);
            let ground = match support {
                Support::Required => {
                    if let Some(ground) =
                        self.support_height(probe, MAX_GROUNDED_STEP, MAX_GROUNDED_STEP)
                    {
                        ground
                    } else {
                        // Find the supported prefix instead of discarding the entire
                        // update at a ledge. Sweep it as usual so walls still win.
                        let mut supported = 0.0;
                        let mut unsupported = 1.0;
                        for _ in 0..12 {
                            let fraction = f32::midpoint(supported, unsupported);
                            let point = position + remaining * fraction;
                            let probe = Vec3::new(point.x, feet.y, point.z);
                            if self
                                .support_height(probe, MAX_GROUNDED_STEP, MAX_GROUNDED_STEP)
                                .is_some()
                            {
                                supported = fraction;
                            } else {
                                unsupported = fraction;
                            }
                        }
                        remaining *= supported;
                        let point = position + remaining;
                        let probe = Vec3::new(point.x, feet.y, point.z);
                        let Some(ground) =
                            self.support_height(probe, MAX_GROUNDED_STEP, MAX_GROUNDED_STEP)
                        else {
                            break;
                        };
                        ground
                    }
                }
                Support::Optional { drop, climb } => {
                    match self.support_height(probe, climb, drop) {
                        Some(ground) => ground,
                        // Ground under the stride's end that rises past the
                        // step's climb stops it as a wall does: no stride walks
                        // the feet into a face (6.344).
                        None if self.ground(probe, height, 0.0).is_some() => break,
                        // Past the drop, across at the feet's height, the fall
                        // to follow.
                        None => position.y,
                    }
                }
                Support::Airborne { .. } => position.y,
            };
            let target = Vec3::new(position.x + remaining.x, ground, position.z + remaining.z);
            // Going down, move across at the current height and then down, so the
            // capsule never cuts the edge it steps off and the feet never stop at
            // a height between the two floors.
            let descending = !matches!(support, Support::Airborne { .. }) && target.y < position.y;
            let delta = if descending {
                Vec3::new(remaining.x, 0.0, remaining.z)
            } else {
                target - position
            };
            if delta.length_squared() < 0.000_001 {
                if descending {
                    let settled = self.settle(position, target.y, height);
                    position = entry(position, settled)?.unwrap_or(settled);
                }
                break;
            }
            match self.sweep_for(position, delta, height, purpose) {
                Ok(None) => {
                    let swept = position + delta;
                    if let Some(water) = entry(position, swept)? {
                        return Ok(water);
                    }
                    if descending {
                        let settled = self.settle(swept, target.y, height);
                        return Ok(entry(swept, settled)?.unwrap_or(settled));
                    }
                    return Ok(target);
                }
                Ok(Some(hit)) => {
                    // In the air, an edge whose top is within the clearance
                    // is passed over and stood on where the move ends on it,
                    // as the program's floor refresh under the end point
                    // finds it. A top the move passes beyond (a thin rail)
                    // lifts nothing: the face stops the body as before.
                    if let Support::Airborne { clear } = support
                        && clear > 0.0
                        && let Some(top) = self
                            .support_height(Vec3::new(target.x, position.y, target.z), clear, 0.0)
                            .filter(|top| *top > position.y + 0.001)
                    {
                        let onto = Vec3::new(target.x, top, target.z);
                        if self.can_step_up(position, onto, height, purpose) {
                            let lifted = Vec3::new(position.x, top, position.z);
                            if let Some(water) = entry(position, lifted)? {
                                return Ok(water);
                            }
                            return Ok(entry(lifted, onto)?.unwrap_or(onto));
                        }
                    }
                    if !matches!(support, Support::Airborne { .. })
                        && target.y > position.y
                        && self.can_step_up(position, target, height, purpose)
                    {
                        let lifted = Vec3::new(position.x, target.y, position.z);
                        if let Some(water) = entry(position, lifted)? {
                            return Ok(water);
                        }
                        return Ok(entry(lifted, target)?.unwrap_or(target));
                    }
                    let fraction = (hit.time_of_impact - 0.005 / delta.length()).clamp(0.0, 1.0);
                    let reached = position + delta * fraction;
                    if let Some(water) = entry(position, reached)? {
                        return Ok(water);
                    }
                    position = reached;
                    // A mostly vertical contact is a floor or ceiling edge, not a
                    // wall to slide along; normalizing its small horizontal part
                    // would cancel all forward motion.
                    if hit.normal1.y.abs() > 0.7 {
                        break;
                    }
                    let normal = Vec3::new(hit.normal1.x, 0.0, hit.normal1.z).normalize_or_zero();
                    if !normal.is_finite() || normal.length_squared() < 0.5 {
                        break;
                    }
                    remaining = Vec3::new(delta.x, 0.0, delta.z) * (1.0 - fraction);
                    remaining -= normal * remaining.dot(normal);
                    if remaining.length_squared() < 0.000_001 {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        Ok(position)
    }

    /// Lowers the feet onto `floor`, or onto whatever the capsule meets first. A
    /// wall beside the drop (such as the riser just stepped off, within the sweep's
    /// contact margin) does not hold the character up.
    fn settle(&self, feet: Vec3, floor: f32, height: f32) -> Vec3 {
        let drop = Vec3::Y * (floor - feet.y);
        let landed = Vec3::new(feet.x, floor, feet.z);
        match self.sweep(feet, drop, height) {
            Ok(None) => landed,
            Ok(Some(hit)) => {
                let beside_a_wall = hit.normal1.y.abs() < 0.7
                    && self
                        .clearance(landed, height, 0.0)
                        .is_none_or(|distance| distance >= 0.0);
                if beside_a_wall || drop.length() == 0.0 {
                    landed
                } else {
                    let fraction = (hit.time_of_impact - 0.005 / drop.length()).clamp(0.0, 1.0);
                    feet + drop * fraction
                }
            }
            Err(_) => feet,
        }
    }

    /// Clears a stair riser by checking both the upward and elevated horizontal sweeps.
    fn can_step_up(&self, feet: Vec3, target: Vec3, height: f32, purpose: SweepPurpose) -> bool {
        let lift = Vec3::Y * (target.y - feet.y);
        matches!(self.sweep(feet, lift, height), Ok(None))
            && matches!(
                self.sweep_for(feet + lift, target - feet - lift, height, purpose),
                Ok(None)
            )
    }

    /// [`Self::sweep`] for a fall straight down, which a body whose upper
    /// part starts inside something over it, such as a swimmer surfaced
    /// under a ramp into the water, still makes: going down leaves what the
    /// head overlaps, and only what the lower body meets can stop it. The
    /// lower body leads, halved until its sweep isn't refused where it
    /// starts. Ours: the program's sphere differs (R40) and this case is
    /// unread.
    fn fall_sweep(
        &self,
        feet: Vec3,
        drop: f32,
        height: f32,
    ) -> Result<Option<parry3d::query::ShapeCastHit>, parry3d::query::Unsupported> {
        let delta = Vec3::Y * drop;
        // The airborne controller has already limited a descent to the
        // first supporting floor. A general capsule hit on the back of a
        // carrier face must not manufacture a second floor. A rise still
        // checks the overhead geometry.
        let purpose = if drop < 0.0 && self.titanium_walking_origin.is_some() {
            SweepPurpose::Descending
        } else if drop < 0.0 {
            SweepPurpose::Walking
        } else {
            SweepPurpose::Body
        };
        let hit = self.sweep_for(feet, delta, height, purpose)?;
        if self.body.sphere().is_some()
            || drop >= 0.0
            || hit.as_ref().is_none_or(|hit| hit.time_of_impact > 0.0)
        {
            return Ok(hit);
        }
        let mut lower = height / 2.0;
        while lower >= 2.5 * CAPSULE_RADIUS {
            let below = self.sweep_for(feet, delta, lower, purpose)?;
            if below.as_ref().is_none_or(|hit| hit.time_of_impact > 0.0) {
                return Ok(below);
            }
            lower /= 2.0;
        }
        Ok(hit)
    }

    /// Sweeps one segment with a skin gap, keeping the collision query separate from sliding.
    fn sweep(
        &self,
        feet: Vec3,
        delta: Vec3,
        height: f32,
    ) -> Result<Option<parry3d::query::ShapeCastHit>, parry3d::query::Unsupported> {
        self.sweep_for(feet, delta, height, SweepPurpose::Body)
    }

    fn sweep_for(
        &self,
        feet: Vec3,
        delta: Vec3,
        height: f32,
        purpose: SweepPurpose,
    ) -> Result<Option<parry3d::query::ShapeCastHit>, parry3d::query::Unsupported> {
        Ok(self
            .labelled_sweep_for(feet, delta, height, purpose)?
            .map(|(_, hit)| hit))
    }

    /// The nearest wall hit with what it belongs to.
    fn labelled_sweep(
        &self,
        feet: Vec3,
        delta: Vec3,
        height: f32,
    ) -> Result<Option<(Obstacle, parry3d::query::ShapeCastHit)>, parry3d::query::Unsupported> {
        self.labelled_sweep_for(feet, delta, height, SweepPurpose::Body)
    }

    fn labelled_sweep_for(
        &self,
        feet: Vec3,
        delta: Vec3,
        height: f32,
        purpose: SweepPurpose,
    ) -> Result<Option<(Obstacle, parry3d::query::ShapeCastHit)>, parry3d::query::Unsupported> {
        let result = self.labelled_sweep_inner(feet, delta, height, purpose);
        self.observe_sweep(&result);
        result
    }

    fn labelled_sweep_inner(
        &self,
        feet: Vec3,
        delta: Vec3,
        height: f32,
        purpose: SweepPurpose,
    ) -> Result<Option<(Obstacle, parry3d::query::ShapeCastHit)>, parry3d::query::Unsupported> {
        // A sweep that starts inside the margin (or overlapping) is refused only when it
        // goes deeper; one that stops there would pin the character in every direction.
        let options = ShapeCastOptions {
            max_time_of_impact: 1.0,
            target_distance: self.body.skin(),
            stop_at_penetration: false,
            compute_impact_geometry_on_penetration: true,
        };
        let (pose, shape) = self.query_body(feet, height);
        let mut nearest: Option<(Obstacle, parry3d::query::ShapeCastHit)> = None;
        for (mut obstacle, mesh) in self.labelled_wall_meshes_for(purpose) {
            let velocity = Vector::from_array(delta.to_array());
            let hit = if let Some(sphere) = self.body.sphere() {
                sphere
                    .cast(mesh, &pose, velocity, options)
                    .map(|(face, hit)| {
                        if self.is_ladder(obstacle, face) {
                            obstacle = Obstacle::Ladder;
                        }
                        hit
                    })
            } else if matches!(purpose, SweepPurpose::Descending) {
                let height = self.body.height_or(height);
                let (_, capsule) = body_from(feet, self.body.base(), height);
                mesh.cast_descent(&pose, velocity, &capsule, options)?
            } else if self.body.one_sided() {
                mesh.cast_facing(&pose, velocity, shape.as_ref(), options)?
            } else {
                library::cast(
                    &pose,
                    velocity,
                    shape.as_ref(),
                    (&mesh.pose, mesh.mesh),
                    options,
                )?
            }
            .map(|mut hit| {
                // Keep the world-mesh witness/normal convention used before
                // placements: Parry reports shape 2 in its own local frame.
                hit.normal2 = mesh.pose.transform_vector(hit.normal2);
                hit.witness2 = mesh.pose.transform_point(hit.witness2);
                hit
            });
            if let Some(hit) = hit
                && nearest
                    .as_ref()
                    .is_none_or(|(_, previous)| hit.time_of_impact < previous.time_of_impact)
            {
                nearest = Some((obstacle, hit));
            }
        }
        Ok(nearest)
    }
}

/// Converts input into a bounded displacement; stalls never accumulate catch-up motion.
pub fn displacement(direction: Vec3, speed: f32, seconds: f32) -> Vec3 {
    if !direction.is_finite() || !speed.is_finite() || !seconds.is_finite() {
        return Vec3::ZERO;
    }
    direction.normalize_or_zero() * speed.max(0.0) * seconds.clamp(0.0, 0.05)
}

#[cfg(test)]
mod characterization_tests;

#[cfg(test)]
mod floor_support_tests;

#[cfg(test)]
mod tests;
