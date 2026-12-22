//! Rich Lighting
//! ([`Fix::RichLighting`](eq_client_core::qol::Fix::RichLighting), on by
//! default): this client's own look for every zone, in place of the engine's (`lighting`, `zone_light`,
//! `docs/zone-lighting.md`). Nothing here is set per zone: it works from each
//! zone's own placed lights, baked light and ambient, on any installed
//! client.
//!
//! - Zone surfaces draw with a lit material: the vertex colour's light (the
//!   base) plus Bevy's point lights per pixel, with a soft specular
//!   highlight.
//! - Every placed light is a point light, with a smooth falloff, so a lamp's
//!   pool follows the floor rather than the edges of its triangles. The
//!   nearest are drawn, two of them casting shadows.
//! - The carried lights follow their bearers, the first casting shadows when
//!   the player asks for them (`Fix::TorchShadows`).
//! - Warm lights flicker a little, as a flame does.
//! - The camera draws in high dynamic range with a soft glow.
//!
//! In a zone that isn't outdoors, the base is the engine's base with a fill and the wash
//! ([`base`]). Where no day reaches it either, a tone curve rolls a bright pool off
//! rather than clipping it to flat yellow. With a sky, the base is the plain texture as before,
//! and the lights show only as the night darkens (`outdoor_scale`).
//!
//! None of this is the original's; it exists because Adam asked for better
//! lighting (11-24), not for parity.
use crate::{
    camera::OrbitCamera,
    entities::NearbyEntities,
    lighting::{self, SceneLights},
    online::OnlineState,
    scene::Player,
    zone_light::{BaseInputs, Effect, PassLight},
};
use bevy::{
    asset::embedded_asset,
    camera::{Exposure, Hdr},
    core_pipeline::tonemapping::Tonemapping,
    ecs::system::SystemParamItem,
    pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin},
    post_process::bloom::Bloom,
    prelude::*,
    render::{
        render_resource::{
            AsBindGroup, AsBindGroupError, BindGroupBuilder, BindGroupLayout, BindGroupLayoutEntry,
            BindlessDescriptor, BindlessSlabResourceLimit, ShaderType,
        },
        renderer::RenderDevice,
    },
    shader::ShaderRef,
};
use eq_client_movement::PlayerBody;
use eq_client_state::options::OptionsState;
use std::{
    collections::{HashMap, HashSet},
    ops::Neg,
};

/// Rich Lighting's look, in one place: the defaults are the shipped look;
/// the capture probe overrides them to compare.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    /// How much of the zone ambient that its alpha holds back a vertex takes
    /// all the same: a fill, so corners the lamps miss keep a little of the
    /// room's colour. One that takes the whole ambient has no need of it.
    pub fill: f32,
    /// How strongly the placed lights near a vertex tint it ([`base`]).
    pub wash: f32,
    /// How many radii a light's wash reaches.
    pub wash_span: f32,
    /// A placed light's strength against the engine's own term
    /// (0.05 R² / d²).
    pub lamp: f32,
    /// Outdoors, the lights' strength against that, under the night.
    pub outdoor: f32,
    /// A carried light's strength against the same term.
    pub carried: f32,
    /// How far a placed light's colour moves toward a warm white, 0 to 1:
    /// the authored colours are strong, and many of them add up.
    pub whiten: f32,
    /// How far past its radius a light reaches before its smooth falloff
    /// ends.
    pub reach: f32,
    /// How many of the placed lights nearest the camera are drawn.
    pub lamps_drawn: usize,
    /// How many of the placed lights nearest the camera cast shadows,
    /// besides the first carried light.
    pub shadowed_lamps: usize,
    /// Nothing nearer a placed light than this casts its shadow: the
    /// brazier or sconce the flame sits in.
    pub lamp_shadow_near: f32,
    /// How far a warm light's strength wanders either way.
    pub flicker: f32,
    /// The surfaces' roughness and reflectance: a soft sheen from the lamps.
    pub roughness: f32,
    /// See `roughness`.
    pub reflectance: f32,
    /// The soft ceiling on the lights' own brightness ([`BaseLight`]).
    pub light_cap: f32,
    /// How much of the first carried light casts shadows; the rest lights
    /// through, so its shadows are soft, never black.
    pub shadow_strength: f32,
    /// Whether the first carried light casts shadows at all.
    pub own_shadow: bool,
    /// Nothing nearer the player's own light than this, in the player's
    /// heights, casts its shadow: the light sits inside the body, which
    /// would otherwise shadow the room around it.
    pub own_shadow_near: f32,
    /// Whether the camera glows (bloom, on a high dynamic range target).
    pub bloom: bool,
    /// Whether the sun keeps its shadows while Rich Lighting is on (for
    /// measuring their cost; the plain look always has them).
    pub sun_shadow: bool,
    /// The glow's strength (Bevy's natural bloom is 0.15).
    pub glow: f32,
    /// The camera's tone curve.
    pub tone: Tonemapping,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            fill: 0.12,
            wash: 0.6,
            wash_span: 2.0,
            lamp: 0.5,
            outdoor: 0.3,
            carried: 1.0,
            whiten: 0.3,
            reach: 1.2,
            lamps_drawn: 48,
            shadowed_lamps: 0,
            lamp_shadow_near: 4.0,
            flicker: 0.10,
            roughness: 0.65,
            reflectance: 0.3,
            glow: 0.10,
            light_cap: 1.5,
            shadow_strength: 0.6,
            own_shadow: true,
            own_shadow_near: 0.7,
            bloom: true,
            sun_shadow: true,
            tone: Tonemapping::ReinhardLuminance,
        }
    }
}

const WARM_WHITE: [f32; 3] = [1.0, 0.86, 0.66];

/// Below this outdoor scale the lights add nothing worth drawing.
const DARK: f32 = 0.01;

/// A zone surface lit per pixel (`rich_light.wesl`).
pub type RichMaterial = ExtendedMaterial<StandardMaterial, BaseLight>;

/// The rich material's own values.
#[derive(Asset, Reflect, Debug, Clone)]
pub struct BaseLight {
    /// The base light's tint.
    pub tint: LinearRgba,
    /// x: how far the lights' own brightness may go, softly: a light is
    /// drawn as L / (1 + L / x) by its luminance, so a torch against a wall
    /// brightens the wall without washing its texture out. y: 1 outdoors,
    /// where the shader raises x as the night's grading darkens the frame
    /// (the view's exposure), so the ceiling holds once graded. The
    /// materials never change with the sky: a change to all of them at once
    /// stalls the frame while the renderer prepares them again. w: 1 in a zone
    /// drawn by the engine's sum with a day, which has no tone curve; there the
    /// ceiling is the room the base leaves below white, so no light clips.
    pub limits: Vec4,
}

/// [`BaseLight`]'s bindings. Bindless where the GPU allows, as Bevy's
/// standard material is, so the zone's thousands of surfaces draw in batches
/// rather than one by one (each surface keeps its own material).
#[derive(AsBindGroup)]
#[data(50, BaseLightUniform, binding_array(101))]
#[bindless(index_table(range(50..51), binding(100)))]
pub struct BaseLightBindings {
    light: BaseLight,
}

/// Follows the standard material on whether the GPU can hold it bindless.
///
/// Direct3D 12 allows fewer samplers in a binding array than the standard
/// material asks for, but this half has none to count. Bevy asks each half
/// on its own when it lays out the pair, so left to itself this half stayed
/// bindless alone, the bindings no longer fitted their layout, and the
/// client closed as it drew its first zone. Once Bevy asks for the pair
/// (bevyengine/bevy pull request 26321), [`BaseLight`] can derive this again.
impl AsBindGroup for BaseLight {
    type Data = ();
    type Param = <BaseLightBindings as AsBindGroup>::Param;

    fn bindless_slot_count() -> Option<BindlessSlabResourceLimit> {
        BaseLightBindings::bindless_slot_count()
    }

    fn bindless_supported(device: &RenderDevice) -> bool {
        StandardMaterial::bindless_supported(device)
            && BaseLightBindings::bindless_supported(device)
    }

    fn label() -> &'static str {
        "BaseLight"
    }

    fn bind_group_data(&self) {}

    fn build_bind_group(
        &self,
        layout: &BindGroupLayout,
        device: &RenderDevice,
        param: &mut SystemParamItem<'_, '_, Self::Param>,
        force_no_bindless: bool,
        output: &mut BindGroupBuilder,
    ) -> Result<(), AsBindGroupError> {
        let plain = force_no_bindless || !Self::bindless_supported(device);
        self.bindings()
            .build_bind_group(layout, device, param, plain, output)
    }

    fn bind_group_layout_entries(
        device: &RenderDevice,
        force_no_bindless: bool,
    ) -> Vec<BindGroupLayoutEntry> {
        let plain = force_no_bindless || !Self::bindless_supported(device);
        BaseLightBindings::bind_group_layout_entries(device, plain)
    }

    fn bindless_descriptor() -> Option<BindlessDescriptor> {
        BaseLightBindings::bindless_descriptor()
    }
}

impl BaseLight {
    fn bindings(&self) -> BaseLightBindings {
        BaseLightBindings {
            light: self.clone(),
        }
    }

    /// The base light as it is, with these limits.
    pub(crate) const fn plain(limits: Vec4) -> Self {
        Self {
            tint: LinearRgba::WHITE,
            limits,
        }
    }
}

/// A plain zone material as the lit one draws it.
pub(crate) fn lit_base(plain: &StandardMaterial, tuning: &Tuning) -> StandardMaterial {
    StandardMaterial {
        unlit: false,
        perceptual_roughness: tuning.roughness,
        reflectance: tuning.reflectance,
        metallic: 0.0,
        ..plain.clone()
    }
}

/// [`BaseLight`] as the shader reads it (`rich_light.wesl`).
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct BaseLightUniform {
    tint: Vec4,
    limits: Vec4,
}

impl From<&BaseLightBindings> for BaseLightUniform {
    fn from(bindings: &BaseLightBindings) -> Self {
        Self::from(&bindings.light)
    }
}

impl From<&BaseLight> for BaseLightUniform {
    fn from(light: &BaseLight) -> Self {
        Self {
            tint: light.tint.to_vec4(),
            limits: light.limits,
        }
    }
}

impl MaterialExtension for BaseLight {
    fn fragment_shader() -> ShaderRef {
        "embedded://eq_client_world/rich_light.wesl".into()
    }
}

/// A plain material and the frame it shows.
type FrameKey = (AssetId<StandardMaterial>, Option<AssetId<Image>>);

/// A zone surface drawn by its rich material, keeping the plain material it
/// returns to.
#[derive(Component)]
pub struct Parked(pub Handle<StandardMaterial>);

/// A placement whose plain material follows a shared zone object timer.
#[derive(Component)]
pub struct AnimatedObject;

type Animated = Or<(
    With<crate::gpu_assets::TerrainAnimation>,
    With<AnimatedObject>,
)>;

/// A placed light drawn as a point light.
#[derive(Component)]
pub struct Lamp {
    intensity: f32,
    phase: f32,
    flickers: bool,
}

/// One of the carried lights, by its place in the list.
#[derive(Component)]
pub struct Carried(usize);

/// What Rich Lighting has made and keeps for the zone drawn.
#[derive(Resource, Default)]
pub struct RichState {
    active: bool,
    /// The zone isn't outdoors: the base holds all its light.
    interior: bool,
    /// The camera's tone curve, where no daylight reaches the zone at any
    /// hour, so that its brightest places are its lamps' pools.
    curve: Option<Tonemapping>,
    /// The zone the materials below belong to.
    zone: String,
    lit: HashSet<AssetId<Mesh>>,
    materials: HashMap<AssetId<StandardMaterial>, Handle<RichMaterial>>,
    /// An animated surface's rich material for each frame of its plain
    /// one, made once: the surface takes the frame's material, and no
    /// material changes while the zone animates.
    frames: HashMap<FrameKey, Handle<RichMaterial>>,
    carried: Vec<PassLight>,
    /// The player's height, for the own light's shadow.
    own_height: f32,
    /// Whether the player asked for their own light's shadows
    /// ([`Fix::TorchShadows`](eq_client_core::qol::Fix::TorchShadows)).
    torch_shadows: bool,

    /// The materials' limits ([`BaseLight::limits`]) now, and as they were
    /// last given them.
    limits: Vec4,
    applied_limits: Vec4,
}

impl RichState {
    /// Whether Rich Lighting draws the zone now.
    #[must_use]
    pub const fn active(&self) -> bool {
        self.active
    }

    #[cfg(test)]
    pub(crate) const fn set_active(&mut self, active: bool) {
        self.active = active;
    }

    /// Whether the zone isn't outdoors, so the base holds all its light.
    #[must_use]
    pub const fn interior(&self) -> bool {
        self.interior
    }

    /// How many plain materials have a rich one made for them this zone.
    #[must_use]
    pub fn materials(&self) -> usize {
        self.materials.len()
    }

    /// The limits of a surface that wears the lit material whether Rich
    /// Lighting is on or not. While it is off, z has the shader draw the
    /// plain look: 1 with the sun's shadows, where the zone's other surfaces
    /// take them, and 2 without.
    #[must_use]
    pub fn surface_limits(&self) -> Vec4 {
        let plain = if self.limits.z > 0.5 { 1.0 } else { 2.0 };
        self.limits.with_z(if self.active { 0.0 } else { plain })
    }

    /// How Better Water's surfaces take the lights (`rich` in
    /// `water.wesl`): 1 while Rich Lighting draws the zone (x), the lights'
    /// soft ceiling (y), 1 outdoors (z) and 1 where that ceiling is the room
    /// the base leaves (w), as its own surfaces have them; all 0 while it is off.
    pub fn water_light(&self) -> Vec4 {
        if self.active {
            Vec4::new(1.0, self.limits.x, self.limits.y, self.limits.w)
        } else {
            Vec4::ZERO
        }
    }
}

impl Tuning {
    /// The look with `name=value` pairs applied, comma separated: for
    /// comparing looks and their cost (`EQ_RICH_TUNE`, the capture probe).
    /// Unknown names and values are skipped with a warning.
    #[must_use]
    pub fn with(mut self, pairs: &str) -> Self {
        for pair in pairs.split(',').filter(|pair| !pair.trim().is_empty()) {
            let Some((name, value)) = pair.split_once('=') else {
                warn!("Rich Lighting tuning: no value in {pair:?}");
                continue;
            };
            let (name, value) = (name.trim(), value.trim());
            let number = value.parse::<f32>().ok();
            let count = value.parse::<usize>().ok();
            let flag = match value {
                "1" | "on" | "true" => Some(true),
                "0" | "off" | "false" => Some(false),
                _ => None,
            };
            let set = match name {
                "fill" => number.map(|value| self.fill = value),
                "wash" => number.map(|value| self.wash = value),
                "span" => number.map(|value| self.wash_span = value),
                "lamp" => number.map(|value| self.lamp = value),
                "carried" => number.map(|value| self.carried = value),
                "outdoor" => number.map(|value| self.outdoor = value),
                "whiten" => number.map(|value| self.whiten = value),
                "reach" => number.map(|value| self.reach = value),
                "drawn" => count.map(|value| self.lamps_drawn = value),
                "shadowed" => count.map(|value| self.shadowed_lamps = value),
                "near" => number.map(|value| self.lamp_shadow_near = value),
                "flicker" => number.map(|value| self.flicker = value),
                "roughness" => number.map(|value| self.roughness = value),
                "reflectance" => number.map(|value| self.reflectance = value),
                "glow" => number.map(|value| self.glow = value),
                "cap" => number.map(|value| self.light_cap = value),
                "shadow" => number.map(|value| self.shadow_strength = value),
                "own_shadow" => flag.map(|value| self.own_shadow = value),
                "own_near" => number.map(|value| self.own_shadow_near = value),
                "bloom" => flag.map(|value| self.bloom = value),
                "sun_shadow" => flag.map(|value| self.sun_shadow = value),
                "tone" => match value {
                    "none" => Some(Tonemapping::Linear),
                    "reinhard" => Some(Tonemapping::ReinhardLuminance),
                    "boring" => Some(Tonemapping::SomewhatBoringDisplayTransform),
                    "blender" => Some(Tonemapping::BlenderFilmic),
                    "aces" => Some(Tonemapping::AcesFitted),
                    _ => None,
                }
                .map(|tone| self.tone = tone),
                _ => None,
            };
            if set.is_none() {
                warn!("Rich Lighting tuning: can't use {name}={value}");
            }
        }
        self
    }
}

/// Registers Rich Lighting's material, its state, its tuning and the CPU
/// light clustering.
pub fn register(app: &mut App) {
    embedded_asset!(app, "rich_light.wesl");
    app.add_plugins(MaterialPlugin::<RichMaterial>::default())
        .init_resource::<RichState>()
        .insert_resource(std::env::var("EQ_RICH_TUNE").map_or_else(
            |_| Tuning::default(),
            |pairs| Tuning::default().with(&pairs),
        ))
        // Half Bevy's default: the shadows' edges blur over twice the angle,
        // and each costs a quarter of the drawing.
        .insert_resource(bevy::light::PointLightShadowMap { size: 512 })
        .add_systems(Startup, cluster_on_cpu);
}

/// Clusters the lights on the CPU. Bevy's GPU clustering builds and uploads
/// its slice and index lists for the camera every frame, sized by their
/// capacity whatever the lights, while the client draws a few dozen lights
/// at most. Against it, the CPU path saved about 0.1 ms a frame with no
/// light in view (Qeynos, 11-25: 160 to 163 fps). It grows its lists
/// itself, so a zone's lamps never overflow them. `EQ_GPU_CLUSTERING=1`
/// keeps Bevy's GPU path, to compare.
fn cluster_on_cpu(settings: Option<ResMut<bevy::light::cluster::GlobalClusterSettings>>) {
    if let Some(mut settings) = settings
        && std::env::var_os("EQ_GPU_CLUSTERING").is_none()
    {
        settings.gpu_clustering = None;
    }
}

/// The vertex colour's light with Rich Lighting: the engine's base plus
/// the fill. The point lights come per pixel.
///
/// A vertex at a known place and facing also takes the sun and the wash: each placed light near
/// it tints it by the light's own colour, fading smoothly to nothing at
/// [`Tuning::wash_span`] radii, and overlapping lights give their mean. The
/// original's walls take no such light.
pub fn base(
    (effect, baked): (Effect, [u8; 4]),
    inputs: BaseInputs,
    at: Option<([f32; 3], [f32; 3])>,
    near: &[PassLight],
    tuning: &Tuning,
) -> [f32; 3] {
    let base = effect.base_light(baked, inputs, at.map(|(_, normal)| normal));
    let fill = tuning.fill * (1.0 - f32::from(baked[3]) / 255.0);
    let wash = at.map_or([0.0; 3], |(at, _)| wash(at, near, tuning));
    std::array::from_fn(|channel| base[channel] + fill * inputs.ambient[channel] + wash[channel])
}

/// The tint of the placed lights `near` a point.
#[must_use]
pub fn wash(at: [f32; 3], near: &[PassLight], tuning: &Tuning) -> [f32; 3] {
    // The lights' colours, each by its fade, averaged where they overlap
    // (a weight over 1) so a room of many lamps takes their mean hue
    // rather than white.
    let mut wash = [0.0_f32; 3];
    let mut weight = 0.0_f32;
    for light in near {
        let span = light.radius * tuning.wash_span;
        let squared: f32 = (0..3)
            .map(|axis| (light.position[axis] - at[axis]).powi(2))
            .sum();
        let fade = (1.0 - squared / (span * span)).max(0.0).powi(2);
        weight += fade;
        for (wash, rgb) in wash.iter_mut().zip(light.rgb) {
            *wash += rgb * fade;
        }
    }
    wash.map(|channel| tuning.wash * channel / weight.max(1.0))
}

/// The placed lights whose wash can reach a box.
pub fn near(
    placed: &[eq_client_assets::lighting::PlacedLight],
    bounds: ([f32; 3], [f32; 3]),
    tuning: &Tuning,
) -> Vec<PassLight> {
    placed
        .iter()
        .map(|light| PassLight {
            position: light.position,
            radius: light.radius,
            rgb: light.rgb.map(|channel| channel * light.level),
        })
        .filter(|light| {
            let span = light.radius * tuning.wash_span;
            light.distance_squared(bounds) <= span * span
        })
        .collect()
}

/// A point light's intensity for the engine's 0.05 R² / d² term: Bevy
/// lights a rough surface by colour × I / (4π) × 1/π × exposure / d².
fn intensity(radius: f32, strength: f32) -> f32 {
    let pi = std::f32::consts::PI;
    strength * 0.05 * radius * radius * 4.0 * pi * pi / Exposure::default().exposure()
}

fn warm(rgb: [f32; 3]) -> bool {
    rgb[0] > rgb[2] * 1.2
}

fn colour(rgb: [f32; 3]) -> Color {
    let [red, green, blue] = rgb.map(|channel| channel.clamp(0.0, 1.0));
    Color::srgb(red, green, blue)
}

/// Outdoors, how strong a light is drawn under the night's exposure
/// (`exposure`, in stops; 0 by day): nothing by day, when the sun drowns it,
/// and by night strong enough that, once the night's grading darkens the
/// frame, it keeps 1 - 2^exposure of its strength while the world around it
/// darkens.
fn outdoor_scale(exposure: f32) -> f32 {
    (exposure.min(0.0).neg().exp2() - 1.0).max(0.0)
}

/// A flame's wander, -1 to 1, smooth in time.
fn flicker(seconds: f32, phase: f32) -> f32 {
    0.5 * (seconds * 7.3 + phase).sin()
        + 0.3 * (seconds * 13.1 + phase * 2.0).sin()
        + 0.2 * (seconds * 23.7 + phase * 3.0).sin()
}

type Positions<'w, 's> = (
    Query<'w, 's, &'static Transform, (With<OrbitCamera>, Without<Player>)>,
    Query<'w, 's, (&'static Transform, &'static PlayerBody), (With<Player>, Without<OrbitCamera>)>,
    Query<'w, 's, &'static Transform, (Without<OrbitCamera>, Without<Player>)>,
);

/// Whether Rich Lighting draws the zone now, and the carried lights.
pub fn gather(
    online: Res<OnlineState>,
    options: Res<OptionsState>,
    (scene, collision): (
        Option<Res<SceneLights>>,
        Option<Res<crate::scene_collision::Collision>>,
    ),
    nearby: Res<NearbyEntities>,
    (eye, player, transforms): Positions,
    tuning: Res<Tuning>,
    mut state: ResMut<RichState>,
) {
    let world = online.world();
    let qol = &options.options.qol;
    let clearly = qol.on(eq_client_core::qol::Fix::ClearView);
    // Every zone, with a sky or without, on every installed client.
    state.active = !clearly
        && qol.on(eq_client_core::qol::Fix::RichLighting)
        && lighting::in_scene(scene.as_deref(), world);
    state.interior = state.active && lighting::by_vertex(scene.as_deref(), world);
    let daylit = world
        .sky()
        .is_some_and(|sky| crate::daylight::follows_day(&sky));
    state.curve = (state.interior && !daylit).then_some(tuning.tone);
    let presentation = options.options.presentation;
    let shadows_only = !state.active
        && presentation.shadows
        && presentation.shadow_clip > 0
        && lighting::in_scene(scene.as_deref(), world)
        && world.sky().is_some()
        && !lighting::by_vertex(scene.as_deref(), world);
    state.torch_shadows = qol.on(eq_client_core::qol::Fix::TorchShadows);
    let outdoors = if state.interior { 0.0 } else { 1.0 };
    state.limits = Vec4::new(
        tuning.light_cap,
        outdoors,
        f32::from(u8::from(shadows_only)),
        f32::from(u8::from(state.interior && daylit)),
    );
    let zone = scene.as_ref().map_or("", |scene| scene.zone.as_str());
    if state.zone != zone {
        zone.clone_into(&mut state.zone);
        state.materials.clear();
        state.frames.clear();
        state.lit = scene
            .iter()
            .flat_map(|scene| {
                let lit = scene
                    .meshes
                    .iter()
                    .filter(|lit| !lit.additive)
                    .map(|lit| lit.mesh.id());
                lit.chain(scene.plain.iter().copied())
            })
            .collect();
    }
    state.carried = match (state.active, player.single()) {
        (true, Ok((own, body))) => {
            state.own_height = body.height;
            let eye = eye
                .single()
                .map_or(own.translation, |camera| camera.translation);
            lighting::carried_lights(
                world,
                collision.as_deref(),
                &nearby,
                eye,
                (own.translation, body.height),
                &transforms,
            )
        }
        _ => Vec::new(),
    };
}

/// Return to the plain sources so the normal swap picks up the new images.
/// Only a committed texture change retires the zone's cached frame materials.
pub(crate) fn refresh_textures(world: &mut World) {
    let Some(mut state) = world.get_resource_mut::<RichState>() else {
        return;
    };
    state.materials.clear();
    state.frames.clear();
    // Restore every surface parked by swap. A door's root owns SceneEntity,
    // while its child meshes hold the cached materials.
    let mut query = world.query::<(Entity, &Parked)>();
    let restore: Vec<_> = query
        .iter(world)
        .map(|(id, parked)| (id, parked.0.clone()))
        .collect();
    for (id, material) in restore {
        world
            .entity_mut(id)
            .insert(MeshMaterial3d(material))
            .remove::<(Parked, MeshMaterial3d<RichMaterial>, AnimatedObject)>();
    }
}

/// Draws the zone's surfaces by their rich materials while Rich Lighting is
/// on, and by their plain ones otherwise.
#[allow(clippy::type_complexity)] // Bevy system parameters.
pub fn swap(
    mut commands: Commands,
    mut state: ResMut<RichState>,
    tuning: Res<Tuning>,
    // A water surface is drawn rich like the ground beside it, except while
    // Better Water dresses it (and lights it with the same lights): the two
    // swaps must not take the same surface. Its colours hold only the base
    // either way, so a water surface drawn plain under Rich Lighting would
    // lack the lights its neighbours have and show their seams.
    plain: Query<
        (
            Entity,
            &Mesh3d,
            &MeshMaterial3d<StandardMaterial>,
            Has<crate::water::WaterSurface>,
        ),
        (
            Without<Parked>,
            Without<crate::blended_ground::BlendedGround>,
        ),
    >,
    (parked, objects): (
        Query<(Entity, &Parked, Has<crate::water::WaterSurface>)>,
        Query<&crate::gpu_assets::ObjectAnimation>,
    ),
    (standard, mut rich): (Res<Assets<StandardMaterial>>, ResMut<Assets<RichMaterial>>),
    options: Res<OptionsState>,
) {
    // Better Water dresses the water surfaces, which this swap then leaves
    // to it.
    let better_water = options
        .options
        .qol
        .on(eq_client_core::qol::Fix::BetterWater);
    let draws_with_shader = state.active || state.limits.z > 0.5;
    for (entity, Parked(material), water) in &parked {
        if !draws_with_shader || (water && better_water) {
            commands
                .entity(entity)
                .insert(MeshMaterial3d(material.clone()))
                .remove::<(Parked, MeshMaterial3d<RichMaterial>, AnimatedObject)>();
        }
    }
    if !draws_with_shader {
        return;
    }
    let state = &mut *state;
    // Only when the zone or the tuning changes them, never with the sky.
    if state.limits != state.applied_limits {
        state.applied_limits = state.limits;
        for handle in state.materials.values().chain(state.frames.values()) {
            if let Some(mut material) = rich.get_mut(handle) {
                material.extension.limits = state.limits;
            }
        }
    }
    // Only collect timer targets on a swap. Static placements then stay
    // out of the per-frame query, even when they share an animated mesh.
    let mut targets = None;
    for (entity, mesh, material, water) in &plain {
        if !state.lit.contains(&mesh.id()) || (water && better_water) {
            continue;
        }
        let handle = if let Some(handle) = state.materials.get(&material.id()) {
            handle.clone()
        } else {
            {
                let Some(source) = standard.get(&material.0) else {
                    continue;
                };
                let handle = rich.add(RichMaterial {
                    base: lit_base(source, &tuning),
                    extension: BaseLight::plain(state.limits),
                });
                state.materials.insert(material.id(), handle.clone());
                handle
            }
        };
        let animated = targets.get_or_insert_with(|| {
            objects
                .iter()
                .flat_map(crate::gpu_assets::ObjectAnimation::targets)
                .collect::<HashSet<_>>()
        });
        let mut placement = commands.entity(entity);
        if animated.contains(&material.id()) {
            placement.insert(AnimatedObject);
        }
        placement
            .insert((MeshMaterial3d(handle), Parked(material.0.clone())))
            .remove::<MeshMaterial3d<StandardMaterial>>();
    }
}

/// Keeps an animated surface on its plain material's current frame by
/// giving it that frame's rich material, made the first time the frame
/// shows. Writing the frame into the material instead changes it on every
/// step of the animation, and the renderer prepares every changed material
/// again: hundreds of surfaces animate in a zone like Qeynos.
pub fn follow_frames(
    mut commands: Commands,
    mut state: ResMut<RichState>,
    surfaces: Query<(Entity, &Parked, &MeshMaterial3d<RichMaterial>), Animated>,
    standard: Res<Assets<StandardMaterial>>,
    mut rich: ResMut<Assets<RichMaterial>>,
) {
    let state = &mut *state;
    for (entity, Parked(plain), drawn) in &surfaces {
        let Some(frame) = standard
            .get(plain)
            .map(|plain| plain.base_color_texture.clone())
        else {
            continue;
        };
        let key = (plain.id(), frame.as_ref().map(Handle::id));
        let handle = if let Some(handle) = state.frames.get(&key) {
            handle.clone()
        } else {
            let Some(current) = rich.get(&drawn.0) else {
                continue;
            };
            let handle = if current.base.base_color_texture == frame {
                drawn.0.clone()
            } else {
                let mut next = current.clone();
                next.base.base_color_texture = frame;
                rich.add(next)
            };
            state.frames.insert(key, handle.clone());
            handle
        };
        if handle != drawn.0 {
            commands.entity(entity).insert(MeshMaterial3d(handle));
        }
    }
}

/// Places the zone's lamps and the carried lights while Rich Lighting is
/// on, flickering the warm ones, and takes them away otherwise.
#[allow(
    clippy::type_complexity,
    clippy::too_many_arguments,
    clippy::too_many_lines
)] // Bevy system parameters; the lamps, then the carried lights.
pub fn lamps(
    mut commands: Commands,
    time: Res<Time>,
    state: Res<RichState>,
    tuning: Res<Tuning>,
    scene: Option<Res<SceneLights>>,
    eye: Query<
        (&Transform, Option<&bevy::render::view::ColorGrading>),
        (With<OrbitCamera>, Without<Lamp>, Without<Carried>),
    >,
    mut placed: Query<
        (Entity, &Lamp, &Transform, &mut PointLight, &mut Visibility),
        Without<Carried>,
    >,
    mut carried: Query<(Entity, &Carried, &mut Transform, &mut PointLight), Without<Lamp>>,
    mut placed_for: Local<Option<String>>,
) {
    let scene = scene.filter(|_| state.active);
    let Some(scene) = scene else {
        *placed_for = None;
        for (entity, ..) in &placed {
            commands.entity(entity).despawn();
        }
        for (entity, ..) in &carried {
            commands.entity(entity).despawn();
        }
        return;
    };
    let seconds = time.elapsed_secs();
    if placed_for.as_deref() != Some(scene.zone.as_str()) {
        *placed_for = Some(scene.zone.clone());
        for (entity, ..) in &placed {
            commands.entity(entity).despawn();
        }
        for (index, light) in scene.placed.iter().enumerate() {
            let rgb: [f32; 3] = std::array::from_fn(|channel| {
                let authored = light.rgb[channel] * light.level;
                authored + (WARM_WHITE[channel] * light.level - authored) * tuning.whiten
            });
            let intensity = intensity(light.radius, tuning.lamp);
            #[allow(clippy::cast_precision_loss)] // A phase.
            let phase = index as f32 * 2.399;
            commands.spawn((
                Lamp {
                    intensity,
                    phase,
                    flickers: warm(rgb),
                },
                Transform::from_translation(Vec3::from_array(light.position)),
                PointLight {
                    color: colour(rgb),
                    // Set from the next frame on, with the flicker and the
                    // outdoor scale.
                    intensity: 0.0,
                    range: light.radius * tuning.reach,
                    radius: 0.5,
                    shadow_map_near_z: tuning.lamp_shadow_near,
                    ..default()
                },
            ));
        }
        return;
    }
    let (eye, grading) = eye.single().map_or((Vec3::ZERO, None), |(eye, grading)| {
        (
            eye.translation,
            grading.map(|grading| grading.global.exposure),
        )
    });
    let scale = if state.interior {
        1.0
    } else {
        tuning.outdoor * outdoor_scale(grading.unwrap_or_default())
    };
    // The lamps nearest the camera, by how far their light falls short of
    // it, are drawn; the rest wait. A zone holds hundreds, and a pixel
    // under too many of them loses some (Bevy's light clusters).
    let mut nearest: Vec<_> = placed
        .iter()
        .map(|(entity, _, at, light, _)| (at.translation.distance(eye) - light.range, entity))
        .collect();
    nearest.sort_by(|a, b| a.0.total_cmp(&b.0));
    let shadowed: HashSet<Entity> = nearest
        .iter()
        .take(tuning.shadowed_lamps)
        .map(|(_, entity)| *entity)
        .collect();
    let drawn: HashSet<Entity> = nearest
        .iter()
        .take(tuning.lamps_drawn)
        .map(|(_, entity)| *entity)
        .collect();
    // By day outdoors the lights add nothing: none is drawn, so none is
    // clustered or casts a shadow.
    let lit = scale > DARK;
    for (entity, lamp, _, mut light, mut shown) in &mut placed {
        let visibility = if lit && drawn.contains(&entity) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *shown != visibility {
            *shown = visibility;
        }
        if visibility == Visibility::Hidden {
            continue;
        }
        let wander = if lamp.flickers {
            1.0 + tuning.flicker * flicker(seconds, lamp.phase)
        } else {
            1.0
        };
        light.intensity = lamp.intensity * wander * scale;
        let shadows = shadowed.contains(&entity);
        if light.shadow_maps_enabled != shadows {
            light.shadow_maps_enabled = shadows;
        }
    }
    // The carried lights. The first casts shadows, softly: it is drawn
    // twice, a shadowed part and an unshadowed fill, so its shadows darken
    // by the shadowed part alone.
    let mut slots = Vec::with_capacity(state.carried.len() + 1);
    let carried_now = if lit { state.carried.as_slice() } else { &[] };
    for (index, pass) in carried_now.iter().enumerate() {
        if index == 0 && tuning.own_shadow && state.torch_shadows {
            slots.push((pass, index, tuning.shadow_strength, true));
            slots.push((pass, index, 1.0 - tuning.shadow_strength, false));
        } else {
            slots.push((pass, index, 1.0, false));
        }
    }
    // The bearer's own body stays out of the shadow: the light sits inside
    // it, at chest height (Bevy's default is 0.1).
    let own_near = (state.own_height * tuning.own_shadow_near).max(0.1);
    for (slot, (pass, index, part, shadows)) in slots.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)] // A phase.
        let wander = if warm(pass.rgb) {
            1.0 + tuning.flicker * 1.5 * flicker(seconds * 1.3, 0.7 + *index as f32)
        } else {
            1.0
        };
        let at = Vec3::from_array(pass.position);
        let intensity = intensity(pass.radius, tuning.carried) * wander * scale * part;
        match carried
            .iter_mut()
            .find(|(_, carried, ..)| carried.0 == slot)
        {
            Some((_, _, mut transform, mut light)) => {
                transform.translation = at;
                light.intensity = intensity;
                light.color = colour(pass.rgb);
                light.range = pass.radius * tuning.reach;
                if light.shadow_maps_enabled != *shadows {
                    light.shadow_maps_enabled = *shadows;
                }
                if (light.shadow_map_near_z - own_near).abs() > 1e-3 {
                    light.shadow_map_near_z = own_near;
                }
            }
            None => {
                commands.spawn((
                    Carried(slot),
                    Transform::from_translation(at),
                    PointLight {
                        color: colour(pass.rgb),
                        intensity,
                        range: pass.radius * tuning.reach,
                        radius: 0.3,
                        shadow_maps_enabled: *shadows,
                        shadow_map_near_z: own_near,
                        ..default()
                    },
                ));
            }
        }
    }
    for (entity, carried, ..) in &carried {
        if carried.0 >= slots.len() {
            commands.entity(entity).despawn();
        }
    }
}

/// The camera's high dynamic range, tone curve and glow while Rich Lighting
/// is on; the original's plain colours otherwise.
pub fn grade(
    mut commands: Commands,
    state: Res<RichState>,
    tuning: Res<Tuning>,
    mut camera: Query<(Entity, &mut Tonemapping, Has<Bloom>), With<OrbitCamera>>,
    options: Option<Res<OptionsState>>,
    mut suns: Query<
        (
            &mut DirectionalLight,
            Option<&mut bevy::light::CascadeShadowConfig>,
        ),
        With<crate::daylight::Sun>,
    >,
) {
    let (enabled, clip) = options.as_deref().map_or((true, 100), |options| {
        let presentation = options.options.presentation;
        (presentation.shadows, presentation.shadow_clip)
    });
    let sun_shadow = enabled && clip > 0 && (!state.active || tuning.sun_shadow);
    let maximum_distance = (f32::from(clip) * 2.0).max(2.0);
    for (mut sun, cascade) in &mut suns {
        if sun.shadow_maps_enabled != sun_shadow {
            sun.shadow_maps_enabled = sun_shadow;
        }
        if let Some(mut cascade) = cascade
            && cascade
                .bounds
                .last()
                .is_none_or(|last| (last - maximum_distance).abs() > 0.01)
        {
            let defaults = bevy::light::CascadeShadowConfigBuilder::default();
            *cascade = bevy::light::CascadeShadowConfigBuilder {
                maximum_distance,
                first_cascade_far_bound: defaults
                    .first_cascade_far_bound
                    .min(maximum_distance / 2.0),
                ..defaults
            }
            .build();
        }
    }
    // The tone curve only where no day comes: it would grey one, and noon on
    // Everfrost's snow lost its shape to it.
    let curve = state.curve.unwrap_or(Tonemapping::Linear);
    // The glow, and with it the camera's high dynamic range target, follows
    // the options alone, not whether a zone is in: taken away at each zone
    // change and given back after, the camera's target format changed
    // under models drawn through the change, which the renderer then
    // refused to draw with the pipelines built for the other format, and
    // the client quit (review doc issue 1).
    let glow = tuning.bloom
        && options.as_deref().map_or(state.active, |options| {
            let qol = &options.options.qol;
            !qol.on(eq_client_core::qol::Fix::ClearView)
                && qol.on(eq_client_core::qol::Fix::RichLighting)
        });
    for (entity, mut tone, glowing) in &mut camera {
        if *tone != curve {
            *tone = curve;
        }
        if glow != glowing {
            info!(glow, "Camera glow and high dynamic range");
        }
        if glow && !glowing {
            commands.entity(entity).insert(Bloom {
                intensity: tuning.glow,
                ..Bloom::NATURAL
            });
        } else if !glow && glowing {
            commands.entity(entity).remove::<(Bloom, Hdr)>();
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
