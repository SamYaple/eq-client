//! Better Water ([`Fix::BetterWater`]): a configurable look for the zone's water
//! and lava surfaces, departing from the original client on purpose.
//!
//! The official client draws a liquid surface as a flat texture flipping
//! through its frames a few times a second, unlit, sometimes opaque or cut
//! out by its colour key, and fogs the view evenly while the camera is under it.
//! With the setting on, each surface the zone's regions show to be the top
//! of water or lava wears [`WaterMaterial`] instead (`water.wesl`): frames
//! blend into each other and flow in two layers, the surface is see-through
//! looking down and reflects the sky at a glance, ripples catch the sun,
//! deeper water darkens, foam gathers along the shore, and the view under
//! the surface is hazed. Turning it off puts the plain material and the
//! original's fog back.
//!
//! Only the drawn scene changes: no movement, region, collision or swim
//! rule reads anything here.

use crate::{lighting::FogLight, underwater::UnderwaterView};
use bevy::{
    asset::embedded_asset,
    camera::Hdr,
    core_pipeline::prepass::DepthPrepass,
    pbr::{
        DistanceFog, ExtendedMaterial, FogFalloff, MaterialExtension, MaterialPlugin,
        ScreenSpaceTransmission,
    },
    prelude::*,
    reflect::Reflect,
    render::{
        render_resource::{AsBindGroup, Face, ShaderType},
        view::ColorGrading,
    },
    shader::ShaderRef,
};
use eq_client_assets::{ZonePrimitive, regions::Liquid, regions::ZoneRegions};
use eq_client_core::qol::Fix;
use std::collections::{HashMap, HashSet};

mod sheets;
pub use sheets::{DrawnLiquids, Sheets};

/// A zone material wearing the water look.
pub type WaterMaterial = ExtendedMaterial<StandardMaterial, WaterLook>;

/// The water look's own inputs, beside the plain material it extends.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct WaterLook {
    #[uniform(100)]
    params: WaterParams,
    /// The frame showing now.
    #[texture(101)]
    #[sampler(102)]
    frame: Option<Handle<Image>>,
    /// The frame it blends into.
    #[texture(103)]
    #[sampler(104)]
    next: Option<Handle<Image>>,
    /// Directional sky image, updated by the display reflection controls.
    #[texture(105, dimension = "cube")]
    #[sampler(106)]
    reflection: Option<Handle<Image>>,
}

/// Mirrors `Water` in `water.wesl`.
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType, Reflect)]
struct WaterParams {
    /// The sky's colour at the horizon (rgb).
    sky: Vec4,
    /// Toward the sun (xyz) and how strongly it shines, 0 to 1 (w).
    sun_direction: Vec4,
    /// The sun's colour (rgb).
    sun_color: Vec4,
    /// What the texture is tinted by where the liquid is shallow (rgb).
    shallow: Vec4,
    /// The colour of deep liquid (rgb) and how fast depth reaches it (a).
    deep: Vec4,
    /// When the frame began (x), seconds each frame shows (y), 1 for lava
    /// (z), and 1 when the scene's depth is drawn first (w).
    timing: Vec4,
    /// Rich Lighting's lights on the water: 1 while it is on (x), their
    /// soft ceiling (y), and 1 outdoors (z), as its own surfaces take them
    /// ([`crate::rich_light::RichState::water_light`]).
    rich: Vec4,
    /// Whether a directional sky reflection is available.
    has_reflection: Vec4,
}

impl MaterialExtension for WaterLook {
    fn fragment_shader() -> ShaderRef {
        "embedded://eq_client_world/water.wesl".into()
    }

    fn enable_shadows() -> bool {
        false
    }

    // Water reads the scene's depth behind it, so it must stay out of that
    // depth itself.
    fn enable_prepass() -> bool {
        false
    }
}

/// A terrain draw that is the top of a liquid, and what its look draws from.
#[derive(Component)]
pub struct WaterSurface {
    liquid: Liquid,
    /// Full-colour frames in animation order; one for a still surface.
    frames: Vec<Handle<Image>>,
    /// Seconds each frame shows.
    frame_secs: f32,
    /// The look, made the first time the setting is on.
    look: Option<Handle<WaterMaterial>>,
    /// The frame the look shows, once it has shown one.
    shown: Option<u64>,
}

impl WaterSurface {
    pub(crate) fn frames(&self) -> &[Handle<Image>] {
        &self.frames
    }

    pub(crate) fn replace_frames(&mut self, frames: Vec<Handle<Image>>) {
        self.frames = frames;
        self.look = None;
        self.shown = None;
    }
    /// A liquid's surface with its frames, each shown `frame_millis`.
    #[must_use]
    pub fn new(
        liquid: Liquid,
        frames: Vec<Handle<Image>>,
        frame_millis: Option<std::num::NonZeroU32>,
    ) -> Self {
        Self {
            liquid,
            frames,
            frame_secs: frame_millis.map_or(1.0, |millis| {
                std::time::Duration::from_millis(u64::from(millis.get())).as_secs_f32()
            }),
            look: None,
            shown: None,
        }
    }
}

/// Which kind of terrain a liquid's surface merges as, never 0 (ordinary
/// terrain): water only with water, lava only with lava.
pub fn merge_kind(liquid: Liquid) -> u8 {
    match liquid {
        Liquid::Water => 1,
        Liquid::Lava => 2,
    }
}

/// The plain material a surface wears while the look is off.
#[derive(Component)]
struct Parked(Handle<StandardMaterial>);

/// Triangles flatter than this (the cosine of their tilt) count as level.
const LEVEL: f32 = 0.95;
/// How far above and below a level triangle its sides are probed.
const PROBE: f32 = 0.5;

/// Which liquid a terrain primitive is the top of, if any: most of its level,
/// passable triangles have the liquid just below and none just above. Walls,
/// falls, floors and underwater ground aren't surfaces, and a zone filled
/// with water throughout has solid floors, which the `solid` centroids
/// (from [`solid_centroids`]) rule out.
pub fn surface_liquid<S: std::hash::BuildHasher>(
    primitive: &ZonePrimitive,
    regions: &ZoneRegions,
    solid: &HashSet<[i64; 3], S>,
) -> Option<Liquid> {
    let (mut water, mut lava, mut other) = (0_usize, 0_usize, 0_usize);
    for triangle in primitive.indices.as_chunks::<3>().0 {
        let Some([a, b, c]) = triangle
            .iter()
            .map(|&index| {
                primitive
                    .positions
                    .get(index as usize)
                    .copied()
                    .map(Vec3::from)
            })
            .collect::<Option<Vec<_>>>()
            .and_then(|corners| <[Vec3; 3]>::try_from(corners).ok())
        else {
            continue;
        };
        let normal = (b - a).cross(c - a).normalize_or_zero();
        if normal.y.abs() < LEVEL {
            continue;
        }
        let centre = (a + b + c) / 3.0;
        let below = regions.liquid_at((centre - Vec3::Y * PROBE).to_array());
        let above = regions.liquid_at((centre + Vec3::Y * PROBE).to_array());
        match (below, above) {
            _ if solid.contains(&centroid_key(centre)) => other += 1,
            (Some(Liquid::Water), None) => water += 1,
            (Some(Liquid::Lava), None) => lava += 1,
            _ => other += 1,
        }
    }
    let surface = water.max(lava);
    (surface >= 1 && surface * 2 >= water + lava + other).then_some(if lava > water {
        Liquid::Lava
    } else {
        Liquid::Water
    })
}

/// Which liquid each primitive is the top of, by [`surface_liquid`], and
/// then by its sheet: zones draw some of a surface with no liquid region
/// under it (South Qeynos's canals at -20), so a level piece that is not
/// solid, wears the same texture as a found surface and lies at that
/// surface's height is the same water.
pub fn surface_liquids<S: std::hash::BuildHasher>(
    primitives: &[ZonePrimitive],
    regions: &ZoneRegions,
    solid: &HashSet<[i64; 3], S>,
) -> Vec<Option<Liquid>> {
    let mut found: Vec<_> = primitives
        .iter()
        .map(|primitive| surface_liquid(primitive, regions, solid))
        .collect();
    let mut sheets = std::collections::HashMap::new();
    for (primitive, liquid) in primitives.iter().zip(&found) {
        if let (Some(texture), Some(liquid)) = (primitive.texture, liquid) {
            for (_, centre) in level_triangles(primitive) {
                sheets.insert((texture, height_key(centre.y)), *liquid);
            }
        }
    }
    for (primitive, liquid) in primitives.iter().zip(&mut found) {
        let Some(texture) = primitive.texture else {
            continue;
        };
        if liquid.is_some() {
            continue;
        }
        let level: Vec<_> = level_triangles(primitive).collect();
        let triangles = primitive.indices.len() / 3;
        if level.is_empty() || level.len() * 2 < triangles {
            continue;
        }
        let mut same = level.iter().map(|(_, centre)| {
            (!solid.contains(&centroid_key(*centre)))
                .then(|| sheets.get(&(texture, height_key(centre.y))).copied())
                .flatten()
        });
        let first = same.next().flatten();
        if first.is_some() && same.all(|other| other == first) {
            *liquid = first;
        }
    }
    found
}

/// A primitive's level triangles: their normals and centres.
fn level_triangles(primitive: &ZonePrimitive) -> impl Iterator<Item = (Vec3, Vec3)> + '_ {
    level_corners(primitive).map(|(normal, [(_, a), (_, b), (_, c)])| (normal, (a + b + c) / 3.0))
}

/// The same triangles by their corners: each one's vertex and place.
fn level_corners(
    primitive: &ZonePrimitive,
) -> impl Iterator<Item = (Vec3, [(usize, Vec3); 3])> + '_ {
    let corner = |index: u32| {
        let index = index as usize;
        Some((index, Vec3::from(*primitive.positions.get(index)?)))
    };
    let triangles = primitive.indices.as_chunks::<3>().0;
    triangles.iter().filter_map(move |&[a, b, c]| {
        let corners = [corner(a)?, corner(b)?, corner(c)?];
        let [a, b, c] = corners.map(|(_, at)| at);
        let normal = (b - a).cross(c - a).normalize_or_zero();
        (normal.y.abs() >= LEVEL).then_some((normal, corners))
    })
}

#[allow(clippy::cast_possible_truncation)] // Zone heights are small.
fn height_key(height: f32) -> i64 {
    (height * 4.0).round() as i64
}

/// The zone's solid triangles by centroid, for [`surface_liquid`].
pub fn solid_centroids(collision: &[[[f32; 3]; 3]]) -> HashSet<[i64; 3]> {
    collision
        .iter()
        .map(|[a, b, c]| centroid_key((Vec3::from(*a) + Vec3::from(*b) + Vec3::from(*c)) / 3.0))
        .collect()
}

#[allow(clippy::cast_possible_truncation)] // Zone coordinates are small.
fn centroid_key(point: Vec3) -> [i64; 3] {
    (point * 4.0).round().to_array().map(|value| value as i64)
}

/// Registers Better Water's material and its systems.
pub fn register(app: &mut App) {
    material(app);
    crate::underwater::register(app);
    systems(app);
}

/// Dresses the water for the frame, once the day's light and the sky are set.
fn systems(app: &mut App) {
    app.init_resource::<FogLight>()
        .add_systems(
            Update,
            (wear, even_light, depth, animate, rich_lit)
                .chain()
                .in_set(eq_client_state::Slot::Ahead),
        )
        .add_systems(
            Update,
            (
                // The haze is the camera's fog, whose colour the sky's horizon and
                // the surface both take: either in the zone's fog would stand out
                // as a pale band from below. The surface mirrors the sky.
                underwater
                    .after(crate::daylight::update)
                    .before(crate::sky::refresh_sky),
                weather.after(crate::sky::refresh_sky),
            )
                .chain()
                .in_set(crate::sky::Seen),
        );
}

/// The material and its shader, without the systems that dress the zone.
fn material(app: &mut App) {
    embedded_asset!(app, "water.wesl");
    app.add_plugins(MaterialPlugin::<WaterMaterial>::default());
}

fn better(options: &eq_client_state::options::OptionsState) -> bool {
    options.options.qol.on(Fix::BetterWater)
}

/// A liquid mesh's positions, normals and vertex colours.
type Evened<'a> = (&'a [[f32; 3]], &'a [[f32; 3]], &'a [[f32; 4]]);

/// The same, copied out of the mesh.
type Taken = (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 4]>);

/// How far apart the points are that a liquid's light is evened over: wide,
/// since the zone's baked light can climb from dim to full within a single
/// piece, and the bend where it turns shows as a line across the water.
const EVEN_CELL: f32 = 128.0;

/// Light, in a vertex colour, as one plane of liquid takes it: the zone
/// bakes light into each piece of a surface on its own, so neighbouring
/// pieces can disagree along their shared edge. The plain look's half
/// transparency hides that; Better Water's deeper colour shows it as a
/// hard line across the water. So each level of each liquid is treated as
/// one plane (each side of it apart: the sheet facing down bakes its own
/// light for the view from below): every vertex spreads its colour over the nearest points of
/// a grid, and every vertex then takes the blend of those points, which
/// changes smoothly across piece edges and mesh cells alike.
fn even_colours(meshes: &[Evened<'_>]) -> Vec<Vec<[f32; 4]>> {
    // The four grid points around a level point, and how much each counts.
    let around = |position: &[f32; 3], normal: &[f32; 3]| {
        let x = position[0] / EVEN_CELL - 0.5;
        let z = position[2] / EVEN_CELL - 0.5;
        let (ix, iz) = (x.floor(), z.floor());
        let (fx, fz) = (x - ix, z - iz);
        let level = height_key(position[1]) * 2 + i64::from(normal[1] < 0.0);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "zone coordinates are far inside i64"
        )]
        let (ix, iz) = (ix as i64, iz as i64);
        [
            ((ix, iz, level), (1.0 - fx) * (1.0 - fz)),
            ((ix + 1, iz, level), fx * (1.0 - fz)),
            ((ix, iz + 1, level), (1.0 - fx) * fz),
            ((ix + 1, iz + 1, level), fx * fz),
        ]
    };
    let mut points: HashMap<(i64, i64, i64), ([f32; 4], f32)> = HashMap::new();
    for (positions, normals, colours) in meshes {
        for ((position, normal), colour) in positions.iter().zip(normals.iter()).zip(colours.iter())
        {
            for (key, weight) in around(position, normal) {
                let point = points.entry(key).or_insert(([0.0; 4], 0.0));
                for (sum, channel) in point.0.iter_mut().zip(colour) {
                    *sum += channel * weight;
                }
                point.1 += weight;
            }
        }
    }
    meshes
        .iter()
        .map(|(positions, normals, colours)| {
            positions
                .iter()
                .zip(normals.iter())
                .zip(colours.iter())
                .map(|((position, normal), own)| {
                    let mut sum = [0.0; 4];
                    let mut total = 0.0;
                    for (key, weight) in around(position, normal) {
                        if let Some((point, count)) = points.get(&key)
                            && *count > 0.0
                        {
                            for (out, channel) in sum.iter_mut().zip(point) {
                                *out += channel / count * weight;
                            }
                            total += weight;
                        }
                    }
                    if total > 0.0 {
                        sum.map(|channel| channel / total)
                    } else {
                        *own
                    }
                })
                .collect()
        })
        .collect()
}

/// A mesh's positions, normals and colours, copied out; no colours when it
/// has none for each position.
fn taken(mesh: Option<&Mesh>) -> Taken {
    let positions = match mesh.and_then(|mesh| mesh.attribute(Mesh::ATTRIBUTE_POSITION)) {
        Some(bevy::mesh::VertexAttributeValues::Float32x3(all)) => all.clone(),
        _ => Vec::new(),
    };
    let normals = match mesh.and_then(|mesh| mesh.attribute(Mesh::ATTRIBUTE_NORMAL)) {
        Some(bevy::mesh::VertexAttributeValues::Float32x3(all)) if all.len() == positions.len() => {
            all.clone()
        }
        _ => vec![[0.0, 1.0, 0.0]; positions.len()],
    };
    let colours = match mesh.and_then(|mesh| mesh.attribute(Mesh::ATTRIBUTE_COLOR)) {
        Some(bevy::mesh::VertexAttributeValues::Float32x4(all)) if all.len() == positions.len() => {
            all.clone()
        }
        _ => Vec::new(),
    };
    (positions, normals, colours)
}

/// What evening the light last changed in each water mesh: the change
/// to each vertex's colour, and how many meshes there were.
struct Evening {
    changes: HashMap<AssetId<Mesh>, Vec<[f32; 4]>>,
    meshes: usize,
}

/// While Better Water is on, evens the zone light across each liquid
/// surface ([`even_colours`]), and has the light write the zone's own
/// colours afresh when it is turned off.
///
/// The whole of it is worked out when the zone light colours every mesh
/// afresh (a new zone, the setting turned on) and again when a change of the
/// hour has reached every mesh. The light a torch carries rewrites only the
/// parts near it, often as its bearer walks, and changes smoothly from one
/// piece to the next, and the hour's comes to a few meshes a frame, so those
/// parts take the same change as before rather than the whole sea being
/// worked again.
fn even_light(
    options: Res<eq_client_state::options::OptionsState>,
    scene: Option<ResMut<crate::lighting::SceneLights>>,
    surfaces: Query<&Mesh3d, With<WaterSurface>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut evening: Local<Option<Evening>>,
) {
    let Some(mut scene) = scene else {
        *evening = None;
        return;
    };
    let fresh = std::mem::take(&mut scene.fresh);
    let spread_out = std::mem::take(&mut scene.spread_out);
    let written = std::mem::take(&mut scene.written);
    if !better(&options) {
        if evening.take().is_some() {
            scene.recolour();
        }
        return;
    }
    let handles: Vec<_> = {
        let mut seen = HashSet::new();
        surfaces
            .iter()
            .filter(|mesh| seen.insert(mesh.0.id()))
            .map(|mesh| mesh.0.id())
            .collect()
    };
    // What was written since shows its own colours: it takes the same change,
    // unless all of it was written.
    let last = evening.take().filter(|_| !fresh);
    if let Some(last) = &last {
        for (id, start, count) in written {
            let Some(change) = last
                .changes
                .get(&id)
                .and_then(|change| change.get(start..start + count))
            else {
                continue;
            };
            if let Some(mut mesh) = meshes.get_mut(id)
                && let Some(bevy::mesh::VertexAttributeValues::Float32x4(all)) =
                    mesh.attribute_mut(Mesh::ATTRIBUTE_COLOR)
                && let Some(part) = all.get_mut(start..start + count)
            {
                for (colour, by) in part.iter_mut().zip(change) {
                    for (channel, by) in colour.iter_mut().zip(by) {
                        *channel += by;
                    }
                }
            }
        }
    }
    if !spread_out
        && last
            .as_ref()
            .is_some_and(|last| last.meshes == handles.len())
    {
        *evening = last;
        return;
    }
    let taken: Vec<Taken> = handles
        .iter()
        .map(|id| {
            let (positions, normals, mut colours) = taken(meshes.get(*id));
            // The zone light's own colours, before the change they show.
            if let Some(change) = last.as_ref().and_then(|last| last.changes.get(id)) {
                for (colour, by) in colours.iter_mut().zip(change) {
                    for (channel, by) in colour.iter_mut().zip(by) {
                        *channel -= by;
                    }
                }
            }
            (positions, normals, colours)
        })
        .collect();
    let views: Vec<Evened<'_>> = taken
        .iter()
        .filter(|(_, _, colours)| !colours.is_empty())
        .map(|(positions, normals, colours)| {
            (positions.as_slice(), normals.as_slice(), colours.as_slice())
        })
        .collect();
    let mut even = even_colours(&views).into_iter();
    let mut changes = HashMap::new();
    for (id, (_, _, colours)) in handles.iter().zip(&taken) {
        if colours.is_empty() {
            continue;
        }
        let Some(evened) = even.next() else {
            break;
        };
        let change = evened
            .iter()
            .zip(colours)
            .map(|(evened, own)| std::array::from_fn(|channel| evened[channel] - own[channel]))
            .collect();
        changes.insert(*id, change);
        if let Some(mut mesh) = meshes.get_mut(*id) {
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, evened);
        }
    }
    *evening = Some(Evening {
        changes,
        meshes: handles.len(),
    });
}

/// A surface with whichever material it wears now.
type Wearers = (
    Entity,
    &'static mut WaterSurface,
    Option<&'static MeshMaterial3d<StandardMaterial>>,
    Option<&'static Parked>,
);

/// What makes two surfaces' looks the same: the liquid, the frames it
/// flips through and how fast, and which side it hides. Surfaces alike
/// wear one look, so they draw together and the look changes once a frame
/// tick for all of them.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Alike {
    lava: bool,
    frames: Vec<AssetId<Image>>,
    frame_secs: u32,
    cull: Option<Face>,
}

impl Alike {
    fn of(surface: &WaterSurface, plain: Option<&StandardMaterial>) -> Self {
        let lava = surface.liquid == Liquid::Lava;
        Self {
            lava,
            frames: surface.frames.iter().map(Handle::id).collect(),
            frame_secs: surface.frame_secs.to_bits(),
            cull: plain.and_then(|plain| plain.cull_mode),
        }
    }
}

/// Puts the look on each surface while the setting is on, and the plain
/// material back when it is off. The looks made are remembered weakly, so
/// a look goes once no surface wears it.
fn wear(
    mut commands: Commands,
    options: Res<eq_client_state::options::OptionsState>,
    mut surfaces: Query<Wearers>,
    plain: Res<Assets<StandardMaterial>>,
    mut looks: ResMut<Assets<WaterMaterial>>,
    mut made: Local<std::collections::HashMap<Alike, AssetId<WaterMaterial>>>,
) {
    let on = better(&options);
    for (entity, mut surface, material, parked) in &mut surfaces {
        let base = match (on, material, parked) {
            (true, Some(material), None) => &material.0,
            // A fresh surface can replace one that already wears a look.
            // Keep its plain material and resolve the new frames together.
            (true, None, Some(parked)) if surface.look.is_none() => &parked.0,
            (false, _, Some(parked)) => {
                commands
                    .entity(entity)
                    .remove::<(Parked, MeshMaterial3d<WaterMaterial>)>()
                    .insert(MeshMaterial3d(parked.0.clone()));
                continue;
            }
            _ => continue,
        };
        let look = surface.look.clone().unwrap_or_else(|| {
            let plain = plain.get(base);
            let alike = Alike::of(&surface, plain);
            let look = made
                .get(&alike)
                .and_then(|id| looks.get_strong_handle(*id))
                .unwrap_or_else(|| {
                    let look = looks.add(new_look(&surface, plain));
                    made.insert(alike, look.id());
                    look
                });
            surface.look = Some(look.clone());
            look
        });
        surface.shown = None;
        commands
            .entity(entity)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert((Parked(base.clone()), MeshMaterial3d(look)));
    }
    made.retain(|_, id| looks.contains(*id));
}

fn new_look(surface: &WaterSurface, plain: Option<&StandardMaterial>) -> WaterMaterial {
    let lava = surface.liquid == Liquid::Lava;
    let base = StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: None,
        // Water is drawn over a copy of the scene behind it (the
        // transmissive pass), which it bends, tints and reflects itself;
        // lava is plain and opaque.
        alpha_mode: AlphaMode::Opaque,
        specular_transmission: if lava { 0.0 } else { 1.0 },
        unlit: true,
        // Zones build water two-sided from two sheets in the same plane,
        // one facing up and one facing down: each keeps the side its plain
        // material shows, or the two would fight for the same pixels.
        double_sided: plain.is_some_and(|plain| plain.double_sided),
        cull_mode: plain.map_or(Some(Face::Back), |plain| plain.cull_mode),
        fog_enabled: true,
        ..default()
    };
    let (shallow, deep) = if lava {
        (
            Vec4::new(1.2, 0.9, 0.7, 0.0),
            Vec4::new(0.35, 0.05, 0.0, 0.5),
        )
    } else {
        (
            Vec4::new(0.85, 1.05, 1.0, 0.0),
            Vec4::new(0.015, 0.055, 0.07, 0.04),
        )
    };
    let frame = surface.frames.first().cloned();
    ExtendedMaterial {
        base,
        extension: WaterLook {
            params: WaterParams {
                sky: Vec4::new(0.55, 0.65, 0.75, 1.0),
                sun_direction: Vec4::new(0.3, 0.8, 0.5, 1.0).normalize(),
                sun_color: Vec4::ONE,
                shallow,
                deep,
                timing: Vec4::new(0.0, surface.frame_secs, f32::from(u8::from(lava)), 0.0),
                rich: Vec4::ZERO,
                has_reflection: Vec4::ZERO,
            },
            next: surface.frames.get(1).cloned().or_else(|| frame.clone()),
            reflection: None,
            frame,
        },
    }
}

/// Draws the scene's depth first while the setting is on, so water knows
/// how deep it is where it is seen.
fn depth(
    mut commands: Commands,
    options: Res<eq_client_state::options::OptionsState>,
    cameras: Query<(Entity, Has<DepthPrepass>), With<crate::camera::OrbitCamera>>,
) {
    let on = better(&options);
    for (camera, has) in &cameras {
        if on && !has {
            commands
                .entity(camera)
                .insert((DepthPrepass, ScreenSpaceTransmission::default()));
        } else if !on && has {
            commands
                .entity(camera)
                .remove::<(DepthPrepass, ScreenSpaceTransmission)>();
        }
    }
}

/// Moves each look to the frame the clock shows; the shader blends toward
/// the next one in between.
fn animate(
    time: Res<Time>,
    cameras: Query<Has<DepthPrepass>, With<crate::camera::OrbitCamera>>,
    mut surfaces: Query<(&mut WaterSurface, &MeshMaterial3d<WaterMaterial>)>,
    mut looks: ResMut<Assets<WaterMaterial>>,
) {
    // The shader's clock is the same wrapped time.
    let now = time.elapsed_secs_wrapped();
    let deep = f32::from(u8::from(cameras.iter().any(|has| has)));
    // Surfaces alike share a look: the first of them moves it.
    let mut moved = HashSet::new();
    for (mut surface, material) in &mut surfaces {
        let count = surface.frames.len().max(1) as u64;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let tick = (now / surface.frame_secs).floor().max(0.0) as u64;
        if surface.shown == Some(tick) {
            continue;
        }
        if !moved.insert(material.0.id()) {
            surface.shown = Some(tick);
            continue;
        }
        let Some(mut look) = looks.get_mut(&material.0) else {
            continue;
        };
        let at = |step: u64| {
            usize::try_from((tick + step) % count)
                .ok()
                .and_then(|index| surface.frames.get(index).cloned())
        };
        look.extension.frame = at(0);
        look.extension.next = at(1);
        // The wrapped clock stays within an hour, well inside f32's range.
        #[allow(clippy::cast_precision_loss)]
        let began = tick as f32 * surface.frame_secs;
        look.extension.params.timing.x = began;
        look.extension.params.timing.w = deep;
        surface.shown = Some(tick);
    }
}

/// Gives the looks the sky they reflect and the sun they glint in, when
/// either changes.
fn weather(
    online: Res<crate::online::OnlineState>,
    (clear, reflected): (Option<Res<ClearColor>>, Option<Res<crate::sky::Sky>>),
    suns: Query<(&DirectionalLight, &GlobalTransform), With<crate::daylight::Sun>>,
    fogs: Query<&DistanceFog, With<crate::camera::OrbitCamera>>,
    surfaces: Query<&MeshMaterial3d<WaterMaterial>>,
    mut looks: ResMut<Assets<WaterMaterial>>,
    mut last: Local<Option<(Vec4, Vec4, Vec4)>>,
) {
    // The zone's fog is the colour of its horizon, else its sky; before a
    // zone has said (offline), a clear day's.
    let sky = fogs
        .iter()
        .next()
        .map(|fog| fog.color)
        .or_else(|| {
            online
                .world()
                .sky()
                .and_then(|_| clear.map(|clear| clear.0))
        })
        .unwrap_or(Color::srgb(0.52, 0.68, 0.86))
        .to_linear();
    let sky = Vec4::new(sky.red, sky.green, sky.blue, 1.0);
    let reflection = reflected.as_deref().and_then(crate::sky::Sky::reflection);
    let (sun_direction, sun_color) = suns.iter().next().map_or(
        (Vec4::new(0.3, 0.8, 0.5, 0.0), Vec4::ONE),
        |(light, place)| {
            let toward = place.back().as_vec3();
            let strength = (light.illuminance / crate::daylight::DAY_SUN).clamp(0.0, 1.0);
            let color = light.color.to_linear();
            (
                toward.extend(strength),
                Vec4::new(color.red, color.green, color.blue, 1.0),
            )
        },
    );
    let now = (sky, sun_direction, sun_color);
    let fresh = surfaces.iter().any(|material| {
        looks.get(&material.0).is_some_and(|look| {
            look.extension.params.sky != sky || look.extension.reflection.as_ref() != reflection
        })
    });
    if *last == Some(now) && !fresh {
        return;
    }
    *last = Some(now);
    let looks_worn: HashSet<_> = surfaces.iter().map(|material| material.0.id()).collect();
    for id in looks_worn {
        if let Some(mut look) = looks.get_mut(id) {
            look.extension.reflection = reflection.cloned();
            let params = &mut look.extension.params;
            params.has_reflection.x = f32::from(u8::from(reflection.is_some()));
            params.sky = sky;
            params.sun_direction = sun_direction;
            params.sun_color = sun_color;
        }
    }
}

/// Gives the looks Rich Lighting's state, so its lights fall on the water
/// while it is on, when it changes or a look is new.
fn rich_lit(
    rich: Option<Res<crate::rich_light::RichState>>,
    surfaces: Query<&MeshMaterial3d<WaterMaterial>>,
    mut looks: ResMut<Assets<WaterMaterial>>,
) {
    let now = rich.map_or(Vec4::ZERO, |rich| rich.water_light());
    let stale: HashSet<_> = surfaces
        .iter()
        .map(|material| material.0.id())
        .filter(|id| {
            looks
                .get(*id)
                .is_some_and(|look| look.extension.params.rich != now)
        })
        .collect();
    for id in stale {
        if let Some(mut look) = looks.get_mut(id) {
            look.extension.params.rich = now;
        }
    }
}

/// Worn by the camera while the haze under water or lava is its fog.
#[derive(Component)]
pub struct Haze {
    /// The haze, as the camera wears it.
    pub fog: DistanceFog,
    /// Whether the sky's dome is drawn behind it.
    pub domed: bool,
    /// The zone's own fog, if it has any.
    zone: Option<DistanceFog>,
}

#[cfg(test)]
impl Haze {
    /// Worn over no zone fog, for the tests of what else goes by it.
    pub(crate) const fn over_nothing(fog: DistanceFog) -> Self {
        Self {
            fog,
            domed: true,
            zone: None,
        }
    }
}

/// Whether two of the client's fogs, linear all, look the same.
fn same_fog(a: &DistanceFog, b: &DistanceFog) -> bool {
    let range = |fog: &DistanceFog| match fog.falloff {
        FogFalloff::Linear { start, end } => Some((start, end)),
        _ => None,
    };
    a.color == b.color && range(a) == range(b)
}

/// How far above a point under the surface the surface is, found by
/// stepping up until the liquid ends; none past `limit`.
fn depth_below_surface(
    world: &eq_client_core::movement::CollisionWorld,
    at: Vec3,
    limit: f32,
) -> Option<f32> {
    const STEP: f32 = 2.0;
    let mut above = 0.0;
    while above < limit {
        above += STEP;
        if world.liquid_at(at + Vec3::Y * above).is_none() {
            // Halve back to the surface.
            let (mut wet, mut dry) = (above - STEP, above);
            for _ in 0..4 {
                let middle = f32::midpoint(wet, dry);
                if world.liquid_at(at + Vec3::Y * middle).is_some() {
                    wet = middle;
                } else {
                    dry = middle;
                }
            }
            return Some(f32::midpoint(wet, dry));
        }
    }
    None
}

/// The camera's parts that [`underwater`] reads and changes.
type Divers = (
    Entity,
    &'static Transform,
    Option<&'static DistanceFog>,
    Option<&'static Haze>,
    Option<&'static ColorGrading>,
    Has<Hdr>,
);

/// The client's linear fog without the sun's glow in it.
fn plain_fog(color: Vec3, start: f32, end: f32) -> DistanceFog {
    DistanceFog {
        color: Color::srgb(color.x, color.y, color.z),
        directional_light_color: Color::NONE,
        directional_light_exponent: 8.0,
        falloff: FogFalloff::Linear { start, end },
    }
}

/// Better Water's haze in a liquid, `down` being 0 just under the surface and
/// 1 two hundred units down.
fn better_haze(liquid: Liquid, down: f32) -> DistanceFog {
    if liquid == Liquid::Lava {
        return plain_fog(Vec3::new(0.55, 0.12, 0.02), 0.0, 18.0);
    }
    let shallow = Vec3::new(0.08, 0.26, 0.3);
    let deep = Vec3::new(0.02, 0.07, 0.11);
    // Whole steps of colour, so the sky, which takes it, is not redrawn
    // for every inch a diver sinks.
    let color = (shallow.lerp(deep, down) * 255.0).round() / 255.0;
    plain_fog(color, 8.0 - 6.0 * down, 170.0 - 70.0 * down)
}

/// The haze over the view while the camera is under water or lava; the
/// zone's own fog is put back when it comes out. It follows the camera's
/// move of the frame, so the frame that crosses the surface already has it.
///
/// Better Water's is deeper and darker the further down the camera is, with
/// the shimmer and light shafts of [`UnderwaterView`], and stays easy to see
/// through: it only closes in far off. Without it the program's own fog is
/// drawn ([`crate::lighting::HourLight::liquid_fog`]), and no sky.
#[allow(clippy::too_many_arguments)] // Bevy system parameters.
fn underwater(
    mut commands: Commands,
    options: Res<eq_client_state::options::OptionsState>,
    collision: Res<crate::scene_collision::Collision>,
    time: Res<Time>,
    online: Res<crate::online::OnlineState>,
    suns: Query<(&DirectionalLight, &GlobalTransform), With<crate::daylight::Sun>>,
    cameras: Query<Divers, With<crate::camera::OrbitCamera>>,
    drawn: DrawnLiquids,
    (hour, mut clear): (Res<FogLight>, ResMut<ClearColor>),
    mut sunlit: Local<Option<SunlitGrid>>,
) {
    let Ok((camera, place, fog, worn, grading, graded_after)) = cameras.single() else {
        return;
    };
    let at = place.translation;
    let world = collision.0.as_ref();
    // The day writes the zone's fog afresh each frame: what the camera wears
    // is the zone's unless it is still the haze.
    let zone = match (worn, fog) {
        (Some(haze), Some(fog)) if same_fog(fog, &haze.fog) => haze.zone.clone(),
        (_, fog) => fog.cloned(),
    };
    let Some(liquid) = drawn.at(at).filter(|_| better(&options)) else {
        let mut camera = commands.entity(camera);
        if worn.is_some() {
            camera.remove::<UnderwaterView>();
        }
        let given = hour
            .0
            .filter(|_| !better(&options))
            .and_then(|hour| hour.liquid_fog(drawn.kind(at)?));
        if let Some((shown, start, end)) = given {
            // The program's colour is what the screen shows, so the night's
            // grading, which the ground gets with the fog on it, is taken off.
            let shown = Vec3::from_array(shown);
            let color = grading.map_or(shown, |grading| crate::sky::ungraded(shown, grading));
            // What the fog leaves of the scene, behind which nothing is drawn.
            let behind = grading
                .filter(|_| !graded_after)
                .map_or(color, |grading| crate::sky::graded(color, grading));
            let fog = plain_fog(color, start, end);
            clear.0 = Color::srgb(behind.x, behind.y, behind.z);
            camera.insert((
                fog.clone(),
                Haze {
                    fog,
                    domed: false,
                    zone,
                },
            ));
        } else if worn.is_some() {
            camera.remove::<Haze>();
            match zone {
                Some(zone) => camera.insert(zone),
                None => camera.remove::<DistanceFog>(),
            };
        }
        return;
    };
    let liquid = match liquid {
        eq_client_core::movement::Liquid::Lava => Liquid::Lava,
        eq_client_core::movement::Liquid::Water => Liquid::Water,
    };
    let lava = liquid == Liquid::Lava;
    let depth = world
        .and_then(|world| depth_below_surface(world, at, 400.0))
        .unwrap_or(400.0);
    // 0 just under the surface, 1 two hundred units down.
    let down = (depth / 200.0).clamp(0.0, 1.0);
    let haze = better_haze(liquid, down);
    commands.entity(camera).insert((
        haze.clone(),
        Haze {
            fog: haze,
            domed: true,
            zone,
        },
    ));
    // Sunlight bends toward straight down as it enters the water; a zone
    // that isn't outdoors has its sun in its vertex colours alone.
    let outdoors = online
        .world()
        .sky()
        .is_none_or(|sky| crate::daylight::outdoors(&sky));
    let (sun, toward) = suns.iter().next().map_or((1.0, Vec3::Y), |(light, place)| {
        (
            (light.illuminance / crate::daylight::DAY_SUN).clamp(0.0, 1.0),
            place.back().as_vec3(),
        )
    });
    let shafts = if lava || !outdoors {
        Vec4::ZERO
    } else {
        // Shafts fade with depth, and go with the sun at night.
        Vec4::new(0.55, 0.85, 0.8, 0.15 * (1.0 - down) * sun)
    };
    // Where the surface overhead can see the sun: shafts fall only there.
    let surface = at.y + depth;
    let grid = match (world, shafts.w > 0.0) {
        (Some(world), true) => {
            let wanted = SunlitGrid::around(at, surface, toward);
            if sunlit.as_ref().is_none_or(|grid| !grid.covers(&wanted)) {
                *sunlit = Some(wanted.cast(world));
            }
            sunlit.as_ref()
        }
        _ => None,
    };
    commands.entity(camera).insert(UnderwaterView {
        shafts,
        light: into_water(toward).extend(depth),
        state: Vec4::new(
            time.elapsed_secs_wrapped(),
            depth,
            f32::from(u8::from(lava)),
            0.0,
        ),
        grid: grid.map_or(Vec4::ZERO, SunlitGrid::placement),
        open: grid.map_or([UVec4::ZERO; 32], |grid| grid.open),
    });
}

/// Which spots of the water's surface around the camera can see the sun,
/// one bit for each [`SunlitGrid::CELL`]-wide square of a
/// [`SunlitGrid::SIDE`]-square grid: a ray from each spot toward the sun
/// that hits nothing solid lets light down there. Cast again when the
/// camera has moved a good way, the sun has turned, or the surface changed.
struct SunlitGrid {
    /// The grid's corner (x, z), snapped so small moves keep it.
    corner: Vec2,
    surface: f32,
    toward: Vec3,
    open: [UVec4; 32],
}

impl SunlitGrid {
    const SIDE: usize = 64;
    const CELL: f32 = 4.0;
    /// How far the corner snaps: the camera stays at least a quarter of the
    /// grid from its edge.
    const SNAP: f32 = 32.0;
    /// How far toward the sun a spot looks for cover: far enough for roofs,
    /// bridges, docks and tunnels over the water, short of the invisible
    /// walls and ceilings zones close themselves in with.
    const REACH: f32 = 50.0;

    fn around(at: Vec3, surface: f32, toward: Vec3) -> Self {
        #[allow(clippy::cast_precision_loss)] // A small constant.
        let half = Self::SIDE as f32 * Self::CELL / 2.0;
        let corner = (Vec2::new(at.x, at.z) / Self::SNAP).round() * Self::SNAP - Vec2::splat(half);
        Self {
            corner,
            surface,
            toward: Vec3::new(toward.x, toward.y.max(0.25), toward.z).normalize(),
            open: [UVec4::ZERO; 32],
        }
    }

    fn covers(&self, wanted: &Self) -> bool {
        self.corner == wanted.corner
            && (self.surface - wanted.surface).abs() < 1.0
            && self.toward.dot(wanted.toward) > 0.9995
    }

    fn cast(mut self, world: &eq_client_core::movement::CollisionWorld) -> Self {
        for index in 0..Self::SIDE * Self::SIDE {
            #[allow(clippy::cast_precision_loss)] // Small grid indices.
            let (x, z) = (
                (index % Self::SIDE) as f32 + 0.5,
                (index / Self::SIDE) as f32 + 0.5,
            );
            let spot = Vec3::new(
                self.corner.x + x * Self::CELL,
                self.surface + 0.3,
                self.corner.y + z * Self::CELL,
            );
            if world.ray_distance(spot, self.toward, Self::REACH).is_none() {
                let packed = index / 32;
                self.open[packed / 4][packed % 4] |= 1 << (index % 32);
            }
        }
        self
    }

    /// The grid's corner (xy) and cell size (z) for the shader, with w set
    /// to say it is there.
    fn placement(&self) -> Vec4 {
        Vec4::new(self.corner.x, self.corner.y, Self::CELL, 1.0)
    }
}

/// The way sunlight travels once it is in the water, for a sun in
/// direction `toward`: bent toward straight down at the surface (water's
/// index 1.33). A sun at or under the horizon still lights from high up,
/// as the sky's glow does.
fn into_water(toward: Vec3) -> Vec3 {
    let toward = Vec3::new(toward.x, toward.y.max(0.25), toward.z).normalize();
    let incoming = -toward;
    let ratio = 1.0 / 1.33;
    let cos_in = toward.y;
    let cos_out = (1.0 - ratio * ratio * (1.0 - cos_in * cos_in)).sqrt();
    (incoming * ratio + Vec3::Y * (ratio * cos_in - cos_out)).normalize()
}

#[cfg(test)]
mod drawn_tests;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use eq_client_assets::MaterialMode;

    fn square(height: f32, up: bool) -> ZonePrimitive {
        let positions = vec![
            [0.0, height, 0.0],
            [10.0, height, 0.0],
            [0.0, height, 10.0],
            [10.0, height, 10.0],
        ];
        let indices = if up {
            vec![0, 2, 1, 1, 2, 3]
        } else {
            vec![0, 1, 2, 1, 3, 2]
        };
        ZonePrimitive {
            positions,
            normals: vec![[0.0, 1.0, 0.0]; 4],
            texture_coordinates: vec![[0.0, 0.0]; 4],
            indices,
            texture: None,
            material_mode: MaterialMode::Opaque,
            light: Vec::new(),
        }
    }

    #[test]
    fn a_level_passable_sheet_over_water_is_its_surface() {
        // Water fills everything below 0.
        let regions = ZoneRegions::test_liquid_surface(0.0, Liquid::Water);
        let none = HashSet::new();
        for up in [true, false] {
            assert_eq!(
                surface_liquid(&square(0.0, up), &regions, &none),
                Some(Liquid::Water)
            );
        }
        // The pool's floor is under the water, and dry ground above it.
        assert_eq!(surface_liquid(&square(-5.0, true), &regions, &none), None);
        assert_eq!(surface_liquid(&square(5.0, true), &regions, &none), None);
        // A solid sheet at the waterline is ground, not a surface.
        let floor = square(0.0, true);
        let solid = solid_centroids(
            &floor
                .indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(|t| {
                    t.iter()
                        .map(|&i| floor.positions[i as usize])
                        .collect::<Vec<_>>()
                })
                .map(|t| [t[0], t[1], t[2]])
                .collect::<Vec<_>>(),
        );
        assert_eq!(surface_liquid(&floor, &regions, &solid), None);
        // A piece of the sheet stored as a single triangle is still it.
        let mut single = square(0.0, true);
        single.indices.truncate(3);
        assert_eq!(
            surface_liquid(&single, &regions, &none),
            Some(Liquid::Water)
        );
        // Pieces in the surface's texture count at its height, not at the
        // floor's.
        let textured = |height| ZonePrimitive {
            texture: Some(3),
            ..square(height, true)
        };
        assert_eq!(
            surface_liquids(&[textured(0.0), textured(-5.0)], &regions, &none),
            vec![Some(Liquid::Water), None]
        );
        let lava = ZoneRegions::test_liquid_surface(0.0, Liquid::Lava);
        assert_eq!(
            surface_liquid(&square(0.0, true), &lava, &none),
            Some(Liquid::Lava)
        );
    }

    fn water_app() -> App {
        let mut app = App::new();
        app.init_resource::<eq_client_state::options::OptionsState>()
            .init_resource::<Time>()
            .insert_resource(Assets::<StandardMaterial>::default())
            .insert_resource(Assets::<WaterMaterial>::default())
            .insert_resource(Assets::<Image>::default())
            .add_systems(Update, (wear, animate).chain());
        app.world_mut()
            .resource_mut::<eq_client_state::options::OptionsState>()
            .options
            .qol
            .set(Fix::BetterWater, true);
        app
    }

    pub(crate) fn sheet(red: u8) -> eq_client_assets::ZoneAsset {
        let mut primitive = square(0.0, true);
        primitive.texture = Some(0);
        primitive.material_mode = MaterialMode::Masked;
        eq_client_assets::ZoneAsset {
            short_name: "sheet".into(),
            regions: default(),
            primitives: vec![primitive],
            terrain_materials: vec![eq_client_assets::TerrainMaterial {
                double_sided: true,
                animation: Some(eq_client_assets::TextureAnimation {
                    frames: vec![0, 1],
                    frame_millis: std::num::NonZeroU32::new(250).unwrap(),
                    skip_frames: false,
                }),
                blend: None,
                glows: false,
            }],
            textures: [red, red + 1]
                .into_iter()
                .enumerate()
                .map(|(i, r)| eq_client_assets::ZoneTexture {
                    name: format!("sheet{i}.bmp"),
                    width: 1,
                    height: 1,
                    rgba8: vec![r, 0, 0, 255],
                    color_key: Some([r, 0, 0]),
                    compressed: None,
                })
                .collect(),
            point_lights: vec![],
            day_light: None,
            sky_light: None,
            own_ambient: [0.0; 3],
            models: vec![],
            objects: vec![],
            prepared_textures: eq_client_assets::prepared::Textures::default(),
            objects_unplaced: 0,
            object_skins_skipped: 0,
            object_lights_skipped: 0,
            pictureless: Vec::new(),
            layout: eq_client_assets::ZoneLayout::default(),
            surface_light: eq_client_assets::SurfaceLight::default(),
            collision: vec![],
        }
    }

    pub(crate) fn lit_sheet() -> (App, Entity, Entity, Entity) {
        use crate::{gpu_assets, rich_light, scene::SceneEntity};
        let (mut app, mesh, _) = rich_light::tests::palace();
        app.init_resource::<Assets<Image>>()
            .init_resource::<Assets<WaterMaterial>>()
            .add_systems(Update, (wear, animate).chain().after(rich_light::grade));
        let world = app.world_mut();
        for option in [Fix::RichLighting, Fix::BetterWater] {
            world
                .resource_mut::<eq_client_state::options::OptionsState>()
                .options
                .qol
                .set(option, true);
        }
        let ground = world
            .query_filtered::<Entity, With<Mesh3d>>()
            .single(world)
            .unwrap();
        let mut zone = sheet(10);
        let (mut bindings, images) = gpu_assets::ZoneTextures::upload(
            &mut zone,
            &mut *world.resource_mut::<Assets<Image>>(),
        );
        let (frames, interval) =
            gpu_assets::opaque_frames(Some(0), zone.terrain_materials.first(), &images);
        let draw = gpu_assets::create_terrain_primitives(
            zone.primitives,
            &zone.terrain_materials,
            &images,
            &mut Assets::default(),
            &mut *world.resource_mut::<Assets<StandardMaterial>>(),
        )
        .pop()
        .unwrap();
        bindings.terrain(&draw, MaterialMode::Masked);
        let scene = world.spawn((SceneEntity, bindings)).id();
        world.entity_mut(ground).insert((
            SceneEntity,
            MeshMaterial3d(draw.material.clone()),
            draw.animation.unwrap(),
        ));
        let water = world
            .spawn((
                SceneEntity,
                Mesh3d(mesh),
                MeshMaterial3d(draw.material),
                WaterSurface::new(Liquid::Water, frames, interval),
            ))
            .id();
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(300));
        app.update();
        (app, scene, ground, water)
    }

    #[test]
    fn one_refresh_replaces_the_lit_mask_and_opaque_water_together_or_neither() {
        use crate::{gpu_assets::ZoneTextures, rich_light::RichMaterial, scene::SceneEntity};
        let (mut app, scene, ground, water) = lit_sheet();
        let check = |app: &App, red: u8| {
            let world = app.world();
            let light = &world.get::<MeshMaterial3d<RichMaterial>>(ground).unwrap().0;
            let drawn = &world
                .resource::<Assets<RichMaterial>>()
                .get(light)
                .unwrap()
                .base;
            let wet = &world.get::<MeshMaterial3d<WaterMaterial>>(water).unwrap().0;
            let look = &world
                .resource::<Assets<WaterMaterial>>()
                .get(wet)
                .unwrap()
                .extension;
            let pixel = |handle: &Option<Handle<Image>>| {
                let image = world
                    .resource::<Assets<Image>>()
                    .get(handle.as_ref().unwrap())
                    .unwrap();
                image.data.as_ref().unwrap()[..4].to_vec()
            };
            let dry = &world.get::<crate::rich_light::Parked>(ground).unwrap().0;
            assert_eq!(dry, &world.get::<Parked>(water).unwrap().0);
            let source = world
                .resource::<Assets<StandardMaterial>>()
                .get(dry)
                .unwrap();
            assert_eq!(source.base_color_texture, drawn.base_color_texture);
            assert_eq!(pixel(&drawn.base_color_texture), [red, 0, 0, 0]);
            // The water clock is on frame one throughout, with no artificial tick.
            assert_eq!(pixel(&look.frame), [red + 1, 0, 0, 255]);
            assert_eq!(pixel(&look.next), [red, 0, 0, 255]);
            (light.id(), wet.id())
        };
        let old = check(&app, 10);
        // An unbound water image fails the last staging pass, after the
        // replacement material and terrain frames have been resolved.
        let unknown = app
            .world_mut()
            .resource_mut::<Assets<Image>>()
            .add(Image::default());
        let extra = app
            .world_mut()
            .spawn((
                SceneEntity,
                WaterSurface::new(Liquid::Water, vec![unknown], None),
            ))
            .id();
        assert!(!ZoneTextures::replace(
            app.world_mut(),
            scene,
            sheet(20).into()
        ));
        app.world_mut().despawn(extra);
        app.update();
        assert_eq!(check(&app, 10), old);
        for red in [40, 70, 10] {
            assert!(ZoneTextures::replace(
                app.world_mut(),
                scene,
                sheet(red).into()
            ));
            app.update();
            let current = check(&app, red);
            assert_ne!(current.0, old.0);
            assert_ne!(current.1, old.1);
        }
    }

    #[test]
    fn replacing_one_surface_splits_its_cached_look_even_within_the_same_tick() {
        let mut app = water_app();
        let [first, second, changed] = {
            let mut images = app.world_mut().resource_mut::<Assets<Image>>();
            std::array::from_fn(|_| images.add(Image::default()))
        };
        let plain = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial::default());
        let surface = |a: &Handle<Image>| {
            WaterSurface::new(
                Liquid::Water,
                vec![a.clone(), second.clone()],
                std::num::NonZeroU32::new(250),
            )
        };
        let [left, right] = std::array::from_fn(|_| {
            app.world_mut()
                .spawn((surface(&first), MeshMaterial3d(plain.clone())))
                .id()
        });
        let worn = |app: &App, id| {
            app.world()
                .get::<MeshMaterial3d<WaterMaterial>>(id)
                .unwrap()
                .0
                .id()
        };
        let enable = |app: &mut App, on| {
            app.world_mut()
                .resource_mut::<eq_client_state::options::OptionsState>()
                .options
                .qol
                .set(Fix::BetterWater, on);
            app.update();
        };
        // Stay on frame 1. A replacement on frame 0 must update the next
        // image without resetting the phase or touching the other surface.
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(300));
        app.update();
        let original = worn(&app, right);
        assert_eq!(worn(&app, left), original);
        for enabled in [false, true] {
            enable(&mut app, enabled);
            app.world_mut().entity_mut(left).insert(surface(&changed));
            enable(&mut app, true);
            let replacement = worn(&app, left);
            assert_ne!(replacement, original);
            assert_eq!(worn(&app, right), original);
            let looks = app.world().resource::<Assets<WaterMaterial>>();
            for (id, next) in [(original, &first), (replacement, &changed)] {
                let ext = &looks.get(id).unwrap().extension;
                assert_eq!(ext.frame.as_ref(), Some(&second));
                assert_eq!(ext.next.as_ref(), Some(next));
            }
            enable(&mut app, false);
            for id in [left, right] {
                let material = app
                    .world()
                    .get::<MeshMaterial3d<StandardMaterial>>(id)
                    .unwrap();
                assert_eq!(material.0, plain);
                assert!(app.world().get::<Parked>(id).is_none());
            }
            app.world_mut().entity_mut(left).insert(surface(&first));
            enable(&mut app, true);
            assert_eq!(worn(&app, left), original);
        }
    }

    #[test]
    fn surfaces_alike_wear_one_look_and_it_moves_once_a_tick() {
        let mut app = water_app();
        let (ripple, swell) = {
            let mut images = app.world_mut().resource_mut::<Assets<Image>>();
            (images.add(Image::default()), images.add(Image::default()))
        };
        let plain = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial::default());
        let frames = vec![ripple.clone(), swell.clone()];
        let millis = std::num::NonZeroU32::new(250);
        let surfaces = [
            WaterSurface::new(Liquid::Water, frames.clone(), millis),
            WaterSurface::new(Liquid::Water, frames.clone(), millis),
            WaterSurface::new(Liquid::Water, frames.clone(), millis),
            WaterSurface::new(Liquid::Lava, frames, millis),
            WaterSurface::new(Liquid::Water, vec![swell], millis),
        ]
        .map(|surface| {
            app.world_mut()
                .spawn((surface, MeshMaterial3d(plain.clone())))
                .id()
        });
        app.update();
        app.update();
        let worn: Vec<_> = surfaces
            .iter()
            .map(|&surface| {
                app.world()
                    .get::<MeshMaterial3d<WaterMaterial>>(surface)
                    .expect("wears the look")
                    .0
                    .id()
            })
            .collect();
        // The three alike share one; lava and other frames have their own.
        assert_eq!(worn[0], worn[1]);
        assert_eq!(worn[0], worn[2]);
        assert_ne!(worn[0], worn[3]);
        assert_ne!(worn[0], worn[4]);
        assert_ne!(worn[3], worn[4]);
        assert_eq!(app.world().resource::<Assets<WaterMaterial>>().len(), 3);
        // Each surface has the tick shown, though only the first moved it.
        for &surface in &surfaces {
            assert!(
                app.world()
                    .get::<WaterSurface>(surface)
                    .unwrap()
                    .shown
                    .is_some()
            );
        }
        // Off, every surface wears the plain material again.
        app.world_mut()
            .resource_mut::<eq_client_state::options::OptionsState>()
            .options
            .qol
            .set(Fix::BetterWater, false);
        app.update();
        for &surface in &surfaces {
            assert!(
                app.world()
                    .get::<MeshMaterial3d<StandardMaterial>>(surface)
                    .is_some()
            );
        }
    }

    /// The zone's fog in [`diver`]'s scene.
    const PALE: [u8; 3] = [204, 204, 230];

    fn pale_fog(end: f32) -> DistanceFog {
        DistanceFog {
            color: Color::srgb_u8(PALE[0], PALE[1], PALE[2]),
            falloff: FogFalloff::Linear { start: 50.0, end },
            ..default()
        }
    }

    /// How far the zone's fog lets the view reach at this hour.
    #[derive(Resource)]
    struct Reach(f32);

    /// An outdoor zone in pale fog with a sheet of water at height 0, a sky
    /// over it, and the camera 20 under it.
    fn diver() -> (App, Entity) {
        use eq_client_core::clock::{Fog, ZoneSky};
        use eq_client_state::online::testing;

        let mut online = crate::online::OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(1));
        let fog = Fog {
            color: PALE,
            near: 50.0,
            far: 600.0,
        };
        testing::news(
            &mut online,
            [eq_client_core::WorldEvent::Sky(ZoneSky {
                sky: 1,
                time_type: 2,
                fog: [fog; 4],
            })],
        );
        let mut options = eq_client_state::options::OptionsState::default();
        options.options.qol.set(Fix::BetterWater, true);
        // The clock stands still, so a reflection that waited for its next
        // second would keep the colour it had on the other side.
        options
            .options
            .presentation
            .select(eq_client_core::options::DisplayChoice::SkyUpdateInterval, 4);
        let floor = eq_client_core::movement::CollisionWorld::new([[
            [-9.0, -90.0, -9.0],
            [-9.0, -90.0, 9.0],
            [9.0, -90.0, 0.0],
        ]])
        .expect("a floor")
        .with_liquids(crate::scene_collision::ZoneLiquids(
            ZoneRegions::test_liquid_surface(0.0, Liquid::Water),
        ));
        let pale = Color::srgb_u8(PALE[0], PALE[1], PALE[2]);
        let mut plain = Assets::<StandardMaterial>::default();
        let material = plain.add(StandardMaterial::default());
        let mut app = App::new();
        app.insert_resource(online)
            .insert_resource(options)
            .insert_resource(crate::scene_collision::Collision(Some(floor)))
            .insert_resource(ClearColor(pale))
            .insert_resource(plain)
            .insert_resource(Assets::<WaterMaterial>::default())
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<Mesh>>()
            .insert_resource(Reach(600.0))
            .init_resource::<Time>();
        crate::sky::install(&mut app);
        systems(&mut app);
        app.add_systems(
            Update,
            // As the day's light does each frame.
            (|mut fogs: Query<&mut DistanceFog>, reach: Res<Reach>| {
                for mut fog in &mut fogs {
                    *fog = pale_fog(reach.0);
                }
            })
            .before(crate::sky::refresh_sky)
            .before(underwater),
        );
        app.world_mut().spawn((
            WaterSurface::new(
                Liquid::Water,
                vec![Handle::default()],
                std::num::NonZeroU32::new(250),
            ),
            MeshMaterial3d(material),
        ));
        let camera = app
            .world_mut()
            .spawn((
                crate::camera::OrbitCamera {
                    focus: Vec3::ZERO,
                    radius: 120.0,
                    yaw: 0.0,
                    pitch: -0.5,
                    pulled: None,
                    view: default(),
                    look: 0.0,
                },
                Transform::from_xyz(0.0, -20.0, 0.0),
                pale_fog(600.0),
                Projection::default(),
            ))
            .id();
        (app, camera)
    }

    /// The colours of what a far view fades to: the camera's fog, the
    /// water's surface, the sky's horizon and the reflection's.
    fn far_colours(app: &App, camera: Entity) -> [(&'static str, [u8; 3]); 4] {
        let world = app.world();
        // Straight down, below any cloud, a sky is its horizon's colour.
        let horizon = |sky: Option<&Handle<Image>>| {
            let images = world.resource::<Assets<Image>>();
            let image = images.get(sky.expect("a sky")).expect("a drawn sky");
            let face = (image.width() * image.width() * 4) as usize;
            let texels = image.data.as_ref().expect("its texels");
            std::array::from_fn(|channel| texels[face * 3 + channel])
        };
        let fog = world.get::<DistanceFog>(camera).expect("the camera's fog");
        let sky = world.get::<bevy::light::Skybox>(camera).expect("a sky");
        let looks = world.resource::<Assets<WaterMaterial>>();
        let (_, look) = looks.iter().next().expect("the surface wears a look");
        let surface = look.extension.params.sky;
        let surface = Color::linear_rgb(surface.x, surface.y, surface.z);
        [
            ("fog", fog.color.to_srgba().to_u8_array_no_alpha()),
            ("surface", surface.to_srgba().to_u8_array_no_alpha()),
            ("sky", horizon(sky.image.as_ref())),
            ("reflection", horizon(look.extension.reflection.as_ref())),
        ]
    }

    /// From below everything far off fades to the haze, though the day
    /// writes the zone's pale fog afresh each frame: a part in the zone's
    /// colour stands out as a pale band. Above, all take the zone's again.
    /// The frame that takes the camera across has every part right: one frame
    /// late, a flash of the other side's light shows at each crossing.
    #[test]
    fn the_sky_and_the_surface_take_the_haze_from_below_and_the_zones_fog_from_above() {
        let (mut app, camera) = diver();
        let move_to = |app: &mut App, height: f32| {
            // The camera's own move, which the scene for it follows.
            app.world_mut()
                .get_mut::<Transform>(camera)
                .unwrap()
                .translation
                .y = height;
            app.update();
        };
        for _ in 0..3 {
            app.update();
        }
        for height in [-20.0, 0.01, -0.01, 20.0, -20.0] {
            move_to(&mut app, height);
            let parts = far_colours(&app, camera);
            let expected = if height > 0.0 { PALE } else { parts[0].1 };
            assert_eq!(parts.map(|(part, _)| (part, expected)), parts, "{height}");
            assert_eq!(parts[0].1 == PALE, height > 0.0, "{height}");
        }
        // The hour changed the zone's fog under water: it isn't put back as
        // it was at the dive.
        app.insert_resource(Reach(300.0));
        move_to(&mut app, -20.0);
        move_to(&mut app, 0.01);
        let fog = app.world().get::<DistanceFog>(camera).unwrap();
        assert!(same_fog(fog, &pale_fog(300.0)), "{:?}", fog.falloff);
        assert!(!app.world().entity(camera).contains::<Haze>());
    }

    /// At night the ground and the surface fade to the haze and are then
    /// graded down with the hour. The sky behind the far end of the ground
    /// is drawn as graded, or it stands out there as a bright band. Where
    /// the whole picture is graded afterwards, the sky is too.
    #[test]
    fn the_sky_behind_the_haze_is_as_dark_as_the_hour_makes_the_haze() {
        use bevy::render::view::ColorGrading;
        let (mut app, camera) = diver();
        let mut night = ColorGrading::default();
        night.global.exposure = -2.0;
        night.global.post_saturation = 0.6;
        app.world_mut().entity_mut(camera).insert(night.clone());
        for _ in 0..3 {
            app.update();
        }
        let parts = far_colours(&app, camera);
        let haze = parts[0].1;
        let dark = crate::sky::graded(
            Vec3::from_array(haze.map(|channel| f32::from(channel) / 255.0)),
            &night,
        );
        let dark = Color::srgb(dark.x, dark.y, dark.z)
            .to_srgba()
            .to_u8_array_no_alpha();
        assert!(dark[2] < haze[2] / 2, "{dark:?} {haze:?}");
        assert_eq!(
            parts.map(|(_, colour)| colour),
            [haze, haze, dark, haze],
            "{parts:?}"
        );
        app.world_mut().entity_mut(camera).insert(bevy::camera::Hdr);
        app.update();
        let parts = far_colours(&app, camera);
        assert_eq!(parts.map(|(_, colour)| colour), [haze; 4], "{parts:?}");
    }

    /// Without Better Water the view under a surface takes the program's fog
    /// for the kind of liquid, and no sky. What shows is the program's colour
    /// whatever the night's grading, which is put on after the fog.
    #[test]
    fn without_better_water_the_view_from_below_takes_the_programs_fog() {
        use eq_client_assets::regions::RegionKind;
        let (mut app, camera) = diver();
        app.world_mut()
            .resource_mut::<eq_client_state::options::OptionsState>()
            .options
            .qol
            .set(Fix::BetterWater, false);
        let mut night = ColorGrading::default();
        night.global.exposure = -2.0;
        night.global.post_saturation = 0.6;
        app.world_mut().entity_mut(camera).insert(night.clone());
        let look = |app: &mut App, height: f32| {
            app.world_mut()
                .get_mut::<Transform>(camera)
                .unwrap()
                .translation
                .y = height;
            app.update();
            let world = app.world();
            let fog = world.get::<DistanceFog>(camera).unwrap().clone();
            let sky = world.get::<bevy::light::Skybox>(camera).expect("a sky");
            let images = world.resource::<Assets<Image>>();
            let sky = images.get(sky.image.as_ref().unwrap()).unwrap();
            let texels = sky.data.clone().unwrap();
            (fog, texels, world.resource::<ClearColor>().0)
        };
        // The day's light isn't known: nothing to fog by.
        assert!(same_fog(&look(&mut app, -20.0).0, &pale_fog(600.0)));
        let hour = crate::lighting::HourLight {
            light: [0.3, 0.3, 0.4],
            vision: crate::lighting::Vision::Ordinary,
            brightness: 1.0,
        };
        app.insert_resource(FogLight(Some(hour)));
        for (kind, end) in [(RegionKind::WATER, 300.0), (RegionKind::SLIME, 50.0)] {
            let floor = eq_client_core::movement::CollisionWorld::new([[
                [-9.0, -90.0, -9.0],
                [-9.0, -90.0, 9.0],
                [9.0, -90.0, 0.0],
            ]])
            .expect("a floor")
            .with_liquids(crate::scene_collision::ZoneLiquids(
                ZoneRegions::test_kind_surface(0.0, kind),
            ));
            app.insert_resource(crate::scene_collision::Collision(Some(floor)));
            let (fog, sky, clear) = look(&mut app, -20.0);
            let color = fog.color.to_srgba();
            let color = Vec3::new(color.red, color.green, color.blue);
            assert!(same_fog(&fog, &plain_fog(color, 0.0, end)), "{fog:?}");
            let ([red, green, blue], ..) = hour.liquid_fog(kind).unwrap();
            let wanted = Color::srgb(red, green, blue)
                .to_srgba()
                .to_u8_array_no_alpha();
            let drawn = crate::sky::graded(color, &night) * 255.0;
            // The night leaves too little colour for the strongest of them.
            assert!(
                (0..3).all(|channel| (drawn[channel] - f32::from(wanted[channel])).abs() < 8.0),
                "{kind:?}: {drawn} {wanted:?}"
            );
            assert!(
                sky.chunks(4).all(|texel| texel[..3] == sky[..3]),
                "no dome from below"
            );
            let clear = clear.to_srgba().to_u8_array_no_alpha();
            assert!(
                (0..3).all(|channel| {
                    sky[channel].abs_diff(clear[channel]) <= 1
                        && (drawn[channel] - f32::from(clear[channel])).abs() <= 1.0
                }),
                "{kind:?}: {drawn} {clear:?}"
            );
            assert!(!app.world().entity(camera).contains::<UnderwaterView>());
            let (fog, ..) = look(&mut app, 0.01);
            assert!(same_fog(&fog, &pale_fog(600.0)), "{fog:?}");
        }
    }

    /// A camera at rest under water keeps its own haze apart from the zone's
    /// fog when nothing writes the zone's afresh, as offline.
    #[test]
    fn the_haze_is_never_taken_for_the_zones_fog() {
        let (mut app, camera) = diver();
        for _ in 0..3 {
            app.update();
        }
        let haze = app.world().get::<Haze>(camera).expect("the haze");
        assert!(
            haze.zone
                .as_ref()
                .is_some_and(|zone| same_fog(zone, &pale_fog(600.0)))
        );
        assert!(!same_fog(&haze.fog, &pale_fog(600.0)));
    }

    #[test]
    fn neighbouring_pieces_meet_in_one_light() {
        // Two pieces of one sheet at -2 share the edge x = 24, one baked
        // bright and one dim, the way South Qeynos's canal pieces are.
        let up = [0.0, 1.0, 0.0];
        let left: Vec<[f32; 3]> = vec![[0.0, -2.0, 0.0], [24.0, -2.0, 0.0], [24.0, -2.0, 24.0]];
        let right: Vec<[f32; 3]> = vec![[24.0, -2.0, 0.0], [48.0, -2.0, 0.0], [24.0, -2.0, 24.0]];
        let normals = vec![up; 3];
        let bright = vec![[0.9, 0.9, 0.6, 1.0]; 3];
        let dim = vec![[0.4, 0.5, 0.4, 1.0]; 3];
        // The sheet facing down under them bakes no light of its own.
        let below: Vec<[f32; 3]> = left.clone();
        let down = vec![[0.0, -1.0, 0.0]; 3];
        let dark = vec![[0.0, 0.0, 0.0, 1.0]; 3];
        let even = even_colours(&[
            (&left, &normals, &bright),
            (&right, &normals, &dim),
            (&below, &down, &dark),
        ]);
        // Where the pieces meet, both take the same light, between the two.
        for (a, b) in [(1, 0), (2, 2)] {
            assert_eq!(even[0][a], even[1][b]);
            assert!(
                even[0][a][0] < 0.9 && even[0][a][0] > 0.4,
                "{:?}",
                even[0][a]
            );
        }
        // The side facing down keeps its own.
        assert_eq!(even[2], dark);
    }

    /// Two pieces of one sheet, one baked bright and one dim, whose colours
    /// the zone light has just written at this much light.
    fn two_pieces(app: &mut App, light: f32) -> [Handle<Mesh>; 2] {
        let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
        [(0.0, 0.8), (24.0, 0.4)].map(|(west, baked)| {
            let corners = [[0.0, 0.0], [24.0, 0.0], [24.0, 24.0]];
            meshes.add(
                Mesh::new(
                    bevy::mesh::PrimitiveTopology::TriangleList,
                    bevy::asset::RenderAssetUsages::default(),
                )
                .with_inserted_attribute(
                    Mesh::ATTRIBUTE_POSITION,
                    corners.map(|[x, z]| [west + x, -2.0, z]).to_vec(),
                )
                .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; 3])
                .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[baked * light; 4]; 3]),
            )
        })
    }

    #[test]
    fn a_new_hour_is_evened_from_the_lights_own_colours() {
        let start = |light: f32| {
            let mut app = crate::testing::app();
            app.init_resource::<Assets<Mesh>>()
                .init_resource::<eq_client_state::options::OptionsState>()
                .insert_resource(crate::lighting::SceneLights::new(
                    "pond".to_owned(),
                    Vec::new(),
                    None,
                ))
                .add_systems(Update, even_light);
            app.world_mut()
                .resource_mut::<eq_client_state::options::OptionsState>()
                .options
                .qol
                .set(Fix::BetterWater, true);
            let pieces = two_pieces(&mut app, light);
            for mesh in &pieces {
                let surface = WaterSurface {
                    liquid: Liquid::Water,
                    frames: Vec::new(),
                    frame_secs: 1.0,
                    look: None,
                    shown: None,
                };
                app.world_mut().spawn((surface, Mesh3d(mesh.clone())));
            }
            app.world_mut()
                .resource_mut::<crate::lighting::SceneLights>()
                .fresh = true;
            app.update();
            (app, pieces)
        };
        let shown = |app: &App, pieces: &[Handle<Mesh>; 2]| {
            let meshes = app.world().resource::<Assets<Mesh>>();
            pieces.each_ref().map(|mesh| taken(meshes.get(mesh)).2)
        };
        // The light falls by half, a piece at a time.
        let (mut app, pieces) = start(1.0);
        for (index, piece) in pieces.iter().enumerate() {
            let baked = [0.8, 0.4][index];
            app.world_mut()
                .resource_mut::<Assets<Mesh>>()
                .get_mut(piece)
                .unwrap()
                .insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[baked * 0.5; 4]; 3]);
            let mut scene = app
                .world_mut()
                .resource_mut::<crate::lighting::SceneLights>();
            scene.written.push((piece.id(), 0, 3));
            scene.spread_out = index == 1;
            app.update();
        }
        // As if it had been so from the start.
        let (other, others) = start(0.5);
        let (now, right) = (shown(&app, &pieces), shown(&other, &others));
        for (now, right) in now.iter().flatten().zip(right.iter().flatten()) {
            for (now, right) in now.iter().zip(right) {
                assert!((now - right).abs() < 1e-5, "{now} {right}");
            }
        }
    }
}
