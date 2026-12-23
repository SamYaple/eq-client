//! Local-model presentation of server-defined doors. Door actions remain separate from placement.
use bevy::prelude::*;
use eq_client_core::doors::{
    DoorCommand, DoorRadius, Slide, Solidity, Vertical,
    titanium::{Turn, TurnAxis, rider_reach},
};
use eq_client_core::movement::{CollisionMesh, Lift};
use eq_client_core::{
    ClientCommand, GameDialect,
    doors::{Door, DoorTable},
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A model's drawn parts: each mesh with its material.
pub type Primitives = Vec<(Handle<Mesh>, Handle<StandardMaterial>)>;

/// Shared GPU geometry for this zone only; replaced whenever zone assets are loaded.
#[derive(Resource, Default)]
pub struct Models(pub BTreeMap<String, Model>);

/// One door model's shared drawing, collision and pick meshes.
pub struct Model {
    /// What is drawn.
    pub primitives: Primitives,
    /// The triangles walkers meet.
    pub collision: Vec<[[f32; 3]; 3]>,
    /// The meshes a click is tested against.
    pub pick: Vec<PickMesh>,
    /// The model's radius at size 100, which measures a lift's riders
    /// ([`rider_radius`]); None for a model with no geometry.
    pub radius: Option<f32>,
}

/// A door model's radius at size 100: its WLD sprite's authored bounding
/// radius where the archive gives one (read R49-28c/d: the program's is
/// its door actor's definition radius, and that these fields are that
/// radius is inferred), else the farthest point of its solid triangles from
/// its origin, as for an EQG model, which the reads don't cover.
pub fn model_radius(authored: Option<f32>, collision: &[[[f32; 3]; 3]]) -> Option<f32> {
    authored.or_else(|| {
        Some(
            collision
                .iter()
                .flatten()
                .map(|point| Vec3::from_array(*point).length())
                .fold(0.0, f32::max),
        )
        .filter(|radius| *radius > 0.0)
    })
}

/// A door's solid triangles from its model's: the faces a placement of
/// the model is met by, and those of its meshes in the engine's no-hit case
/// (read R49-49c) too. The engine builds a door by name and takes its
/// collision mode from eqgame.exe 0x1006c2b0, which is unread (read
/// R49-49d), so a door keeps the faces it had before that rule.
pub fn collision(placed: Vec<[[f32; 3]; 3]>, no_hit: Vec<[[f32; 3]; 3]>) -> Vec<[[f32; 3]; 3]> {
    let mut triangles = placed;
    triangles.extend(no_hit);
    triangles
}

/// Keeps just the drawn positions and indices available after GPU extraction.
pub struct PickMesh {
    positions: Vec<[f32; 3]>,
    indices: Vec<u32>,
    double_sided: bool,
}

impl PickMesh {
    /// The pick meshes of a zone model's drawn parts.
    #[must_use]
    pub fn from_model(model: &eq_client_assets::ZoneModel) -> Vec<Self> {
        model
            .primitives
            .iter()
            .enumerate()
            .filter(|(_, primitive)| crate::gpu_assets::drawn(primitive))
            .map(|(index, primitive)| Self {
                positions: primitive.positions.clone(),
                indices: primitive.indices.clone(),
                double_sided: model
                    .materials
                    .get(index)
                    .is_none_or(|flags| flags.double_sided),
            })
            .collect()
    }
}

/// How many points on a door's drawn faces a script's click tries after
/// the middle of its mesh.
pub const AIM_POINTS: usize = 32;

/// Where a click may name this door, in the world, best first: the middle
/// of the mesh a click tests, then the middles of its drawn triangles
/// nearest that, up to [`AIM_POINTS`]. A door drawn as bars or a frame has
/// no face at its middle, so a click there misses it as a person's would;
/// a point on a bar is where a person would click. Empty for a hidden door
/// or one whose model isn't loaded.
pub fn aim_points(
    door: &DoorEntity,
    transform: &Transform,
    visibility: Visibility,
    models: &Models,
) -> Vec<Vec3> {
    if visibility == Visibility::Hidden {
        return Vec::new();
    }
    let Some(model) = models.0.get(&door.model) else {
        return Vec::new();
    };
    let Some((low, high)) = model
        .pick
        .iter()
        .flat_map(|mesh| mesh.positions.iter().map(|at| Vec3::from_array(*at)))
        .fold(None, |bounds: Option<(Vec3, Vec3)>, at| {
            Some(bounds.map_or((at, at), |(low, high)| (low.min(at), high.max(at))))
        })
    else {
        return Vec::new();
    };
    let middle = (low + high) / 2.0;
    let mut faces: Vec<Vec3> = model
        .pick
        .iter()
        .flat_map(|mesh| {
            mesh.indices
                .as_chunks::<3>()
                .0
                .iter()
                .filter_map(|triangle| {
                    let corner = |index: u32| {
                        mesh.positions
                            .get(usize::try_from(index).ok()?)
                            .map(|at| Vec3::from_array(*at))
                    };
                    Some((corner(triangle[0])? + corner(triangle[1])? + corner(triangle[2])?) / 3.0)
                })
        })
        .collect();
    faces.sort_by(|a, b| {
        a.distance_squared(middle)
            .total_cmp(&b.distance_squared(middle))
    });
    faces.dedup();
    std::iter::once(middle)
        .chain(faces.into_iter().take(AIM_POINTS))
        .map(|at| transform.transform_point(at))
        .collect()
}

/// Where `ray` first meets a door's pick meshes, if it does.
#[must_use]
pub fn hit(
    ray: Ray3d,
    door: &DoorEntity,
    transform: &Transform,
    visibility: Visibility,
    models: &Models,
) -> Option<f32> {
    if visibility == Visibility::Hidden {
        return None;
    }
    let model = models.0.get(&door.model)?;
    let inverse = transform.to_matrix().inverse();
    let origin = inverse.transform_point3(ray.origin);
    // Keep the transformed direction unnormalized so distances stay in world units.
    let direction = inverse.transform_vector3(*ray.direction);
    model
        .pick
        .iter()
        .flat_map(|mesh| {
            mesh.indices
                .as_chunks::<3>()
                .0
                .iter()
                .filter_map(move |indices| {
                    let [Some(a), Some(b), Some(c)] = indices.map(|index| {
                        mesh.positions
                            .get(index as usize)
                            .copied()
                            .map(Vec3::from_array)
                    }) else {
                        return None;
                    };
                    crate::picking::triangle_distance(
                        origin,
                        direction,
                        [a, b, c],
                        mesh.double_sided,
                    )
                })
        })
        .min_by(f32::total_cmp)
}

/// Where `ray` first meets this door as drawn, with its distance along the
/// ray: the point a click on the door is measured from (read R16b, R16e;
/// checklist 6.530), in the renderer's frame.
pub fn hit_point(
    ray: Ray3d,
    door: &DoorEntity,
    transform: &Transform,
    visibility: Visibility,
    models: &Models,
) -> Option<(f32, Vec3)> {
    hit(ray, door, transform, visibility, models)
        .map(|distance| (distance, ray.origin + *ray.direction * distance))
}

/// The model's solid triangles where `transform` stands it.
fn placed(model: &Model, transform: &Transform) -> impl Iterator<Item = [[f32; 3]; 3]> {
    model.collision.iter().map(|triangle| {
        triangle.map(|point| {
            transform
                .transform_point(Vec3::from_array(point))
                .to_array()
        })
    })
}

/// Lift `id` as a route may ride it, wherever it stands now and however far
/// away; None for any other door, or one with no solid model.
pub fn lift(models: &Models, doors: &DoorTable, id: u8) -> Option<Lift> {
    let motion = doors.lifts().motion(id)?;
    let door = doors.entries().get(&id)?;
    let model = models.0.get(&model_key(&door.model))?;
    let base = posed(door, 0.0, Vec3::ZERO);
    let triangles = placed(model, &base).collect();
    doors
        .is_rideable_lift(id)
        .then(|| Lift::new(id, base.translation, triangles, motion.travel))?
}

/// Rebuilds only this small obstacle when its rendered pose changes.
fn collider(model: &Model, transform: &Transform) -> Option<Arc<CollisionMesh>> {
    if model.collision.is_empty() {
        return None;
    }
    match CollisionMesh::new(placed(model, transform)) {
        Ok(mesh) => Some(Arc::new(mesh)),
        Err(error) => {
            warn!("Door collision unavailable: {error}");
            None
        }
    }
}

/// A drawn door, with how far it has turned or slid and its collider.
#[derive(Component)]
pub struct DoorEntity {
    /// The door's ID in the zone's door table.
    pub id: u8,
    model: String,
    /// How far the door has turned from its placed pose, in 512ths of a turn
    /// about its [`Turn`]'s axis.
    turned: f32,
    /// How far the door has slid from its placed position, in world units.
    slide: f32,
    definition: Door,
    collider: Option<Arc<CollisionMesh>>,
    /// A drawbridge's collider as it lies lowered (see [`lowered`]).
    bridge: Option<Arc<CollisionMesh>>,
}

impl DoorEntity {
    /// How far open a turning door is drawn, as `Hinges` records it; None for
    /// a door that does not turn.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn hinge_open(&self) -> Option<f32> {
        Turn::of(&self.definition).map(|turn| turn_fraction(self.turned, &turn))
    }
}

impl DoorEntity {
    /// Whether `definition` differs by more than its state: a changed one may
    /// reuse an ID for a different mechanism.
    fn redefined(&self, definition: &Door) -> bool {
        let mut previous = self.definition.clone();
        previous.action = definition.action;
        previous != *definition
    }

    fn update_pose(
        &mut self,
        definition: &Door,
        generation: GameDialect,
        (hinge, lift): (Option<f32>, Option<f32>),
        seconds: f32,
    ) -> Transform {
        let replaced = self.redefined(definition);
        self.turned = turned(
            definition,
            generation,
            hinge,
            (!replaced).then_some(self.turned),
            seconds,
        );
        let (distance, slide) = slide_pose(
            definition,
            generation,
            (!replaced).then_some(self.slide),
            seconds,
        );
        self.slide = distance;
        self.definition = definition.clone();
        posed(definition, self.turned, slide + rise(lift))
    }
}

/// A vertical door's offset from its placed height, in renderer axes.
fn rise(lift: Option<f32>) -> Vec3 {
    Vec3::from_array(eq_client_core::render_vector([
        0.0,
        0.0,
        lift.unwrap_or(0.0),
    ]))
}

/// Where each Titanium lift the player may ride stands and how near the
/// player must be for its motion to sweep them onto its floor: the player's
/// 10, the door's [`rider_radius`] and 200 (0x4368b3, read R49-28 (b),
/// recording checklist 6.426). The session measures by the same radius,
/// which [`report_radii`] gives it.
#[derive(Resource, Default)]
pub struct LiftReach(pub BTreeMap<u8, (Vec3, f32)>);

/// How far from a door the program carries its riders: the door actor's
/// radius times its scale times its model's own scale (reads R49-28 (b),
/// R49-28c and R49-28d), or 100 with no actor. The model's radius is
/// [`model_radius`]; its own scale (model +0x60) is unread and taken as 1,
/// inferred.
pub fn rider_radius(model: Option<&Model>, door: &Door) -> f32 {
    model
        .and_then(|model| model.radius)
        .map_or(100.0, |radius| radius * rider_scale(door))
}

/// A door actor's scale (0x48f826): its size over 100, a size of 0, below 0
/// or 255 counting as 100. Open types 50 and 54, and 57 standing at its
/// base, are built at scale 1 (actor virtual +0x18(1), read R49-28 (b)); a
/// door is taken to stand at its base, as at spawn, inferred.
fn rider_scale(door: &Door) -> f32 {
    if matches!(door.open_type, 50 | 54 | 57) {
        return 1.0;
    }
    match door.size.cast_signed() {
        size if size <= 0 || size == 255 => 1.0,
        size => f32::from(size) / 100.0,
    }
}

/// Each door's [`rider_radius`] where its model is loaded, by door ID, as
/// the session's lift carry takes it (`DoorRadii`), borrowed so that an
/// unchanged frame allocates nothing.
fn radii<'a>(
    doors: &'a eq_client_core::doors::DoorTable,
    models: &'a Models,
) -> impl Iterator<Item = (u8, &'a str, f32)> + 'a {
    doors.entries().values().filter_map(|door| {
        let model = models.0.get(&model_key(&door.model))?;
        model.radius?;
        Some((
            door.id,
            door.model.as_str(),
            rider_radius(Some(model), door),
        ))
    })
}

/// The radii last told to the session, by admission.
pub type Told = Option<(u64, Vec<DoorRadius>)>;

/// Tells the session each door's rider radius, so that its lift carry and
/// this client's agree on who rides: at each admission, and whenever the
/// doors or their models change. A door the list leaves out keeps the
/// program's no-actor reach on both sides. `EQMac`'s session keeps no lifts,
/// as this client doesn't ([`LiftReach`] is filled only for a door with a
/// lift), so nothing is told there.
pub fn report_radii(
    state: Res<crate::online::OnlineState>,
    models: Option<Res<Models>>,
    outbox: ResMut<eq_client_state::outbox::Outbox>,
    mut told: Local<Told>,
) {
    if let Some(models) = models {
        tell_radii(state.world(), &models, &mut told, |radii| {
            outbox.try_post(state.world(), |stamp| {
                ClientCommand::Door(stamp.on(DoorCommand::Radii { radii }))
            })
        });
    }
}

/// [`report_radii`]'s work, with the post given: compares the current radii
/// with those told for this admission without allocating, and posts only a
/// list that differs. A refusal that can't clear within the admission (the
/// session doesn't offer doors, or the player is dead or the session ended)
/// counts the list as told, so it isn't tried again each frame; one that can
/// (not admitted yet, between zones, the queue full) is tried next frame.
pub fn tell_radii(
    world: &eq_client_core::world::ClientWorld,
    models: &Models,
    told: &mut Told,
    post: impl FnOnce(Vec<DoorRadius>) -> Result<(), eq_client_state::outbox::Refusal>,
) {
    if !eq_client_state::generations::dialect(world.generation()).tells_door_radii {
        return;
    }
    let Some(session) = world.session_id() else {
        return;
    };
    let last = told
        .as_ref()
        .filter(|(admission, _)| *admission == session)
        .map_or(&[][..], |(_, radii)| radii.as_slice());
    let current = || radii(world.doors(), models);
    if current().eq(last
        .iter()
        .map(|door| (door.door_id, door.model.as_str(), door.radius)))
    {
        return;
    }
    let radii: Vec<DoorRadius> = current()
        .map(|(door_id, model, radius)| DoorRadius {
            door_id,
            model: model.to_owned(),
            radius,
        })
        .collect();
    // Only a refusal that may pass later in the admission leaves the list
    // untold.
    let passing = matches!(
        post(radii.clone()),
        Err(eq_client_state::outbox::Refusal::Offline
            | eq_client_state::outbox::Refusal::NotAdmitted
            | eq_client_state::outbox::Refusal::Away
            | eq_client_state::outbox::Refusal::Busy)
    );
    if !passing {
        *told = Some((session, radii));
    }
}

/// Drawn completion of a supported passage door, from 0 shut to 1 open.
/// Every such door shares the pose its collider takes.
#[derive(Resource, Default)]
pub struct Hinges(pub BTreeMap<u8, f32>);

/// Which end a door stands at or heads for, by its generation's rule:
/// Titanium's mover ([`eq_client_core::doors::titanium::endpoint`]: a door
/// spawned in state 1 or 2 opens from its base, read R49-28b), inferred for
/// `RoF2` (6.489); `EQMac`'s server state as received.
pub fn endpoint(door: &Door, generation: GameDialect) -> Option<bool> {
    if eq_client_state::generations::dialect(generation).endpoint_from_mover {
        eq_client_core::doors::titanium::endpoint(door)
    } else {
        door.active_endpoint()
    }
}

/// How this generation draws the door turning, if it does: as the program
/// turns each type, hinges about the vertical and drawbridges, levers and
/// pendulums about their own level axis. The Mac era's client is known only
/// to swing an upright door on its hinge.
fn turn_of(door: &Door, generation: GameDialect) -> Option<Turn> {
    let rules = eq_client_state::generations::dialect(generation);
    Turn::of(door)
        .filter(|turn| rules.draws_slides || turn.axis == TurnAxis::Heading && door.incline == 0)
}

/// How far the door is turned a frame after `previous`, or for a door first
/// drawn, where it stands at once. `hinge` is how far open the Mac era's own
/// hinge stands, which says it all.
fn turned(
    door: &Door,
    generation: GameDialect,
    hinge: Option<f32>,
    previous: Option<f32>,
    seconds: f32,
) -> f32 {
    let Some(turn) = turn_of(door, generation) else {
        return 0.0;
    };
    if let Some(fraction) = hinge {
        return turn.by * fraction;
    }
    match (previous, endpoint(door, generation)) {
        (Some(current), Some(open)) => advance_turn(current, &turn, open, seconds),
        (Some(current), None) => current,
        (None, Some(true)) => turn.by,
        (None, _) => 0.0,
    }
}

/// Whether the generation models this door's swing out of the way, at either
/// end. Scripted passage eligibility also includes the separately modeled
/// slide.
pub fn swings(door: &Door, generation: GameDialect) -> bool {
    turn_of(door, generation).is_some_and(|turn| turn.axis == TurnAxis::Heading)
        && endpoint(door, generation).is_some()
}

/// Whether this door is a drawbridge: one that tips about its foot (types 30,
/// 35 and 36) and holds the player up, so a route may lower it and walk over
/// it. Levers and pendulums tip too (40 and 130), but open no way.
fn is_drawbridge(door: &Door, solidity: Solidity, generation: GameDialect) -> bool {
    matches!(door.open_type, 30 | 35 | 36)
        && solidity.floor
        && eq_client_state::generations::dialect(generation).routes_through_moved_doors
        && turn_of(door, generation).is_some_and(|turn| turn.axis == TurnAxis::Incline)
        && endpoint(door, generation).is_some()
}

/// A drawbridge's collider as it lies lowered, wherever it stands now; None
/// for any other door.
fn lowered(
    door: &Door,
    solidity: Solidity,
    generation: GameDialect,
    model: &Model,
) -> Option<Arc<CollisionMesh>> {
    let turn = turn_of(door, generation)?;
    is_drawbridge(door, solidity, generation)
        .then(|| collider(model, &posed(door, turn.by, Vec3::ZERO)))?
}

/// Whether a route may open this door: any whose motion out of the way is
/// drawn, whether it swings, slides, rises or sinks, and a drawbridge, which
/// makes the way. Lifts, which carry the player instead, buttons, which only
/// give a little, whatever else tips, and mechanisms whose motion isn't known
/// remain obstacles.
pub fn route_usable(door: &Door, solidity: Solidity, generation: GameDialect) -> bool {
    /// How far a button gives (types 45 and 109), which opens no way.
    const NUDGE: f32 = 1.0;
    if swings(door, generation) || is_drawbridge(door, solidity, generation) {
        return true;
    }
    let slides = || Slide::of(door).is_some_and(|slide| slide.distance > NUDGE);
    eq_client_state::generations::dialect(generation).routes_through_moved_doors
        && endpoint(door, generation).is_some()
        && (slides() || !solidity.floor && Vertical::of(door).is_some())
}

/// How far a passage door is drawn from its placed pose toward its open one,
/// 0 to 1, by the motion of its own that is least far along; None for a door
/// with none. `slide` and `rise` are how far it has slid and risen.
fn passage_fraction(
    door: &Door,
    generation: GameDialect,
    turned: f32,
    (slide, rise): (f32, Option<f32>),
) -> Option<f32> {
    if let Some(turn) = turn_of(door, generation) {
        return Some(turn_fraction(turned, &turn));
    }
    if !eq_client_state::generations::dialect(generation).routes_through_moved_doors {
        return None;
    }
    let part = |moved: f32, full: f32| (full != 0.0).then(|| (moved / full).clamp(0.0, 1.0));
    let slid = Slide::of(door).and_then(|full| part(slide, full.distance));
    let risen = Vertical::of(door)
        .zip(rise)
        .and_then(|(full, rise)| part(rise, full.travel));
    slid.into_iter().chain(risen).reduce(f32::min)
}

/// Titanium's slides move along one horizontal axis chosen by the heading,
/// some of them rising or sinking as they do
/// (0x4366e8; [`eq_client_core::doors::Slide`]). Like the hinge, the renderer
/// caps each frame's step at 100 ms.
fn slide_pose(
    door: &Door,
    generation: GameDialect,
    previous: Option<f32>,
    seconds: f32,
) -> (f32, Vec3) {
    let slides = eq_client_state::generations::dialect(generation).draws_slides;
    let Some(slide) = slides
        .then(|| eq_client_core::doors::Slide::of(door))
        .flatten()
    else {
        return (0.0, Vec3::ZERO);
    };
    let target = endpoint(door, generation).map(|active| {
        if active {
            (slide.distance, slide.open_speed)
        } else {
            (0.0, slide.close_speed)
        }
    });
    let distance = match (previous, target) {
        (Some(current), Some((target, speed))) => advance_toward(current, target, seconds, speed),
        (Some(current), None) => current,
        (None, target) => target.map_or(0.0, |(target, _)| target),
    };
    (
        distance,
        Vec3::from_array(eq_client_core::render_vector(slide.direction)) * distance,
    )
}

/// Where a door turned by `current` stands a frame later, on its way open or
/// shut at the program's rate (0x4368b3); it drives no packets. A frame turns
/// it by at most a tenth of a second's turn, and the last one lands it exactly
/// on its end, so a walk waiting for the turn to end sees it end.
pub fn advance_turn(current: f32, turn: &Turn, open: bool, seconds: f32) -> f32 {
    let (target, speed) = if open {
        (turn.by, turn.open_speed)
    } else {
        (0.0, turn.close_speed)
    };
    advance_toward(current, target, seconds, speed)
}

fn advance_toward(current: f32, target: f32, seconds: f32, speed: f32) -> f32 {
    if !seconds.is_finite() || seconds <= 0.0 {
        return current;
    }
    let step = speed * seconds.min(0.1);
    if (target - current).abs() <= step {
        target
    } else {
        current + step.copysign(target - current)
    }
}

/// How far a door turned this far stands toward its open end, 0 to 1.
fn turn_fraction(turned: f32, turn: &Turn) -> f32 {
    (turned / turn.by).clamp(0.0, 1.0)
}

/// The same transform positions the model, pick mesh and collision mesh.
fn posed(door: &Door, turned: f32, slide: Vec3) -> Transform {
    let (heading, tipped) = match Turn::of(door).map(|turn| turn.axis) {
        Some(TurnAxis::Heading) => (turned, 0.0),
        Some(TurnAxis::Incline) => (0.0, turned),
        None => (0.0, 0.0),
    };
    let mut transform = placement(door);
    transform.rotation = orientation(door.position.heading + heading, door.tipped() + tipped);
    transform.translation += slide;
    transform
}

/// How a door's model stands, in the renderer's frame: tipped about its own
/// level axis, then turned to its heading. A positive tip raises the side the
/// door faces, its model's +X (graphics DLL 0x1018fd90; the direction agrees
/// with what lies along the slopes of the Rathe Mountains).
fn orientation(heading: f32, tipped: f32) -> Quat {
    let tip = tipped / eq_client_core::FULL_TURN * std::f32::consts::TAU;
    Quat::from_rotation_y(eq_client_core::static_yaw(heading)) * Quat::from_rotation_z(tip)
}

/// Nearest usable server definition in this admission with its distance, which
/// uses the generation's dimensions. Unoffered, unsupported or moving doors
/// produce no hint or nearest-use action.
pub fn nearest(
    state: &crate::online::OnlineState,
    now: std::time::Instant,
) -> Option<(f32, &eq_client_core::doors::Door)> {
    let player = player_for_use(state)?;
    state
        .world()
        .doors()
        .entries()
        .values()
        .filter_map(|door| {
            state
                .world()
                .doors()
                .use_distance(door.id, player.position, now)
                .map(|distance| (distance, door))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

fn player_for_use(state: &crate::online::OnlineState) -> Option<&eq_client_core::PlayerState> {
    if !state.world().connected()
        || state.world().is_dead()
        || !eq_client_state::outbox::offered(state.world(), eq_client_core::Capability::Doors)
    {
        return None;
    }
    if state.world().generation().requires_clear_cursor_for_doors() {
        let inventory = state.world().inventory();
        if !inventory.received()
            || inventory.stale()
            || inventory
                .items()
                .contains_key(&eq_client_core::inventory::InventorySlot::CURSOR)
        {
            return None;
        }
    }
    state.world().player()
}

/// Uses the door under the pointer. `point` is where the pointer's ray hit
/// the door as drawn, in the renderer's frame.
///
/// On Titanium the session measures the reach from that point, within the
/// player's size and 20, as the program does (read R16b, R16e; checklist
/// 6.530), and says the program's line 1462 when it is out of reach, so the
/// click is sent for the session to judge rather than dropped here. `EQMac`'s
/// read reach takes no point: a door out of it is not clicked, as before.
pub fn click(
    door_id: u8,
    point: Vec3,
    state: &crate::online::OnlineState,
    outbox: &eq_client_state::outbox::Outbox,
    now: std::time::Instant,
) {
    let Some(player) = player_for_use(state) else {
        return;
    };
    let doors = state.world().doors();
    let point =
        if eq_client_state::generations::dialect(state.world().generation()).clicks_door_point {
            doors
                .supports_use(door_id)
                .then(|| eq_client_core::world_position(point.to_array(), 0.0))
        } else {
            if doors.use_distance(door_id, player.position, now).is_some() {
                open(door_id, state, outbox);
            }
            return;
        };
    if let Some(point) = point {
        post(door_id, Some(point), state, outbox);
    }
}

/// Whether the player stands within reach of a [`click`] on a door at `point`,
/// in the renderer's frame, as the session will judge it: from that point,
/// within the player's size and 20, or on `EQMac` from the door's own place.
pub fn reaches(door_id: u8, point: Vec3, state: &crate::online::OnlineState) -> bool {
    let world = state.world();
    let Some((door, player)) = world.doors().entries().get(&door_id).zip(world.player()) else {
        return false;
    };
    let at = |position| Vec3::from_array(eq_client_core::render_position(position));
    let (from, size) =
        if eq_client_state::generations::dialect(world.generation()).clicks_door_point {
            let size = world.player_form().map_or(0.0, |(_, _, size)| size);
            (point, size.max(0.0))
        } else {
            (at(door.position), 0.0)
        };
    from.distance(at(player.position)) <= eq_client_core::doors::Doors::USE_DISTANCE + size
}

/// Asks to use a door with no clicked point, as the Use key and a call for a
/// lift do: the session measures to the door's origin, which is stricter than
/// the program; the Use key's own ray is unread (R49-19).
pub fn open(
    door_id: u8,
    state: &crate::online::OnlineState,
    outbox: &eq_client_state::outbox::Outbox,
) {
    post(door_id, None, state, outbox);
}

/// Asks to use a door; no state is predicted. A click sent says nothing; a
/// refusal from the session or the outbox is said in the chat.
fn post(
    door_id: u8,
    point: Option<eq_client_core::WorldPosition>,
    state: &crate::online::OnlineState,
    outbox: &eq_client_state::outbox::Outbox,
) {
    let _ = outbox.post(state.world(), |stamp| {
        eq_client_core::ClientCommand::Door(stamp.on(DoorCommand::Click { door_id, point }))
    });
}

/// Normalizes an asset identifier without interpreting server strings as paths.
pub fn model_key(name: &str) -> String {
    eq_client_assets::model_key(name)
}

/// Door meshes are already in renderer axes; unlike characters they need no model-facing offset.
fn placement(door: &eq_client_core::doors::Door) -> Transform {
    Transform {
        translation: Vec3::from_array(eq_client_core::render_position(door.position)),
        rotation: orientation(door.position.heading, door.tipped()),
        scale: Vec3::splat(f32::from(door.size) / 100.0),
    }
}

/// Reuses zone meshes and limits presentation to nearby server definitions.
#[allow(clippy::too_many_lines)]
pub fn reconcile(
    mut commands: Commands,
    (time, real): (Res<Time>, eq_client_state::real_clock::RealClock),
    state: Res<crate::online::OnlineState>,
    models: Option<Res<Models>>,
    mut collision: Option<ResMut<crate::scene_collision::Collision>>,
    mut rendered: Query<(Entity, &mut DoorEntity, &mut Transform)>,
    (mut hinges, mut reach): (ResMut<Hinges>, ResMut<LiftReach>),
) {
    hinges.0.clear();
    reach.0.clear();
    let now = real.now();
    let generation = state.world().generation();
    let doors = state.world().doors();
    let mut obstacles = Vec::new();
    let mut bridges = Vec::new();
    let mut remaining = BTreeSet::new();
    if state.world().connected()
        && let Some(player) = state.world().player()
    {
        for door in state.world().doors().entries().values() {
            let delta = Vec3::from_array(eq_client_core::render_position(door.position))
                - Vec3::from_array(eq_client_core::render_position(player.position));
            if delta.length_squared() <= 240.0 * 240.0 {
                remaining.insert(door.id);
            }
        }
    }
    for (entity, mut door, mut transform) in &mut rendered {
        let definition = state.world().doors().entries().get(&door.id);
        if !remaining.contains(&door.id)
            || definition.is_none_or(|definition| model_key(&definition.model) != door.model)
        {
            commands.entity(entity).despawn();
        } else if let Some(definition) = definition {
            remaining.remove(&door.id);
            let replaced = door.redefined(definition);
            let hinge = state.world().doors().hinge_fraction(door.id);
            let lift = doors.lift_offset(door.id, now);
            let next = door.update_pose(definition, generation, (hinge, lift), time.delta_secs());
            if let Some(fraction) =
                passage_fraction(definition, generation, door.turned, (door.slide, lift))
            {
                hinges.0.insert(door.id, fraction);
            }
            if *transform != next {
                door.collider = models
                    .as_ref()
                    .and_then(|models| models.0.get(&door.model))
                    .and_then(|model| collider(model, &next));
                *transform = next;
            }
            if replaced {
                door.bridge = models
                    .as_ref()
                    .and_then(|models| models.0.get(&door.model))
                    .and_then(|model| {
                        lowered(definition, doors.solidity(door.id), generation, model)
                    });
            }
            bridges.extend(door.bridge.iter().map(|mesh| (door.id, Arc::clone(mesh))));
            obstacles.extend(
                door.collider
                    .iter()
                    .map(|mesh| (door.id, Arc::clone(mesh), doors.solidity(door.id))),
            );
            if doors.is_rideable_lift(door.id) {
                let model = models.as_ref().and_then(|models| models.0.get(&door.model));
                reach.0.insert(
                    door.id,
                    (
                        next.translation,
                        rider_reach(rider_radius(model, definition)),
                    ),
                );
            }
        }
    }
    let Some(models) = models else {
        if let Some(world) = collision
            .as_mut()
            .and_then(|collision| collision.0.as_mut())
        {
            world.set_door_obstacles(Vec::new());
            world.set_bridges(Vec::new());
        }
        return;
    };
    for id in remaining {
        let door = &state.world().doors().entries()[&id];
        let Some(model) = models.0.get(&model_key(&door.model)) else {
            continue;
        };
        let turned = turned(door, generation, doors.hinge_fraction(id), None, 0.0);
        let (slide, offset) = slide_pose(door, generation, None, 0.0);
        if let Some(fraction) = passage_fraction(
            door,
            generation,
            turned,
            (slide, doors.lift_offset(id, now)),
        ) {
            hinges.0.insert(id, fraction);
        }
        let transform = posed(door, turned, offset + rise(doors.lift_offset(id, now)));
        let collider = collider(model, &transform);
        let bridge = lowered(door, doors.solidity(id), generation, model);
        bridges.extend(bridge.iter().map(|mesh| (id, Arc::clone(mesh))));
        obstacles.extend(
            collider
                .iter()
                .map(|mesh| (id, Arc::clone(mesh), doors.solidity(id))),
        );
        if doors.is_rideable_lift(id) {
            reach.0.insert(
                id,
                (
                    transform.translation,
                    rider_reach(rider_radius(Some(model), door)),
                ),
            );
        }
        commands
            .spawn((
                crate::scene::SceneEntity,
                DoorEntity {
                    id,
                    model: model_key(&door.model),
                    turned,
                    slide,
                    definition: door.clone(),
                    collider,
                    bridge,
                },
                transform,
                Visibility::Inherited,
            ))
            .with_children(|parent| {
                for (mesh, material) in &model.primitives {
                    parent.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(material.clone())));
                }
            });
    }
    if let Some(world) = collision
        .as_mut()
        .and_then(|collision| collision.0.as_mut())
    {
        world.set_door_obstacles_with(obstacles);
        world.set_bridges(bridges);
    }
}

#[cfg(test)]
mod tests;
