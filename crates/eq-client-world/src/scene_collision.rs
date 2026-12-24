//! Static zone geometry and region adapters shared by movement and navigation.
use bevy::prelude::*;
use eq_client_assets::{ZoneAsset, ZonePrimitive};
use eq_client_core::movement::navmesh::{MainIsland, NavMesh};
/// The zone's collision, which every walker and fall is tested against; None
/// with no zone shown.
#[derive(Resource)]
pub struct Collision(pub Option<eq_client_core::movement::CollisionWorld>);

/// The upward faces of the zone's drawn terrain, for standing a model on.
#[derive(Resource)]
pub struct TerrainSurface(pub Vec<[Vec3; 3]>);

/// Prepared on the zone loader thread when the solid mesh has object faces.
#[derive(Resource)]
pub struct BareTerrain(pub eq_client_core::movement::ZoneTerrain);

/// Selects the player's movement world each frame, so changing profiles or
/// toggling the option also restores the original collision immediately.
#[derive(bevy::ecs::system::SystemParam)]
pub struct PlayerCollision<'w> {
    collision: Res<'w, Collision>,
    bare: Option<Res<'w, BareTerrain>>,
    options: Option<Res<'w, eq_client_state::options::OptionsState>>,
}

impl PlayerCollision<'_> {
    /// The collision the player's stride meets now; None with no zone shown.
    #[must_use]
    pub fn view(
        &self,
        online: &crate::online::OnlineState,
    ) -> Option<std::borrow::Cow<'_, eq_client_core::movement::CollisionWorld>> {
        Some(player_view(
            self.collision.0.as_ref()?,
            self.bare.as_deref(),
            self.options.as_deref(),
            online,
        ))
    }
}

/// The same profile- and capability-selected collision used for a player's stride.
pub fn player_view<'a>(
    world: &'a eq_client_core::movement::CollisionWorld,
    bare: Option<&BareTerrain>,
    options: Option<&eq_client_state::options::OptionsState>,
    online: &crate::online::OnlineState,
) -> std::borrow::Cow<'a, eq_client_core::movement::CollisionWorld> {
    use eq_client_core::{Capability, qol::Fix};
    if options.is_some_and(|options| options.options.qol.on(Fix::WalkThroughObjects))
        && (!online.enabled || online.world().can(Capability::GameplayDepartures))
    {
        let doors = online.world().doors();
        return std::borrow::Cow::Owned(
            world.for_object_passthrough(bare.map(|bare| &bare.0), |id| doors.is_rideable_lift(id)),
        );
    }
    std::borrow::Cow::Borrowed(world)
}

/// Where a zone object sits; the assets crate already placed it in the
/// renderer's frame.
pub fn object_transform(object: &eq_client_assets::ZoneObject) -> Transform {
    Transform {
        translation: Vec3::from_array(object.translation),
        rotation: Quat::from_array(object.rotation),
        scale: Vec3::from_array(object.scale),
    }
}

/// The zone's water and lava as its regions mark them.
pub struct ZoneLiquids(pub eq_client_assets::regions::ZoneRegions);

impl eq_client_core::movement::Liquids for ZoneLiquids {
    fn body_region(&self, origin: Vec3) -> Option<u8> {
        self.0.body_kind_at(origin.to_array()).map(|kind| kind.0)
    }

    fn surface_water_identity(&self, origin: Vec3) -> Option<usize> {
        self.0.surface_motion_water_identity(origin.to_array())
    }
    fn surface_water_below(
        &self,
        origin: Vec3,
        bottom: f32,
        water: eq_client_core::movement::SurfaceRegion,
        region: usize,
    ) -> Option<f32> {
        use eq_client_assets::regions::RegionKind;
        use eq_client_core::movement::SurfaceRegion;
        let kind = match water {
            SurfaceRegion::Air => return None,
            SurfaceRegion::Water => RegionKind::WATER,
            SurfaceRegion::Water2 => RegionKind::WATER_2,
            SurfaceRegion::Water3 => RegionKind::WATER_3,
        };
        self.0
            .surface_motion_water_below(origin.to_array(), bottom, kind, region)
    }
    fn surface_region(&self, at: Vec3) -> Option<eq_client_core::movement::SurfaceRegion> {
        use eq_client_assets::regions::RegionKind;
        use eq_client_core::movement::SurfaceRegion;
        match self.0.surface_motion_region(at.to_array())? {
            RegionKind::DRY => Some(SurfaceRegion::Air),
            RegionKind::WATER => Some(SurfaceRegion::Water),
            RegionKind::WATER_2 => Some(SurfaceRegion::Water2),
            RegionKind::WATER_3 => Some(SurfaceRegion::Water3),
            _ => None,
        }
    }

    fn surface_segment(
        &self,
        from: Vec3,
        to: Vec3,
        water: eq_client_core::movement::SurfaceRegion,
    ) -> bool {
        use eq_client_assets::regions::RegionKind;
        use eq_client_core::movement::SurfaceRegion;
        let kind = match water {
            SurfaceRegion::Air => return false,
            SurfaceRegion::Water => RegionKind::WATER,
            SurfaceRegion::Water2 => RegionKind::WATER_2,
            SurfaceRegion::Water3 => RegionKind::WATER_3,
        };
        self.0
            .surface_motion_segment(from.to_array(), to.to_array(), kind)
    }

    fn cache_fingerprint(&self) -> Option<u64> {
        Some(self.0.liquid_fingerprint())
    }

    fn liquid_at(&self, point: Vec3) -> Option<eq_client_core::movement::Liquid> {
        self.0.liquid_at(point.to_array()).map(movement_liquid)
    }

    fn region_known(&self, point: Vec3) -> bool {
        self.0.medium_at(point.to_array()).is_some()
    }

    fn wet_kind_at(&self, point: Vec3) -> eq_client_core::movement::water::WetKind {
        if self
            .0
            .kind_at(point.to_array())
            .is_some_and(eq_client_assets::regions::RegionKind::is_slower)
        {
            eq_client_core::movement::water::WetKind::Slower
        } else {
            eq_client_core::movement::water::WetKind::Normal
        }
    }

    fn segment_known(&self, from: Vec3, to: Vec3) -> bool {
        self.0.segment_known(from.to_array(), to.to_array())
    }

    fn passes_through(
        &self,
        from: Vec3,
        to: Vec3,
        liquid: eq_client_core::movement::Liquid,
    ) -> bool {
        self.0
            .passes_through(from.to_array(), to.to_array(), asset_liquid(liquid))
    }

    fn first_outside(
        &self,
        from: Vec3,
        to: Vec3,
        liquid: eq_client_core::movement::Liquid,
    ) -> Option<std::ops::Range<f64>> {
        self.0
            .first_outside(from.to_array(), to.to_array(), asset_liquid(liquid))
    }

    fn line_entry(&self, from: Vec3, to: Vec3) -> Option<Vec3> {
        self.0
            .zone_line_entry(from.to_array(), to.to_array())
            .map(Vec3::from_array)
    }

    fn water_surface_exit(&self, from: Vec3, to: Vec3) -> bool {
        self.0.water_surface_exit(from.to_array(), to.to_array())
    }

    fn liquid_surface(
        &self,
        top: Vec3,
        bottom: f32,
    ) -> Option<(f32, eq_client_core::movement::Liquid)> {
        self.0
            .liquid_surface(top.to_array(), bottom)
            .map(|(surface, liquid)| (surface, movement_liquid(liquid)))
    }

    fn within(&self, low: Vec3, high: Vec3) -> Option<Box<dyn eq_client_core::movement::Liquids>> {
        let regions = self.0.within(low.to_array(), high.to_array())?;
        Some(Box::new(Self(regions)))
    }
}

fn asset_liquid(liquid: eq_client_core::movement::Liquid) -> eq_client_assets::regions::Liquid {
    use eq_client_assets::regions::Liquid;
    match liquid {
        eq_client_core::movement::Liquid::Water => Liquid::Water,
        eq_client_core::movement::Liquid::Lava => Liquid::Lava,
    }
}

/// A liquid the zone's regions mark, as movement knows it.
fn movement_liquid(liquid: eq_client_assets::regions::Liquid) -> eq_client_core::movement::Liquid {
    use eq_client_assets::regions::Liquid;
    match liquid {
        Liquid::Water => eq_client_core::movement::Liquid::Water,
        Liquid::Lava => eq_client_core::movement::Liquid::Lava,
    }
}

/// Includes solid terrain and transformed object geometry, including hidden boundaries,
/// and the zone's water and lava.
/// A zone's solid geometry as movement and the camera meet it: its own
/// collision with its placed objects', and its water and lava; None where
/// it has none that can be built. For tools that weigh a zone's shape, such
/// as the character select spot proposer.
#[must_use]
pub fn zone_collision(zone: &ZoneAsset) -> Option<eq_client_core::movement::CollisionWorld> {
    build_collision(zone)
}

/// The zone's navigation mesh as zone entry builds it (the same triangles,
/// world and settings, so one cache serves both), read from or kept in the
/// cache under `settings_directory` when one is given, for `client`'s
/// headroom test. For the select spot tools; nothing opens a window.
///
/// # Errors
/// Says why no mesh could be built.
pub fn select_spot_mesh(
    settings_directory: Option<&std::path::Path>,
    zone_name: &str,
    zone: &ZoneAsset,
    client: eq_client_assets::ui::InstalledClient,
) -> Result<NavMesh, String> {
    let triangles = collision_triangles(zone);
    let world = collision_world(zone, triangles.clone(), None);
    eq_client_core::movement::navmesh::cache::load_or_build(
        settings_directory,
        zone_name,
        &triangles,
        world.as_ref(),
        &crate::zone_navmesh::settings(client, eq_client_assets::scale::ZoneScale::default()),
        eq_client_core::movement::navmesh::build_threads(),
        &std::sync::atomic::AtomicBool::new(false),
    )
    .map(|loaded| loaded.mesh)
    .ok_or_else(|| "the navigation mesh build stopped".to_owned())
}

/// The zone's main walkable area on `mesh`, its dry floor weighed as the
/// zone's regions mark water and lava ([`NavMesh::main_island`]). Our rule
/// for "where players walk".
#[must_use]
pub fn select_spot_main_island(zone: &ZoneAsset, mesh: &NavMesh) -> Option<MainIsland> {
    mesh.main_island(|at| zone.regions.liquid_at(at.to_array()).is_none())
}

/// How large an island must be, as a share of the main island's dry floor,
/// to count as walked: the mesh splits floors a player walks as one at
/// doors, lifts and pads, and can split one floor into islands of like
/// size. Ours.
const WALKED_SHARE: f32 = 0.5;

/// The islands a player walks on `mesh`: the main island and those near
/// its size ([`NavMesh::walked_islands`]).
fn walked_islands(zone: &ZoneAsset, mesh: &NavMesh) -> Vec<u32> {
    mesh.walked_islands(
        |at| zone.regions.liquid_at(at.to_array()).is_none(),
        WALKED_SHARE,
    )
}

/// Whether a player can walk to the floor under `feet` (the renderer's
/// frame): it lies on a walked island, or a walked island's drops lead
/// down to it. A floor the mesh doesn't cover (no collision under it) can't
/// be walked to.
fn walked_to(mesh: &NavMesh, walked: &[u32], feet: Vec3) -> bool {
    // Up none: how high one's stride takes them is the player's own.
    let down = eq_client_core::movement::Ledges::off(eq_client_core::movement::HARMLESS_DROP);
    mesh.locate(feet).is_some_and(|(polygon, _)| {
        let island = mesh.island_of(polygon);
        walked
            .iter()
            .any(|&from| mesh.island_reaches(from, island, down))
    })
}

/// What [`check_select_spot`] finds for one spot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpotVerdict {
    /// The preview stands on a floor a player can walk to.
    Reachable,
    /// The preview stands on a floor no walk from a walked island reaches.
    Unreachable {
        /// The floor's height, as the server's z.
        z: f32,
        /// Its island's floor area across, or None off the mesh.
        island_area: Option<f32>,
    },
    /// No floor under the spot: the preview uses the fallback.
    NoFloor,
    /// The mesh has no floor at all to weigh.
    NoMainIsland,
}

impl SpotVerdict {
    /// Whether the check flags the spot: an unreachable floor unless its
    /// row is kept, and no floor whatever the row says, since the preview
    /// then falls back to the zone's centre. A mesh with no floor is
    /// unknown, not flagged.
    #[must_use]
    pub const fn flagged(self, kept: bool) -> bool {
        match self {
            Self::Reachable | Self::NoMainIsland => false,
            Self::Unreachable { .. } => !kept,
            Self::NoFloor => true,
        }
    }

    /// Whether the check's line says "main island unclear": only on a
    /// flagged spot whose main island isn't clearly the main one. Most
    /// zones' meshes are split that way, so the words help only where a
    /// spot is in question.
    #[must_use]
    pub fn says_unclear(self, kept: bool, main: Option<MainIsland>) -> bool {
        self.flagged(kept) && main.is_some_and(|main| !main.clear())
    }
}

/// Whether the floor the preview stands a spot on can be walked to, and the
/// main island it was weighed against.
#[must_use]
pub fn check_select_spot(
    zone: &ZoneAsset,
    spot: &eq_client_core::select_spots::Spot,
    mesh: &NavMesh,
) -> (SpotVerdict, Option<MainIsland>) {
    let main = select_spot_main_island(zone, mesh);
    let walked = walked_islands(zone, mesh);
    let terrain = TerrainSurface::from_primitives(&zone.primitives);
    let verdict = match (terrain.spot_feet(spot), main) {
        (None, _) => SpotVerdict::NoFloor,
        (Some(_), None) => SpotVerdict::NoMainIsland,
        (Some(feet), Some(_)) if walked_to(mesh, &walked, feet) => SpotVerdict::Reachable,
        (Some(feet), Some(_)) => SpotVerdict::Unreachable {
            z: eq_client_core::axes::to_world(feet).z,
            island_area: mesh
                .locate(feet)
                .map(|(polygon, _)| mesh.island_area(mesh.island_of(polygon))),
        },
    };
    (verdict, main)
}

/// Proposes a selection spot using the same drawn terrain that stands the
/// preview, while retaining solid boundaries and objects for clearance.
/// Collision-only shells cannot stand a preview; passable liquid surfaces
/// can, and must therefore participate in the floor and liquid tests. Only
/// floors a player can walk to on `mesh` (the zone's, as
/// [`select_spot_mesh`] builds it) are weighed: on the main island or one
/// near its size, or reached from one by drops. None where the mesh has no
/// floor.
#[must_use]
pub fn propose_select_spot(
    zone: &ZoneAsset,
    mesh: &NavMesh,
) -> Option<eq_client_core::select_spots::Spot> {
    let walked = walked_islands(zone, mesh);
    if walked.is_empty() {
        return None;
    }
    let world = zone_collision(zone)?;
    let surfaces = eq_client_core::movement::CollisionWorld::new(
        TerrainSurface::from_primitives(&zone.primitives)
            .0
            .into_iter()
            .map(|triangle| triangle.map(|point| point.to_array())),
    )
    .ok()?;
    let floors =
        eq_client_core::movement::CollisionWorld::new(upward_triangles(&zone.primitives)).ok()?;
    let (min, max) = zone.bounds()?;
    eq_client_core::select_spots::propose(
        &world,
        &surfaces,
        &floors,
        (Vec3::from_array(min), Vec3::from_array(max)),
        |point| zone.regions.liquid_at(point.to_array()).is_some(),
        |feet| walked_to(mesh, &walked, feet),
    )
}

/// Faces whose transformed triangle winding points upward can stand a selection
/// character; a room's downward ceiling cannot, even though ordinary collision
/// rays hit both. Retain every face in `TerrainSurface` for placement and
/// enclosure tests.
fn upward_triangles(primitives: &[ZonePrimitive]) -> Vec<[[f32; 3]; 3]> {
    primitives
        .iter()
        .flat_map(|primitive| {
            primitive
                .indices
                .as_chunks::<3>()
                .0
                .iter()
                .filter_map(|indices| {
                    let [a, b, c] =
                        indices.map(|index| primitive.positions.get(index as usize).copied());
                    let triangle = [
                        Vec3::from_array(a?),
                        Vec3::from_array(b?),
                        Vec3::from_array(c?),
                    ];
                    // The asset loader has already transformed WLD positions
                    // and winding through eq-client-axes. Shading normals are
                    // not an authority for which side of a floor is visible.
                    let normal = (triangle[1] - triangle[0]).cross(triangle[2] - triangle[0]);
                    (normal.y > 0.0).then(|| triangle.map(|point| point.to_array()))
                })
        })
        .collect()
}

#[cfg(test)]
#[path = "selection_geometry_tests.rs"]
mod selection_geometry_tests;

/// The zone's collision with its placed objects, without a swim origin.
#[must_use]
pub fn build_collision(zone: &ZoneAsset) -> Option<eq_client_core::movement::CollisionWorld> {
    collision_world(zone, collision_triangles(zone), None)
}

/// The zone's collision triangles with every placed object's: the solids the
/// walker meets, doors aside. A ladder's are smooth.
#[must_use]
pub fn collision_triangles(zone: &ZoneAsset) -> Vec<[[f32; 3]; 3]> {
    let mut triangles = zone.collision.clone();
    for (object, model) in placed(zone) {
        if let Some(ladder) = ladder(object, model) {
            triangles.extend(ladder);
        } else {
            triangles.extend(object_triangles(object, model));
        }
    }
    triangles
}

/// The zone's placed objects, each with its model.
fn placed(
    zone: &ZoneAsset,
) -> impl Iterator<Item = (&eq_client_assets::ZoneObject, &eq_client_assets::ZoneModel)> {
    let model = |index| zone.models.get(index);
    zone.objects
        .iter()
        .filter_map(move |object| Some((object, model(object.model)?)))
}

fn object_triangles(
    object: &eq_client_assets::ZoneObject,
    model: &eq_client_assets::ZoneModel,
) -> impl Iterator<Item = [[f32; 3]; 3]> {
    let transform = object_transform(object).to_matrix();
    model.collision.iter().map(move |triangle| {
        triangle.map(|p| transform.transform_point3(Vec3::from_array(p)).to_array())
    })
}

/// The solid of an object that is a ladder, as the program knows one: by the
/// start of its model's name (`eqgame.exe` 0x479295).
fn ladder(
    object: &eq_client_assets::ZoneObject,
    model: &eq_client_assets::ZoneModel,
) -> Option<Vec<[[f32; 3]; 3]>> {
    model
        .name
        .get(..6)
        .filter(|start| start.eq_ignore_ascii_case("LADDER"))?;
    let triangles: Vec<_> = object_triangles(object, model).collect();
    eq_client_core::movement::smooth_ladder(&triangles)
}

/// Which of the zone's [`collision_triangles`] are ladders'.
fn ladders(zone: &ZoneAsset) -> Vec<std::ops::Range<u32>> {
    let mut end = zone.collision.len();
    let mut ladders = Vec::new();
    for (object, model) in placed(zone) {
        let start = end;
        let ladder = ladder(object, model);
        end += ladder.as_ref().map_or(model.collision.len(), Vec::len);
        // The collision world counts its triangles in as many bits.
        if ladder.is_some()
            && let (Ok(start), Ok(end)) = (start.try_into(), end.try_into())
        {
            ladders.push(start..end);
        }
    }
    ladders
}

/// One collision world over `triangles`, the zone's [`collision_triangles`],
/// with the zone's liquids as its body regions where `swim_origin` asks for Titanium swimming; None where
/// the triangles build no world.
#[must_use]
pub fn collision_world(
    zone: &ZoneAsset,
    triangles: Vec<[[f32; 3]; 3]>,
    swim_origin: Option<f32>,
) -> Option<eq_client_core::movement::CollisionWorld> {
    attach_zone(
        zone,
        eq_client_core::movement::CollisionWorld::new(triangles),
        swim_origin,
    )
}

/// Ladder ranges and liquid providers depend on more than the triangles.
/// Even a reused index gets this entry's own providers and body origin.
pub(crate) fn attach_zone(
    zone: &ZoneAsset,
    index: Result<eq_client_core::movement::CollisionWorld, String>,
    swim_origin: Option<f32>,
) -> Option<eq_client_core::movement::CollisionWorld> {
    let world = index.map(|world| world.with_ladders(ladders(zone)));
    match world {
        Ok(world) if let Some(origin) = swim_origin => {
            let regions = zone.regions.clone().with_titanium_liquids();
            Some(if regions.liquid_region_count() == 0 {
                world.with_body_region_source(ZoneLiquids(regions))
            } else {
                // The player's own moves swim lava too, as the program's
                // do (R49-26); routes this client chooses keep it apart.
                let own = zone.regions.clone().with_titanium_own_liquids();
                world
                    .with_liquids(ZoneLiquids(regions))
                    .with_own_liquids(ZoneLiquids(own))
                    .with_swim_origin(origin)
            })
        }
        // A dry zone has no liquids to guard, but its body reads its region.
        Ok(world) if zone.regions.liquid_region_count() == 0 => {
            Some(world.with_body_region_source(ZoneLiquids(zone.regions.clone())))
        }
        Ok(world) => Some(world.with_liquids(ZoneLiquids(zone.regions.clone()))),
        Err(error) => {
            warn!("Collision unavailable: {error}");
            None
        }
    }
}

impl TerrainSurface {
    /// The faces of the zone's drawn primitives.
    #[must_use]
    pub fn from_primitives(primitives: &[ZonePrimitive]) -> Self {
        let triangles = primitives
            .iter()
            .flat_map(|primitive| {
                primitive
                    .indices
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .filter_map(|indices| {
                        Some([
                            Vec3::from_array(*primitive.positions.get(indices[0] as usize)?),
                            Vec3::from_array(*primitive.positions.get(indices[1] as usize)?),
                            Vec3::from_array(*primitive.positions.get(indices[2] as usize)?),
                        ])
                    })
            })
            .collect();
        Self(triangles)
    }

    /// Where the character select preview stands a spot's character, in
    /// the renderer's frame: on the first drawn floor at or below the
    /// spot's height and a little above it, or at the spot's own height for
    /// a spot [`afloat`](eq_client_core::select_spots::Spot::afloat). None
    /// with no floor there.
    #[must_use]
    pub fn spot_feet(&self, spot: &eq_client_core::select_spots::Spot) -> Option<Vec3> {
        let point = Vec3::from_array(eq_client_core::render_position(spot.position()));
        if spot.afloat {
            return Some(point);
        }
        let floor = self.height_below(
            point.x,
            point.z,
            point.y + eq_client_core::select_spots::ABOVE_FLOOR,
        )?;
        Some(Vec3::new(point.x, floor, point.z))
    }

    /// The highest drawn face under (`x`, `z`) at or below `ceiling`.
    #[must_use]
    pub fn height_below(&self, x: f32, z: f32, ceiling: f32) -> Option<f32> {
        self.0
            .iter()
            .filter_map(|triangle| triangle_height_at(*triangle, x, z))
            .filter(|height| *height <= ceiling)
            .max_by(f32::total_cmp)
    }

    /// The highest drawn face under (`x`, `z`).
    #[must_use]
    pub fn height_at(&self, x: f32, z: f32) -> Option<f32> {
        self.0
            .iter()
            .filter_map(|triangle| triangle_height_at(*triangle, x, z))
            .max_by(f32::total_cmp)
    }
}

/// The height of `triangle` above (`position_x`, `position_z`); None
/// outside it or for a vertical face.
#[must_use]
pub fn triangle_height_at(triangle: [Vec3; 3], position_x: f32, position_z: f32) -> Option<f32> {
    let [vertex_a, vertex_b, vertex_c] = triangle;
    let denominator = (vertex_b.z - vertex_c.z) * (vertex_a.x - vertex_c.x)
        + (vertex_c.x - vertex_b.x) * (vertex_a.z - vertex_c.z);
    if denominator.abs() < 0.001 {
        return None;
    }
    let first = ((vertex_b.z - vertex_c.z) * (position_x - vertex_c.x)
        + (vertex_c.x - vertex_b.x) * (position_z - vertex_c.z))
        / denominator;
    let second = ((vertex_c.z - vertex_a.z) * (position_x - vertex_c.x)
        + (vertex_a.x - vertex_c.x) * (position_z - vertex_c.z))
        / denominator;
    let third = 1.0 - first - second;
    if first < -0.001 || second < -0.001 || third < -0.001 {
        return None;
    }
    Some(first * vertex_a.y + second * vertex_b.y + third * vertex_c.y)
}

#[cfg(test)]
#[path = "scene_floor_support_tests.rs"]
mod floor_support_tests;

#[cfg(test)]
mod tests;
